//! The cooker's encoders of `lactose-anim`'s three byte forms, the skeleton, the clip and the
//! state machine, written from the statement in `crates/anim/README.md`, "Assets":
//! little-endian, every field at its fixed width in the listed order with no padding, a scalar
//! its canonical bits at the build's width, a list a `u32` count before its elements, after a
//! preamble of the format version and the scalar width. `lactose-anim`'s decoders are the
//! other half; the cooker loads what it wrote through the kind's loader before it publishes it.

use lactose_anim::{BoneBody, BonePose, BoneRole, Clip, Condition, Skeleton, StateMachine};
use lactose_asset_api::Asset;
use lactose_math::{Canonical, Quat, Scalar, Vec3};
use lactose_physics_api::{BodyType, JointKind, ShapeKind};

/// The skeleton's bytes, in `Skeleton::FORMAT_VERSION` at the build's scalar width.
pub(crate) fn encode_skeleton(skeleton: &Skeleton) -> Vec<u8> {
    let mut w = Writer::open(Skeleton::FORMAT_VERSION);
    w.count(skeleton.bones.len());
    for bone in &skeleton.bones {
        w.u64(bone.key.0);
        w.u8(bone.parent.unwrap_or(u8::MAX));
        w.u8(role(bone.role));
        w.pose(&bone.rest);
        w.bool(bone.body.is_some());
        if let Some(body) = &bone.body {
            w.body(body);
        }
    }
    w.count(skeleton.sockets.len());
    for socket in &skeleton.sockets {
        w.u64(socket.key.0);
        w.u8(socket.bone);
        w.pose(&socket.offset);
    }
    w.0
}

/// The clip's bytes, in `Clip::FORMAT_VERSION` at the build's scalar width: the skeleton,
/// `duration_ticks` and `frames`, `looping` and `bones`, then the samples, the root track
/// (translation, then yaw) and the events (phase, key), each list counted.
pub(crate) fn encode_clip(clip: &Clip) -> Vec<u8> {
    let mut w = Writer::open(Clip::FORMAT_VERSION);
    w.u64(clip.skeleton.id().to_bits());
    w.u32(clip.duration_ticks);
    w.u32(clip.frames);
    w.bool(clip.looping);
    w.u8(clip.bones);
    w.count(clip.samples.len());
    for sample in &clip.samples {
        w.pose(sample);
    }
    w.count(clip.root.len());
    for entry in &clip.root {
        w.vec3(entry.translation);
        w.scalar(entry.yaw);
    }
    w.count(clip.events.len());
    for event in &clip.events {
        w.u32(event.phase.0);
        w.u64(event.event.0);
    }
    w.0
}

/// The machine's bytes, in `StateMachine::FORMAT_VERSION` at the build's scalar width:
/// `initial`; the states (key, clip, speed, speed parameter or `0xFF`); the transitions
/// (`from` or `0xFFFF` for any state, `to`, `blend_ticks`, `keep_phase`, `entry_phase`, then
/// the conditions, each its tag and its fields), each list counted. A machine
/// `StateMachine::validate` accepts holds no index the two sentinels would be read back as.
pub(crate) fn encode_state_machine(machine: &StateMachine) -> Vec<u8> {
    let mut w = Writer::open(StateMachine::FORMAT_VERSION);
    w.u16(machine.initial);
    w.count(machine.states.len());
    for state in &machine.states {
        w.u64(state.key.0);
        w.u64(state.clip.id().to_bits());
        w.scalar(state.speed);
        w.u8(state.speed_param.unwrap_or(u8::MAX));
    }
    w.count(machine.transitions.len());
    for transition in &machine.transitions {
        w.u16(transition.from.unwrap_or(u16::MAX));
        w.u16(transition.to);
        w.u16(transition.blend_ticks);
        w.bool(transition.keep_phase);
        w.u32(transition.entry_phase.0);
        w.count(transition.conditions.len());
        for condition in &transition.conditions {
            w.condition(condition);
        }
    }
    w.0
}

/// A role's byte: its place in `BoneRole`'s declaration, from zero.
fn role(role: BoneRole) -> u8 {
    match role {
        BoneRole::Other => 0,
        BoneRole::Hips => 1,
        BoneRole::Spine => 2,
        BoneRole::Head => 3,
        BoneRole::HandLeft => 4,
        BoneRole::HandRight => 5,
        BoneRole::FootLeft => 6,
        BoneRole::FootRight => 7,
    }
}

struct Writer(Vec<u8>);

impl Writer {
    /// The preamble: the format version, then the scalar width.
    fn open(format: u32) -> Self {
        let mut writer = Self(Vec::new());
        writer.u32(format);
        writer.u32(u32::try_from(Scalar::BYTES).expect("a scalar of a few bytes"));
        writer
    }

    fn u8(&mut self, value: u8) {
        self.0.push(value);
    }

    fn u16(&mut self, value: u16) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn u32(&mut self, value: u32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn bool(&mut self, value: bool) {
        self.u8(u8::from(value));
    }

    /// A list's length. Every element of every list is at least a byte, so a list of 2^32
    /// elements encodes to more than a store reads in one request (`MAX_READ_BYTES`, 2^30):
    /// a count past `u32` is a broken invariant.
    fn count(&mut self, count: usize) {
        self.u32(u32::try_from(count).expect("a list of fewer than 2^32 elements"));
    }

    fn scalar(&mut self, value: Scalar) {
        self.0.extend_from_slice(&value.to_canonical_bytes());
    }

    fn vec3(&mut self, value: Vec3) {
        self.0.extend_from_slice(&value.to_canonical_bytes());
    }

    fn quat(&mut self, value: Quat) {
        self.0.extend_from_slice(&value.to_canonical_bytes());
    }

    fn pose(&mut self, pose: &BonePose) {
        self.vec3(pose.translation);
        self.quat(pose.rotation);
    }

    /// A condition: its tag, its place in `Condition`'s declaration from zero, then the
    /// variant's fields.
    fn condition(&mut self, condition: &Condition) {
        match *condition {
            Condition::Finished => self.u8(0),
            Condition::PhaseAtLeast(phase) => {
                self.u8(1);
                self.u32(phase.0);
            }
            Condition::TicksAtLeast(ticks) => {
                self.u8(2);
                self.u32(ticks);
            }
            Condition::Above { param, value } => {
                self.u8(3);
                self.u8(param);
                self.scalar(value);
            }
            Condition::Below { param, value } => {
                self.u8(4);
                self.u8(param);
                self.scalar(value);
            }
            Condition::Flag { bit, set } => {
                self.u8(5);
                self.u8(bit);
                self.bool(set);
            }
            Condition::Trigger(bit) => {
                self.u8(6);
                self.u8(bit);
            }
        }
    }

    /// A `BoneBody`: the body, the collider, then the optional joint.
    fn body(&mut self, body: &BoneBody) {
        let rigid = &body.body;
        self.scalar(rigid.mass);
        self.scalar(rigid.linear_damping);
        self.scalar(rigid.angular_damping);
        self.scalar(rigid.gravity_scale);
        self.u8(match rigid.body_type {
            BodyType::Dynamic => 0,
            BodyType::Kinematic => 1,
            BodyType::Fixed => 2,
        });
        self.u8(rigid.locked_axes);
        self.bool(rigid.can_sleep);
        let collider = &body.collider;
        self.u8(match collider.shape.kind {
            ShapeKind::Sphere => 0,
            ShapeKind::Capsule => 1,
            ShapeKind::Cuboid => 2,
        });
        self.vec3(collider.shape.half_extents);
        self.scalar(collider.shape.radius);
        self.vec3(collider.offset);
        self.quat(collider.rotation);
        self.scalar(collider.friction);
        self.scalar(collider.restitution);
        self.scalar(collider.density);
        self.scalar(collider.impact_threshold);
        self.u32(collider.groups.membership);
        self.u32(collider.groups.filter);
        self.bool(collider.sensor);
        self.bool(collider.events);
        self.u16(collider.material);
        self.bool(body.joint.is_some());
        if let Some(joint) = &body.joint {
            self.u8(match joint.kind {
                JointKind::Fixed => 0,
                JointKind::Spherical => 1,
                JointKind::Revolute => 2,
                JointKind::Prismatic => 3,
            });
            self.vec3(joint.anchor_parent);
            self.vec3(joint.anchor_bone);
            self.vec3(joint.axis);
            self.bool(joint.limits.is_some());
            if let Some((min, max)) = joint.limits {
                self.scalar(min);
                self.scalar(max);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use lactose_anim::{
        AnimEventKey, Bone, BoneJoint, BoneKey, ClipEvent, ClipLoader, Phase, RootSample, Socket,
        State, StateKey, StateMachineLoader, Transition,
    };
    use lactose_asset_api::{AssetId, AssetRef, Loader};
    use lactose_physics_api::{Collider, CollisionGroups, RigidBody, Shape, locked_axes};

    use super::*;

    // The golden skeleton and its bytes are copied from `crates/anim/tests/format.rs`,
    // `one_asset_of_each_kind_matches_its_golden_bytes`, at the commit this cooker was
    // written against; they were written by hand from the README's per-kind list, apart
    // from both encoders. Every two neighbouring fields of one width differ in them, so a
    // swap in this encoder fails the test.

    /// Eight-byte scalars' bits, written out: the golden bytes below are at that width.
    const F0: [u8; 8] = 0u64.to_le_bytes();
    const F1: [u8; 8] = 0x3FF0_0000_0000_0000u64.to_le_bytes();
    const F2: [u8; 8] = 0x4000_0000_0000_0000u64.to_le_bytes();
    const F_HALF: [u8; 8] = 0x3FE0_0000_0000_0000u64.to_le_bytes();
    const F_QUARTER: [u8; 8] = 0x3FD0_0000_0000_0000u64.to_le_bytes();
    const F_EIGHTH: [u8; 8] = 0x3FC0_0000_0000_0000u64.to_le_bytes();
    /// `sqrt(43) / 8` rounded, the `w` that makes `(1/8, 1/4, 1/2, w)` a unit quaternion.
    const W_BITS: u64 = 0x3FEA_3AD1_2A1D_A160;
    /// The preamble of format version one at eight-byte scalars.
    const PREAMBLE: [u8; 8] = [1, 0, 0, 0, 8, 0, 0, 0];

    fn s(value: f64) -> Scalar {
        Scalar::from_f64(value)
    }

    fn v(x: f64, y: f64, z: f64) -> Vec3 {
        Vec3::new(s(x), s(y), s(z))
    }

    #[test]
    fn the_encoder_writes_anims_golden_skeleton_bytes() {
        assert_eq!(Scalar::BYTES, 8, "the golden bytes are at eight-byte scalars");
        // Two bones with bodies, the second a kinematic cuboid on a limited revolute joint
        // to the first, and one socket: a shape's kind before its extents.
        let mut hips = RigidBody::dynamic();
        hips.mass = s(2.0);
        hips.linear_damping = s(0.5);
        hips.angular_damping = s(0.25);
        hips.gravity_scale = s(1.0);
        hips.locked_axes = locked_axes::ROTATION_X | locked_axes::ROTATION_Z;
        hips.can_sleep = true;
        let mut hips_collider = Collider::new(Shape::sphere(s(0.5)));
        hips_collider.offset = v(0.0, 0.25, 0.0);
        hips_collider.rotation = Quat::IDENTITY;
        hips_collider.friction = s(0.5);
        hips_collider.restitution = s(0.25);
        hips_collider.density = s(1.0);
        hips_collider.impact_threshold = s(2.0);
        hips_collider.groups = CollisionGroups::new(1, 2);
        hips_collider.sensor = false;
        hips_collider.events = true;
        hips_collider.material = 3;
        let mut foot = RigidBody::kinematic();
        foot.mass = s(1.0);
        foot.linear_damping = s(0.0);
        foot.angular_damping = s(0.5);
        foot.gravity_scale = s(2.0);
        foot.locked_axes = 0;
        foot.can_sleep = false;
        let mut foot_collider = Collider::new(Shape::cuboid(v(0.5, 1.0, 2.0)));
        foot_collider.offset = v(0.25, 0.0, 0.0);
        // Four different coefficients, so a swap inside a quaternion is caught too.
        foot_collider.rotation = Quat::new(s(0.125), s(0.25), s(0.5), s(f64::from_bits(W_BITS)));
        foot_collider.friction = s(1.0);
        foot_collider.restitution = s(0.5);
        foot_collider.density = s(2.0);
        foot_collider.impact_threshold = s(0.25);
        foot_collider.groups = CollisionGroups::new(4, 8);
        foot_collider.sensor = true;
        foot_collider.events = false;
        foot_collider.material = 0x0102;
        let hinge = BoneJoint {
            kind: JointKind::Revolute,
            anchor_parent: v(0.0, 0.25, 0.0),
            anchor_bone: v(0.0, 0.0, 0.5),
            axis: v(1.0, 0.0, 0.0),
            limits: Some((s(0.25), s(1.0))),
        };
        let skeleton = Skeleton {
            bones: vec![
                Bone {
                    key: BoneKey(0x41),
                    parent: None,
                    role: BoneRole::Hips,
                    rest: BonePose { translation: v(0.0, 1.0, 0.0), rotation: Quat::IDENTITY },
                    body: Some(BoneBody { body: hips, collider: hips_collider, joint: None }),
                },
                Bone {
                    key: BoneKey(0x42),
                    parent: Some(0),
                    role: BoneRole::FootRight,
                    rest: BonePose { translation: v(0.0, 0.5, 0.0), rotation: Quat::IDENTITY },
                    body: Some(BoneBody {
                        body: foot,
                        collider: foot_collider,
                        joint: Some(hinge),
                    }),
                },
            ],
            sockets: vec![Socket { key: BoneKey(0x51), bone: 1, offset: BonePose::IDENTITY }],
        };
        let golden = [
            &PREAMBLE[..],
            &[2, 0, 0, 0], // two bones
            &[0x41, 0, 0, 0, 0, 0, 0, 0],
            &[0xFF], // no parent
            &[1],    // Hips
            &[F0, F1, F0, F0, F0, F0, F1].concat(),
            &[1], // a body
            &[F2, F_HALF, F_QUARTER, F1].concat(),
            &[0],    // dynamic
            &[0x28], // ROTATION_X | ROTATION_Z
            &[1],    // can_sleep
            &[0],    // a sphere
            &[F0, F0, F0].concat(),
            &F_HALF, // radius
            &[F0, F_QUARTER, F0].concat(),
            &[F0, F0, F0, F1].concat(),
            &[F_HALF, F_QUARTER, F1, F2].concat(),
            &[1, 0, 0, 0], // membership
            &[2, 0, 0, 0], // filter
            &[0],          // sensor
            &[1],          // events
            &[3, 0],       // material
            &[0],          // no joint
            &[0x42, 0, 0, 0, 0, 0, 0, 0],
            &[0], // parent
            &[7], // FootRight
            &[F0, F_HALF, F0, F0, F0, F0, F1].concat(),
            &[1], // a body
            &[F1, F0, F_HALF, F2].concat(),
            &[1], // kinematic
            &[0], // no locked axis
            &[0], // can_sleep
            &[2], // a cuboid
            &[F_HALF, F1, F2].concat(),
            &F0, // radius
            &[F_QUARTER, F0, F0].concat(),
            &[F_EIGHTH, F_QUARTER, F_HALF, W_BITS.to_le_bytes()].concat(),
            &[F1, F_HALF, F2, F_QUARTER].concat(),
            &[4, 0, 0, 0], // membership
            &[8, 0, 0, 0], // filter
            &[1],          // sensor
            &[0],          // events
            &[2, 1],       // material
            &[1],          // a joint
            &[2],          // revolute
            &[F0, F_QUARTER, F0].concat(),
            &[F0, F0, F_HALF].concat(),
            &[F1, F0, F0].concat(),
            &[1], // limited
            &[F_QUARTER, F1].concat(),
            &[1, 0, 0, 0], // one socket
            &[0x51, 0, 0, 0, 0, 0, 0, 0],
            &[1], // bone
            &[F0, F0, F0, F0, F0, F0, F1].concat(),
        ]
        .concat();
        assert_eq!(encode_skeleton(&skeleton), golden);
        // And anim's decoder reads those bytes as that skeleton, so the copy is the golden
        // value anim holds, not one this test made up.
        use lactose_asset_api::Loader;
        let loaded = lactose_anim::SkeletonLoader.load(&golden, &[]).unwrap();
        assert_eq!(loaded, skeleton);
    }

    /// Every role, shape, body type and joint kind through this encoder and anim's decoder:
    /// the golden skeleton holds only some of the variants, so a code this encoder writes
    /// for one variant and the decoder reads as another is caught here.
    #[test]
    fn every_variant_of_every_enum_reads_back_as_itself() {
        let roles = [
            BoneRole::Other,
            BoneRole::Hips,
            BoneRole::Spine,
            BoneRole::Head,
            BoneRole::HandLeft,
            BoneRole::HandRight,
            BoneRole::FootLeft,
            BoneRole::FootRight,
        ];
        let bodies = [RigidBody::dynamic(), RigidBody::kinematic(), RigidBody::fixed()];
        let shapes = [
            Shape::sphere(s(0.5)),
            Shape::capsule(s(0.5), s(0.25)),
            Shape::cuboid(v(0.5, 1.0, 2.0)),
        ];
        // Bone zero has nothing above it to join; bones one to four take the four kinds.
        let joints = [
            None,
            Some(JointKind::Fixed),
            Some(JointKind::Spherical),
            Some(JointKind::Revolute),
            Some(JointKind::Prismatic),
        ];
        let bones = roles
            .iter()
            .enumerate()
            .map(|(index, &role)| {
                let joint = joints.get(index).copied().flatten().map(|kind| BoneJoint {
                    kind,
                    anchor_parent: Vec3::ZERO,
                    anchor_bone: Vec3::ZERO,
                    axis: Vec3::Y,
                    limits: matches!(kind, JointKind::Revolute | JointKind::Prismatic)
                        .then(|| (s(-0.5), s(0.5))),
                });
                let collider = Collider::new(shapes[index % shapes.len()])
                    .with_groups(CollisionGroups::new(1 << index, 1 << 16));
                Bone {
                    key: BoneKey(0x100 + index as u64),
                    parent: index.checked_sub(1).map(|parent| u8::try_from(parent).unwrap()),
                    role,
                    rest: BonePose::IDENTITY,
                    body: Some(BoneBody { body: bodies[index % bodies.len()], collider, joint }),
                }
            })
            .collect();
        let skeleton = Skeleton { bones, sockets: Vec::new() };
        skeleton.validate().expect("a valid skeleton");
        let loaded = lactose_anim::SkeletonLoader.load(&encode_skeleton(&skeleton), &[]).unwrap();
        assert_eq!(loaded, skeleton);
    }

    // The golden clip and machine and their bytes are copied from
    // `crates/anim/tests/format.rs`, `one_asset_of_each_kind_matches_its_golden_bytes`, at
    // commit 614bca19, that file's last change; written there by hand from the README's
    // per-kind lists, apart from both encoders.

    /// `pieces`, back to back.
    fn concat(pieces: &[&[u8]]) -> Vec<u8> {
        pieces.concat()
    }

    #[test]
    fn the_encoder_writes_anims_golden_clip_bytes() {
        assert_eq!(Scalar::BYTES, 8, "the golden bytes are at eight-byte scalars");
        let skeleton_id = AssetId::from_bits(0x0102_0304_0506_0708);
        // A one-shot clip of three ticks, two frames and one bone, its root entry zero the
        // identity, and one event.
        let clip = Clip {
            skeleton: AssetRef::new(skeleton_id),
            duration_ticks: 3,
            frames: 2,
            looping: false,
            bones: 1,
            samples: vec![
                BonePose { translation: v(1.0, 0.0, 0.0), rotation: Quat::IDENTITY },
                BonePose { translation: v(2.0, 0.0, 0.0), rotation: Quat::IDENTITY },
            ],
            root: vec![
                RootSample { translation: Vec3::ZERO, yaw: Scalar::ZERO },
                RootSample { translation: v(0.0, 0.0, 1.0), yaw: s(0.25) },
            ],
            events: vec![ClipEvent { phase: Phase(0x4000_0000), event: AnimEventKey(0x11) }],
        };
        let golden = concat(&[
            &PREAMBLE,
            &[8, 7, 6, 5, 4, 3, 2, 1], // skeleton
            &[3, 0, 0, 0],             // duration_ticks
            &[2, 0, 0, 0],             // frames
            &[0],                      // looping
            &[1],                      // bones
            &[2, 0, 0, 0],             // two samples
            &[F1, F0, F0, F0, F0, F0, F1].concat(),
            &[F2, F0, F0, F0, F0, F0, F1].concat(),
            &[2, 0, 0, 0], // two root entries
            &[F0, F0, F0, F0].concat(),
            &[F0, F0, F1, F_QUARTER].concat(),
            &[1, 0, 0, 0], // one event
            &[0, 0, 0, 0x40],
            &[0x11, 0, 0, 0, 0, 0, 0, 0],
        ]);
        // The copy is anim's value: its loader reads the golden bytes as it.
        assert_eq!(ClipLoader.load(&golden, &[skeleton_id]).unwrap(), clip);
        assert_eq!(encode_clip(&clip), golden);
        let cooked = crate::clip_asset(&clip).unwrap();
        assert_eq!(cooked.bytes, golden);
        assert_eq!(cooked.header.dependencies(), [skeleton_id]);
    }

    #[test]
    fn the_encoder_writes_anims_golden_state_machine_bytes() {
        assert_eq!(Scalar::BYTES, 8, "the golden bytes are at eight-byte scalars");
        let clip_id = AssetId::from_bits(0x31);
        let walk_id = AssetId::from_bits(0x32);
        // Two states, a transition between them and one from any state, one condition of
        // each tag: `initial` first, a transition's conditions last.
        let machine = StateMachine {
            states: vec![
                State {
                    key: StateKey(0x21),
                    clip: AssetRef::new(clip_id),
                    speed: s(1.0),
                    speed_param: None,
                },
                State {
                    key: StateKey(0x22),
                    clip: AssetRef::new(walk_id),
                    speed: s(0.5),
                    speed_param: Some(3),
                },
            ],
            transitions: vec![
                Transition {
                    from: Some(0),
                    to: 1,
                    conditions: vec![
                        Condition::Finished,
                        Condition::PhaseAtLeast(Phase(0x8000_0000)),
                        Condition::TicksAtLeast(9),
                    ],
                    blend_ticks: 4,
                    keep_phase: true,
                    entry_phase: Phase::ZERO,
                },
                Transition {
                    from: None,
                    to: 0,
                    conditions: vec![
                        Condition::Above { param: 1, value: s(0.5) },
                        Condition::Below { param: 2, value: s(0.25) },
                        Condition::Flag { bit: 3, set: true },
                        Condition::Trigger(5),
                    ],
                    blend_ticks: 6,
                    keep_phase: false,
                    entry_phase: Phase(0x2000_0000),
                },
            ],
            initial: 1,
        };
        let golden = concat(&[
            &PREAMBLE,
            &[1, 0],       // initial
            &[2, 0, 0, 0], // two states
            &[0x21, 0, 0, 0, 0, 0, 0, 0],
            &[0x31, 0, 0, 0, 0, 0, 0, 0],
            &F1,
            &[0xFF], // no speed parameter
            &[0x22, 0, 0, 0, 0, 0, 0, 0],
            &[0x32, 0, 0, 0, 0, 0, 0, 0],
            &F_HALF,
            &[3],                // speed parameter 3
            &[2, 0, 0, 0],       // two transitions
            &[0, 0],             // from
            &[1, 0],             // to
            &[4, 0],             // blend_ticks
            &[1],                // keep_phase
            &[0, 0, 0, 0],       // entry_phase
            &[3, 0, 0, 0],       // three conditions
            &[0],                // Finished
            &[1, 0, 0, 0, 0x80], // PhaseAtLeast
            &[2, 9, 0, 0, 0],    // TicksAtLeast(9)
            &[0xFF, 0xFF],       // from any state
            &[0, 0],             // to
            &[6, 0],             // blend_ticks
            &[0],                // keep_phase
            &[0, 0, 0, 0x20],    // entry_phase
            &[4, 0, 0, 0],       // four conditions
            &[3, 1],             // Above, parameter 1
            &F_HALF,
            &[4, 2], // Below, parameter 2
            &F_QUARTER,
            &[5, 3, 1], // Flag, bit 3, set
            &[6, 5],    // Trigger(5)
        ]);
        assert_eq!(StateMachineLoader.load(&golden, &[clip_id, walk_id]).unwrap(), machine);
        assert_eq!(encode_state_machine(&machine), golden);
        let cooked = crate::state_machine_asset(&machine).unwrap();
        assert_eq!(cooked.bytes, golden);
        assert_eq!(cooked.header.dependencies(), [clip_id, walk_id]);
    }

    /// Every condition, a transition from any state and from one, a speed parameter and
    /// none, a looping and a one-shot clip, each with and without a root track and events,
    /// through the public functions and anim's loaders with the dependencies each declares:
    /// the goldens hold only some of these, so a code or a list one encoder writes and the
    /// decoder reads otherwise is caught here.
    #[test]
    fn every_clip_and_machine_variant_reads_back_as_itself() {
        let skeleton = AssetId::from_bits(0x51);
        let pose = |x: f64| BonePose { translation: v(x, -x, 2.0 * x), rotation: Quat::IDENTITY };
        for looping in [false, true] {
            for (root, events) in [(false, false), (true, true), (true, false), (false, true)] {
                let frames = 3_u32;
                let entries = frames + u32::from(looping);
                let clip = Clip {
                    skeleton: AssetRef::new(skeleton),
                    duration_ticks: 7,
                    frames,
                    looping,
                    bones: 2,
                    samples: (0..6).map(|index| pose(f64::from(index) * 0.125)).collect(),
                    root: (0..entries)
                        .filter(|_| root)
                        .map(|entry| RootSample {
                            translation: v(0.0, 0.0, -0.5 * f64::from(entry)),
                            yaw: s(0.25 * f64::from(entry)),
                        })
                        .collect(),
                    events: [(0x1000, 0x71), (0x1000, 0x72), (0xF000_0000, 0x73)]
                        .into_iter()
                        .filter(|_| events)
                        .map(|(phase, key)| ClipEvent {
                            phase: Phase(phase),
                            event: AnimEventKey(key),
                        })
                        .collect(),
                };
                let cooked = crate::clip_asset(&clip).unwrap();
                let loaded = ClipLoader.load(&cooked.bytes, cooked.header.dependencies());
                assert_eq!(
                    loaded.unwrap(),
                    clip,
                    "looping {looping}, root {root}, events {events}"
                );
            }
        }
        let conditions = vec![
            Condition::Finished,
            Condition::PhaseAtLeast(Phase(0x0102_0304)),
            Condition::TicksAtLeast(0x0506_0708),
            Condition::Above { param: 5, value: s(-0.75) },
            Condition::Below { param: 6, value: s(1.5) },
            Condition::Flag { bit: 11, set: false },
            Condition::Flag { bit: 12, set: true },
            Condition::Trigger(13),
        ];
        let state = |key: u64, clip: u64, speed_param: Option<u8>| State {
            key: StateKey(key),
            clip: AssetRef::new(AssetId::from_bits(clip)),
            speed: s(0.375),
            speed_param,
        };
        let machine = StateMachine {
            states: vec![state(0x61, 0x81, None), state(0x62, 0x82, Some(7))],
            transitions: vec![
                Transition {
                    from: None,
                    to: 1,
                    conditions,
                    blend_ticks: 0x0304,
                    keep_phase: true,
                    entry_phase: Phase(0x0A0B_0C0D),
                },
                Transition {
                    from: Some(1),
                    to: 1,
                    conditions: Vec::new(),
                    blend_ticks: 0,
                    keep_phase: false,
                    entry_phase: Phase::END,
                },
            ],
            initial: 1,
        };
        let cooked = crate::state_machine_asset(&machine).unwrap();
        let loaded = StateMachineLoader.load(&cooked.bytes, cooked.header.dependencies());
        assert_eq!(loaded.unwrap(), machine);
    }
}
