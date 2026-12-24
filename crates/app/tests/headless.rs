//! What the headless binary and a SOUR test of the assembly write against this surface,
//! and the headless app's rows of the milestone 1 proof (`README.md`): a game crate's
//! registration, the binary's `main` (which `crates/app-headless` is, over the same sketch
//! game), the SOUR test that records a run under the runner, a save round trip, and the
//! tests of section 5. The sketch game is `game-sim`'s, the crate the binary links, so the
//! recorded run steps the system that ships (D152). A change that breaks a sketch is a
//! signature change to list.

#![forbid(unsafe_code)]
#![allow(missing_docs)]

use crate::protocol;

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, PoisonError, mpsc};
use std::time::Duration;

use game_sim::Counter;
use lactose_app::{
    CATCH_UP_CAP, CookedWorld, CrateRegistration, ErrorPolicy, Game, Headless, HeadlessConfig,
    HostProbe, LOG_RETENTION, LOG_TARGET, LifecycleFailures, Response, RunReport, Server, Source,
    Start, StepOutput, StreamConfig, StreamPace, TICK_PERIOD, Workers, WorldConfig, build_server,
    load,
};
use lactose_asset_api::{
    Asset, AssetId, AssetKind, AssetSet, AssetVersion, Budgets, IoBudget, LoadPriority,
    MemoryBudget, PinnedTable, PublishedAssets, Readiness, UntypedHandle, VersionTable,
};
use lactose_bundle::Baseline;
use lactose_core::{Error, ErrorKind, PlayerId, Result, StableKey, Tick};
use lactose_ecs::{ClaimedBy, LayoutConfig, Mut, RegionId, RegionMode, World, system};
use lactose_input::{AXIS_SCALE, Axis2, PlayerInput, Yaw, player_entity};
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::{Collider, RigidBody, Shape, Transform, Velocity, snapshot};
use lactose_sim::harness::{ChunkCapacity, layout_mode, layout_mode_of};
use lactose_sim::{
    PlayerSample, RegionBundle, RegionControl, Registration, SessionApplier, SessionEvent, Stage,
    StreamingAnchor, TickInput, TypeTable,
};
use lactose_task::{ChaosConfig, Executor};
use protocol::{Capacity, Layout, RunConfig, Session};

// ---- 1. A game crate's registration (architecture section 18) ----

/// `game-sim`'s registration, as the binary holds it: one `static`, function pointers only,
/// nothing built before `main`. A game crate may name neither `lactose-app` nor
/// `lactose-persist`, so the value is the binary's, and a binary declares no setup and no
/// migration function (architecture section 8.1, D152): both `None`.
pub static GAME_SIM: CrateRegistration = CrateRegistration {
    name: "game-sim",
    types: game_sim::register_types,
    setup: None,
    systems: game_sim::register_systems,
    migrations: None,
};

/// What the binary hands the assembly.
pub static GAME: Game =
    Game { name: "sketch", crates: &[GAME_SIM], order: None, sessions: Some(game_sim::sessions) };

// ---- 2. The cooked content a headless run holds in memory ----

struct Store;

struct Blob;

impl Asset for Blob {
    const KIND: AssetKind = AssetKind::from_name("sketch::blob");
    const FORMAT_VERSION: u32 = 1;
}

impl PublishedAssets for Store {
    fn request(&self, _: AssetId, _: AssetVersion, _: LoadPriority) {}

    fn get(&self, id: AssetId, version: AssetVersion) -> Readiness<UntypedHandle> {
        Readiness::Ready(UntypedHandle::new(id, version, Blob))
    }
}

/// The version table of `region`'s one asset.
fn table_of(region: RegionId) -> VersionTable {
    [(AssetId::from_bits(region.0), AssetVersion::from_bits(1).expect("non-zero"))]
        .into_iter()
        .collect()
}

/// One region's content: an empty baseline and one asset, built in memory, which the
/// frames carry as their own bundles over `CookedWorld::empty()`. A world over packs is
/// `tests/stream.rs`'s.
pub(crate) struct InMemory {
    region: RegionId,
    baseline: Arc<Baseline>,
}

impl InMemory {
    pub(crate) fn new(region: RegionId) -> Result<Self> {
        let baseline = Arc::new(Baseline::from_rows(AssetSet::new(), [], [])?);
        Ok(Self { region, baseline })
    }

    /// The region's bundle in its cooked state, for the first frame.
    pub(crate) fn fresh(&self) -> Result<RegionBundle> {
        Ok(RegionBundle {
            seed: self.region.0,
            mode: RegionMode::Simulated,
            baseline: Arc::clone(&self.baseline),
            overlay: None,
            resources: Vec::new(),
            transient_resources: Vec::new(),
            assets: Some(PinnedTable::pin(&Store, &table_of(self.region)).ready().ok_or_else(
                || Error::new(ErrorKind::NotFound, "the store has not published it"),
            )?),
        })
    }
}

/// The frames a headless run feeds: the region's bundle and player 1's join into it in the
/// first, nothing after. On a `Start::Loaded` run the first frame's entry meets the saved
/// region in the driver's stored state: the saved state loads, and this entry lends it the
/// mode and the pinned table (`README.md`, "Streaming", *A start from a save*).
fn frames(cooked: Arc<InMemory>) -> Result<Frames> {
    let mut first = Some(cooked.fresh()?);
    let region = cooked.region;
    Ok(Box::new(move |_| {
        let mut input = TickInput::default();
        if let Some(bundle) = first.take() {
            input.loaded.insert(region, bundle);
            input.sessions.insert(PlayerId(1), SessionEvent::Join { region });
        }
        input
    }))
}

/// The frames of a world started from a save: the region's bundle alone in the first,
/// which lends the saved state its baseline, mode and table, as a world with no pack has
/// no layout to load it from; nothing after.
fn lent(cooked: &InMemory) -> Result<Frames> {
    let mut first = Some(cooked.fresh()?);
    let region = cooked.region;
    Ok(Box::new(move |_| {
        let mut input = TickInput::default();
        if let Some(bundle) = first.take() {
            input.loaded.insert(region, bundle);
        }
        input
    }))
}

// ---- 3. `main` of `app-headless` ----

/// The binary's `main`, after it installs the crash hook and the stderr subscriber: the
/// executor's defaults, the headless world, `ticks` ticks at tick rate from a spawned timer
/// root, the report on stdout, an optional save, an orderly shutdown. `main` returns the
/// first error, which is the policy's `Stop`; a failed save is logged, as the policy says,
/// the run still reports, and the exit status is 2.
fn headless_main(ticks: u32, save_to: Option<PathBuf>) -> Result<ExitCode> {
    let cooked = Arc::new(InMemory::new(RegionId(1))?);
    let config = HeadlessConfig {
        workers: Workers::default(),
        world: WorldConfig::headless(),
        start: Start::Fresh,
        saves: save_to.as_deref().and_then(Path::parent).map(Path::to_path_buf),
        packs: None,
        budgets: Budgets::UNBOUNDED,
    };
    let mut app = Headless::start(&GAME, config)?;
    let report: RunReport = app.run(ticks, frames(cooked)?)?;
    println!(
        "{} ticks in {} frames ({} behind), hash {:#018x}",
        report.ticks, report.frames, report.behind, report.hash
    );
    let mut exit = ExitCode::SUCCESS;
    if let Some(slot) = save_to {
        match app.save(slot.clone()) {
            Ok(()) => println!("saved to {}", slot.display()),
            // `Headless::save` logged it as the policy decides: `Log`, and the run reports.
            Err(error) => {
                eprintln!("the save failed: {error}");
                exit = ExitCode::from(2);
            }
        }
    }
    let _log = app.shutdown();
    Ok(exit)
}

/// The same binary resuming from a slot: the save decoded before any world exists, its
/// tick and regions into the driver's stored state through `Start::Loaded`, from which
/// the first step loads every one under `Directed`, the first frame lending its bundle.
fn resume_main(slot: &[u8], ticks: u32) -> Result<RunReport> {
    let cooked = InMemory::new(RegionId(1))?;
    let saved = load(&GAME, slot)?;
    let config = HeadlessConfig {
        workers: Workers::default(),
        world: WorldConfig::headless(),
        start: Start::Loaded(saved),
        saves: None,
        packs: None,
        budgets: Budgets::UNBOUNDED,
    };
    let mut app = Headless::start(&GAME, config)?;
    let report = app.run(ticks, lent(&cooked)?)?;
    app.shutdown();
    Ok(report)
}

// ---- 4. A SOUR test of the assembly ----

/// Steers the player's body along the ground by its input, keeping what gravity gave it,
/// so the input applier's writes reach the solver's state, which the world hash covers.
#[system(name = "sketch::steer", worlds = [server, prediction])]
fn steer(input: &PlayerInput, velocity: Mut<Velocity>) {
    let planar = input.world_movement() * Scalar::from_i32(4);
    velocity.linear = Vec3::new(planar.x, velocity.linear.y, planar.z);
}

fn register_steer(registration: &mut Registration) {
    registration.stage(Stage::Simulation).add(&STEER);
}

fn no_types(_: &mut TypeTable) -> Result<()> {
    Ok(())
}

/// What the SOUR run adds to the sketch: a system that steers player 1's body.
static SKETCH_BODY: CrateRegistration = CrateRegistration {
    name: "sketch-body",
    types: no_types,
    setup: None,
    systems: register_steer,
    migrations: None,
};

/// The sketch with a body: player 1 joins as a dynamic sphere, claimed and anchored, that
/// falls under gravity while its input steers it, so the solver pool (sized from the
/// workers SOUR's modes vary) and the input applier both enter the hash. It steps
/// `game_sim::count` and spawns through an applier of its own; `game_sim::sessions` is
/// recorded by `a_recorded_join_leave_and_rejoin`.
static STEERED_GAME: Game = Game {
    name: "sketch-steered",
    crates: &[GAME_SIM, SKETCH_BODY],
    order: None,
    sessions: Some(bodies),
};

fn bodies() -> Box<dyn SessionApplier> {
    Box::new(Bodies)
}

struct Bodies;

impl SessionApplier for Bodies {
    fn apply(&mut self, world: &mut World, player: PlayerId, event: SessionEvent) -> Result<()> {
        match event {
            SessionEvent::Join { region } => {
                let key = StableKey::Net(world.allocate_net_id()?);
                let start = Vec3::new(Scalar::ZERO, Scalar::from_i32(10), Scalar::ZERO);
                let row = (
                    Counter(0),
                    ClaimedBy { player },
                    StreamingAnchor { priority: 0 },
                    Transform::at(start),
                    Velocity::ZERO,
                    RigidBody::dynamic(),
                    Collider::new(Shape::sphere(Scalar::HALF)),
                );
                world.spawn(key, region, row)
            }
            SessionEvent::Leave => Ok(()),
        }
    }
}

/// Player 1's sample at `tick`: the stick forward, the yaw turning a little every tick.
fn sample(tick: Tick) -> PlayerInput {
    let movement = Axis2 { x: 0, y: AXIS_SCALE };
    PlayerInput { movement, yaw: Yaw(tick.0.wrapping_mul(97) as u16), ..PlayerInput::default() }
}

/// What a run feeds the app: one frame for each tick.
type Frames = Box<dyn FnMut(Tick) -> TickInput + Send>;

/// `frames`, with player 1's sample in every tick's frame.
fn steered_frames(cooked: Arc<InMemory>) -> Result<Frames> {
    let mut frames = frames(cooked)?;
    Ok(Box::new(move |tick| {
        let mut input = frames(tick);
        let bytes = sample(tick).to_sample_bytes().to_vec();
        let sample = PlayerSample { input_tick: tick, substituted: false, sample: bytes };
        input.inputs.insert(PlayerId(1), sample);
        input
    }))
}

/// What a recorded run steps: the game, the frames it is fed, and what must hold of the app
/// after every tick and after the last, each a check every mode agrees on.
struct Scenario {
    game: &'static Game,
    frames: fn(Arc<InMemory>) -> Result<Frames>,
    each: fn(&Headless, Tick) -> Result<()>,
    last: fn(&Headless, Tick) -> Result<()>,
}

/// Runs `ticks` ticks of `scenario` under the runner's session, one `step` each, recording
/// the hash after every tick and the chaos log at the end: `lactose_sim::harness::
/// run_recorded`'s shape, over the assembly instead of a bare simulation. Beside it, as a
/// stream of its own named as the test with `::physics` appended, `PhysicsSnapshot::hash`
/// of the server's world after every tick (D145). A refused bundle or session event is the
/// step's output and fails the test, and so does a failed check of the scenario's. Outside
/// the runner the session is production and nothing is recorded.
fn recorded_run(test: &str, ticks: u32, scenario: &Scenario) -> Result<()> {
    let session = Session::from_env().map_err(protocol_error)?;
    let config = *session.config();
    let layout = match config.layout {
        Layout::Production => layout_mode(ChunkCapacity::Production, 0)?,
        Layout::Perturbed { capacity: Capacity::Rows(n), seed } => {
            layout_mode(ChunkCapacity::Rows(n), seed)?
        }
        Layout::Perturbed { capacity: Capacity::Bytes(n), seed } => {
            layout_mode(ChunkCapacity::Bytes(n), seed)?
        }
    };
    let workers = Workers {
        frame_workers: config.workers.map(NonZeroU32::get),
        chaos: config.chaos_seed.map(chaos),
        ..Workers::default()
    };
    let stream = StreamConfig { pace: StreamPace::Lockstep, ..StreamConfig::UNBOUNDED };
    let world =
        WorldConfig { layout, regions: RegionControl::Directed, stream, ..WorldConfig::headless() };
    // A `Free` session records no hash under SOUR (`README.md`, "Streaming").
    assert!(matches!(world.stream.pace, StreamPace::Lockstep), "a recorded world is Lockstep");
    let config_applied = HeadlessConfig {
        workers,
        world,
        start: Start::Fresh,
        saves: None,
        packs: None,
        budgets: Budgets::UNBOUNDED,
    };
    let cooked = Arc::new(InMemory::new(RegionId(1))?);
    let mut app = Headless::start(scenario.game, config_applied)?;
    // What the assembly built, as its world and executor report it, never the session's
    // request: a world the assembly built under another layout fails the runner's check.
    let world = app.server().expect("a started app has its server").simulation().world();
    let applied = RunConfig {
        workers: config.workers.map(|_| {
            NonZeroU32::new(app.executor().frame_worker_count()).expect("at least one worker")
        }),
        layout: applied_layout(world.layout())?,
        chaos_seed: app.executor().chaos_config().map(|chaos| chaos.seed),
    };
    let physics_test = format!("{test}::physics");
    let mut recorder = session.recorder(test, &applied).map_err(protocol_error)?;
    let mut physics = session.recorder(&physics_test, &applied).map_err(protocol_error)?;
    let mut frames = (scenario.frames)(cooked)?;
    for _ in 0..ticks {
        let next = Tick(app.tick().0 + 1);
        let out: StepOutput = app.step(frames(next))?;
        if !out.failures.is_empty() {
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!("refused at {next:?}: {out:?}"),
            ));
        }
        recorder.record(app.tick().0, app.hash()?).map_err(protocol_error)?;
        let world = app.server().expect("a started app has its server").simulation().world();
        physics.record(app.tick().0, snapshot(world)?.hash()).map_err(protocol_error)?;
        (scenario.each)(&app, next)?;
    }
    (scenario.last)(&app, Tick(ticks))?;
    if let Some(log) = app.shutdown() {
        for name in [test, &physics_test] {
            session.write_execution_log(name, log.as_bytes()).map_err(protocol_error)?;
        }
    }
    Ok(())
}

/// Player 1's body after `last`: it holds the last tick's sample, the input applier's
/// write, and it has fallen and moved along the ground, the solver's.
fn steered(app: &Headless, last: Tick) -> Result<()> {
    let world = app.server().expect("the server").simulation().world();
    let missing = |what: &str| Error::new(ErrorKind::NotFound, format!("player 1's {what}"));
    let key = player_entity(world, PlayerId(1)).ok_or_else(|| missing("entity"))?;
    if world.get::<PlayerInput>(key) != Some(&sample(last)) {
        return Err(Error::new(ErrorKind::InvalidData, "the last sample was not applied"));
    }
    let at = world.get::<Transform>(key).ok_or_else(|| missing("transform"))?.translation;
    let ground = at.x * at.x + at.z * at.z;
    if at.y >= Scalar::from_i32(10) || ground <= Scalar::ONE {
        return Err(Error::new(ErrorKind::InvalidData, format!("the body did not move: {at:?}")));
    }
    Ok(())
}

pub(crate) fn protocol_error(error: protocol::ProtocolError) -> Error {
    Error::new(ErrorKind::InvalidData, error.to_string())
}

/// The layout a world reports, as the runner spells it; one no SOUR mode builds fails.
pub(crate) fn applied_layout(layout: &LayoutConfig) -> lactose_core::Result<Layout> {
    Ok(match layout_mode_of(layout)? {
        (ChunkCapacity::Production, _) => Layout::Production,
        (ChunkCapacity::Rows(n), seed) => Layout::Perturbed { capacity: Capacity::Rows(n), seed },
        (ChunkCapacity::Bytes(n), seed) => Layout::Perturbed { capacity: Capacity::Bytes(n), seed },
    })
}

pub(crate) fn chaos(seed: u64) -> ChaosConfig {
    ChaosConfig { seed, shuffle_steals: true, inject_yields: true, force_split: true, record: true }
}

/// [`STEERED_GAME`] for 120 ticks: the body the input steers has moved by the last.
#[test]
fn a_recorded_headless_run() {
    let scenario = Scenario {
        game: &STEERED_GAME,
        frames: steered_frames,
        each: |_, _| Ok(()),
        last: steered,
    };
    recorded_run("lactose_app::headless::a_recorded_headless_run", 120, &scenario).unwrap();
}

/// The tick whose frame carries player 1's leave, in [`rejoin_frames`].
const LEAVE: Tick = Tick(10);
/// The tick whose frame carries player 1's second join.
const REJOIN: Tick = Tick(20);

/// `frames`, with player 1's sample in every tick's frame, a leave at [`LEAVE`] and a second
/// join into the region at [`REJOIN`].
fn rejoin_frames(cooked: Arc<InMemory>) -> Result<Frames> {
    let region = cooked.region;
    let mut frames = steered_frames(cooked)?;
    Ok(Box::new(move |tick| {
        let mut input = frames(tick);
        if tick == LEAVE {
            input.sessions.insert(PlayerId(1), SessionEvent::Leave);
        } else if tick == REJOIN {
            input.sessions.insert(PlayerId(1), SessionEvent::Join { region });
        }
        input
    }))
}

/// The shipped applier against `crates/sim/README.md`'s contract after `tick`: while player
/// 1 is joined, one row is claimed by them and one row of the world is anchored,
/// `player_entity` resolves the claimed row, it holds a counter and the input applier has
/// written this tick's sample into it; between the leave and the second join, no row is
/// claimed or anchored and nothing resolves.
fn one_claimed_row(app: &Headless, tick: Tick) -> Result<()> {
    let world = app.server().expect("the server").simulation().world();
    let joined = tick < LEAVE || tick >= REJOIN;
    let claimed = world.claimed(PlayerId(1)).count();
    // A leave removes the anchor as well as the claim: the region policy reads every
    // anchor, claimed or not, and neither is hashed.
    let anchored: usize = world.columns::<StreamingAnchor>().map(|c| c.keys().len()).sum();
    let resolved = player_entity(world, PlayerId(1));
    let fail = |what: String| Err(Error::new(ErrorKind::InvalidData, format!("{tick:?}: {what}")));
    if anchored != usize::from(joined) {
        return fail(format!("{anchored} rows anchored"));
    }
    match (joined, resolved) {
        (true, Some(key)) => {
            if claimed != 1 {
                return fail(format!("{claimed} rows claimed by player 1"));
            }
            if world.get::<Counter>(key).is_none() {
                return fail("player 1's row has no counter".to_owned());
            }
            if world.get::<PlayerInput>(key) != Some(&sample(tick)) {
                return fail("the sample was not applied to player 1's row".to_owned());
            }
            Ok(())
        }
        (true, None) => fail(format!("player 1 is joined and unresolved, {claimed} rows claimed")),
        (false, None) if claimed == 0 => Ok(()),
        (false, _) => fail(format!("player 1 left and {claimed} rows are claimed")),
    }
}

/// `game_sim::sessions`, as the binary ships it, through a join, a leave and a second join,
/// with player 1's sample in every frame: [`one_claimed_row`] holds after every tick.
#[test]
fn a_recorded_join_leave_and_rejoin() {
    let scenario =
        Scenario { game: &GAME, frames: rejoin_frames, each: one_claimed_row, last: |_, _| Ok(()) };
    recorded_run("lactose_app::headless::a_recorded_join_leave_and_rejoin", 30, &scenario).unwrap();
}

// ---- 5. The headless app's proof ----

const TICKS: u32 = 30;

/// A headless app of the sketch game with `workers` frame workers.
fn app(workers: Workers, start: Start, saves: Option<PathBuf>) -> (Headless, Arc<InMemory>) {
    let cooked = Arc::new(InMemory::new(RegionId(1)).expect("the content"));
    let world = WorldConfig::headless();
    let config =
        HeadlessConfig { workers, world, start, saves, packs: None, budgets: Budgets::UNBOUNDED };
    let app = Headless::start(&GAME, config).expect("the app starts");
    (app, cooked)
}

fn with_workers(frame_workers: u32) -> Workers {
    Workers {
        frame_workers: Some(frame_workers),
        background_workers: Some(1),
        ..Workers::default()
    }
}

/// `ticks` steps with the sketch's frames, then the hash.
fn stepped(app: &mut Headless, cooked: &Arc<InMemory>, ticks: u32) -> u64 {
    let mut frames = frames(Arc::clone(cooked)).expect("the frames");
    for _ in 0..ticks {
        let next = Tick(app.tick().0 + 1);
        let out = app.step(frames(next)).expect("the step");
        assert!(out.failures.is_empty(), "{out:?}");
    }
    app.hash().expect("the hash")
}

/// A directory of this process's own under the system's temporary directory, emptied.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lactose-app-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn a_headless_run_is_a_function_of_its_frames() {
    let (mut by_step, cooked) = app(with_workers(2), Start::Fresh, None);
    let stepped_hash = stepped(&mut by_step, &cooked, TICKS);
    by_step.shutdown();

    let (mut by_run, cooked) = app(with_workers(2), Start::Fresh, None);
    let report = by_run.run(TICKS, frames(cooked).expect("the frames")).expect("the run");
    assert_eq!(report.ticks, TICKS);
    assert!(report.frames >= TICKS / CATCH_UP_CAP);
    assert_eq!(report.hash, stepped_hash, "the paced run hashes as the stepped one");
    assert_eq!(by_run.tick(), Tick(TICKS));
    by_run.shutdown();

    for workers in [1, 3] {
        let (mut other, cooked) = app(with_workers(workers), Start::Fresh, None);
        assert_eq!(stepped(&mut other, &cooked, TICKS), stepped_hash, "{workers} workers");
        other.shutdown();
    }
}

#[test]
fn a_run_on_a_replay_executor_is_unsupported_before_any_tick() {
    let chaos = Workers { chaos: Some(chaos(7)), ..with_workers(2) };
    let (mut recorded, cooked) = app(chaos, Start::Fresh, None);
    stepped(&mut recorded, &cooked, 3);
    let log = recorded.shutdown().expect("chaos recorded a log");
    let replay = Workers { replay: Some(log), ..with_workers(2) };
    let (mut replaying, cooked) = app(replay, Start::Fresh, None);
    let error = replaying.run(5, frames(cooked).expect("the frames")).expect_err("refused");
    assert_eq!(error.kind(), ErrorKind::Unsupported);
    assert_eq!(replaying.tick(), Tick(0), "before any tick");
    replaying.shutdown();
}

#[test]
fn a_save_through_a_file_resumes_where_the_original_goes_on() {
    let dir = scratch("save");
    let slot = dir.join("slot.sav");
    let (mut original, cooked) = app(with_workers(2), Start::Fresh, Some(dir.clone()));
    stepped(&mut original, &cooked, TICKS);
    original.save(slot.clone()).expect("the save");
    let bytes = std::fs::read(&slot).expect("the slot");
    let saved = load(&GAME, &bytes).expect("the load");
    assert_eq!(saved.tick, Tick(TICKS));
    assert_eq!(saved.regions.len(), 1);

    // The resumed world's first step loads the saved region from the driver's stored
    // state, its first frame lending the bundle.
    let (mut resumed, _) = app(with_workers(2), Start::Loaded(saved), None);
    assert_eq!(resumed.tick(), Tick(TICKS));
    let later = |app: &mut Headless, mut frames: Frames| {
        for tick in 0..TICKS {
            let out = app.step(frames(Tick(tick))).expect("the step");
            assert!(out.failures.is_empty(), "{out:?}");
        }
        app.hash().expect("the hash")
    };
    let resumed_hash = later(&mut resumed, lent(&cooked).expect("the frames"));
    assert_eq!(resumed_hash, later(&mut original, Box::new(|_| TickInput::default())));
    resumed.shutdown();
    original.shutdown();

    // A corrupt section fails at `load`, before any world exists.
    let mut corrupt = bytes;
    let last = corrupt.len() - 1;
    corrupt[last] ^= 0xff;
    assert!(load(&GAME, &corrupt).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_saved_world_resumes_with_no_file() {
    let executor =
        Executor::builder().frame_workers(2).background_workers(1).build().expect("executor");
    let cooked = Arc::new(InMemory::new(RegionId(1)).expect("the content"));
    let build = |start| {
        let config = WorldConfig::headless();
        build_server(&executor, &GAME, config, start, CookedWorld::empty()).expect("the server")
    };
    let step = |server: Server, frame| {
        let (server, out) = executor.block_on(server.step(&executor, frame)).expect("the step");
        assert!(out.failures.is_empty(), "{out:?}");
        server
    };
    let mut original = build(Start::Fresh);
    let mut frames = frames(Arc::clone(&cooked)).expect("the frames");
    for _ in 0..TICKS {
        let next = Tick(original.tick().0 + 1);
        original = step(original, frames(next));
    }
    let (mut original, saved) =
        executor.block_on(original.save_point(&executor)).expect("the save point");
    let mut resumed = build(Start::Loaded(saved));
    let mut lent = lent(&cooked).expect("the frames");
    for tick in 0..TICKS {
        original = step(original, TickInput::default());
        resumed = step(resumed, lent(Tick(tick)));
    }
    assert_eq!(resumed.hash().expect("the hash"), original.hash().expect("the hash"));
    resumed.shutdown();
    original.shutdown();
    executor.shutdown();
}

#[cfg(unix)]
#[test]
fn a_failed_replace_leaves_the_previous_file() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = scratch("replace");
    let slot = dir.join("slot.sav");
    let (mut app, cooked) = app(with_workers(2), Start::Fresh, Some(dir.clone()));
    stepped(&mut app, &cooked, 3);
    app.save(slot.clone()).expect("the first save");
    let first = std::fs::read(&slot).expect("the slot");
    for _ in 0..3 {
        app.step(TickInput::default()).expect("the step");
    }
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).expect("read-only");
    let failed = app.save(slot.clone());
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).expect("writable");
    assert!(failed.is_err(), "a directory that refuses the new file fails the save");
    assert_eq!(std::fs::read(&slot).expect("the slot"), first, "the previous save is intact");
    assert!(app.server().is_some(), "a failed save leaves the world");
    app.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_chaos_runs_log_is_read_at_shutdown() {
    let chaos = Workers { chaos: Some(chaos(11)), ..with_workers(2) };
    let (mut app, cooked) = app(chaos, Start::Fresh, None);
    stepped(&mut app, &cooked, 5);
    let log = app.shutdown().expect("the log");
    assert!(!log.as_bytes().is_empty());
}

#[test]
fn the_timer_root_constants_hold() {
    assert_eq!(CATCH_UP_CAP, 4);
    const { assert!(LOG_RETENTION >= CATCH_UP_CAP) };
    assert_eq!(TICK_PERIOD, Duration::from_nanos(16_666_666));
    assert_eq!(WorldConfig::headless().log_retention, LOG_RETENTION);
    assert!(matches!(WorldConfig::headless().regions, RegionControl::Directed));
}

#[test]
fn the_milestone_1_policy_is_the_table() {
    let policy = ErrorPolicy::MILESTONE_1;
    let error = Error::new(ErrorKind::InvalidData, "any");
    for source in [Source::Executor, Source::Load] {
        assert_eq!(policy.respond(source, &error), Response::Stop, "{source:?}");
    }
    for kept in [false, true] {
        assert_eq!(policy.respond(Source::Server { kept }, &error), Response::Stop);
    }
    assert_eq!(policy.respond(Source::Prediction { kept: true }, &error), Response::Resync);
    assert_eq!(policy.respond(Source::Prediction { kept: false }, &error), Response::Stop);
    assert_eq!(policy.respond(Source::Save, &error), Response::Log);
    // Architecture section 14: a client-only asset failure requests a resync.
    assert_eq!(policy.respond(Source::Cooked, &error), Response::Resync);
    // The milestone 1 table reads no error kind: a disk-full save is logged like any other.
    let full = Error::new(ErrorKind::StorageFull, "the disk");
    assert_eq!(policy.respond(Source::Save, &full), Response::Log);
}

#[test]
fn the_log_target_is_no_module_path_prefix() {
    // `EnvFilter` matches a directive's target by prefix: the target must not be one that
    // a `lactose_*` module path starts with.
    assert_eq!(LOG_TARGET, "app");
    assert!(!"lactose_app".starts_with(LOG_TARGET));
}

#[test]
fn no_refusal_is_empty() {
    assert!(LifecycleFailures::default().is_empty());
    assert!(StepOutput::default().failures.is_empty());
}

#[test]
fn a_registration_is_a_plain_value() {
    let game: Game = GAME;
    assert_eq!(game.crates.len(), 1);
    assert_eq!(game.crates[0].name, "game-sim");
    assert!(game.crates[0].setup.is_none());
    assert!(game.crates[0].migrations.is_none());
}

// The binary's `main` and the resume sketch: type-checked here, run by the binary.
const _: fn(u32, Option<PathBuf>) -> Result<ExitCode> = headless_main;
const _: fn(&[u8], u32) -> Result<RunReport> = resume_main;

/// Ruling 4.1 of the streaming lane: `Headless::start` over a cooked directory of two packs,
/// one holding the layout and one the baseline, lists and mounts the set, writes an
/// `Anchored` world's atlas from the layout, and the ring around a joined anchor enters from
/// the store: the regions loaded are those the layout places within the streaming radius of
/// the joined one's cell. The layout numbers its regions against their cells' order, so a
/// world whose atlas were not the layout's would load others. The start mounts every pack
/// before it asks the store for anything: a request made before the mounts finds no pack,
/// and the store logs the failure at `warn`, so the start logs no warning of the store's.
#[test]
fn headless_start_over_a_cooked_directory_streams_from_its_layout() {
    use lactose_asset::{PackBuilder, RegionBaseline, Storage};
    use lactose_bundle::{LayoutEntry, RegionLayout};
    use lactose_sim::RegionAtlas;

    let dir = scratch("packs");
    std::fs::create_dir_all(&dir).unwrap();
    let baseline = Baseline::from_rows(AssetSet::new(), [], []).unwrap();
    // Six cells in a row, region `60 - 10 x` at `(x, 0)`.
    let region_at = |x: i32| 60 - 10 * u64::try_from(x).unwrap();
    let entries = (0..6).map(|x| LayoutEntry {
        region: region_at(x),
        x,
        y: 0,
        seed: region_at(x),
        baseline: baseline.content_hash(),
    });
    let layout = RegionLayout::from_entries(entries.collect::<Vec<_>>()).unwrap();
    let packs = [("a.pack", layout.cook()), ("b.pack", RegionBaseline::cook(&baseline))];
    for (name, (id, cooked)) in packs {
        let mut pack = PackBuilder::new();
        pack.add(id, &cooked, Storage::Raw).unwrap();
        std::fs::write(dir.join(name), pack.finish().unwrap()).unwrap();
    }

    let mut world = WorldConfig::headless();
    world.regions =
        RegionControl::Anchored { atlas: RegionAtlas::new(), pinned: Default::default() };
    world.stream.pace = StreamPace::Lockstep;
    let config = HeadlessConfig {
        workers: with_workers(2),
        world,
        start: Start::Fresh,
        saves: None,
        packs: Some(dir.clone()),
        budgets: Budgets::UNBOUNDED,
    };
    let warnings = StoreWarnings::default();
    let mut app = tracing::subscriber::with_default(warnings.clone(), || {
        Headless::start(&GAME, config).expect("started over the directory")
    });
    let logged = warnings.0.lock().unwrap_or_else(PoisonError::into_inner).clone();
    assert_eq!(logged, [] as [String; 0], "the store was asked before its mounts");
    let joined = region_at(0);
    let mut join = TickInput::default();
    join.sessions.insert(PlayerId(1), SessionEvent::Join { region: RegionId(joined) });
    let out = app.step(join).expect("the join's step");
    assert!(out.failures.is_empty() && out.refusals.is_empty(), "{out:?}");
    for _ in 0..3 {
        let out = app.step(TickInput::default()).expect("a step");
        assert!(out.failures.is_empty() && out.refusals.is_empty(), "{out:?}");
    }
    let server = app.server().expect("a server");
    let loaded: std::collections::BTreeSet<u64> =
        server.simulation().world().regions().map(|region| region.0).collect();
    let near: std::collections::BTreeSet<u64> = (0..=2).map(region_at).collect();
    assert_eq!(loaded, near, "the ring of cells 0 to 2, as the layout numbers them");
    assert_eq!(server.stream().entered, 3);
    app.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The store's `warn` events and worse, as text, on the thread it is the default of.
#[derive(Clone, Default)]
struct StoreWarnings(Arc<std::sync::Mutex<Vec<String>>>);

/// An event's fields as text.
struct Message(String);

impl tracing::field::Visit for Message {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        use std::fmt::Write as _;
        let _ = write!(self.0, "{}={value:?} ", field.name());
    }
}

impl tracing::Subscriber for StoreWarnings {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        metadata.target() == lactose_asset::LOG_TARGET && *metadata.level() <= tracing::Level::WARN
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let mut message = Message(String::new());
        event.record(&mut message);
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push(message.0);
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

/// A finite memory budget for the store of a `Lockstep` world is refused before anything is
/// started, with a directory and with none; the window is not, nor is either under the free
/// pace, nor the same world with the store's memory unbounded.
#[test]
fn headless_start_refuses_a_memory_budget_under_lockstep() {
    let started = |pace: StreamPace, budgets: Budgets, packs: Option<PathBuf>| {
        let mut world = WorldConfig::headless();
        world.stream.pace = pace;
        let start = Start::Fresh;
        let config =
            HeadlessConfig { workers: with_workers(2), world, start, saves: None, packs, budgets };
        Headless::start(&GAME, config).map(Headless::shutdown)
    };
    let window = Budgets { memory: MemoryBudget::UNBOUNDED, io: IoBudget::STREAMED };
    // The directory is not there, which the refusal does not come to read.
    for packs in [None, Some(PathBuf::from("no-such-directory"))] {
        let error = started(StreamPace::Lockstep, Budgets::STREAMED, packs).err();
        let error = error.expect("refused");
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
        assert!(error.message().contains("Lockstep"), "{error}");
    }
    started(StreamPace::Lockstep, window, None).expect("a recorded session's budgets");
    started(StreamPace::Free, Budgets::STREAMED, None).expect("a binary's budgets");
}

/// A probe of host memory is refused under `Lockstep` through the headless entry too, and is
/// not under the free pace, nor is a `Lockstep` world without one.
#[test]
fn headless_start_refuses_a_probe_under_lockstep() {
    let started = |pace: StreamPace, probe: Option<HostProbe>| {
        let mut world = WorldConfig::headless();
        world.stream.pace = pace;
        world.stream.probe = probe;
        let (start, budgets) = (Start::Fresh, Budgets::UNBOUNDED);
        let config = HeadlessConfig {
            workers: with_workers(2),
            world,
            start,
            saves: None,
            packs: None,
            budgets,
        };
        Headless::start(&GAME, config).map(Headless::shutdown)
    };
    let error = started(StreamPace::Lockstep, Some(|_| 0)).expect_err("refused");
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
    assert!(error.message().contains("Lockstep"), "{error}");
    started(StreamPace::Lockstep, None).expect("a recorded session's");
    started(StreamPace::Free, Some(|_| 0)).expect("a binary's");
}

/// The store's budgets are set before the store is asked for anything: the layout, the first
/// load a start asks for, is refused by a budget a byte under its size, and is not by one at
/// it. A store that lets a load over its window wait for ever leaves the start stuck, so each
/// start is on a thread of its own and is waited for within a bound.
#[test]
fn headless_start_sets_the_budgets_before_the_layouts_load() {
    use lactose_asset::{PackBuilder, Storage};
    use lactose_bundle::{LayoutEntry, RegionLayout};

    let dir = scratch("budgets");
    std::fs::create_dir_all(&dir).unwrap();
    let entry = LayoutEntry { region: 7, x: 0, y: 0, seed: 7, baseline: 1 };
    let (id, cooked) = RegionLayout::from_entries([entry]).unwrap().cook();
    let mut pack = PackBuilder::new();
    pack.add(id, &cooked, Storage::Raw).unwrap();
    std::fs::write(dir.join("a.pack"), pack.finish().unwrap()).unwrap();
    let size = cooked.bytes.len() as u64;

    // The bound of a failure alone: a start takes milliseconds.
    const BOUND: Duration = Duration::from_secs(20);
    let started = |budgets: Budgets| {
        let config = HeadlessConfig {
            workers: with_workers(2),
            world: WorldConfig::headless(),
            start: Start::Fresh,
            saves: None,
            packs: Some(dir.clone()),
            budgets,
        };
        let (ended, end) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = ended.send(Headless::start(&GAME, config).map(Headless::shutdown));
        });
        end.recv_timeout(BOUND)
            .unwrap_or_else(|error| panic!("a start under {budgets:?} did not end: {error}"))
    };
    let memory = |resident_bytes| Budgets {
        memory: MemoryBudget { resident_bytes },
        io: IoBudget::UNBOUNDED,
    };
    let window = |in_flight_bytes| Budgets {
        memory: MemoryBudget::UNBOUNDED,
        io: IoBudget { in_flight_bytes },
    };
    for budgets in [memory(size - 1), window(size - 1)] {
        let error = started(budgets).expect_err("the layout is over the budget");
        assert_eq!(error.kind(), ErrorKind::ResourceExhausted, "{error}");
    }
    for budgets in [memory(size), window(size)] {
        started(budgets).expect("the layout is at the budget");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// An `Anchored` world with no cooked directory is refused as an empty atlas is.
#[test]
fn headless_start_refuses_an_anchored_world_with_no_directory() {
    use lactose_sim::RegionAtlas;

    let mut world = WorldConfig::headless();
    world.regions =
        RegionControl::Anchored { atlas: RegionAtlas::new(), pinned: Default::default() };
    let config = HeadlessConfig {
        workers: with_workers(2),
        world,
        start: Start::Fresh,
        saves: None,
        packs: None,
        budgets: Budgets::UNBOUNDED,
    };
    let error = Headless::start(&GAME, config).err().expect("refused");
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
}
