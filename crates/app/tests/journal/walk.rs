//! The milestone 4 plan's criterion 2 in one process, recorded under SOUR: a session of
//! `game-sim`'s walk over the scene `walkers`, streamed under the activation radius 1, the
//! streaming radius 2 and the release radius 2 with one region pinned, is journaled from its
//! start and once more from a checkpoint taken with contacts live, and each journal is
//! replayed over another store, tick by tick, to the hash of every tick.
//!
//! The session: player 1 joins the walkers' region, leaves it, after which each tick unloads
//! one region until the pinned one is left, and joins again, which loads what was unloaded
//! with its records; player 2
//! joins the pinned region, whose row holds a [`StreamingTarget`] while it is in, leaves and
//! joins again. A stack of dynamic boxes falls onto the terrain among the walkers and lies on
//! it before the checkpoint. Every system is a library's; the applier is this file's.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use game_sim::walk;
use lactose_app::{
    CrateRegistration, Game, JournalState, ReplayReport, Server, Start, StreamPace, WorldConfig,
    build_server, replay,
};
use lactose_core::{PlayerId, Result, StableKey, Tick};
use lactose_ecs::{RegionId, RegionMode, World};
use lactose_input::{Axis2, PlayerInput, player_entity};
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::{BodyType, Collider, RigidBody, Shape, Transform, Velocity, snapshot};
use lactose_sim::journal::{Journal, JournalEnd, SEGMENT_TICKS, segment_name};
use lactose_sim::{
    PlayerSample, RegionPolicy, SessionApplier, SessionEvent, StreamingTarget, TickInput,
};
use lactose_task::Executor;

use super::{Disk, equal, read, started, stopped};
use crate::characters::{Content, content, pinned_world, region, step};
use crate::spike::{RunnerSession, protocol_error};

const NAME: &str = "lactose_app::journal::walk::a_streamed_session_replays_from_its_start_and_from_a_checkpoint_with_contacts_live";

const WALKER: PlayerId = PlayerId(1);
const TRAVELLER: PlayerId = PlayerId(2);

/// The ticks of the session.
const TICKS: u32 = 220;
/// The tick player 1 leaves at. It is in again at 50, with more ticks between than there are
/// regions to unload.
const LEFT: u32 = 20;
/// The tick after which the second journal starts.
const CHECKPOINT: u32 = 150;
/// The boxes of the stack.
const BOXES: u32 = 4;

static GAME: Game = Game {
    name: "journaled",
    crates: &[
        CrateRegistration {
            name: "game-sim sketch",
            types: game_sim::register_types,
            setup: None,
            systems: game_sim::register_systems,
            migrations: None,
        },
        CrateRegistration {
            name: "game-sim walk",
            types: walk::register_types,
            setup: None,
            systems: walk::register_systems,
            migrations: None,
        },
    ],
    order: None,
    sessions: Some(sessions),
};

fn sessions() -> Box<dyn SessionApplier> {
    Box::new(Sessions { walk: walk::sessions(), sketch: game_sim::sessions() })
}

/// The walk's applier in the walkers' region, which gets a stack of boxes with its crowd,
/// and the sketch's elsewhere, whose player also wants [`TARGET`].
struct Sessions {
    walk: Box<dyn SessionApplier>,
    sketch: Box<dyn SessionApplier>,
}

impl SessionApplier for Sessions {
    fn apply(&mut self, world: &mut World, player: PlayerId, event: SessionEvent) -> Result<()> {
        match event {
            SessionEvent::Join { region: at } if at == region() => {
                self.walk.apply(world, player, event)?;
                let stacked = world.entities_in(at).any(|key| is_box(world, key));
                if stacked { Ok(()) } else { stack(world, at) }
            }
            SessionEvent::Join { .. } => {
                self.sketch.apply(world, player, event)?;
                let key = player_entity(world, player).expect("the row the join spawned");
                let target = *TARGET.get().expect("set with the world's configuration");
                world.insert(key, StreamingTarget::new(target, 1))
            }
            SessionEvent::Leave => {
                if let Some(key) = player_entity(world, player)
                    && world.get::<StreamingTarget>(key).is_some()
                {
                    world.remove::<StreamingTarget>(key)?;
                }
                self.sketch.apply(world, player, event)
            }
        }
    }
}

fn is_box(world: &World, key: StableKey) -> bool {
    world.get::<RigidBody>(key).is_some_and(|body| body.body_type == BodyType::Dynamic)
}

/// Boxes above the middle of the walkers' square, over its highest ground.
fn stack(world: &mut World, region: RegionId) -> Result<()> {
    let middle = Scalar::from_u32(walk::SIDE) * Scalar::HALF;
    for index in 0..BOXES {
        let key = StableKey::Net(world.allocate_net_id()?);
        let height = Scalar::from_u32(13) + Scalar::from_f64(1.05) * Scalar::from_u32(index);
        let half = Vec3::new(Scalar::HALF, Scalar::HALF, Scalar::HALF);
        let row = (
            Transform::at(Vec3::new(middle, height, middle)),
            Velocity::ZERO,
            RigidBody::dynamic(),
            Collider::new(Shape::cuboid(half)),
        );
        world.spawn(key, region, row)?;
    }
    Ok(())
}

/// The region of `cell`: the terrain's cells are the scene's constant, and its IDs its GUIDs'.
pub(super) fn at(content: &Content, cell: [i32; 2]) -> RegionId {
    let entry = content.cooked.layout.entries().iter().find(|entry| [entry.x, entry.y] == cell);
    RegionId(entry.expect("a region of the terrain").region)
}

/// The corner region, pinned: farther from the walkers' region's far side than any radius.
fn corner(content: &Content) -> RegionId {
    at(content, [-2, -2])
}

/// The region the traveller's row wants, at the corner over from the pinned one. An applier
/// holds no layout, so [`world`] sets it.
static TARGET: OnceLock<RegionId> = OnceLock::new();

fn world(content: &Content) -> WorldConfig {
    TARGET.get_or_init(|| at(content, [1, 1]));
    let mut world = pinned_world(content, [corner(content)]);
    world.policy = RegionPolicy { activation_radius: 1, streaming_radius: 2, release_radius: 2 };
    world.physics.gravity = Vec3::new(Scalar::ZERO, Scalar::from_i32(-20), Scalar::ZERO);
    world
}

fn server(executor: &Executor, world: WorldConfig, content: &Content) -> Server {
    build_server(executor, &GAME, world, Start::Fresh, content.cooked.clone()).unwrap()
}

/// The frame of `tick`.
fn input(tick: u32, content: &Content) -> TickInput {
    let mut frame = TickInput::default();
    let walker = SessionEvent::Join { region: region() };
    let traveller = SessionEvent::Join { region: corner(content) };
    match tick {
        1 | 50 => drop(frame.sessions.insert(WALKER, walker)),
        LEFT => drop(frame.sessions.insert(WALKER, SessionEvent::Leave)),
        60 | 175 => drop(frame.sessions.insert(TRAVELLER, traveller)),
        165 => drop(frame.sessions.insert(TRAVELLER, SessionEvent::Leave)),
        _ => {}
    }
    if (55..200).contains(&tick) {
        let movement = Axis2 { x: 100 * (tick % 7) as i16, y: 0 };
        let sample = PlayerInput { movement, ..PlayerInput::default() }.to_sample_bytes().to_vec();
        let sample =
            PlayerSample { input_tick: Tick(tick), substituted: tick.is_multiple_of(9), sample };
        frame.inputs.insert(WALKER, sample);
    }
    frame
}

fn loaded(world: &World) -> BTreeSet<RegionId> {
    world.regions().collect()
}

/// `journal` replayed over `content`'s store.
fn replayed(executor: &Executor, content: &Content, journal: Journal) -> Result<ReplayReport> {
    executor.block_on(replay(executor, &GAME, content.cooked.clone(), journal))
}

#[test]
fn a_streamed_session_replays_from_its_start_and_from_a_checkpoint_with_contacts_live() {
    let runner = RunnerSession::from_env().unwrap();
    let disk = Disk::over(runner.executor.clone());
    let content = content();
    let config = WorldConfig { layout: runner.layout, ..world(&content) };
    let physics_name = format!("{NAME}::physics");

    // From the start, recorded under SOUR.
    let first = disk.directory("first");
    let mut session = started(&disk, server(&disk.executor, config.clone(), &content), &first);
    let open =
        |name| runner.recorder(name, session.simulation().world(), StreamPace::Lockstep).unwrap();
    let (mut recorder, mut physics_recorder) = (open(NAME), open(&physics_name));
    let (mut hashes, mut most, mut unloads) = (Vec::new(), 0, 0);
    let mut resident = BTreeSet::new();
    for tick in 1..=TICKS {
        session = step(&disk.executor, session, input(tick, &content));
        let hash = session.hash().unwrap();
        recorder.record(tick, hash).map_err(protocol_error).unwrap();
        let world = session.simulation().world();
        let solver = snapshot(world).unwrap().hash();
        physics_recorder.record(tick, solver).map_err(protocol_error).unwrap();
        hashes.push(hash);
        let now = loaded(world);
        unloads += resident.difference(&now).count();
        most = most.max(now.len());
        resident = now;
    }
    assert_eq!(most, content.cooked.layout.entries().len(), "a session streams every region");
    assert!(unloads >= most - 1, "and unloads all but the pinned one: {unloads}");
    let (session, state) = stopped(&disk, session);
    // The checkpoint's, the full ones and the last.
    assert_eq!(state, JournalState::Stopped { segments: 2 + TICKS / SEGMENT_TICKS });
    session.shutdown();

    // The same session, its journal started where contacts are live.
    let second = disk.directory("second");
    let mut session = server(&disk.executor, config, &content);
    let mut supported = 0;
    let mut modes = BTreeMap::new();
    for tick in 1..=TICKS {
        session = step(&disk.executor, session, input(tick, &content));
        assert_eq!(session.hash().unwrap(), hashes[tick as usize - 1], "at {tick}");
        let world = session.simulation().world();
        if (CHECKPOINT - 9..=CHECKPOINT).contains(&tick) {
            supported += u32::from(lie(world));
        }
        if tick == CHECKPOINT {
            assert_eq!(supported, 10, "two boxes have lain for ten ticks");
            let row = player_entity(world, TRAVELLER).expect("the traveller is in");
            assert!(world.get::<StreamingTarget>(row).is_some());
            modes = world.regions().map(|id| (id, world.region_mode(id).unwrap())).collect();
            session = started(&disk, session, &second);
        }
    }
    let (session, state) = stopped(&disk, session);
    assert!(matches!(state, JournalState::Stopped { .. }), "{state:?}");
    session.shutdown();

    for mode in [RegionMode::Simulated, RegionMode::Frozen] {
        assert!(modes.values().any(|&other| other == mode), "no region is {mode:?}: {modes:?}");
    }

    // Each over a store that never streamed, from the journal alone.
    let theirs = crate::characters::content();
    for (directory, checkpoint) in [(&first, 0), (&second, CHECKPOINT)] {
        let (journal, end) = read(&disk, directory).unwrap();
        assert_eq!(end, JournalEnd::Stopped);
        let recorded: Vec<_> = journal.frames.iter().map(|frame| frame.hash.unwrap()).collect();
        assert_eq!(recorded, hashes[checkpoint as usize..]);
        // The policy sets a mode again at the next sync point, so no hash tells a wrong one.
        let loads = journal.checkpoint.regions.iter();
        let recorded: BTreeMap<_, _> = loads.map(|(&region, load)| (region, load.mode)).collect();
        assert_eq!(recorded, if checkpoint == 0 { BTreeMap::new() } else { modes.clone() });
        let report = replayed(&disk.executor, &theirs, journal).unwrap();
        assert_eq!(report, equal(checkpoint, TICKS - checkpoint));
    }

    if let Some(log) = runner.executor.execution_log() {
        for name in [NAME, &physics_name] {
            let written = runner.session.write_execution_log(name, log.as_bytes());
            written.map_err(protocol_error).unwrap();
        }
    }
    drop(disk);
    theirs.executor.shutdown();
    content.executor.shutdown();
}

/// Whether two boxes at least fall no faster than a free fall of two ticks: the ground holds
/// one up, and that one another.
fn lie(world: &World) -> bool {
    let boxes: Vec<_> = world.entities_in(region()).filter(|&key| is_box(world, key)).collect();
    assert_eq!(boxes.len(), BOXES as usize);
    let falls = Scalar::from_f64(-0.6);
    let held = |&&key: &&StableKey| world.get::<Velocity>(key).unwrap().linear.y > falls;
    boxes.iter().filter(held).count() >= 2
}

/// A header's values are the replay's, and so are a checkpoint's and a frame's: each one
/// changed is a world that hashes apart. `restored` has the values this session lacks.
#[test]
fn a_replay_builds_its_world_from_the_header_and_the_whole_checkpoint() {
    type Edit = fn(&mut Journal);
    let gravity: Edit = |journal| {
        journal.header.gravity[1] = Scalar::from_i32(-19).to_canonical_bits();
    };
    let budget: Edit = |journal| journal.header.region_collision_bytes = 1;
    let policy: Edit = |journal| journal.header.policy.activation_radius = 0;
    let pinned: Edit = |journal| journal.header.pinned.clear();
    let anchors: Edit = |journal| journal.checkpoint.session.anchors.clear();
    // The rows a load brings move the counter past themselves, so only a counter that an entity
    // gone by the checkpoint moved shows, as this one does at the traveller's second join.
    let counter: Edit = |journal| {
        journal.checkpoint.next_net_id = journal.checkpoint.next_net_id.saturating_add(1);
    };
    let disk = Disk::new();
    let content = content();
    // The walkers' region is told a table of one entry less than the one it loaded with.
    let table: Edit = |journal| {
        let told = journal.frames.iter().find_map(|frame| frame.loaded.get(&region()));
        let told = told.unwrap().assets.as_ref().unwrap();
        let fewer = told.iter().skip(1).collect();
        journal.frames[99].assets.insert(region(), fewer);
    };
    let journals = [0, CHECKPOINT].map(|checkpoint| {
        let directory = disk.directory(&checkpoint.to_string());
        let mut session = server(&disk.executor, world(&content), &content);
        for tick in 1..=TICKS {
            if tick == checkpoint + 1 {
                session = started(&disk, session, &directory);
            }
            session = step(&disk.executor, session, input(tick, &content));
        }
        let session = stopped(&disk, session).0;
        session.shutdown();
        read(&disk, &directory).unwrap().0
    });
    let cases = [
        ("gravity", gravity, 0),
        ("the collision budget", budget, 0),
        ("the policy", policy, 0),
        ("the pinned set", pinned, 0),
        ("a table that enters", table, 0),
        ("the anchors", anchors, 1),
        ("the counter", counter, 1),
    ];
    for (what, edit, of) in cases {
        let mut journal = journals[of].clone();
        edit(&mut journal);
        let report = replayed(&disk.executor, &content, journal).unwrap();
        let mismatch = report.mismatch.unwrap_or_else(|| panic!("{what} changes no hash"));
        println!("{what}: apart at tick {}", mismatch.tick.0);
    }
    disk.end();
    content.executor.shutdown();
}

/// A checkpoint taken with regions waiting to leave, their bodies in the solver: the replay
/// lets the same region go at each tick, and takes them back when the player returns.
#[test]
fn a_checkpoint_taken_while_regions_wait_to_leave_replays_the_session() {
    const AT: u32 = LEFT + 9;
    const LAST: u32 = 60;
    let disk = Disk::new();
    let content = content();
    let directory = disk.directory("waiting");
    let mut session = server(&disk.executor, world(&content), &content);
    let mut loaded = Vec::new();
    for tick in 1..=LAST {
        session = step(&disk.executor, session, input(tick, &content));
        loaded.push(session.simulation().world().regions().count());
        if tick == AT {
            session = started(&disk, session, &directory);
        }
    }
    let session = stopped(&disk, session).0;
    session.shutdown();
    let all = content.cooked.layout.entries().len();
    let (before, at) = (loaded[LEFT as usize - 2], loaded[AT as usize - 1]);
    assert_eq!((before, at), (all, all - 10), "ten ticks have let ten go");
    assert_eq!(loaded[48], 1, "all but the pinned one were gone when the player returned");

    let (journal, end) = read(&disk, &directory).unwrap();
    assert_eq!(end, JournalEnd::Stopped);
    assert_eq!(journal.checkpoint.regions.len(), at);
    let report = replayed(&disk.executor, &content, journal).unwrap();
    assert_eq!(report, equal(AT, LAST - AT));
    disk.end();
    content.executor.shutdown();
}

/// A server started from a save is not a fresh one, whether or not it has stepped: its
/// checkpoint holds the save's counter and no region, since none has entered, and its first
/// frames load the saved regions with their records.
#[test]
fn a_server_started_from_a_save_is_journaled_before_its_first_step() {
    const SAVED: u32 = 45;
    const LAST: u32 = 75;
    let disk = Disk::new();
    let content = content();
    let mut session = server(&disk.executor, world(&content), &content);
    for tick in 1..=SAVED {
        session = step(&disk.executor, session, input(tick, &content));
    }
    let saving = disk.executor.block_on(session.save_point(&disk.executor));
    let (session, saved) = saving.map_err(Box::new).expect("the save point");
    session.shutdown();
    assert!(saved.regions.contains_key(&region()), "the walkers' region is kept unloaded");

    let cooked = content.cooked.clone();
    let resumed =
        build_server(&disk.executor, &GAME, world(&content), Start::Loaded(saved), cooked).unwrap();
    let directory = disk.directory("resumed");
    let mut session = started(&disk, resumed, &directory);
    for tick in SAVED + 1..=LAST {
        session = step(&disk.executor, session, input(tick, &content));
    }
    let boxes = session.simulation().world().entities_in(region());
    let boxes = boxes.filter(|&key| is_box(session.simulation().world(), key)).count();
    assert_eq!(boxes, BOXES as usize, "the saved boxes came back, and no second stack");
    let session = stopped(&disk, session).0;
    session.shutdown();
    let (journal, end) = read(&disk, &directory).unwrap();
    assert_eq!(end, JournalEnd::Stopped);
    assert_eq!((journal.checkpoint.regions.len(), journal.checkpoint.services.len()), (0, 1));
    let report = replayed(&disk.executor, &content, journal).unwrap();
    assert_eq!(report, equal(SAVED, LAST - SAVED));
    disk.end();
    content.executor.shutdown();
}

// ---- What it costs ----

/// The bytes of each segment of `directory`, in number order.
fn sizes(directory: &Path) -> Vec<u64> {
    let size = |number| std::fs::metadata(directory.join(segment_name(number))).ok();
    (0..).map_while(size).map(|file| file.len()).collect()
}

/// README's figures of the journal: what a step that records costs over one that does not,
/// with the world hash as its own figure, and the bytes of a segment and of a checkpoint. In
/// release: `cargo nextest run --release -p lactose-app --run-ignored only --no-capture
/// journal::walk::measure`.
#[test]
#[ignore = "a measurement, run in release on an idle machine"]
fn measure_a_recording_step() {
    const WARM: u32 = 60;
    const STEPS: u32 = 1_200;
    let disk = Disk::new();
    let content = content();
    let milliseconds = |samples: &mut Vec<Duration>| {
        samples.sort_unstable();
        let at = |part: usize| samples[(samples.len() - 1) * part / 100].as_secs_f64() * 1e3;
        format!("p50 {:.3} p95 {:.3} p99 {:.3} max {:.3} ms", at(50), at(95), at(99), at(100))
    };
    let mut off = Vec::new();
    let mut on = Vec::new();
    let mut hashes = Vec::new();
    let mut behind = 0;
    for run in 0..6 {
        let records = run % 2 == 1;
        let directory = disk.directory(&format!("steady-{run}"));
        let mut session = server(&disk.executor, world(&content), &content);
        if records {
            session = started(&disk, session, &directory);
        }
        let mut rows = 0;
        for tick in 1..=WARM + STEPS {
            let mut frame = TickInput::default();
            if tick == 1 {
                frame.sessions.insert(WALKER, SessionEvent::Join { region: region() });
            }
            let began = Instant::now();
            session = step(&disk.executor, session, frame);
            let took = began.elapsed();
            if tick <= WARM {
                continue;
            }
            if let JournalState::Writing { next } = session.journal() {
                on.push(took);
                let written = |number: &u32| directory.join(segment_name(*number)).exists();
                let landed = (1..next).rev().find(written).unwrap_or(0);
                behind = behind.max(next - 1 - landed);
            } else {
                off.push(took);
                let began = Instant::now();
                session.hash().unwrap();
                hashes.push(began.elapsed());
            }
            rows = loaded(session.simulation().world())
                .into_iter()
                .map(|region| session.simulation().world().entities_in(region).count())
                .sum();
        }
        let (session, state) = stopped(&disk, session);
        session.shutdown();
        println!("run {run}: {rows} rows, {state:?}, segments of {:?} bytes", sizes(&directory));
    }
    println!("a step that records nothing: {}", milliseconds(&mut off));
    println!("a step that records: {}", milliseconds(&mut on));
    println!("the world hash alone: {}", milliseconds(&mut hashes));
    println!("full segments not on disk after a step, at most: {behind}");

    for checkpoint in [0, CHECKPOINT] {
        let directory = disk.directory(&format!("streamed-{checkpoint}"));
        let mut session = server(&disk.executor, world(&content), &content);
        for tick in 1..=TICKS {
            if tick == checkpoint + 1 {
                session = started(&disk, session, &directory);
            }
            session = step(&disk.executor, session, input(tick, &content));
        }
        stopped(&disk, session).0.shutdown();
        println!("streamed, from tick {checkpoint}: segments of {:?} bytes", sizes(&directory));
        let (journal, _) = read(&disk, &directory).unwrap();
        let solver: usize = journal.checkpoint.services.values().map(Vec::len).sum();
        println!("  {} regions, {solver} bytes of the solver", journal.checkpoint.regions.len());
        let began = Instant::now();
        let report = replayed(&disk.executor, &content, journal).unwrap();
        println!("  replayed {} frames in {:?}", report.equal, began.elapsed());
    }
    disk.end();
    content.executor.shutdown();
}
