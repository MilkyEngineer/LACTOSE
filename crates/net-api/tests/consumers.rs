//! Consumer sketches: what `app`, the milestone 1 spike, `lactose-net` and
//! `lactose-predict` write on the simulation side, written against the facade before the
//! bodies existed and run here against them (section 6). They pin the surface the README
//! promises: a change that breaks one is a signature change to list.

#![forbid(unsafe_code)]
#![allow(dead_code, unused_variables, missing_docs)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};

use lactose_asset_api::{PinnedTable, VersionTable};
use lactose_bundle::{Baseline, ComponentData, Overlay};
use lactose_core::{ComponentKey, Error, ErrorKind, PlayerId, Result, StableKey, Tick};
use lactose_ecs::{RegionId, RegionMode, World, WorldKind};
use lactose_net_api::{
    RegionChange, RegionRelevance, RemoteSlot, ReplicatedHook, StagedFrame, StagedInbox,
    StagedSpawn, StagingFrame, UnappliedReason, gather_state,
};
use lactose_reflect::{Reflect, component, decode};
use lactose_sim::{RegionExport, Simulation, SimulationBuilder, StagedState, TickInput, TypeTable};

// ---- 1. Two replicated components of a game crate, and `app`'s build for every kind ----

#[component(key = "sketch::position", persistent, replicated)]
pub struct Position {
    #[field(id = 1)]
    pub x: i32,
    #[field(id = 2)]
    pub y: i32,
    #[field(id = 3)]
    pub z: i32,
}

#[component(key = "sketch::health", persistent, replicated)]
pub struct Health(#[field(id = 1)] pub i32);

fn register_types(types: &mut TypeTable) -> Result<()> {
    types.register::<Position>()?;
    types.register::<Health>()?;
    lactose_net_api::register_types(types)
}

/// `app`: the same three calls for the server, the client and the prediction world; the
/// client worlds start at the server's tick from the join acceptance and get their
/// `StagedState` hook, the server gets the gather.
fn app_build(
    kind: WorldKind,
    start: Tick,
    hook: Option<Box<dyn StagedState>>,
) -> Result<Simulation> {
    let mut types = TypeTable::new();
    register_types(&mut types)?;
    let mut builder = SimulationBuilder::new(kind, types)
        .tick(start)
        .setup(lactose_net_api::setup)
        .systems(lactose_net_api::register_systems);
    if let Some(hook) = hook {
        builder = builder.staged_state(hook);
    }
    builder.build()
}

// ---- 2. The client's hook: a staged frame into the replicated world ----

/// `app`'s replicated-world hook: the crate's, with its reports logged. The sketch has no
/// logger.
fn client_hook() -> Box<dyn StagedState> {
    Box::new(ReplicatedHook::new(|unapplied| match &unapplied.reason {
        UnappliedReason::LeftOut(region) => {
            let _debug = (unapplied.entry, unapplied.key, region);
        }
        reason => {
            let _warn = (unapplied.tick, unapplied.entry, unapplied.key, reason);
        }
    }))
}

/// One frame entry that failed: logged and skipped, never the hook's error, since the
/// frame is already popped and the rest of it applies. The sketch has no logger.
fn skip(what: &str, key: StableKey, error: &Error) {
    let _logged = (what, key, error.to_string());
}

/// One removal, typed by hand as the sketch is (`World::remove_erased` in milestone 4);
/// absent is fine.
fn apply_removed(world: &mut World, key: StableKey, component: ComponentKey) -> Result<()> {
    if component == Position::KEY {
        world.remove::<Position>(key)?;
    } else if component == Health::KEY {
        world.remove::<Health>(key)?;
    }
    Ok(())
}

// ---- 3. `lactose-predict`'s hook: the same frames into the prediction world ----

/// What `predict` keeps per proxy: the received positions by server tick, which a
/// re-simulated tick replays instead of teleporting (architecture section 9.4).
#[derive(Default)]
struct ProxyHistory {
    positions: BTreeMap<(StableKey, Tick), Position>,
}

struct PredictionHook {
    local: PlayerId,
    history: ProxyHistory,
    confirmed_input: Option<Tick>,
    /// The entities the local player has claimed, which this world predicts.
    claimed: std::collections::BTreeSet<StableKey>,
}

impl StagedState for PredictionHook {
    fn apply(&mut self, world: &mut World, tick: Tick) -> Result<()> {
        while let Some(frame) =
            world.service_mut::<StagedInbox>().expect("setup inserted it").pop_through(tick)
        {
            for (&net, spawn) in &frame.spawns {
                let key = spawn.key(net);
                // The server echoed a predicted spawn of ours: bind, so the alias survives
                // a restore (architecture section 7).
                if let Some(origin) = spawn.origin
                    && origin.player == self.local
                    && world.alias(origin).is_none()
                    && let Err(error) = world.bind(origin, net)
                {
                    skip("bind", key, &error);
                }
                // A spawn of a live key is a change of claim: `None` means the local
                // player claimed it (start predicting), `Some` that it was released.
                if world.contains(key) {
                    match spawn.slot {
                        None => {
                            self.claimed.insert(key);
                        }
                        Some(_) => {
                            self.claimed.remove(&key);
                        }
                    }
                }
            }
            for (&key, &region) in &frame.moves {
                if world.contains(key)
                    && world.region_of(key) != Some(region)
                    && let Err(error) = world.move_alone_to_region(key, region)
                {
                    skip("move", key, &error);
                }
            }
            for &(key, component) in &frame.removed {
                if world.contains(key)
                    && let Err(error) = apply_removed(world, key, component)
                {
                    skip("remove", key, &error);
                }
            }
            // Full-precision rows of claimed entities are the reconciliation record;
            // dequantised rows of everything else are the proxies' history.
            for row in frame.rows() {
                if row.component != Position::KEY {
                    continue;
                }
                let value: Position = decode(row.bytes)?;
                if row.exact {
                    let _compare_per_field_at_full_precision = (row.key, value);
                } else {
                    self.history.positions.insert((row.key, row.tick), value);
                }
            }
            if let Some(acked) = frame.acked_input {
                self.confirmed_input = Some(acked);
            }
            for &substituted in &frame.substituted {
                let _resimulate_from = substituted;
            }
        }
        Ok(())
    }
}

// ---- 4. `app` on a client, between runs: every received frame into both inboxes, then
// the due frames' time scale and region changes into this step's `TickInput` ----

struct ClientStore<'a> {
    baseline_by_hash: &'a dyn Fn(u64) -> Option<Arc<Baseline>>,
    cached_overlay: &'a dyn Fn(RegionId) -> Option<Arc<Overlay>>,
    pin: &'a dyn Fn(&VersionTable) -> Option<PinnedTable>,
}

/// The fold rule: per region in frame order, the later change wins, except that an
/// `Irrelevant` followed by a `Relevant` becomes an unload plus a load; a full frame
/// first discards what an earlier due frame of the step folded, then unloads every loaded
/// region, so the step loads exactly the regions the full frame names.
fn fold_frame(
    input: &mut TickInput,
    frame: &StagedFrame,
    loaded_regions: &[RegionId],
    store: &ClientStore<'_>,
) -> Result<()> {
    if let Some(scale) = frame.time_scale {
        input.time_scale = Some(scale);
    }
    if frame.full {
        input.loaded.clear();
        input.assets.clear();
        input.unloaded.extend(loaded_regions.iter().copied());
    }
    for (&region, change) in &frame.regions {
        match change {
            RegionChange::Relevant(relevance) => {
                let baseline =
                    (store.baseline_by_hash)(relevance.baseline_hash).ok_or_else(|| {
                        Error::new(ErrorKind::NotFound, "the baseline is not in the store")
                    })?;
                let cached = (store.cached_overlay)(region);
                let assets = relevance.assets.as_ref().and_then(store.pin);
                input
                    .loaded
                    .insert(region, relevance.to_bundle(baseline, cached.as_ref(), assets)?);
            }
            RegionChange::Irrelevant => {
                input.loaded.remove(&region);
                input.assets.remove(&region);
                input.unloaded.insert(region);
            }
            RegionChange::Assets(table) => {
                if !input.unloaded.contains(&region)
                    && let Some(pinned) = (store.pin)(table)
                {
                    input.assets.insert(region, pinned);
                }
            }
            // The replicated world's fold: the mode is the prediction world's alone.
            RegionChange::Mode(_) => {}
        }
    }
    Ok(())
}

fn client_between_runs(
    replicated: &mut Simulation,
    prediction: &mut Simulation,
    from_net: &Receiver<Arc<StagedFrame>>,
    store: &ClientStore<'_>,
) -> Result<TickInput> {
    // Push first: a refused frame enters nothing.
    while let Ok(frame) = from_net.try_recv() {
        let accepted =
            replicated.world_mut().service_mut::<StagedInbox>().expect("setup").push(frame.clone());
        if accepted {
            let _ = prediction.world_mut().service_mut::<StagedInbox>().expect("setup").push(frame);
        }
    }
    // Then fold exactly the frames this step's hook will pop: the step advances the world
    // to `tick() + 1` and the hook receives that, so `due` is asked for it, not for
    // `tick()`, which would leave out every frame that arrived in time.
    let mut input = TickInput::default();
    let loaded: Vec<RegionId> = replicated.world().regions().collect();
    let next = Tick(replicated.tick().0 + 1);
    let inbox = replicated.world().service::<StagedInbox>().expect("setup");
    for frame in inbox.due(next) {
        fold_frame(&mut input, frame, &loaded, store)?;
    }
    Ok(input)
}

// ---- 5. The server: the gather in `Pass::Gather`, the frame out to the packer, the
// relevance message from an export ----

fn server_between_runs(simulation: &mut Simulation, to_packer: &Sender<StagingFrame>) {
    let frame = gather_state(simulation).expect("setup").take();
    if !frame.is_empty() {
        let _ = to_packer.send(frame);
    }
}

/// The server's `app` on a region becoming relevant: the export through `persist`'s diff
/// (sketched as a closure) into the message, digested for a client known to cache it.
fn relevance_message(
    export: &RegionExport,
    stamp: Tick,
    mode: RegionMode,
    baseline: &Baseline,
    diff: &dyn Fn(&RegionExport, &Baseline) -> Option<Arc<Overlay>>,
    table: Option<VersionTable>,
    client_has_cached: bool,
) -> RegionRelevance {
    let overlay = diff(export, baseline);
    let hash = baseline.content_hash();
    let message = RegionRelevance::from_export(export, stamp, mode, hash, overlay, table);
    if client_has_cached { message.with_digest() } else { message }
}

/// A frame built by hand, as the spike's receiver or a test does.
fn hand_built_frame(tick: Tick) -> StagedFrame {
    let mut frame = StagedFrame::resync(tick);
    let _ = frame.push_row(
        StableKey::Net(lactose_core::NetId::from_bits(7).expect("non-zero")),
        Position::KEY,
        tick,
        false,
        lactose_reflect::bytemuck::bytes_of(&Position { x: 1, y: 2, z: 3 }),
    );
    frame
}

// ---- 6. The sketches, run against the bodies ----

const REGION: RegionId = RegionId(1);

fn executor() -> lactose_ecs::Executor {
    lactose_ecs::Executor::builder().frame_workers(2).background_workers(1).build().unwrap()
}

fn step(executor: &lactose_ecs::Executor, simulation: Simulation, input: TickInput) -> Simulation {
    executor.block_on(simulation.step(executor, input)).unwrap()
}

fn net(n: u64) -> lactose_core::NetId {
    lactose_core::NetId::from_bits(n).expect("non-zero")
}

fn data<T: Reflect>(value: T) -> ComponentData {
    ComponentData { component: T::KEY, bytes: lactose_reflect::bytemuck::bytes_of(&value).to_vec() }
}

fn with_region(mut simulation: Simulation, mode: RegionMode) -> Simulation {
    let config = lactose_ecs::RegionConfig { id: REGION, seed: 1, mode };
    simulation.world_mut().create_region(config).unwrap();
    simulation
}

fn sketch_spawn(n: u64, slot: Option<u32>) -> (lactose_core::NetId, StagedSpawn) {
    let slot = slot.map(|index| lactose_net_api::InterpolationSlot { index, generation: 1 });
    let components = vec![data(Position { x: 1, y: 2, z: 3 }), data(Health(9))];
    (net(n), StagedSpawn { origin: None, region: REGION, slot, components })
}

#[test]
fn app_builds_every_kind() {
    for kind in [WorldKind::Server, WorldKind::Client, WorldKind::Prediction] {
        let mut simulation = app_build(kind, Tick(10), None).unwrap();
        assert_eq!(simulation.tick(), Tick(10));
        assert!(simulation.world().service::<StagedInbox>().is_some());
        assert!(gather_state(&mut simulation).is_some());
    }
}

#[test]
fn the_client_hook_applies_a_frame() {
    let executor = executor();
    let simulation = app_build(WorldKind::Client, Tick(10), Some(client_hook())).unwrap();
    let mut simulation = with_region(simulation, RegionMode::Replicated);
    // The hand-built frame's row names an entity the client lacks: skipped.
    let mut frame = hand_built_frame(Tick(11));
    let (n, spawn) = sketch_spawn(1, Some(4));
    frame.spawns.insert(n, spawn);
    let inbox = simulation.world_mut().service_mut::<StagedInbox>().unwrap();
    assert!(inbox.push(Arc::new(frame)));
    let simulation = step(&executor, simulation, TickInput::default());
    let key = StableKey::Net(net(1));
    assert_eq!(simulation.world().get::<Health>(key).map(|health| health.0), Some(9));
    assert_eq!(simulation.world().get::<RemoteSlot>(key).map(|slot| slot.slot.index), Some(4));
    assert!(!simulation.world().contains(StableKey::Net(net(7))));
}

#[test]
fn the_prediction_hook_learns_a_claim() {
    let executor = executor();
    let hook = PredictionHook {
        local: PlayerId(1),
        history: ProxyHistory::default(),
        confirmed_input: None,
        claimed: std::collections::BTreeSet::new(),
    };
    let simulation = app_build(WorldKind::Prediction, Tick(10), Some(Box::new(hook))).unwrap();
    let mut simulation = with_region(simulation, RegionMode::Simulated);
    let key = StableKey::Net(net(1));
    simulation.world_mut().spawn(key, REGION, (Position { x: 0, y: 0, z: 0 },)).unwrap();
    let mut frame = StagedFrame::new(Tick(11));
    let (n, spawn) = sketch_spawn(1, None);
    frame.spawns.insert(n, spawn);
    frame.acked_input = Some(Tick(9));
    let inbox = simulation.world_mut().service_mut::<StagedInbox>().unwrap();
    assert!(inbox.push(Arc::new(frame)));
    let simulation = step(&executor, simulation, TickInput::default());
    assert!(simulation.world().service::<StagedInbox>().unwrap().is_empty());
}

#[test]
fn the_server_gathers_and_sends_the_frame() {
    let executor = executor();
    let simulation = app_build(WorldKind::Server, Tick(0), None).unwrap();
    let mut simulation = with_region(simulation, RegionMode::Simulated);
    let key = StableKey::Net(net(1));
    simulation.world_mut().spawn(key, REGION, (Position { x: 1, y: 2, z: 3 },)).unwrap();
    let simulation = step(&executor, simulation, TickInput::default());
    let mut simulation = executor.block_on(simulation.run_passes(&executor)).unwrap();
    let (sender, receiver) = std::sync::mpsc::channel();
    server_between_runs(&mut simulation, &sender);
    let frame = receiver.try_recv().unwrap();
    assert!(frame.full);
    assert_eq!(frame.row_count(), 1);
    // Nothing changed: the next frame is empty and not sent.
    let mut simulation = executor.block_on(simulation.run_passes(&executor)).unwrap();
    server_between_runs(&mut simulation, &sender);
    assert!(receiver.try_recv().is_err());
}

#[test]
fn the_client_folds_what_its_hooks_pop() {
    let executor = executor();
    let mut types = TypeTable::new();
    register_types(&mut types).unwrap();
    let registry = types.registry();
    let schemas: Vec<lactose_bundle::ComponentSchema> =
        registry.iter().map(|info| lactose_ecs::document_schema(info).unwrap()).collect();
    let baseline =
        Arc::new(Baseline::from_rows(lactose_asset_api::AssetSet::new(), schemas, []).unwrap());
    let hash = baseline.content_hash();
    let by_hash = |wanted: u64| (wanted == hash).then(|| Arc::clone(&baseline));
    let no_overlay = |_: RegionId| None;
    let no_pin = |_: &VersionTable| None;
    let store =
        ClientStore { baseline_by_hash: &by_hash, cached_overlay: &no_overlay, pin: &no_pin };

    let mut replicated = app_build(WorldKind::Client, Tick(10), Some(client_hook())).unwrap();
    let mut prediction = app_build(WorldKind::Prediction, Tick(10), None).unwrap();
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut frame = StagedFrame::resync(Tick(10));
    frame.regions.insert(
        REGION,
        RegionChange::Relevant(RegionRelevance {
            region: REGION,
            stamp: Tick(10),
            mode: RegionMode::Simulated,
            seed: 1,
            baseline_hash: hash,
            overlay: lactose_net_api::OverlayPayload::Cooked,
            resources: Vec::new(),
            transient_resources: Vec::new(),
            assets: None,
        }),
    );
    let (n, spawn) = sketch_spawn(1, Some(2));
    frame.spawns.insert(n, spawn);
    sender.send(Arc::new(frame)).unwrap();
    // A stale frame the inbox refuses, so the prediction world never sees it either.
    sender.send(Arc::new(StagedFrame::new(Tick(9)))).unwrap();
    let input = client_between_runs(&mut replicated, &mut prediction, &receiver, &store).unwrap();
    assert_eq!(input.loaded.keys().copied().collect::<Vec<_>>(), vec![REGION]);
    assert_eq!(prediction.world().service::<StagedInbox>().unwrap().len(), 1);
    let replicated = step(&executor, replicated, input);
    assert!(replicated.world().contains(StableKey::Net(net(1))));

    // The server's relevance message, digested for a client known to cache it.
    let export = RegionExport {
        region: REGION,
        rows: lactose_ecs::RegionRows {
            seed: 4,
            resources: Vec::new(),
            transient_resources: Vec::new(),
            rows: Vec::new(),
        },
    };
    let cooked = |_: &RegionExport, _: &Baseline| None;
    let message =
        relevance_message(&export, Tick(10), RegionMode::Simulated, &baseline, &cooked, None, true);
    assert_eq!(message.overlay, lactose_net_api::OverlayPayload::Cooked);
    assert_eq!(message.seed, 4);
}
