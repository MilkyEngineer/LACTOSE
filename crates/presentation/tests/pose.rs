//! The pose (`README.md`, "The pose"): the walker's palettes held to the test's own `f64`
//! reference at every phase the README lists and in blends, the rest the identity, every
//! skinned vertex within the mesh's radius, the table of rigs, the hand-over, and four
//! workers equal to one. `rows.rs` holds which rows are posed at which phase, and `remote.rs`
//! a remote character posed by its sample.

mod reference;
pub(crate) mod remote;
mod rows;
pub(crate) mod world;

use std::collections::BTreeMap;

use lactose_anim::{AnimState, Condition, Phase, StateMachine, Transition};
use lactose_asset_api::{AssetId, AssetRef};
use lactose_core::{Error, ErrorKind, StableKey};
use lactose_ecs::WorldKind;
use lactose_present_api::MeshAsset;
use lactose_presentation::{
    HandOver, JointPose, PoseCounts, RenderClip, RenderJoint, RenderRig, RenderRigs, RenderSkeleton,
};
use lactose_renderer::BoneTransform;

use crate::common::key;
use reference::{Bound, IDENTITY, Reference, Shown, Worst, apply};
use world::{Characters, IDLE, Library, MESH, WALK, WAVE, Walker, handle, machine, machine_ref};

// ---- The cases ----

/// What a row of the comparison world is made to show.
#[derive(Clone, Copy, Debug)]
enum Case {
    /// State `state` held at `phase`.
    Still { state: u16, phase: u32, label: &'static str },
    /// State `from` held at `from_phase`, then a transition of four ticks' blend to the copy
    /// of state `to`, held at `to_phase`.
    Blend { from: u16, from_phase: u32, to: u16, to_phase: u32 },
}

/// A transition from state `from` to `to` under `condition`, entering at `phase`.
fn transition(from: u16, to: u16, condition: Condition, phase: u32, blend: u16) -> Transition {
    Transition {
        from: Some(from),
        to,
        conditions: vec![condition],
        blend_ticks: blend,
        keep_phase: false,
        entry_phase: Phase(phase),
    }
}

/// The flag that starts a blend case's transition.
const BLEND_FLAG: u8 = 0;

/// The ticks a blend case's transition blends over.
const BLEND_TICKS: u16 = 4;

impl Case {
    /// The case's machine: every state still (a speed of zero), the state entered again at
    /// its phase on each tick after its first, and a blend case's transition before that.
    fn machine(self) -> StateMachine {
        let restart = |state, phase| transition(state, state, Condition::TicksAtLeast(1), phase, 0);
        match self {
            Self::Still { state, phase, .. } => machine(0.0, state, vec![restart(state, phase)]),
            Self::Blend { from, from_phase, to, to_phase } => {
                let flag = Condition::Flag { bit: BLEND_FLAG, set: true };
                let blend = transition(from, to + 3, flag, to_phase, BLEND_TICKS);
                machine(0.0, from, vec![blend, restart(from, from_phase)])
            }
        }
    }
}

/// `n` of `of` of the way through a clip's phase, rounded up: the phase of frame `n` of a
/// clip of `of` intervals.
fn up(n: u64, of: u64) -> u32 {
    u32::try_from((n << 32).div_ceil(of)).expect("below a whole clip")
}

/// The still cases of each clip: phase zero, each frame, the midpoint of each interval, and
/// the last unit: one below a looping clip's wrap, and a one-shot's `Phase::END`.
fn still_cases(walker: &Walker) -> Vec<Case> {
    let mut cases = Vec::new();
    for (state, clip) in (0u16..).zip(walker.character.clips()) {
        let intervals = u64::from(clip.keys - 1);
        let mut add = |phase, label| cases.push(Case::Still { state, phase, label });
        add(0, "zero");
        for frame in 0..intervals {
            add(up(frame, intervals), "a frame");
            add(u32::try_from(((2 * frame + 1) << 31) / intervals).expect("a phase"), "a midpoint");
        }
        let last = if clip.looping { "one unit below the wrap" } else { "the end" };
        add(Phase::END.0, last);
    }
    cases
}

/// The blend cases: between the two looping clips, and between a looping clip and the
/// one-shot both ways, each at phases inside an interval.
fn blend_cases() -> Vec<Case> {
    let third = up(1, 3) + 12_345;
    let five_sevenths = up(5, 7) + 678;
    vec![
        Case::Blend { from: IDLE, from_phase: third, to: WALK, to_phase: five_sevenths },
        Case::Blend { from: WALK, from_phase: five_sevenths, to: IDLE, to_phase: third },
        Case::Blend { from: WALK, from_phase: third, to: WAVE, to_phase: five_sevenths },
        Case::Blend { from: WAVE, from_phase: five_sevenths, to: IDLE, to_phase: third },
        Case::Blend { from: WAVE, from_phase: Phase::END.0, to: WALK, to_phase: 0 },
    ]
}

/// The walker's idle clip with every odd frame's rotations negated: the same turns, each
/// consecutive pair of keys of opposite signs.
fn flipped(clip: &RenderClip) -> RenderClip {
    let mut flipped = clip.clone();
    let joints = clip.joints as usize;
    for (index, sample) in flipped.samples.iter_mut().enumerate() {
        if (index / joints) % 2 == 1 {
            sample.rotation = sample.rotation.map(|c| -c);
        }
    }
    flipped
}

/// The comparison world: a row for each case, each with its own machine, and each idle
/// midpoint again under a rig whose idle clip is [`flipped`].
struct Comparison {
    world: Characters,
    /// Each row's key, its case, and whether its rig's idle clip is flipped.
    rows: Vec<(StableKey, Case, bool)>,
}

impl Comparison {
    fn new(walker: &Walker, workers: u32) -> Self {
        let mut world = Characters::new(workers, Library::walker(&walker.character));
        let stills = still_cases(walker);
        let flips = stills
            .iter()
            .filter(|case| matches!(case, Case::Still { state: IDLE, label: "a midpoint", .. }))
            .map(|&case| (case, true));
        let cases: Vec<(Case, bool)> =
            stills.iter().chain(&blend_cases()).map(|&case| (case, false)).chain(flips).collect();
        let mut flipped_rig = walker.rig();
        let idle = handle(walker.clips[0].id(), flipped(&walker.clips[0]));
        flipped_rig.clips[usize::from(IDLE)] = Some(idle.clone());
        flipped_rig.clips[usize::from(IDLE) + 3] = Some(idle);
        let mut rows = Vec::new();
        for (n, (case, flip)) in (1u64..).zip(cases) {
            let reference = machine_ref(&format!("test/case-{n}.machine"));
            world.machine(walker, reference, case.machine());
            if flip {
                world.rigs.insert(reference, MESH, flipped_rig.clone()).expect("the flipped rig");
            }
            world.spawn(key(n), reference, Some(MESH));
            rows.push((key(n), case, flip));
        }
        Self { world, rows }
    }

    /// Runs the cases: two ticks, which hold every row at its phase, then each tick of the
    /// blends, the first with the blends' targets' clips missing from the region, so it
    /// enters them at the weight one. `snapshot` sees the world after each publication from
    /// the second tick on, with a label.
    fn run(&mut self, mut snapshot: impl FnMut(&mut Characters, &[(StableKey, Case, bool)], &str)) {
        self.world.advance(2);
        snapshot(&mut self.world, &self.rows, "held");
        let targets: Vec<AssetId> =
            [IDLE, WALK, WAVE].map(|state| world::sim_clip(state, true).id()).to_vec();
        self.world.pin(&targets);
        for (key, case, _) in &self.rows {
            if matches!(case, Case::Blend { .. }) {
                self.world.params(*key, |params| params.set_flag(BLEND_FLAG, true));
            }
        }
        self.world.advance(1);
        snapshot(&mut self.world, &self.rows, "entered, the weight one");
        self.world.pin(&[]);
        for label in ["the weight 3/4", "the weight 1/2", "the weight 1/4", "the blend ended"] {
            self.world.advance(1);
            snapshot(&mut self.world, &self.rows, label);
        }
    }
}

/// What the newer snapshot of the world's pair says row `key` shows, as the reference
/// takes it.
fn shown(world: &mut Characters, key: StableKey) -> (AnimState, Shown) {
    let state = world.frame().newer().get::<AnimState>(key).expect("a character");
    let shown = match state.state() {
        None => Shown::Rest,
        Some(index) => Shown::Clip {
            clip: usize::from(index % 3),
            phase: state.phase().0,
            blend: state
                .blend()
                .map(|blend| (usize::from(blend.from % 3), blend.phase.0, blend.weight.to_f64())),
        },
    };
    (state, shown)
}

/// The palettes of the last pose by key.
fn by_key(world: &Characters) -> BTreeMap<StableKey, Vec<BoneTransform>> {
    world.palettes().into_iter().map(|(_, key, bones)| (key, bones)).collect()
}

/// Each case's row shows what the case was made to: its phase, and in a blend the weight
/// of the snapshot's label.
#[track_caller]
fn assert_made(case: Case, state: &AnimState, label: &str) {
    match case {
        Case::Still { state: index, phase, .. } => {
            assert_eq!((state.state(), state.phase()), (Some(index), Phase(phase)), "{case:?}");
        }
        Case::Blend { from, from_phase, to, to_phase } => {
            let weight = match label {
                "held" => {
                    assert_eq!(state.state(), Some(from));
                    assert_eq!(state.phase(), Phase(from_phase));
                    return;
                }
                "entered, the weight one" => Some(1.0),
                "the weight 3/4" => Some(0.75),
                "the weight 1/2" => Some(0.5),
                "the weight 1/4" => Some(0.25),
                _ => None,
            };
            assert_eq!((state.state(), state.phase()), (Some(to + 3), Phase(to_phase)), "{case:?}");
            let blend = state.blend().map(|blend| (blend.from, blend.phase, blend.weight.to_f64()));
            assert_eq!(blend, weight.map(|weight| (from, Phase(from_phase), weight)), "{case:?}");
        }
    }
}

/// The pose of the walker equals the reference within the bound at phase zero, each frame,
/// each interval's midpoint, one unit below a looping clip's wrap and a one-shot's
/// `Phase::END`, under a clip whose consecutive keys differ in sign, and in blends between
/// the looping clips and between a looping clip and the one-shot at the weights one, three
/// quarters, a half and a quarter, and once the blend has ended, the weight zero.
/// `AnimState::blend` reports no weight of zero (the blend has ended) and a weight of one
/// only on the tick a transition entered a state whose clip was missing, which is how the
/// case makes it.
#[test]
fn the_pose_is_the_reference_at_every_phase_and_blend() {
    let walker = Walker::cooked();
    let reference = Reference::walker(&walker.character);
    let bound = Bound::of(reference.depth, reference.reach);
    let mut worst = Worst::default();
    let mut comparison = Comparison::new(&walker, 2);
    let posed = comparison.rows.len() as u32;
    comparison.run(|world, rows, label| {
        assert_eq!(world.pose(1.0), PoseCounts { posed, unrigged: 0, unclipped: 0 });
        let palettes = by_key(world);
        for &(key, case, flip) in rows {
            let (state, shown) = shown(world, key);
            assert_made(case, &state, label);
            let what = format!("{case:?}{} ({label})", if flip { ", flipped" } else { "" });
            worst.compare(&what, &palettes[&key], &reference.palette(shown), &bound);
        }
    });
    println!(
        "the bound (depth {}, reach {:.4} m): {:e} on the turn, {:e} on the translation",
        reference.depth, reference.reach, bound.turn, bound.translation
    );
    println!(
        "the worst of {} palettes: {:e} on the turn, {:e} on the translation",
        worst.compared, worst.turn, worst.translation
    );
}

/// On four workers the palettes equal those on one, bit for bit, at every snapshot of the
/// comparison world: more rows than three batches, so the pose forks.
#[test]
fn four_workers_pose_what_one_does_bit_for_bit() {
    /// A snapshot's palettes as bits, by row.
    type Bits = Vec<(WorldKind, StableKey, Vec<[u32; 12]>)>;
    let walker = Walker::cooked();
    let mut runs: Vec<Vec<Bits>> = Vec::new();
    for workers in [1, 4] {
        let mut comparison = Comparison::new(&walker, workers);
        assert!(comparison.rows.len() > 48, "{} rows", comparison.rows.len());
        let mut snapshots = Vec::new();
        comparison.run(|world, _, _| {
            world.pose(0.5);
            let bits = world
                .palettes()
                .into_iter()
                .map(|(kind, key, bones)| (kind, key, bones.iter().map(bits).collect()))
                .collect();
            snapshots.push(bits);
        });
        runs.push(snapshots);
    }
    assert_eq!(runs[0].len(), 6);
    assert!(runs[0] == runs[1], "four workers pose other bits than one");
}

fn bits(bone: &BoneTransform) -> [u32; 12] {
    let flat: Vec<u32> = bone.rows.iter().flatten().map(|value| value.to_bits()).collect();
    flat.try_into().expect("twelve")
}

/// The knight as the cook cooks it (`tools/cook/tests/render.rs` holds the cooked bytes to
/// these values).
fn knight() -> RenderSkeleton {
    let joint = |parent, translation, rotation, rows| RenderJoint {
        parent,
        rest: JointPose { translation, rotation },
        inverse_bind: BoneTransform { rows },
    };
    RenderSkeleton {
        joints: vec![
            joint(
                None,
                [0.0, 1.0, -0.5],
                [0.0, 1.0, 0.0, 0.0],
                [[-1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, -1.0], [0.0, 0.0, -1.0, -0.5]],
            ),
            joint(
                Some(0),
                [0.0, 0.25, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, -1.25], [0.0, 0.0, 1.0, 0.5]],
            ),
            joint(
                Some(1),
                [0.0, 0.125, 0.5],
                [0.0, 0.0, 0.0, 1.0],
                [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, -1.375], [0.0, 0.0, 1.0, 0.0]],
            ),
            joint(
                Some(2),
                [0.0, 0.25, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [[-1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, -1.625], [0.0, 0.0, -1.0, 0.0]],
            ),
            joint(
                Some(2),
                [0.25, 0.0, 0.0],
                [0.5, 0.5, 0.5, 0.5],
                [[0.0, 1.0, 0.0, -1.375], [0.0, 0.0, 1.0, 0.0], [1.0, 0.0, 0.0, -0.25]],
            ),
            joint(
                Some(3),
                [0.0, 0.125, 0.0],
                [0.0, 0.0, 0.0, 1.0],
                [[-1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, -1.75], [0.0, 0.0, -1.0, 0.0]],
            ),
        ],
    }
}

/// The depth and reach of a render skeleton, as [`Reference`] measures the walker's.
fn measure(skeleton: &RenderSkeleton) -> (usize, f64) {
    let mut depth = Vec::new();
    let mut reach: Vec<f64> = Vec::new();
    for joint in &skeleton.joints {
        let length =
            joint.rest.translation.iter().map(|&c| f64::from(c) * f64::from(c)).sum::<f64>().sqrt();
        let (d, r) = match joint.parent {
            None => (1, length),
            Some(parent) => (depth[usize::from(parent)] + 1, reach[usize::from(parent)] + length),
        };
        depth.push(d);
        reach.push(r);
    }
    (depth.into_iter().max().expect("joints"), reach.into_iter().fold(0.0, f64::max))
}

/// A character before its first advance is posed at rest, every palette the identity within
/// the bound: the walker's, and the knight's.
#[test]
fn a_palette_at_rest_is_the_identity() {
    let walker = Walker::cooked();
    let mut world = Characters::new(1, Library::walker(&walker.character));
    let walking = machine_ref("test/walker.machine");
    world.machine(&walker, walking, machine(1.0, IDLE, Vec::new()));
    let knight_machine = machine_ref("test/knight.machine");
    let knight_mesh: AssetRef<MeshAsset> =
        AssetRef::new(AssetId::from_name("characters/knight.mesh"));
    let knight = knight();
    knight.validate().expect("the knight is a render skeleton");
    let knight_bound = {
        let (depth, reach) = measure(&knight);
        Bound::of(depth, reach)
    };
    let skeleton = handle(AssetId::from_name("characters/knight.render-skeleton"), knight);
    let rig = RenderRig { skeleton, clips: Vec::new() };
    world.rigs.insert(knight_machine, knight_mesh, rig).expect("a rig of no clip");
    world.spawn(key(1), walking, Some(MESH));
    world.spawn(key(2), knight_machine, Some(knight_mesh));
    world.publish();
    assert_eq!(world.pose(1.0), PoseCounts { posed: 2, unrigged: 0, unclipped: 0 });
    let reference = Reference::walker(&walker.character);
    let walker_bound = Bound::of(reference.depth, reference.reach);
    let palettes = by_key(&world);
    let mut worst = Worst::default();
    worst.compare("the walker at rest", &palettes[&key(1)], &vec![IDENTITY; 64], &walker_bound);
    worst.compare("the knight at rest", &palettes[&key(2)], &[IDENTITY; 6], &knight_bound);
    // The reference's rest is the identity too.
    worst.compare(
        "the reference at rest",
        &palettes[&key(1)],
        &reference.palette(Shown::Rest),
        &walker_bound,
    );
    println!(
        "at rest, the worst: {:e} on the turn, {:e} on the translation",
        worst.turn, worst.translation
    );
}

/// At every phase the comparison holds, and in the blends between each pair of clips at the
/// weights zero, a half and one, every vertex of the walker's mesh skinned by the reference
/// in `f64`, its weights as bytes over 255, lies within `Mesh::radius` (TEXT 6).
#[test]
fn every_skinned_vertex_is_within_the_meshs_radius() {
    let walker = Walker::cooked();
    let reference = Reference::walker(&walker.character);
    let mesh = &walker.mesh;
    assert_eq!(mesh.vertices.len(), mesh.skin.len());
    let mut shown: Vec<Shown> = vec![Shown::Rest];
    for case in still_cases(&walker) {
        let Case::Still { state, phase, .. } = case else { unreachable!() };
        shown.push(Shown::Clip { clip: usize::from(state), phase, blend: None });
    }
    for case in blend_cases() {
        let Case::Blend { from, from_phase, to, to_phase } = case else { unreachable!() };
        for weight in [0.0, 0.5, 1.0] {
            let blend = Some((usize::from(from), from_phase, weight));
            shown.push(Shown::Clip { clip: usize::from(to), phase: to_phase, blend });
        }
    }
    let radius = f64::from(mesh.radius);
    let mut farthest = 0.0f64;
    for &shown in &shown {
        let palette = reference.palette(shown);
        for (vertex, skin) in mesh.vertices.iter().zip(&mesh.skin) {
            let position = vertex.position.map(f64::from);
            let mut skinned = [0.0f64; 3];
            for (joint, weight) in skin.joints.iter().zip(skin.weights) {
                let moved = apply(&palette[usize::from(*joint)], position);
                for axis in 0..3 {
                    skinned[axis] += f64::from(weight) / 255.0 * moved[axis];
                }
            }
            let distance = skinned.iter().map(|c| c * c).sum::<f64>().sqrt();
            assert!(distance <= radius, "{shown:?}: a vertex {distance} from the origin");
            farthest = farthest.max(distance);
        }
    }
    println!(
        "{} vertices in {} poses: the farthest {farthest:.6} m, the radius {radius:.6} m",
        mesh.vertices.len(),
        shown.len()
    );
}

// ---- The table ----

/// `insert` refuses a clip of another render skeleton and a clip of another joint count,
/// each naming the state, and leaves the table as it was; a pair inserted again is
/// replaced; a removed pair's rows are left out and counted.
#[test]
fn the_table_refuses_another_skeletons_clip_and_replaces_a_pair() {
    let walker = Walker::cooked();
    let mut world = Characters::new(1, Library::walker(&walker.character));
    let walking = machine_ref("test/walker.machine");
    world.machine(&walker, walking, machine(1.0, IDLE, Vec::new()));
    world.spawn(key(1), walking, Some(MESH));
    world.advance(1);

    let mut other_skeleton = walker.rig();
    let mut clip = (*walker.clips[1]).clone();
    clip.skeleton = AssetRef::new(AssetId::from_name("characters/knight.render-skeleton"));
    other_skeleton.clips[1] = Some(handle(walker.clips[1].id(), clip));
    let mut other_count = walker.rig();
    let wave = &walker.clips[2];
    let clip = RenderClip {
        joints: 63,
        samples: wave.samples.chunks(64).flat_map(|frame| frame[..63].to_vec()).collect(),
        ..(**wave).clone()
    };
    clip.validate().expect("a clip of 63 joints");
    other_count.clips[5] = Some(handle(wave.id(), clip));
    for (rig, state) in [(other_skeleton, 1), (other_count, 5)] {
        // A new pair is not held.
        let mesh = AssetRef::new(AssetId::from_name("another.mesh"));
        let refused = world.rigs.insert(walking, mesh, rig.clone()).expect_err("refused");
        assert_eq!(refused.kind(), ErrorKind::InvalidData);
        assert!(refused.message().contains(&format!("state {state}:")), "{}", refused.message());
        assert!(world.rigs.remove(walking, mesh).is_none());
        // A pair held keeps its rig.
        let refused = world.rigs.insert(walking, MESH, rig).expect_err("refused");
        assert!(refused.message().contains(&format!("state {state}:")), "{}", refused.message());
        assert_eq!(world.pose(1.0), PoseCounts { posed: 1, unrigged: 0, unclipped: 0 });
    }

    // Inserted again, the pair's rig is the new one: here one with no clip for the state.
    let bare = RenderRig { skeleton: walker.skeleton.clone(), clips: Vec::new() };
    world.rigs.insert(walking, MESH, bare).expect("a rig of no clip");
    assert_eq!(world.pose(1.0), PoseCounts { posed: 0, unrigged: 0, unclipped: 1 });
    let removed = world.rigs.remove(walking, MESH).expect("held");
    assert!(removed.clips.is_empty());
    assert_eq!(world.pose(1.0), PoseCounts { posed: 0, unrigged: 1, unclipped: 0 });
    assert!(world.rigs.remove(walking, MESH).is_none());
    world.rigs.insert(walking, MESH, walker.rig()).expect("the rig again");
    assert_eq!(world.pose(1.0), PoseCounts { posed: 1, unrigged: 0, unclipped: 0 });
}

/// `insert` refuses what the loaders would: a skeleton `validate` refuses, naming the
/// skeleton, and a clip `validate` refuses, naming the state, though a hand-built handle
/// carries it. The pair keeps its rig, and its row is posed as before: a clip of too few
/// samples or of no frame, had it been taken, would index past its samples while posing.
#[test]
fn the_table_refuses_what_the_loaders_would() {
    let walker = Walker::cooked();
    let mut world = Characters::new(1, Library::walker(&walker.character));
    let walking = machine_ref("test/walker.machine");
    world.machine(&walker, walking, machine(1.0, IDLE, Vec::new()));
    world.spawn(key(1), walking, Some(MESH));
    world.advance(2);
    world.advance(1);
    assert_eq!(world.pose(0.5), PoseCounts { posed: 1, unrigged: 0, unclipped: 0 });
    let before = by_key(&world);

    let mut bad_parent = (*walker.skeleton).clone();
    bad_parent.joints[1].parent = Some(1);
    let mut bad_skeleton = walker.rig();
    bad_skeleton.skeleton = handle(walker.skeleton.id(), bad_parent);
    let idle = &walker.clips[usize::from(IDLE)];
    let short = RenderClip { samples: idle.samples[..64].to_vec(), ..(**idle).clone() };
    let mut short_clip = walker.rig();
    short_clip.clips[usize::from(IDLE)] = Some(handle(idle.id(), short));
    let walk = &walker.clips[usize::from(WALK)];
    let empty = RenderClip { frames: 0, samples: Vec::new(), ..(**walk).clone() };
    let mut no_frame = walker.rig();
    no_frame.clips[4] = Some(handle(walk.id(), empty));
    let cases = [
        (bad_skeleton, "the render rig's skeleton: the render skeleton's parent"),
        (short_clip, "the render rig's state 0: the render clip's samples"),
        (no_frame, "the render rig's state 4: the render clip's frames"),
    ];
    for (rig, named) in cases {
        let refused = world.rigs.insert(walking, MESH, rig).expect_err("refused");
        assert_eq!(refused.kind(), ErrorKind::InvalidData);
        assert!(refused.message().starts_with(named), "{}", refused.message());
        assert_eq!(world.pose(0.5), PoseCounts { posed: 1, unrigged: 0, unclipped: 0 });
        assert!(by_key(&world) == before, "{named}: the pair's rig changed");
    }
}

// ---- The hand-over ----

/// A world of `count` walkers spawned in descending key order, advanced a tick and posed.
fn posed_walkers(walker: &Walker, count: u64) -> Characters {
    let mut world = Characters::new(1, Library::walker(&walker.character));
    let walking = machine_ref("test/walker.machine");
    world.machine(walker, walking, machine(1.0, WALK, Vec::new()));
    for n in (1..=count).rev() {
        world.spawn(key(n), walking, Some(MESH));
    }
    world.advance(1);
    let counts = world.pose(1.0);
    assert_eq!(counts.posed as u64, count);
    world
}

/// A recording closure is handed each palette once, in ascending key order, under the
/// world's kind, each of the walker's 64 joints.
#[test]
fn the_hand_over_hands_each_palette_once_in_key_order() {
    let walker = Walker::cooked();
    let world = posed_walkers(&walker, 5);
    let palettes = world.palettes();
    let keys: Vec<StableKey> = palettes.iter().map(|(_, key, _)| *key).collect();
    let mut sorted: Vec<StableKey> = (1..=5).map(key).collect();
    sorted.sort_unstable();
    assert_eq!(keys, sorted);
    assert!(
        palettes.iter().all(|(kind, _, bones)| *kind == WorldKind::Server && bones.len() == 64)
    );
}

/// A closure that answers `ResourceExhausted` at the `k`th palette is called no more: `k`
/// were handed, and that one and every one after are counted as not.
#[test]
fn an_exhausted_closure_stops_the_hand_over_and_counts_the_rest() {
    let walker = Walker::cooked();
    let world = posed_walkers(&walker, 5);
    for k in 0..=5u32 {
        let mut calls = 0;
        let handed = world.hand_over(|_, _, _| {
            calls += 1;
            if calls > k {
                Err(Error::new(ErrorKind::ResourceExhausted, "the palettes are full"))
            } else {
                Ok(())
            }
        });
        let expected = HandOver { handed: k.min(5), exhausted: 5 - k.min(5) };
        assert_eq!(handed.expect("exhaustion is counted"), expected, "exhausted at {k}");
        assert_eq!(calls, (k + 1).min(5), "exhausted at {k}");
    }
}

/// Any other error from the closure is returned at once.
#[test]
fn another_error_from_the_closure_is_returned() {
    let walker = Walker::cooked();
    let world = posed_walkers(&walker, 5);
    let mut calls = 0;
    let error = world
        .hand_over(|_, _, _| {
            calls += 1;
            if calls == 2 {
                Err(Error::new(ErrorKind::InvalidData, "a broken palette"))
            } else {
                Ok(())
            }
        })
        .expect_err("returned");
    assert_eq!((error.kind(), error.message()), (ErrorKind::InvalidData, "a broken palette"));
    assert_eq!(calls, 2);
}

/// An empty table leaves every character out, counted, and the hand-over calls nothing.
#[test]
fn an_empty_table_leaves_every_character_out_counted() {
    let walker = Walker::cooked();
    let mut world = posed_walkers(&walker, 3);
    world.rigs = RenderRigs::new();
    assert_eq!(world.pose(1.0), PoseCounts { posed: 0, unrigged: 3, unclipped: 0 });
    let handed = world.hand_over(|_, _, _| panic!("nothing is posed")).expect("no call");
    assert_eq!(handed, HandOver::default());
}
