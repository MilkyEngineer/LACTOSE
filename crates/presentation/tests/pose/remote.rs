//! A remote character posed in the state its sample names, at the sample's phase
//! (`README.md`, "Which phase a frame shows"): a walker's whole round told every four ticks and
//! sampled six ticks behind at 144 frames a second, each frame held to the reference; the rows
//! that have no sampled state, posed as the snapshots alone pose them, bit for bit; a character
//! held before its first state and around a teleport, and one that stands at the start of state
//! 0; and the clips a sampled row is left out for want of.

use std::ops::RangeInclusive;

use lactose_anim::{AnimState, Condition, Phase, StateMachine, Transition};
use lactose_core::{StableKey, Tick};
use lactose_ecs::WorldKind;
use lactose_math::{Quat, Scalar, Vec3};
use lactose_net_api::{InterpolationSlot, RemoteSlot};
use lactose_net_host::interpolation::{
    PresentationTime, ReceivedPhase, ReceivedState, SampleStatus,
};
use lactose_net_host::{InterpolationBuffer, InterpolationReader, InterpolationWriter};
use lactose_present_api::InstanceRow;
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

/// What a frame's samples said, where the rows were placed and what the pose did.
struct Frame {
    samples: Vec<RemotePhase>,
    rows: Vec<InstanceRow>,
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

    /// Pushes a state of `phase` at `tick`, placed at `x` equal to the tick, last teleported at
    /// `teleported` or never.
    pub fn push(
        &mut self,
        slot: InterpolationSlot,
        tick: u32,
        phase: ReceivedPhase,
        teleported: Option<u32>,
    ) {
        let state = ReceivedState {
            tick: Tick(tick),
            teleported: Tick(teleported.unwrap_or(0)),
            position: Vec3::new(Scalar::from_u32(tick), Scalar::ZERO, Scalar::ZERO),
            rotation: Quat::IDENTITY,
            phase,
        };
        self.writer.push(slot, state).expect("a live slot");
    }

    /// Steps the world through `ticks` of the server's, telling the character of `slot`, whose
    /// key is 1, of its state in `rows` at each tick `begin` past a multiple of [`TOLD`]: pushed
    /// to the buffer and staged on the row. The character teleports at `teleport`.
    fn tell(
        &mut self,
        slot: InterpolationSlot,
        rows: &[AnimState],
        ticks: RangeInclusive<u32>,
        begin: u32,
        teleport: Option<u32>,
    ) {
        for tick in ticks {
            let row = rows[tick as usize];
            if tick % TOLD == begin {
                self.push(slot, tick, received(&row), teleport.filter(|&at| at <= tick));
                self.stage(key(1), row);
            }
            self.world.advance(1);
        }
    }

    /// The frame at `fraction` of the pair: the schedule with its remote rows sampled at `at`,
    /// if it is given, then the pose by what the schedule lends.
    fn frame(&mut self, at: Option<PresentationTime>, fraction: f32) -> Frame {
        let mut presentation = self.presentation.take().expect("between frames");
        let reader = self.reader.clone();
        let (presentation, samples, rows, counts) =
            self.world.in_frame(move |ctx, frame, poses, rigs| {
                let remote = at.map(|at| RemoteView { buffer: &reader, at });
                presentation.frame(frame, &PresentView { remote, ..view(fraction) }, &mut Ignored);
                let samples = presentation.phases();
                let (of, phase) = (offset("state"), offset("phase"));
                let remote = RemotePhases { samples, of, phase };
                let counts = poses.pose(ctx, frame, fraction, rigs, Some(remote));
                let (samples, rows) = (samples.to_vec(), presentation.remote().to_vec());
                (presentation, samples, rows, counts)
            });
        self.presentation = Some(presentation);
        Frame { samples, rows, counts, palettes: self.palettes() }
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
            client.tell(slot, &rows, now + 1..=at.tick.0 + BEHIND, begin, None);
            now = now.max(at.tick.0 + BEHIND);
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

/// A row with no slot, one whose slot was released and one whose slot never had a state are
/// posed as the snapshots alone pose them, bit for bit, at each fraction. The rows' phases follow
/// over the pair, so what poses them is the interpolation of the two snapshots. Beside them are
/// rows posed by their samples at every fraction: one sampled between two states, one held at
/// its newest state, one held before a teleport, and one whose states name the start of state 0,
/// where both words are zero. Among them are remote rows that are no characters, whose samples
/// are passed over. With no remote view nothing is lent, and every row is posed as the
/// snapshots pose it.
#[test]
fn a_row_with_no_sampled_state_is_posed_by_the_snapshots_and_every_other_by_its_sample() {
    let walker = Walker::cooked();
    let reference = Reference::walker(&walker.character);
    let bound = Bound::of(reference.depth, reference.reach);
    let rows = schedule(&walker, 60);
    let (older, newer) = (rows[50], rows[51]);
    let mut client = Client::new(&walker, 1, 16);

    let [local, start, held, jumped, released, never, sampled] = [1, 3, 4, 5, 7, 8, 9].map(key);
    let [no_character, no_mesh] = [2, 6].map(key);
    client.world.spawn(local, machine_ref(WALKER), Some(MESH));
    client.stage(local, older);
    let [start_slot, held_slot, jumped_slot, released_slot, _, sampled_slot] =
        [start, held, jumped, released, never, sampled]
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
        client.push(slot, before.0, before.1, None);
        client.push(slot, after.0, after.1, None);
    }
    client.push(held_slot, before.0, before.1, None);
    client.push(jumped_slot, before.0, before.1, None);
    client.push(jumped_slot, after.0, after.1, Some(after.0));
    client.push(start_slot, before.0, ReceivedPhase::NONE, None);
    client.push(start_slot, after.0, ReceivedPhase::NONE, None);

    client.world.advance(1);
    for key in [local, start, held, jumped, released, never, sampled] {
        client.stage(key, newer);
    }
    client.world.advance(1);
    // Shown once, so that the released row keeps a placement.
    client.frame(Some(at), 0.0);
    client.writer.release(released_slot).expect("a live slot");

    let mut worst = Worst::default();
    for fraction in [0.0, 0.25, 0.5, 1.0] {
        let shown = client.frame(Some(at), fraction);
        let phase = before.1.toward(after.1, 5, 8);
        assert_eq!(
            shown.samples.iter().map(|s| (s.key, s.status, s.phase)).collect::<Vec<_>>(),
            [
                (no_character, SampleStatus::Interpolated, phase),
                (start, SampleStatus::Interpolated, ReceivedPhase::NONE),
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
            let what = format!("{key:?} at {fraction}");
            let by_sample = [(start, IDLE, 0), (held, WALK, before.1.phase)]
                .into_iter()
                .chain([(jumped, WALK, before.1.phase), (sampled, WALK, phase.phase)])
                .find(|(row, ..)| row == key);
            assert_eq!(palette != alone, by_sample.is_some(), "{what}");
            if let Some((_, state, phase)) = by_sample {
                let expected = Shown::Clip { clip: usize::from(state), phase, blend: None };
                worst.compare(&what, palette, &reference.palette(expected), &bound);
            }
        }
        // The rows are posed alike by the snapshots, and at this fraction by both of them.
        let (_, first) = &alone[0];
        assert!(alone.iter().all(|(_, palette)| palette == first));
        let ends = [0.0, 1.0].map(|end| client.by_the_snapshots(end));
        assert_eq!(ends.contains(&alone), fraction == 0.0 || fraction == 1.0, "at {fraction}");
    }

    let shown = client.frame(None, 0.5);
    assert!(shown.samples.is_empty());
    assert_eq!(shown.counts, PoseCounts { posed: 7, unrigged: 0, unclipped: 0 });
    assert!(shown.palettes == client.by_the_snapshots(0.5));
}

/// The pose is of the tick the root stands at while a character is held: a walking character
/// told first at tick 40 and shown from six ticks before it, and teleported at tick 62, between
/// the states told at 60 and 64. Its root is placed at `x` equal to the tick, so what a frame
/// drew says which tick it is of: held at 40 until then, at 60 until the teleport and at 64
/// from it, and between them the sampled time. The phase posed is the walk's at that tick, and
/// from one frame to the next it never goes back.
#[test]
fn a_held_character_is_posed_at_the_tick_its_root_is_drawn_at() {
    const FIRST: u32 = 40;
    const JUMP: u32 = 62;
    let walker = Walker::cooked();
    let reference = Reference::walker(&walker.character);
    let bound = Bound::of(reference.depth, reference.reach);
    let rows = schedule(&walker, 90);
    let mut client = Client::new(&walker, 1, 1);
    let slot = client.remote(key(1), WALKER, rows[FIRST as usize]);
    client.tell(slot, &rows, FIRST..=FIRST, 0, Some(JUMP));

    let mut worst = Worst::default();
    let mut last: Option<u32> = None;
    let (mut now, mut held, mut led) = (FIRST, 0, 0);
    for frame in 0..96u32 {
        let at = time((u64::from(FIRST - BEHIND) << 16) + ((u64::from(frame) * 5) << 16) / 12);
        client.tell(slot, &rows, now + 1..=at.tick.0 + BEHIND, 0, Some(JUMP));
        now = now.max(at.tick.0 + BEHIND);
        let what = format!("frame {frame}, sampled at {at:?}");
        let stands = match at.tick.0 {
            ..FIRST => Some(FIRST),
            60..JUMP => Some(60),
            JUMP..64 => Some(64),
            _ => None,
        };

        let shown = client.frame(Some(at), f32::from(at.fraction) / 65_536.0);
        let [sample] = shown.samples[..] else { panic!("{what}: one row is sampled") };
        let status = if stands.is_some() { SampleStatus::Held } else { SampleStatus::Interpolated };
        assert_eq!(sample.status, status, "{what}");
        let [root] = shown.rows[..] else { panic!("{what}: one row is placed") };
        let root = f64::from(root.transform.position.cell[0]) * 64.0
            + f64::from(root.transform.position.offset[0]);
        let drawn_at =
            stands.map_or(f64::from(at.tick.0) + f64::from(at.fraction) / 65_536.0, f64::from);
        assert!((root - drawn_at).abs() < 1e-4, "{what}: the root is at {root}");

        // The walk's phase at the root's tick, whose rate is the same at every tick.
        let row = |tick: usize| rows[tick].phase().0;
        let rate = f64::from(row(41).wrapping_sub(row(40)));
        let expected = row(drawn_at as usize).wrapping_add((rate * drawn_at.fract()) as u32);
        let phase = sample.phase.phase;
        let apart = phase.wrapping_sub(expected).cast_signed().unsigned_abs();
        assert!(apart <= 2, "{what}: {apart} from the phase at the root's tick");
        let expected = Shown::Clip { clip: usize::from(WALK), phase, blend: None };
        let [(_, palette)] = &shown.palettes[..] else { panic!("{what}: one palette") };
        worst.compare(&what, palette, &reference.palette(expected), &bound);

        if let Some(last) = last {
            assert!(phase.wrapping_sub(last) < 1 << 31, "{what}: the phase went back");
        }
        last = Some(phase);
        held += u32::from(stands.is_some());
        led += u32::from(stands.is_some_and(|tick| now / TOLD * TOLD > tick));
    }
    // Held for six ticks before its first state and for four around the teleport, and the newest
    // state ahead of the root in the last two of the six and in the four.
    assert_eq!((held, led), (15 + 9, 5 + 9));
}

/// A character that stands at the start of state 0, whose two words are both zero, and leaves
/// it: a state whose speed is a parameter, zero until tick 40 and one from then on. It is posed
/// at the start for as long as its samples are of it, though its newest state has left, and then
/// moves on from there and never back.
#[test]
fn a_character_that_stands_at_the_start_of_state_0_leaves_it_when_its_sample_does() {
    const LEAVES: u32 = 40;
    let walker = Walker::cooked();
    let reference = Reference::walker(&walker.character);
    let bound = Bound::of(reference.depth, reference.reach);
    let mut server = Characters::new(1, Library::walker(&walker.character));
    let mut by_parameter = walkers_machine();
    by_parameter.states[usize::from(IDLE)].speed_param = Some(0);
    server.machine(&walker, machine_ref(WALKER), by_parameter);
    server.spawn(key(1), machine_ref(WALKER), None);
    let mut rows = vec![server.state(key(1))];
    for tick in 1..=80 {
        let speed = Scalar::from_u32(u32::from(tick > LEAVES));
        server.params(key(1), |params| params.values[0] = speed);
        server.step();
        rows.push(server.state(key(1)));
    }
    assert!(rows[1..=LEAVES as usize].iter().all(|row| received(row) == ReceivedPhase::NONE));
    assert!(rows[LEAVES as usize + 1].phase().0 > 0);

    let mut client = Client::new(&walker, 1, 1);
    let slot = client.remote(key(1), WALKER, rows[1]);
    let mut worst = Worst::default();
    let (mut now, mut last, mut stood, mut led) = (0, 0, 0, 0);
    for frame in 0..72u32 {
        let at = time((30 << 16) + ((u64::from(frame) * 5) << 16) / 12);
        client.tell(slot, &rows, now + 1..=at.tick.0 + BEHIND, 0, None);
        now = now.max(at.tick.0 + BEHIND);
        let what = format!("frame {frame}, sampled at {at:?}");
        let fraction = f32::from(at.fraction) / 65_536.0;
        let shown = client.frame(Some(at), fraction);
        let [sample] = shown.samples[..] else { panic!("{what}: one row is sampled") };
        assert_eq!(sample.status, SampleStatus::Interpolated, "{what}");
        let phase = sample.phase.phase;
        let left = (at.tick.0, at.fraction) > (LEAVES, 0);
        assert_eq!(phase == 0, !left, "{what}");
        let expected = Shown::Clip { clip: usize::from(IDLE), phase, blend: None };
        let [(_, palette)] = &shown.palettes[..] else { panic!("{what}: one palette") };
        worst.compare(&what, palette, &reference.palette(expected), &bound);
        assert!(phase >= last, "{what}: the phase went back");
        last = phase;
        if phase == 0 {
            stood += 1;
            // Its newest state has left the start, and would be drawn ahead of the root.
            if now / TOLD * TOLD > LEAVES {
                assert!(client.by_the_snapshots(fraction) != shown.palettes, "{what}");
                led += 1;
            }
        }
    }
    assert_eq!((stood, led), (25, 5));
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
        client.push(slot, 40, received(&sample), None);
        client.push(slot, 44, received(&sample), None);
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
