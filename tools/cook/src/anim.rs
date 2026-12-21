//! The simulation's clips and state machines as cooked assets, from values built in code: no
//! source holds them and no processor reads them (`README.md`, "Clips and state machines built
//! in code"). And a sim clip's samples, composed from the poses of a joint tree by the rule a
//! sim skeleton's rests are composed by.

use lactose_anim::{
    BonePose, Clip, ClipLoader, Condition, MAX_SIM_BONES, StateMachine, StateMachineLoader,
};
use lactose_asset_api::CookedAsset;
use lactose_core::Result;

use crate::codec;
use crate::cook::checked;
use crate::gltf::{invalid, is_unit};
use crate::space::{Pose, to_engine_frame};

/// `clip` as a cooked asset of `crates/anim/README.md`'s clip byte form, at the build's
/// scalar width, whose one dependency is the clip's skeleton.
///
/// The bytes are loaded back through [`ClipLoader`] with that dependency before they are
/// returned. A clip [`Clip::validate`] refuses is `InvalidData`, the loader's error, and
/// nothing is encoded.
pub fn clip_asset(clip: &Clip) -> Result<CookedAsset> {
    clip.validate()?;
    checked(ClipLoader, clip, codec::encode_clip(clip), [clip.skeleton.id()])
}

/// `machine` as a cooked asset of `crates/anim/README.md`'s state machine byte form, at the
/// build's scalar width, whose dependencies are its states' clips, each once, a state of
/// `AssetId::NONE` naming none.
///
/// The bytes are loaded back through [`StateMachineLoader`] with those dependencies before
/// they are returned. A machine [`StateMachine::validate`] refuses is `InvalidData`, the
/// loader's error, and nothing is encoded: so no index reaches the encoder equal to the byte
/// form's "none" (`0xFF` for a parameter, `0xFFFF` for a state), which would be read back as
/// another value. A machine `validate` takes is `InvalidData` too if an `Above` or `Below`
/// condition's threshold is not a number: it would be read back as a NaN, which equals no value.
pub fn state_machine_asset(machine: &StateMachine) -> Result<CookedAsset> {
    machine.validate()?;
    let not_a_number = |condition: &Condition| match *condition {
        Condition::Above { value, .. } | Condition::Below { value, .. } => value.is_nan(),
        _ => false,
    };
    if let Some(index) = machine
        .transitions
        .iter()
        .position(|transition| transition.conditions.iter().any(not_a_number))
    {
        return Err(invalid(format!(
            "transition {index}: a condition's threshold is not a number"
        )));
    }
    let clips = machine.states.iter().map(|state| state.clip.id());
    checked(StateMachineLoader, machine, codec::encode_state_machine(machine), clips)
}

/// A sim clip's samples, frame-major as [`Clip::samples`] holds them, from the poses of a
/// joint tree: the rule of `README.md`, "Choosing the sim bones", applied to each frame.
///
/// - `parents` is the tree: joint `j`'s parent, or `None` for a joint at the top. A parent
///   comes before its children.
/// - `bones` is the sim bones' joints, in bone order. A bone's parent bone is the nearest
///   bone above its joint.
/// - `poses` is each frame's pose of every joint, in its parent joint's space (the tree's,
///   at the top): frame `f`'s joint `j` is at `f * parents.len() + j`.
///
/// Bone `b`'s sample at a frame composes, parent first, the poses of the joints from the one
/// below its parent bone down to its own (from the top of the tree for the root bone), in
/// `f64` from the scalars' exact values. The root bone's result alone is turned half a turn
/// about `+Y` into the engine's frame, as its rest is; every other sample is in its parent
/// bone's space. Each sample is then rounded to the build's `Scalar` once, its rotation
/// normalised. So a frame of the joints' rest poses gives, bit for bit, the rests
/// `SkeletonProcessor` cooks from a source of that tree and those marks, where `bones` is the
/// marked nodes in the source's order, the tree holds every node above the root bone's, and
/// each pose is the node's at its `f64` value.
///
/// `InvalidData`, naming the first failure, if a joint's parent is not before it; if `bones`
/// is empty, holds more than [`MAX_SIM_BONES`], names a joint past the tree or one joint
/// twice, has a bone other than the first with no bone above it, or a bone before the bone
/// above it; if `poses` is not a whole number of frames; or, naming the frame and the joint,
/// if a pose is not finite or its rotation is not a unit quaternion within the tolerance the
/// skeleton's reading holds a node's to, since any other would scale the translations below
/// it. What it returns is not checked further: [`clip_asset`] validates the clip that holds
/// it.
pub fn clip_samples(
    parents: &[Option<usize>],
    bones: &[usize],
    poses: &[BonePose],
) -> Result<Vec<BonePose>> {
    let chains = chains(parents, bones)?;
    let joints = parents.len();
    // `bones` is not empty and names joints of the tree, so `joints` is not zero.
    if !poses.len().is_multiple_of(joints) {
        return Err(invalid(format!(
            "{} poses are not a whole number of frames of {joints} joints",
            poses.len()
        )));
    }
    for (index, &pose) in poses.iter().enumerate() {
        let (frame, joint) = (index / joints, index % joints);
        let Pose { translation, rotation } = widened(pose);
        if !translation.iter().chain(&rotation).all(|c| c.is_finite()) {
            return Err(invalid(format!("frame {frame}, joint {joint}: the pose is not finite")));
        }
        if !is_unit(rotation.iter().map(|c| c * c).sum()) {
            return Err(invalid(format!(
                "frame {frame}, joint {joint}: the rotation {rotation:?} is not a unit quaternion"
            )));
        }
    }
    let mut samples = Vec::with_capacity(poses.len() / joints * bones.len());
    for frame in poses.chunks_exact(joints) {
        for (bone, chain) in chains.iter().enumerate() {
            let pose = chain
                .iter()
                .fold(Pose::IDENTITY, |pose, &joint| pose.compose(widened(frame[joint])));
            let pose = if bone == 0 { to_engine_frame(pose) } else { pose };
            samples.push(pose.to_bone_pose());
        }
    }
    Ok(samples)
}

/// Each bone's chain: the joints composed into its sample, parent first. The refusals of
/// [`clip_samples`] on the tree and the bones.
fn chains(parents: &[Option<usize>], bones: &[usize]) -> Result<Vec<Vec<usize>>> {
    if let Some((joint, parent)) = parents
        .iter()
        .enumerate()
        .find_map(|(joint, parent)| parent.filter(|&parent| parent >= joint).map(|p| (joint, p)))
    {
        return Err(invalid(format!(
            "joint {joint}: its parent, joint {parent}, is not before it"
        )));
    }
    if bones.is_empty() {
        return Err(invalid("no joint is a sim bone"));
    }
    if bones.len() > MAX_SIM_BONES {
        return Err(invalid(format!(
            "{} bones: a sim skeleton has at most {MAX_SIM_BONES}",
            bones.len()
        )));
    }
    // The bone of each joint, if it is one.
    let mut bone_of = vec![None; parents.len()];
    for (bone, &joint) in bones.iter().enumerate() {
        let Some(slot) = bone_of.get_mut(joint) else {
            return Err(invalid(format!(
                "bone {bone}: joint {joint} is past the tree's {} joints",
                parents.len()
            )));
        };
        if let Some(other) = slot.replace(bone) {
            return Err(invalid(format!("bone {bone}: joint {joint} is bone {other} already")));
        }
    }
    let mut chains = Vec::with_capacity(bones.len());
    for (bone, &joint) in bones.iter().enumerate() {
        let mut chain = vec![joint];
        // Each step goes to a joint before the last, so the walk ends.
        let mut above = parents[joint];
        while let Some(parent) = above {
            if let Some(other) = bone_of[parent] {
                if other > bone {
                    return Err(invalid(format!(
                        "bone {bone}: listed before bone {other}, the bone above it"
                    )));
                }
                break;
            }
            chain.push(parent);
            above = parents[parent];
        }
        if above.is_none() && bone != 0 {
            return Err(invalid(format!(
                "bone {bone}: a second root bone, with no bone above its joint {joint}"
            )));
        }
        chain.reverse();
        chains.push(chain);
    }
    Ok(chains)
}

/// `pose` at the scalars' exact values in `f64`.
fn widened(pose: BonePose) -> Pose {
    let BonePose { translation: t, rotation: r } = pose;
    Pose {
        translation: [t.x, t.y, t.z].map(lactose_math::Scalar::to_f64),
        rotation: [r.x, r.y, r.z, r.w].map(lactose_math::Scalar::to_f64),
    }
}

#[cfg(test)]
mod tests {
    use lactose_anim::{Condition, Phase, State, StateKey, Transition};
    use lactose_asset_api::{AssetId, AssetRef};
    use lactose_core::ErrorKind;
    use lactose_math::{Quat, Scalar, Vec3};

    use super::*;

    fn s(value: f64) -> Scalar {
        Scalar::from_f64(value)
    }

    fn pose(translation: [f64; 3], [x, y, z, w]: [f64; 4]) -> BonePose {
        let [tx, ty, tz] = translation;
        BonePose::new(Vec3::new(s(tx), s(ty), s(tz)), Quat::new(s(x), s(y), s(z), s(w)))
    }

    fn state(key: u64, clip: AssetId) -> State {
        State { key: StateKey(key), clip: AssetRef::new(clip), speed: s(1.0), speed_param: None }
    }

    fn machine(states: Vec<State>) -> StateMachine {
        let restart = Transition {
            from: None,
            to: 0,
            conditions: vec![Condition::Finished],
            blend_ticks: 2,
            keep_phase: false,
            entry_phase: Phase::ZERO,
        };
        StateMachine { states, transitions: vec![restart], initial: 0 }
    }

    fn one_shot(skeleton: AssetId, duration_ticks: u32) -> Clip {
        Clip {
            skeleton: AssetRef::new(skeleton),
            duration_ticks,
            frames: 2,
            looping: false,
            bones: 1,
            samples: vec![BonePose::IDENTITY; 2],
            root: Vec::new(),
            events: Vec::new(),
        }
    }

    /// Each function declares what its loader asks for, each ID once and none for the empty
    /// ID; and a value `validate` refuses is the loader's `InvalidData`, not a cooked asset.
    #[test]
    fn each_asset_declares_what_its_loader_asks_for() {
        let skeleton = AssetId::from_bits(0x41);
        let cooked = clip_asset(&one_shot(skeleton, 3)).unwrap();
        assert_eq!(cooked.header.dependencies(), [skeleton]);
        let refused = clip_asset(&one_shot(skeleton, 0)).unwrap_err();
        assert_eq!(refused.kind(), ErrorKind::InvalidData, "a clip of zero ticks: {refused}");

        let [a, b] = [AssetId::from_bits(0x92), AssetId::from_bits(0x91)];
        // Two states of one clip, and the clips named out of order: once each, sorted.
        let twice = machine(vec![state(1, a), state(2, b), state(3, a)]);
        assert_eq!(state_machine_asset(&twice).unwrap().header.dependencies(), [b, a]);
        let none = machine(vec![state(1, AssetId::NONE), state(2, a)]);
        assert_eq!(state_machine_asset(&none).unwrap().header.dependencies(), [a]);
        let only_none = machine(vec![state(1, AssetId::NONE)]);
        assert_eq!(state_machine_asset(&only_none).unwrap().header.dependencies(), []);

        let one_key = machine(vec![state(1, a), state(1, b)]);
        let refused = state_machine_asset(&one_key).unwrap_err();
        assert_eq!(refused.kind(), ErrorKind::InvalidData, "two states of one key: {refused}");
        // The byte form's "none" as an index: refused, never written to be read back as
        // another value.
        let mut from_none = machine(vec![state(1, a)]);
        from_none.transitions[0].from = Some(u16::MAX);
        assert_eq!(state_machine_asset(&from_none).unwrap_err().kind(), ErrorKind::InvalidData);
        let mut param_none = machine(vec![state(1, a)]);
        param_none.states[0].speed_param = Some(u8::MAX);
        assert_eq!(state_machine_asset(&param_none).unwrap_err().kind(), ErrorKind::InvalidData);
        // A threshold that is not a number, which `validate` takes: refused, never written to
        // fail the load-back's comparison.
        for condition in [
            Condition::Above { param: 0, value: Scalar::NAN },
            Condition::Below { param: 0, value: Scalar::NAN },
        ] {
            let mut nan = machine(vec![state(1, a)]);
            nan.transitions[0].conditions.push(condition);
            let refused = state_machine_asset(&nan).unwrap_err();
            assert_eq!(refused.kind(), ErrorKind::InvalidData, "{condition:?}: {refused}");
            assert!(refused.to_string().contains("transition 0: a condition's threshold"));
        }
    }

    /// The tree: joint 0 at the top, joint 1 under it and joint 2 under joint 1, joint 3
    /// under joint 0 (a branch), joint 4 under joint 2. The bones are joints 0, 2 and 3, so
    /// bone 1's chain passes through unmarked joint 1, and joint 4, below a bone and above
    /// none, is in no chain.
    const PARENTS: [Option<usize>; 5] = [None, Some(0), Some(1), Some(0), Some(2)];
    const BONES: [usize; 3] = [0, 2, 3];

    const IDENTITY: [f64; 4] = [0.0, 0.0, 0.0, 1.0];
    const HALF_X: [f64; 4] = [1.0, 0.0, 0.0, 0.0];
    const HALF_Y: [f64; 4] = [0.0, 1.0, 0.0, 0.0];
    const HALF_Z: [f64; 4] = [0.0, 0.0, 1.0, 0.0];

    #[test]
    fn the_samples_compose_each_chain_and_turn_the_root_alone() {
        // Half turns, whose products and turned vectors are exact, so the values below are
        // worked by hand and compared exactly.
        let poses = [
            // Frame 0.
            pose([1.0, 2.0, 3.0], HALF_X),
            pose([0.0, 1.0, 0.0], HALF_Z),
            pose([2.0, 0.0, 0.0], HALF_X),
            pose([0.0, 0.0, 5.0], IDENTITY),
            pose([9.0, 9.0, 9.0], HALF_Y),
            // Frame 1: joint 0 at the identity, joint 1 unturned.
            pose([0.0, 0.0, 0.0], IDENTITY),
            pose([0.0, 1.0, 0.0], IDENTITY),
            pose([2.0, 0.0, 0.0], HALF_X),
            pose([0.0, 0.0, 5.0], IDENTITY),
            pose([9.0, 9.0, 9.0], HALF_Y),
        ];
        let samples = clip_samples(&PARENTS, &BONES, &poses).unwrap();
        let expected = [
            // Bone 0, the root: `(1, 2, 3)` turned half about `+Y` is `(-1, 2, -3)`, and
            // `HALF_Y * HALF_X` is a half turn about `-Z`.
            pose([-1.0, 2.0, -3.0], [0.0, 0.0, -1.0, 0.0]),
            // Bone 1: joint 1 then joint 2. `HALF_Z` turns `(2, 0, 0)` to `(-2, 0, 0)`, added
            // to `(0, 1, 0)`; `HALF_Z * HALF_X` is `HALF_Y`. Not turned to the engine's frame.
            pose([-2.0, 1.0, 0.0], HALF_Y),
            // Bone 2, joint 3 alone: in bone 0's space, so not turned either.
            pose([0.0, 0.0, 5.0], IDENTITY),
            // Frame 1: the root's identity turned is the half turn itself.
            pose([0.0, 0.0, 0.0], HALF_Y),
            pose([2.0, 1.0, 0.0], HALF_X),
            pose([0.0, 0.0, 5.0], IDENTITY),
        ];
        assert_eq!(samples, expected);

        // Joint 4 is in no chain: its pose changes nothing.
        let mut moved = poses;
        moved[4] = pose([-7.0, 0.5, 0.25], HALF_Z);
        assert_eq!(clip_samples(&PARENTS, &BONES, &moved).unwrap(), expected);
        // A sample's rotation is normalised: of length 1 + 2^-21, within the unit tolerance,
        // whose square (43 bits) and its root are exact, so every step is exact.
        const NEAR: f64 = 1.0 + 1.0 / 2_097_152.0;
        let mut scaled = poses;
        scaled[0] = pose([1.0, 2.0, 3.0], HALF_X.map(|c| NEAR * c));
        scaled[3] = pose([0.0, 0.0, 5.0], IDENTITY.map(|c| NEAR * c));
        assert_eq!(clip_samples(&PARENTS, &BONES, &scaled).unwrap(), expected);

        // The root bone below an unmarked top joint: its chain is joints 0 and 1, from the top
        // of the tree, then turned. `HALF_Y` turns joint 1's `(1, 0, 0)` to `(-1, 0, 0)`, added
        // to `(0, 0, 1)`; the half turn takes `(-1, 0, 1)` to `(1, 0, -1)` and `HALF_Y` to
        // `HALF_Y * HALF_Y`, the identity negated. Bone 1, joint 2 alone, is not turned.
        let below = [
            pose([0.0, 0.0, 1.0], HALF_Y),
            pose([1.0, 0.0, 0.0], IDENTITY),
            pose([0.0, 1.0, 0.0], IDENTITY),
        ];
        assert_eq!(
            clip_samples(&[None, Some(0), Some(1)], &[1, 2], &below).unwrap(),
            [pose([1.0, 0.0, -1.0], [0.0, 0.0, 0.0, -1.0]), pose([0.0, 1.0, 0.0], IDENTITY)]
        );
        // No frames, no samples.
        assert_eq!(clip_samples(&PARENTS, &BONES, &[]).unwrap(), []);
    }

    #[test]
    fn a_tree_bones_or_poses_the_skeletons_reading_refuses_are_refused() {
        let frame = [BonePose::IDENTITY; 5];
        let refused = |parents: &[Option<usize>], bones: &[usize], poses: &[BonePose]| {
            let error = clip_samples(parents, bones, poses).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
            error.message().to_owned()
        };
        let message = refused(&[None, Some(2), Some(0)], &[0], &frame[..3]);
        assert!(message.contains("joint 1: its parent, joint 2, is not before it"), "{message}");
        let message = refused(&[Some(0)], &[0], &frame[..1]);
        assert!(message.contains("joint 0: its parent, joint 0"), "{message}");
        let message = refused(&[None, Some(0), None], &[0, 2], &frame[..3]);
        assert!(message.contains("bone 1: a second root bone"), "{message}");
        let message = refused(&PARENTS, &[2, 0], &frame);
        assert!(message.contains("bone 0: listed before bone 1"), "{message}");
        let chain: Vec<Option<usize>> =
            (0..=MAX_SIM_BONES).map(|joint| joint.checked_sub(1)).collect();
        let all: Vec<usize> = (0..=MAX_SIM_BONES).collect();
        let message = refused(&chain, &all, &vec![BonePose::IDENTITY; chain.len()]);
        assert!(message.contains("at most 16"), "{message}");
        assert_eq!(clip_samples(&chain, &all[..MAX_SIM_BONES], &[]).unwrap(), []);
        let message = refused(&PARENTS, &[], &frame);
        assert!(message.contains("no joint"), "{message}");
        let message = refused(&PARENTS, &[0, 5], &frame);
        assert!(message.contains("bone 1: joint 5 is past"), "{message}");
        let message = refused(&PARENTS, &[0, 2, 2], &frame);
        assert!(message.contains("bone 2: joint 2 is bone 1 already"), "{message}");
        let message = refused(&PARENTS, &BONES, &frame[..4]);
        assert!(message.contains("not a whole number of frames"), "{message}");

        // A pose the skeleton's reading would refuse of a node, in the second frame: a
        // rotation twice the unit, which would scale the translations below it, and a
        // translation that is not a number.
        let mut twice = [frame, frame].concat();
        twice[6] = pose([0.0; 3], HALF_Z.map(|c| 2.0 * c));
        let message = refused(&PARENTS, &BONES, &twice);
        assert!(message.contains("frame 1, joint 1: the rotation"), "{message}");
        assert!(message.contains("is not a unit quaternion"), "{message}");
        let mut nan = [frame, frame].concat();
        nan[9].translation = Vec3::new(Scalar::NAN, s(0.0), s(0.0));
        let message = refused(&PARENTS, &BONES, &nan);
        assert!(message.contains("frame 1, joint 4: the pose is not finite"), "{message}");
    }
}
