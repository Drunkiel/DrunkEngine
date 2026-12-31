//! Lets persons play the animations of other persons.
//!
//! A clip is rewritten once for the bones that will play it. What counts is how much each
//! bone is turned away from the T-pose, in the axes of the person: that is the same for all
//! skeletons, whatever their bones are called, how long they are and which way they point.

use std::{collections::HashMap, sync::Arc};

use engine_scene::{
    components::Transform,
    engine_assets::animation::{
        AnimationClip, Avatar, BoneTrack, ClipAsset, CurveTrack, HumanBone, Keys,
    },
    glam::{Mat4, Quat, Vec3},
};

pub(crate) const TRANSFORM: &str = "engine.transform";

/// Clips are sampled this often per second, or as often as they have frames in between.
const RATES: std::ops::RangeInclusive<f32> = 30.0..=60.0;

/// The times at which a clip is sampled, with both ends.
pub(crate) fn sample_times(clip: &ClipAsset) -> Vec<f32> {
    let rate = clip.clip.frame_rate.clamp(*RATES.start(), *RATES.end());
    let steps = (clip.length * rate - 1e-3).ceil().max(1.0);
    (0..=steps as usize)
        .map(|step| step as f32 / steps * clip.length)
        .collect()
}

fn last_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// What a clip says about the Transform of one object.
#[derive(Clone, Default)]
pub(crate) struct ObjectTracks<'a> {
    bone: Option<&'a BoneTrack>,
    /// Curves for the parts of the position, the angles and the scale.
    curves: [[Option<&'a CurveTrack>; 3]; 3],
}

impl<'a> ObjectTracks<'a> {
    pub fn is_empty(&self) -> bool {
        self.bone.is_none() && self.curves.iter().flatten().all(Option::is_none)
    }

    fn add_curve(&mut self, track: &'a CurveTrack) {
        let (name, axis) = track.target.split();
        let kind = ["position", "rotation", "scale"]
            .iter()
            .position(|n| *n == name);
        let axis = ["x", "y", "z"].iter().position(|name| Some(*name) == axis);
        if let Some((kind, axis)) = kind.zip(axis) {
            self.curves[kind][axis] = Some(track);
        }
    }

    /// The keys of the scale. Curves for it are left as they are.
    pub fn scales(&self) -> Option<Keys<Vec3>> {
        self.bone.map(|bone| bone.scales.clone())
    }

    /// The Transform at a time. What the clip does not change is as in `rest`.
    pub fn at(&self, time: f32, rest: (Vec3, Quat, Vec3)) -> (Vec3, Quat, Vec3) {
        let (mut position, mut rotation, mut scale) = rest;
        if let Some(bone) = self.bone {
            position = bone.positions.at(time).unwrap_or(position);
            rotation = bone.rotations.at(time).unwrap_or(rotation);
            scale = bone.scales.at(time).unwrap_or(scale);
        }
        let read = |curves: &[Option<&CurveTrack>; 3], value: &mut Vec3| {
            for (axis, track) in curves.iter().enumerate() {
                if let Some(track) = track {
                    value[axis] = track.curve.at(time);
                }
            }
        };
        read(&self.curves[0], &mut position);
        read(&self.curves[2], &mut scale);
        if self.curves[1].iter().any(Option::is_some) {
            let mut transform = Transform::default();
            transform.set_quaternion(rotation);
            read(&self.curves[1], &mut transform.rotation);
            rotation = transform.quaternion();
        }
        (position, rotation, scale)
    }
}

/// The tracks of a clip for objects with these paths. Bones at another place in the hierarchy
/// are found by their name, as when the clip is played.
pub(crate) fn tracks_of<'a>(clip: &'a AnimationClip, paths: &[&str]) -> Vec<ObjectTracks<'a>> {
    let mut by_path: HashMap<&str, ObjectTracks<'a>> = HashMap::new();
    let mut by_name: HashMap<&str, ObjectTracks<'a>> = HashMap::new();
    for track in &clip.bones {
        by_path.entry(&track.path).or_default().bone = Some(track);
        by_name.entry(last_name(&track.path)).or_default().bone = Some(track);
    }
    for track in &clip.curves {
        if track.target.component == TRANSFORM {
            let tracks = by_path.entry(&track.target.path).or_default();
            tracks.add_curve(track);
        }
    }
    let find = |path: &&str| {
        let named = || by_name.get(last_name(path)).filter(|_| !path.is_empty());
        by_path.get(path).or_else(named).cloned()
    };
    paths
        .iter()
        .map(|path| find(path).unwrap_or_default())
        .collect()
}

/// The clip for the bones of `target`. It was made for those of `source`.
pub(crate) fn retarget(asset: &ClipAsset, source: &Avatar, target: &Avatar) -> Arc<ClipAsset> {
    let clip = &asset.clip;
    let paths: Vec<_> = source.nodes.iter().map(|node| node.path.as_str()).collect();
    let tracks = tracks_of(clip, &paths);

    // Bones of the target, parents first, and those that move them.
    let mut pairs: Vec<(usize, usize)> = HumanBone::ALL
        .into_iter()
        .filter_map(|bone| {
            let index = bone as usize;
            Some((target.bones[index]?, source.bones[index]?))
        })
        .collect();
    pairs.sort_unstable();
    let source_of: HashMap<usize, usize> = pairs.iter().copied().collect();
    let target_hips = target.bones[HumanBone::Hips as usize];
    let ratio = target.height / source.height;

    let mut results: Vec<BoneTrack> = pairs
        .iter()
        .map(|(node, _)| BoneTrack {
            path: target.nodes[*node].path.clone(),
            ..BoneTrack::default()
        })
        .collect();
    let mut matrices = vec![Mat4::IDENTITY; source.nodes.len()];
    let mut rotations = vec![Quat::IDENTITY; source.nodes.len()];
    let mut placed = vec![(Mat4::IDENTITY, Quat::IDENTITY); target.nodes.len()];
    for time in sample_times(asset) {
        for (index, node) in source.nodes.iter().enumerate() {
            // Without a track, a bone is as in the file and not as in the T-pose.
            let rest = (node.position, node.rest, node.scale);
            let (position, rotation, scale) = tracks[index].at(time, rest);
            let (matrix, above) = node
                .parent
                .map_or((Mat4::IDENTITY, Quat::IDENTITY), |parent| {
                    (matrices[parent], rotations[parent])
                });
            let local = Mat4::from_scale_rotation_translation(scale, rotation, position);
            matrices[index] = matrix * local;
            rotations[index] = (above * rotation).normalize();
        }
        let mut next = 0;
        for (index, node) in target.nodes.iter().enumerate() {
            let (matrix, above) = node
                .parent
                .map_or((Mat4::IDENTITY, Quat::IDENTITY), |parent| placed[parent]);
            let (mut position, mut rotation) = (node.position, node.rotation);
            if let Some(from) = source_of.get(&index) {
                let turned = rotations[*from] * source.rotation(*from).inverse();
                let turned = source.body.inverse() * turned * source.body;
                let global = target.body * turned * target.body.inverse() * target.rotation(index);
                rotation = (above.inverse() * global).normalize();
                if Some(index) == target_hips {
                    let moved = matrices[*from].w_axis.truncate() - source.position(*from);
                    let moved = target.body * (source.body.inverse() * moved) * ratio;
                    let global = target.position(index) + moved;
                    position = matrix.inverse().transform_point3(global);
                    results[next].positions.push(time, position);
                }
                let previous = results[next].rotations.values.last();
                // The way between two keys must be the short one.
                if previous.is_some_and(|previous| previous.dot(rotation) < 0.0) {
                    rotation = -rotation;
                }
                results[next].rotations.push(time, rotation);
                next += 1;
            }
            let local = Mat4::from_scale_rotation_translation(node.scale, rotation, position);
            placed[index] = (matrix * local, (above * rotation).normalize());
        }
    }
    for track in &mut results {
        shorten(&mut track.rotations);
    }

    // Everything else, such as weapons, stays as it is.
    let is_bone = |path: &str| paths.contains(&path);
    let others = clip.bones.iter().filter(|track| !is_bone(&track.path));
    results.extend(others.cloned());
    let curves = clip.curves.iter();
    let curves = curves
        .filter(|track| track.target.component != TRANSFORM || !is_bone(&track.target.path))
        .cloned()
        .collect();
    let clip = AnimationClip {
        curves,
        bones: results,
        ..clip.clone()
    };
    Arc::new(ClipAsset {
        clip,
        ..asset.clone()
    })
}

/// One key is enough for something that does not move.
fn shorten(keys: &mut Keys<Quat>) {
    let Some(first) = keys.values.first().copied() else {
        return;
    };
    if keys
        .values
        .iter()
        .all(|value| value.dot(first).abs() > 1.0 - 1e-7)
    {
        keys.times.truncate(1);
        keys.values.truncate(1);
    }
}
