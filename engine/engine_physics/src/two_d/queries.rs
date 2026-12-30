//! Questions about where colliders are.

use engine_scene::{ObjectId, bevy_ecs::world::World, glam::Vec2};
use rapier2d::{
    geometry::{
        Collider, ColliderHandle, Group, InteractionGroups, InteractionTestMode, Ray, SharedShape,
    },
    math::{Pose, Rot2},
    parry::query::ShapeCastOptions,
    pipeline::{QueryFilter, QueryPipeline},
};

use super::{Physics2D, events::entity};
use crate::RayHit;

/// Shapes are not moved further than this. Their path must not be infinitely long.
const MAX_CAST_DISTANCE: f32 = 1e6;

/// Which colliders a query finds.
#[derive(Clone, Copy, Debug)]
pub struct QueryOptions2D {
    /// One bit for every layer.
    pub layers: u32,
    pub include_triggers: bool,
    /// Whether casts also find colliders that they start in, at a distance of zero.
    pub include_start: bool,
}

impl Default for QueryOptions2D {
    fn default() -> Self {
        Self {
            layers: u32::MAX,
            include_triggers: true,
            include_start: true,
        }
    }
}

impl QueryOptions2D {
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

/// What is looked for, or moved through the scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum QueryShape2D {
    Point,
    Circle {
        radius: f32,
    },
    Box {
        size: Vec2,
        /// In radians.
        angle: f32,
    },
}

impl QueryShape2D {
    /// Nothing for a point.
    fn shape(self) -> Option<(SharedShape, Rot2)> {
        match self {
            Self::Point => None,
            Self::Circle { radius } => Some((SharedShape::ball(radius.max(1e-4)), Rot2::IDENTITY)),
            Self::Box { size, angle } => {
                let half = (size.abs() * 0.5).max(Vec2::splat(1e-4));
                Some((SharedShape::cuboid(half.x, half.y), Rot2::new(angle)))
            }
        }
    }
}

struct Hit {
    handle: ColliderHandle,
    distance: f32,
    point: Vec2,
    normal: Vec2,
}

impl Physics2D {
    /// The first collider that a moving shape hits. A moving point is a ray.
    ///
    /// Without a direction this finds what is at the origin.
    pub fn cast(
        world: &mut World,
        shape: QueryShape2D,
        origin: Vec2,
        direction: Vec2,
        max_distance: f32,
        options: QueryOptions2D,
    ) -> Option<RayHit> {
        let Some(direction) = direction.try_normalize() else {
            let hits = Self::cast_all(world, shape, origin, direction, max_distance, options);
            return hits.into_iter().next();
        };
        Self::query(world, |physics| {
            let starts_outside = |_: ColliderHandle, collider: &Collider| {
                options.include_start || !physics.touches(collider, shape, origin)
            };
            let filter = options.filter().predicate(&starts_outside);
            let pipeline = physics.world.query_pipeline_with_filter(filter);
            let hit = match shape.shape() {
                None => {
                    let ray = Ray::new(origin, direction);
                    let (handle, hit) =
                        pipeline.cast_ray_and_get_normal(&ray, max_distance, true)?;
                    Hit {
                        handle,
                        distance: hit.time_of_impact,
                        point: ray.point_at(hit.time_of_impact),
                        normal: hit.normal,
                    }
                }
                Some((shape, rotation)) => {
                    let (handle, hit) = pipeline.cast_shape(
                        &Pose::from_parts(origin, rotation),
                        direction,
                        &*shape,
                        cast_options(max_distance),
                    )?;
                    Hit {
                        handle,
                        distance: hit.time_of_impact,
                        point: hit.witness1,
                        normal: hit.normal1,
                    }
                }
            };
            physics.hit(hit, origin, direction)
        })?
    }

    /// All colliders that a moving shape passes through, the closest first.
    pub fn cast_all(
        world: &mut World,
        shape: QueryShape2D,
        origin: Vec2,
        direction: Vec2,
        max_distance: f32,
        options: QueryOptions2D,
    ) -> Vec<RayHit> {
        let Some(direction) = direction.try_normalize() else {
            return if options.include_start {
                Self::overlap(world, shape, origin, options)
            } else {
                Vec::new()
            };
        };
        Self::query(world, |physics| {
            let pipeline = physics.world.query_pipeline_with_filter(options.filter());
            let mut hits = match shape.shape() {
                None => {
                    let ray = Ray::new(origin, direction);
                    pipeline
                        .intersect_ray(ray, max_distance, true)
                        .map(|(handle, _, hit)| Hit {
                            handle,
                            distance: hit.time_of_impact,
                            point: ray.point_at(hit.time_of_impact),
                            normal: hit.normal,
                        })
                        .collect()
                }
                Some((shape, rotation)) => {
                    let start = Pose::from_parts(origin, rotation);
                    physics.sweep(&pipeline, &start, &shape, direction, max_distance)
                }
            };
            if !options.include_start {
                hits.retain(|hit| {
                    let collider = physics.world.colliders.get(hit.handle);
                    collider.is_some_and(|collider| !physics.touches(collider, shape, origin))
                });
            }
            let mut hits: Vec<_> = hits
                .into_iter()
                .filter_map(|hit| physics.hit(hit, origin, direction))
                .collect();
            hits.sort_by(|a, b| {
                let by_distance = a.distance.total_cmp(&b.distance);
                by_distance.then_with(|| (a.object, a.collider).cmp(&(b.object, b.collider)))
            });
            hits
        })
        .unwrap_or_default()
    }

    fn sweep(
        &self,
        pipeline: &QueryPipeline<'_>,
        start: &Pose,
        shape: &SharedShape,
        direction: Vec2,
        max_distance: f32,
    ) -> Vec<Hit> {
        let options = cast_options(max_distance);
        let end = start.append_translation(direction * options.max_time_of_impact);
        pipeline
            .intersect_aabb_conservative(shape.compute_swept_aabb(start, &end))
            .filter_map(|(handle, collider)| {
                let position = collider.position();
                let hit = self
                    .world
                    .narrow_phase
                    .query_dispatcher()
                    .cast_shapes(
                        &position.inv_mul(start),
                        position.rotation.inverse() * direction,
                        collider.shape(),
                        &**shape,
                        options,
                    )
                    .ok()??;
                Some(Hit {
                    handle,
                    distance: hit.time_of_impact,
                    point: position.transform_point(hit.witness1),
                    normal: position.rotation * hit.normal1,
                })
            })
            .collect()
    }

    /// The colliders that a shape touches.
    pub fn overlap(
        world: &mut World,
        shape: QueryShape2D,
        position: Vec2,
        options: QueryOptions2D,
    ) -> Vec<RayHit> {
        Self::query(world, |physics| {
            let pipeline = physics.world.query_pipeline_with_filter(options.filter());
            let handles: Vec<_> = match shape.shape() {
                None => pipeline
                    .intersect_point(position)
                    .map(|(handle, _)| handle)
                    .collect(),
                Some((shape, rotation)) => pipeline
                    .intersect_shape(Pose::from_parts(position, rotation), &*shape)
                    .map(|(handle, _)| handle)
                    .collect(),
            };
            let mut hits: Vec<_> = handles
                .into_iter()
                .filter_map(|handle| {
                    let hit = Hit {
                        handle,
                        distance: 0.0,
                        point: position,
                        normal: Vec2::ZERO,
                    };
                    physics.hit(hit, position, Vec2::ZERO)
                })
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

    fn touches(&self, collider: &Collider, shape: QueryShape2D, position: Vec2) -> bool {
        match shape.shape() {
            None => collider
                .shape()
                .contains_point(collider.position(), position),
            Some((shape, rotation)) => {
                let pose = Pose::from_parts(position, rotation);
                self.world
                    .narrow_phase
                    .query_dispatcher()
                    .intersection_test(
                        &collider.position().inv_mul(&pose),
                        collider.shape(),
                        &*shape,
                    )
                    .is_ok_and(|result| result.intersecting)
            }
        }
    }

    fn hit(&self, mut hit: Hit, origin: Vec2, direction: Vec2) -> Option<RayHit> {
        if hit.distance <= 0.0 {
            // Inside of a collider there is no surface that was hit.
            hit.point = origin;
            hit.normal = -direction;
        }
        let collider = self.world.colliders.get(hit.handle)?;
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
            distance: hit.distance,
            point: hit.point.extend(0.0),
            normal: hit.normal.extend(0.0),
        })
    }
}

fn cast_options(max_distance: f32) -> ShapeCastOptions {
    ShapeCastOptions::with_max_time_of_impact(max_distance.clamp(0.0, MAX_CAST_DISTANCE))
}
