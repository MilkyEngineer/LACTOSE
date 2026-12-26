//! A remote character posed in the state its sample names, at the sample's phase
//! (`README.md`, "Which phase a frame shows"): a walker's whole round told every four ticks and
//! sampled six ticks behind at 144 frames a second, each frame held to the reference; the rows
//! whose sample decides nothing, posed as the snapshots alone pose them, bit for bit; and the
//! clips a sampled row is left out for want of.

use lactose_anim::{AnimState, Condition, Phase, StateMachine, Transition};
use lactose_core::{StableKey, Tick};
use lactose_ecs::WorldKind;
use lactose_math::{Quat, Vec3};
use lactose_net_api::{InterpolationSlot, RemoteSlot};
use lactose_net_host::interpolation::{
    PresentationTime, ReceivedPhase, ReceivedState, SampleStatus,
};
use lactose_net_host::{InterpolationBuffer, InterpolationReader, InterpolationWriter};
use lactose_presentation::{
    PoseCounts, PresentView, Presentation, RemotePhase, RemotePhases, RemoteView,
};
use lactose_reflect::Reflect;
use lactose_renderer::BoneTransform;

use super::reference::{Bound, IDENTITY, Reference, Shown, Worst};
use super::world::{Characters, IDLE, Library, MESH, WALK, WAVE, Walker, machine, machine_ref};
use crate::common::{Ignored, key, view};

/// The flag a walker walks by, and the trigger that has it wave.
const WALKING: u8 = 0;
const WAVES: u8 = 0;

/// The machine every character here runs, and the one whose rig has no idle clip.
pub const WALKER: &str = "test/remote.machine";
const NO_IDLE: &str = "test/no-idle.machine";

/// The walker's machine as `lactose-scene-gen` cooks it: idle to walk and back by the flag,
/// idle to wave by the trigger and back once it has played out, each a blend of eight ticks.
fn walkers_machine() -> StateMachine {
    let transition = |from, to, condition| Transition {
        from: Some(from),
        to,
        conditions: vec![condition],
        blend_ticks: 8,
        keep_phase: false,
        entry_phase: Phase::ZERO,
    };
    let transitions = vec![
        transition(IDLE, WALK, Condition::Flag { bit: WALKING, set: true }),
        transition(WALK, IDLE, Condition::Flag { bit: WALKING, set: false }),
        transition(IDLE, WAVE, Condition::Trigger(WAVES)),
        transition(WAVE, IDLE, Condition::Finished),
    ];
    machine(1.0, IDLE, transitions)
}

/// The byte offset of `AnimState`'s field `name`, read from the registry as the wire's form is
/// built.
pub fn offset(name: &str) -> u16 {
    let fields = AnimState::SCHEMA.info().layout().fields();
    let field = fields.iter().find(|field| field.name() == name).expect("a field of the state");
    u16::try_from(field.offset()).expect("a small component")
}

/// The `u32` of `row` at `offset`, as the receiver reads it.
fn word(row: &AnimState, offset: u16) -> u32 {
    let at = usize::from(offset);
    let bytes = &bytemuck::bytes_of(row)[at..at + 4];
    u32::from_ne_bytes(bytes.try_into().expect("four bytes"))
}

/// The phase the receiver hands the buffer for `row`.
pub fn received(row: &AnimState) -> ReceivedPhase {
    ReceivedPhase { of: word(row, offset("state")), phase: word(row, offset("phase")) }
}

/// The state of a character at each tick of a walker's schedule: `rows[t]` after `t` ticks. It
/// stands for its first twenty, then walks for 180, stands for 20, waves for 90 and stands for
/// 10, over and over, as a walker of the session does.
pub fn schedule(walker: &Walker, ticks: u32) -> Vec<AnimState> {
    let mut server = Characters::new(1, Library::walker(&walker.character));
    server.machine(walker, machine_ref(WALKER), walkers_machine());
    server.spawn(key(1), machine_ref(WALKER), None);
    let mut rows = vec![server.state(key(1))];
    for tick in 1..=ticks {
        let cycle = (tick + ROUND - WALKS) % ROUND;
        server.params(key(1), |params| {
            params.set_flag(WALKING, cycle < 180);
            if cycle == 200 {
                params.trigger(WAVES);
            }
        });
        server.step();
        rows.push(server.state(key(1)));
    }
    rows
}

/// The ticks of a walker's round, and the tick of [`schedule`] at which its first walk begins.
const ROUND: u32 = 300;
pub const WALKS: u32 = 20;

/// A client's replicated world, its interpolation buffer and its schedule.
pub struct Client {
    pub world: Characters,
    pub presentation: Option<Presentation>,
    writer: InterpolationWriter,
    pub reader: InterpolationReader,
}

/// What a frame's samples said and what the pose did.
struct Frame {
    samples: Vec<RemotePhase>,
    counts: PoseCounts,
    palettes: Vec<(StableKey, Vec<BoneTransform>)>,
}

impl Client {
    /// A world on `workers` frame workers, and a buffer of `slots`.
    pub fn new(walker: &Walker, workers: u32, slots: u32) -> Self {
        let library = Library::walker(&walker.character);
        let mut world = Characters::of(WorldKind::Client, workers, library);
        world.machine(walker, machine_ref(WALKER), walkers_machine());
        let (writer, reader) = InterpolationBuffer::split(slots);
        Self { world, presentation: Some(Presentation::new()), writer, reader }
    }

    /// Spawns a remote character in `row`, driven by `machine`.
    pub fn remote(&mut self, key: StableKey, machine: &str, row: AnimState) -> InterpolationSlot {
        self.world.spawn(key, machine_ref(machine), Some(MESH));
        self.stage(key, row);
        self.slot(key)
    }

    /// Gives the row of `key` a slot.
    fn slot(&mut self, key: StableKey) -> InterpolationSlot {
        let slot = self.writer.allocate().expect("a free slot");
        self.world.world_mut().insert(key, RemoteSlot { slot }).expect("inserted");
        slot
    }

    /// Writes the newest received state of `key`'s row, as the input sync point does.
    fn stage(&mut self, key: StableKey, row: AnimState) {
        *self.world.world_mut().get_mut(key).expect("a character") = row;
    }

    /// Pushes a state of `phase` at `tick`, `teleported` at that tick or never.
    pub fn push(&mut self, slot: InterpolationSlot, tick: u32, phase: ReceivedPhase, jump: bool) {
        let state = ReceivedState {
            tick: Tick(tick),
            teleported: Tick(if jump { tick } else { 0 }),
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            phase,
        };
        self.writer.push(slot, state).expect("a live slot");
    }

    /// The frame at `fraction` of the pair: the schedule with its remote rows sampled at `at`,
    /// if it is given, then the pose by what the schedule lends.
    fn frame(&mut self, at: Option<PresentationTime>, fraction: f32) -> Frame {
        let mut presentation = self.presentation.take().expect("between frames");
        let reader = self.reader.clone();
        let (presentation, samples, counts) =
            self.world.in_frame(move |ctx, frame, poses, rigs| {
                let remote = at.map(|at| RemoteView { buffer: &reader, at });
                presentation.frame(frame, &PresentView { remote, ..view(fraction) }, &mut Ignored);
                let samples = presentation.phases();
                let (of, phase) = (offset("state"), offset("phase"));
                let remote = RemotePhases { samples, of, phase };
                let counts = poses.pose(ctx, frame, fraction, rigs, Some(remote));
                let samples = samples.to_vec();
                (presentation, samples, counts)
            });
        self.presentation = Some(presentation);
        Frame { samples, counts, palettes: self.palettes() }
    }

    /// The palettes the snapshots alone give at `fraction`: the pose given no remote phase.
    fn by_the_snapshots(&mut self, fraction: f32) -> Vec<(StableKey, Vec<BoneTransform>)> {
        self.world.pose(fraction);
        self.palettes()
    }

    fn palettes(&self) -> Vec<(StableKey, Vec<BoneTransform>)> {
        self.world.palettes().into_iter().map(|(_, key, bones)| (key, bones)).collect()
    }
}

/// The server time `units` 65536ths of a tick after tick 0.
fn time(units: u64) -> PresentationTime {
    let tick = u32::try_from(units >> 16).expect("a short run");
    PresentationTime { tick: Tick(tick), fraction: (units & 0xFFFF) as u16 }
}

/// What a round's frames showed beside the phase, over [`ROUND`] ticks of sampled time.
#[derive(Default, PartialEq, Eq, Debug)]
struct Remainders {
    /// Frames whose phase stands, since what is playing changes between the two states around
    /// the sampled time.
    standing: u32,
    /// Frames sampled at a time at which the server's character blends, drawn with no blend.
    undrawn: u32,
    /// Frames drawn with a blend.
    drawn: u32,
}

/// The ticks between two states a client is told of an entity near it, and how far behind the
/// newest tick the buffer is sampled (D204).
const TOLD: u32 = 4;
const BEHIND: u32 = 6;

/// A walker's round of walk, idle, wave, idle and walk again, told every four ticks and sampled
/// six ticks behind at 144 frames a second, from each of the four ticks the telling can begin
/// on. Every frame is sampled as interpolated and shows the state the server's character was
/// last told in at the sampled time, at the sample's phase, held to the reference; none is what
/// the newest row alone would show; and in one state the phase never goes back. A blend is
/// drawn where the sample is of what the row is of, and is the row's. The two remainders of
/// the README are counted over the round: the frames whose phase stands, and the frames of a
/// blend not drawn.
#[test]
fn a_remote_walkers_round_is_posed_in_the_state_and_at_the_phase_its_sample_names() {
    let walker = Walker::cooked();
    let reference = Reference::walker(&walker.character);
    let bound = Bound::of(reference.depth, reference.reach);
    let rows = schedule(&walker, WALKS + ROUND + 2 * WALKS + BEHIND);
    let mut worst = Worst::default();
    let mut counted = Vec::new();
    for begin in 0..TOLD {
        let mut client = Client::new(&walker, 1, 16);
        let slot = client.remote(key(1), WALKER, rows[0]);
        let mut remainders = Remainders::default();
        let mut entered = Vec::new();
        let mut last: Option<(u16, u32)> = None;
        let mut now = 0;
        // 144 frames a second are twelve in five ticks: the round, then 20 ticks of the walk
        // that follows it.
        for frame in 0..(ROUND + WALKS) * 12 / 5 {
            let units = (u64::from(WALKS) << 16) + ((u64::from(frame) * 5) << 16) / 12;
            let at = time(units);
            while now < at.tick.0 + BEHIND {
                now += 1;
                let row = rows[now as usize];
                if now % TOLD == begin {
                    client.push(slot, now, received(&row), false);
                    client.stage(key(1), row);
                }
                client.world.advance(1);
            }
            let what = format!("telling from {begin}, frame {frame}, sampled at {at:?}");

            // The two states told around the sampled time, by the script and not the buffer.
            let earlier = at.tick.0 - (at.tick.0 + TOLD - begin) % TOLD;
            let (earlier, later) = (rows[earlier as usize], rows[(earlier + TOLD) as usize]);
            let changes = received(&earlier).of != received(&later).of;

            let fraction = f32::from(at.fraction) / 65_536.0;
            let shown = client.frame(Some(at), fraction);
            let [sample] = shown.samples[..] else { panic!("{what}: one row is sampled") };
            assert_eq!((sample.key, sample.status), (key(1), SampleStatus::Interpolated), "{what}");
            let state = earlier.state().expect("it has advanced");
            let phase = sample.phase.phase;
            assert_eq!(sample.phase.of, received(&earlier).of, "{what}");

            let row = rows[(now - (now + TOLD - begin) % TOLD) as usize];
            let same = received(&row).of == sample.phase.of;
            let blend = row
                .blend()
                .filter(|_| same)
                .map(|blend| (usize::from(blend.from), blend.phase.0, blend.weight.to_f64()));
            let expected = Shown::Clip { clip: usize::from(state), phase, blend };
            let [(_, palette)] = &shown.palettes[..] else { panic!("{what}: one palette") };
            worst.compare(&what, palette, &reference.palette(expected), &bound);
            assert!(client.by_the_snapshots(fraction) != shown.palettes, "{what}: the newest row");

            match last {
                Some((before, from)) if before == state => {
                    assert!(phase.wrapping_sub(from) < 1 << 31, "{what}: the phase went back");
                }
                _ => entered.push(state),
            }
            last = Some((state, phase));
            if frame < ROUND * 12 / 5 {
                if changes {
                    assert_eq!(phase, earlier.phase().0, "{what}: the phase stands");
                    remainders.standing += 1;
                }
                let blending = rows[at.tick.0 as usize].blend().is_some();
                remainders.undrawn += u32::from(blending && blend.is_none());
                remainders.drawn += u32::from(blend.is_some());
            }
        }
        // The first state is the idle the walk is entered from, where a telling holds it.
        if entered[0] == IDLE {
            entered.remove(0);
        }
        assert_eq!(entered, [WALK, IDLE, WAVE, IDLE, WALK], "telling from {begin}");
        counted.push(remainders);
    }
    println!("{counted:?}, the worst from the reference {worst:?}");
    // What the README states, by the tick the telling begins on.
    let told = |standing, undrawn, drawn| Remainders { standing, undrawn, drawn };
    let expected = [told(66, 48, 20), told(79, 53, 15), told(73, 48, 20), told(77, 63, 5)];
    assert_eq!(counted, expected);
}

/// Every row whose sample does not decide what it shows is posed as the snapshots alone pose
/// it, bit for bit, at each fraction, beside one whose sample does: a row with no slot, a
/// sample with no phase, one held at its newest state, one held at a teleport, one whose slot
/// was released and one whose slot never had a state. The rows' phases follow over the pair, so
/// what poses them is the interpolation of the two snapshots. Among them are remote rows that
/// are no characters, whose samples are passed over. With no remote view nothing is lent, and
/// every row is posed as the snapshots pose it.
#[test]
fn a_row_no_interpolated_phase_is_sampled_for_is_posed_by_the_snapshots() {
    let walker = Walker::cooked();
    let rows = schedule(&walker, 60);
    let (older, newer) = (rows[50], rows[51]);
    let mut client = Client::new(&walker, 1, 16);

    let [local, no_phase, held, jumped, released, never, sampled] = [1, 3, 4, 5, 7, 8, 9].map(key);
    let [no_character, no_mesh] = [2, 6].map(key);
    client.world.spawn(local, machine_ref(WALKER), Some(MESH));
    client.stage(local, older);
    let [no_phase_slot, held_slot, jumped_slot, released_slot, _, sampled_slot] =
        [no_phase, held, jumped, released, never, sampled]
            .map(|key| client.remote(key, WALKER, older));
    client
        .world
        .world_mut()
        .spawn(no_character, crate::common::REGION, (lactose_present_api::MeshInstance::new(MESH),))
        .expect("spawned");
    let no_character_slot = client.slot(no_character);
    client.world.spawn(no_mesh, machine_ref(WALKER), None);
    let no_mesh_slot = client.slot(no_mesh);

    // Sampled at 42.5: between the states at 40 and 44, and past one at 40 alone.
    let at = PresentationTime { tick: Tick(42), fraction: 1 << 15 };
    let [before, after] = [40, 44].map(|tick| (tick, received(&rows[tick as usize])));
    for slot in [released_slot, sampled_slot, no_character_slot, no_mesh_slot] {
        client.push(slot, before.0, before.1, false);
        client.push(slot, after.0, after.1, false);
    }
    client.push(held_slot, before.0, before.1, false);
    client.push(jumped_slot, before.0, before.1, false);
    client.push(jumped_slot, after.0, after.1, true);
    client.push(no_phase_slot, before.0, ReceivedPhase::NONE, false);
    client.push(no_phase_slot, after.0, ReceivedPhase::NONE, false);

    client.world.advance(1);
    for key in [local, no_phase, held, jumped, released, never, sampled] {
        client.stage(key, newer);
    }
    client.world.advance(1);
    // Shown once, so that the released row keeps a placement.
    client.frame(Some(at), 0.0);
    client.writer.release(released_slot).expect("a live slot");

    let mut decided = None;
    for fraction in [0.0, 0.25, 0.5, 1.0] {
        let shown = client.frame(Some(at), fraction);
        let phase = before.1.toward(after.1, 5, 8);
        assert_eq!(
            shown.samples.iter().map(|s| (s.key, s.status, s.phase)).collect::<Vec<_>>(),
            [
                (no_character, SampleStatus::Interpolated, phase),
                (no_phase, SampleStatus::Interpolated, ReceivedPhase::NONE),
                (held, SampleStatus::Held, before.1),
                (jumped, SampleStatus::Held, before.1),
                (released, SampleStatus::Missing, ReceivedPhase::NONE),
                (never, SampleStatus::Missing, ReceivedPhase::NONE),
                (sampled, SampleStatus::Interpolated, phase),
            ],
        );
        assert_eq!(shown.counts, PoseCounts { posed: 7, unrigged: 0, unclipped: 0 });
        let alone = client.by_the_snapshots(fraction);
        for ((key, palette), (_, alone)) in shown.palettes.iter().zip(&alone) {
            assert_eq!(palette != alone, *key == sampled, "{key:?} at {fraction}");
        }
        // The rows are posed alike by the snapshots, and at this fraction by both of them.
        let (_, first) = &alone[0];
        assert!(alone.iter().all(|(_, palette)| palette == first));
        let ends = [0.0, 1.0].map(|end| client.by_the_snapshots(end));
        assert_eq!(ends.contains(&alone), fraction == 0.0 || fraction == 1.0, "at {fraction}");
        // The fraction is the snapshots' and no part of a sampled row's phase.
        let (_, palette) = shown.palettes.last().expect("the sampled row");
        assert!(decided.get_or_insert_with(|| palette.clone()) == palette, "at {fraction}");
    }

    let shown = client.frame(None, 0.5);
    assert!(shown.samples.is_empty());
    assert_eq!(shown.counts, PoseCounts { posed: 7, unrigged: 0, unclipped: 0 });
    assert!(shown.palettes == client.by_the_snapshots(0.5));
}

/// The clips a sampled row needs are those of what it shows, not of what its newest state
/// plays: over a rig with no idle clip, a sample in the idle leaves out a row that walks, and
/// a sample in the walk poses a row that stands, or that blends from the idle when the sample
/// does not. A sample of the row's own blend needs the outgoing clip, as the row does. A sample
/// that names no state is posed at rest.
#[test]
fn a_sampled_row_needs_the_clips_of_what_it_shows() {
    let walker = Walker::cooked();
    let rows = schedule(&walker, 60);
    let (idle, blending, walking) = (rows[10], rows[WALKS as usize + 3], rows[50]);
    assert_eq!(blending.blend().map(|blend| blend.from), Some(IDLE));
    assert!(walking.in_state(WALK) && walking.blend().is_none());

    let mut client = Client::new(&walker, 1, 16);
    let mut rig = walker.rig();
    rig.clips[usize::from(IDLE)] = None;
    client.world.rigs.insert(machine_ref(NO_IDLE), MESH, rig).expect("a rig");
    let cases = [
        (walking, idle),
        (idle, walking),
        (blending, walking),
        (blending, blending),
        (walking, AnimState::UNSET),
    ];
    for (n, (row, sample)) in (1..).zip(cases) {
        let slot = client.remote(key(n), NO_IDLE, row);
        client.push(slot, 40, received(&sample), false);
        client.push(slot, 44, received(&sample), false);
    }
    client.world.advance(1);
    let at = PresentationTime { tick: Tick(41), fraction: 0 };
    let shown = client.frame(Some(at), 1.0);
    assert_eq!(shown.counts, PoseCounts { posed: 3, unrigged: 0, unclipped: 2 });

    let reference = Reference::walker(&walker.character);
    let bound = Bound::of(reference.depth, reference.reach);
    let walk = Shown::Clip { clip: usize::from(WALK), phase: walking.phase().0, blend: None };
    let walk = reference.palette(walk);
    let rest = vec![IDENTITY; reference.joints()];
    let expected = [(key(2), &walk), (key(3), &walk), (key(5), &rest)];
    assert_eq!(shown.palettes.len(), expected.len());
    for ((posed, palette), (key, expected)) in shown.palettes.iter().zip(expected) {
        assert_eq!(*posed, key);
        Worst::default().compare(&format!("{key:?}"), palette, expected, &bound);
    }
}
