//! Questions about where colliders are.

use engine_scene::{
    ObjectId,
    bevy_ecs::world::World,
    glam::{Quat, Vec3},
};
use rapier3d::{
    geometry::{
        Collider, ColliderHandle, Group, InteractionGroups, InteractionTestMode, Ray, SharedShape,
    },
    math::Pose,
    parry::query::ShapeCastOptions,
    pipeline::QueryFilter,
};

use crate::{events::entity, physics::Physics};

/// Which colliders a query finds.
#[derive(Clone, Copy, Debug)]
pub struct QueryOptions {
    /// One bit for every layer.
    pub layers: u32,
    pub include_triggers: bool,
}

impl Default for QueryOptions {
    fn default() -> Self {
        Self {
            layers: u32::MAX,
            include_triggers: true,
        }
    }
}

impl QueryOptions {
    fn filter(&self) -> QueryFilter<'static> {
        let filter = QueryFilter::default().groups(InteractionGroups::new(
            // Also finds layers that do not collide with others.
            Group::ALL,
            Group::from_bits_retain(self.layers),
            InteractionTestMode::And,
        ));
        if self.include_triggers {
            filter
        } else {
            filter.exclude_sensors()
        }
    }
}

/// Can be passed to other languages as it is.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct RayHit {
    /// The object with the collider.
    pub object: u64,
    /// The object with the Rigidbody that the collider belongs to, or 0.
    pub body: u64,
    /// The position of the component in [`COLLIDERS`](engine_scene::physics::COLLIDERS)
    /// followed by [`COLLIDERS_2D`](engine_scene::physics_2d::COLLIDERS_2D).
    pub collider: u32,
    pub distance: f32,
    pub point: Vec3,
    pub normal: Vec3,
}

impl Physics {
    /// The closest collider that a ray hits. Colliders around the origin are left
    /// out.
    pub fn raycast(
        world: &mut World,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        options: QueryOptions,
    ) -> Option<RayHit> {
        Self::query(world, |physics| {
            let direction = direction.try_normalize()?;
            let ray = Ray::new(origin, direction);
            let is_outside = |_: ColliderHandle, collider: &Collider| !contains(collider, origin);
            let filter = options.filter().predicate(&is_outside);
            let (handle, hit) =
                physics
                    .world
                    .cast_ray_and_get_normal(&ray, max_distance, true, filter)?;
            physics.hit(
                handle,
                hit.time_of_impact,
                ray.point_at(hit.time_of_impact),
                hit.normal,
            )
        })?
    }

    /// All colliders that a ray hits, the closest first.
    pub fn raycast_all(
        world: &mut World,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        options: QueryOptions,
    ) -> Vec<RayHit> {
        Self::query(world, |physics| {
            let direction = direction.try_normalize()?;
            let ray = Ray::new(origin, direction);
            let mut hits: Vec<_> = physics
                .world
                .query_pipeline_with_filter(options.filter())
                .intersect_ray(ray, max_distance, true)
                .filter(|(_, collider, _)| !contains(collider, origin))
                .filter_map(|(handle, _, hit)| {
                    let distance = hit.time_of_impact;
                    physics.hit(handle, distance, ray.point_at(distance), hit.normal)
                })
                .collect();
            hits.sort_by(|a, b| a.distance.total_cmp(&b.distance));
            Some(hits)
        })
        .flatten()
        .unwrap_or_default()
    }

    /// The first collider that a moving sphere hits. Colliders that it touches at the
    /// start are left out.
    pub fn sphere_cast(
        world: &mut World,
        origin: Vec3,
        radius: f32,
        direction: Vec3,
        max_distance: f32,
        options: QueryOptions,
    ) -> Option<RayHit> {
        Self::query(world, |physics| {
            let direction = direction.try_normalize()?;
            let shape = SharedShape::ball(radius.max(1e-4));
            let start = Pose::from_translation(origin);
            let touches = |_: ColliderHandle, collider: &Collider| {
                let offset = collider.position().inv_mul(&start);
                !physics
                    .world
                    .narrow_phase
                    .query_dispatcher()
                    .intersection_test(&offset, collider.shape(), &*shape)
                    .is_ok_and(|result| result.intersecting)
            };
            let filter = options.filter().predicate(&touches);
            let (handle, hit) = physics
                .world
                .query_pipeline_with_filter(filter)
                .cast_shape(
                    &start,
                    direction,
                    &*shape,
                    ShapeCastOptions::with_max_time_of_impact(max_distance),
                )?;
            physics.hit(handle, hit.time_of_impact, hit.witness1, hit.normal1)
        })?
    }

    /// The colliders that touch a sphere.
    pub fn overlap_sphere(
        world: &mut World,
        center: Vec3,
        radius: f32,
        options: QueryOptions,
    ) -> Vec<RayHit> {
        let shape = SharedShape::ball(radius.max(1e-4));
        Self::overlap(world, Pose::from_translation(center), &shape, options)
    }

    /// The colliders that touch a box. `half_size` is the distance from its center to
    /// its sides.
    pub fn overlap_box(
        world: &mut World,
        center: Vec3,
        half_size: Vec3,
        rotation: Quat,
        options: QueryOptions,
    ) -> Vec<RayHit> {
        let half = half_size.abs().max(Vec3::splat(1e-4));
        let shape = SharedShape::cuboid(half.x, half.y, half.z);
        let pose = Pose::from_parts(center, rotation.normalize());
        Self::overlap(world, pose, &shape, options)
    }

    fn overlap(
        world: &mut World,
        pose: Pose,
        shape: &SharedShape,
        options: QueryOptions,
    ) -> Vec<RayHit> {
        Self::query(world, |physics| {
            let mut hits: Vec<_> = physics
                .world
                .query_pipeline_with_filter(options.filter())
                .intersect_shape(pose, &**shape)
                .filter_map(|(handle, _)| physics.hit(handle, 0.0, pose.translation, Vec3::ZERO))
                .collect();
            // Does not depend on how the colliders are stored.
            hits.sort_by_key(|hit| (hit.object, hit.collider));
            hits
        })
        .unwrap_or_default()
    }

    /// New objects can be found at once, moved ones after the next step.
    fn query<R>(world: &mut World, run: impl FnOnce(&Self) -> R) -> Option<R> {
        Self::current(world).map(|physics| run(&physics))
    }

    fn hit(
        &self,
        handle: ColliderHandle,
        distance: f32,
        point: Vec3,
        normal: Vec3,
    ) -> Option<RayHit> {
        let collider = self.world.colliders.get(handle)?;
        let id = |user_data| self.objects.get(&entity(user_data)).map(|state| state.id);
        let body = collider
            .parent()
            .and_then(|body| self.world.bodies.get(body));
        Some(RayHit {
            object: id(collider.user_data)?.raw(),
            body: body
                .and_then(|body| id(body.user_data))
                .map_or(0, ObjectId::raw),
            collider: (collider.user_data >> 64) as u32,
            distance,
            point,
            normal,
        })
    }
}

fn contains(collider: &Collider, point: Vec3) -> bool {
    collider.shape().contains_point(collider.position(), point)
}
