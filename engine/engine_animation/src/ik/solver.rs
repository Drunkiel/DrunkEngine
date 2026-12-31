//! The geometry of inverse kinematics, without a scene.

use engine_scene::glam::{Mat3, Quat, Vec3};

/// Arms and legs never become completely straight, because then they would jump when they
/// bend again.
const MAX_STRETCH: f32 = 0.9999;

/// An arm or a leg.
#[derive(Clone, Copy, Debug)]
pub struct Limb {
    pub root: Vec3,
    pub middle: Vec3,
    pub tip: Vec3,
}

/// Axes along a bone, and across the plane in which the limb bends.
fn frame(along: Vec3, across: Vec3) -> Option<Quat> {
    let along = along.try_normalize()?;
    let across = (across - along * across.dot(along)).try_normalize()?;
    let third = along.cross(across);
    Some(Quat::from_mat3(&Mat3::from_cols(along, across, third)))
}

/// The part of `vector` that is perpendicular to `direction`.
fn sideways(vector: Vec3, direction: Vec3) -> Vec3 {
    vector - direction * vector.dot(direction)
}

/// By how much the root and the middle turn in the world, so that the tip gets to the target.
///
/// `hint` is a point that the middle bends towards, and how much. `bend` is the direction of a
/// knee or an elbow if the limb is straight.
pub fn bend_limb(
    limb: Limb,
    target: Vec3,
    hint: Option<(Vec3, f32)>,
    bend: Vec3,
) -> Option<(Quat, Quat)> {
    let Limb { root, middle, tip } = limb;
    let (upper, lower) = (middle - root, tip - middle);
    let (a, b) = (upper.length(), lower.length());
    if a < 1e-6 || b < 1e-6 {
        return None;
    }
    // Where it points now, and to which side it bends.
    let old_direction = (tip - root).try_normalize().unwrap_or(upper / a);
    let mut old_side = sideways(upper, old_direction);
    if old_side.length() < 1e-3 * a {
        old_side = sideways(bend, old_direction);
    }
    let old_side = old_side
        .try_normalize()
        .unwrap_or_else(|| old_direction.any_orthonormal_vector());
    let direction = (target - root).try_normalize().unwrap_or(old_direction);
    let distance = target.distance(root);
    let distance = distance.clamp((a - b).abs() * 1.0001 + 1e-6, (a + b) * MAX_STRETCH);

    // The side turns with the limb, and to the hint.
    let mut side = Quat::from_rotation_arc(old_direction, direction) * old_side;
    if let Some((hint, weight)) = hint
        && let Some(wanted) = sideways(hint - root, direction).try_normalize()
    {
        let angle = side.cross(wanted).dot(direction).atan2(side.dot(wanted));
        side = Quat::from_axis_angle(direction, angle * weight.clamp(0.0, 1.0)) * side;
    }
    let cosine = (a * a + distance * distance - b * b) / (2.0 * a * distance);
    let cosine = cosine.clamp(-1.0, 1.0);
    let new_middle = root + (direction * cosine + side * (1.0 - cosine * cosine).sqrt()) * a;
    let new_tip = root + direction * distance;

    let (old_across, across) = (old_direction.cross(old_side), direction.cross(side));
    let turn = |old: Vec3, new: Vec3| Some(frame(new, across)? * frame(old, old_across)?.inverse());
    Some((
        turn(upper, new_middle - root)?,
        turn(lower, new_tip - new_middle)?,
    ))
}

/// Moves the points of a chain until the last one is at the target (FABRIK). The first one
/// stays, and so do the distances.
pub fn bend_chain(points: &mut [Vec3], target: Vec3, iterations: usize, tolerance: f32) {
    let count = points.len();
    if count < 2 {
        return;
    }
    let lengths: Vec<f32> = points.windows(2).map(|p| p[0].distance(p[1])).collect();
    let total: f32 = lengths.iter().sum();
    let start = points[0];
    if start.distance(target) >= total {
        let direction = (target - start).normalize_or_zero();
        for index in 1..count {
            points[index] = points[index - 1] + direction * lengths[index - 1];
        }
        return;
    }
    // A straight chain that points to the target cannot decide where to bend.
    let direction = (target - start).normalize_or(Vec3::Y);
    let is_straight = points
        .iter()
        .all(|point| sideways(*point - start, direction).length() < 1e-4 * total);
    if is_straight {
        let side = direction.any_orthonormal_vector() * total * 0.01;
        points[1..count - 1].iter_mut().for_each(|p| *p += side);
    }
    let place = |from: Vec3, towards: Vec3, length: f32| {
        from + (towards - from).normalize_or(direction) * length
    };
    for _ in 0..iterations {
        if points[count - 1].distance(target) <= tolerance {
            break;
        }
        points[count - 1] = target;
        for index in (0..count - 1).rev() {
            points[index] = place(points[index + 1], points[index], lengths[index]);
        }
        points[0] = start;
        for index in 1..count {
            points[index] = place(points[index - 1], points[index], lengths[index - 1]);
        }
    }
}

/// A direction that is not further than `max_angle` radians away from `forward`.
pub fn limit_direction(direction: Vec3, forward: Vec3, max_angle: f32) -> Vec3 {
    let angle = direction.angle_between(forward);
    if angle <= max_angle || angle < 1e-5 {
        return direction;
    }
    let mut axis = forward.cross(direction);
    if axis.length() < 1e-4 {
        axis = Vec3::Y;
    }
    Quat::from_axis_angle(axis.normalize(), max_angle) * forward
}

#[cfg(test)]
mod tests {
    use engine_scene::glam::vec3;

    use super::*;

    fn apply(limb: Limb, target: Vec3, hint: Option<(Vec3, f32)>) -> Limb {
        let (upper, lower) = bend_limb(limb, target, hint, Vec3::Z).unwrap();
        let middle = limb.root + upper * (limb.middle - limb.root);
        Limb {
            root: limb.root,
            middle,
            tip: middle + lower * (limb.tip - limb.middle),
        }
    }

    #[test]
    fn limbs_reach_the_target() {
        let straight = Limb {
            root: Vec3::ZERO,
            middle: vec3(0.0, -1.0, 0.0),
            tip: vec3(0.0, -2.0, 0.0),
        };
        let bent = Limb {
            root: vec3(1.0, 2.0, 3.0),
            middle: vec3(1.0, 1.1, 3.4),
            tip: vec3(1.2, 0.2, 3.0),
        };
        for limb in [straight, bent] {
            for target in [
                vec3(0.0, -1.0, 0.0),
                vec3(0.5, 0.5, 0.2),
                vec3(0.0, 1.5, 0.0),
                vec3(-0.3, -1.0, 1.0),
            ] {
                let target = limb.root + target;
                let result = apply(limb, target, None);
                assert!(result.tip.distance(target) < 1e-3, "{target} {result:?}");
            }
        }
        // A knee bends forwards.
        assert!(apply(straight, vec3(0.0, -1.5, 0.0), None).middle.z > 0.5);
        // Unless there is a hint.
        let hint = Some((vec3(5.0, -1.0, 0.0), 1.0));
        let result = apply(straight, vec3(0.0, -1.5, 0.0), hint);
        assert!(result.middle.x > 0.5 && result.middle.z.abs() < 1e-3);
        // What is too far away is only pointed at.
        let result = apply(straight, vec3(9.0, 0.0, 0.0), None);
        assert!(result.tip.distance(vec3(2.0, 0.0, 0.0)) < 0.05);
    }

    #[test]
    fn chains_reach_the_target() {
        let start: Vec<Vec3> = (0..6).map(|index| vec3(0.0, index as f32, 0.0)).collect();
        for target in [vec3(0.0, 3.0, 0.0), vec3(2.0, 2.0, 1.0)] {
            let mut points = start.clone();
            bend_chain(&mut points, target, 50, 1e-3);
            assert!(points[5].distance(target) < 1e-2, "{points:?}");
            assert_eq!(points[0], start[0]);
            for pair in points.windows(2) {
                assert!((pair[0].distance(pair[1]) - 1.0).abs() < 1e-3);
            }
        }
        let mut points = start;
        bend_chain(&mut points, vec3(10.0, 0.0, 0.0), 50, 1e-3);
        assert!(points[5].distance(vec3(5.0, 0.0, 0.0)) < 1e-3);
    }

    #[test]
    fn directions_are_limited() {
        let limited = limit_direction(Vec3::X, Vec3::Z, 0.5);
        assert!((limited.angle_between(Vec3::Z) - 0.5).abs() < 1e-3 && limited.x > 0.0);
        assert_eq!(limit_direction(Vec3::X, Vec3::Z, 2.0), Vec3::X);
        let behind = limit_direction(Vec3::NEG_Z, Vec3::Z, 0.5);
        assert!((behind.angle_between(Vec3::Z) - 0.5).abs() < 1e-3);
    }
}
