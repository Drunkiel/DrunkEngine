//! Root motion: how far a clip moves the character as a whole.
//!
//! The movement of the hips over the ground is taken out of the pose, and tells how the
//! object with the Animator moves.

use std::sync::Arc;

use engine_scene::{
    engine_assets::animation::{BoneTrack, ClipAsset, Keys},
    glam::{Affine3A, Mat4, Quat, Vec3},
};

use crate::retarget::{TRANSFORM, sample_times, tracks_of};

/// Clips that repeat are followed this often in one frame.
const MAX_LOOPS: i64 = 100;

/// A movement of the object, in its own axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RootMotion {
    pub position: Vec3,
    pub rotation: Quat,
}

impl Default for RootMotion {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
        }
    }
}

impl RootMotion {
    /// This movement, and then another one.
    pub fn then(self, next: Self) -> Self {
        Self {
            position: self.position + self.rotation * next.position,
            rotation: (self.rotation * next.rotation).normalize(),
        }
    }

    pub fn inverse(self) -> Self {
        let rotation = self.rotation.inverse();
        Self {
            position: rotation * -self.position,
            rotation,
        }
    }
}

/// Where the object is during a clip, seen from where it was at the start.
#[derive(Clone, Debug, Default)]
pub struct RootTrack {
    positions: Keys<Vec3>,
    rotations: Keys<Quat>,
    length: f32,
    pub loops: bool,
    /// Whether the clip decides about the height.
    pub moves_height: bool,
}

impl RootTrack {
    fn at(&self, time: f32) -> RootMotion {
        RootMotion {
            position: self.positions.at(time).unwrap_or_default(),
            rotation: self.rotations.at(time).unwrap_or(Quat::IDENTITY),
        }
    }

    /// The movement between two times, for which 1 is the length of the clip.
    pub fn between(&self, from: f64, to: f64) -> RootMotion {
        if from > to {
            return self.between(to, from).inverse();
        }
        let at = |part: f64| self.at((part * f64::from(self.length)) as f32);
        if !self.loops {
            let (from, to) = (from.clamp(0.0, 1.0), to.clamp(0.0, 1.0));
            return at(from).inverse().then(at(to));
        }
        let loops = (to.floor() - from.floor()) as i64;
        let start = at(from - from.floor()).inverse();
        let end = at(to - to.floor());
        if loops == 0 {
            return start.then(end);
        }
        let mut motion = start.then(at(1.0));
        for _ in 1..loops.min(MAX_LOOPS) {
            motion = motion.then(at(1.0));
        }
        motion.then(end)
    }
}

/// An object between the one with the Animator and the root bone.
pub struct ChainLink {
    pub path: String,
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

/// The turn around the vertical axis.
fn heading(rotation: Quat) -> Quat {
    let turn = Quat::from_xyzw(0.0, rotation.y, 0.0, rotation.w);
    if turn.length_squared() < 1e-8 {
        Quat::IDENTITY
    } else {
        turn.normalize()
    }
}

/// Takes the movement of the last object of `chain` out of a clip. `None` if the clip does
/// not move it.
pub fn extract(asset: &ClipAsset, chain: &[ChainLink]) -> Option<(Arc<ClipAsset>, RootTrack)> {
    let settings = asset.clip.root;
    let paths: Vec<_> = chain.iter().map(|link| link.path.as_str()).collect();
    let tracks = tracks_of(&asset.clip, &paths);
    let (root, last) = (chain.last()?, tracks.last()?);
    if tracks.iter().all(|tracks| tracks.is_empty()) {
        return None;
    }

    let mut track = RootTrack {
        length: asset.length,
        loops: asset.clip.loop_time,
        moves_height: !settings.keep_height,
        ..RootTrack::default()
    };
    let mut result = BoneTrack {
        path: root.path.clone(),
        ..BoneTrack::default()
    };
    let mut start: Option<(Vec3, Quat)> = None;
    for time in sample_times(asset) {
        // Where the parent of the root bone is, and the bone itself.
        let mut above = (Mat4::IDENTITY, Quat::IDENTITY);
        let mut local = (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE);
        for (index, (link, tracks)) in chain.iter().zip(&tracks).enumerate() {
            local = tracks.at(time, (link.position, link.rotation, link.scale));
            if index + 1 < chain.len() {
                let (position, rotation, scale) = local;
                above.0 *= Mat4::from_scale_rotation_translation(scale, rotation, position);
                above.1 = (above.1 * rotation).normalize();
            }
        }
        let position = above.0.transform_point3(local.0);
        let rotation = (above.1 * local.1).normalize();
        let (first, first_rotation) = *start.get_or_insert((position, rotation));

        let turned = if settings.keep_rotation {
            Quat::IDENTITY
        } else {
            heading(rotation * first_rotation.inverse())
        };
        let mut moved = Vec3::ZERO;
        if !settings.keep_position {
            // Turns happen around the hips, wherever they are.
            let ground = |point: Vec3| Vec3::new(point.x, 0.0, point.z);
            moved = ground(position) - turned * ground(first);
        }
        if !settings.keep_height {
            moved.y = position.y - first.y;
        }
        let back = turned.inverse();
        let in_place = back * (position - moved);
        let above_inverse = above.0.inverse();
        result
            .positions
            .push(time, above_inverse.transform_point3(in_place));
        let mut rotation = (above.1.inverse() * back * rotation).normalize();
        if let Some(previous) = result.rotations.values.last()
            && previous.dot(rotation) < 0.0
        {
            rotation = -rotation;
        }
        result.rotations.push(time, rotation);
        let mut turned = turned;
        if let Some(previous) = track.rotations.values.last()
            && previous.dot(turned) < 0.0
        {
            turned = -turned;
        }
        track.positions.push(time, moved);
        track.rotations.push(time, turned);
    }

    let mut clip = asset.clip.clone();
    if let Some(scales) = last.scales() {
        result.scales = scales;
    }
    let name = root.path.rsplit('/').next().unwrap_or(&root.path);
    let is_root = |path: &str| path == root.path || path.rsplit('/').next() == Some(name);
    clip.bones.retain(|track| !is_root(&track.path));
    clip.curves.retain(|track| {
        track.target.component != TRANSFORM
            || track.target.path != root.path
            || track.target.property.starts_with("scale")
    });
    clip.bones.push(result);
    let asset = ClipAsset {
        clip,
        ..asset.clone()
    };
    Some((Arc::new(asset), track))
}

/// Turns what a clip does to the object with the Animator itself into a movement from where
/// the object is. `None` if it does nothing with it.
pub fn extract_own(asset: &ClipAsset) -> Option<(Arc<ClipAsset>, RootTrack)> {
    let is_own = |track: &engine_scene::engine_assets::animation::CurveTrack| {
        track.target.component == TRANSFORM
            && track.target.path.is_empty()
            && !track.target.property.starts_with("scale")
    };
    let has_bone = asset.clip.bones.iter().any(|track| track.path.is_empty());
    if !has_bone && !asset.clip.curves.iter().any(is_own) {
        return None;
    }
    let tracks = tracks_of(&asset.clip, &[""]);
    let mut track = RootTrack {
        length: asset.length,
        loops: asset.clip.loop_time,
        ..RootTrack::default()
    };
    let rest = (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE);
    let place = |time: f32| {
        let (position, rotation, _) = tracks[0].at(time, rest);
        Affine3A::from_rotation_translation(rotation, position)
    };
    let start = place(0.0).inverse();
    let heights = sample_times(asset).into_iter().map(|time| {
        let moved = start * place(time);
        let (_, rotation, position) = moved.to_scale_rotation_translation();
        let mut rotation = rotation;
        if let Some(previous) = track.rotations.values.last()
            && previous.dot(rotation) < 0.0
        {
            rotation = -rotation;
        }
        track.positions.push(time, position);
        track.rotations.push(time, rotation);
        position.y.abs()
    });
    track.moves_height = heights.fold(0.0, f32::max) > 1e-4;
    let mut clip = asset.clip.clone();
    clip.curves.retain(|track| !is_own(track));
    clip.bones.retain(|track| !track.path.is_empty());
    let asset = ClipAsset {
        clip,
        ..asset.clone()
    };
    Some((Arc::new(asset), track))
}
