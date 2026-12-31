//! Which bones of a model are the arms, legs and other parts of a person. Animations of one
//! person can then be played by another one.

use std::collections::{BTreeMap, HashSet};

use glam::{Mat3, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

use super::next_version;
use crate::{AssetId, ModelData, model::ModelNode};

macro_rules! human_bones {
    ($($name:ident = $number:literal,)*) => {
        /// A part of a person. The numbers are those of `HumanBodyBones` in C#.
        #[derive(
            Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
        )]
        #[serde(rename_all = "snake_case")]
        pub enum HumanBone {
            $($name = $number,)*
        }

        impl HumanBone {
            pub const ALL: [Self; HUMAN_BONES] = [$(Self::$name,)*];

            pub fn from_index(index: usize) -> Option<Self> {
                Self::ALL.get(index).copied()
            }

            /// The name of the variant, for example `LeftUpperArm`.
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$name => stringify!($name),)*
                }
            }
        }
    };
}

/// The number of [`HumanBone`]s.
pub const HUMAN_BONES: usize = 55;

human_bones! {
    Hips = 0,
    LeftUpperLeg = 1,
    RightUpperLeg = 2,
    LeftLowerLeg = 3,
    RightLowerLeg = 4,
    LeftFoot = 5,
    RightFoot = 6,
    Spine = 7,
    Chest = 8,
    Neck = 9,
    Head = 10,
    LeftShoulder = 11,
    RightShoulder = 12,
    LeftUpperArm = 13,
    RightUpperArm = 14,
    LeftLowerArm = 15,
    RightLowerArm = 16,
    LeftHand = 17,
    RightHand = 18,
    LeftToes = 19,
    RightToes = 20,
    LeftEye = 21,
    RightEye = 22,
    Jaw = 23,
    LeftThumbProximal = 24,
    LeftThumbIntermediate = 25,
    LeftThumbDistal = 26,
    LeftIndexProximal = 27,
    LeftIndexIntermediate = 28,
    LeftIndexDistal = 29,
    LeftMiddleProximal = 30,
    LeftMiddleIntermediate = 31,
    LeftMiddleDistal = 32,
    LeftRingProximal = 33,
    LeftRingIntermediate = 34,
    LeftRingDistal = 35,
    LeftLittleProximal = 36,
    LeftLittleIntermediate = 37,
    LeftLittleDistal = 38,
    RightThumbProximal = 39,
    RightThumbIntermediate = 40,
    RightThumbDistal = 41,
    RightIndexProximal = 42,
    RightIndexIntermediate = 43,
    RightIndexDistal = 44,
    RightMiddleProximal = 45,
    RightMiddleIntermediate = 46,
    RightMiddleDistal = 47,
    RightRingProximal = 48,
    RightRingIntermediate = 49,
    RightRingDistal = 50,
    RightLittleProximal = 51,
    RightLittleIntermediate = 52,
    RightLittleDistal = 53,
    UpperChest = 54,
}

const LEFT_FINGERS: usize = 24;
const RIGHT_FINGERS: usize = 39;

impl HumanBone {
    /// Every person has these.
    pub fn is_required(self) -> bool {
        use HumanBone::*;
        matches!(
            self,
            Hips | LeftUpperLeg
                | RightUpperLeg
                | LeftLowerLeg
                | RightLowerLeg
                | LeftFoot
                | RightFoot
                | Spine
                | Head
                | LeftUpperArm
                | RightUpperArm
                | LeftLowerArm
                | RightLowerArm
                | LeftHand
                | RightHand
        )
    }

    pub fn is_finger(self) -> bool {
        (LEFT_FINGERS..RIGHT_FINGERS + 15).contains(&(self as usize))
    }

    /// The part to which this one belongs, if the model has it.
    pub fn parent(self) -> Option<Self> {
        use HumanBone::*;
        let index = self as usize;
        if self.is_finger() {
            let (first, hand) = if index < RIGHT_FINGERS {
                (LEFT_FINGERS, LeftHand)
            } else {
                (RIGHT_FINGERS, RightHand)
            };
            return if (index - first).is_multiple_of(3) {
                Some(hand)
            } else {
                Self::from_index(index - 1)
            };
        }
        Some(match self {
            Hips => return None,
            LeftUpperLeg | RightUpperLeg | Spine => Hips,
            LeftLowerLeg => LeftUpperLeg,
            RightLowerLeg => RightUpperLeg,
            LeftFoot => LeftLowerLeg,
            RightFoot => RightLowerLeg,
            LeftToes => LeftFoot,
            RightToes => RightFoot,
            Chest => Spine,
            UpperChest => Chest,
            Neck | LeftShoulder | RightShoulder => UpperChest,
            Head => Neck,
            LeftUpperArm => LeftShoulder,
            RightUpperArm => RightShoulder,
            LeftLowerArm => LeftUpperArm,
            RightLowerArm => RightUpperArm,
            LeftHand => LeftLowerArm,
            RightHand => RightLowerArm,
            _ => Head,
        })
    }

    /// The part to which the bone leads, for the parts that are straight in a T-pose.
    fn child(self) -> Option<Self> {
        use HumanBone::*;
        Some(match self {
            LeftUpperLeg => LeftLowerLeg,
            RightUpperLeg => RightLowerLeg,
            LeftLowerLeg => LeftFoot,
            RightLowerLeg => RightFoot,
            LeftUpperArm => LeftLowerArm,
            RightUpperArm => RightLowerArm,
            LeftLowerArm => LeftHand,
            RightLowerArm => RightHand,
            LeftHand => LeftMiddleProximal,
            RightHand => RightMiddleProximal,
            _ => return None,
        })
    }
}

/// How the animations of a model are used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimationType {
    /// Only by objects with the same names.
    #[default]
    Generic,
    /// By every person.
    Humanoid,
}

/// The pose from which the movements of a person are measured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AvatarPose {
    /// That of the model, with arms and legs turned until they are straight.
    #[default]
    Corrected,
    /// That of the model, which has to stand in a T-pose.
    Model,
}

/// What a person chose for the avatar of a model. Everything else is found by itself.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AvatarSettings {
    /// Another model whose avatar is used, because its bones have the same names. 0 for
    /// this one.
    #[serde(skip_serializing_if = "is_zero")]
    pub source: AssetId,
    /// The names of bones. An empty one stands for a part that the model does not have.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub bones: BTreeMap<HumanBone, String>,
    pub pose: AvatarPose,
    /// By how many degrees bones are turned in the pose, around the axes of the model.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub turns: BTreeMap<HumanBone, [f32; 3]>,
}

fn is_zero(id: &AssetId) -> bool {
    *id == 0
}

/// An object of the model in the T-pose.
#[derive(Clone, Debug)]
pub struct AvatarNode {
    pub name: String,
    /// The names of the objects from the one that contains the model.
    pub path: String,
    pub parent: Option<usize>,
    pub position: Vec3,
    pub rotation: Quat,
    /// The rotation in the file, which can be another one than in the T-pose.
    pub rest: Quat,
    pub scale: Vec3,
}

impl AvatarNode {
    fn matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.position)
    }
}

/// A person: the bones of a model, and how it stands in a T-pose.
#[derive(Clone, Debug)]
pub struct Avatar {
    /// Different for every avatar that was ever made.
    pub version: u64,
    /// Parents come before their children.
    pub nodes: Vec<AvatarNode>,
    /// For every [`HumanBone`], its position in `nodes`.
    pub bones: [Option<usize>; HUMAN_BONES],
    /// From the axes of a person to those of the model: X points to the right, Y up and Z
    /// forwards.
    pub body: Quat,
    /// How far the hips are above the feet.
    pub height: f32,
    matrices: Vec<Mat4>,
    rotations: Vec<Quat>,
}

/// Why a model is not a person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingBones(pub Vec<HumanBone>);

impl std::fmt::Display for MissingBones {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<_> = self.0.iter().map(|bone| bone.name()).collect();
        write!(f, "these bones were not found: {}", names.join(", "))
    }
}

impl Avatar {
    /// `paths` are those of the nodes.
    pub fn new(
        nodes: &[ModelNode],
        paths: Vec<String>,
        settings: &AvatarSettings,
    ) -> Result<Self, MissingBones> {
        let bones = map_bones(nodes, settings);
        let missing: Vec<_> = HumanBone::ALL
            .into_iter()
            .filter(|bone| bone.is_required() && bones[*bone as usize].is_none())
            .collect();
        if !missing.is_empty() {
            return Err(MissingBones(missing));
        }
        let nodes = nodes.iter().zip(paths).map(|(node, path)| AvatarNode {
            name: node.name.clone(),
            path,
            parent: node.parent,
            position: node.position,
            rotation: node.rotation,
            rest: node.rotation,
            scale: node.scale,
        });
        let mut avatar = Self {
            version: next_version(),
            nodes: nodes.collect(),
            bones,
            body: Quat::IDENTITY,
            height: 1.0,
            matrices: Vec::new(),
            rotations: Vec::new(),
        };
        avatar.update();
        avatar.find_body();
        if settings.pose == AvatarPose::Corrected {
            avatar.straighten();
        }
        for (bone, turn) in &settings.turns {
            if let Some(node) = avatar.bones[*bone as usize] {
                let [x, y, z] = turn.map(f32::to_radians);
                avatar.turn(node, Quat::from_euler(glam::EulerRot::YXZ, y, x, z));
            }
        }
        avatar.find_body();
        Ok(avatar)
    }

    pub fn node(&self, bone: HumanBone) -> Option<&AvatarNode> {
        self.nodes.get(self.bones[bone as usize]?)
    }

    /// Where a node is in the T-pose, in the space of the model.
    pub fn position(&self, node: usize) -> Vec3 {
        self.matrices[node].w_axis.truncate()
    }

    /// The rotation of a node in the T-pose, in the space of the model.
    pub fn rotation(&self, node: usize) -> Quat {
        self.rotations[node]
    }

    pub fn matrix(&self, node: usize) -> Mat4 {
        self.matrices[node]
    }

    fn place(&self, bone: HumanBone) -> Option<Vec3> {
        self.bones[bone as usize].map(|node| self.position(node))
    }

    fn update(&mut self) {
        self.matrices.clear();
        self.rotations.clear();
        for node in &self.nodes {
            let (matrix, rotation) = match node.parent {
                Some(parent) => (self.matrices[parent], self.rotations[parent]),
                None => (Mat4::IDENTITY, Quat::IDENTITY),
            };
            self.matrices.push(matrix * node.matrix());
            self.rotations.push((rotation * node.rotation).normalize());
        }
    }

    fn find_body(&mut self) {
        use HumanBone::*;
        let place = |bone| self.place(bone).unwrap_or_default();
        let hips = (place(LeftUpperLeg) + place(RightUpperLeg)) / 2.0;
        let up = (place(Head) - hips).normalize_or(Vec3::Y);
        let side =
            place(RightUpperLeg) - place(LeftUpperLeg) + place(RightUpperArm) - place(LeftUpperArm);
        let right = (side - up * side.dot(up)).normalize_or(up.any_orthonormal_vector());
        // The spine is often a little bent. A model that stands upright stays that way.
        let up = if up.dot(Vec3::Y) > 0.9 { Vec3::Y } else { up };
        let right = (right - up * right.dot(up)).normalize_or(Vec3::X);
        let forward = right.cross(up);
        let feet = (place(LeftFoot).dot(up) + place(RightFoot).dot(up)) / 2.0;
        let height = place(Hips).dot(up) - feet;
        self.height = height.abs().max(1e-4);
        self.body = Quat::from_mat3(&Mat3::from_cols(right, up, forward)).normalize();
    }

    /// Turns a node and everything below it around itself, along the axes of the model.
    fn turn(&mut self, node: usize, turn: Quat) {
        let above = self.nodes[node].parent.map(|parent| self.rotations[parent]);
        let above = above.unwrap_or(Quat::IDENTITY);
        self.nodes[node].rotation = (above.inverse() * turn * self.rotations[node]).normalize();
        self.update();
    }

    /// Turns arms and legs until the person stands in a T-pose.
    fn straighten(&mut self) {
        use HumanBone::*;
        let feet = [LeftFoot, RightFoot].map(|bone| {
            let node = self.bones[bone as usize]?;
            Some((node, self.rotations[node]))
        });
        for bone in [
            LeftUpperLeg,
            RightUpperLeg,
            LeftLowerLeg,
            RightLowerLeg,
            LeftUpperArm,
            RightUpperArm,
            LeftLowerArm,
            RightLowerArm,
            LeftHand,
            RightHand,
        ] {
            let node = self.bones[bone as usize];
            let ends = self
                .place(bone)
                .zip(bone.child().and_then(|c| self.place(c)));
            let (Some(node), Some((from, to))) = (node, ends) else {
                continue;
            };
            let wanted = match bone {
                LeftUpperLeg | RightUpperLeg | LeftLowerLeg | RightLowerLeg => Vec3::NEG_Y,
                LeftUpperArm | LeftLowerArm | LeftHand => Vec3::NEG_X,
                _ => Vec3::X,
            };
            let direction = (to - from).normalize_or_zero();
            if direction != Vec3::ZERO {
                let turn = Quat::from_rotation_arc(direction, self.body * wanted);
                self.turn(node, turn);
            }
        }
        // Feet stay flat on the ground.
        for (node, old) in feet.into_iter().flatten() {
            self.turn(node, old * self.rotations[node].inverse());
        }
    }
}

/// The names of the objects from the one that contains the model, for every node.
pub(crate) fn avatar_of(
    data: &ModelData,
    paths: Vec<String>,
    settings: &AvatarSettings,
) -> Result<Avatar, MissingBones> {
    Avatar::new(&data.nodes, paths, settings)
}

// Finding bones by their names

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Hips,
    Spine,
    Chest,
    Neck,
    Head,
    Jaw,
    Eye,
    Clavicle,
    /// The collarbone, or the upper arm if there is another collarbone.
    Shoulder,
    UpperArm,
    /// The upper arm, if there is a forearm.
    Arm,
    LowerArm,
    Hand,
    UpperLeg,
    /// The lower leg, if there is a thigh.
    Leg,
    LowerLeg,
    Foot,
    Toes,
    /// The number of the finger, and that of the joint in the name.
    Finger(usize, u32),
}

struct Named {
    node: usize,
    side: Option<Side>,
    part: Part,
    /// Bones that move the mesh come before helpers with similar names.
    rank: u32,
}

/// Lower case words and numbers: `mixamorig:LeftForeArm` is `mixamorig left fore arm`.
fn words(name: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut previous = ' ';
    let letters: Vec<char> = name.chars().collect();
    for (index, letter) in letters.iter().copied().enumerate() {
        if !letter.is_alphanumeric() {
            previous = ' ';
            continue;
        }
        let next = letters.get(index + 1).copied().unwrap_or(' ');
        let starts = !previous.is_alphanumeric()
            || previous.is_numeric() != letter.is_numeric()
            || (letter.is_uppercase() && (previous.is_lowercase() || next.is_lowercase()));
        if starts {
            words.push(String::new());
        }
        if let Some(word) = words.last_mut() {
            word.extend(letter.to_lowercase());
        }
        previous = letter;
    }
    words
}

/// Words of bones that only help others.
const HELPERS: [&str; 24] = [
    "twist",
    "roll",
    "ik",
    "fk",
    "pole",
    "target",
    "ctrl",
    "control",
    "end",
    "nub",
    "helper",
    "mch",
    "tweak",
    "socket",
    "attach",
    "weapon",
    "prop",
    "holder",
    "effector",
    "goal",
    "metacarpal",
    "palm",
    "breast",
    "top",
];

fn classify(name: &str) -> Option<(Option<Side>, Part, u32)> {
    let all = words(name);
    let mut side = None;
    let mut rank = 1;
    let mut rest: Vec<&str> = Vec::new();
    let mut numbers = Vec::new();
    for word in &all {
        match word.as_str() {
            "left" | "l" | "lft" => side = Some(Side::Left),
            "right" | "r" | "rgt" => side = Some(Side::Right),
            // The bones of Rigify that move the mesh, and copies of them.
            "def" => rank = 0,
            "org" => rank = 2,
            "mixamorig" | "bip" | "biped" | "valve" | "armature" | "bone" | "joint" | "jnt"
            | "cc" | "base" | "j" | "c" | "f" | "b" | "m" | "sk" | "character" | "bend" => {}
            word if HELPERS.contains(&word) => return None,
            word => match word.parse::<u32>() {
                Ok(number) => numbers.push((number, word.len())),
                Err(_) => rest.push(word),
            },
        }
    }
    let text = rest.concat();
    let (last, digits) = numbers.last().copied().unwrap_or((0, 0));
    for (index, names) in [
        ["thumb", "thumb"],
        ["index", "point"],
        ["middle", "mid"],
        ["ring", "ring"],
        ["pinky", "little"],
    ]
    .iter()
    .enumerate()
    {
        let is_finger = names.iter().any(|name| {
            text == *name
                || text == format!("hand{name}")
                || text == format!("finger{name}")
                || text == format!("{name}finger")
                || ["proximal", "intermediate", "distal", "low", "mid", "high"]
                    .iter()
                    .any(|joint| text == format!("{name}{joint}"))
        });
        if is_finger {
            let joint = match text.as_str() {
                text if text.ends_with("distal") || text.ends_with("high") => 3,
                text if text.ends_with("intermediate")
                    || text.ends_with("mid") && text != "mid" =>
                {
                    2
                }
                _ => last,
            };
            return Some((side, Part::Finger(index, joint), rank));
        }
    }
    let part = match text.as_str() {
        // `L Finger0` is the thumb and `L Finger01` its second joint.
        "finger" | "digit" => {
            let (finger, joint) = if digits >= 2 {
                (last / 10, last % 10 + 1)
            } else {
                (last, 1)
            };
            Part::Finger(usize::try_from(finger).ok().filter(|f| *f < 5)?, joint)
        }
        "hips" | "hip" | "pelvis" | "cog" if side.is_none() => Part::Hips,
        "spine" | "torso" | "abdomen" | "waist" | "stomach" | "abdomenlower" | "abdomenupper"
        | "back" | "ribs" | "ribcage" | "spinelower" | "spineupper" | "spinemid" | "lowerspine"
        | "upperspine" => Part::Spine,
        "chest" | "upperchest" | "chestlower" | "chestupper" | "lowerchest" => Part::Chest,
        "neck" | "necklower" | "neckupper" | "necktwist" => Part::Neck,
        "head" => Part::Head,
        "jaw" => Part::Jaw,
        "eye" | "eyeball" if side.is_some() => Part::Eye,
        "clavicle" | "collar" | "collarbone" | "clav" => Part::Clavicle,
        "shoulder" | "shldr" => Part::Shoulder,
        "upperarm" | "uparm" | "armupper" | "bicep" => Part::UpperArm,
        "arm" => Part::Arm,
        "forearm" | "lowerarm" | "lowarm" | "armlower" | "elbow" => Part::LowerArm,
        "hand" | "wrist" => Part::Hand,
        "upperleg" | "upleg" | "thigh" | "legupper" | "hip" | "hips" => Part::UpperLeg,
        "leg" => Part::Leg,
        "lowerleg" | "lowleg" | "calf" | "shin" | "leglower" | "knee" => Part::LowerLeg,
        "foot" | "ankle" => Part::Foot,
        "toe" | "toes" | "toebase" | "ball" => Part::Toes,
        _ => return None,
    };
    Some((side, part, rank))
}

/// Finds the bones of a person. What was chosen by hand counts more than names.
pub fn map_bones(nodes: &[ModelNode], settings: &AvatarSettings) -> [Option<usize>; HUMAN_BONES] {
    use HumanBone::*;
    let mut bones = [None; HUMAN_BONES];
    let used: HashSet<usize> = nodes.iter().flat_map(|node| node.bones.clone()).collect();
    let mut named: Vec<Named> = nodes
        .iter()
        .enumerate()
        .filter_map(|(node, data)| {
            let (side, part, rank) = classify(&data.name)?;
            let is_helper = !used.is_empty() && !used.contains(&node);
            Some(Named {
                node,
                side,
                part,
                rank: rank * 2 + u32::from(is_helper),
            })
        })
        .collect();
    // Of equal ones, those higher in the hierarchy come first.
    named.sort_by_key(|named| (named.rank, named.node));
    let find = |part: Part, side: Option<Side>| {
        let mut found = named.iter().filter(|n| n.part == part && n.side == side);
        found.next().map(|named| named.node)
    };

    for (side, offset) in [(Side::Left, 0), (Side::Right, 1)] {
        let side = Some(side);
        let mut set = |bone: HumanBone, node: Option<usize>| bones[bone as usize + offset] = node;
        let clavicle = find(Part::Clavicle, side);
        let shoulder = find(Part::Shoulder, side);
        let (arm, upper) = (find(Part::Arm, side), find(Part::UpperArm, side));
        let lower = find(Part::LowerArm, side);
        // `Shoulder, Arm, Forearm` or `Clavicle, Shoulder, Elbow`.
        let upper_arm = upper.or(arm.filter(|_| lower.is_some()));
        let is_upper_arm = upper_arm.is_none() && (clavicle.is_some() || lower.is_some());
        set(
            LeftShoulder,
            clavicle.or(shoulder.filter(|_| !is_upper_arm)),
        );
        set(
            LeftUpperArm,
            upper_arm.or(shoulder.filter(|_| is_upper_arm)),
        );
        set(LeftLowerArm, lower.or(arm.filter(|_| upper.is_some())));
        set(LeftHand, find(Part::Hand, side));
        let (thigh, leg) = (find(Part::UpperLeg, side), find(Part::Leg, side));
        let shin = find(Part::LowerLeg, side);
        set(LeftUpperLeg, thigh.or(leg.filter(|_| shin.is_some())));
        set(LeftLowerLeg, shin.or(leg.filter(|_| thigh.is_some())));
        set(LeftFoot, find(Part::Foot, side));
        set(LeftToes, find(Part::Toes, side));
        set(LeftEye, find(Part::Eye, side));
        for finger in 0..5 {
            let mut joints: Vec<_> = named
                .iter()
                .filter_map(|named| match named.part {
                    Part::Finger(index, joint) if index == finger && named.side == side => {
                        Some((named.rank, joint, named.node))
                    }
                    _ => None,
                })
                .collect();
            joints.sort_unstable();
            let best = joints.first().map(|joint| joint.0);
            joints.retain(|joint| Some(joint.0) == best);
            joints.dedup_by_key(|joint| joint.1);
            let start = if offset == 0 {
                LEFT_FINGERS
            } else {
                RIGHT_FINGERS
            };
            for (joint, (.., node)) in joints.into_iter().take(3).enumerate() {
                bones[start + finger * 3 + joint] = Some(node);
            }
        }
    }

    let place = |bones: &[Option<usize>], bone: HumanBone| bones[bone as usize];
    let legs = place(&bones, LeftUpperLeg).zip(place(&bones, RightUpperLeg));
    let between_legs = legs.and_then(|(left, right)| common_parent(nodes, left, right));
    let spines = || {
        let parts = [Part::Spine, Part::Chest];
        named
            .iter()
            .filter(move |n| n.side.is_none() && parts.contains(&n.part))
    };
    let hips = find(Part::Hips, None).or_else(|| {
        // The lowest bone of the spine, or what both legs hang on.
        let below = between_legs.filter(|node| classify(&nodes[*node].name).is_some());
        below.or_else(|| spines().next().map(|named| named.node))
    });
    let hips = hips.or(between_legs);
    let arms = [LeftShoulder, LeftUpperArm].iter().find_map(|bone| {
        let left = place(&bones, *bone)?;
        let right = bones[*bone as usize + 1]?;
        common_parent(nodes, left, right)
    });
    let mut neck = find(Part::Neck, None);
    let mut head = find(Part::Head, None);
    if head.is_none()
        && let Some(arms) = arms
    {
        // Rigify calls neck and head `spine`, too.
        let above: Vec<usize> = spines()
            .map(|named| named.node)
            .filter(|node| *node != arms && is_below(nodes, *node, arms))
            .collect();
        head = above.iter().max().copied();
        neck = neck.or(above
            .iter()
            .min()
            .copied()
            .filter(|node| Some(*node) != head));
    }
    bones[Hips as usize] = hips;
    bones[Neck as usize] = neck;
    bones[Head as usize] = head;
    bones[Jaw as usize] = find(Part::Jaw, None);
    if let Some(hips) = hips {
        // Everything between the hips and the arms.
        let top = arms.or_else(|| neck.or(head).and_then(|node| nodes[node].parent));
        let mut spine = Vec::new();
        let mut current = top;
        while let Some(node) = current.filter(|node| *node != hips) {
            spine.push(node);
            current = nodes[node].parent;
        }
        let is_complete = current == Some(hips);
        spine.reverse();
        // Objects without a name of their own can be in between.
        let named: Vec<usize> = spine
            .iter()
            .copied()
            .filter(|node| {
                matches!(
                    classify(&nodes[*node].name),
                    Some((None, Part::Spine | Part::Chest, _))
                )
            })
            .collect();
        let spine = if named.is_empty() { spine } else { named };
        let spine = if is_complete && !spine.is_empty() {
            spine
        } else {
            // The bones of the spine hang on helpers.
            let nodes = spines().map(|named| named.node);
            let other: Vec<usize> = nodes
                .filter(|node| ![Some(hips), neck, head].contains(&Some(*node)))
                .collect();
            other
        };
        match spine[..] {
            [] => {}
            [one] => bones[Spine as usize] = Some(one),
            [one, two] => {
                bones[Spine as usize] = Some(one);
                bones[Chest as usize] = Some(two);
            }
            [one, .., last] => {
                bones[Spine as usize] = Some(one);
                bones[Chest as usize] = Some(spine[spine.len() / 2]);
                bones[UpperChest as usize] = Some(last);
            }
        }
    }

    for (bone, name) in &settings.bones {
        bones[*bone as usize] = nodes.iter().position(|node| node.name == *name);
    }
    bones
}

/// The closest object above two others.
fn common_parent(nodes: &[ModelNode], a: usize, b: usize) -> Option<usize> {
    let above = |node: usize| std::iter::successors(nodes[node].parent, |n| nodes[*n].parent);
    let other: Vec<usize> = above(b).collect();
    above(a).find(|node| other.contains(node))
}

fn is_below(nodes: &[ModelNode], node: usize, other: usize) -> bool {
    std::iter::successors(Some(node), |node| nodes[*node].parent).any(|node| node == other)
}

/// Bones whose place in the hierarchy does not fit, for example an arm that does not hang on
/// the hips.
pub fn misplaced_bones(avatar: &Avatar) -> Vec<HumanBone> {
    let is_above = |above: usize, node: usize| {
        let mut nodes = std::iter::successors(Some(node), |node| avatar.nodes[*node].parent);
        nodes.any(|node| node == above)
    };
    let fits = |bone: HumanBone, node: usize| {
        let mut parent = bone.parent();
        while let Some(above) = parent {
            if let Some(above) = avatar.bones[above as usize] {
                return is_above(above, node) && above != node;
            }
            parent = above.parent();
        }
        true
    };
    HumanBone::ALL
        .into_iter()
        .filter(|bone| avatar.bones[*bone as usize].is_some_and(|node| !fits(*bone, node)))
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use glam::vec3;

    use super::*;

    /// Lines such as `Arm > Hand` with the place of the last one relative to the one before.
    fn skeleton(lines: &[(&str, Option<&str>, Vec3)]) -> Vec<ModelNode> {
        let mut nodes: Vec<ModelNode> = Vec::new();
        for (name, parent, place) in lines {
            let parent = parent.map(|parent| nodes.iter().position(|n| n.name == parent).unwrap());
            nodes.push(ModelNode {
                name: (*name).to_owned(),
                parent,
                position: *place,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
                is_bone: true,
                ..ModelNode::default()
            });
        }
        nodes
    }

    /// The names of a skeleton: root, hips, three of the spine, neck and head, then for a
    /// side shoulder, upper arm, lower arm, hand, thumb, index finger, thigh, shin, foot, toes.
    fn person(
        root: &str,
        middle: [&str; 6],
        side: impl Fn(&str, bool) -> String,
        parts: [&str; 10],
    ) -> Vec<ModelNode> {
        let [hips, spine, chest, upper, neck, head] = middle;
        let mut lines: Vec<(String, Option<String>, Vec3)> = vec![
            (root.into(), None, Vec3::ZERO),
            (hips.into(), Some(root.into()), vec3(0.0, 1.0, 0.0)),
            (spine.into(), Some(hips.into()), vec3(0.0, 0.1, 0.0)),
            (chest.into(), Some(spine.into()), vec3(0.0, 0.1, 0.0)),
            (upper.into(), Some(chest.into()), vec3(0.0, 0.1, 0.0)),
            (neck.into(), Some(upper.into()), vec3(0.0, 0.2, 0.0)),
            (head.into(), Some(neck.into()), vec3(0.0, 0.1, 0.0)),
        ];
        for is_left in [true, false] {
            let sign = if is_left { -1.0 } else { 1.0 };
            let names = parts.map(|part| side(part, is_left));
            let [
                shoulder,
                arm,
                fore,
                hand,
                thumb,
                index,
                thigh,
                shin,
                foot,
                toes,
            ] = names;
            let mut add = |name: &String, parent: &str, place: [f32; 3]| {
                let [x, y, z] = place;
                lines.push((name.clone(), Some(parent.to_owned()), vec3(x * sign, y, z)));
            };
            add(&shoulder, upper, [0.05, 0.15, 0.0]);
            // An A-pose.
            add(&arm, &shoulder, [0.1, 0.0, 0.0]);
            add(&fore, &arm, [0.2, -0.2, 0.0]);
            add(&hand, &fore, [0.18, -0.18, 0.05]);
            add(&thumb, &hand, [0.02, -0.02, 0.05]);
            add(&index, &hand, [0.07, -0.07, 0.0]);
            add(&thigh, hips, [0.1, -0.05, 0.0]);
            add(&shin, &thigh, [0.02, -0.45, 0.0]);
            add(&foot, &shin, [0.0, -0.45, -0.02]);
            add(&toes, &foot, [0.0, -0.05, 0.15]);
        }
        let lines: Vec<_> = lines
            .iter()
            .map(|(name, parent, place)| (name.as_str(), parent.as_deref(), *place))
            .collect();
        skeleton(&lines)
    }

    /// As from Mixamo.
    pub(crate) fn mixamo() -> Vec<ModelNode> {
        let name = |part: &str, left: bool| {
            format!("mixamorig:{}{part}", if left { "Left" } else { "Right" })
        };
        let middle = ["Hips", "Spine", "Spine1", "Spine2", "Neck", "Head"];
        let middle = middle.map(|name| format!("mixamorig:{name}"));
        let parts = [
            "Shoulder",
            "Arm",
            "ForeArm",
            "Hand",
            "HandThumb1",
            "HandIndex1",
            "UpLeg",
            "Leg",
            "Foot",
            "ToeBase",
        ];
        person("Hero", middle.each_ref().map(String::as_str), name, parts)
    }

    /// As in the engine of another company.
    pub(crate) fn unreal() -> Vec<ModelNode> {
        let name = |part: &str, left: bool| format!("{part}_{}", if left { "l" } else { "r" });
        let middle = [
            "pelvis", "spine_01", "spine_02", "spine_03", "neck_01", "head",
        ];
        let parts = [
            "clavicle", "upperarm", "lowerarm", "hand", "thumb_01", "index_01", "thigh", "calf",
            "foot", "ball",
        ];
        person("root", middle, name, parts)
    }

    fn check(nodes: &[ModelNode], expected: &[(HumanBone, &str)]) {
        let bones = map_bones(nodes, &AvatarSettings::default());
        for (bone, name) in expected {
            let found = bones[*bone as usize].map(|node| nodes[node].name.as_str());
            assert_eq!(found, Some(*name), "{bone:?}");
        }
        let missing = HumanBone::ALL.into_iter();
        let missing: Vec<_> = missing
            .filter(|bone| bone.is_required() && bones[*bone as usize].is_none())
            .collect();
        assert_eq!(missing, []);
    }

    #[test]
    fn names_become_words() {
        assert_eq!(
            words("mixamorig:LeftForeArm"),
            ["mixamorig", "left", "fore", "arm"]
        );
        assert_eq!(words("DEF-f_index.01.L"), ["def", "f", "index", "01", "l"]);
        assert_eq!(
            words("Bip001 L Finger01"),
            ["bip", "001", "l", "finger", "01"]
        );
        assert_eq!(words("lThighBend"), ["l", "thigh", "bend"]);
    }

    #[test]
    fn skeletons_of_other_programs_are_known() {
        use HumanBone::*;
        check(
            &mixamo(),
            &[
                (Hips, "mixamorig:Hips"),
                (Spine, "mixamorig:Spine"),
                (UpperChest, "mixamorig:Spine2"),
                (LeftShoulder, "mixamorig:LeftShoulder"),
                (LeftUpperArm, "mixamorig:LeftArm"),
                (RightLowerArm, "mixamorig:RightForeArm"),
                (RightUpperLeg, "mixamorig:RightUpLeg"),
                (LeftLowerLeg, "mixamorig:LeftLeg"),
                (LeftToes, "mixamorig:LeftToeBase"),
                (LeftThumbProximal, "mixamorig:LeftHandThumb1"),
                (RightIndexProximal, "mixamorig:RightHandIndex1"),
            ],
        );
        check(
            &unreal(),
            &[
                (Hips, "pelvis"),
                (Chest, "spine_02"),
                (LeftShoulder, "clavicle_l"),
                (LeftLowerLeg, "calf_l"),
                (RightToes, "ball_r"),
            ],
        );
        let side = |part: &str, left: bool| format!("{part}.{}", if left { "L" } else { "R" });
        let rigify = [
            "DEF-spine",
            "DEF-spine.001",
            "DEF-spine.002",
            "DEF-spine.003",
            "DEF-spine.004",
            "DEF-spine.006",
        ];
        let parts = [
            "DEF-shoulder",
            "DEF-upper_arm",
            "DEF-forearm",
            "DEF-hand",
            "DEF-thumb.01",
            "DEF-f_index.01",
            "DEF-thigh",
            "DEF-shin",
            "DEF-foot",
            "DEF-toe",
        ];
        check(
            &person("rig", rigify, side, parts),
            &[
                (Hips, "DEF-spine"),
                (Spine, "DEF-spine.001"),
                (UpperChest, "DEF-spine.003"),
                (Neck, "DEF-spine.004"),
                (Head, "DEF-spine.006"),
                (LeftUpperArm, "DEF-upper_arm.L"),
                (RightIndexProximal, "DEF-f_index.01.R"),
            ],
        );
        let side = |part: &str, left: bool| format!("{part}_{}", if left { "L" } else { "R" });
        let middle = ["Hips", "Spine_01", "Spine_02", "Spine_03", "Neck", "Head"];
        let parts = [
            "Clavicle",
            "Shoulder",
            "Elbow",
            "Hand",
            "Thumb_01",
            "IndexFinger_01",
            "UpperLeg",
            "LowerLeg",
            "Ankle",
            "Ball",
        ];
        check(
            &person("Root", middle, side, parts),
            &[
                (LeftShoulder, "Clavicle_L"),
                (LeftUpperArm, "Shoulder_L"),
                (LeftLowerArm, "Elbow_L"),
                (RightFoot, "Ankle_R"),
                (LeftIndexProximal, "IndexFinger_01_L"),
            ],
        );
        let side =
            |part: &str, left: bool| format!("Bip001 {} {part}", if left { "L" } else { "R" });
        let middle = [
            "Bip001 Pelvis",
            "Bip001 Spine",
            "Bip001 Spine1",
            "Bip001 Spine2",
            "Bip001 Neck",
            "Bip001 Head",
        ];
        let parts = [
            "Clavicle", "UpperArm", "Forearm", "Hand", "Finger0", "Finger1", "Thigh", "Calf",
            "Foot", "Toe0",
        ];
        check(
            &person("Bip001", middle, side, parts),
            &[
                (LeftThumbProximal, "Bip001 L Finger0"),
                (RightIndexProximal, "Bip001 R Finger1"),
            ],
        );
    }

    #[test]
    fn helpers_are_left_out() {
        let mut nodes = unreal();
        let arm = nodes.iter().position(|n| n.name == "upperarm_l");
        for name in ["upperarm_twist_01_l", "ik_hand_l"] {
            nodes.push(ModelNode {
                name: name.to_owned(),
                parent: arm,
                ..ModelNode::default()
            });
        }
        check(&nodes, &[(HumanBone::LeftHand, "hand_l")]);
        // What was chosen by hand counts.
        let mut settings = AvatarSettings::default();
        settings.bones.insert(HumanBone::Neck, String::new());
        settings.bones.insert(HumanBone::Jaw, "head".to_owned());
        let bones = map_bones(&nodes, &settings);
        assert_eq!(bones[HumanBone::Neck as usize], None);
        assert_eq!(
            bones[HumanBone::Jaw as usize],
            bones[HumanBone::Head as usize]
        );
    }

    #[test]
    fn persons_stand_in_a_t_pose() {
        use HumanBone::*;
        let nodes = mixamo();
        let paths = nodes.iter().map(|node| node.name.clone()).collect();
        let avatar = Avatar::new(&nodes, paths, &AvatarSettings::default()).unwrap();
        assert!(avatar.body.angle_between(Quat::IDENTITY) < 1e-3);
        let place = |bone| avatar.place(bone).unwrap();
        let arm = (place(LeftHand) - place(LeftUpperArm)).normalize();
        assert!((arm - Vec3::NEG_X).length() < 1e-3, "{arm}");
        let leg = (place(RightFoot) - place(RightUpperLeg)).normalize();
        assert!((leg - Vec3::NEG_Y).length() < 1e-3, "{leg}");
        // The feet are not turned.
        let foot = avatar.bones[RightFoot as usize].unwrap();
        assert!(avatar.rotation(foot).angle_between(Quat::IDENTITY) < 1e-3);
        assert_eq!(misplaced_bones(&avatar), []);
        let settings = AvatarSettings {
            pose: AvatarPose::Model,
            ..AvatarSettings::default()
        };
        let paths = nodes.iter().map(|node| node.name.clone()).collect();
        let avatar = Avatar::new(&nodes, paths, &settings).unwrap();
        assert!(avatar.place(LeftHand).unwrap().y < 1.1);

        let error = Avatar::new(&nodes[..5], vec![String::new(); 5], &settings);
        assert!(error.unwrap_err().0.contains(&Head));
    }
}
