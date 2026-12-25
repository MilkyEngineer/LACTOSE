//! The client's prediction world and the timer root's frame around it (architecture
//! sections 9.2, 9.4 and 11; `crates/predict/README.md`, "The loop `app` writes").

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use lactose_asset::RegionBaseline;
use lactose_asset_api::{AssetFailure, LoadPriority, PinnedTable, Readiness, VersionTable};
use lactose_core::{Error, ErrorKind, Result, StableKey, Tick};
use lactose_ecs::{PresentEventBatch, RegionId, RegionMode, World, WorldKind};
use lactose_input::{PlayerInput, SampleHistory};
use lactose_net_api::{RegionChange, RegionRelevance, StagedFrame, StagedInbox};
use lactose_net_host::ClockEstimate;
use lactose_net_host::message::{ClientReady, JoinAccepted, ResyncRequest};
use lactose_predict::{
    DEFAULT_DEPTH, LocalPlayer, PredictError, Predictor, Reconciled, ResyncReason,
    check_prediction_reads,
};
use lactose_sim::{RegionBundle, RegionControl, TickInput, TimeScale};
use lactose_task::{Executor, TickPacer, WorkerClass};
use tracing::debug;

use crate::assemble;
use crate::game::Game;
use crate::policy::{ErrorPolicy, LOG_TARGET, Source, run_source};
use crate::runtime::{CATCH_UP_CAP, SolverExit, TICK_PERIOD};
use crate::server::{LifecycleFailures, log_failures};
use crate::stream::CookedWorld;
use crate::world::WorldConfig;

/// A client's prediction world between runs: the predictor, its pacer, the lead it runs
/// ahead of the server by, the last clock estimate and the ticks the pacer granted since,
/// whether a clock resync is pending, the newest frame tick whose fold failed, the refusals
/// reported since the ring last restarted, the local player's recent samples and the cooked
/// content the fold builds bundles from. Built by
/// [`build_client`] on join; stepped by value from the timer root through
/// [`frame`](Self::frame); ended by [`shutdown`](Self::shutdown) with the session. The
/// replicated world (`WorldKind::Client`) is not here yet: its hook is `lactose-net`'s,
/// milestone 4 (`README.md`, "Not in this crate yet").
pub struct Client {
    predictor: Predictor,
    core: Core,
}

/// Everything of a [`Client`] but the predictor, so a run can move the predictor out and
/// put it back.
struct Core {
    pacer: TickPacer,
    /// Whether the pacer was last set to a zero scale.
    paused: bool,
    lead: u32,
    estimate: Option<Estimate>,
    pending_resync: bool,
    /// The newest staged frame tick whose fold a store lookup failed: no content resync is
    /// made again for a frame at or before it.
    content_failed: Option<Tick>,
    /// The server's mode of every region the folded frames made relevant, by its document or
    /// the last `RegionChange::Mode` after it.
    server_modes: BTreeMap<RegionId, RegionMode>,
    /// The refusals reported since the last `Predictor::resync`, by tick and region: only
    /// these can a rollback's re-simulation repeat, since the ring holds no tick from
    /// before it. Bounded by one frame's refusals, as a frame that reports one resyncs.
    reported: BTreeSet<(u32, RegionId)>,
    history: SampleHistory,
    cooked: CookedWorld,
    /// The executor the fold's requests to the store run on, from a background task.
    executor: Executor,
    solver: SolverExit,
    policy: ErrorPolicy,
}

/// The store's priority for what a fold asks of it: a region a frame made relevant is
/// wanted now.
const FOLD_PRIORITY: LoadPriority = LoadPriority(u8::MAX);

/// A fold's lookup that answered `Failed`, as the error the policy decides on.
fn lookup_failed(failure: &AssetFailure) -> Error {
    Error::new(failure.kind, format!("a store lookup of the fold failed: {failure:?}"))
}

/// The last clock estimate and the ticks the client's pacer granted since it was taken:
/// what the clock target advances from. Hidden plumbing, changeable.
struct Estimate {
    granted: u64,
    estimate: ClockEstimate,
}

/// Builds the prediction world on join, from the same `game` and `config` as a server:
/// `WorldKind::Prediction` at `Tick(accepted.tick.0 + lead)`, under `config.regions`, which
/// must be `RegionControl::Directed`, since the fold decides what the world loads and in
/// which mode (`Simulated` where the server holds the region `Simulated` and its table is
/// published, `Frozen` otherwise), with every registration and setup the server gets plus
/// `lactose_predict::register_types` and the build check
/// `lactose_predict::check_prediction_reads`, then
/// `Predictor::new(simulation, LocalPlayer { player: accepted.player, entity }, DEFAULT_DEPTH)`,
/// and a pacer built at `Instant::now()`, whose first tick is due at once. `entity` is the
/// player's own entity as the server named it: a parameter until `JoinAccepted::entity`
/// lands (proposed with D122), then read from `accepted`, a signature change to list.
/// `lead` is the ticks the world runs ahead of the server by: the spike's choice at
/// milestone 1, the clock estimate's `lead_ticks` rounded up at milestone 4. Fails with
/// `InvalidData`, before anything is built, when `config.regions` is `Anchored`; as the
/// builder, the check and `Predictor::new` fail; and as the solver pool fails.
pub fn build_client(
    executor: &Executor,
    game: &Game,
    config: WorldConfig,
    accepted: JoinAccepted,
    entity: StableKey,
    lead: u32,
    cooked: CookedWorld,
) -> Result<Client> {
    // `Builder::build` refuses an `Anchored` world that is not a `Server`; refused here, it
    // fails before the solver pool starts and says why a prediction world is `Directed`.
    if !matches!(config.regions, RegionControl::Directed) {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "a prediction world's regions are `Directed`: the fold loads what the frames name",
        ));
    }
    let types = game.types()?;
    let (builder, solver) = assemble::world(executor, game, &config, WorldKind::Prediction, types)?;
    let simulation = builder
        .tick(Tick(accepted.tick.0.wrapping_add(lead)))
        .check(check_prediction_reads)
        .build()?;
    let local = LocalPlayer { player: accepted.player, entity };
    let predictor = Predictor::new(simulation, local, DEFAULT_DEPTH)?;
    let core = Core {
        pacer: TickPacer::new(Instant::now(), TICK_PERIOD, CATCH_UP_CAP),
        paused: false,
        lead,
        estimate: None,
        pending_resync: false,
        content_failed: None,
        server_modes: BTreeMap::new(),
        reported: BTreeSet::new(),
        history: SampleHistory::new(),
        cooked,
        executor: executor.clone(),
        solver,
        policy: ErrorPolicy::MILESTONE_1,
    };
    Ok(Client { predictor, core })
}

impl Client {
    /// The prediction world's current tick.
    #[must_use]
    pub fn tick(&self) -> Tick {
        self.predictor.tick()
    }

    /// `Simulation::hash` of the prediction world: what the spike compares against the
    /// server's hash of the same tick, recorded as the server passed that tick, since the
    /// client stands [`lead`](Self::lead) ticks ahead of it.
    pub fn hash(&self) -> Result<u64> {
        self.predictor.simulation().hash()
    }

    /// Who the world predicts for.
    #[must_use]
    pub fn local(&self) -> LocalPlayer {
        self.predictor.local()
    }

    /// The ticks the world runs ahead of the server by: what [`build_client`] was given,
    /// until a [`clock`](Self::clock) estimate replaces it.
    #[must_use]
    pub fn lead(&self) -> u32 {
        self.core.lead
    }

    /// The predictor, between runs: its stats, ring and tolerance.
    #[must_use]
    pub fn predictor(&self) -> &Predictor {
        &self.predictor
    }

    /// The predictor, between runs, for `set_depth`, `set_tolerance` and `set_local`;
    /// everything else written through it is an unjournaled edit the next rollback undoes.
    pub fn predictor_mut(&mut self) -> &mut Predictor {
        &mut self.predictor
    }

    /// The local player's last eight samples by tick (`REDUNDANT_SAMPLES`), newest last:
    /// what every input packet carries (architecture section 9.2). Filled by
    /// [`frame`](Self::frame) as it steps, and read by it for a tick it predicts again.
    #[must_use]
    pub fn history(&self) -> &SampleHistory {
        &self.core.history
    }

    /// Queues a staged frame the network delivered, between runs: `StagedInbox::push` on
    /// the prediction world's inbox. `false` when the inbox refused it (a tick not after
    /// the newest queued, or a frame from before an accepted full frame), which is logged
    /// at `debug` and enters nothing.
    #[must_use]
    pub fn push(&mut self, frame: Arc<StagedFrame>) -> bool {
        let tick = frame.tick;
        let world = self.predictor.simulation_mut().world_mut();
        let accepted = world.service_mut::<StagedInbox>().is_some_and(|inbox| inbox.push(frame));
        if !accepted {
            debug!(target: LOG_TARGET, tick = tick.0, "the inbox refused a staged frame");
        }
        accepted
    }

    /// How the clock estimate reaches the timer root (architecture section 9.2), between
    /// runs: the pacer's scale becomes the world's `TimeScale` times
    /// `rate_thousandths / 1000`; `lead_ticks` rounded up becomes the lead; the estimate is
    /// kept for the clock target, with a count of the ticks the pacer grants from here on
    /// starting at zero; and `snap` marks a clock resync, which the next
    /// [`frame`](Self::frame) performs on entry and reports. The estimate is
    /// `lactose-net`'s to compute at milestone 4; the spike computes one from its round
    /// trip by hand.
    pub fn clock(&mut self, estimate: ClockEstimate) {
        let world = self.predictor.simulation().world();
        let scale = world.resource::<TimeScale>().copied().unwrap_or(TimeScale::REAL_TIME);
        let core = &mut self.core;
        // `as` saturates a float: a negative or NaN lead is zero, a huge one `u32::MAX`.
        core.lead = estimate.lead_ticks.ceil() as u32;
        core.estimate = Some(Estimate { granted: 0, estimate });
        core.pace(scale);
        if estimate.snap {
            core.pending_resync = true;
        }
    }

    /// One frame of the timer root's client half, by value, in this order and nothing
    /// else. The clock target of a resync with a hint `h` (step 8's) is the last estimate's
    /// `server_tick` advanced by the ticks this client's pacer granted since the estimate
    /// was taken (the sum of every poll's budget, which the replicated scale and the rate
    /// already shape, so the target does not overshoot the server by a pause's length or
    /// the ticks slow motion did not run, as wall time would), or `h` if that is later or
    /// there is no estimate, plus the lead; with neither an estimate nor a hint, the
    /// world's own tick.
    ///
    /// 1. A pending clock resync (a `snap`, or the kept failure of the previous frame):
    ///    `pacer.resync(now)`, then `Predictor::resync` to the clock target with no hint.
    /// 2. The first step's fold, from `StagedInbox::due(next)` for `next = tick() + 1`: the
    ///    newest due frame's `time_scale` that is `Some` goes into the input and to the
    ///    pacer now, before the poll, times the estimate's `rate_thousandths / 1000`, so a
    ///    replicated pause stops the ticks at once and an unpause makes them due; and the
    ///    region changes as `crates/net-api/README.md` states (`Irrelevant` removes any pending
    ///    `loaded`, `assets` and `modes` entry and inserts `unloaded`; `Relevant` inserts
    ///    `loaded` through `RegionRelevance::to_bundle(baseline, None, table)` with
    ///    `baseline` from `RegionBaseline::lookup` over the store and `table` the message's
    ///    table through `PinnedTable::pin`, or `None`, its `mode` set to the region's mode
    ///    here: `Simulated` where the message's `mode` is and it carries a table, `Frozen`
    ///    otherwise, since the prediction world runs its kernels and steps its bodies only
    ///    in a `Simulated` region, and neither runs over a region the server holds still nor
    ///    before its table is published; `Assets` inserts the table pinned, and the mode the
    ///    server's last one allows with a table; `Mode` inserts the mode the new one allows
    ///    with the table published so far, and is dropped for a region that is not loaded; a
    ///    `full` frame first clears what earlier due frames folded and puts every region of
    ///    `World::regions` in `unloaded`). Each lookup follows the request
    ///    that starts its load (`request_newest` of the baseline, `request` of each entry
    ///    of a table), made from a background task. A lookup that answers `Pending` leaves
    ///    the region out of the fold and is no error; one that answers `Failed` leaves it
    ///    out as a failure (`README.md`, "Streaming", *The remote client*). The client remembers the newest
    ///    frame tick whose fold failed, and resyncs once per failing frame tick: when the
    ///    newest failing due frame is newer than the remembered tick, the failure is logged
    ///    (`Source::Cooked`, `Resync`), its tick remembered, and unless step 1 resynced,
    ///    the world is resynced at its own tick with the pacer untouched: a content
    ///    resync, reported so the full frame that follows retries the region. A failing
    ///    frame folded again (one that stays queued through a pause) is left out again and
    ///    resyncs nothing.
    /// 3. `pacer.poll(now)`, preceded by `pacer.resync(now)` while the pacer is paced at
    ///    zero, its budget's ticks added to the estimate's granted count.
    /// 4. One `Predictor::step` per due tick, each with the fold of the frames due at its
    ///    tick, which are the frames its hook pops: step 2's in the first, and in each one
    ///    after it a fold made as step 2's, just before the step. A scale a later step's
    ///    fold reads enters that step and the pacer, from this frame's `next_deadline` on;
    ///    the ticks already granted run, past a pause too. A later step's fold that fails
    ///    is logged and remembered as step 2's is, and its content resync is step 8's: one
    ///    made between two steps would drop the frames popped before it, which step 5 has
    ///    yet to reconcile. The local player's sample for `next` is the history's if it
    ///    holds one (a tick predicted before a backward resync is predicted again with the
    ///    sample the server was sent), else `sample(next)`, inserted; `sample` runs on the
    ///    task that drives the frame and must not block.
    /// 5. `Predictor::reconcile`, its wall time measured around the await; then the
    ///    prediction world's lifecycle failures taken (`take_load_failures`,
    ///    `take_session_failures`, `take_asset_failures`) and logged at `warn` as the
    ///    server's are, but for a refusal whose tick and region were reported since the
    ///    last `Predictor::resync`: a rollback's re-simulation repeating it.
    /// 6. `Predictor::passes`.
    /// 7. `take_present_events`.
    /// 8. If `Reconciled::resync` is `Some`: `pacer.resync(now)`, then `Predictor::resync`
    ///    to the clock target, with the hint the newest tick the inbox accepted
    ///    (`StagedInbox::accepted_tick`, never before the reason's frame, which it
    ///    accepted), or `Behind`'s `server` or `TooOld`'s `frame` while it accepted none,
    ///    so one resync lands at or beyond every frame the inbox holds. Otherwise, if step
    ///    5 reported a refused bundle or took an asset failure, or a fold of step 4 failed
    ///    for a frame newer than the remembered one, and no step resynced this frame, the
    ///    world is resynced at its own tick with the pacer untouched: a content resync, as
    ///    step 2's.
    /// 9. If the budget was `behind`: `pacer.resync(now)`.
    ///
    /// Resolves with the client and a [`ClientOutput`], or with [`ClientError`]: the client
    /// kept when the predictor came back, with the lifecycle's failures taken as in step 5
    /// and a clock resync marked for the next frame's step 1 (the policy's response is
    /// `Resync`); gone after `Cancelled`.
    pub fn frame<'a>(
        self,
        executor: &'a Executor,
        now: Instant,
        sample: &'a mut (dyn FnMut(Tick) -> PlayerInput + Send),
    ) -> ClientFrame<'a> {
        ClientFrame {
            run: Box::pin(
                async move { self.run_frame(executor, now, sample).await.map_err(|e| *e) },
            ),
        }
    }

    /// Drops the world and waits for its solver threads: the predictor goes first, which
    /// drops the prediction world, `Physics` and its backend, which terminates the pool;
    /// then every `solver-<n>` thread's exit is waited for. Dropping a `Client` without
    /// this terminates the pool and does not wait. From the thread that owns the client,
    /// never from a worker or a solver thread.
    pub fn shutdown(self) {
        let Self { predictor, core } = self;
        drop(predictor);
        core.solver.wait();
    }

    /// [`frame`](Self::frame).
    async fn run_frame(
        self,
        executor: &Executor,
        now: Instant,
        sample: &mut (dyn FnMut(Tick) -> PlayerInput + Send),
    ) -> core::result::Result<(Self, ClientOutput), Box<ClientError>> {
        let Self { mut predictor, mut core } = self;
        let mut resync = None;

        // 1. A pending clock resync.
        if core.pending_resync {
            core.pacer.resync(now);
            let target = core.target(None, predictor.tick());
            if let Err(error) = predictor.resync(target) {
                return Err(core.kept(error, predictor));
            }
            core.pending_resync = false;
            core.reported.clear();
            resync = Some(target);
        }

        // 2. The first step's fold, before the poll, which its scale paces.
        let first = core.fold(&predictor);
        if core.newly_failed(first.failed) && resync.is_none() {
            let own = predictor.tick();
            if let Err(error) = predictor.resync(own) {
                return Err(core.kept(error, predictor));
            }
            core.reported.clear();
            resync = Some(own);
        }

        // 3. The poll. A paused pacer still pays out what it owed when it stopped (a new
        // pacer owes its first tick): forgetting it keeps the world paused from the fold on.
        if core.paused {
            core.pacer.resync(now);
        }
        let mut budget = core.pacer.poll(now);
        if let Some(estimate) = &mut core.estimate {
            estimate.granted += u64::from(budget.ticks);
        }

        // 4. The steps, each with the fold of the frames its own hook pops. The step before
        // popped every frame due by then, so no frame is folded into two steps.
        let local = predictor.local().player;
        let mut first = Some(first.frame);
        let mut fold_failed = false;
        for _ in 0..budget.ticks {
            let next = Tick(predictor.tick().0.wrapping_add(1));
            let player = match core.history.get(next) {
                Some(input) => *input,
                None => {
                    let input = sample(next);
                    core.history.insert(next, input);
                    input
                }
            };
            let mut frame = match first.take() {
                Some(frame) => frame,
                None => {
                    let later = core.fold(&predictor);
                    // Its resync waits for step 8: one here would drop what the steps
                    // before it popped, which step 5 has yet to reconcile.
                    fold_failed |= core.newly_failed(later.failed);
                    if later.frame.time_scale.is_some() && !budget.behind {
                        // The poll above left less than a tick owed at `now`, so this one
                        // grants none: it reads the deadline at the new scale.
                        budget.next_deadline = core.pacer.poll(now).next_deadline;
                    }
                    later.frame
                }
            };
            frame.inputs.insert(local, player.to_player_sample(next));
            predictor = match predictor.step(executor, frame).await {
                Ok(predictor) => predictor,
                Err(failure) => return Err(core.failed(failure)),
            };
        }

        // 5. The reconciliation, timed.
        let started = Instant::now();
        let (mut predictor, reconciled) = match predictor.reconcile(executor).await {
            Ok(done) => done,
            Err(failure) => return Err(core.failed(failure)),
        };
        let rollback = if reconciled.resimulated == 0 { Duration::ZERO } else { started.elapsed() };
        let refused = core.refusals(&mut predictor);

        // 6. The passes.
        let mut predictor = match predictor.passes(executor).await {
            Ok(predictor) => predictor,
            Err(failure) => return Err(core.failed(failure)),
        };

        // 7. The presentation events.
        let events = predictor.simulation_mut().world_mut().take_present_events();

        // 8. A resync the reconciliation asked for, or the content resync a refused bundle
        // or a later step's failed fold asks for.
        if let Some(reason) = reconciled.resync {
            core.pacer.resync(now);
            let hint = match reason {
                ResyncReason::Behind { server, .. } => server,
                ResyncReason::TooOld { frame, .. } => frame,
            };
            // The newest frame the inbox accepted, not the reason's: landing before a
            // frame already queued would resync again at the next frame. The reason's frame
            // was accepted, so it is never later.
            let accepted = predictor
                .simulation()
                .world()
                .service::<StagedInbox>()
                .and_then(StagedInbox::accepted_tick);
            let target = core.target(Some(accepted.unwrap_or(hint)), predictor.tick());
            if let Err(error) = predictor.resync(target) {
                return Err(core.kept(error, predictor));
            }
            core.reported.clear();
            resync = Some(target);
        } else if (refused || fold_failed) && resync.is_none() {
            let own = predictor.tick();
            if let Err(error) = predictor.resync(own) {
                return Err(core.kept(error, predictor));
            }
            core.reported.clear();
            resync = Some(own);
        }

        // 9. A frame behind.
        if budget.behind {
            debug!(target: LOG_TARGET, tick = predictor.tick().0, "the client frame is behind");
            core.pacer.resync(now);
        }

        let output = ClientOutput {
            ticks: budget.ticks,
            behind: budget.behind,
            next_deadline: budget.next_deadline,
            reconciled,
            rollback,
            resync,
            events,
            // The three below are lane `client-worlds`' to fill (D201): a client of one
            // world holds no frame, acknowledges no region and names no reason.
            request: None,
            ready: Vec::new(),
            held: None,
        };
        Ok((Self { predictor, core }, output))
    }
}

/// The prediction world's mode of a region the server holds in `server`: `Simulated` only
/// where the server simulates it and its table is `published` (architecture section 14: a
/// region enters `Simulated` only once its set is published), `Frozen` otherwise.
fn mode_here(server: RegionMode, published: bool) -> RegionMode {
    if server == RegionMode::Simulated && published {
        RegionMode::Simulated
    } else {
        RegionMode::Frozen
    }
}

/// Whether `region` has its table published once the sync point has applied `frame` to
/// `world`, or `None` if it will not be loaded.
fn table_published(world: &World, frame: &TickInput, region: RegionId) -> Option<bool> {
    let assets = frame.assets.contains_key(&region);
    if let Some(bundle) = frame.loaded.get(&region) {
        return Some(assets || bundle.assets.is_some());
    }
    let stays = !frame.unloaded.contains(&region) && world.region_mode(region).is_some();
    stays.then(|| assets || world.region_assets(region).is_some())
}

/// What the fold before a step produced: the step's input, and the newest failing frame's
/// tick with its error.
struct Fold {
    frame: TickInput,
    failed: Option<(Tick, Error)>,
}

impl Core {
    /// The pacer at the world's `scale` times the estimate's rate.
    fn pace(&mut self, scale: TimeScale) {
        let rate =
            self.estimate.as_ref().map_or(1000, |estimate| estimate.estimate.rate_thousandths);
        let paced = f64::from(scale.thousandths) / 1000.0 * f64::from(rate) / 1000.0;
        self.pacer.set_time_scale(paced);
        self.paused = scale.is_paused() || rate == 0;
    }

    /// The clock target with `hint`; `own` with neither an estimate nor a hint.
    fn target(&self, hint: Option<Tick>, own: Tick) -> Tick {
        let advanced = self.estimate.as_ref().map(|estimate| {
            let granted = u32::try_from(estimate.granted).unwrap_or(u32::MAX);
            estimate.estimate.server_tick.0.saturating_add(granted)
        });
        let base = match (advanced, hint) {
            (Some(advanced), Some(hint)) => advanced.max(hint.0),
            (Some(advanced), None) => advanced,
            (None, Some(hint)) => hint.0,
            (None, None) => return own,
        };
        Tick(base.saturating_add(self.lead))
    }

    /// The fold before each step (steps 2 and 4 of the frame): the frames due at the tick
    /// the next step runs folded into its input, and the scale into the pacer.
    fn fold(&mut self, predictor: &Predictor) -> Fold {
        let world = predictor.simulation().world();
        let next = Tick(predictor.tick().0.wrapping_add(1));
        let due: Vec<Arc<StagedFrame>> = world
            .service::<StagedInbox>()
            .map(|inbox| inbox.due(next).cloned().collect())
            .unwrap_or_default();
        let mut frame = TickInput::default();
        let mut failed = None;
        // The regions a table or a mode was folded for, whose modes the last of both decide.
        let mut moded = BTreeSet::new();
        for staged in &due {
            if let Some(scale) = staged.time_scale {
                frame.time_scale = Some(scale);
            }
            if staged.full {
                self.server_modes.clear();
                frame.loaded.clear();
                frame.assets.clear();
                moded.clear();
                frame.unloaded.extend(world.regions());
            }
            for (&region, change) in &staged.regions {
                match change {
                    RegionChange::Irrelevant => {
                        self.server_modes.remove(&region);
                        frame.loaded.remove(&region);
                        frame.assets.remove(&region);
                        moded.remove(&region);
                        frame.unloaded.insert(region);
                    }
                    RegionChange::Relevant(relevance) => {
                        self.server_modes.insert(region, relevance.mode);
                        match self.relevant(relevance) {
                            Ok(Some(bundle)) => {
                                frame.loaded.insert(region, bundle);
                            }
                            Ok(None) => {}
                            Err(error) => failed = Some((staged.tick, error)),
                        }
                    }
                    RegionChange::Assets(table) => match self.pin(table) {
                        Ok(Some(pinned)) => {
                            frame.assets.insert(region, pinned);
                            moded.insert(region);
                        }
                        Ok(None) => {}
                        Err(error) => failed = Some((staged.tick, error)),
                    },
                    &RegionChange::Mode(server) => {
                        // Of a region that will not be loaded it is dropped: a later
                        // document states its own.
                        if table_published(world, &frame, region).is_some() {
                            self.server_modes.insert(region, server);
                            moded.insert(region);
                        }
                    }
                }
            }
        }
        for region in moded {
            let server = self.server_modes.get(&region).copied().unwrap_or(RegionMode::Frozen);
            let published = table_published(world, &frame, region).unwrap_or(false);
            frame.modes.insert(region, mode_here(server, published));
        }
        if let Some(scale) = frame.time_scale {
            self.pace(scale);
        }
        Fold { frame, failed }
    }

    /// Whether `failed`, a fold's, is of a frame newer than the remembered one: it is then
    /// logged and remembered, and asks for a content resync.
    fn newly_failed(&mut self, failed: Option<(Tick, Error)>) -> bool {
        let Some((tick, error)) = failed else { return false };
        if self.content_failed.is_some_and(|remembered| tick.0 <= remembered.0) {
            return false;
        }
        self.policy.decide(Source::Cooked, &error);
        self.content_failed = Some(tick);
        true
    }

    /// A `Relevant` region's bundle over the cooked baseline and its table pinned, in the
    /// mode [`mode_here`] gives with the message's own mode and table. `to_bundle` gives the
    /// replicated world's mode; the prediction world runs its kernels and steps its bodies
    /// only in a `Simulated` region.
    /// `None` while the store has yet to publish the baseline or the table.
    fn relevant(&self, relevance: &RegionRelevance) -> Result<Option<RegionBundle>> {
        let hash = relevance.baseline_hash;
        let store = Arc::clone(&self.cooked.store);
        self.executor
            .spawn(WorkerClass::Background, async move {
                store.request_newest(RegionBaseline::id(hash), FOLD_PRIORITY);
            })
            .detach();
        let baseline = match RegionBaseline::lookup(&*self.cooked.store, hash) {
            Readiness::Ready(baseline) => baseline,
            Readiness::Pending => return Ok(None),
            Readiness::Failed(failure) => return Err(lookup_failed(&failure)),
        };
        let table = match relevance.assets.as_ref().map(|table| self.pin(table)).transpose()? {
            Some(None) => return Ok(None),
            Some(Some(table)) => Some(table),
            None => None,
        };
        let mut bundle = relevance.to_bundle(baseline, None, table)?;
        bundle.mode = mode_here(relevance.mode, bundle.assets.is_some());
        Ok(Some(bundle))
    }

    /// `table` pinned from the store, after a request of each of its entries made from a
    /// background task; `None` while the store has yet to publish one.
    fn pin(&self, table: &VersionTable) -> Result<Option<PinnedTable>> {
        let store = Arc::clone(&self.cooked.store);
        let entries: Vec<_> = table.iter().collect();
        self.executor
            .spawn(WorkerClass::Background, async move {
                for (id, version) in entries {
                    store.request(id, version, FOLD_PRIORITY);
                }
            })
            .detach();
        match PinnedTable::pin(&*self.cooked.store, table) {
            Readiness::Ready(pinned) => Ok(Some(pinned)),
            Readiness::Pending => Ok(None),
            Readiness::Failed(failure) => Err(lookup_failed(&failure)),
        }
    }

    /// Takes the prediction world's lifecycle failures and logs them at `warn` as the
    /// server's are, every asset failure and every refused bundle not reported before;
    /// returns whether a bundle was refused or an asset failure entered (architecture
    /// section 14: a client-side asset failure requests a resync). A rollback's
    /// re-simulation passes the bundles of the ticks it runs again and the sync point may
    /// refuse them again, or refuse one its first application loaded: a refusal is a
    /// repeat only if its tick and region were reported since the ring last restarted.
    fn refusals(&mut self, predictor: &mut Predictor) -> bool {
        let lifecycle = predictor.simulation_mut().lifecycle_mut();
        let mut loads = lifecycle.take_load_failures();
        // Empty while the fold carries no session event; taken so nothing is left behind.
        let sessions = lifecycle.take_session_failures();
        // Empty while the fold sets no `TickInput::failures`; a re-simulation strips them.
        let assets = lifecycle.take_asset_failures();
        loads.retain(|failure| self.reported.insert((failure.tick.0, failure.region)));
        let refused = !loads.is_empty() || !assets.is_empty();
        log_failures(&LifecycleFailures { loads, sessions, assets });
        refused
    }

    /// A kept failure: the client back with a clock resync marked, after the policy saw it,
    /// and the lifecycle's failures taken, since the run may have stepped.
    fn kept(mut self, error: Error, mut predictor: Predictor) -> Box<ClientError> {
        self.refusals(&mut predictor);
        self.policy.decide(Source::Prediction { kept: true }, &error);
        self.pending_resync = true;
        Box::new(ClientError { error, client: Some(Client { predictor, core: self }) })
    }

    /// A run's failure: kept as [`kept`](Self::kept) when the predictor came back, gone
    /// otherwise.
    fn failed(self, failure: PredictError) -> Box<ClientError> {
        let PredictError { error, predictor } = failure;
        match predictor {
            Some(predictor) => self.kept(error, predictor),
            None => {
                self.policy.decide(run_source(&error, false, prediction_source), &error);
                Box::new(ClientError { error, client: None })
            }
        }
    }
}

/// `Source::Prediction`, for [`run_source`].
fn prediction_source(kept: bool) -> Source {
    Source::Prediction { kept }
}

/// What one client frame produced.
pub struct ClientOutput {
    /// New ticks predicted this frame, after the cap.
    pub ticks: u32,
    /// The cap was hit with ticks still owed: the pacer resynced its clock at once
    /// (architecture section 11), and the inputs for the skipped ticks are resent through
    /// the history.
    pub behind: bool,
    /// When the next tick falls due: what the caller sleeps until.
    pub next_deadline: Instant,
    /// What `Predictor::reconcile` did: the corrections, the re-simulated tick count and
    /// whether a resync was due. What the spike records.
    pub reconciled: Reconciled,
    /// The wall time `reconcile` took: divided by `reconciled.resimulated` for the rollback
    /// cost per tick the spike records (architecture section 22).
    pub rollback: Duration,
    /// `Some(tick)` if the world was resynced this frame, by step 1, 2 or 8 of
    /// [`Client::frame`] (a clock resync, a fold that failed, a reconciliation behind or too
    /// old, or a refused bundle or asset failure), and now stands at `tick`: the caller
    /// requests a full frame from the server (`ResyncRequest`; reason `BehindCatchUp` at
    /// milestone 1, since the output does not say which step it was, "Not in this crate
    /// yet").
    pub resync: Option<Tick>,
    /// The presentation events delivered this frame and the cancellations, taken after the
    /// passes: presentation's at milestone 2, dropped by the spike.
    pub events: PresentEventBatch,
    /// The request for a full frame this frame owes the server, with its reason, for the
    /// caller to hand to `ClientSession::resync` as it is: at most one a frame, whenever
    /// `resync` is `Some`, a refusal that puts its region out included, and also where a
    /// row of a region's table asks with the worlds left as they stand (`README.md`,
    /// "The session", *The request*). The caller sends each one and keeps no state: the
    /// network half drops a request a frame on its way answers, and the server spaces a
    /// second one. **Not built:** `None` in every frame until lane `client-worlds`, and
    /// the caller sends `BehindCatchUp` for `resync` meanwhile.
    pub request: Option<ResyncRequest>,
    /// The regions that came to be loaded in both worlds this frame, in region order,
    /// each with the stamp of the document it was loaded from: the caller hands each to
    /// `ClientSession::ready`. **Not built:** empty until lane `client-worlds`.
    pub ready: Vec<ClientReady>,
    /// The tick of the full frame the hold keeps out of both worlds at the end of this
    /// frame, or `None` when it keeps none (`README.md`, "The session", *The hold*).
    /// **Not built:** `None` until lane `client-worlds`.
    pub held: Option<Tick>,
}

/// How a client run fails: the error, and the client when its world survived. `Some` when
/// `PredictError` handed the predictor back, so the caller keeps its world and the next
/// frame resyncs it; `None` after `Cancelled`. Converts into [`Error`].
pub struct ClientError {
    /// What failed.
    pub error: Error,
    /// The client, if its world survived the failure.
    pub client: Option<Client>,
}

impl fmt::Debug for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientError")
            .field("error", &self.error)
            .field("client", &self.client.is_some())
            .finish()
    }
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.error, f)
    }
}

impl std::error::Error for ClientError {}

impl From<ClientError> for Error {
    fn from(failure: ClientError) -> Self {
        failure.error
    }
}

/// A run in flight, owning the client until it resolves.
type Run<'a, T> = Pin<Box<dyn Future<Output = core::result::Result<T, ClientError>> + Send + 'a>>;

/// One client frame in flight: resolves to the client and what the frame produced. See
/// [`Client::frame`].
#[must_use = "futures do nothing unless awaited"]
pub struct ClientFrame<'a> {
    run: Run<'a, (Client, ClientOutput)>,
}

impl Future for ClientFrame<'_> {
    type Output = core::result::Result<(Client, ClientOutput), ClientError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.run.as_mut().poll(cx)
    }
}

#[cfg(test)]
mod tests {
    use lactose_asset_api::{AssetFailure, AssetId};
    use lactose_core::{NetId, PlayerId};

    use super::*;
    use crate::server::tests::EMPTY;

    /// Architecture section 14: an asset failure that enters the prediction world makes the
    /// client request a resync. The fold sets no `TickInput::failures` today, so the
    /// failure is stepped in by hand.
    #[test]
    fn an_asset_failure_resyncs_the_content() {
        let executor = Executor::builder().frame_workers(2).background_workers(1).build().unwrap();
        let entity = StableKey::Net(NetId::runtime(core::num::NonZeroU64::MIN).unwrap());
        let accepted = JoinAccepted { player: PlayerId(1), tick: Tick(0), entity };
        let config = WorldConfig::headless();
        let client =
            build_client(&executor, &EMPTY, config, accepted, entity, 2, CookedWorld::empty())
                .unwrap();
        let Client { predictor, core } = client;
        let mut input = TickInput::default();
        let failure = AssetFailure {
            id: AssetId::from_name("missing"),
            version: None,
            kind: ErrorKind::NotFound,
        };
        input.failures.push(failure);
        let next = Tick(predictor.tick().0 + 1);
        input.inputs.insert(PlayerId(1), PlayerInput::default().to_player_sample(next));
        let predictor = executor.block_on(predictor.step(&executor, input)).unwrap();
        let client = Client { predictor, core };

        let now = Instant::now();
        let mut sample = |_| PlayerInput::default();
        let (client, out) = executor.block_on(client.frame(&executor, now, &mut sample)).unwrap();
        assert_eq!(out.resync, Some(client.tick()), "the failure resyncs the content");
        let (client, out) = executor.block_on(client.frame(&executor, now, &mut sample)).unwrap();
        assert_eq!(out.resync, None, "a failure is taken once");
        client.shutdown();
        executor.shutdown();
    }
}
