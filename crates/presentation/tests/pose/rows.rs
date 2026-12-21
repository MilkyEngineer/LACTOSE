//! Which rows are posed, and at which phase a frame shows each (`README.md`, "Which rows are
//! posed" and "Which phase a frame shows"): a walker advanced by anim's systems at its
//! clips' rates, its phase on a frame held to the reference at the phase the rule gives,
//! and the frames the rule shows the newer phase on held to the newer bit for bit.

use lactose_anim::{Condition, Phase, StateMachine, Transition};
use lactose_asset_api::{AssetId, AssetRef};
use lactose_core::StableKey;
use lactose_math::Scalar;
use lactose_presentation::{PoseCounts, RenderRig};
use lactose_renderer::BoneTransform;
use lactose_scene_gen::Character;

use super::reference::{Bound, Reference, Shown, Worst};
use super::world::{
    Characters, IDLE, Library, MESH, WALK, WAVE, Walker, machine, machine_ref, sim_clip,
};
use crate::common::key;

/// The machine every row of these tests runs, under its one name.
fn play() -> AssetRef<StateMachine> {
    machine_ref("test/play.machine")
}

/// The flag that changes the state, and the trigger that enters it again.
const CHANGE: u8 = 1;
const AGAIN: u8 = 2;

/// A walker on the world, its reference and its bound.
struct Fixture {
    walker: Walker,
    reference: Reference,
    bound: Bound,
    world: Characters,
}

/// The character these tests watch.
fn watched() -> StableKey {
    key(1)
}

impl Fixture {
    /// A world whose [`play`] machine is `machine`, with the watched walker spawned and
    /// published once, before its first advance.
    fn new(machine: StateMachine) -> Self {
        let mut fixture = Self::empty(machine);
        fixture.world.spawn(watched(), play(), Some(MESH));
        fixture.world.publish();
        fixture
    }

    /// A world whose [`play`] machine is `machine`, and no character.
    fn empty(machine: StateMachine) -> Self {
        Self::empty_over(machine, Library::walker)
    }

    /// A world whose [`play`] machine is `machine`, over the sim assets `library` makes of
    /// the walker, and no character.
    fn empty_over(machine: StateMachine, library: fn(&Character) -> Library) -> Self {
        let walker = Walker::cooked();
        let reference = Reference::walker(&walker.character);
        let bound = Bound::of(reference.depth, reference.reach);
        let mut world = Characters::new(1, library(&walker.character));
        world.machine(&walker, play(), machine);
        Self { walker, reference, bound, world }
    }

    /// The units state `state`'s clip advances a tick at speed one.
    fn rate(&self, state: u16) -> u32 {
        let ticks = self.walker.character.clips()[usize::from(state)].ticks;
        Phase::rate(ticks, Scalar::ONE)
    }

    /// The watched row's phase and state in the world.
    fn now(&self) -> (Option<u16>, Phase) {
        let state = self.world.state(watched());
        (state.state(), state.phase())
    }

    /// The watched row's palette at `fraction`.
    fn palette(&mut self, fraction: f32) -> Vec<BoneTransform> {
        self.world.palette(watched(), fraction)
    }

    /// The watched row's palette at `fraction` is the reference's of `shown`.
    #[track_caller]
    fn shows(&mut self, fraction: f32, shown: Shown) -> Vec<BoneTransform> {
        let palette = self.palette(fraction);
        let what = format!("at {fraction}, {shown:?}");
        Worst::default().compare(&what, &palette, &self.reference.palette(shown), &self.bound);
        palette
    }

    /// The watched row's palette at `fraction` is the reference's of `state`'s clip at
    /// `phase`, unblended.
    #[track_caller]
    fn shows_phase(&mut self, fraction: f32, state: u16, phase: u32) -> Vec<BoneTransform> {
        self.shows(fraction, Shown::Clip { clip: usize::from(state % 3), phase, blend: None })
    }

    /// The frame shows the newer snapshot's phase at every fraction, bit for bit.
    #[track_caller]
    fn shows_the_newer(&mut self) {
        let newer = self.palette(1.0);
        for fraction in [0.0, 0.25, 0.5, 0.75] {
            assert!(self.palette(fraction) == newer, "at {fraction}, not the newer phase");
        }
    }
}

/// A transition from `from` to `to` under `condition`, entering at phase zero.
fn transition(from: u16, to: u16, condition: Condition, blend: u16) -> Transition {
    Transition {
        from: Some(from),
        to,
        conditions: vec![condition],
        blend_ticks: blend,
        keep_phase: false,
        entry_phase: Phase::ZERO,
    }
}

/// The pair of one tick: at the fraction one the newer phase, at zero the older one bit for
/// bit (the palette the frame before showed at one), and between them the older phase
/// stepped on by the fraction of the tick's advance, rounded down. The first frame after
/// the first advance pairs it with the row unset, and shows the newer.
#[test]
fn a_character_is_posed_from_the_newer_snapshot_and_its_phase_interpolated_over_a_tick() {
    let mut fixture = Fixture::new(machine(1.0, IDLE, Vec::new()));
    let rate = fixture.rate(IDLE);
    fixture.world.advance(1);
    assert_eq!(fixture.now(), (Some(IDLE), Phase(rate)));
    fixture.shows_the_newer();
    let mut before = fixture.shows_phase(1.0, IDLE, rate);
    for tick in 2..=5u32 {
        fixture.world.advance(1);
        let (older, newer) = (rate * (tick - 1), rate * tick);
        assert_eq!(fixture.now(), (Some(IDLE), Phase(newer)));
        assert!(fixture.palette(0.0) == before, "tick {tick}: at zero, the older bit for bit");
        fixture.shows_phase(0.0, IDLE, older);
        fixture.shows_phase(0.5, IDLE, older + rate / 2);
        fixture.shows_phase(0.25, IDLE, older + rate / 4);
        before = fixture.shows_phase(1.0, IDLE, newer);
    }
}

/// A pair three ticks apart is interpolated over the three ticks' advance.
#[test]
fn a_phase_is_interpolated_across_a_pair_of_several_ticks() {
    let mut fixture = Fixture::new(machine(1.0, IDLE, Vec::new()));
    let rate = fixture.rate(IDLE);
    fixture.world.advance(2);
    let before = fixture.shows_phase(1.0, IDLE, 2 * rate);
    fixture.world.advance(3);
    assert_eq!(fixture.now(), (Some(IDLE), Phase(5 * rate)));
    assert!(fixture.palette(0.0) == before);
    fixture.shows_phase(0.25, IDLE, 2 * rate + 3 * rate / 4);
    fixture.shows_phase(0.5, IDLE, 2 * rate + 3 * rate / 2);
    fixture.shows_phase(0.75, IDLE, 2 * rate + (9 * rate) / 4);
    fixture.shows_phase(1.0, IDLE, 5 * rate);
}

/// A looping clip's pair across its wrap is interpolated by the wrapping difference: half
/// way is past the wrap, a quarter of the way before it.
#[test]
fn a_phase_is_interpolated_across_a_looping_clips_wrap() {
    let mut fixture = Fixture::new(machine(1.0, IDLE, Vec::new()));
    let rate = fixture.rate(IDLE);
    let ticks = fixture.walker.character.clips()[usize::from(IDLE)].ticks;
    fixture.world.advance(ticks - 1);
    let older = rate.wrapping_mul(ticks - 1);
    fixture.world.advance(2);
    let newer = rate.wrapping_mul(ticks + 1);
    assert_eq!(fixture.now(), (Some(IDLE), Phase(newer)));
    assert!(newer < older, "the pair is across the wrap");
    let half = older.wrapping_add(rate);
    assert!(half < older, "half way is past the wrap");
    fixture.shows_phase(0.5, IDLE, half);
    let quarter = older.wrapping_add(rate / 2);
    assert!(quarter > older, "a quarter of the way is before it");
    fixture.shows_phase(0.25, IDLE, quarter);
    fixture.shows_phase(1.0, IDLE, newer);
}

/// A one-shot that reaches `Phase::END` between the two snapshots is interpolated toward
/// `END`, its last frame.
#[test]
fn a_one_shot_reaching_its_end_between_the_two_is_interpolated_to_it() {
    let mut fixture = Fixture::new(machine(1.0, WAVE, Vec::new()));
    let rate = fixture.rate(WAVE);
    let ticks = fixture.walker.character.clips()[usize::from(WAVE)].ticks;
    fixture.world.advance(ticks - 1);
    let older = rate * (ticks - 1);
    fixture.world.advance(2);
    assert_eq!(fixture.now(), (Some(WAVE), Phase::END));
    let delta = Phase::END.0 - older;
    fixture.shows_phase(0.5, WAVE, older + delta / 2);
    fixture.shows_phase(1.0, WAVE, Phase::END.0);
}

/// Across a cut the newer phase is shown at every fraction.
#[test]
fn no_phase_is_interpolated_across_a_cut() {
    let mut fixture = Fixture::new(machine(1.0, IDLE, Vec::new()));
    let rate = fixture.rate(IDLE);
    fixture.world.advance(2);
    fixture.world.cut_next();
    fixture.world.advance(1);
    assert!(fixture.world.frame().newer().cut());
    fixture.shows_the_newer();
    fixture.shows_phase(1.0, IDLE, 3 * rate);
}

/// Across a change of state the newer state at its phase is shown at every fraction.
#[test]
fn no_phase_is_interpolated_across_a_state_change() {
    let change = transition(IDLE, WALK, Condition::Flag { bit: CHANGE, set: true }, 0);
    let mut fixture = Fixture::new(machine(1.0, IDLE, vec![change]));
    fixture.world.advance(2);
    fixture.world.params(watched(), |params| params.set_flag(CHANGE, true));
    fixture.world.advance(1);
    let walk = fixture.rate(WALK);
    assert_eq!(fixture.now(), (Some(WALK), Phase(walk)));
    fixture.shows_the_newer();
    fixture.shows_phase(1.0, WALK, walk);
}

/// Across a re-entry of the same state, the newer phase is shown at every fraction: the
/// ticks in the state do not follow the older's.
#[test]
fn no_phase_is_interpolated_across_a_re_entry() {
    let again = transition(IDLE, IDLE, Condition::Trigger(AGAIN), 0);
    let mut fixture = Fixture::new(machine(1.0, IDLE, vec![again]));
    let rate = fixture.rate(IDLE);
    fixture.world.advance(3);
    fixture.world.params(watched(), |params| params.trigger(AGAIN));
    fixture.world.advance(2);
    assert_eq!(fixture.now(), (Some(IDLE), Phase(2 * rate)));
    assert_eq!(fixture.world.state(watched()).ticks_in_state(), 2);
    fixture.shows_the_newer();
    fixture.shows_phase(1.0, IDLE, 2 * rate);
}

/// A row whose state differs between the two though its ticks in the state grew by the ticks
/// between them shows the newer phase at every fraction. Anim's step makes no such pair, but
/// a state written whole can, as a replicated one is: here the watched row is given, before
/// the newer publication, the state of a row spawned beside it that entered the walk when
/// it entered the idle.
#[test]
fn a_state_changed_with_its_ticks_following_shows_the_newer() {
    let mut fixture = Fixture::empty(machine(1.0, IDLE, Vec::new()));
    let walking = machine_ref("test/walking.machine");
    fixture.world.machine(&fixture.walker, walking, machine(1.0, WALK, Vec::new()));
    let beside = key(2);
    fixture.world.spawn(watched(), play(), Some(MESH));
    fixture.world.spawn(beside, walking, Some(MESH));
    fixture.world.publish();
    fixture.world.advance(2);
    assert_eq!(fixture.world.state(watched()).ticks_in_state(), 2);
    fixture.world.step();
    let walked = fixture.world.state(beside);
    assert_eq!((walked.state(), walked.ticks_in_state()), (Some(WALK), 3));
    *fixture.world.world_mut().get_mut(watched()).expect("a character") = walked;
    fixture.world.publish();
    let walk = fixture.rate(WALK);
    assert_eq!(fixture.now(), (Some(WALK), Phase(3 * walk)));
    fixture.shows_the_newer();
    fixture.shows_phase(1.0, WALK, 3 * walk);
}

/// A one-shot whose newer phase is below its older one, in one state with its ticks
/// following, shows the newer phase at every fraction. Here the watched row, waving, is
/// given before the newer publication the state of a slower row beside it, a tick further
/// into the wave and so at a lower phase.
#[test]
fn a_one_shot_whose_newer_phase_is_below_the_older_shows_the_newer() {
    let mut fixture = Fixture::empty(machine(1.0, WAVE, Vec::new()));
    let slow = machine_ref("test/slow-wave.machine");
    fixture.world.machine(&fixture.walker, slow, machine(0.5, WAVE, Vec::new()));
    let beside = key(2);
    fixture.world.spawn(watched(), play(), Some(MESH));
    fixture.world.spawn(beside, slow, Some(MESH));
    fixture.world.publish();
    fixture.world.advance(3);
    let older = fixture.world.state(watched());
    assert_eq!((older.state(), older.ticks_in_state()), (Some(WAVE), 3));
    fixture.world.step();
    let slower = fixture.world.state(beside);
    assert_eq!((slower.state(), slower.ticks_in_state()), (Some(WAVE), 4));
    assert!(slower.phase().0 < older.phase().0, "{:?} {:?}", slower.phase(), older.phase());
    *fixture.world.world_mut().get_mut(watched()).expect("a character") = slower;
    fixture.world.publish();
    fixture.shows_the_newer();
    fixture.shows_phase(1.0, WAVE, slower.phase().0);
}

/// A state whose sim clip loops while its render clip is a one-shot (`README.md`, "Which
/// rows are posed"): across the sim clip's wrap the newer phase is below the older, and the
/// frame shows the newer at every fraction.
#[test]
fn a_one_shot_render_clip_over_a_looping_sim_clip_shows_the_newer_across_its_wrap() {
    let library = |character: &Character| Library::walker(character).looping(character, WAVE);
    let mut fixture = Fixture::empty_over(machine(1.0, WAVE, Vec::new()), library);
    fixture.world.spawn(watched(), play(), Some(MESH));
    fixture.world.publish();
    let rate = fixture.rate(WAVE);
    let ticks = fixture.walker.character.clips()[usize::from(WAVE)].ticks;
    fixture.world.advance(ticks - 1);
    let older = rate.wrapping_mul(ticks - 1);
    fixture.world.advance(2);
    let newer = rate.wrapping_mul(ticks + 1);
    assert_eq!(fixture.now(), (Some(WAVE), Phase(newer)));
    assert!(newer < older, "the pair is across the sim clip's wrap");
    fixture.shows_the_newer();
    fixture.shows_phase(1.0, WAVE, newer);
}

/// The fraction is clamped as `interpolate` clamps it: NaN, infinity and two are one, and
/// -0.5 and negative infinity zero.
#[test]
fn the_fraction_is_clamped_to_zero_to_one_and_nan_is_one() {
    let mut fixture = Fixture::new(machine(1.0, IDLE, Vec::new()));
    fixture.world.advance(2);
    fixture.world.advance(1);
    let one = fixture.palette(1.0);
    let zero = fixture.palette(0.0);
    assert!(one != zero, "the two snapshots' phases differ");
    for fraction in [f32::NAN, f32::INFINITY, 2.0] {
        assert!(fixture.palette(fraction) == one, "{fraction} is not shown as one");
    }
    for fraction in [-0.5, f32::NEG_INFINITY] {
        assert!(fixture.palette(fraction) == zero, "{fraction} is not shown as zero");
    }
}

/// A row held between the two (its clip missing from the region for a tick), whose ticks
/// in its state did not advance with the ticks, shows the newer phase.
#[test]
fn a_row_held_between_the_two_shows_the_newer() {
    let mut fixture = Fixture::new(machine(1.0, IDLE, Vec::new()));
    let rate = fixture.rate(IDLE);
    fixture.world.advance(2);
    fixture.world.pin(&[sim_clip(IDLE, false).id()]);
    fixture.world.step();
    fixture.world.pin(&[]);
    fixture.world.advance(1);
    assert_eq!(fixture.now(), (Some(IDLE), Phase(3 * rate)));
    assert_eq!(fixture.world.state(watched()).ticks_in_state(), 3);
    fixture.shows_the_newer();
    fixture.shows_phase(1.0, IDLE, 3 * rate);
}

/// A row the older snapshot lacks shows the newer.
#[test]
fn a_row_the_older_lacks_shows_the_newer() {
    let mut fixture = Fixture::empty(machine(1.0, IDLE, Vec::new()));
    fixture.world.publish();
    fixture.world.spawn(watched(), play(), Some(MESH));
    fixture.world.advance(1);
    assert!(fixture.world.frame().older().get::<lactose_anim::AnimState>(watched()).is_none());
    fixture.shows_the_newer();
    let rate = fixture.rate(IDLE);
    fixture.shows_phase(1.0, IDLE, rate);
}

/// A row unset in the older snapshot, before its first advance, shows the newer.
#[test]
fn a_row_unset_in_the_older_shows_the_newer() {
    let mut fixture = Fixture::new(machine(1.0, WALK, Vec::new()));
    let older = fixture.world.frame().newer().get::<lactose_anim::AnimState>(watched());
    assert_eq!(older.map(|state| state.state()), Some(None));
    fixture.world.advance(1);
    fixture.shows_the_newer();
    let rate = fixture.rate(WALK);
    fixture.shows_phase(1.0, WALK, rate);
}

/// A row whose count of ticks in its state is zero in the older snapshot, in a state: it
/// entered the state on a tick whose region lacked the state's clip. It shows the newer.
#[test]
fn a_row_whose_older_count_is_zero_shows_the_newer() {
    let mut fixture = Fixture::new(machine(1.0, IDLE, Vec::new()));
    fixture.world.pin(&[sim_clip(IDLE, false).id()]);
    fixture.world.advance(1);
    let entered = fixture.world.state(watched());
    assert_eq!((entered.state(), entered.ticks_in_state()), (Some(IDLE), 0));
    fixture.world.pin(&[]);
    fixture.world.advance(1);
    let rate = fixture.rate(IDLE);
    assert_eq!(fixture.now(), (Some(IDLE), Phase(rate)));
    assert_eq!(fixture.world.state(watched()).ticks_in_state(), 1);
    fixture.shows_the_newer();
    fixture.shows_phase(1.0, IDLE, rate);
}

/// A blending row's incoming phase is interpolated, and its outgoing state, phase and
/// weight are the newer snapshot's at every fraction.
#[test]
fn a_blending_rows_outgoing_side_is_the_newers_at_every_fraction() {
    let change = transition(WALK, IDLE, Condition::Flag { bit: CHANGE, set: true }, 8);
    let mut fixture = Fixture::new(machine(1.0, WALK, vec![change]));
    let (idle, walk) = (fixture.rate(IDLE), fixture.rate(WALK));
    fixture.world.advance(3);
    fixture.world.params(watched(), |params| params.set_flag(CHANGE, true));
    fixture.world.advance(1);
    fixture.world.advance(1);
    let state = fixture.world.state(watched());
    assert_eq!((state.state(), state.phase()), (Some(IDLE), Phase(2 * idle)));
    let blend = state.blend().expect("blending");
    assert_eq!((blend.from, blend.phase, blend.weight.to_f64()), (WALK, Phase(5 * walk), 0.75));
    let outgoing = Some((usize::from(WALK), 5 * walk, 0.75));
    for (fraction, phase) in [(0.0, idle), (0.5, idle + idle / 2), (1.0, 2 * idle)] {
        let shown = Shown::Clip { clip: usize::from(IDLE), phase, blend: outgoing };
        fixture.shows(fraction, shown);
    }
}

/// A row with `AnimState` but no `MeshInstance`, or no `AnimRig`, is no character: passed
/// over and counted nowhere.
#[test]
fn a_row_without_a_mesh_or_a_rig_is_passed_over_uncounted() {
    let mut fixture = Fixture::new(machine(1.0, IDLE, Vec::new()));
    fixture.world.spawn(key(2), play(), None);
    let unrigged = (
        lactose_physics_api::Transform::IDENTITY,
        lactose_anim::AnimState::UNSET,
        lactose_present_api::MeshInstance::new(MESH),
    );
    fixture.world.world_mut().spawn(key(3), crate::common::REGION, unrigged).expect("spawned");
    fixture.world.advance(1);
    let newer = fixture.world.frame().newer();
    assert!(newer.get::<lactose_anim::AnimState>(key(2)).is_some());
    assert!(newer.get::<lactose_anim::AnimState>(key(3)).is_some());
    assert_eq!(fixture.world.pose(1.0), PoseCounts { posed: 1, unrigged: 0, unclipped: 0 });
}

/// Spawns `key(n)` driven by `machine`, under the walker's rig changed by `change`.
fn left_out(
    fixture: &mut Fixture,
    n: u64,
    machine: StateMachine,
    change: impl FnOnce(&mut RenderRig),
) {
    let reference = machine_ref(&format!("test/left-out-{n}.machine"));
    fixture.world.machine(&fixture.walker, reference, machine);
    let mut rig = fixture.walker.rig();
    change(&mut rig);
    fixture.world.rigs.insert(reference, MESH, rig).expect("a rig");
    fixture.world.spawn(key(n), reference, Some(MESH));
}

/// The walker's rig with no clip for idle or its copy.
fn no_idle(rig: &mut RenderRig) {
    rig.clips[usize::from(IDLE)] = None;
    rig.clips[usize::from(IDLE) + 3] = None;
}

/// The walker's rig with its first clip alone.
fn first_alone(rig: &mut RenderRig) {
    rig.clips.truncate(1);
}

/// Each reason a row is left out, counted apart: a pair of machine and mesh the table does
/// not hold; a state whose clip is `None` in its rig, or past the rig's clips; and, while
/// it blends, an outgoing state with no clip, posed once the blend ends.
#[test]
fn each_reason_a_row_is_left_out_is_counted() {
    let mut fixture = Fixture::new(machine(1.0, IDLE, Vec::new()));
    let another: AssetRef<lactose_present_api::MeshAsset> =
        AssetRef::new(AssetId::from_name("another.mesh"));
    fixture.world.spawn(key(2), play(), Some(another));
    // In idle, whose clip is `None`.
    left_out(&mut fixture, 3, machine(1.0, IDLE, Vec::new()), no_idle);
    // In walk, past the rig's one clip.
    left_out(&mut fixture, 4, machine(1.0, WALK, Vec::new()), first_alone);
    // From idle, whose clip is `None`, to walk, blending over eight ticks.
    let blend = transition(IDLE, WALK, Condition::TicksAtLeast(1), 8);
    left_out(&mut fixture, 5, machine(1.0, IDLE, vec![blend]), no_idle);

    fixture.world.advance(2);
    let blending = fixture.world.state(key(5));
    assert_eq!(blending.state(), Some(WALK));
    assert!(blending.blend().is_some());
    assert_eq!(fixture.world.pose(1.0), PoseCounts { posed: 1, unrigged: 1, unclipped: 3 });
    fixture.world.advance(8);
    assert!(fixture.world.state(key(5)).blend().is_none());
    assert_eq!(fixture.world.pose(1.0), PoseCounts { posed: 2, unrigged: 1, unclipped: 2 });
}
