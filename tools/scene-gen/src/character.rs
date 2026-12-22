//! The scene `characters` (`README.md`, "The characters"): the walker, a skinned character of 64
//! joints with three clips, the content `lactose-presentation`'s pose is proven on. Every byte
//! is a function of the constants below and of nothing `Field` holds.

use std::collections::BTreeMap;

use lactose_anim::{BonePose, Clip, Condition, Phase, State, StateKey, StateMachine, Transition};
use lactose_asset_api::{AssetId, AssetRef, CookedAsset};
use lactose_cook::{Published, clip_asset, clip_samples, cook_in_memory, state_machine_asset};
use lactose_core::Result;
use lactose_math::{Quat, Scalar, Vec3};

use crate::Source;
use crate::json::Json;
use crate::wall::{bounds, digest};

/// The scene's name in `SCENES`.
pub(crate) const NAME: &str = "characters";

/// The walker's sources' path below the sources, without the ending.
const STEM: &str = "characters/walker";

/// The walker's base colour, linear: each factor the `f32` nearest the value whose sRGB encoding
/// is a byte, 225, 188 and 165, so that every device rounds its G-buffer texel to that byte and
/// none stands at a half between two (`README.md`, "The characters").
const SKIN: [f32; 3] = [0.752_942_2, 0.502_886_5, 0.376_262_13];

/// A joint as the constants state it: name, parent, translation, turn about x, and role.
type JointSource = (&'static str, Option<u16>, [f64; 3], f64, Option<&'static str>);

/// Each joint, parents first: its name, its parent, its rest translation in its parent's space,
/// in metres, its rest turn about its own x axis, in radians, and its role where the cook's
/// mark names one. The character stands on y = 0 facing +z, its left along +x.
const JOINTS: [JointSource; 64] = [
    ("hips", None, [0.0, 1.0, 0.0], 0.0, Some("hips")),
    ("spine_0", Some(0), [0.0, 0.125, 0.0], 0.0, Some("spine")),
    ("spine_1", Some(1), [0.0, 0.125, 0.0], 0.0625, None),
    ("chest", Some(2), [0.0, 0.125, 0.0], -0.0625, None),
    ("neck", Some(3), [0.0, 0.1875, 0.0], 0.125, None),
    ("head", Some(4), [0.0, 0.125, 0.0], -0.125, Some("head")),
    ("jaw", Some(5), [0.0, -0.03125, 0.0625], 0.0, None),
    ("eye_left", Some(5), [0.03125, 0.0625, 0.0625], 0.0, None),
    ("eye_right", Some(5), [-0.03125, 0.0625, 0.0625], 0.0, None),
    ("clavicle_left", Some(3), [0.0625, 0.125, 0.0], 0.0, None),
    ("upper_arm_left", Some(9), [0.125, 0.0, 0.0], 0.0, None),
    ("forearm_left", Some(10), [0.25, 0.0, 0.0], 0.0, None),
    ("hand_left", Some(11), [0.25, 0.0, 0.0], 0.0, Some("hand_left")),
    ("finger_0_0_left", Some(12), [0.0625, 0.0, 0.03125], 0.0, None),
    ("finger_0_1_left", Some(13), [0.03125, 0.0, 0.0], 0.0, None),
    ("finger_0_2_left", Some(14), [0.03125, 0.0, 0.0], 0.0, None),
    ("finger_1_0_left", Some(12), [0.0625, 0.0, 0.015625], 0.0, None),
    ("finger_1_1_left", Some(16), [0.03125, 0.0, 0.0], 0.0, None),
    ("finger_1_2_left", Some(17), [0.03125, 0.0, 0.0], 0.0, None),
    ("finger_2_0_left", Some(12), [0.0625, 0.0, 0.0], 0.0, None),
    ("finger_2_1_left", Some(19), [0.03125, 0.0, 0.0], 0.0, None),
    ("finger_2_2_left", Some(20), [0.03125, 0.0, 0.0], 0.0, None),
    ("finger_3_0_left", Some(12), [0.0625, 0.0, -0.015625], 0.0, None),
    ("finger_3_1_left", Some(22), [0.03125, 0.0, 0.0], 0.0, None),
    ("finger_3_2_left", Some(23), [0.03125, 0.0, 0.0], 0.0, None),
    ("finger_4_0_left", Some(12), [0.0625, 0.0, -0.03125], 0.0, None),
    ("finger_4_1_left", Some(25), [0.03125, 0.0, 0.0], 0.0, None),
    ("finger_4_2_left", Some(26), [0.03125, 0.0, 0.0], 0.0, None),
    ("clavicle_right", Some(3), [-0.0625, 0.125, 0.0], 0.0, None),
    ("upper_arm_right", Some(28), [-0.125, 0.0, 0.0], 0.0, None),
    ("forearm_right", Some(29), [-0.25, 0.0, 0.0], 0.0, None),
    ("hand_right", Some(30), [-0.25, 0.0, 0.0], 0.0, Some("hand_right")),
    ("finger_0_0_right", Some(31), [-0.0625, 0.0, 0.03125], 0.0, None),
    ("finger_0_1_right", Some(32), [-0.03125, 0.0, 0.0], 0.0, None),
    ("finger_0_2_right", Some(33), [-0.03125, 0.0, 0.0], 0.0, None),
    ("finger_1_0_right", Some(31), [-0.0625, 0.0, 0.015625], 0.0, None),
    ("finger_1_1_right", Some(35), [-0.03125, 0.0, 0.0], 0.0, None),
    ("finger_1_2_right", Some(36), [-0.03125, 0.0, 0.0], 0.0, None),
    ("finger_2_0_right", Some(31), [-0.0625, 0.0, 0.0], 0.0, None),
    ("finger_2_1_right", Some(38), [-0.03125, 0.0, 0.0], 0.0, None),
    ("finger_2_2_right", Some(39), [-0.03125, 0.0, 0.0], 0.0, None),
    ("finger_3_0_right", Some(31), [-0.0625, 0.0, -0.015625], 0.0, None),
    ("finger_3_1_right", Some(41), [-0.03125, 0.0, 0.0], 0.0, None),
    ("finger_3_2_right", Some(42), [-0.03125, 0.0, 0.0], 0.0, None),
    ("finger_4_0_right", Some(31), [-0.0625, 0.0, -0.03125], 0.0, None),
    ("finger_4_1_right", Some(44), [-0.03125, 0.0, 0.0], 0.0, None),
    ("finger_4_2_right", Some(45), [-0.03125, 0.0, 0.0], 0.0, None),
    ("thigh_left", Some(0), [0.09375, -0.0625, 0.0], 0.0, None),
    ("shin_left", Some(47), [0.0, -0.4375, 0.0], 0.0, None),
    ("foot_left", Some(48), [0.0, -0.4375, 0.0], 0.0, Some("foot_left")),
    ("toe_left", Some(49), [0.0, -0.03125, 0.125], 0.0, None),
    ("thigh_right", Some(0), [-0.09375, -0.0625, 0.0], 0.0, None),
    ("shin_right", Some(51), [0.0, -0.4375, 0.0], 0.0, None),
    ("foot_right", Some(52), [0.0, -0.4375, 0.0], 0.0, Some("foot_right")),
    ("toe_right", Some(53), [0.0, -0.03125, 0.125], 0.0, None),
    ("tail_0", Some(0), [0.0, 0.0, -0.125], 0.25, None),
    ("tail_1", Some(55), [0.0, 0.0, -0.0625], 0.125, None),
    ("tail_2", Some(56), [0.0, 0.0, -0.0625], 0.125, None),
    ("tail_3", Some(57), [0.0, 0.0, -0.0625], 0.125, None),
    ("tail_4", Some(58), [0.0, 0.0, -0.0625], 0.125, None),
    ("tail_5", Some(59), [0.0, 0.0, -0.0625], 0.125, None),
    ("tail_6", Some(60), [0.0, 0.0, -0.0625], 0.125, None),
    ("tail_7", Some(61), [0.0, 0.0, -0.0625], 0.125, None),
    ("tail_8", Some(62), [0.0, 0.0, -0.0625], 0.125, None),
];

/// The keys a second: at 60 ticks a second a key interval is two ticks.
const KEYS_PER_SECOND: u32 = 30;

/// The ticks a key interval lasts, at 60 Hz.
const TICKS_PER_INTERVAL: u32 = 2;

/// A channel of a clip: its joint, the axis of its own space it turns about (0 for x, 1 for y,
/// 2 for z), and its angle's terms, each `(amplitude, cycles, phase)`: at the clip's time `u`,
/// 0 at its first key and 1 at its last, the angle is the sum of
/// `amplitude * sin(2 pi * cycles * u + phase)`, in radians, after the joint's rest turn.
type Wave = (u16, usize, &'static [(f64, f64, f64)]);

/// Each clip: its name, whether it loops, its length in key intervals, and its channels.
const CLIPS: [(&str, bool, u32, &[Wave]); 3] = [
    (
        "idle",
        true,
        60,
        &[
            (1, 0, &[(0.03125, 1.0, 0.0)]),
            (3, 0, &[(0.03125, 1.0, 0.5)]),
            (5, 1, &[(0.125, 1.0, 0.0), (0.0625, 2.0, 0.0)]),
            (10, 2, &[(0.0625, 1.0, 0.0)]),
            (29, 2, &[(-0.0625, 1.0, 0.0)]),
            (55, 1, &[(0.25, 1.0, 0.0)]),
            (56, 1, &[(0.25, 1.0, -0.25)]),
            (57, 1, &[(0.25, 1.0, -0.5)]),
            (58, 1, &[(0.25, 1.0, -0.75)]),
            (59, 1, &[(0.25, 1.0, -1.0)]),
            (60, 1, &[(0.25, 1.0, -1.25)]),
            (61, 1, &[(0.25, 1.0, -1.5)]),
            (62, 1, &[(0.25, 1.0, -1.75)]),
            (63, 1, &[(0.25, 1.0, -2.0)]),
        ],
    ),
    (
        "walk",
        true,
        30,
        &[
            (0, 1, &[(0.0625, 1.0, 0.0)]),
            (2, 1, &[(-0.0625, 1.0, 0.0)]),
            (10, 0, &[(-0.375, 1.0, 0.0)]),
            (29, 0, &[(0.375, 1.0, 0.0)]),
            (47, 0, &[(0.5, 1.0, 0.0)]),
            (48, 0, &[(0.25, 1.0, 1.5), (0.125, 2.0, 0.0)]),
            (51, 0, &[(-0.5, 1.0, 0.0)]),
            (52, 0, &[(-0.25, 1.0, 1.5), (0.125, 2.0, 0.0)]),
            (55, 1, &[(0.125, 2.0, 0.0)]),
            (57, 1, &[(0.125, 2.0, -0.5)]),
            (59, 1, &[(0.125, 2.0, -1.0)]),
            (61, 1, &[(0.125, 2.0, -1.5)]),
            (63, 1, &[(0.125, 2.0, -2.0)]),
        ],
    ),
    (
        "wave",
        false,
        45,
        &[
            (2, 1, &[(0.0625, 0.5, 0.0)]),
            (29, 2, &[(-1.25, 0.5, 0.0)]),
            (30, 1, &[(0.5, 3.0, 0.0)]),
            (31, 2, &[(0.25, 3.0, 0.5)]),
        ],
    ),
];

/// The state machine's transitions in priority order, each its one condition: from `idle`
/// (state 0) to `walk` (1) while flag 0, "walking", is set and back when it is clear; from
/// `idle` to `wave` (2) on trigger 0, "wave", and back when the wave has played out. The
/// states are the clips, in `CLIPS`' order.
const TRANSITIONS: [(u16, u16, Condition); 4] = [
    (0, 1, Condition::Flag { bit: 0, set: true }),
    (1, 0, Condition::Flag { bit: 0, set: false }),
    (0, 2, Condition::Trigger(0)),
    (2, 0, Condition::Finished),
];

/// The ticks each of the machine's transitions blends over.
const BLEND_TICKS: u16 = 8;

/// The rings of a joint's tube, along it, and the vertices of each ring, around it.
const RINGS: u16 = 8;
const AROUND: u16 = 8;

/// A tube's greatest radius, in metres; a shorter tube's is a quarter of its length.
const RADIUS: f64 = 0.0625;

/// The length of the top joint's tube, in metres, down from its pivot.
const TOP_TUBE: f64 = 0.125;

/// A joint of the walker, as its source writes it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct CharacterJoint {
    /// The node's name.
    pub name: &'static str,
    /// The parent joint's index, or `None` for the top joint.
    pub parent: Option<u16>,
    /// The rest translation in the parent's space, in metres.
    pub translation: [Scalar; 3],
    /// The rest rotation in the parent's space, `[x, y, z, w]`.
    pub rotation: [Scalar; 4],
}

/// A joint the cook's mark makes a bone of the sim skeleton.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MarkedJoint {
    /// The joint's index.
    pub joint: u16,
    /// The role the mark names, as the mark writes it: `hips`, `spine`, `head`, `hand_left`,
    /// `hand_right`, `foot_left` or `foot_right`.
    pub role: &'static str,
}

/// A clip of the walker, as its source writes it.
#[derive(Clone, PartialEq, Debug)]
pub struct CharacterClip {
    /// The animation's name, the cooked render clip's.
    pub name: &'static str,
    /// Whether the animation carries the looping mark.
    pub looping: bool,
    /// The clip's length in ticks at 60 Hz, two a key interval: the sim clip's
    /// `duration_ticks`.
    pub ticks: u32,
    /// The keys, at 30 a second from time zero, which every channel shares. A looping clip's
    /// last key is its first again.
    pub keys: u32,
    /// The channels, each a joint's rotation, in the source's order.
    pub channels: Vec<ClipChannel>,
}

/// A rotation channel of a clip.
#[derive(Clone, PartialEq, Debug)]
pub struct ClipChannel {
    /// The joint it turns.
    pub joint: u16,
    /// Its rotation at each key, `[x, y, z, w]`, in the joint's parent's space: the source
    /// writes each narrowed once to an `f32`.
    pub rotations: Vec<[Scalar; 4]>,
}

/// The walker (`README.md`, "The characters"): its joints, its marked joints and its clips as
/// values, its sources, and its sources cooked.
#[derive(Clone, PartialEq, Debug)]
pub struct Character {
    joints: Vec<CharacterJoint>,
    clips: Vec<CharacterClip>,
}

impl Character {
    /// The walker.
    #[must_use]
    pub fn walker() -> Self {
        let joints: Vec<CharacterJoint> = JOINTS
            .iter()
            .map(|&(name, parent, translation, turn, _)| CharacterJoint {
                name,
                parent,
                translation: translation.map(Scalar::from_f64),
                rotation: about(0, Scalar::from_f64(turn)),
            })
            .collect();
        let clips = CLIPS
            .iter()
            .map(|&(name, looping, intervals, waves)| {
                let keys = intervals + 1;
                let channels = waves
                    .iter()
                    .map(|&(joint, axis, terms)| {
                        let rest = joints[usize::from(joint)].rotation;
                        let mut rotations: Vec<[Scalar; 4]> = (0..keys)
                            .map(|key| {
                                let u = Scalar::from_u32(key) / Scalar::from_u32(intervals);
                                let mut angle = Scalar::ZERO;
                                for &(amplitude, cycles, phase) in terms {
                                    let at = Scalar::TAU * Scalar::from_f64(cycles) * u
                                        + Scalar::from_f64(phase);
                                    angle += Scalar::from_f64(amplitude) * at.sin();
                                }
                                multiply(rest, about(axis, angle))
                            })
                            .collect();
                        if looping {
                            // The closure is exact: the last key is the first's values again.
                            rotations[intervals as usize] = rotations[0];
                        }
                        ClipChannel { joint, rotations }
                    })
                    .collect();
                CharacterClip {
                    name,
                    looping,
                    ticks: intervals * TICKS_PER_INTERVAL,
                    keys,
                    channels,
                }
            })
            .collect();
        Self { joints, clips }
    }

    /// The joints, parents first: the render skeleton's order.
    #[must_use]
    pub fn joints(&self) -> &[CharacterJoint] {
        &self.joints
    }

    /// The seven marked joints in the sim skeleton's bone order, the cook's preorder of the
    /// marked nodes.
    #[must_use]
    pub fn marked(&self) -> Vec<MarkedJoint> {
        // The joints are listed parents first, each subtree after its parent and before the
        // next sibling's, so index order is the preorder.
        (0u16..)
            .zip(JOINTS)
            .filter_map(|(joint, (_, _, _, _, role))| role.map(|role| MarkedJoint { joint, role }))
            .collect()
    }

    /// The clips, in the source's order: `idle`, `walk` and `wave`.
    #[must_use]
    pub fn clips(&self) -> &[CharacterClip] {
        &self.clips
    }

    /// The walker's sources, in byte order of the paths: `characters/walker.bin` and
    /// `characters/walker.gltf`.
    #[must_use]
    pub fn sources(&self) -> Vec<Source> {
        let (text, buffer) = self.document();
        vec![
            Source { path: format!("{STEM}.bin"), bytes: buffer },
            Source { path: format!("{STEM}.gltf"), bytes: text },
        ]
    }

    /// The walker's sources cooked by `lactose_cook::cook_in_memory`, the code RICOTTA runs
    /// on the directory `cargo xtask scene characters` writes: each asset with the cook's
    /// name, ID and version, in the cook's order. Nothing is decoded here.
    pub fn cook(&self) -> Result<Vec<(Published, CookedAsset)>> {
        let held: BTreeMap<String, Vec<u8>> =
            self.sources().into_iter().map(|source| (source.path, source.bytes)).collect();
        cook_in_memory(&held)
    }

    /// The walker's simulation assets (`README.md`, "The sim assets"), which no source holds:
    /// a sim clip for each clip, of its frames and its ticks, over the sim skeleton
    /// `Character::cook()` publishes, and the state machine over them, each encoded by
    /// `lactose_cook::clip_asset` or `lactose_cook::state_machine_asset` and named as a cook
    /// names an asset. In byte order of the names: `characters/walker.idle.clip`,
    /// `characters/walker.state-machine`, `characters/walker.walk.clip` and
    /// `characters/walker.wave.clip`.
    ///
    /// Built from the values alone: the skeleton's ID is its name's, and no cooked byte is
    /// read. A clip's samples are the poses of its joints at each frame, the rest translation
    /// with the channel's rotation where a channel turns the joint and the rest rotation
    /// where none does, composed onto the sim bones by `lactose_cook::clip_samples`.
    ///
    /// An error is the cook's refusal of a value, `InvalidData`, which the walker's values
    /// never meet: `tests/character.rs` builds them.
    pub fn sim_assets(&self) -> Result<Vec<(Published, CookedAsset)>> {
        let skeleton = AssetRef::new(AssetId::from_name(&format!("{STEM}.skeleton")));
        let parents: Vec<Option<usize>> =
            self.joints.iter().map(|joint| joint.parent.map(usize::from)).collect();
        let bones: Vec<usize> =
            self.marked().iter().map(|marked| usize::from(marked.joint)).collect();
        let bone_count = u8::try_from(bones.len()).expect("seven marked joints");
        let mut assets = Vec::with_capacity(self.clips.len() + 1);
        let mut states = Vec::with_capacity(self.clips.len());
        for clip in &self.clips {
            // A looping clip's closing key is its first again, which a looping sim clip's
            // wrap gives: its frames are the keys before it.
            let frames = clip.keys - u32::from(clip.looping);
            let mut turned: Vec<Option<&[[Scalar; 4]]>> = vec![None; self.joints.len()];
            for channel in &clip.channels {
                turned[usize::from(channel.joint)] = Some(&channel.rotations);
            }
            let mut poses = Vec::with_capacity(frames as usize * self.joints.len());
            for key in 0..frames as usize {
                for (joint, rotations) in self.joints.iter().zip(&turned) {
                    let [x, y, z, w] = rotations.map_or(joint.rotation, |rotations| rotations[key]);
                    let [tx, ty, tz] = joint.translation;
                    poses.push(BonePose::new(Vec3::new(tx, ty, tz), Quat::new(x, y, z, w)));
                }
            }
            let value = Clip {
                skeleton,
                duration_ticks: clip.ticks,
                frames,
                looping: clip.looping,
                bones: bone_count,
                samples: clip_samples(&parents, &bones, &poses)?,
                root: Vec::new(),
                events: Vec::new(),
            };
            let name = format!("{STEM}.{}.clip", clip.name);
            states.push(State {
                key: StateKey::from_name(clip.name),
                clip: AssetRef::new(AssetId::from_name(&name)),
                speed: Scalar::ONE,
                speed_param: None,
            });
            assets.push(published(name, clip_asset(&value)?));
        }
        let transitions = TRANSITIONS
            .iter()
            .map(|&(from, to, condition)| Transition {
                from: Some(from),
                to,
                conditions: vec![condition],
                blend_ticks: BLEND_TICKS,
                keep_phase: false,
                entry_phase: Phase::ZERO,
            })
            .collect();
        let machine = StateMachine { states, transitions, initial: 0 };
        assets.push(published(format!("{STEM}.state-machine"), state_machine_asset(&machine)?));
        assets.sort_by(|(a, _), (b, _)| a.name.cmp(&b.name));
        Ok(assets)
    }

    /// Each joint's rest in the source's root space: its rotation and its translation.
    fn world(&self) -> Vec<([Scalar; 4], [Scalar; 3])> {
        let mut world: Vec<([Scalar; 4], [Scalar; 3])> = Vec::with_capacity(self.joints.len());
        for joint in &self.joints {
            world.push(match joint.parent {
                None => (joint.rotation, joint.translation),
                Some(parent) => {
                    let (rotation, translation) = world[usize::from(parent)];
                    let turned = rotate(rotation, joint.translation);
                    (
                        multiply(rotation, joint.rotation),
                        [0, 1, 2].map(|axis| translation[axis] + turned[axis]),
                    )
                }
            });
        }
        world
    }

    /// The tubes: for each joint, `RINGS` rings of `AROUND` vertices from its parent's pivot to
    /// its own at rest, or down `TOP_TUBE` from the top joint's.
    fn tubes(&self) -> Tubes {
        let world = self.world();
        let mut tubes = Tubes::default();
        for (joint, ((_, end), source)) in (0u8..).zip(world.iter().zip(&self.joints)) {
            let (start, parent) = match source.parent {
                Some(parent) => (world[usize::from(parent)].1, Some(parent as u8)),
                None => (sub(*end, [Scalar::ZERO, Scalar::from_f64(TOP_TUBE), Scalar::ZERO]), None),
            };
            let along = sub(*end, start);
            let length = dot(along, along).sqrt();
            let radius = Scalar::from_f64(RADIUS).min(length * Scalar::from_f64(0.25));
            let direction = along.map(|c| c / length);
            let reference = if direction[1].abs() < Scalar::from_f64(0.9) {
                [Scalar::ZERO, Scalar::ONE, Scalar::ZERO]
            } else {
                [Scalar::ONE, Scalar::ZERO, Scalar::ZERO]
            };
            let u = unit(cross(reference, direction));
            let v = cross(direction, u);
            let first = u16::try_from(tubes.positions.len()).expect("4,096 vertices");
            for ring in 0..RINGS {
                let s = Scalar::from_u32(u32::from(ring)) / Scalar::from_u32(u32::from(RINGS - 1));
                let centre = [0, 1, 2].map(|axis| start[axis] + along[axis] * s);
                // The joint's share grows from nothing at its parent's pivot to half at its
                // own; the top joint's tube is its own alone.
                let own = match parent {
                    Some(_) => (255 * ring / (2 * (RINGS - 1))) as u8,
                    None => 255,
                };
                for step in 0..AROUND {
                    let angle = Scalar::TAU * Scalar::from_u32(u32::from(step))
                        / Scalar::from_u32(u32::from(AROUND));
                    let (sin, cos) = angle.sin_cos();
                    let normal = [0, 1, 2].map(|axis| u[axis] * cos + v[axis] * sin);
                    let position = [0, 1, 2].map(|axis| centre[axis] + normal[axis] * radius);
                    tubes.positions.push(position.map(Scalar::to_f32));
                    tubes.normals.push(normal.map(Scalar::to_f32));
                    tubes.joints.push([joint, parent.unwrap_or(0), 0, 0]);
                    tubes.weights.push([own, 255 - own, 0, 0]);
                }
            }
            for ring in 0..RINGS - 1 {
                for step in 0..AROUND {
                    let next = (step + 1) % AROUND;
                    let at = |ring: u16, step: u16| first + ring * AROUND + step;
                    let [a, b, c, d] =
                        [at(ring, step), at(ring, next), at(ring + 1, next), at(ring + 1, step)];
                    tubes.indices.extend([a, b, c, a, c, d]);
                }
            }
        }
        tubes
    }

    /// Each joint's inverse bind matrix, column-major as glTF writes it: the inverse of its
    /// rest in the root space, computed in `Scalar` and narrowed once.
    fn inverse_binds(&self) -> Vec<[f32; 16]> {
        self.world()
            .into_iter()
            .map(|(rotation, translation)| {
                let inverse = conjugate(rotation);
                let moved = rotate(inverse, translation).map(|c| -c);
                let columns = [0, 1, 2].map(|axis| {
                    let mut basis = [Scalar::ZERO; 3];
                    basis[axis] = Scalar::ONE;
                    rotate(inverse, basis)
                });
                let mut matrix = [0.0; 16];
                for (column, values) in columns.iter().chain([&moved]).enumerate() {
                    for (row, value) in values.iter().enumerate() {
                        matrix[column * 4 + row] = value.to_f32();
                    }
                }
                matrix[15] = 1.0;
                matrix
            })
            .collect()
    }

    /// The glTF document's text and its buffer's bytes.
    fn document(&self) -> (Vec<u8>, Vec<u8>) {
        let tubes = self.tubes();
        let mut buffer = Buffer::default();
        let floats = |values: &mut dyn Iterator<Item = f32>| -> Vec<u8> {
            values.flat_map(f32::to_le_bytes).collect()
        };
        let (low, high) = bounds(&tubes.positions);
        let count = tubes.positions.len() as u64;
        let mut accessors = vec![
            buffer.accessor(
                &floats(&mut tubes.positions.iter().flatten().copied()),
                5126,
                count,
                "VEC3",
                vec![
                    ("min", Json::Array(low.map(Json::float).to_vec())),
                    ("max", Json::Array(high.map(Json::float).to_vec())),
                ],
            ),
            buffer.accessor(
                &floats(&mut tubes.normals.iter().flatten().copied()),
                5126,
                count,
                "VEC3",
                Vec::new(),
            ),
            buffer.accessor(&tubes.joints.concat(), 5121, count, "VEC4", Vec::new()),
            buffer.accessor(
                &tubes.weights.concat(),
                5121,
                count,
                "VEC4",
                vec![("normalized", Json::Bool(true))],
            ),
            buffer.accessor(
                &tubes.indices.iter().flat_map(|i| i.to_le_bytes()).collect::<Vec<u8>>(),
                5123,
                tubes.indices.len() as u64,
                "SCALAR",
                Vec::new(),
            ),
            buffer.accessor(
                &floats(&mut self.inverse_binds().iter().flatten().copied()),
                5126,
                self.joints.len() as u64,
                "MAT4",
                Vec::new(),
            ),
        ];
        let mut animations = Vec::with_capacity(self.clips.len());
        for clip in &self.clips {
            let times: Vec<f32> = (0..clip.keys)
                .map(|key| (Scalar::from_u32(key) / Scalar::from_u32(KEYS_PER_SECOND)).to_f32())
                .collect();
            let last = *times.last().expect("two keys at least");
            let input = accessors.len() as u64;
            accessors.push(buffer.accessor(
                &floats(&mut times.iter().copied()),
                5126,
                u64::from(clip.keys),
                "SCALAR",
                vec![
                    ("min", Json::Array(vec![Json::float(0.0)])),
                    ("max", Json::Array(vec![Json::float(last)])),
                ],
            ));
            let mut channels = Vec::with_capacity(clip.channels.len());
            let mut samplers = Vec::with_capacity(clip.channels.len());
            for (sampler, channel) in clip.channels.iter().enumerate() {
                let output = accessors.len() as u64;
                accessors.push(buffer.accessor(
                    &floats(&mut channel.rotations.iter().flatten().map(|c| c.to_f32())),
                    5126,
                    u64::from(clip.keys),
                    "VEC4",
                    Vec::new(),
                ));
                channels.push(Json::Object(vec![
                    ("sampler", Json::integer(sampler as u64)),
                    (
                        "target",
                        Json::Object(vec![
                            ("node", Json::integer(channel.joint)),
                            ("path", Json::string("rotation")),
                        ]),
                    ),
                ]));
                samplers.push(Json::Object(vec![
                    ("input", Json::integer(input)),
                    ("interpolation", Json::string("LINEAR")),
                    ("output", Json::integer(output)),
                ]));
            }
            let mut animation = vec![
                ("name", Json::string(clip.name)),
                ("channels", Json::Array(channels)),
                ("samplers", Json::Array(samplers)),
            ];
            if clip.looping {
                animation.push((
                    "extras",
                    mark("clip", Json::Object(vec![("looping", Json::Bool(true))])),
                ));
            }
            animations.push(Json::Object(animation));
        }
        let numbers = |values: &[Scalar]| {
            Json::Array(values.iter().map(|value| Json::Number(value.to_f64())).collect())
        };
        let mesh_node = self.joints.len() as u64;
        let mut nodes: Vec<Json> = (0u16..)
            .zip(&self.joints)
            .map(|(index, joint)| {
                let children: Vec<Json> = (0u16..)
                    .zip(&self.joints)
                    .filter(|(_, child)| child.parent == Some(index))
                    .map(|(child, _)| Json::integer(child))
                    .collect();
                let mut node = vec![("name", Json::string(joint.name))];
                if !children.is_empty() {
                    node.push(("children", Json::Array(children)));
                }
                node.push(("translation", numbers(&joint.translation)));
                node.push(("rotation", numbers(&joint.rotation)));
                if let (_, _, _, _, Some(role)) = JOINTS[usize::from(index)] {
                    let role = Json::Object(vec![("role", Json::string(role))]);
                    node.push(("extras", mark("bone", role)));
                }
                Json::Object(node)
            })
            .collect();
        nodes.push(Json::Object(vec![
            ("name", Json::string("walker")),
            ("mesh", Json::integer(0u32)),
            ("skin", Json::integer(0u32)),
        ]));
        let primitive = Json::Object(vec![
            (
                "attributes",
                Json::Object(vec![
                    ("POSITION", Json::integer(0u32)),
                    ("NORMAL", Json::integer(1u32)),
                    ("JOINTS_0", Json::integer(2u32)),
                    ("WEIGHTS_0", Json::integer(3u32)),
                ]),
            ),
            ("indices", Json::integer(4u32)),
            ("material", Json::integer(0u32)),
            ("mode", Json::integer(4u32)),
        ]);
        let material = Json::Object(vec![
            ("name", Json::string("skin")),
            (
                "pbrMetallicRoughness",
                Json::Object(vec![
                    (
                        "baseColorFactor",
                        Json::Array(vec![
                            Json::float(SKIN[0]),
                            Json::float(SKIN[1]),
                            Json::float(SKIN[2]),
                            Json::float(1.0),
                        ]),
                    ),
                    ("metallicFactor", Json::float(0.0)),
                    ("roughnessFactor", Json::float(0.75)),
                ]),
            ),
            ("alphaMode", Json::string("OPAQUE")),
            ("doubleSided", Json::Bool(false)),
        ]);
        let joints = (0..mesh_node).map(Json::Integer).collect();
        let file = format!("{STEM}.bin");
        let file = file.rsplit('/').next().expect("a file name");
        let document = Json::Object(vec![
            ("asset", Json::Object(vec![("version", Json::string("2.0"))])),
            ("scene", Json::integer(0u32)),
            (
                "scenes",
                Json::Array(vec![Json::Object(vec![(
                    "nodes",
                    Json::Array(vec![Json::integer(0u32), Json::Integer(mesh_node)]),
                )])]),
            ),
            ("nodes", Json::Array(nodes)),
            (
                "skins",
                Json::Array(vec![Json::Object(vec![
                    ("joints", Json::Array(joints)),
                    ("inverseBindMatrices", Json::integer(5u32)),
                ])]),
            ),
            (
                "meshes",
                Json::Array(vec![Json::Object(vec![
                    ("name", Json::string("walker")),
                    ("primitives", Json::Array(vec![primitive])),
                ])]),
            ),
            ("materials", Json::Array(vec![material])),
            ("animations", Json::Array(animations)),
            ("accessors", Json::Array(accessors)),
            ("bufferViews", Json::Array(buffer.views)),
            (
                "buffers",
                Json::Array(vec![Json::Object(vec![
                    ("uri", Json::string(file)),
                    ("byteLength", Json::integer(buffer.bytes.len() as u64)),
                ])]),
            ),
        ]);
        (document.text().into_bytes(), buffer.bytes)
    }
}

/// The digest of each source, by its path, in byte order (`README.md`, "Digests"). The
/// scene's values are not digested: they are the constants above.
pub(crate) fn digests() -> Vec<(String, u64)> {
    Character::walker()
        .sources()
        .into_iter()
        .map(|source| (source.path.clone(), digest(&source.path, &source.bytes)))
        .collect()
}

/// The walker's mesh before it is written: each vertex's position, normal, joints and weight
/// bytes, and the triangles.
#[derive(Default)]
struct Tubes {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    joints: Vec<[u8; 4]>,
    weights: Vec<[u8; 4]>,
    indices: Vec<u16>,
}

/// The one buffer and its views, each view starting on a four-byte boundary.
#[derive(Default)]
struct Buffer {
    bytes: Vec<u8>,
    views: Vec<Json>,
}

impl Buffer {
    /// An accessor of `count` elements of `kind` over `bytes`, given a view of their own.
    fn accessor(
        &mut self,
        bytes: &[u8],
        component: u32,
        count: u64,
        kind: &str,
        extra: Vec<(&'static str, Json)>,
    ) -> Json {
        let at = self.bytes.len();
        self.bytes.extend_from_slice(bytes);
        self.bytes.resize(self.bytes.len().next_multiple_of(4), 0);
        self.views.push(Json::Object(vec![
            ("buffer", Json::integer(0u32)),
            ("byteOffset", Json::integer(at as u64)),
            ("byteLength", Json::integer(bytes.len() as u64)),
        ]));
        let mut accessor = vec![
            ("bufferView", Json::integer((self.views.len() - 1) as u64)),
            ("componentType", Json::integer(component)),
            ("count", Json::Integer(count)),
            ("type", Json::string(kind)),
        ];
        accessor.extend(extra);
        Json::Object(accessor)
    }
}

/// `cooked` under `name`, as a cook publishes an asset: with the ID the name hashes to and
/// the cooked asset's version.
fn published(name: String, cooked: CookedAsset) -> (Published, CookedAsset) {
    let id = AssetId::from_name(&name);
    (Published { name, id, version: cooked.version() }, cooked)
}

/// `extras` holding the cook's mark `{"lactose": {key: value}}`.
fn mark(key: &'static str, value: Json) -> Json {
    Json::Object(vec![("lactose", Json::Object(vec![(key, value)]))])
}

/// The rotation by `angle` about the axis `axis`, 0 for x, 1 for y and 2 for z.
fn about(axis: usize, angle: Scalar) -> [Scalar; 4] {
    let (sin, cos) = (angle * Scalar::HALF).sin_cos();
    let mut rotation = [Scalar::ZERO, Scalar::ZERO, Scalar::ZERO, cos];
    rotation[axis] = sin;
    rotation
}

/// The Hamilton product `a * b`: the rotation `b`, then `a`.
fn multiply(a: [Scalar; 4], b: [Scalar; 4]) -> [Scalar; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

fn conjugate([x, y, z, w]: [Scalar; 4]) -> [Scalar; 4] {
    [-x, -y, -z, w]
}

/// `v` turned by the unit rotation `q`: `v + 2w (u x v) + 2 u x (u x v)`, `u` its vector part.
fn rotate(q: [Scalar; 4], v: [Scalar; 3]) -> [Scalar; 3] {
    let u = [q[0], q[1], q[2]];
    let t = cross(u, v).map(|c| c * Scalar::TWO);
    let turned = cross(u, t);
    [0, 1, 2].map(|axis| v[axis] + q[3] * t[axis] + turned[axis])
}

fn sub(a: [Scalar; 3], b: [Scalar; 3]) -> [Scalar; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [Scalar; 3], b: [Scalar; 3]) -> Scalar {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [Scalar; 3], b: [Scalar; 3]) -> [Scalar; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(v: [Scalar; 3]) -> [Scalar; 3] {
    let length = dot(v, v).sqrt();
    v.map(|c| c / length)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The mesh kind's check of a joint's inverse bind matrix, its place at rest in the root
    /// space times the matrix, is the identity within `1e-4` on each entry of the turn and
    /// `1e-4` times one plus the joint's farthest coordinate on each of the translation
    /// (`tools/cook/README.md`, "The mesh kind"). The walker's matrices pass it with margin:
    /// the worst entry is printed.
    #[test]
    fn each_inverse_bind_matrix_inverts_its_rest_with_margin() {
        let walker = Character::walker();
        let mut worst = (0.0f64, 0usize);
        for (joint, ((rotation, translation), matrix)) in
            walker.world().into_iter().zip(walker.inverse_binds()).enumerate()
        {
            let place = |column: usize| -> [f64; 3] {
                if column == 3 {
                    return translation.map(Scalar::to_f64);
                }
                let mut basis = [Scalar::ZERO; 3];
                basis[column] = Scalar::ONE;
                rotate(rotation, basis).map(Scalar::to_f64)
            };
            let farthest = translation.iter().map(|c| c.to_f64().abs());
            let reach = 1.0 + farthest.fold(0.0, |most, c| if c > most { c } else { most });
            for column in 0..4 {
                for row in 0..3 {
                    // Entry (row, column) of the place times the matrix.
                    let mut entry = if column == 3 { place(3)[row] } else { 0.0 };
                    for k in 0..3 {
                        entry += place(k)[row] * f64::from(matrix[column * 4 + k]);
                    }
                    let identity = if row == column { 1.0 } else { 0.0 };
                    let scale = if column == 3 { reach } else { 1.0 };
                    let error = (entry - identity).abs() / scale;
                    if error > worst.0 {
                        worst = (error, joint);
                    }
                }
            }
        }
        println!("the worst entry: {:e} of the 1e-4 tolerance, at joint {}", worst.0, worst.1);
        assert!(worst.0 < 1.0e-6, "{worst:?}");
    }
}
