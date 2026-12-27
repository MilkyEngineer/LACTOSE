//! The server world, its store of saved regions and the timer root's frame around it
//! (architecture sections 5.1, 9.2, 9.3, 11 and 15.2; `crates/sim/README.md`, "The timer
//! root" and "Regions").

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::future::{Future, poll_fn};
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use lactose_asset_api::{AssetFailure, AssetVersion, PinnedTable};
use lactose_bundle::Baseline;
use lactose_core::{Error, ErrorKind, Result, Tick};
use lactose_ecs::{RegionId, RegionMode, WorldKind};
use lactose_net_api::{GatherState, RegionRelevance, StagingFrame, gather_state};
use lactose_persist::{Container, ContainerHeader, RegionRecords, SchemaTable};
use lactose_sim::{
    AssetFailureEvent, LoadFailure, RegionBundle, RegionControl, RegionExport, RegionLifecycle,
    RegionRequest, RegionUrgency, RunError, SessionFailure, Simulation, TickInput, TimeScale,
};
use lactose_task::{Executor, Sleep, TickPacer, WorkerClass};
use tracing::{debug, error, warn};

use crate::assemble;
use crate::game::Game;
use crate::journal::{Origin, Recorder};
use crate::policy::{ErrorPolicy, LOG_TARGET, Source, run_source};
use crate::runtime::{CATCH_UP_CAP, SolverExit, TICK_PERIOD};
use crate::save::{SaveEncode, SavedWorld, saved_binds};
use crate::stream::{
    CookedWorld, RegionScene, SETTLE_LIMIT, StoredRegion, StreamPace, StreamRefusal, StreamStats,
    Streamer,
};
use crate::world::{Start, WorldConfig};

/// A server world between runs: the simulation, its pacer, the schema table a save and a
/// relevance message share, the time scale the server decided, and the streaming driver,
/// which answers the lifecycle's requests from the store and holds the saved state of
/// every region that is not loaded ([`kept`](Self::kept)) and the baseline of every
/// loaded one. Built by [`build_server`]; stepped by value from the timer root through
/// [`step`](Self::step) or [`frame`](Self::frame); ended by [`shutdown`](Self::shutdown),
/// which drops the world and the driver and waits for the world's solver threads.
pub struct Server {
    simulation: Simulation,
    core: Core,
}

/// Everything of a [`Server`] but the simulation, so a run can move the simulation out and
/// put it back.
struct Core {
    pacer: TickPacer,
    schemas: Arc<SchemaTable>,
    time_scale: TimeScale,
    pending_scale: Option<TimeScale>,
    /// The scale the last step carried, `REAL_TIME` at build: the world's `TimeScale`
    /// mirror, kept here so the pacer is never read back from the world.
    carried: TimeScale,
    stream: Streamer,
    pace: StreamPace,
    /// What the driver put into the frame of a step that failed before the simulation
    /// ran: the next step's frame takes it first.
    carry: Carry,
    /// Until the first step of a world started from a save has run: the regions that step
    /// waits for, each with the kind of the last refusal reported for it.
    resume: Option<BTreeMap<RegionId, Option<ErrorKind>>>,
    /// The longest one wait lasts: [`SETTLE_LIMIT`], shorter in this crate's unit tests.
    limit: Duration,
    /// Between two polls of a wait: [`POLL_INTERVAL`], longer in a unit test that shows
    /// the wait does not wait for it.
    poll: Duration,
    solver: SolverExit,
    policy: ErrorPolicy,
    /// A shown world's bound on deferring its passes, `WorldConfig::log_retention` less
    /// [`CATCH_UP_CAP`] as its build computed it, which `show_again` reads again; `None` for
    /// a world [`build_server`] built.
    shown: Option<u32>,
    /// The journal, and what a header says of this build.
    recorder: Recorder,
}

/// The driver's part of a frame whose step failed before the simulation ran: its bundles,
/// its tables and the failures its polls added.
#[derive(Default)]
struct Carry {
    loaded: BTreeMap<RegionId, RegionBundle>,
    assets: BTreeMap<RegionId, PinnedTable>,
    failures: Vec<AssetFailure>,
}

/// Which entries of a frame the driver put there, after a wait: what a [`Carry`] is
/// taken from.
struct Marks {
    loaded: BTreeSet<RegionId>,
    assets: BTreeSet<RegionId>,
    /// `failures[..carried]` came from the carry, `failures[callers..]` from the polls.
    carried: usize,
    callers: usize,
}

/// How a wait fails: with the server kept, or with it gone (an unload's records lost, or
/// the executor shut down).
enum Waited {
    Kept(Error),
    Lost(Error),
}

/// Between two polls of a wait: what a wait sleeps when the store's publications are what
/// it waits for (`README.md`, "Streaming", *Determinism*).
const POLL_INTERVAL: Duration = Duration::from_millis(1);

/// A run's failure as the runs inside this crate see it: [`ServerError`] and the tick the
/// world stood at when the run began, which `Headless` reports for a torn world.
pub(crate) struct Failed {
    pub(crate) error: Error,
    pub(crate) server: Option<Server>,
    pub(crate) tick: Tick,
}

impl From<Box<Failed>> for ServerError {
    fn from(failed: Box<Failed>) -> Self {
        let Failed { error, server, .. } = *failed;
        Self { error, server }
    }
}

/// Builds a server world from `game` and `config`, starting at `start`, over `cooked`: the
/// type table (`Game::types`), the schema table and the migrations, the solver pool and the
/// backend, every setup function, every registration function and every ordering edge in
/// the order `README.md` states ("Registration"), the input and session appliers, `config`
/// into the builder, a pacer built at `Instant::now()`, whose first tick is due at once,
/// and the streaming driver (`Streamer::new` over `executor`, `cooked` and
/// `config.stream`). A `Loaded` start puts the saved tick, counter and binds into the
/// builder (D142), so the world holds the bind of every saved entity with a predicted
/// origin before any region loads, and every saved region into the driver as its stored
/// state; it requests at `RegionUrgency::PINNED` every saved region under `Directed`, to
/// load `Simulated`, and each saved pinned region under `Anchored`, to load `Frozen`, the
/// lifecycle's `Load` requests bringing the others back as players join (`README.md`,
/// "Streaming", *A start from a save*). The first step then waits for them. Fails as the
/// builder fails (a registration or setup error carries its crate's name;
/// `log_retention` below the cap is `InvalidData`), as the solver pool fails, with
/// `InvalidData` where `config.stream.budget.entering` is zero or a `Lockstep` world has a
/// probe, and, when `start` is `Loaded` and `config.regions` is `Anchored`, with
/// `InvalidData` if a saved region is not in the atlas.
pub fn build_server(
    executor: &Executor,
    game: &Game,
    config: WorldConfig,
    start: Start,
    cooked: CookedWorld,
) -> Result<Server> {
    build_world(executor, game, config, start, cooked, false)
}

/// [`build_server`]'s path. A world that is `shown` keeps its presentation events for the
/// frame (`SimulationBuilder::keep_present_events`) and decides errors by
/// `ErrorPolicy::MILESTONE_2`; nothing else differs (`README.md`, "Determinism of a shown
/// world").
pub(crate) fn build_world(
    executor: &Executor,
    game: &Game,
    config: WorldConfig,
    start: Start,
    cooked: CookedWorld,
    shown: bool,
) -> Result<Server> {
    let (types, schemas) = assemble::registry(game)?;
    let migrations = game.migrations()?;
    let mut stored = BTreeMap::new();
    let mut wanted = Vec::new();
    let mut resumed = None;
    let fresh = matches!(start, Start::Fresh);
    if let Start::Loaded(saved) = start {
        match &config.regions {
            RegionControl::Directed => wanted.extend(saved.regions.keys().copied()),
            RegionControl::Anchored { atlas, pinned } => {
                if let Some(region) = saved.regions.keys().find(|&&r| atlas.cell(r).is_none()) {
                    return Err(Error::new(
                        ErrorKind::InvalidData,
                        format!("the saved region {} is not in the atlas", region.0),
                    ));
                }
                // A pinned region runs whenever the server does: a resume that waited for
                // the lifecycle's request would run it a tick late, and diverge from the
                // world that was never saved.
                wanted.extend(pinned.iter().copied().filter(|r| saved.regions.contains_key(r)));
            }
        }
        resumed = Some((saved.tick, saved.next_net_id, saved.binds));
        stored = saved.regions;
    }
    let mode = match config.regions {
        RegionControl::Directed => RegionMode::Simulated,
        RegionControl::Anchored { .. } => RegionMode::Frozen,
    };
    let stream = config.stream;
    if stream.budget.entering == 0 {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "a step takes in at least one region: `StreamBudget::entering` is zero",
        ));
    }
    if stream.pace == StreamPace::Lockstep && stream.probe.is_some() {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "a `Lockstep` world has a probe of host memory: what the region budget refuses by \
             it is the allocator's, and no function of the world's input",
        ));
    }
    let (mut builder, solver) = assemble::world(executor, game, &config, WorldKind::Server, types)?;
    if let Some(sessions) = game.sessions {
        builder = builder.sessions(sessions());
    }
    let resume = resumed.is_some().then(|| wanted.iter().map(|&region| (region, None)).collect());
    if let Some((tick, next_net_id, binds)) = resumed {
        builder = builder.tick(tick).next_net_id(next_net_id).binds(binds);
    }
    if shown {
        builder = builder.keep_present_events();
    }
    let simulation = builder.build()?;
    let schemas = Arc::new(schemas);
    let migrations = Arc::new(migrations);
    let origin = Origin::new(game, cooked.layout.clone(), Arc::clone(&migrations), fresh);
    let mut driver =
        Streamer::new(executor, cooked, Arc::clone(&schemas), migrations, stream, stored);
    driver.set_load_mode(mode);
    for region in wanted {
        driver.request(region, RegionUrgency::PINNED);
    }
    let core = Core {
        pacer: TickPacer::new(Instant::now(), TICK_PERIOD, CATCH_UP_CAP),
        schemas,
        time_scale: TimeScale::REAL_TIME,
        pending_scale: None,
        carried: TimeScale::REAL_TIME,
        stream: driver,
        pace: stream.pace,
        carry: Carry::default(),
        resume,
        limit: SETTLE_LIMIT,
        poll: POLL_INTERVAL,
        solver,
        policy: if shown { ErrorPolicy::MILESTONE_2 } else { ErrorPolicy::MILESTONE_1 },
        shown: shown.then(|| config.log_retention.saturating_sub(CATCH_UP_CAP)),
        recorder: Recorder::new(origin),
    };
    Ok(Server { simulation, core })
}

/// The pacer's scale for `scale`.
pub(crate) fn pacer_scale(scale: TimeScale) -> f64 {
    f64::from(scale.thousandths) / 1000.0
}

impl Server {
    /// The current tick: the last tick run, or the start tick before the first step.
    #[must_use]
    pub fn tick(&self) -> Tick {
        self.simulation.tick()
    }

    /// `Simulation::hash`: the world hash over every loaded region, what a headless run
    /// reports and a SOUR test records after every step. Fails as the hash fails, which
    /// the policy treats as a server failure: `Stop`.
    pub fn hash(&self) -> Result<u64> {
        self.simulation.hash()
    }

    /// The simulation, between runs.
    #[must_use]
    pub fn simulation(&self) -> &Simulation {
        &self.simulation
    }

    /// The simulation, between runs, for what the assembly's callers do there and nothing
    /// else: `lactose_input::player_entity` after a join, the gather state when a frame
    /// did not take it, the lifecycle's events. Everything written through
    /// `Simulation::world_mut` is an unjournaled edit (`crates/sim/README.md`).
    pub fn simulation_mut(&mut self) -> &mut Simulation {
        &mut self.simulation
    }

    /// The schema table of the world's registry, built once at [`build_server`]: what every
    /// save and every relevance message of this world is written with.
    #[must_use]
    pub fn schemas(&self) -> &Arc<SchemaTable> {
        &self.core.schemas
    }

    /// The scale the pacer paces by, kept as `README.md` ("Time scale") states:
    /// `REAL_TIME` at build; a nonzero scale from the call that set it; zero from the step
    /// that carried it, or from the call that cancelled a pending nonzero scale while the
    /// world's mirror was already zero. After any step that carried a scale, by either path
    /// and from either origin, it is that scale. So between runs, with no scale pending, it
    /// equals the world's `TimeScale` mirror; with a nonzero scale pending it is that scale,
    /// ahead of the mirror; with a zero pending it is the scale the pacer still paces by
    /// until the step that carries the zero, which under [`frame`](Self::frame) is the
    /// frame's last.
    #[must_use]
    pub fn time_scale(&self) -> TimeScale {
        self.core.time_scale
    }

    /// Decides the time scale (architecture section 11): `scale` is carried by the next
    /// step, by either path, as `TickInput::time_scale` in place of what the frame callback
    /// put there; a `scale` equal to [`time_scale`](Self::time_scale) with none pending is
    /// dropped. The pacer takes it by direction. Nonzero: the pacer paces by
    /// `thousandths / 1000` from the call and [`time_scale`](Self::time_scale) is `scale`
    /// at once, so a paused server has ticks due at its next [`frame`](Self::frame) and the
    /// first of them carries the unpause. Zero: the pacer and
    /// [`time_scale`](Self::time_scale) change only after the step that carried it, a
    /// frame whose poll owes no tick runs that one tick for it, and the step that carries
    /// it is the frame's last, so the pause reaches the world before the ticks stop and no
    /// tick runs after it. A zero set while a nonzero scale is pending and the world's
    /// mirror is already zero (an unpause taken back before any step carried it) is no
    /// pause to carry: it cancels the pending scale and puts the pacer and
    /// [`time_scale`](Self::time_scale) back to zero, and no tick runs for it. The passes
    /// still run once per frame while paused.
    pub fn set_time_scale(&mut self, scale: TimeScale) {
        let core = &mut self.core;
        if scale == core.time_scale && core.pending_scale.is_none() {
            return;
        }
        if scale.is_paused() {
            let unpausing = core.pending_scale.is_some_and(|pending| !pending.is_paused());
            if unpausing && core.carried.is_paused() {
                core.pending_scale = None;
                core.pacer.set_time_scale(0.0);
                core.time_scale = scale;
                return;
            }
            core.pending_scale = Some(scale);
        } else {
            core.pending_scale = Some(scale);
            core.pacer.set_time_scale(pacer_scale(scale));
            core.time_scale = scale;
        }
    }

    /// `TickPacer::resync(now)`: forgets the ticks owed and makes the next fall due one
    /// period after `now`. What `Headless::run` does at its start, and what a loop does
    /// before its first [`frame`](Self::frame) after steps, a save or any other gap in
    /// which it did not poll, so the gap is not caught up at the cap.
    pub fn resync(&mut self, now: Instant) {
        self.core.pacer.resync(now);
    }

    /// The baseline of the bundle that loaded `region`, while it is loaded: what a save or a
    /// relevance message diffs its export against (`Streamer::baseline`). `None` for a
    /// region that is not loaded, or was created through `Simulation::world_mut` with no
    /// bundle. A reload records the reloading bundle's.
    #[must_use]
    pub fn baseline(&self, region: RegionId) -> Option<&Arc<Baseline>> {
        self.core.stream.baseline(region)
    }

    /// The saved state of every region that is not loaded, by region (`Streamer::stored`).
    /// A region enters it from a `Start::Loaded` save, or when the records of its unload
    /// are kept; it leaves it after the step whose sync point loaded the region again.
    /// Never a loaded region. What [`save_point`](Self::save_point) includes beside the
    /// loaded regions' exports, so no saved or unloaded region is lost between saves
    /// (`README.md`, "Streaming", *Saves*).
    #[must_use]
    pub fn kept(&self) -> &BTreeMap<RegionId, StoredRegion> {
        self.core.stream.stored()
    }

    /// The streaming driver's counts and gauges (`Streamer::stats`).
    #[must_use]
    pub fn stream(&self) -> StreamStats {
        self.core.stream.stats()
    }

    /// One tick, by value, with `frame` and nothing paced: for SOUR tests and tools through
    /// `Executor::block_on` from the thread that owns the server, and what
    /// [`frame`](Self::frame) runs per due tick. Before `Simulation::step`, in this order: a
    /// pending time scale replaces `frame.time_scale`; what the driver put into the frame of
    /// a step that failed before the simulation ran goes into `frame` first; then
    /// `Streamer::poll`, once under `StreamPace::Free`, and under `StreamPace::Lockstep`
    /// (and at the first step of a world started from a save, under either pace) until the
    /// driver is `settled` or [`SETTLE_LIMIT`] has passed, the polls a millisecond apart on
    /// the executor's timer and woken early when a task of the driver's ends; then the
    /// failures the polls added to `frame.failures` are sorted behind the caller's (by
    /// asset ID, then version with none first, then the kind's code) and the refusals the
    /// polls reported by region. A `Lockstep` wait also looks for the mark of each of its
    /// two broken preconditions (`README.md`, "Streaming", *What the wait checks*).
    ///
    /// After the step, in this order: `Streamer::unloaded` for each export of a region
    /// that was loaded when the step began; `accepted` or `refused` for each bundle of the
    /// frame, by whether the sync point refused it; `unloaded` for each export of a region
    /// the step itself loaded; `cancel` and `request` for the lifecycle's requests, in
    /// their order, each `Load` at the lifecycle's urgency for its region; `urgency` for
    /// each region that waits or is loading; `widen` for each
    /// `RegionLifecycle::take_resident_assets` entry. The requests, the refusals and the
    /// load, session and asset failures are taken into the [`StepOutput`], the failures
    /// also logged at `warn`.
    ///
    /// Resolves with the server at the next tick and the output, or with [`ServerError`]:
    /// the server kept when a wait passed [`SETTLE_LIMIT`] (`ResourceExhausted`, naming
    /// each region waited for and what it waits on), when the first step of a world
    /// started from a save finds a region it waited for not entered (with the kind of that
    /// region's refusal, the lowest such region's), and when `Simulation::step` failed
    /// and handed the world back; in each of these what the driver put into the frame is
    /// kept for the next step's. Gone when an unload's records could not be made (the
    /// region's saved state is lost), when the executor shut down, and when
    /// `Simulation::step` did not hand the world back.
    pub fn step(self, executor: &Executor, frame: TickInput) -> ServerStep<'_> {
        ServerStep {
            run: Box::pin(async move {
                let (server, output, _) = self.run_step(executor, frame).await?;
                Ok((server, output))
            }),
        }
    }

    /// One frame of the timer root, by value: `pacer.poll(now)`, preceded by
    /// `pacer.resync(now)` while [`time_scale`](Self::time_scale) is zero, the budget's ticks
    /// taken as one when it owes none and a zero scale is pending; then one [`step`](Self::step)
    /// per tick with `frames(next)` as its input (`next` the tick about to run,
    /// `Tick(tick().0 + 1)`), its requests and failures appended to the output's; then
    /// `Simulation::run_passes` once, whether or not a tick ran; then `GatherState::take`
    /// into the output. `None` from `frames` ends the frame's stepping before that tick: it
    /// does not run, the ticks still due this frame are forgotten (the pacer counted them)
    /// and the passes run as usual; it is for ending a bounded run at its last tick and
    /// nothing else, since what it forgets is simulation time lost. A step that carried a
    /// zero scale, pending or the callback's own, ends the frame's stepping after it the
    /// same way, so no tick runs with the world paused. `frames` runs on the
    /// task that drives the frame, a frame-critical worker, between steps, so what it
    /// drains (a jitter buffer, a session queue) is read in tick order and never
    /// concurrently with a step; it must not block. `behind` is reported, not acted on: the
    /// overload ladder is not in this crate yet. The caller sleeps until `next_deadline`
    /// (`Executor::sleep_until`) and calls again. Resolves with the server and the output,
    /// or with [`ServerError`] as [`step`](Self::step) does; a failure of the passes after
    /// the ticks ran hands the server back with the ticks kept, as `RunError` does.
    pub fn frame<'a>(
        self,
        executor: &'a Executor,
        now: Instant,
        frames: &'a mut (dyn FnMut(Tick) -> Option<TickInput> + Send),
    ) -> ServerFrame<'a> {
        ServerFrame {
            run: Box::pin(async move { Ok(self.run_frame(executor, now, frames).await?) }),
        }
    }

    /// The save copy of every region at a sync point, by value: first the unloads' diffs
    /// that are still running, awaited by their handles, each one's records kept or, for a
    /// diff a later load superseded, dropped, and that region's release started and not
    /// awaited; no poll, and no load started or ended. Then `Simulation::save_point`, then
    /// one `WorkerClass::Background` task per exported region running
    /// `RegionRecords::from_export(&export, &baseline, &schemas)` with the region's
    /// [`baseline`](Self::baseline), joined in ascending region order, each with the table
    /// the world holds for the region, and beside them every [`kept`](Self::kept) region's
    /// state, shared. Resolves with the server and a [`SavedWorld`] at the save's tick,
    /// with the binds of every region, for [`encode_save`](Self::encode_save) or a
    /// `Start::Loaded`; or with [`ServerError`]: with the server kept for a failed export
    /// or diff, a loaded region with no recorded baseline (one created through
    /// `Simulation::world_mut`, `NotFound`) and binds two regions disagree on
    /// (`InvalidData`), and with it gone when an unload's diff failed, its region's saved
    /// state lost.
    pub fn save_point(self, executor: &Executor) -> ServerSave<'_> {
        ServerSave { run: Box::pin(async move { Ok(self.run_save(executor).await?) }) }
    }

    /// The container bytes of `saved`, between runs: `Container::check_sections` over the
    /// header and the records of every `StoredRegion::Records` on the calling thread, so a
    /// save that a check across those sections would refuse fails here, with no task
    /// spawned; then one `WorkerClass::Background` task per region running
    /// `RegionRecords::encode_section_with` with the region's table for records, and taking
    /// a `StoredRegion::Section` as it is; then `Container::assemble(&ContainerHeader::new(
    /// saved.tick, saved.next_net_id, schemas.hash()), sections)` once every task
    /// resolved, with this world's [`schemas`](Self::schemas) and the sections in ascending
    /// region order. Fails as `lactose-persist` fails; nothing is written by this call, so
    /// a failure loses nothing. The bytes go to `Io::replace` (`README.md`, "Saves and
    /// loads").
    pub fn encode_save(&self, executor: &Executor, saved: SavedWorld) -> SaveEncode {
        let header = ContainerHeader::new(saved.tick, saved.next_net_id, self.core.schemas.hash());
        let records = saved.regions.values().filter_map(|region| match region {
            StoredRegion::Records { records, .. } => Some(&**records),
            StoredRegion::Section(_) => None,
        });
        if let Err(error) = Container::check_sections(&header, records) {
            return SaveEncode::new(Box::pin(async move { Err(error) }));
        }
        let tasks: Vec<_> = saved
            .regions
            .into_values()
            .map(|region| {
                executor.spawn(WorkerClass::Background, async move {
                    match region {
                        StoredRegion::Records { records, assets } => {
                            records.encode_section_with(assets.as_ref())
                        }
                        StoredRegion::Section(section) => Ok(Arc::unwrap_or_clone(section)),
                    }
                })
            })
            .collect();
        SaveEncode::new(Box::pin(async move {
            let mut sections = Vec::with_capacity(tasks.len());
            let mut failure = None;
            // Every task is awaited, so none outlives the future that spawned it.
            for task in tasks {
                match task.await.and_then(|section| section) {
                    Ok(section) => sections.push(section),
                    Err(error) => {
                        failure.get_or_insert(error);
                    }
                }
            }
            match failure {
                Some(error) => Err(error),
                None => Container::assemble(&header, sections),
            }
        }))
    }

    /// The relevance message for `region`, between runs, for a client whose set it enters
    /// (architecture section 9.3): `World::export_region(region)`, then
    /// `RegionRecords::from_export(&export, &baseline, &schemas)?.to_relevance(stamp, mode,
    /// assets)` with the region's [`baseline`](Self::baseline), `stamp` the world's tick,
    /// `mode` the region's (`World::region_mode`) and `assets` the table the world holds for
    /// it (`World::region_assets(region).map(|pinned| pinned.table().clone())`), or `None`
    /// if none has entered, so the client builds the region over the assets the server
    /// simulates it with. On the calling thread at milestone 1, `executor` unused;
    /// milestone 4 moves the diff to a background task and shares one message between
    /// co-located clients, with this signature. Fails with `NotFound` for a region that is
    /// not loaded or whose baseline this world never recorded, and as the export and the
    /// diff fail.
    pub fn relevance(&self, executor: &Executor, region: RegionId) -> Result<RegionRelevance> {
        // Milestone 4's background diff spawns here; milestone 1 diffs on this thread.
        let _ = executor;
        let baseline = self.core.stream.baseline(region).ok_or_else(|| no_baseline(region))?;
        let world = self.simulation.world();
        let export = RegionExport { region, rows: world.export_region(region)? };
        let assets = world.region_assets(region).map(|pinned| pinned.table().clone());
        let mode = world.region_mode(region).ok_or_else(|| no_baseline(region))?;
        let records = RegionRecords::from_export(&export, baseline, &self.core.schemas)?;
        Ok(records.to_relevance(self.simulation.tick(), mode, assets))
    }

    /// Drops the world and waits for its solver threads: the simulation goes first, which
    /// drops `Physics` and its backend, which terminates the pool; then every `solver-<n>`
    /// thread's exit is waited for, so the threads are gone and not only told to go. The
    /// driver goes with the rest of the server: its drop releases every hold it has on a
    /// background task, which this waits for no more than a lost server's drop does.
    /// Dropping a `Server` without this terminates the pool and does not wait. From the
    /// thread that owns the server, never from a worker or a solver thread.
    pub fn shutdown(self) {
        let Self { simulation, core } = self;
        drop(simulation);
        core.solver.wait();
    }

    pub(crate) fn recorder(&self) -> &Recorder {
        &self.core.recorder
    }

    pub(crate) fn recorder_mut(&mut self) -> &mut Recorder {
        &mut self.core.recorder
    }

    /// A shown world's bound on deferring, or `None` for a world `build_server` built.
    pub(crate) fn shown_bound(&self) -> Option<u32> {
        self.core.shown
    }

    /// Tells the streaming driver that the scene is a new one (`Streamer::forget_epoch`).
    pub(crate) fn new_scene(&mut self) {
        self.core.stream.forget_epoch();
    }

    /// The scene's turn of a shown frame that draws (`Streamer::sync_scene`).
    pub(crate) fn sync_scene(&mut self, scene: &mut dyn RegionScene) -> Vec<StreamRefusal> {
        self.core.stream.sync_scene(scene)
    }

    /// [`step`](Self::step), with the scale the step carried and the tick of a failure.
    pub(crate) async fn run_step(
        self,
        executor: &Executor,
        mut frame: TickInput,
    ) -> core::result::Result<(Self, StepOutput, Option<TimeScale>), Box<Failed>> {
        let Self { simulation, mut core } = self;
        let tick = simulation.tick();
        let loaded_before: BTreeSet<RegionId> = simulation.world().regions().collect();
        if let Some(scale) = core.pending_scale {
            frame.time_scale = Some(scale);
        }
        let carried = frame.time_scale;
        let stepping = Tick(tick.0.wrapping_add(1));
        core.recorder.poll(executor);
        let (refusals, marks) = match core.wait(executor, &mut frame, stepping).await {
            Ok(waited) => waited,
            Err(Waited::Kept(error)) => {
                core.policy.decide(run_source(&error, true, server_source), &error);
                let server = Some(Self { simulation, core });
                return Err(Box::new(Failed { error, server, tick }));
            }
            Err(Waited::Lost(error)) => {
                core.policy.decide(run_source(&error, false, server_source), &error);
                return Err(Box::new(Failed { error, server: None, tick }));
            }
        };
        let loaded: BTreeMap<RegionId, Arc<Baseline>> = frame
            .loaded
            .iter()
            .map(|(&region, bundle)| (region, Arc::clone(&bundle.baseline)))
            .collect();
        // A step that fails before anything ran hands the driver's part of its frame back.
        let carry = Carry::of(&frame, &marks);
        let recorded = core.recorder.frame(stepping, &frame);
        let mut simulation = match simulation.step(executor, frame).await {
            Ok(simulation) => simulation,
            Err(RunError { error, simulation }) => {
                let kept = simulation.is_some();
                core.policy.decide(run_source(&error, kept, server_source), &error);
                core.carry = carry;
                let server = simulation.map(|simulation| Self { simulation, core });
                return Err(Box::new(Failed { error, server, tick }));
            }
        };
        drop(carry);
        core.recorder.stepped(executor, recorded, &simulation);
        let lifecycle = simulation.lifecycle_mut();
        let requests = lifecycle.take_requests();
        let exports = lifecycle.take_exports();
        let loads = lifecycle.take_load_failures();
        let sessions = lifecycle.take_session_failures();
        let assets = lifecycle.take_asset_failures();
        let residents = lifecycle.take_resident_assets();

        let refused: BTreeSet<RegionId> = loads.iter().map(|failure| failure.region).collect();
        let (before, after): (Vec<_>, Vec<_>) =
            exports.into_iter().partition(|export| loaded_before.contains(&export.region));
        for export in before {
            core.stream.unloaded(export);
        }
        for (region, baseline) in loaded {
            if refused.contains(&region) {
                core.stream.refused(region);
            } else {
                core.stream.accepted(region, baseline);
            }
        }
        for export in after {
            core.stream.unloaded(export);
        }
        let lifecycle = simulation.lifecycle();
        for request in &requests {
            match *request {
                RegionRequest::Load { region } => {
                    // A requested region always has an urgency (`RegionLifecycle::urgency`).
                    let urgency = lifecycle.urgency(region).unwrap_or(RegionUrgency::PINNED);
                    core.stream.request(region, urgency);
                }
                RegionRequest::Cancel { region } => core.stream.cancel(region),
                RegionRequest::Release { .. } => {}
            }
        }
        for region in core.stream.wanted() {
            if let Some(urgency) = lifecycle.urgency(region) {
                core.stream.urgency(region, urgency);
            }
        }
        for resident in residents {
            core.stream.widen(resident);
        }
        let failures = LifecycleFailures { loads, sessions, assets };
        log_failures(&failures);
        core.report_refused(&failures.loads, lifecycle);
        if let Some(scale) = carried {
            core.pending_scale = None;
            core.carried = scale;
            core.pacer.set_time_scale(pacer_scale(scale));
            core.time_scale = scale;
        }
        Ok((Self { simulation, core }, StepOutput { requests, failures, refusals }, carried))
    }

    /// [`frame`](Self::frame), with the tick of a failure: [`run_ticks`](Self::run_ticks),
    /// then [`run_gather`](Self::run_gather), back to back.
    pub(crate) async fn run_frame(
        self,
        executor: &Executor,
        now: Instant,
        frames: &mut (dyn FnMut(Tick) -> Option<TickInput> + Send),
    ) -> core::result::Result<(Self, FrameOutput), Box<Failed>> {
        let (server, ticks) = self.run_ticks(executor, now, frames).await?;
        let (server, gathered) = server.run_gather(executor).await?;
        Ok((server, ticks.output(gathered)))
    }

    /// The first half of [`frame`](Self::frame): the poll, with its resync while paused,
    /// the budget, and one step per due tick.
    pub(crate) async fn run_ticks(
        self,
        executor: &Executor,
        now: Instant,
        frames: &mut (dyn FnMut(Tick) -> Option<TickInput> + Send),
    ) -> core::result::Result<(Self, Ticks), Box<Failed>> {
        let mut server = self;
        // A paused server has no tick due, and its journal's segments go on all the same.
        server.core.recorder.poll(executor);
        if server.core.time_scale.is_paused() {
            // The pacer stopped with what it owed when the pause was carried, and a paused
            // pacer still pays out what it owes: forgetting it keeps the world paused, and
            // makes an unpause owe from the last paused frame on.
            server.core.pacer.resync(now);
        }
        let budget = server.core.pacer.poll(now);
        let pausing = server.core.pending_scale.is_some_and(TimeScale::is_paused);
        let due = if budget.ticks == 0 && pausing { 1 } else { budget.ticks };
        let mut ticks = 0;
        let mut requests = Vec::new();
        let mut failures = LifecycleFailures::default();
        let mut refusals = Vec::new();
        for _ in 0..due {
            let Some(frame) = frames(Tick(server.tick().0.wrapping_add(1))) else { break };
            let (stepped, mut output, carried) = server.run_step(executor, frame).await?;
            server = stepped;
            ticks += 1;
            requests.append(&mut output.requests);
            failures.loads.append(&mut output.failures.loads);
            failures.sessions.append(&mut output.failures.sessions);
            failures.assets.append(&mut output.failures.assets);
            refusals.append(&mut output.refusals);
            if carried.is_some_and(TimeScale::is_paused) {
                break;
            }
        }
        if budget.behind {
            debug!(target: LOG_TARGET, tick = server.tick().0, ticks, "the frame is behind");
        }
        let ticks = Ticks {
            ticks,
            behind: budget.behind,
            next_deadline: budget.next_deadline,
            requests,
            failures,
            refusals,
        };
        Ok((server, ticks))
    }

    /// The second half of [`frame`](Self::frame): `Simulation::run_passes`, then
    /// `GatherState::take`.
    pub(crate) async fn run_gather(
        self,
        executor: &Executor,
    ) -> core::result::Result<(Self, StagingFrame), Box<Failed>> {
        let Self { simulation, core } = self;
        let tick = simulation.tick();
        let mut simulation = match simulation.run_passes(executor).await {
            Ok(simulation) => simulation,
            Err(RunError { error, simulation }) => {
                let kept = simulation.is_some();
                core.policy.decide(run_source(&error, kept, server_source), &error);
                let server = simulation.map(|simulation| Self { simulation, core });
                return Err(Box::new(Failed { error, server, tick }));
            }
        };
        let gathered = gather_state(&mut simulation)
            .map_or_else(|| StagingFrame::new(tick), GatherState::take);
        Ok((Self { simulation, core }, gathered))
    }

    /// [`save_point`](Self::save_point), with the tick of a failure.
    async fn run_save(
        self,
        executor: &Executor,
    ) -> core::result::Result<(Self, SavedWorld), Box<Failed>> {
        let policy = self.core.policy;
        self.saved(executor).await.inspect_err(|failed| {
            let source = run_source(&failed.error, failed.server.is_some(), server_source);
            policy.decide(source, &failed.error);
        })
    }

    /// The save copy, which the policy hears nothing of: a save's or a journal's start,
    /// whose failures are answered apart.
    pub(crate) async fn saved(
        self,
        executor: &Executor,
    ) -> core::result::Result<(Self, SavedWorld), Box<Failed>> {
        let Self { simulation, mut core } = self;
        let tick = simulation.tick();
        if let Err(error) = core.stream.finish_diffs().await {
            return Err(Box::new(Failed { error, server: None, tick }));
        }
        let (simulation, point) = match simulation.save_point(executor).await {
            Ok(done) => done,
            Err(RunError { error, simulation }) => {
                let server = simulation.map(|simulation| Self { simulation, core });
                return Err(Box::new(Failed { error, server, tick }));
            }
        };
        let server = Self { simulation, core };
        let saved = server.diff_point(executor, point.regions).await.and_then(|mut regions| {
            for (&region, stored) in server.core.stream.stored() {
                regions.insert(region, stored.clone());
            }
            let binds = saved_binds(&regions)?;
            Ok(SavedWorld { tick: point.tick, next_net_id: point.next_net_id, regions, binds })
        });
        match saved {
            Ok(saved) => Ok((server, saved)),
            Err(error) => Err(Box::new(Failed { error, server: Some(server), tick })),
        }
    }

    /// One background diff per export against the region's baseline, joined in region
    /// order, each with the table the world holds for the region; every baseline is
    /// checked before any task is spawned.
    async fn diff_point(
        &self,
        executor: &Executor,
        exports: Vec<RegionExport>,
    ) -> Result<BTreeMap<RegionId, StoredRegion>> {
        let world = self.simulation.world();
        let mut work = Vec::with_capacity(exports.len());
        for export in exports {
            let baseline = self
                .core
                .stream
                .baseline(export.region)
                .ok_or_else(|| no_baseline(export.region))?;
            let assets = world.region_assets(export.region).map(|pinned| pinned.table().clone());
            work.push((export, Arc::clone(baseline), assets));
        }
        let tasks: Vec<_> = work
            .into_iter()
            .map(|(export, baseline, assets)| {
                let schemas = Arc::clone(&self.core.schemas);
                let region = export.region;
                let task = executor.spawn(WorkerClass::Background, async move {
                    let records = RegionRecords::from_export(&export, &baseline, &schemas)?;
                    Ok(StoredRegion::Records { records: Arc::new(records), assets })
                });
                (region, task)
            })
            .collect();
        let mut regions = BTreeMap::new();
        let mut failure = None;
        // Every task is awaited, so none outlives the run that spawned it.
        for (region, task) in tasks {
            match task.await.and_then(|saved: Result<StoredRegion>| saved) {
                Ok(saved) => {
                    regions.insert(region, saved);
                }
                Err(error) => {
                    failure.get_or_insert(error);
                }
            }
        }
        failure.map_or(Ok(regions), Err)
    }
}

impl Core {
    /// The driver's part of a step before `Simulation::step`: the carry into `frame`, then
    /// one poll, or under `Lockstep` and at the first step from a save the wait for
    /// `settled` inside [`limit`](Core::limit); then the sorts, the `Lockstep` checks and
    /// the first step's check of the regions it waited for. Returns the refusals the polls
    /// reported, by region, and which entries of `frame` the driver put there. A failure
    /// that keeps the server keeps those entries for the next step.
    async fn wait(
        &mut self,
        executor: &Executor,
        frame: &mut TickInput,
        stepping: Tick,
    ) -> core::result::Result<(Vec<StreamRefusal>, Marks), Waited> {
        let carry = std::mem::take(&mut self.carry);
        let mut marks = Marks {
            loaded: carry.loaded.keys().copied().collect(),
            assets: carry.assets.keys().copied().collect(),
            carried: carry.failures.len(),
            callers: 0,
        };
        for (region, bundle) in carry.loaded {
            frame.loaded.entry(region).or_insert(bundle);
        }
        for (region, table) in carry.assets {
            frame.assets.entry(region).or_insert(table);
        }
        let mut failures = carry.failures;
        failures.append(&mut frame.failures);
        frame.failures = failures;
        marks.callers = frame.failures.len();
        let callers_assets: BTreeSet<RegionId> = frame.assets.keys().copied().collect();

        let lockstep = self.pace == StreamPace::Lockstep;
        let waits = lockstep || self.resume.is_some();
        let before = self.stream.stats();
        let began = Instant::now();
        let mut refusals = Vec::new();
        let waited = loop {
            let waker = poll_fn(|cx| Poll::Ready(cx.waker().clone())).await;
            match self.stream.poll_with(frame, &waker, waits, Some(stepping)) {
                Ok(polled) => {
                    marks.loaded.extend(polled.entered);
                    refusals.extend(polled.refusals);
                }
                Err(error) => return Err(Waited::Lost(error)),
            }
            if !waits || self.stream.settled() {
                break Ok(());
            }
            let now = Instant::now();
            if now.duration_since(began) >= self.limit {
                break Err(Error::new(
                    ErrorKind::ResourceExhausted,
                    format!(
                        "the streaming driver did not settle within {:?}: {}",
                        self.limit,
                        self.stream.waiting_on()
                    ),
                ));
            }
            if let Err(error) = race(executor.sleep_until(now + self.poll)).await {
                return Err(Waited::Lost(error));
            }
        };
        marks.assets.extend(frame.assets.keys().filter(|region| !callers_assets.contains(region)));
        frame.failures[marks.callers..].sort_by_key(failure_order);
        refusals.sort_by_key(StreamRefusal::region);
        self.report_sections(&refusals);
        if lockstep {
            self.check(&before);
        }
        match waited.and_then(|()| self.resumed(frame, &refusals)) {
            Ok(()) => Ok((refusals, marks)),
            Err(error) => {
                self.carry = Carry::of(frame, &marks);
                Err(Waited::Kept(error))
            }
        }
    }

    /// The policy told of each of the driver's refusals that is a saved section's
    /// (`README.md`, "Saves and loads", *A section that cannot load*). Here, and not in what
    /// returns the refusals, since every driver of a server waits here, and a wait that then
    /// fails and keeps the server returns none of them. One that loses the server ends before
    /// this. `Cancelled` is the executor shutting down, which says nothing of the section.
    fn report_sections(&self, refusals: &[StreamRefusal]) {
        for refusal in refusals {
            let StreamRefusal::Load { region, kind } = *refusal else { continue };
            if kind != ErrorKind::Cancelled {
                self.report_section(region, kind, "a step of its load failed");
            }
        }
    }

    /// The same of each bundle the step's sync point refused. Under `Anchored` a region that
    /// is not requested once the step has run was refused for being wanted by nobody, or is
    /// wanted by nobody now: neither is the section's failure.
    fn report_refused(&self, refused: &[LoadFailure], lifecycle: &RegionLifecycle) {
        let directed = matches!(lifecycle.control(), RegionControl::Directed);
        for failure in refused {
            if directed || lifecycle.is_requested(failure.region) {
                self.report_section(failure.region, failure.error.kind(), failure.error.message());
            }
        }
    }

    /// `Source::Section` for `region`, where what the driver stores of it is a section from a
    /// file.
    fn report_section(&self, region: RegionId, kind: ErrorKind, why: &str) {
        if !matches!(self.stream.stored().get(&region), Some(StoredRegion::Section(_))) {
            return;
        }
        let error = Error::new(
            kind,
            format!(
                "the saved section of region {} cannot load ({why}): the region stays out and \
                 the next save carries the section as it is",
                region.0
            ),
        );
        self.policy.decide(Source::Section, &error);
    }

    /// The `Lockstep` wait's two checks (`README.md`, "Streaming", *What the wait
    /// checks*): the store's memory refusals since the driver was built, read once, and
    /// the tables the driver took that nobody asked for, each against its count before
    /// the wait.
    fn check(&mut self, before: &StreamStats) {
        self.stream.memory_refusals();
        let after = self.stream.stats();
        let memory = after.lockstep_memory_refusals > before.lockstep_memory_refusals;
        let unasked = after.lockstep_unasked_tables > before.lockstep_unasked_tables;
        if memory {
            error!(
                target: LOG_TARGET,
                refusals = after.lockstep_memory_refusals,
                "a Lockstep session's store refused a load for memory: its memory budget must \
                 refuse nothing, and the session's frames now follow the machine"
            );
        }
        if unasked {
            error!(
                target: LOG_TARGET,
                tables = after.lockstep_unasked_tables,
                "a Lockstep session's loaded region took a later table nobody asked for: the \
                 store's index moved after its first request, and the session's frames now \
                 follow the machine"
            );
        }
        debug_assert!(!memory, "a Lockstep session's store refused a load for memory");
        debug_assert!(!unasked, "a Lockstep session's store index moved after its first request");
    }

    /// The first step of a world started from a save: every region it waited for has
    /// entered, or the step fails with the kind of the lowest such region's refusal.
    fn resumed(&mut self, frame: &TickInput, refusals: &[StreamRefusal]) -> Result<()> {
        let Some(resume) = &mut self.resume else { return Ok(()) };
        for refusal in refusals {
            if let Some(kind) = resume.get_mut(&refusal.region()) {
                *kind = Some(refusal.kind());
            }
        }
        let missing = resume.iter().find(|(region, _)| !frame.loaded.contains_key(region));
        if let Some((&region, &kind)) = missing {
            return Err(Error::new(
                kind.unwrap_or(ErrorKind::NotFound),
                format!(
                    "the saved region {} did not enter the first step of a world started from \
                     a save",
                    region.0
                ),
            ));
        }
        self.resume = None;
        Ok(())
    }
}

impl Carry {
    /// The entries of `frame` that `marks` names as the driver's.
    fn of(frame: &TickInput, marks: &Marks) -> Self {
        let loaded = marks
            .loaded
            .iter()
            .filter_map(|&region| Some((region, frame.loaded.get(&region)?.clone())))
            .collect();
        let assets = marks
            .assets
            .iter()
            .filter_map(|&region| Some((region, frame.assets.get(&region)?.clone())))
            .collect();
        let mut failures = frame.failures[..marks.carried].to_vec();
        failures.extend_from_slice(&frame.failures[marks.callers..]);
        Self { loaded, assets, failures }
    }
}

/// The order a wait sorts the failures its polls added in: by asset ID, then version with
/// none first, then the kind's code.
fn failure_order(failure: &AssetFailure) -> (lactose_asset_api::AssetId, u64, u8) {
    let version = failure.version.map_or(0, AssetVersion::to_bits);
    (failure.id, version, failure.kind.to_u8())
}

/// `sleep` raced against the waker of the task that awaits it: resolves when the timer
/// fires or when anything else wakes the task, a task of the driver's that ended among
/// them, whichever is first. A wake for no reason costs one poll more.
async fn race(sleep: Sleep) -> Result<()> {
    let mut sleep = pin!(sleep);
    let mut first = true;
    poll_fn(|cx| match sleep.as_mut().poll(cx) {
        Poll::Ready(result) => Poll::Ready(result),
        Poll::Pending if first => {
            first = false;
            Poll::Pending
        }
        Poll::Pending => Poll::Ready(Ok(())),
    })
    .await
}

/// `Source::Server`, for [`run_source`].
fn server_source(kept: bool) -> Source {
    Source::Server { kept }
}

/// The error of a loaded region whose baseline this world never recorded.
fn no_baseline(region: RegionId) -> Error {
    Error::new(
        ErrorKind::NotFound,
        format!("region {} has no recorded baseline: it was not loaded through a bundle", region.0),
    )
}

/// Every refusal of a step at `warn`, with the region or player and the kind.
pub(crate) fn log_failures(failures: &LifecycleFailures) {
    for failure in &failures.loads {
        warn!(
            target: LOG_TARGET,
            tick = failure.tick.0,
            region = failure.region.0,
            kind = ?failure.error.kind(),
            error = %failure.error,
            "a region bundle was refused"
        );
    }
    for failure in &failures.sessions {
        warn!(
            target: LOG_TARGET,
            tick = failure.tick.0,
            player = ?failure.player,
            kind = ?failure.error.kind(),
            error = %failure.error,
            "a session event was refused"
        );
    }
    for failure in &failures.assets {
        warn!(
            target: LOG_TARGET,
            tick = failure.tick.0,
            failure = ?failure.failure,
            "an asset failure entered the world"
        );
    }
}

/// The lifecycle's refusals of one step, taken after it: a SOUR test, the store's driver
/// and the milestone 4 binary read them here; the step that reported them has carried on.
#[derive(Debug, Default)]
pub struct LifecycleFailures {
    /// The bundles the sync point refused (`RegionLifecycle::take_load_failures`). A bundle
    /// the driver could not build for a stored region is a `StreamRefusal` of
    /// `StepOutput::refusals` instead.
    pub loads: Vec<LoadFailure>,
    /// The session events the sync point refused (`take_session_failures`): a `Join` for
    /// a region the atlas lacks, or an event the game's applier failed.
    pub sessions: Vec<SessionFailure>,
    /// The asset failures the frame stamped (`take_asset_failures`).
    pub assets: Vec<AssetFailureEvent>,
}

impl LifecycleFailures {
    /// Whether nothing was refused.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.loads.is_empty() && self.sessions.is_empty() && self.assets.is_empty()
    }
}

/// What one step produced beside the next tick: what a step-driven run reads per tick,
/// and what each step of a frame adds to the [`FrameOutput`].
#[derive(Debug, Default)]
pub struct StepOutput {
    /// The lifecycle's requests this step, in the order issued, every one. The streaming
    /// driver answers each `Load` and `Cancel` from the store itself, in the steps after
    /// this one, so the caller sends no bundle for them; a `Release` says the region's
    /// export went to the driver, whose records of it the region's next load reads. Empty
    /// under `Directed`.
    pub requests: Vec<RegionRequest>,
    /// The lifecycle's refusals this step.
    pub failures: LifecycleFailures,
    /// What the step's polls of the streaming driver reported, by region, and for one
    /// region in the order they arose. A stored region whose caller's bundle cannot be
    /// built is one of these (`StreamRefusal::Load`), and no `LoadFailure`.
    pub refusals: Vec<StreamRefusal>,
}

/// The ticks half of a frame: [`FrameOutput`] but for the gather.
pub(crate) struct Ticks {
    pub(crate) ticks: u32,
    pub(crate) behind: bool,
    pub(crate) next_deadline: Instant,
    pub(crate) requests: Vec<RegionRequest>,
    pub(crate) failures: LifecycleFailures,
    pub(crate) refusals: Vec<StreamRefusal>,
}

impl Ticks {
    /// The frame's output, with `gathered`.
    pub(crate) fn output(self, gathered: StagingFrame) -> FrameOutput {
        let Self { ticks, behind, next_deadline, requests, failures, refusals } = self;
        FrameOutput { ticks, behind, next_deadline, gathered, requests, failures, refusals }
    }
}

/// What one frame of the timer root produced, for what runs between frames.
pub struct FrameOutput {
    /// New ticks run this frame, after the cap; one when a pending pause ran its tick.
    pub ticks: u32,
    /// The cap was hit with ticks still owed: the overload ladder's input.
    pub behind: bool,
    /// When the next tick falls due: what the caller sleeps until.
    pub next_deadline: Instant,
    /// The replication gather's frame since the last take (`GatherState::take`): the
    /// packer's. Empty on a world with no changed rows; dropped by the headless app.
    pub gathered: StagingFrame,
    /// Every step's requests this frame, in step order (`StepOutput::requests`).
    pub requests: Vec<RegionRequest>,
    /// Every step's refusals this frame, in step order (`StepOutput::failures`).
    pub failures: LifecycleFailures,
    /// Every step's streaming refusals this frame, in step order
    /// (`StepOutput::refusals`).
    pub refusals: Vec<StreamRefusal>,
}

/// How a server run fails: the error, and the server when its world survived. `Some`
/// when the run's `RunError` handed the simulation back (a failure before anything ran,
/// a `Gather` pass that no longer prepares, a save point's failed export or diff), so the
/// caller keeps its world; `None` after `Cancelled`, when the executor shut down during the
/// run and the world dropped with it, and after a step whose unload export could not be
/// diffed into the store, since that server has lost a region's saved state. Converts
/// into [`Error`], so `?` into a plain `Result` drops the server as a plain error would;
/// the policy's response is `Stop` either way.
pub struct ServerError {
    /// What failed.
    pub error: Error,
    /// The server, if its world survived the failure.
    pub server: Option<Server>,
}

impl fmt::Debug for ServerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerError")
            .field("error", &self.error)
            .field("server", &self.server.is_some())
            .finish()
    }
}

impl fmt::Display for ServerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.error, f)
    }
}

impl std::error::Error for ServerError {}

impl From<ServerError> for Error {
    fn from(failure: ServerError) -> Self {
        failure.error
    }
}

/// A run in flight, owning the server until it resolves.
type Run<'a, T> = Pin<Box<dyn Future<Output = core::result::Result<T, ServerError>> + Send + 'a>>;

/// One tick in flight: resolves to the server at the next tick and what the step produced.
/// See [`Server::step`].
#[must_use = "futures do nothing unless awaited"]
pub struct ServerStep<'a> {
    run: Run<'a, (Server, StepOutput)>,
}

impl Future for ServerStep<'_> {
    type Output = core::result::Result<(Server, StepOutput), ServerError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.run.as_mut().poll(cx)
    }
}

/// One frame in flight: resolves to the server and what the frame produced. See
/// [`Server::frame`].
#[must_use = "futures do nothing unless awaited"]
pub struct ServerFrame<'a> {
    run: Run<'a, (Server, FrameOutput)>,
}

impl Future for ServerFrame<'_> {
    type Output = core::result::Result<(Server, FrameOutput), ServerError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.run.as_mut().poll(cx)
    }
}

/// A save copy in flight: resolves to the server and every region's saved state. See
/// [`Server::save_point`].
#[must_use = "futures do nothing unless awaited"]
pub struct ServerSave<'a> {
    run: Run<'a, (Server, SavedWorld)>,
}

impl Future for ServerSave<'_> {
    type Output = core::result::Result<(Server, SavedWorld), ServerError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.run.as_mut().poll(cx)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::PoisonError;
    use std::sync::atomic::{AtomicU64, Ordering};

    use lactose_asset::{RegionBaseline, RegionBaselineLoader};
    use lactose_asset_api::{
        AssetCatalog, AssetId, AssetResidency, AssetSet, Budgets, HoldId, LoadPriority, Loader,
        PublishedAssets, Readiness, ResidencyStats, UntypedHandle, VersionTable,
    };
    use lactose_bundle::{LayoutEntry, RegionLayout};
    use lactose_io::{Io, IoConfig};
    use lactose_sim::RegionAtlas;
    use lactose_sim::journal::{JournalEnd, SessionId};

    use super::*;
    use crate::runtime::tests::SLOW_EXIT;
    use crate::{HostProbe, JournalConfig, JournalState, read_journal};

    /// A game with no crate.
    pub(crate) static EMPTY: Game =
        Game { name: "empty", crates: &[], order: None, sessions: None };

    #[test]
    fn shutdown_waits_for_every_solver_thread_to_exit() {
        SLOW_EXIT.store(true, Ordering::Relaxed);
        let executor = Executor::builder().frame_workers(3).background_workers(1).build().unwrap();
        let server = build_server(
            &executor,
            &EMPTY,
            WorldConfig::headless(),
            Start::Fresh,
            CookedWorld::empty(),
        )
        .unwrap();
        let (threads, exited) = server.core.solver.counts();
        assert_eq!(threads, 2, "three frame workers less the one reserved");
        server.shutdown();
        assert_eq!(*exited.0.lock().unwrap_or_else(PoisonError::into_inner), threads);
        executor.shutdown();
    }

    /// A store that answers nothing: every lookup and every hold of an asset stays
    /// `Pending`, as a gate that never opens. Its `holds` counts the holds not released.
    #[derive(Default)]
    struct Stalled {
        holds: std::sync::Mutex<BTreeMap<u64, AssetSet>>,
        next: AtomicU64,
    }

    impl PublishedAssets for Stalled {
        fn request(&self, _: AssetId, _: AssetVersion, _: LoadPriority) {}

        fn get(&self, _: AssetId, _: AssetVersion) -> Readiness<UntypedHandle> {
            Readiness::Pending
        }
    }

    impl AssetCatalog for Stalled {
        fn request_newest(&self, _: AssetId, _: LoadPriority) {}

        fn newest(&self, _: AssetId) -> Readiness<UntypedHandle> {
            Readiness::Pending
        }

        fn resolve(&self, _: &AssetSet) -> Readiness<VersionTable> {
            Readiness::Pending
        }

        fn generation(&self) -> u64 {
            0
        }
    }

    impl AssetResidency for Stalled {
        fn hold(&self, set: &AssetSet, _: LoadPriority) -> HoldId {
            let bits = self.next.fetch_add(1, Ordering::Relaxed) + 1;
            self.holds.lock().unwrap_or_else(PoisonError::into_inner).insert(bits, set.clone());
            HoldId::from_bits(bits).expect("numbered from one")
        }

        fn hold_table(&self, _: &VersionTable, _: LoadPriority) -> HoldId {
            unimplemented!("a server's tests hold sets alone")
        }

        fn pinned(&self, hold: HoldId) -> Option<Readiness<PinnedTable>> {
            let holds = self.holds.lock().unwrap_or_else(PoisonError::into_inner);
            holds.contains_key(&hold.to_bits()).then_some(Readiness::Pending)
        }

        fn release(&self, hold: HoldId) -> Result<()> {
            let mut holds = self.holds.lock().unwrap_or_else(PoisonError::into_inner);
            match holds.remove(&hold.to_bits()) {
                Some(_) => Ok(()),
                None => Err(Error::new(ErrorKind::NotFound, "no such hold")),
            }
        }

        fn unload(&self, _: AssetId, _: AssetVersion) {}

        fn set_budgets(&self, _: Budgets) {}

        fn stats(&self) -> ResidencyStats {
            let holds = self.holds.lock().unwrap_or_else(PoisonError::into_inner).len();
            ResidencyStats { holds: holds as u64, ..ResidencyStats::default() }
        }
    }

    /// A `Lockstep` server whose pinned region's load never ends.
    fn stalled(executor: &Executor) -> Server {
        let entry = LayoutEntry { region: 1, x: 0, y: 0, seed: 1, baseline: 0x5eed };
        let layout = RegionLayout::from_entries([entry]).unwrap();
        let version = AssetVersion::from_bits(1).unwrap();
        let layout = UntypedHandle::new(RegionLayout::ID, version, layout)
            .downcast::<RegionLayout>()
            .unwrap();
        let mut config = WorldConfig::headless();
        config.stream.pace = StreamPace::Lockstep;
        config.regions = RegionControl::Anchored {
            atlas: RegionAtlas::from_layout(&layout).unwrap(),
            pinned: BTreeSet::from([RegionId(1)]),
        };
        let cooked = CookedWorld { store: Arc::new(Stalled::default()), layout };
        build_server(executor, &EMPTY, config, Start::Fresh, cooked).unwrap()
    }

    /// The wait's bound with a short limit: a `Lockstep` server whose pinned region's load
    /// never ends fails a step with `ResourceExhausted` once the limit has passed, the
    /// server kept, and the error names the region and what it waits on. No test waits
    /// [`SETTLE_LIMIT`].
    #[test]
    fn a_wait_that_never_settles_fails_after_its_limit_and_keeps_the_server() {
        const LIMIT: Duration = Duration::from_millis(200);
        let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
        let mut server = stalled(&executor);
        server.core.limit = LIMIT;
        let mut failed = None;
        for _ in 0..3 {
            let began = Instant::now();
            match executor.block_on(server.step(&executor, TickInput::default())) {
                Ok((next, _)) => server = next,
                Err(error) => {
                    failed = Some((error, began.elapsed()));
                    break;
                }
            }
        }
        let (failed, waited) = failed.expect("a step waits for the pinned region and fails");
        assert_eq!(failed.error.kind(), ErrorKind::ResourceExhausted, "{:?}", failed.error);
        assert!(waited >= LIMIT, "{waited:?}");
        let message = failed.error.to_string();
        assert!(message.contains("region 1 waits on"), "{message}");
        let server = failed.server.expect("a wait that ran out keeps the server");
        server.shutdown();
        executor.shutdown();
    }

    /// A step that fails with the server kept records nothing: a journal holds the ticks that
    /// were, and goes on with the next.
    #[test]
    fn a_step_that_fails_before_its_tick_is_not_journaled() {
        let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
        let directory =
            std::env::temp_dir().join(format!("lactose-app-journal-{}", std::process::id()));
        let io =
            Io::start(executor.platform().as_ref(), IoConfig::new(std::num::NonZero::<u32>::MIN))
                .unwrap();
        executor.block_on(io.create_dir_all(directory.clone())).unwrap();
        let mut server = stalled(&executor);
        server.core.limit = Duration::from_millis(20);
        let config = JournalConfig { directory: directory.clone(), session: SessionId([1; 16]) };
        server = executor.block_on(server.start_journal(&executor, io.clone(), config)).unwrap();
        let (mut stepped, mut failed) = (Vec::new(), 0);
        for _ in 0..4 {
            match executor.block_on(server.step(&executor, TickInput::default())) {
                Ok((next, _)) => {
                    server = next;
                    stepped.push((server.tick(), Some(server.hash().unwrap())));
                }
                Err(error) => {
                    server = error.server.expect("a wait that ran out keeps the server");
                    failed += 1;
                }
            }
        }
        assert!(failed > 0 && !stepped.is_empty(), "{failed} failed, {stepped:?}");
        assert_eq!(server.journal(), JournalState::Writing { next: 1 });
        let (server, _) = executor.block_on(server.stop_journal(&executor)).unwrap();
        let (journal, end) = executor.block_on(read_journal(&io, &directory)).unwrap();
        std::fs::remove_dir_all(&directory).unwrap();
        assert_eq!(end, JournalEnd::Stopped);
        let recorded: Vec<_> =
            journal.frames.iter().map(|frame| (frame.tick, frame.hash)).collect();
        assert_eq!(recorded, stepped);
        server.shutdown();
        executor.shutdown();
    }

    /// A store whose holds answer `Ready` once every asset of their set is published here,
    /// and `Pending` until then. Publishing moves the generation.
    #[derive(Default)]
    pub(crate) struct Answers {
        published: std::sync::Mutex<BTreeMap<AssetId, UntypedHandle>>,
        stalled: Stalled,
        generation: AtomicU64,
    }

    impl Answers {
        pub(crate) fn publish(&self, handle: UntypedHandle) {
            let mut published = self.published.lock().unwrap_or_else(PoisonError::into_inner);
            published.insert(handle.id(), handle);
            self.generation.fetch_add(1, Ordering::Relaxed);
        }

        fn newest_of(&self, id: AssetId) -> Readiness<UntypedHandle> {
            let published = self.published.lock().unwrap_or_else(PoisonError::into_inner);
            published.get(&id).map_or(Readiness::Pending, |handle| Readiness::Ready(handle.clone()))
        }
    }

    impl PublishedAssets for Answers {
        fn request(&self, _: AssetId, _: AssetVersion, _: LoadPriority) {}

        fn get(&self, id: AssetId, version: AssetVersion) -> Readiness<UntypedHandle> {
            match self.newest_of(id) {
                Readiness::Ready(handle) if handle.version() == version => Readiness::Ready(handle),
                _ => Readiness::Pending,
            }
        }
    }

    impl AssetCatalog for Answers {
        fn request_newest(&self, _: AssetId, _: LoadPriority) {}

        fn newest(&self, id: AssetId) -> Readiness<UntypedHandle> {
            self.newest_of(id)
        }

        fn resolve(&self, _: &AssetSet) -> Readiness<VersionTable> {
            Readiness::Pending
        }

        fn generation(&self) -> u64 {
            self.generation.load(Ordering::Relaxed)
        }
    }

    impl AssetResidency for Answers {
        fn hold(&self, set: &AssetSet, priority: LoadPriority) -> HoldId {
            self.stalled.hold(set, priority)
        }

        fn hold_table(&self, table: &VersionTable, priority: LoadPriority) -> HoldId {
            self.stalled.hold_table(table, priority)
        }

        fn pinned(&self, hold: HoldId) -> Option<Readiness<PinnedTable>> {
            let holds = self.stalled.holds.lock().unwrap_or_else(PoisonError::into_inner);
            let set = holds.get(&hold.to_bits())?.clone();
            drop(holds);
            let mut handles = Vec::new();
            for id in set.iter() {
                let Readiness::Ready(handle) = self.newest_of(id) else {
                    return Some(Readiness::Pending);
                };
                handles.push(handle);
            }
            let table = handles.iter().map(|handle| (handle.id(), handle.version())).collect();
            Some(Readiness::Ready(PinnedTable::from_handles(table, handles).expect("in order")))
        }

        fn release(&self, hold: HoldId) -> Result<()> {
            self.stalled.release(hold)
        }

        fn unload(&self, _: AssetId, _: AssetVersion) {}

        fn set_budgets(&self, _: Budgets) {}

        fn stats(&self) -> ResidencyStats {
            self.stalled.stats()
        }
    }

    /// An asset of the region 2's baseline in [`two_pinned`], which the store publishes
    /// only when a test says.
    const LATE: AssetId = AssetId::from_name("server_test/late");

    /// [`LATE`]'s kind.
    struct Late;

    impl lactose_asset_api::Asset for Late {
        const KIND: lactose_asset_api::AssetKind =
            lactose_asset_api::AssetKind::from_name("server_test/late");
        const FORMAT_VERSION: u32 = 1;
    }

    /// Publishes [`LATE`] in `store`.
    fn publish_late(store: &Answers) {
        store.publish(UntypedHandle::new(LATE, AssetVersion::from_bits(1).unwrap(), Late));
    }

    /// The set of [`LATE`] alone.
    fn late() -> AssetSet {
        AssetSet::from_iter([LATE])
    }

    /// A store in which the baselines of regions 1 and 2 are published, naming `names` in
    /// that order, and the world over it.
    fn two_regions(names: [AssetSet; 2]) -> (Arc<Answers>, CookedWorld) {
        let version = AssetVersion::from_bits(1).unwrap();
        let store = Arc::new(Answers::default());
        let mut entries = Vec::new();
        for (region, names) in (1..).zip(names) {
            let baseline = Baseline::from_rows(names, [], []).unwrap();
            let (id, cooked) = RegionBaseline::cook(&baseline);
            let asset = RegionBaselineLoader.load(&cooked.bytes, &[]).unwrap();
            store.publish(UntypedHandle::new(id, version, asset));
            let baseline = baseline.content_hash();
            entries.push(LayoutEntry {
                region,
                x: i32::try_from(region).unwrap(),
                y: 0,
                seed: region,
                baseline,
            });
        }
        let layout = RegionLayout::from_entries(entries).unwrap();
        let layout = UntypedHandle::new(RegionLayout::ID, version, layout)
            .downcast::<RegionLayout>()
            .unwrap();
        let cooked = CookedWorld { store: Arc::clone(&store) as Arc<dyn AssetResidency>, layout };
        (store, cooked)
    }

    /// Whether `text`, what a server's loads wait on, says that regions 1 and 2 have each
    /// looked for its set, which is not whole.
    fn both_wait_for_their_sets(text: &str) -> bool {
        text.matches("waits on its set's hold, pending since").count() == 2
    }

    /// A `Lockstep` server whose pinned regions 1 and 2 have baselines published in its
    /// store, region 2's naming [`LATE`], which is not. Its first step, which requests the
    /// pinned regions from the lifecycle, has run.
    fn two_pinned(executor: &Executor) -> (Server, Arc<Answers>) {
        let (store, cooked) = two_regions([AssetSet::new(), late()]);
        let mut config = WorldConfig::headless();
        config.stream.pace = StreamPace::Lockstep;
        config.regions = RegionControl::Anchored {
            atlas: RegionAtlas::from_layout(&cooked.layout).unwrap(),
            pinned: BTreeSet::from([RegionId(1), RegionId(2)]),
        };
        let server = build_server(executor, &EMPTY, config, Start::Fresh, cooked).unwrap();
        let (server, _) = executor.block_on(server.step(executor, TickInput::default())).unwrap();
        (server, store)
    }

    /// *The wait's race*: the wait wakes when a task of the driver's own ends, not at its
    /// timer. Every asset of the pinned region is published before its first hold, so each
    /// step of its load (the first hold, the stage, the set's hold, the bundle) ends on a
    /// task the driver spawned inside a poll. With five seconds between the timer's polls,
    /// two steps still end long before the timer's first round; a wait that slept the timer
    /// at each step would take three rounds or more.
    #[test]
    fn a_wait_wakes_when_the_drivers_tasks_end_not_at_its_timer() {
        let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
        let version = AssetVersion::from_bits(1).unwrap();
        let store = Arc::new(Answers::default());
        let baseline = Baseline::from_rows(AssetSet::new(), [], []).unwrap();
        let (id, cooked) = RegionBaseline::cook(&baseline);
        let asset = RegionBaselineLoader.load(&cooked.bytes, &[]).unwrap();
        store.publish(UntypedHandle::new(id, version, asset));
        let entry =
            LayoutEntry { region: 1, x: 0, y: 0, seed: 1, baseline: baseline.content_hash() };
        let layout = RegionLayout::from_entries([entry]).unwrap();
        let layout = UntypedHandle::new(RegionLayout::ID, version, layout)
            .downcast::<RegionLayout>()
            .unwrap();
        let mut config = WorldConfig::headless();
        config.stream.pace = StreamPace::Lockstep;
        config.regions = RegionControl::Anchored {
            atlas: RegionAtlas::from_layout(&layout).unwrap(),
            pinned: BTreeSet::from([RegionId(1)]),
        };
        let cooked = CookedWorld { store: Arc::clone(&store) as Arc<dyn AssetResidency>, layout };
        let mut server = build_server(&executor, &EMPTY, config, Start::Fresh, cooked).unwrap();
        server.core.poll = Duration::from_secs(5);
        let began = Instant::now();
        for _ in 0..2 {
            let (next, out) =
                executor.block_on(server.step(&executor, TickInput::default())).unwrap();
            assert!(out.failures.is_empty() && out.refusals.is_empty(), "{out:?}");
            server = next;
        }
        let took = began.elapsed();
        let regions: Vec<RegionId> = server.simulation().world().regions().collect();
        assert_eq!(regions, [RegionId(1)]);
        assert!(took < Duration::from_secs(5), "the wait slept its timer: {took:?}");
        server.shutdown();
        executor.shutdown();
    }

    /// *The wait's race*, the bundle's spawn alone in its poll: region 2's set waits on
    /// `LATE`, published 200 ms into the step, which wakes no one. The timer's poll at two
    /// seconds finds it and spawns the bundle and nothing else, so only the bundle's wake
    /// ends the step before the timer's second round, at four.
    #[test]
    fn a_bundle_spawned_alone_in_its_poll_wakes_the_wait() {
        let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
        let (mut server, store) = two_pinned(&executor);
        server.core.poll = Duration::from_secs(2);
        let publisher = {
            let store = Arc::clone(&store);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                publish_late(&store);
            })
        };
        let began = Instant::now();
        let (next, out) = executor.block_on(server.step(&executor, TickInput::default())).unwrap();
        let took = began.elapsed();
        publisher.join().unwrap();
        assert!(out.failures.is_empty(), "{out:?}");
        let regions: Vec<RegionId> = next.simulation().world().regions().collect();
        assert_eq!(regions, [RegionId(1), RegionId(2)]);
        assert!(took < Duration::from_millis(3500), "the bundle waited a timer round: {took:?}");
        next.shutdown();
        executor.shutdown();
    }

    /// A wait that runs out keeps what its polls put into the frame: region 1's bundle,
    /// in the failed step's frame, is in the next step's, which loads both regions once
    /// region 2's asset is published. Dropped instead, region 1 would wait in no frame.
    #[test]
    fn a_wait_that_runs_out_carries_its_frame_into_the_next_step() {
        let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
        let (mut server, store) = two_pinned(&executor);
        server.core.limit = Duration::from_millis(200);
        let tick = server.tick();
        // On a loaded machine region 1's own load can outlast a limit this short: the wait then
        // runs out before its bundle is in, and the step is asked for again.
        let began = Instant::now();
        while server.stream().entered == 0 {
            assert!(began.elapsed() < SETTLE_LIMIT, "region 1 never entered");
            let failed = executor
                .block_on(server.step(&executor, TickInput::default()))
                .err()
                .expect("region 2 waits on an asset that is not published");
            assert_eq!(failed.error.kind(), ErrorKind::ResourceExhausted, "{:?}", failed.error);
            server = failed.server.expect("kept");
            assert_eq!(server.tick(), tick, "nothing stepped");
        }
        assert!(server.core.carry.loaded.contains_key(&RegionId(1)), "region 1's bundle");
        assert_eq!(server.stream().entered, 1);

        // Region 2's load has as long as it needs.
        server.core.limit = SETTLE_LIMIT;
        publish_late(&store);
        let (next, out) = executor.block_on(server.step(&executor, TickInput::default())).unwrap();
        server = next;
        assert!(out.failures.is_empty(), "{out:?}");
        let regions: Vec<RegionId> = server.simulation().world().regions().collect();
        assert_eq!(regions, [RegionId(1), RegionId(2)]);
        assert_eq!(server.stream().entered, 2, "region 1 was not loaded twice");
        server.shutdown();
        executor.shutdown();
    }

    /// An executor shut down inside the wait ends it with `Cancelled`: the timer the wait
    /// races is cut off. The server's pinned region never settles, so only the shutdown
    /// ends the step, long before the limit.
    #[test]
    fn an_executor_shut_down_inside_the_wait_ends_it_with_cancelled() {
        let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
        let (server, _store) = two_pinned(&executor);
        let stopper = executor.clone();
        let stop = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            stopper.shutdown();
        });
        let began = Instant::now();
        let failed = executor
            .block_on(server.step(&executor, TickInput::default()))
            .err()
            .expect("the shutdown ends the step");
        stop.join().unwrap();
        assert_eq!(failed.error.kind(), ErrorKind::Cancelled, "{:?}", failed.error);
        assert!(began.elapsed() < SETTLE_LIMIT, "ended by the shutdown, not the limit");
        assert!(failed.server.is_none(), "an executor that has shut down runs no server");
        executor.shutdown();
    }

    /// A gate a test opens: [`wait`](Gate::wait) resolves once [`open`](Gate::open) has
    /// been called.
    #[derive(Clone, Default)]
    struct Gate(Arc<std::sync::Mutex<(bool, Option<std::task::Waker>)>>);

    impl Gate {
        fn open(&self) {
            let waker = {
                let mut gate = self.0.lock().unwrap_or_else(PoisonError::into_inner);
                gate.0 = true;
                gate.1.take()
            };
            if let Some(waker) = waker {
                waker.wake();
            }
        }

        fn wait(&self) -> impl Future<Output = ()> + Send + 'static {
            let gate = self.clone();
            poll_fn(move |cx| {
                let mut state = gate.0.lock().unwrap_or_else(PoisonError::into_inner);
                if state.0 {
                    Poll::Ready(())
                } else {
                    state.1 = Some(cx.waker().clone());
                    Poll::Pending
                }
            })
        }
    }

    /// Polls `future` once on the test's thread, with a waker that does nothing.
    fn poll_once<F: Future + Unpin>(future: &mut F) -> Poll<F::Output> {
        Pin::new(future).poll(&mut Context::from_waker(std::task::Waker::noop()))
    }

    /// Waits until `condition` holds, polling it every millisecond for up to five seconds.
    fn eventually(condition: impl Fn() -> bool) {
        for _ in 0..5_000 {
            if condition() {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("the condition never held");
    }

    const ONE: RegionId = RegionId(1);

    /// An empty baseline.
    fn empty_baseline() -> Baseline {
        Baseline::from_rows(AssetSet::new(), [], []).unwrap()
    }

    /// A caller's bundle of region 1, `Simulated`, over `baseline`, with `seed`, the mark
    /// by which a test tells one region state from another.
    fn bundle(baseline: &Arc<Baseline>, seed: u64) -> RegionBundle {
        RegionBundle {
            seed,
            mode: RegionMode::Simulated,
            baseline: Arc::clone(baseline),
            overlay: None,
            resources: Vec::new(),
            transient_resources: Vec::new(),
            assets: None,
        }
    }

    /// A frame that unloads region 1 if `unload` says so, and carries `entry` for it.
    fn frame(unload: bool, entry: Option<RegionBundle>) -> TickInput {
        let mut frame = TickInput::default();
        if unload {
            frame.unloaded.insert(ONE);
        }
        if let Some(entry) = entry {
            frame.loaded.insert(ONE, entry);
        }
        frame
    }

    fn step(executor: &Executor, server: Server, frame: TickInput) -> Server {
        executor.block_on(server.step(executor, frame)).unwrap().0
    }

    /// Steps empty frames until `condition` holds of the server, for up to five seconds.
    fn step_until(
        executor: &Executor,
        mut server: Server,
        condition: fn(&Server) -> bool,
    ) -> Server {
        for _ in 0..5_000 {
            if condition(&server) {
                return server;
            }
            std::thread::sleep(Duration::from_millis(1));
            server = step(executor, server, TickInput::default());
        }
        panic!("the condition never held");
    }

    /// A `Directed` server of [`EMPTY`] over `cooked`, at `pace`.
    fn directed(
        executor: &Executor,
        pace: StreamPace,
        start: Start,
        cooked: CookedWorld,
    ) -> Server {
        let mut config = WorldConfig::headless();
        assert!(matches!(config.regions, RegionControl::Directed));
        config.stream.pace = pace;
        build_server(executor, &EMPTY, config, start, cooked).unwrap()
    }

    /// The seed of region 1's state in `stored`, which must be records.
    fn seed_of(stored: &StoredRegion) -> u64 {
        match stored {
            StoredRegion::Records { records, .. } => records.seed,
            StoredRegion::Section(_) => panic!("records, not a section"),
        }
    }

    /// The seed region 1 is loaded with.
    fn loaded_seed(server: &Server) -> Option<u64> {
        server.simulation().world().export_region(ONE).ok().map(|rows| rows.seed)
    }

    /// A store with region 1's empty baseline published if `publish` says so, the world
    /// over it, its layout naming region 1, and the baseline.
    fn region_one(publish: bool) -> (Arc<Answers>, CookedWorld, Arc<Baseline>) {
        let version = AssetVersion::from_bits(1).unwrap();
        let store = Arc::new(Answers::default());
        let baseline = empty_baseline();
        if publish {
            let (id, cooked) = RegionBaseline::cook(&baseline);
            let asset = RegionBaselineLoader.load(&cooked.bytes, &[]).unwrap();
            store.publish(UntypedHandle::new(id, version, asset));
        }
        let entry =
            LayoutEntry { region: 1, x: 0, y: 0, seed: 1, baseline: baseline.content_hash() };
        let layout = RegionLayout::from_entries([entry]).unwrap();
        let layout = UntypedHandle::new(RegionLayout::ID, version, layout)
            .downcast::<RegionLayout>()
            .unwrap();
        let cooked = CookedWorld { store: Arc::clone(&store) as Arc<dyn AssetResidency>, layout };
        (store, cooked, Arc::new(baseline))
    }

    /// The bytes of a save of region 1, loaded with seed 1 from a caller's bundle over
    /// `baseline` by a `Directed` server over `cooked`.
    fn saved_file(executor: &Executor, cooked: CookedWorld, baseline: &Arc<Baseline>) -> Vec<u8> {
        let server = directed(executor, StreamPace::Free, Start::Fresh, cooked);
        let server = step(executor, server, frame(false, Some(bundle(baseline, 1))));
        let (server, saved) = executor.block_on(server.save_point(executor)).unwrap();
        let file = executor.block_on(server.encode_save(executor, saved)).unwrap();
        server.shutdown();
        file
    }

    /// A `Directed` server at `pace` started from region 1's saved file, whose first step
    /// loaded the region through the store: the driver's hold keeps it.
    fn loaded_from_save(executor: &Executor, pace: StreamPace) -> (Server, Arc<Answers>) {
        let (store, cooked, baseline) = region_one(true);
        let file = saved_file(executor, cooked.clone(), &baseline);
        let saved = crate::save::load(&EMPTY, &file).unwrap();
        let server = directed(executor, pace, Start::Loaded(saved), cooked);
        let server = step(executor, server, TickInput::default());
        assert_eq!(loaded_seed(&server), Some(1));
        assert!(store.stats().holds >= 1, "the driver holds region 1");
        (server, store)
    }

    /// *The wait's race*, a release alone in its poll: a `Lockstep` step unloads region 1,
    /// which the driver holds. The next step's wait polls the diff, whose end spawns the
    /// release of the region's holds and nothing else, and the wait settles only when the
    /// release ends: at once with the release's wake, at the timer's first round without it.
    #[test]
    fn a_release_spawned_alone_in_its_poll_wakes_the_wait() {
        let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
        let (server, store) = loaded_from_save(&executor, StreamPace::Lockstep);
        let mut server = step(&executor, server, frame(true, None));
        assert_eq!(loaded_seed(&server), None);
        server.core.poll = Duration::from_secs(5);
        let began = Instant::now();
        let server = step(&executor, server, TickInput::default());
        let took = began.elapsed();
        assert_eq!(store.stats().holds, 0, "the release ended inside the wait");
        assert!(took < Duration::from_millis(2500), "the release waited a timer round: {took:?}");
        server.shutdown();
        executor.shutdown();
    }

    /// C17: under `Directed`, one frame unloads region 1, which the driver loaded from a
    /// save, and carries a caller's bundle for it. After the step and the diff `stored`
    /// does not hold the region, the holds the region had are released, and a save writes
    /// the region once, as the caller's bundle loaded it.
    #[test]
    fn a_directed_frame_that_unloads_a_region_and_carries_its_bundle_keeps_no_records() {
        let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
        let (server, store) = loaded_from_save(&executor, StreamPace::Free);
        let baseline = Arc::new(empty_baseline());
        let server = step(&executor, server, frame(true, Some(bundle(&baseline, 7))));
        assert_eq!(loaded_seed(&server), Some(7));
        let (server, saved) = executor.block_on(server.save_point(&executor)).unwrap();
        assert!(server.kept().is_empty(), "the diff was superseded");
        eventually(|| store.stats().holds == 0);
        assert_eq!(saved.regions.keys().copied().collect::<Vec<_>>(), [ONE]);
        assert_eq!(seed_of(&saved.regions[&ONE]), 7, "the loaded state, not the unload's");
        server.shutdown();
        executor.shutdown();
    }

    /// Region 1 loaded from a caller's bundle with seed 1 by a `Directed` server over no
    /// store at `pace`; then a frame that unloads it, whose diff is gated.
    fn unloaded_and_gated(executor: &Executor, pace: StreamPace) -> (Server, Gate, Arc<Baseline>) {
        let baseline = Arc::new(empty_baseline());
        let server = directed(executor, pace, Start::Fresh, CookedWorld::empty());
        let server = step(executor, server, frame(false, Some(bundle(&baseline, 1))));
        let mut server = step(executor, server, frame(true, None));
        let gate = Gate::default();
        server.core.stream.gate_diff(ONE, gate.wait());
        (server, gate, baseline)
    }

    /// C18 under `Lockstep`: a caller's entry for region 1 that arrives while the
    /// region's diff is gated waits for the records, and the step's wait puts the
    /// replacement built from them into the entry's own frame.
    #[test]
    fn a_callers_entry_during_a_gated_diff_loads_the_saved_state_in_its_own_lockstep_frame() {
        let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
        let (server, gate, baseline) = unloaded_and_gated(&executor, StreamPace::Lockstep);
        let tick = server.tick();
        let mut stepping = server.step(&executor, frame(false, Some(bundle(&baseline, 3))));
        assert!(poll_once(&mut stepping).is_pending(), "the wait waits for the records");
        gate.open();
        let (server, out) = executor.block_on(stepping).unwrap();
        assert!(out.failures.is_empty(), "{out:?}");
        assert_eq!(server.tick(), Tick(tick.0 + 1));
        assert_eq!(loaded_seed(&server), Some(1), "the saved state, in the entry's frame");
        assert!(server.kept().is_empty());
        server.shutdown();
        executor.shutdown();
    }

    /// C18 under `Free`: the entry waits in no frame, and the driver is not settled until
    /// a later step's frame carries the replacement.
    #[test]
    fn a_callers_entry_during_a_gated_diff_keeps_the_driver_unsettled_until_its_frame() {
        let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
        let (server, gate, baseline) = unloaded_and_gated(&executor, StreamPace::Free);
        let mut server = step(&executor, server, frame(false, Some(bundle(&baseline, 3))));
        assert_eq!(loaded_seed(&server), None, "the entry waits for the records");
        assert!(!server.core.stream.settled());
        gate.open();
        for _ in 0..5_000 {
            if loaded_seed(&server).is_some() {
                break;
            }
            assert!(!server.core.stream.settled(), "settled before the replacement entered");
            std::thread::sleep(Duration::from_millis(1));
            server = step(&executor, server, TickInput::default());
        }
        assert_eq!(loaded_seed(&server), Some(1), "the saved state");
        assert!(server.kept().is_empty());
        server.shutdown();
        executor.shutdown();
    }

    /// C24's two diffs: region 1 loaded with seed 1, then a frame that unloads it and
    /// carries a caller's bundle with seed 2, then a frame that unloads it again, under
    /// `Free`. The first diff, which the bundle superseded, and the second are gated.
    fn two_diffs(executor: &Executor) -> (Server, Gate, Gate) {
        let baseline = Arc::new(empty_baseline());
        let server = directed(executor, StreamPace::Free, Start::Fresh, CookedWorld::empty());
        let server = step(executor, server, frame(false, Some(bundle(&baseline, 1))));
        let mut server = step(executor, server, frame(true, Some(bundle(&baseline, 2))));
        let (first, second) = (Gate::default(), Gate::default());
        server.core.stream.gate_diff(ONE, first.wait());
        let mut server = step(executor, server, frame(true, None));
        server.core.stream.gate_diff(ONE, second.wait());
        assert_eq!(server.core.stream.diffs_of_region(ONE), 2);
        (server, first, second)
    }

    /// C24, the superseded diff ending first: its records are dropped, and a save made
    /// before the second ends waits for it and writes the second unload's records.
    #[test]
    fn two_diffs_of_a_region_keep_the_later_unload_when_the_superseded_one_ends_first() {
        let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
        let (server, first, second) = two_diffs(&executor);
        first.open();
        let server = step_until(&executor, server, |s| s.core.stream.diffs_of_region(ONE) == 1);
        assert!(server.kept().is_empty(), "a superseded diff's records are dropped");
        let mut save = server.save_point(&executor);
        assert!(poll_once(&mut save).is_pending(), "the save waits for the second diff");
        second.open();
        let (server, saved) = executor.block_on(save).unwrap();
        assert_eq!(seed_of(&saved.regions[&ONE]), 2, "the second unload's records");
        assert_eq!(seed_of(&server.kept()[&ONE]), 2);
        server.shutdown();
        executor.shutdown();
    }

    /// C24, the second diff ending first: its records are kept, and the superseded one,
    /// ending after them inside a save, replaces nothing.
    #[test]
    fn two_diffs_of_a_region_keep_the_later_unload_when_it_ends_first() {
        let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
        let (server, first, second) = two_diffs(&executor);
        second.open();
        let server = step_until(&executor, server, |s| s.kept().contains_key(&ONE));
        assert_eq!(seed_of(&server.kept()[&ONE]), 2);
        assert_eq!(server.core.stream.diffs_of_region(ONE), 1, "the superseded diff runs");
        let mut save = server.save_point(&executor);
        assert!(poll_once(&mut save).is_pending(), "the save waits for the superseded diff");
        first.open();
        let (server, saved) = executor.block_on(save).unwrap();
        assert_eq!(seed_of(&saved.regions[&ONE]), 2, "the second unload's records");
        assert_eq!(seed_of(&server.kept()[&ONE]), 2);
        server.shutdown();
        executor.shutdown();
    }

    /// *What a step takes in*, at a build and in the text of a wait's error. No region ever
    /// enters a world whose step takes in none, so the build refuses zero. Of two pinned
    /// regions whose bundles are ready one enters and the other waits, and what it waits on
    /// is named.
    #[test]
    fn a_step_takes_in_at_least_one_region_and_the_next_is_named_as_waiting_to_enter() {
        let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
        let config = |entering: u32| {
            let mut config = WorldConfig::headless();
            config.stream.budget.entering = entering;
            config
        };
        let none = build_server(&executor, &EMPTY, config(0), Start::Fresh, CookedWorld::empty());
        assert_eq!(none.err().expect("refused").kind(), ErrorKind::InvalidData);

        let (store, cooked) = two_regions([late(), late()]);
        let mut config = config(1);
        config.regions = RegionControl::Anchored {
            atlas: RegionAtlas::from_layout(&cooked.layout).unwrap(),
            pinned: BTreeSet::from([RegionId(1), RegionId(2)]),
        };
        let server = build_server(&executor, &EMPTY, config, Start::Fresh, cooked).unwrap();
        let regions = |server: &Server| server.simulation().world().regions().count();
        let server = step_until(&executor, server, |server| {
            both_wait_for_their_sets(&server.core.stream.waiting_on())
        });
        publish_late(&store);
        // One step finds both sets and starts both bundles; the next finds both built.
        let server = step(&executor, server, TickInput::default());
        executor.block_on(executor.spawn(WorkerClass::Background, async {})).unwrap();
        let server = step(&executor, server, TickInput::default());
        assert_eq!((regions(&server), server.stream().waiting_to_enter), (1, 1));
        assert_eq!(server.core.stream.waiting_on(), "region 2 waits on a step to enter with");
        let server = step(&executor, server, TickInput::default());
        assert_eq!((regions(&server), server.stream().waiting_to_enter), (2, 0));
        server.shutdown();
        executor.shutdown();
    }

    /// A `Lockstep` world is built only without a probe, since by the allocator's counters a
    /// region budget would refuse what no input of the world decides. A `Free` world is built
    /// with one.
    #[test]
    fn a_lockstep_world_with_a_probe_is_refused() {
        let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
        let built = |pace: StreamPace, probe: Option<HostProbe>| {
            let mut config = WorldConfig::headless().budgeted(probe);
            config.stream.pace = pace;
            build_server(&executor, &EMPTY, config, Start::Fresh, CookedWorld::empty())
        };
        let error = built(StreamPace::Lockstep, Some(|_| 0)).err().expect("refused");
        assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
        assert!(error.message().contains("Lockstep"), "{error}");
        built(StreamPace::Lockstep, None).expect("a recorded session's").shutdown();
        built(StreamPace::Free, Some(|_| 0)).expect("a binary's").shutdown();
        executor.shutdown();
    }

    /// *What a step takes in*, at a start from a save: the first step waits, so each of its
    /// polls takes in every region whose bundle is ready, and no region it waits for is ever
    /// one that waits on a step to enter with. With a bound of zero a step is one poll, and
    /// its error names what is still waited for.
    #[test]
    fn the_first_step_from_a_save_holds_no_ready_region_back() {
        let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
        let (store, cooked) = two_regions([late(), late()]);
        publish_late(&store);
        let mut config = WorldConfig::headless();
        config.regions = RegionControl::Anchored {
            atlas: RegionAtlas::from_layout(&cooked.layout).unwrap(),
            pinned: BTreeSet::from([RegionId(1), RegionId(2)]),
        };
        let server = build_server(&executor, &EMPTY, config, Start::Fresh, cooked).unwrap();
        let regions = |server: &Server| server.simulation().world().regions().count();
        let server = step_until(&executor, server, |server| {
            server.simulation().world().regions().count() == 2
        });
        let (server, saved) = executor.block_on(server.save_point(&executor)).unwrap();
        let file = executor.block_on(server.encode_save(&executor, saved)).unwrap();
        server.shutdown();

        let saved = crate::save::load(&EMPTY, &file).unwrap();
        let (store, cooked) = two_regions([late(), late()]);
        let mut config = WorldConfig::headless();
        config.stream.budget.entering = 1;
        let mut server =
            build_server(&executor, &EMPTY, config, Start::Loaded(saved), cooked).unwrap();
        server.core.limit = Duration::ZERO;
        let mut stepped = None;
        for _ in 0..5_000 {
            match executor.block_on(server.step(&executor, TickInput::default())) {
                Ok((server, _)) => {
                    stepped = Some(server);
                    break;
                }
                Err(failed) => {
                    let message = failed.error.to_string();
                    assert!(!message.contains("waits on a step to enter with"), "{message}");
                    if both_wait_for_their_sets(&message) {
                        publish_late(&store);
                    }
                    server = failed.server.expect("kept");
                }
            }
            // The poll that finds both sets starts both bundles; the next finds both built.
            executor.block_on(executor.spawn(WorkerClass::Background, async {})).unwrap();
        }
        let server = stepped.expect("the first step waits for two regions");
        assert_eq!(regions(&server), 2);
        server.shutdown();
        executor.shutdown();
    }

    /// A save made while a load is gated returns, and the file it makes holds region 1's
    /// stored section as the file the server started from held it: the two files are
    /// equal, byte for byte.
    #[test]
    fn a_save_made_while_a_load_is_gated_writes_the_stored_section_as_it_was() {
        let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
        let (_, cooked, baseline) = region_one(true);
        let file = saved_file(&executor, cooked, &baseline);
        // A store that never publishes the baseline: the load's first hold never answers.
        let (store, cooked, _) = region_one(false);
        let saved = crate::save::load(&EMPTY, &file).unwrap();
        let mut server = directed(&executor, StreamPace::Free, Start::Loaded(saved), cooked);
        server.core.limit = Duration::from_millis(100);
        let tick = server.tick();
        let failed = executor.block_on(server.step(&executor, TickInput::default())).err();
        let failed = failed.expect("the first step from a save waits for region 1");
        assert_eq!(failed.error.kind(), ErrorKind::ResourceExhausted, "{:?}", failed.error);
        let server = failed.server.expect("kept");
        assert_eq!(server.tick(), tick);
        assert_eq!(store.stats().holds, 1, "the load's hold, unanswered");

        let (server, saved) = executor.block_on(server.save_point(&executor)).unwrap();
        assert!(matches!(saved.regions[&ONE], StoredRegion::Section(_)));
        let again = executor.block_on(server.encode_save(&executor, saved)).unwrap();
        assert!(again == file, "the save's file is the file it started from");
        assert_eq!(store.stats().holds, 1, "the save neither waited for nor ended the load");
        server.shutdown();
        executor.shutdown();
    }

    /// A save made while an unload's diff is gated waits for it, holds its records, and
    /// has started the region's release: the store's holds fall with no poll between.
    #[test]
    fn a_save_made_while_a_diff_is_gated_waits_for_it_and_starts_the_release() {
        let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
        let (server, store) = loaded_from_save(&executor, StreamPace::Free);
        let held = store.stats().holds;
        let mut server = step(&executor, server, frame(true, None));
        let gate = Gate::default();
        server.core.stream.gate_diff(ONE, gate.wait());
        let mut save = server.save_point(&executor);
        assert!(poll_once(&mut save).is_pending(), "the save waits for the diff");
        assert_eq!(store.stats().holds, held, "nothing is released before the records");
        gate.open();
        let (server, saved) = executor.block_on(save).unwrap();
        assert_eq!(seed_of(&saved.regions[&ONE]), 1, "the unload's records");
        assert_eq!(seed_of(&server.kept()[&ONE]), 1);
        eventually(|| store.stats().holds == 0);
        server.shutdown();
        executor.shutdown();
    }
}
