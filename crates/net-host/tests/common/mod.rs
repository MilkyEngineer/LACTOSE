//! What the replication tests share: a game with replicated and unreplicated components,
//! the server and client builds, each client world with the hook it ships with, the fold
//! of `lactose-net-api`'s README (written as that crate's tests write it), and a model of
//! `lactose-net`'s packer and receiver for one client, built on this crate's types and held to
//! the rules of the README's "Handles and packets" and "Interest and the packer": datagrams
//! over a link that loses, delays, reorders and duplicates them, control messages over a
//! reliable ordered channel, both in logical time measured in server ticks.

#![allow(dead_code, reason = "each test file uses part of the shared module")]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::num::NonZeroU64;
use std::ops::Range;
use std::sync::{Arc, Mutex};

use lactose_asset_api::{AssetFailure, AssetId, AssetSet, AssetVersion, VersionTable};
use lactose_bundle::{
    AuthoredGuid, Baseline, BaselineRow, ComponentData, ComponentSchema, Overlay, Record,
    cooked_net_id,
};
use lactose_core::{
    ComponentKey, Error, ErrorKind, NetId, PlayerId, PredictionKey, Result, StableKey, Tick,
};
use lactose_ecs::{
    Executor, LayoutConfig, Mut, RegionConfig, RegionId, RegionMode, StructuralChange, World,
    WorldKind, system,
};
use lactose_input::{PlayerInput, PlayerInputApplier};
use lactose_math::{Quat, Scalar, Vec3};
use lactose_net_api::{
    GatherState, InterpolationSlot, OverlayPayload, RegionChange, RegionRelevance, RemoteSlot,
    StagedFrame, StagedInbox, StagedSpawn, StagingFrame, Tombstone, TombstoneCause, gather_state,
};
use lactose_net_host::InterpolationBuffer;
use lactose_net_host::interest::{ClientInterest, ReadyOutcome, RegionLeft, SendBudget};
use lactose_net_host::interpolation::{
    InterpolationReader, InterpolationWriter, ReceivedPhase, ReceivedState,
};
use lactose_net_host::message::{ClientReady, MessageSequence};
use lactose_net_host::packet::{
    AckField, ConnectionHandles, EntityHandle, PacketRecord, PacketSequence,
};
use lactose_net_host::transport::ConnectionId;
use lactose_predict::{DEFAULT_DEPTH, LocalPlayer, Predictor, ResyncReason};
use lactose_reflect::{Reflect, Registry, component};
use lactose_sim::{
    AssetFailureEvent, LoadFailure, RegionBundle, RegionControl, Registration, Simulation,
    SimulationBuilder, Stage, TickInput, TimeScale, TypeTable,
};

#[path = "../../../net-api/tests/common/logged.rs"]
mod logged;

use logged::{Logged, LoggedHook};

// ---- The game ----

/// Replicated, written every tick by `Mover`.
#[component(key = "replication::position", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Position {
    #[field(id = 1)]
    pub x: i32,
    #[field(id = 2)]
    pub y: i32,
}

/// Replicated, written and removed by the scripts.
#[component(key = "replication::health", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Health(#[field(id = 1)] pub i32);

/// Replicated, added and removed by the scripts.
#[component(key = "replication::status", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Status(#[field(id = 1)] pub u32);

/// Replicated and zero-sized.
#[component(key = "replication::marked", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Marked;

/// Not replicated: drives `Position` on the server.
#[component(key = "replication::mover", persistent)]
#[derive(PartialEq, Debug)]
pub struct Mover(#[field(id = 1)] pub i32);

#[system(name = "replication::walk", worlds = [server])]
pub fn walk(mover: &Mover, position: Mut<Position>) {
    position.x += mover.0;
}

pub fn register_types(types: &mut TypeTable) -> Result<()> {
    types.register::<Position>()?;
    types.register::<Health>()?;
    types.register::<Status>()?;
    types.register::<Marked>()?;
    types.register::<Mover>()?;
    lactose_net_api::register_types(types)
}

pub fn types() -> TypeTable {
    let mut types = TypeTable::new();
    register_types(&mut types).expect("the game registers");
    types
}

fn register_game(registration: &mut Registration) {
    registration.stage(Stage::Simulation).add(&WALK);
}

/// The replicated component keys, ascending.
pub fn replicated() -> Vec<ComponentKey> {
    let mut keys = vec![Position::KEY, Health::KEY, Status::KEY, Marked::KEY];
    keys.sort();
    keys
}

/// Each registered component's size, which the receiver checks every row against.
pub fn sizes(registry: &Registry) -> BTreeMap<ComponentKey, usize> {
    registry.iter().map(|info| (info.key(), info.layout().size())).collect()
}

// ---- Keys, regions, bytes ----

pub const REGIONS: [RegionId; 4] = [RegionId(1), RegionId(2), RegionId(3), RegionId(4)];

pub fn net(n: u64) -> NetId {
    NetId::runtime(NonZeroU64::new(n).expect("non-zero")).expect("a runtime counter")
}

pub fn key(n: u64) -> StableKey {
    StableKey::Net(net(n))
}

pub fn net_of(key: StableKey) -> NetId {
    match key {
        StableKey::Net(net) => net,
        other => panic!("the model's keys are runtime net IDs, not {other:?}"),
    }
}

pub fn data<T: Reflect>(value: T) -> ComponentData {
    ComponentData { component: T::KEY, bytes: lactose_reflect::bytemuck::bytes_of(&value).to_vec() }
}

pub fn schemas(registry: &Registry) -> Vec<ComponentSchema> {
    registry.iter().map(|info| lactose_ecs::document_schema(info).expect("a schema")).collect()
}

/// The cooked baseline every region shares unless a test cooks one: empty, so every
/// entity a client holds in it came from a spawn.
pub fn empty_baseline() -> Arc<Baseline> {
    Arc::new(
        Baseline::from_rows(AssetSet::new(), schemas(types().registry()), Vec::new())
            .expect("a baseline"),
    )
}

/// The cooked baseline of each region, which the server and the client both hold.
#[derive(Clone)]
pub struct Baselines {
    empty: Arc<Baseline>,
    cooked: BTreeMap<RegionId, Arc<Baseline>>,
}

impl Default for Baselines {
    fn default() -> Self {
        Self { empty: empty_baseline(), cooked: BTreeMap::new() }
    }
}

impl Baselines {
    pub fn of(&self, region: RegionId) -> &Arc<Baseline> {
        self.cooked.get(&region).unwrap_or(&self.empty)
    }
}

pub fn seed_of(region: RegionId) -> u64 {
    region.0 + 100
}

/// The message of a region whose state at `stamp` is its cooked baseline.
pub fn relevance(region: RegionId, baseline: &Baseline, stamp: Tick) -> RegionRelevance {
    RegionRelevance {
        region,
        stamp,
        mode: RegionMode::Simulated,
        seed: seed_of(region),
        baseline_hash: baseline.content_hash(),
        overlay: OverlayPayload::Cooked,
        resources: Vec::new(),
        transient_resources: Vec::new(),
        assets: None,
    }
}

/// The message of a region as `world` holds it now, which is its document cut at the
/// world's tick: the overlay `lactose-persist` would diff against `baseline`, built the
/// simple way (every baseline row replaced or destroyed, every other row spawned), so a
/// client's load places exactly what the region held at the cut, with every persistent
/// component, replicated or not.
pub fn document(world: &World, region: RegionId, baseline: &Arc<Baseline>) -> RegionRelevance {
    let rows = world.export_region(region).expect("a loaded region whose entities are bound");
    let types = types();
    let registry = types.registry();
    let components = |row: &lactose_ecs::ExportedRow| {
        let mut components = row.components.clone();
        for &key in &row.transient {
            let size = registry.get(key).expect("registered").layout().size();
            components.push(ComponentData { component: key, bytes: vec![0; size] });
        }
        components
    };
    let exported: BTreeMap<NetId, &lactose_ecs::ExportedRow> =
        rows.rows.iter().map(|row| (row.id, row)).collect();
    let mut records = Vec::new();
    let mut cooked_here = BTreeSet::new();
    for archetype in baseline.archetypes() {
        for &id in archetype.ids() {
            cooked_here.insert(id);
            match exported.get(&id) {
                None => records.push(Record::Destroy { id }),
                Some(row) => {
                    let components = components(row);
                    for column in archetype.columns() {
                        if !components.iter().any(|data| data.component == column.component) {
                            records
                                .push(Record::RemoveComponent { id, component: column.component });
                        }
                    }
                    for data in components {
                        records.push(Record::AddComponent { id, data });
                    }
                    if row.owner.is_some() {
                        records.push(Record::OwnershipChange { id, owner: row.owner });
                    }
                }
            }
        }
    }
    for row in &rows.rows {
        if cooked_here.contains(&row.id) {
            continue;
        }
        let components = components(row);
        if row.id.is_cooked() {
            records.push(Record::SpawnFromBaseline { id: row.id, components });
        } else {
            records.push(Record::Spawn { id: row.id, components });
        }
        if row.owner.is_some() {
            records.push(Record::OwnershipChange { id: row.id, owner: row.owner });
        }
    }
    let overlay = Overlay::new(baseline.content_hash(), schemas(registry), records)
        .expect("an overlay of the region's rows");
    RegionRelevance {
        region,
        stamp: world.tick(),
        mode: world.region_mode(region).expect("a loaded region"),
        seed: rows.seed,
        baseline_hash: baseline.content_hash(),
        overlay: OverlayPayload::Full(Arc::new(overlay)),
        resources: rows.resources.clone(),
        transient_resources: rows.transient_resources.clone(),
        assets: None,
    }
}

// ---- The builds ----

pub fn executor(workers: u32) -> Executor {
    Executor::builder().frame_workers(workers).background_workers(1).build().expect("an executor")
}

pub fn server_builder(layout: LayoutConfig) -> SimulationBuilder {
    SimulationBuilder::new(WorldKind::Server, types())
        .layout(layout)
        .regions(RegionControl::Directed)
        .setup(lactose_net_api::setup)
        .systems(register_game)
        .systems(lactose_net_api::register_systems)
}

/// A server with the four regions and `entities` entities spread over them: every one
/// with `Position` and `Health`, every third moving, every fifth `Marked`.
pub fn server(layout: LayoutConfig, entities: u64) -> Simulation {
    let mut simulation = server_builder(layout).build().expect("the server builds");
    let world = simulation.world_mut();
    for &region in &REGIONS {
        let config =
            RegionConfig { id: region, seed: seed_of(region), mode: RegionMode::Simulated };
        world.create_region(config).expect("a new region");
    }
    for n in 1..=entities {
        spawn_entity(world, n);
    }
    simulation
}

/// Spawns entity `n` as the population does.
pub fn spawn_entity(world: &mut World, n: u64) {
    let region = REGIONS[usize::try_from(n % 4).expect("small")];
    let at = i32::try_from(n).expect("small");
    world.spawn(key(n), region, (Position { x: at, y: -at }, Health(at))).expect("a spawn");
    if n.is_multiple_of(3) {
        world.insert(key(n), Mover(at % 5 - 2)).expect("insert");
    }
    if n.is_multiple_of(5) {
        world.insert(key(n), Marked).expect("insert");
    }
}

/// What a client's hook logged of the frames it applied, shared with the harness.
#[derive(Clone, Default)]
pub struct Reports {
    pub skipped: Skipped,
    pub notes: Notes,
}

fn client_builder(
    kind: WorldKind,
    types: TypeTable,
    start: Tick,
    layout: LayoutConfig,
) -> SimulationBuilder {
    SimulationBuilder::new(kind, types)
        .tick(start)
        .layout(layout)
        .regions(RegionControl::Directed)
        .setup(lactose_net_api::setup)
        .systems(register_game)
        .systems(lactose_net_api::register_systems)
}

// ---- The client worlds ----

/// One frame entry the replicated world refused: what, for which key, and the error's kind.
pub type Skipped = Arc<Mutex<Vec<(&'static str, StableKey, ErrorKind)>>>;

/// What the hook logs beside the entries the world refused.
#[derive(Default, Debug)]
pub struct HookNotes {
    /// Each entry the hook left out because a later frame of the same step changes the
    /// relevance of the region it names or of the region its entity resides in: what it
    /// was, the key and that region. No error, and no refusal.
    pub left_out: Vec<(&'static str, StableKey, RegionId)>,
    /// Each spawn or move the world refused, with the region it named.
    pub refused_into: Vec<(StableKey, RegionId)>,
}

pub type Notes = Arc<Mutex<HookNotes>>;

impl Reports {
    fn take(&self, logged: Logged) {
        let mut notes = self.notes.lock().expect("never poisoned");
        match logged {
            Logged::LeftOut { what, key, region } => notes.left_out.push((what, key, region)),
            Logged::Refused { what, key, into, kind } => {
                notes.refused_into.extend(into.map(|region| (key, region)));
                self.skipped.lock().expect("never poisoned").push((what, key, kind));
            }
            Logged::Unreplicated { what, key } => {
                panic!("the model sends a {what} of {key:?} with a component not replicated")
            }
        }
    }
}

/// The player of the model's one client, and the entity its prediction world is built for,
/// which no script spawns: a prediction world that predicts nothing holds what the frames
/// say, as the replicated world does.
const LOCAL: LocalPlayer = LocalPlayer {
    player: PlayerId(1),
    entity: StableKey::Predicted(PredictionKey {
        player: PlayerId(1),
        input_tick: Tick(0),
        ordinal: 0,
    }),
};

/// One of a client's two worlds, stepped by the model's `app` with the hook that world
/// ships with.
pub enum ClientWorld {
    /// The replicated world, under `lactose-net-api`'s `ReplicatedHook`, its log read.
    Replicated(Box<Simulation>),
    /// The prediction world, under `lactose-predict`'s hook and reconciled after each step.
    Predicted(Box<Predictor>),
}

impl ClientWorld {
    pub fn build(kind: WorldKind, start: Tick, layout: LayoutConfig, reports: &Reports) -> Self {
        if kind == WorldKind::Client {
            let reports = reports.clone();
            let hook = LoggedHook::new(move |logged| reports.take(logged));
            let builder = client_builder(kind, types(), start, layout);
            let built = builder.staged_state(Box::new(hook)).build();
            return Self::Replicated(Box::new(built.expect("the replicated world builds")));
        }
        let mut types = types();
        lactose_input::register_types(&mut types).expect("the sample registers");
        lactose_predict::register_types(&mut types).expect("the placement registers");
        let built = client_builder(kind, types, start, layout)
            .systems(lactose_input::register_systems)
            .inputs(Box::new(PlayerInputApplier::new()))
            .build()
            .expect("the prediction world builds");
        let predictor = Predictor::new(built, LOCAL, DEFAULT_DEPTH).expect("a predictor");
        Self::Predicted(Box::new(predictor))
    }

    pub fn simulation(&self) -> &Simulation {
        match self {
            Self::Replicated(simulation) => simulation,
            Self::Predicted(predictor) => predictor.simulation(),
        }
    }

    fn simulation_mut(&mut self) -> &mut Simulation {
        match self {
            Self::Replicated(simulation) => simulation,
            Self::Predicted(predictor) => predictor.simulation_mut(),
        }
    }

    fn step(self, executor: &Executor, mut input: TickInput) -> Stepped {
        match self {
            Self::Replicated(simulation) => {
                let stepped = executor.block_on(simulation.step(executor, input));
                let mut simulation = stepped.expect("a client step");
                let refused = simulation.lifecycle_mut().take_load_failures();
                let world = Self::Replicated(Box::new(simulation));
                Stepped { world, refused, refused_in_replay: Vec::new(), resync: None }
            }
            Self::Predicted(predictor) => {
                let next = Tick(predictor.tick().0 + 1);
                input.inputs.insert(LOCAL.player, PlayerInput::IDLE.to_player_sample(next));
                for bundle in input.loaded.values_mut() {
                    bundle.mode = RegionMode::Frozen;
                }
                let stepped = executor.block_on(predictor.step(executor, input));
                let mut predictor = stepped.expect("a predicted step");
                let refused = predictor.simulation_mut().lifecycle_mut().take_load_failures();
                let run = executor.block_on(predictor.reconcile(executor));
                let (mut predictor, reconciled) = run.expect("a reconciliation");
                let lifecycle = predictor.simulation_mut().lifecycle_mut();
                let refused_in_replay = lifecycle.take_load_failures();
                let world = Self::Predicted(Box::new(predictor));
                Stepped { world, refused, refused_in_replay, resync: reconciled.resync }
            }
        }
    }
}

/// A client world after one step, with what its `app` answers.
struct Stepped {
    world: ClientWorld,
    /// The loads the step refused.
    refused: Vec<LoadFailure>,
    /// The loads the step took and the replay of a correction refused.
    refused_in_replay: Vec<LoadFailure>,
    /// Why the predictor asks for a full frame, if it does.
    resync: Option<ResyncReason>,
}

// ---- The client's `app`: the store, the hold of a full frame, the fold ----

/// The keys a region's document places: its baseline's rows, less those its overlay
/// destroys, and the rows its overlay spawns.
pub fn placed(relevance: &RegionRelevance, baseline: &Baseline) -> BTreeSet<StableKey> {
    let mut ids: BTreeSet<NetId> = baseline
        .archetypes()
        .iter()
        .flat_map(|archetype| archetype.ids().iter().copied())
        .collect();
    if let OverlayPayload::Full(overlay) = &relevance.overlay {
        for record in overlay.records() {
            match record {
                Record::Destroy { id } => {
                    ids.remove(id);
                }
                Record::Spawn { id, .. } | Record::SpawnFromBaseline { id, .. } => {
                    ids.insert(*id);
                }
                _ => {}
            }
        }
    }
    ids.into_iter().map(StableKey::Net).collect()
}

/// The client's replicated world and what `app` does around it (milestone 4's plan,
/// decision 5.2): a store that answers `Pending` for a seeded number of ticks; a full
/// frame, and every frame behind it, held until each of its regions answers; a `Relevant`
/// outside a full frame kept until its lookup answers, loaded in the first step after,
/// and cancelled by a later `Irrelevant` or full frame; a `ClientReady` only for a region
/// that loaded, echoing its stamp; each failure a frame holds put into the step that pops
/// the frame; and one resync for a load the world refused because it
/// still holds one of the document's entities elsewhere, counted apart by its two orders.
pub struct ClientApp {
    /// Which of a client's worlds the model steps: `WorldKind::Client` unless a test sets
    /// `WorldKind::Prediction` before the join.
    pub kind: WorldKind,
    pub client: Option<ClientWorld>,
    queue: VecDeque<Arc<StagedFrame>>,
    /// Each `Relevant` outside a full frame whose lookup has not answered.
    kept: BTreeMap<RegionId, RegionRelevance>,
    /// The client tick at which each lookup answers `Ready`, by region and stamp.
    lookups: BTreeMap<(RegionId, Tick), u32>,
    /// The stamp each loaded region was loaded from.
    pub loaded: BTreeMap<RegionId, Tick>,
    /// The keys a document placed that no frame's spawn has named since.
    by_document: BTreeSet<StableKey>,
    /// The fewest and the most ticks the store answers `Pending` for; each lookup's delay
    /// is seeded between them.
    pub store_delay: (u32, u32),
    store: Rng,
    pub baselines: Baselines,
    pub reports: Reports,
    noted: usize,
    /// Each failure the client's steps were given, with the tick of the step.
    pub failures: Vec<(u32, AssetFailureEvent)>,
    /// What the client sends on the reliable channel, oldest first.
    pub outbox: Vec<Upward>,
    /// Loads the world refused for another cause than an entity held elsewhere.
    pub load_failures: usize,
    /// Loads refused because the client still held one of the document's entities
    /// elsewhere as another document had placed it: two documents of different stamps
    /// both place it.
    pub held_by_document: usize,
    /// Loads refused because the client still held one of the document's entities
    /// elsewhere as a frame's spawn had placed it: it moved into the region being sent,
    /// and its `Left` tombstone was not applied when the load ran.
    pub held_by_handle: usize,
    /// Loads a step took and the replay of a correction refused.
    pub refused_in_replays: usize,
    /// The tick and region of each refused load since the prediction world's ring last
    /// restarted: a replay may refuse one again, which asks for nothing more.
    reported: BTreeSet<(Tick, RegionId)>,
    /// Full frames the predictor asked for, for a frame older than its ring.
    pub asked_by_predictor: usize,
    /// Spawns and moves the world refused that named a region whose load was pending.
    pub pending_refusals: usize,
    /// Steps that held a full frame back because one of its regions had not answered.
    pub full_holds: u32,
    /// Steps at whose start a `Relevant` outside a full frame was still kept.
    pub kept_steps: u32,
}

impl ClientApp {
    pub fn new(baselines: Baselines, seed: u64) -> Self {
        Self {
            kind: WorldKind::Client,
            client: None,
            queue: VecDeque::new(),
            kept: BTreeMap::new(),
            lookups: BTreeMap::new(),
            loaded: BTreeMap::new(),
            by_document: BTreeSet::new(),
            store_delay: (0, 0),
            store: Rng::new(seed ^ 0x5707e),
            baselines,
            reports: Reports::default(),
            noted: 0,
            failures: Vec::new(),
            outbox: Vec::new(),
            load_failures: 0,
            held_by_document: 0,
            held_by_handle: 0,
            refused_in_replays: 0,
            reported: BTreeSet::new(),
            asked_by_predictor: 0,
            pending_refusals: 0,
            full_holds: 0,
            kept_steps: 0,
        }
    }

    /// Builds the world at `start`, where the join's full frame is due first.
    pub fn build(&mut self, start: Tick, layout: LayoutConfig) {
        self.client = Some(ClientWorld::build(self.kind, start, layout, &self.reports));
    }

    pub fn simulation(&self) -> &Simulation {
        self.client.as_ref().expect("built, and present between steps").simulation()
    }

    pub fn world(&self) -> &World {
        self.simulation().world()
    }

    /// How many corrections the prediction world has made; none in the replicated world.
    pub fn corrections(&self) -> u64 {
        match self.client.as_ref() {
            Some(ClientWorld::Predicted(predictor)) => predictor.stats().corrections,
            _ => 0,
        }
    }

    /// Takes a frame from the network thread.
    pub fn hand(&mut self, frame: Arc<StagedFrame>) {
        self.queue.push_back(frame);
    }

    /// Whether the store answers `Ready` at `tick` for the document of `region` stamped
    /// `stamp`; the first question fixes when it will.
    fn answers(&mut self, region: RegionId, stamp: Tick, tick: u32) -> bool {
        let (least, most) = self.store_delay;
        let store = &mut self.store;
        let ready = *self.lookups.entry((region, stamp)).or_insert_with(|| {
            let spread = u64::from(most.saturating_sub(least)) + 1;
            tick + least + u32::try_from(store.below(spread)).expect("small")
        });
        ready <= tick
    }

    fn bundle(&self, region: RegionId, relevance: &RegionRelevance) -> Result<RegionBundle> {
        let baseline = self.baselines.of(region);
        if relevance.baseline_hash != baseline.content_hash() {
            return Err(Error::new(ErrorKind::NotFound, "the baseline is not stored"));
        }
        relevance.to_bundle(Arc::clone(baseline), None, None)
    }

    /// One step per tick up to `through`.
    pub fn step(&mut self, executor: &Executor, through: u32) {
        let Some(mut client) = self.client.take() else { return };
        while client.simulation().tick().0 < through {
            let next = client.simulation().tick().0 + 1;
            // A full frame waits, with every frame behind it, until each of its regions
            // has answered; nothing of it is applied before.
            while let Some(front) = self.queue.front() {
                if front.full {
                    let asked: Vec<RegionId> = front.regions.keys().copied().collect();
                    let stamp = front.tick;
                    let mut answered = true;
                    for region in asked {
                        answered &= self.answers(region, stamp, next);
                    }
                    if !answered {
                        self.full_holds += 1;
                        break;
                    }
                }
                let frame = self.queue.pop_front().expect("peeked");
                let world = client.simulation_mut().world_mut();
                let inbox = world.service_mut::<StagedInbox>().expect("setup");
                assert!(inbox.push(frame), "the receiver rules keep the inbox rule");
            }
            self.kept_steps += u32::from(!self.kept.is_empty());

            // The fold of the frames due in this step.
            let world = client.simulation().world();
            let present: Vec<RegionId> = world.regions().collect();
            let mut input = TickInput::default();
            let mut asked: BTreeMap<RegionId, RegionRelevance> = BTreeMap::new();
            let inbox = world.service::<StagedInbox>().expect("setup");
            let due: Vec<Arc<StagedFrame>> = inbox.due(Tick(next)).cloned().collect();
            for frame in &due {
                if let Some(scale) = frame.time_scale {
                    input.time_scale = Some(scale);
                }
                if frame.full {
                    asked.clear();
                    self.kept.clear();
                    input.assets.clear();
                    input.unloaded.extend(present.iter().copied());
                    self.loaded.clear();
                }
                input.failures.extend(frame.failures.iter().map(|event| event.failure));
                self.failures.extend(frame.failures.iter().map(|event| (next, *event)));
                for (&region, change) in &frame.regions {
                    match change {
                        RegionChange::Relevant(relevance) => {
                            if frame.full {
                                asked.insert(region, relevance.clone());
                            } else {
                                self.kept.insert(region, relevance.clone());
                            }
                        }
                        RegionChange::Irrelevant => {
                            asked.remove(&region);
                            self.kept.remove(&region);
                            self.loaded.remove(&region);
                            input.assets.remove(&region);
                            input.unloaded.insert(region);
                        }
                        RegionChange::Assets(_) | RegionChange::Mode(_) => {}
                    }
                }
            }
            let kept: Vec<(RegionId, Tick)> =
                self.kept.iter().map(|(&region, message)| (region, message.stamp)).collect();
            for (region, stamp) in kept {
                if self.answers(region, stamp, next) {
                    asked.insert(region, self.kept.remove(&region).expect("listed"));
                }
            }

            // What each load would meet, read before the step: an entity of its document
            // that the world holds in another region the step does not unload, or that
            // another document of this step places.
            let mut meets: BTreeMap<RegionId, bool> = BTreeMap::new();
            let mut placing: BTreeMap<StableKey, RegionId> = BTreeMap::new();
            for (&region, relevance) in &asked {
                let mut clash = None;
                for key in placed(relevance, self.baselines.of(region)) {
                    let held = world
                        .region_of(key)
                        .filter(|at| *at != region && !input.unloaded.contains(at));
                    if held.is_some() {
                        let by_handle = !self.by_document.contains(&key);
                        clash = Some(clash.unwrap_or(false) || by_handle);
                    } else if placing.get(&key).is_some_and(|&at| at != region) {
                        clash = Some(clash.unwrap_or(false));
                    }
                }
                match clash {
                    Some(by_handle) => {
                        meets.insert(region, by_handle);
                    }
                    None => {
                        for key in placed(relevance, self.baselines.of(region)) {
                            placing.insert(key, region);
                        }
                    }
                }
                input.loaded.insert(region, self.bundle(region, relevance).expect("the fold"));
            }
            let full = due.iter().any(|frame| frame.full);

            let stepped = client.step(executor, input);
            client = stepped.world;
            match stepped.resync {
                // What the frame states is lost to the predictor: only a full frame has it.
                Some(ResyncReason::TooOld { .. }) => {
                    self.asked_by_predictor += 1;
                    self.outbox.push(Upward::Resync);
                }
                // A question of the client's clock, which the model has not: it runs the
                // world behind the server on purpose, and the frame is popped when due.
                Some(ResyncReason::Behind { .. }) | None => {}
            }
            if full {
                self.reported.clear();
            }
            let mut refused = BTreeSet::new();
            for failure in stepped.refused {
                self.reported.insert((failure.tick, failure.region));
                refused.insert(failure.region);
                match meets.get(&failure.region) {
                    // No fault of the region's: one resync, and nothing counted against it.
                    Some(true) => {
                        self.held_by_handle += 1;
                        self.outbox.push(Upward::Resync);
                    }
                    Some(false) => {
                        self.held_by_document += 1;
                        self.outbox.push(Upward::Resync);
                    }
                    None => {
                        println!("a load refused at {next}: {failure:?}");
                        self.load_failures += 1;
                    }
                }
            }
            for failure in stepped.refused_in_replay {
                refused.insert(failure.region);
                if self.reported.insert((failure.tick, failure.region)) {
                    self.refused_in_replays += 1;
                    self.outbox.push(Upward::Resync);
                }
            }
            if full {
                self.by_document.clear();
            }
            for (region, relevance) in asked {
                if !refused.contains(&region) {
                    let stamp = relevance.stamp;
                    assert!(client.simulation().world().regions().any(|loaded| loaded == region));
                    self.by_document.extend(placed(&relevance, self.baselines.of(region)));
                    self.loaded.insert(region, stamp);
                    self.outbox.push(Upward::Ready(ClientReady { region, tick: stamp }));
                }
            }
            for frame in &due {
                for (&net, spawn) in &frame.spawns {
                    self.by_document.remove(&spawn.key(net));
                }
            }
            let notes = self.reports.notes.lock().expect("never poisoned");
            for &(_, region) in &notes.refused_into[self.noted..] {
                self.pending_refusals += usize::from(self.kept.contains_key(&region));
            }
            self.noted = notes.refused_into.len();
        }
        self.client = Some(client);
    }
}

/// One of a client's worlds with no network: frames built by hand, handed to its `app`
/// and folded by its steps, to show what one step does with the frames due in it. Its
/// store answers at once.
pub struct LoneClient {
    pub app: ClientApp,
}

impl LoneClient {
    /// A world of `kind` at `start` with nothing loaded.
    pub fn new(kind: WorldKind, start: Tick) -> Self {
        let mut app = ClientApp::new(Baselines::default(), 0);
        app.kind = kind;
        app.build(start, LayoutConfig::default());
        Self { app }
    }

    pub fn world(&self) -> &World {
        self.app.world()
    }

    /// Hands `frame` over, as the network thread does with a frame it staged.
    pub fn push(&mut self, frame: StagedFrame) {
        self.app.hand(Arc::new(frame));
    }

    pub fn step_to(&mut self, executor: &Executor, through: u32) {
        self.app.step(executor, through);
    }

    /// Cooks `baseline` for `region`, before any frame names the region.
    pub fn cook(&mut self, region: RegionId, baseline: Baseline) {
        self.app.baselines.cooked.insert(region, Arc::new(baseline));
    }

    /// What the replicated world's hook left out for a region a later frame of its step
    /// changed. What the prediction world's leaves out is not read.
    pub fn left_out(&self) -> Vec<(&'static str, StableKey, RegionId)> {
        self.app.reports.notes.lock().expect("never poisoned").left_out.clone()
    }
}

// ---- Rows, as a world holds them ----

/// Every replicated row of `world`: (key, component) to (region, bytes).
pub fn replicated_rows(world: &World) -> BTreeMap<(StableKey, ComponentKey), (RegionId, Vec<u8>)> {
    let mut rows = BTreeMap::new();
    for component in replicated() {
        for column in world.columns_erased(component) {
            let size = column.element_size();
            for (row, (&key, &region)) in column.keys().iter().zip(column.regions()).enumerate() {
                rows.insert(
                    (key, component),
                    (region, column.bytes()[row * size..][..size].to_vec()),
                );
            }
        }
    }
    rows
}

/// The replicated rows of `world` residing in `regions`.
pub fn rows_in(
    world: &World,
    regions: &BTreeSet<RegionId>,
) -> BTreeMap<(StableKey, ComponentKey), (RegionId, Vec<u8>)> {
    let mut rows = replicated_rows(world);
    rows.retain(|_, (region, _)| regions.contains(region));
    rows
}

// ---- Randomness and the links ----

/// A deterministic generator for the scripts and the links' choices.
pub struct Rng(pub u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(0x9E37_79B9_7F4A_7C15 ^ seed)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    pub fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

/// How the links behave: the percentage of datagrams lost and duplicated, and the delay
/// of every message, datagram or control, in ticks.
#[derive(Clone, Copy, Debug)]
pub struct LinkConfig {
    pub loss: u64,
    pub duplicates: u64,
    pub min_delay: u32,
    pub max_delay: u32,
}

impl LinkConfig {
    pub const PERFECT: Self = Self { loss: 0, duplicates: 0, min_delay: 1, max_delay: 1 };
    pub const POOR: Self = Self { loss: 20, duplicates: 5, min_delay: 1, max_delay: 8 };

    fn delay(&self, rng: &mut Rng) -> u32 {
        let spread = u64::from(self.max_delay - self.min_delay) + 1;
        self.min_delay + u32::try_from(rng.below(spread)).expect("small")
    }
}

/// An unreliable leg: each datagram arrives after the delay, or never, or twice.
struct Leg<T> {
    in_flight: BTreeMap<(u32, u64), T>,
}

impl<T: Clone> Leg<T> {
    fn new() -> Self {
        Self { in_flight: BTreeMap::new() }
    }

    fn send(&mut self, now: u32, message: T, link: &LinkConfig, rng: &mut Rng) {
        if rng.chance(link.loss) {
            return;
        }
        let copies = if rng.chance(link.duplicates) { 2 } else { 1 };
        for _ in 0..copies {
            let at = now + link.delay(rng);
            self.in_flight.insert((at, rng.next()), message.clone());
        }
    }

    fn due(&mut self, now: u32) -> Vec<T> {
        let later = self.in_flight.split_off(&(now + 1, 0));
        std::mem::replace(&mut self.in_flight, later).into_values().collect()
    }
}

/// The reliable ordered channel: every message arrives, in the order sent.
struct Reliable<T> {
    queue: VecDeque<(u32, T)>,
}

impl<T> Reliable<T> {
    fn new() -> Self {
        Self { queue: VecDeque::new() }
    }

    fn send(&mut self, now: u32, message: T, link: &LinkConfig, rng: &mut Rng) {
        let earliest = self.queue.back().map_or(0, |&(at, _)| at);
        self.queue.push_back(((now + link.delay(rng)).max(earliest), message));
    }

    fn due(&mut self, now: u32) -> Vec<T> {
        let mut due = Vec::new();
        while self.queue.front().is_some_and(|&(at, _)| at <= now) {
            due.push(self.queue.pop_front().expect("checked").1);
        }
        due
    }
}

// ---- The wire ----

/// An entity sent whole: its handle, the `NetId` the server bound to it, the predicted
/// spawn it came from if it came from one, whoever the player was, its region, whether
/// the receiving player has it claimed, and every replicated component.
#[derive(Clone, Debug)]
pub struct WireSpawn {
    pub handle: EntityHandle,
    pub net: NetId,
    pub origin: Option<PredictionKey>,
    pub region: RegionId,
    pub claimed: bool,
    pub components: Vec<ComponentData>,
}

impl WireSpawn {
    /// The entity's key, which its rows, moves and tombstones are staged under: its
    /// origin if it has one, else its `NetId`.
    pub fn key(&self) -> StableKey {
        self.origin.map_or(StableKey::Net(self.net), StableKey::Predicted)
    }
}

/// One row by handle.
#[derive(Clone, Debug)]
pub struct WireRow {
    pub handle: EntityHandle,
    pub component: ComponentKey,
    pub tick: Tick,
    pub exact: bool,
    pub bytes: Vec<u8>,
}

/// One server datagram for the client.
#[derive(Clone, Debug)]
pub struct Packet {
    pub sequence: PacketSequence,
    pub tick: Tick,
    /// How many full frames the server had cut for the connection when it packed this,
    /// modulo 256: the table its handles belong to.
    pub epoch: u8,
    pub spawns: Vec<WireSpawn>,
    pub moves: Vec<(EntityHandle, RegionId)>,
    pub removed: Vec<(EntityHandle, ComponentKey)>,
    pub rows: Vec<WireRow>,
    pub tombstones: Vec<(EntityHandle, Tombstone)>,
    /// Tombstones that name the key: for an entity nothing of which is acknowledged under
    /// its present handle, so the client may hold no handle for it.
    pub key_tombstones: Vec<(StableKey, Tombstone)>,
}

impl Packet {
    pub fn new(sequence: PacketSequence, tick: Tick, epoch: u8) -> Self {
        Self {
            sequence,
            tick,
            epoch,
            spawns: Vec::new(),
            moves: Vec::new(),
            removed: Vec::new(),
            rows: Vec::new(),
            tombstones: Vec::new(),
            key_tombstones: Vec::new(),
        }
    }
}

/// A message on the reliable channel to the client.
#[derive(Clone, Debug)]
pub enum Control {
    /// A region entering or leaving the client's set. `tick` is its stamp: for a
    /// `Relevant`, the tick its document was cut at; `id` is what the channel's report of
    /// its delivery names.
    Region { id: MessageSequence, tick: Tick, region: RegionId, change: RegionChange },
    /// The full relevance-set snapshot of a join, a resync or a gather that started over,
    /// every document cut at `tick`; `epoch` is the count the state datagrams packed from
    /// it carry.
    Full {
        tick: Tick,
        epoch: u8,
        regions: Vec<(RegionId, RegionRelevance)>,
        spawns: Vec<WireSpawn>,
    },
    /// A failure the server's world stamped.
    Failure(AssetFailureEvent),
}

impl Control {
    /// The regions whose documents the message carries, each with the table its document
    /// states.
    fn documents(&self) -> Vec<(RegionId, VersionTable)> {
        let table = |document: &RegionRelevance| document.assets.clone().unwrap_or_default();
        match self {
            Self::Region { region, change: RegionChange::Relevant(document), .. } => {
                vec![(*region, table(document))]
            }
            Self::Region { .. } | Self::Failure(_) => Vec::new(),
            Self::Full { regions, .. } => {
                regions.iter().map(|(region, document)| (*region, table(document))).collect()
            }
        }
    }
}

/// What reaches the server on the reliable channel, or from it.
#[derive(Clone, Copy, Debug)]
pub enum Upward {
    /// The channel's report: the client's receiver took the region change `id`, and every
    /// message before it.
    Delivered(MessageSequence),
    /// The client loaded a region from the document of that stamp.
    Ready(ClientReady),
    /// The client asks for a full frame.
    Resync,
}

// ---- The packer ----

/// One entity of the packer's mirror.
#[derive(Clone, Debug)]
pub struct MirrorEntity {
    pub region: RegionId,
    /// The tick of the gathered frame that put the entity in `region`: its spawn's, or its
    /// last move's. A document of the region cut at or after it placed the entity.
    pub since: Tick,
    /// Each replicated row: the tick it last changed by, and its bytes.
    pub rows: BTreeMap<ComponentKey, (Tick, Vec<u8>)>,
    /// Each replicated component removed since it last had a row, with the tick.
    pub removed: BTreeMap<ComponentKey, Tick>,
}

impl MirrorEntity {
    fn new(region: RegionId, since: Tick) -> Self {
        Self { region, since, rows: BTreeMap::new(), removed: BTreeMap::new() }
    }
}

/// `lactose-net`'s packer for one client: the mirror, the client's interest with its
/// regions and their sets of departures, and the claims.
pub struct ServerModel {
    pub mirror: BTreeMap<StableKey, MirrorEntity>,
    pub interest: ClientInterest,
    /// The regions relevant to the client, which `interest.regions` holds too from the
    /// join on.
    pub relevant: BTreeSet<RegionId>,
    next_message: MessageSequence,
    pub claimed: BTreeSet<StableKey>,
    /// The `NetId` the server bound to each predicted spawn, as the gather is to state it.
    pub binds: BTreeMap<PredictionKey, NetId>,
    sequence: PacketSequence,
    pub joined: bool,
    /// Set by a gather that started over under a joined client: the mirror was replaced
    /// under whatever the interest names, so nothing is packed until the client's full
    /// frame is cut.
    pub void: bool,
    /// The share of the entities owed that one packet carries, in hundredths, drawn for
    /// each: a budget smaller than what is owed.
    pub starve: Option<(Rng, u64)>,
    /// The most entities the packer names to the client, in place of
    /// `MAX_ENTITIES_PER_CLIENT`, which no run reaches: one more is held in
    /// `interest.unnamed`, as `ClientInterest::enter` holds it at the real cap.
    pub cap: usize,
    /// Unset, the rule: a key held unnamed whose region leaves the client's relevance is
    /// given to `ClientInterest::leave`. Set, the key is dropped from the set, as the
    /// sentence the second review of the facade found wrong had it.
    pub drops_unnamed: bool,
    baselines: Baselines,
}

impl ServerModel {
    pub fn new(relevant: &[RegionId], baselines: Baselines) -> Self {
        Self {
            mirror: BTreeMap::new(),
            interest: ClientInterest::new(PlayerId(1), ConnectionId(1), SendBudget::default()),
            relevant: relevant.iter().copied().collect(),
            // Close to the wrap, so every run crosses it.
            next_message: MessageSequence(u16::MAX - 20),
            claimed: BTreeSet::new(),
            binds: BTreeMap::new(),
            sequence: PacketSequence(u16::MAX - 500),
            joined: false,
            void: false,
            starve: None,
            cap: usize::MAX,
            drops_unnamed: false,
            baselines,
        }
    }

    /// Whether the packer may name the entities of `region` to the client.
    pub fn opened(&self, region: RegionId) -> bool {
        self.interest.regions.is_open(region)
    }

    /// Whether the client's set holds `key`: relevant and not leaving, or re-entering.
    fn holds(&self, key: StableKey) -> bool {
        self.interest
            .entities
            .get(&key)
            .is_some_and(|entity| entity.tombstone.is_none() || entity.reentering)
    }

    fn owes_tombstone(&self, key: StableKey) -> bool {
        self.interest.entities.get(&key).is_some_and(|entity| entity.tombstone.is_some())
    }

    /// The invariant the owed tombstone keeps (`README.md`, "Moves"): an owed `Left`
    /// tombstone names the region the server has the entity in.
    fn assert_owed_tombstones_follow(&self) {
        if self.void {
            return;
        }
        for (key, entity) in &self.interest.entities {
            if let Some(owed) = entity.tombstone
                && owed.cause == TombstoneCause::Left
            {
                let region = self.mirror.get(key).map(|entity| entity.region);
                assert_eq!(region, Some(owed.region), "{key:?} owes {owed:?}, {entity:?}");
            }
        }
    }

    /// What the sets of departures keep: an entity of a set is held under no handle the
    /// packer would send state by, so nothing of it is named while the set stands; and
    /// the client's interest holds the same regions as the script asked for.
    fn assert_sets_are_silent(&self) {
        for set in self.interest.regions.sets() {
            for key in &set.keys {
                let silent = self
                    .interest
                    .entities
                    .get(key)
                    .is_none_or(|entity| entity.tombstone.is_some() && !entity.reentering);
                assert!(
                    silent,
                    "{key:?} of {set:?} is held: {:?}",
                    self.interest.entities.get(key)
                );
            }
        }
        if self.joined {
            let regions: BTreeSet<RegionId> =
                self.interest.regions.iter().map(|(region, _)| region).collect();
            assert_eq!(regions, self.relevant);
        }
    }

    /// Whether the model's cap refuses `key` a handle.
    fn refuses(&self, key: StableKey) -> bool {
        !self.interest.entities.contains_key(&key) && self.interest.entities.len() >= self.cap
    }

    fn enter(&mut self, key: StableKey) {
        if self.refuses(key) {
            self.interest.unnamed.insert(key);
            return;
        }
        self.interest.enter(key).expect("far fewer entities than handles");
        self.interest.set_claimed(key, self.claimed.contains(&key));
    }

    fn leave(&mut self, key: StableKey, region: RegionId, tick: Tick, cause: TombstoneCause) {
        let tombstone = Tombstone { region, tick, cause };
        self.interest.leave(key, tombstone).expect("far fewer entities than handles");
    }

    /// The name of the next message on the reliable channel.
    fn next_id(&mut self) -> MessageSequence {
        let id = self.next_message;
        self.next_message = id.next();
        id
    }

    /// Sends an entity of a set that ended what became of it.
    fn settle(&mut self, key: StableKey, from: RegionId, tick: Tick) {
        let resides = self.mirror.get(&key).map(|entity| entity.region);
        let enters = resides.is_some_and(|region| self.opened(region));
        if enters && self.refuses(key) && !self.interest.regions.withholds(key) {
            self.interest.unnamed.insert(key);
            return;
        }
        self.interest.settle(key, resides, from, tick).expect("far fewer entities than handles");
        if self.holds(key) {
            self.interest.set_claimed(key, self.claimed.contains(&key));
        }
    }

    /// Absorbs one gathered frame into the mirror and, once the client has joined, into
    /// its interest.
    pub fn absorb(&mut self, gathered: &StagingFrame) {
        let tick = gathered.tick;
        if gathered.full {
            // The mirror is replaced under whatever the interest names: a joined client
            // is owed a full frame, and is named nothing until it is cut.
            self.void = self.joined;
            self.mirror.clear();
        }
        for entry in gathered.structural() {
            match entry.change {
                StructuralChange::Spawned { key, region } => {
                    self.mirror.insert(key, MirrorEntity::new(region, tick));
                    if self.opened(region) {
                        self.enter(key);
                    }
                }
                StructuralChange::Despawned { key, region } => {
                    if let Some(entity) = self.mirror.remove(&key) {
                        self.interest.regions.departed(key, entity.region, entity.since);
                    }
                    // Owed whether or not a set holds the entity: the packer names nothing
                    // of an entity a set holds, and the tombstone is there when it ends.
                    self.leave(key, region, tick, TombstoneCause::Destroyed);
                }
                StructuralChange::Moved { key, to, .. } => {
                    if let Some(entity) = self.mirror.get_mut(&key) {
                        let (from, since) = (entity.region, entity.since);
                        entity.region = to;
                        entity.since = tick;
                        self.interest.regions.departed(key, from, since);
                    }
                    let open = self.opened(to);
                    if self.interest.regions.withholds(key) {
                        // Nothing of it is named while a set holds it, and it enters
                        // nowhere; a tombstone it owes still follows it.
                        if self.owes_tombstone(key) {
                            self.leave(key, to, tick, TombstoneCause::Left);
                        }
                    } else if self.owes_tombstone(key) {
                        // The owed tombstone follows the entity on every move, held
                        // (re-entering) or not, which the client's hook may have kept where
                        // the owed one names (review r2, N1; review r3, N5); it enters an
                        // open region once the tombstone is acknowledged.
                        self.leave(key, to, tick, TombstoneCause::Left);
                        if open {
                            self.enter(key);
                        }
                    } else if self.holds(key) && open {
                        // An entity the client may fail to move (its old region unloading
                        // in the same step) arrives whole beside its move.
                        self.interest.resend_whole(key);
                    } else if self.holds(key) {
                        // Named by the region it went to, which the client does not hold
                        // it in.
                        self.leave(key, to, tick, TombstoneCause::Left);
                    } else if open {
                        self.enter(key);
                    } else if self.interest.unnamed.contains(&key) {
                        // The client may hold the copy a document placed, in whichever
                        // region; nothing else would take it back.
                        self.leave(key, to, tick, TombstoneCause::Left);
                    }
                }
                StructuralChange::Removed { key, component } => {
                    if let Some(entity) = self.mirror.get_mut(&key)
                        && entity.rows.remove(&component).is_some()
                    {
                        entity.removed.insert(component, tick);
                    }
                }
                StructuralChange::Added { .. } => {}
            }
        }
        for row in gathered.rows() {
            let entity =
                self.mirror.entry(row.key).or_insert_with(|| MirrorEntity::new(row.region, tick));
            entity.region = row.region;
            entity.rows.insert(row.component, (tick, row.bytes.to_vec()));
            entity.removed.remove(&row.component);
        }
    }

    /// Makes `region` relevant, with the document cut at `tick`, or not relevant, from
    /// `tick`; called once the gather of `tick` is absorbed and before the next is. Tells
    /// the client on `control` once it has joined.
    fn set_relevant(
        &mut self,
        region: RegionId,
        document: Option<RegionRelevance>,
        tick: Tick,
    ) -> Option<Control> {
        if document.is_some() == self.relevant.contains(&region) {
            return None;
        }
        if !self.joined {
            // Before the join the set only says which regions the full frame will hold.
            if document.is_some() {
                self.relevant.insert(region);
            } else {
                self.relevant.remove(&region);
            }
            return None;
        }
        let id = self.next_id();
        let change = match document {
            Some(document) => {
                self.relevant.insert(region);
                assert!(self.interest.regions.send(region, tick));
                RegionChange::Relevant(document)
            }
            None => {
                self.relevant.remove(&region);
                match self.interest.regions.leave(region, id) {
                    RegionLeft::Open => {
                        let leaving: Vec<StableKey> = self
                            .mirror
                            .iter()
                            .filter(|(_, entity)| entity.region == region)
                            .map(|(&key, _)| key)
                            .collect();
                        for key in leaving {
                            let unnamed = self.interest.unnamed.contains(&key);
                            if unnamed && self.drops_unnamed {
                                self.interest.unnamed.remove(&key);
                            } else if self.holds(key) || unnamed {
                                self.leave(key, region, tick, TombstoneCause::Left);
                            }
                        }
                    }
                    // The packer named none of its entities, and the client's unload takes
                    // what its load placed; its set stands until the leave is delivered.
                    RegionLeft::Unopened => {}
                    RegionLeft::NotRelevant => unreachable!("the model's sets agree"),
                }
                RegionChange::Irrelevant
            }
        };
        Some(Control::Region { id, tick, region, change })
    }

    fn set_claimed(&mut self, key: StableKey, claimed: bool) {
        if claimed {
            self.claimed.insert(key);
        } else {
            self.claimed.remove(&key);
        }
        self.interest.set_claimed(key, claimed);
    }

    /// The reliable channel reports message `id` delivered: if it is the leave of a region
    /// that left unopened, its set of departures ends and each of its entities is sent
    /// what became of it.
    fn delivered(&mut self, id: MessageSequence, tick: Tick) {
        if let Some((region, keys)) = self.interest.regions.delivered(id) {
            for key in keys {
                self.settle(key, region, tick);
            }
        }
    }

    /// The client's acknowledgement: a region it answers under its current stamp opens,
    /// its residents enter, and each entity of its set is sent what became of it.
    fn ready(&mut self, ready: ClientReady, tick: Tick) {
        if let ReadyOutcome::Opened(keys) = self.interest.regions.acknowledge(ready) {
            let residents: Vec<StableKey> = self
                .mirror
                .iter()
                .filter(|(_, entity)| entity.region == ready.region)
                .map(|(&key, _)| key)
                .collect();
            for key in residents {
                if !self.interest.regions.withholds(key) {
                    self.enter(key);
                }
            }
            for key in keys {
                self.settle(key, ready.region, tick);
            }
        }
    }

    /// The cut of a full frame at `tick`, for a join, a resync or a gather that started
    /// over: the interest is replaced by the frame's regions and the entities residing in
    /// them, in one call, and the frame names exactly those. `documents` holds each
    /// relevant region's document, cut at `tick`.
    fn resync(&mut self, tick: Tick, documents: BTreeMap<RegionId, RegionRelevance>) -> Control {
        let entering: Vec<(StableKey, bool)> = self
            .mirror
            .iter()
            .filter(|(_, entity)| self.relevant.contains(&entity.region))
            .map(|(&key, _)| (key, self.claimed.contains(&key)))
            .collect();
        let named = entering.len().min(self.cap);
        let past: Vec<StableKey> = entering[named..].iter().map(|&(key, _)| key).collect();
        let entering = entering.into_iter().take(named);
        self.interest.resync(tick, self.relevant.iter().copied(), entering);
        self.interest.unnamed.extend(past);
        self.joined = true;
        self.void = false;
        assert_eq!(documents.keys().copied().collect::<BTreeSet<_>>(), self.relevant);
        let mut spawns: Vec<WireSpawn> = self
            .interest
            .entities
            .iter()
            .map(|(&key, entity)| self.wire_spawn(key, entity.handle, entity.claimed))
            .collect();
        spawns.sort_by_key(|spawn| spawn.handle.index);
        let epoch = self.interest.epoch;
        Control::Full { tick, epoch, regions: documents.into_iter().collect(), spawns }
    }

    fn wire_spawn(&self, key: StableKey, handle: EntityHandle, claimed: bool) -> WireSpawn {
        let entity = &self.mirror[&key];
        let components = entity
            .rows
            .iter()
            .map(|(&component, (_, bytes))| ComponentData { component, bytes: bytes.clone() })
            .collect();
        let (net, origin) = match key {
            StableKey::Net(net) => (net, None),
            StableKey::Predicted(origin) => (self.binds[&origin], Some(origin)),
            StableKey::Placeholder(_) => unreachable!("a placeholder never leaves its world"),
        };
        WireSpawn { handle, net, origin, region: entity.region, claimed, components }
    }

    /// The packet for `tick`. Nothing of an entity a set of departures holds. For every
    /// other entity of the client's interest: a tombstone if one is owed, by key while
    /// nothing sent under its handle is acknowledged; else, while nothing of it is
    /// acknowledged whole, a spawn beside a move to its region and a removal of every
    /// component the mirror records as removed; else, for a claimed entity, an exact row of
    /// each of its components; else the rows changed and the components removed since its
    /// acknowledged tick. `None` while the mirror was replaced under the interest and the
    /// client's full frame is not cut.
    pub fn pack(&mut self, tick: Tick) -> Option<Packet> {
        if self.void {
            return None;
        }
        self.assert_sets_are_silent();
        // What the cap held unnamed enters as handles come free, in ascending key order.
        let waiting: Vec<StableKey> = self.interest.unnamed.iter().copied().collect();
        for key in waiting {
            let open = self.mirror.get(&key).is_some_and(|entity| self.opened(entity.region));
            if open && !self.interest.regions.withholds(key) {
                self.enter(key);
            }
        }
        let mut packet = Packet::new(self.sequence, tick, self.interest.epoch);
        let mut record = PacketRecord { sequence: self.sequence, tick, ..PacketRecord::default() };
        for (&key, entity) in &self.interest.entities {
            if self.interest.regions.withholds(key) {
                continue;
            }
            if let Some((rng, percent)) = &mut self.starve
                && !rng.chance(*percent)
            {
                continue;
            }
            let handle = entity.handle;
            if let Some(tombstone) = entity.tombstone {
                if entity.tombstone_by_key() {
                    packet.key_tombstones.push((key, tombstone));
                } else {
                    packet.tombstones.push((handle, tombstone));
                }
                record.tombstones.push((handle, tombstone));
                continue;
            }
            let mirror = &self.mirror[&key];
            let carried = match entity.acked {
                None => {
                    packet.spawns.push(self.wire_spawn(key, handle, entity.claimed));
                    packet.moves.push((handle, mirror.region));
                    // The client may hold a component the server removed while nothing
                    // of the entity was acknowledged; the spawn's upsert keeps it.
                    for &component in mirror.removed.keys() {
                        packet.removed.push((handle, component));
                    }
                    true
                }
                Some(acked) => {
                    let mut carried = entity.claimed;
                    for (&component, (changed, bytes)) in &mirror.rows {
                        if entity.claimed || changed.0 > acked.0 {
                            packet.rows.push(WireRow {
                                handle,
                                component,
                                tick: *changed,
                                exact: entity.claimed,
                                bytes: bytes.clone(),
                            });
                            carried = true;
                        }
                    }
                    for (&component, &at) in &mirror.removed {
                        if at.0 > acked.0 {
                            packet.removed.push((handle, component));
                            carried = true;
                        }
                    }
                    carried
                }
            };
            if carried {
                record.entities.push((handle, tick));
            }
        }
        self.interest.sent(record);
        self.sequence = self.sequence.next();
        Some(packet)
    }
}

// ---- The receiver ----

/// What the receiver did with what arrived.
#[derive(Clone, Copy, Default, Debug)]
pub struct ReceiverStats {
    pub staged: u32,
    /// Dropped for a tick not after the newest staged, or while a full frame is awaited.
    pub late: u32,
    /// Dropped whole as malformed.
    pub malformed: u32,
    /// Frames staged with region changes alone because one frame would have held two
    /// changes of one region; the packet that met them was dropped.
    pub split: u32,
    pub unknown_tombstones: u32,
    /// Tombstones staged by key.
    pub key_tombstones: u32,
    /// Datagrams dropped for the epoch of another full frame than the last staged.
    pub other_epoch: u32,
    /// Full frames staged while none was awaited.
    pub unasked_full: u32,
    /// Tables staged for a region the client was not sent, which its world drops.
    pub tables_dropped: u32,
    /// State datagrams that arrived while a full frame was awaited. Each is dropped, and
    /// each is one the client's clock observes: all it has to go by until the frame.
    pub heard_awaiting: u32,
}

/// `lactose-net`'s receiver for one connection on the network thread.
pub struct ReceiverModel {
    pub handles: ConnectionHandles,
    /// The key of each handle a staged `Left` tombstone released, with that tombstone,
    /// until a spawn reuses the handle's slot or a full frame clears the mirror: the hook
    /// may have kept the entity, and the server sends its next departure under the same
    /// handle (review r2, N1).
    released: BTreeMap<EntityHandle, (StableKey, Tombstone)>,
    pub slots: BTreeMap<StableKey, InterpolationSlot>,
    writer: InterpolationWriter,
    pub reader: InterpolationReader,
    newest: Option<Tick>,
    pub awaiting_full: bool,
    /// The epoch of the last full frame staged.
    pub epoch: Option<u8>,
    /// Whether a state datagram of another epoch is dropped: the rule, which a test
    /// unsets to show the run that needs it.
    pub keeps_epochs: bool,
    /// The asset table of each region the staged frames have sent, as the last of them
    /// left it: what the client's world holds once it has folded them, a table for a
    /// region it was not sent being dropped there.
    pub tables: BTreeMap<RegionId, VersionTable>,
    /// Region changes that arrived and are not yet in a staged frame, in arrival order.
    pending: VecDeque<(Tick, RegionId, RegionChange)>,
    /// Failures that arrived and are not yet in a staged frame, in arrival order.
    pending_failures: VecDeque<AssetFailureEvent>,
    sizes: BTreeMap<ComponentKey, usize>,
    ack: Option<AckField>,
    /// The frames staged and not yet handed to `app`.
    pub staged: Vec<StagedFrame>,
    pub stats: ReceiverStats,
}

impl ReceiverModel {
    pub fn new(sizes: BTreeMap<ComponentKey, usize>) -> Self {
        let (writer, reader) = InterpolationBuffer::split(1024);
        Self {
            handles: ConnectionHandles::new(),
            released: BTreeMap::new(),
            slots: BTreeMap::new(),
            writer,
            reader,
            newest: None,
            awaiting_full: true,
            epoch: None,
            keeps_epochs: true,
            tables: BTreeMap::new(),
            pending: VecDeque::new(),
            pending_failures: VecDeque::new(),
            sizes,
            ack: None,
            staged: Vec::new(),
            stats: ReceiverStats::default(),
        }
    }

    /// The key a tombstone under `handle` would despawn: the mirror's, or the key of a handle
    /// a staged `Left` tombstone released.
    pub fn resolves(&self, handle: EntityHandle) -> Option<StableKey> {
        self.handles.key_of(handle).or_else(|| self.released.get(&handle).map(|&(key, _)| key))
    }

    /// The acknowledgement field for the packets staged so far; `None` before the first,
    /// since a field always covers its `latest`.
    pub fn ack(&self) -> Option<AckField> {
        self.ack
    }

    /// A control message, in channel order; returns what to acknowledge on the reliable
    /// channel.
    pub fn control(&mut self, control: Control) -> Option<Upward> {
        match control {
            Control::Region { id, tick, region, change } => {
                self.pending.push_back((tick, region, change));
                Some(Upward::Delivered(id))
            }
            Control::Full { tick, epoch, regions, spawns } => {
                // Staged whether or not it was asked for: it replaces what the client
                // holds, and from now a state datagram must carry its epoch.
                self.stats.unasked_full += u32::from(!self.awaiting_full);
                self.awaiting_full = false;
                self.epoch = Some(epoch);
                self.tables.clear();
                self.handles.clear();
                self.released.clear();
                for (_, slot) in std::mem::take(&mut self.slots) {
                    self.writer.release(slot).expect("held");
                }
                let mut frame = StagedFrame::resync(tick);
                for (region, message) in regions {
                    frame.regions.insert(region, RegionChange::Relevant(message));
                }
                self.note_tables(&frame.regions);
                for spawn in &spawns {
                    self.handles.insert(spawn.handle, spawn.key()).expect("fresh handles");
                    self.stage_spawn(&mut frame, spawn);
                }
                frame.time_scale = Some(TimeScale::REAL_TIME);
                frame.acked_input = Some(tick);
                // Changes stamped at or before the full frame are in it.
                self.pending.retain(|&(stamp, _, _)| stamp.0 > tick.0);
                self.pending_failures.retain(|event| event.tick.0 > tick.0);
                self.newest = Some(tick);
                self.staged.push(frame);
                self.stats.staged += 1;
                None
            }
            Control::Failure(event) => {
                self.pending_failures.push_back(event);
                None
            }
        }
    }

    /// The client asks for a full frame: nothing is staged until one arrives.
    pub fn request_full(&mut self) {
        self.awaiting_full = true;
    }

    /// What the region changes of a staged frame leave of each region's table.
    fn note_tables(&mut self, regions: &BTreeMap<RegionId, RegionChange>) {
        for (&region, change) in regions {
            match change {
                RegionChange::Relevant(document) => {
                    self.tables.insert(region, document.assets.clone().unwrap_or_default());
                }
                RegionChange::Irrelevant => {
                    self.tables.remove(&region);
                }
                RegionChange::Assets(table) => match self.tables.get_mut(&region) {
                    Some(held) => *held = table.clone(),
                    None => self.stats.tables_dropped += 1,
                },
                RegionChange::Mode(_) => {}
            }
        }
    }

    fn resolve(handles: &ConnectionHandles, handle: EntityHandle) -> Result<StableKey> {
        handles.key_of(handle).ok_or_else(|| Error::new(ErrorKind::InvalidData, "no such handle"))
    }

    fn check_length(&self, component: ComponentKey, bytes: &[u8]) -> Result<()> {
        if self.sizes.get(&component) == Some(&bytes.len()) {
            Ok(())
        } else {
            Err(Error::new(ErrorKind::InvalidData, "a row of another length"))
        }
    }

    /// Checks everything `packet` carries against the handle mirror and the registry and
    /// returns the mirror as staging it would leave it, changing nothing.
    fn validate(&self, packet: &Packet) -> Result<ConnectionHandles> {
        let mut handles = self.handles.clone();
        for spawn in &packet.spawns {
            handles.insert(spawn.handle, spawn.key())?;
            for data in &spawn.components {
                self.check_length(data.component, &data.bytes)?;
            }
        }
        for row in &packet.rows {
            Self::resolve(&handles, row.handle)?;
            self.check_length(row.component, &row.bytes)?;
        }
        for &(handle, _) in packet.moves.iter() {
            Self::resolve(&handles, handle)?;
        }
        for &(handle, _) in packet.removed.iter() {
            Self::resolve(&handles, handle)?;
        }
        Ok(handles)
    }

    /// A datagram: staged whole as one frame, or dropped whole and not acknowledged.
    pub fn packet(&mut self, packet: &Packet) {
        self.stats.heard_awaiting += u32::from(self.awaiting_full);
        if self.keeps_epochs && self.epoch != Some(packet.epoch) {
            // Its handles are another table's.
            self.stats.other_epoch += 1;
            return;
        }
        let after_newest = self.newest.is_none_or(|newest| packet.tick.0 > newest.0);
        if self.awaiting_full || !after_newest {
            self.stats.late += 1;
            return;
        }
        // The region changes this frame takes: those stamped at or before it, in order,
        // up to a second change of one region.
        let mut regions = BTreeMap::new();
        let mut split = false;
        for (stamp, region, change) in &self.pending {
            if stamp.0 > packet.tick.0 {
                break;
            }
            if regions.contains_key(region) {
                split = true;
                break;
            }
            regions.insert(*region, change.clone());
        }
        if split {
            let mut frame = StagedFrame::new(packet.tick);
            self.pending.drain(..regions.len());
            self.note_tables(&regions);
            frame.regions = regions;
            self.newest = Some(packet.tick);
            self.staged.push(frame);
            self.stats.split += 1;
            return;
        }
        let Ok(mut handles) = self.validate(packet) else {
            self.stats.malformed += 1;
            return;
        };
        let mut frame = StagedFrame::new(packet.tick);
        self.pending.drain(..regions.len());
        self.note_tables(&regions);
        frame.regions = regions;
        while let Some(event) =
            self.pending_failures.pop_front_if(|event| event.tick <= packet.tick)
        {
            frame.failures.push(event);
        }
        for spawn in &packet.spawns {
            // The server reassigns a slot only once the tombstone it owed is acknowledged.
            self.released.retain(|released, _| released.index != spawn.handle.index);
            self.stage_spawn(&mut frame, spawn);
        }
        for &(handle, region) in &packet.moves {
            frame.moves.insert(Self::resolve(&handles, handle).expect("validated"), region);
        }
        for &(handle, component) in &packet.removed {
            frame.removed.insert((Self::resolve(&handles, handle).expect("validated"), component));
        }
        for row in &packet.rows {
            let key = Self::resolve(&handles, row.handle).expect("validated");
            assert!(frame.push_row(key, row.component, row.tick, row.exact, &row.bytes));
            if row.component == Position::KEY
                && let Some(&slot) = self.slots.get(&key)
            {
                self.writer.push(slot, state(row.tick, &row.bytes)).expect("held");
            }
        }
        for &(handle, tombstone) in &packet.tombstones {
            let key = match (handles.release(handle), self.released.get(&handle)) {
                (Some(key), _) => key,
                // A later tombstone under a handle a staged Left one released; a resend
                // of the one staged is ignored.
                (None, Some(&(key, staged))) if staged != tombstone => key,
                (None, _) => {
                    self.stats.unknown_tombstones += 1;
                    continue;
                }
            };
            if tombstone.cause == TombstoneCause::Left {
                self.released.insert(handle, (key, tombstone));
            } else {
                self.released.remove(&handle);
            }
            frame.despawns.insert(key, tombstone);
            if let Some(slot) = self.slots.remove(&key) {
                self.writer.release(slot).expect("held");
            }
        }
        for &(key, tombstone) in &packet.key_tombstones {
            // What the same tombstone would do under the handle the mirror holds for the
            // key, or under the one a staged Left tombstone released for it; with neither,
            // the tables are as they were. It is staged in every case, a resend too: the
            // hook's rule for a Left tombstone settles an entity a load has placed since.
            let held = handles.handle_of(key);
            let released = self
                .released
                .iter()
                .find(|&(_, &(named, _))| named == key)
                .map(|(&handle, _)| handle);
            if let Some(handle) = held {
                handles.release(handle);
            }
            if let Some(handle) = held.or(released) {
                if tombstone.cause == TombstoneCause::Left {
                    self.released.insert(handle, (key, tombstone));
                } else {
                    self.released.remove(&handle);
                }
            }
            frame.despawns.insert(key, tombstone);
            if let Some(slot) = self.slots.remove(&key) {
                self.writer.release(slot).expect("held");
            }
            self.stats.key_tombstones += 1;
        }
        self.handles = handles;
        self.newest = Some(packet.tick);
        self.ack = Some(AckField::received(self.ack, packet.sequence));
        self.staged.push(frame);
        self.stats.staged += 1;
    }

    /// Stages a spawn with its interpolation slot: none for a claimed entity, whose slot is
    /// released, else the slot it holds or a new one.
    fn stage_spawn(&mut self, frame: &mut StagedFrame, spawn: &WireSpawn) {
        let key = spawn.key();
        let slot = if spawn.claimed {
            if let Some(slot) = self.slots.remove(&key) {
                self.writer.release(slot).expect("held");
            }
            None
        } else {
            let slot = match self.slots.get(&key) {
                Some(&slot) => slot,
                None => self.writer.allocate().expect("far fewer entities than slots"),
            };
            self.slots.insert(key, slot);
            if let Some(position) = spawn.components.iter().find(|c| c.component == Position::KEY) {
                self.writer.push(slot, state(frame.tick, &position.bytes)).expect("held");
            }
            Some(slot)
        };
        let staged = StagedSpawn {
            origin: spawn.origin,
            region: spawn.region,
            slot,
            components: spawn.components.clone(),
        };
        frame.spawns.insert(spawn.net, staged);
    }
}

/// The interpolation state of a `Position` row.
fn state(tick: Tick, bytes: &[u8]) -> ReceivedState {
    let word = |at: usize| {
        Scalar::from_i32(i32::from_ne_bytes(bytes[at..at + 4].try_into().expect("four bytes")))
    };
    ReceivedState {
        tick,
        teleported: Tick(0),
        position: Vec3::new(word(0), word(4), Scalar::ZERO),
        rotation: Quat::IDENTITY,
        phase: ReceivedPhase::NONE,
    }
}

// ---- The whole: server, links, receiver, client ----

/// A change the script asks of the packer, applied after the next step's gather.
#[derive(Clone, Debug)]
pub enum Change {
    Relevant(RegionId, bool),
    Claimed(StableKey, bool),
    /// The client asks for a full frame.
    Resync,
    /// The server's gather starts over, as after a whole-world load: its next frame is
    /// full, the packer's mirror is replaced, and the client is owed a full frame it did
    /// not ask for.
    FullGather,
    /// The region's asset table is replaced.
    Assets(RegionId),
    /// The server's world stamped a failure in this tick.
    Failure(AssetFailure),
}

/// The rules of the packer and of the client's network half that a test may unset, to
/// show the run each is for.
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    /// A document is queued only if the interest still holds its region, unopened, under
    /// the stamp it was cut at, and a full frame only if no later one was cut for the
    /// connection; any other is dropped and counted.
    pub drop_stale_documents: bool,
    /// The client's network half drops a request for a full frame while one is awaited.
    pub one_request_awaited: bool,
    /// A table replaced after a region's cut is queued behind the region's `Relevant`,
    /// and one replaced after a full frame's cut behind that frame.
    pub changes_wait: bool,
    /// A request waits for `spacing` ticks after the cut of the last frame the client
    /// asked for. Unset, after the cut of the connection's last frame of any kind, an
    /// admission's and a gather's included.
    pub asked_frames_alone_are_spaced: bool,
    /// A connection whose request waits is sent its state datagrams until the frame's
    /// cut. Unset, it is sent none from the request's arrival.
    pub sent_until_the_cut: bool,
    /// The request that frames dropped unread cause is sent at the network half's first
    /// pass after the session reads again, and only if a full frame is still awaited.
    /// Unset, at the drop.
    pub asks_once_read: bool,
    /// The request owed for frames dropped unread goes only if a full frame is still
    /// awaited when the session reads again. Unset, it goes whatever was staged since.
    pub asks_only_if_awaited: bool,
    /// A gather's frame goes at once though a request of the connection waits out its
    /// spacing, and so answers it. Unset, the gather's frame waits with the request.
    pub a_gather_answers_at_once: bool,
    /// A gather's frame that answered a request is none the client asked for: the next
    /// request is spaced from the last frame that was. Unset, it counts as asked for.
    pub a_gathers_frame_does_not_count: bool,
}

impl Rules {
    pub const ALL: Self = Self {
        drop_stale_documents: true,
        one_request_awaited: true,
        changes_wait: true,
        asked_frames_alone_are_spaced: true,
        sent_until_the_cut: true,
        asks_once_read: true,
        asks_only_if_awaited: true,
        a_gather_answers_at_once: true,
        a_gathers_frame_does_not_count: true,
    };
}

/// What the harness keeps of a region sent to the client and not open, from the server's
/// world alone and not from the packer's mirror: who resided in it at the cut, and who of
/// them has left it since. It stands until the client's acknowledgement of that stamp
/// arrives, or the report of its leave's delivery, or a full frame.
#[derive(Debug)]
struct Watch {
    region: RegionId,
    stamp: Tick,
    cut: BTreeSet<StableKey>,
    gone: BTreeSet<StableKey>,
    leave: Option<MessageSequence>,
}

/// One server, one client, and the network between, stepped one server tick at a time.
pub struct Replication {
    pub server: Option<Simulation>,
    pub model: ServerModel,
    pub receiver: ReceiverModel,
    pub app: ClientApp,
    pub skipped: Skipped,
    layout: LayoutConfig,
    baselines: Baselines,
    pub link: LinkConfig,
    rng: Rng,
    down: Leg<Packet>,
    up: Leg<AckField>,
    control_down: Reliable<Control>,
    control_up: Reliable<Upward>,
    changes: Vec<Change>,
    /// The failures stamped since the cut of a full frame that is not queued, which go
    /// behind it.
    stamped: Vec<AssetFailureEvent>,
    /// While set, staged frames wait on the network thread instead of reaching `app`.
    pub hold: bool,
    /// While set, every datagram of the client's is lost: the server learns of nothing it
    /// sent by datagram, while the reliable channel still carries both ways.
    pub acks_lost: bool,
    held: Vec<StagedFrame>,
    /// The most frames that wait unread while `hold` is set, as `lactose-net`'s
    /// `MAX_FRAMES_UNREAD`: at one more, every frame that waits is dropped and the
    /// receiver awaits a full frame. No run sets one but those that hold a window.
    pub unread_cap: usize,
    /// How many frames were dropped unread.
    pub overrun: u32,
    /// Whether frames were dropped unread and the request for them has not been sent.
    owes_request: bool,
    /// How many ticks the client's replicated world runs behind the server.
    pub lag: u32,
    /// How many ticks a client's prediction world runs ahead of the server, less `lag`: what
    /// a frame states is then of a tick the client ran that long ago.
    pub lead: u32,
    /// Every frame handed to `app`.
    pub frames: Vec<Arc<StagedFrame>>,
    /// The replicated components of every claimed entity, by server tick.
    history: BTreeMap<Tick, BTreeMap<StableKey, BTreeSet<ComponentKey>>>,
    /// How many (frame, entity) pairs of exact rows were checked against `history`.
    pub whole_checks: u32,
    watches: Vec<Watch>,
    /// How many packets were checked against a region sent and not open.
    pub unopened_checks: u32,
    /// How many entities left a region between its document and its opening or the
    /// delivery of its leave, as the server's world showed it.
    pub departures_watched: u32,
    /// How many acknowledgements the server received that echoed no current stamp.
    pub stale_acknowledgements: u32,
    pub rules: Rules,
    /// The version of each region's asset table on the server, from zero.
    tables: BTreeMap<RegionId, u64>,
    /// The documents cut and not yet handed to the packer, each with the tick it arrives
    /// at, in the order of their cuts.
    late: Vec<(u32, Control)>,
    /// How many ticks a document takes from its cut to the packer, least and most: the
    /// background work that diffs it.
    pub doc_delay: (u32, u32),
    /// How many ticks a full frame that is wanted waits for its cut, least and most: a
    /// place in the join budget.
    pub cut_delay: (u32, u32),
    /// When the full frame that is wanted is cut.
    wanted: Option<u32>,
    /// Whether the frame that is wanted is one the client asked for: a request made it
    /// wanted, and no gather has started over since.
    asked: bool,
    /// Whether the frame that is wanted waits for the spacing.
    spaced: bool,
    /// How many ticks pass between the cuts of two frames the client asks for, as
    /// `lactose-net`'s `RESYNC_SPACING_TICKS`; the short runs set none.
    pub spacing: u32,
    /// The tick of the connection's last cut, and of the last one the client asked for.
    last_cut: Option<u32>,
    asked_cut: Option<u32>,
    /// The tick the client last staged a frame at, and the most ticks it has gone since
    /// its first without staging one; a test sets the second to zero where it starts to
    /// measure.
    last_staged: Option<u32>,
    pub longest_unstaged: u32,
    /// The most spawns a full frame's message holds, as the cap of a message's size: one
    /// that names more is not queued and is cut again.
    pub frame_cap: usize,
    /// How many times one full frame is cut again, as `lactose-net`'s
    /// `MAX_FULL_FRAME_RECUTS`: each time but the last without its farthest region, the
    /// last time of the player's own region alone.
    pub max_recuts: u32,
    /// How many times the frame that is wanted has been cut again, and the regions left
    /// out of it, which stay out until it is queued and then enter as any region does.
    recuts: u32,
    left_out: Vec<RegionId>,
    /// How many full frames were not queued for their size.
    pub too_large: u32,
    /// The regions of each cut, in the order of the cuts.
    pub cut_regions: Vec<BTreeSet<RegionId>>,
    /// Set when the player's own region alone did not fit: the connection has ended with
    /// `JoinEnded`, and nothing more is cut, queued or sent.
    pub join_ended: bool,
    /// Whether the next step's gather starts over.
    regather: bool,
    /// How many documents arrived stale: after their region left, was cut again or was
    /// replaced by a full frame, or, a full frame's, after a later one was cut.
    pub stale_docs: u32,
    /// How many requests for a full frame the client's network half dropped because one
    /// was awaited.
    pub requests_dropped: u32,
    /// How many full frames were cut.
    pub cuts: u32,
}

impl Replication {
    pub fn new(layout: LayoutConfig, entities: u64, relevant: &[RegionId], seed: u64) -> Self {
        let baselines = Baselines::default();
        let app = ClientApp::new(baselines.clone(), seed);
        Self {
            server: Some(server(layout, entities)),
            model: ServerModel::new(relevant, baselines.clone()),
            receiver: ReceiverModel::new(sizes(types().registry())),
            skipped: Arc::clone(&app.reports.skipped),
            app,
            layout,
            baselines,
            link: LinkConfig::PERFECT,
            rng: Rng::new(seed),
            down: Leg::new(),
            up: Leg::new(),
            control_down: Reliable::new(),
            control_up: Reliable::new(),
            changes: Vec::new(),
            stamped: Vec::new(),
            hold: false,
            acks_lost: false,
            held: Vec::new(),
            unread_cap: usize::MAX,
            overrun: 0,
            owes_request: false,
            lag: 2,
            lead: 0,
            frames: Vec::new(),
            history: BTreeMap::new(),
            whole_checks: 0,
            watches: Vec::new(),
            unopened_checks: 0,
            departures_watched: 0,
            stale_acknowledgements: 0,
            rules: Rules::ALL,
            tables: BTreeMap::new(),
            late: Vec::new(),
            doc_delay: (0, 0),
            cut_delay: (0, 0),
            wanted: None,
            asked: false,
            spaced: false,
            spacing: 0,
            last_cut: None,
            asked_cut: None,
            last_staged: None,
            longest_unstaged: 0,
            frame_cap: usize::MAX,
            max_recuts: 3,
            recuts: 0,
            left_out: Vec::new(),
            too_large: 0,
            cut_regions: Vec::new(),
            join_ended: false,
            regather: false,
            stale_docs: 0,
            requests_dropped: 0,
            cuts: 0,
        }
    }

    /// Cooks `baseline` for `region` on both ends, before the join.
    pub fn cook(&mut self, region: RegionId, baseline: Baseline) {
        assert!(!self.model.joined, "cooked before the join");
        self.baselines.cooked.insert(region, Arc::new(baseline));
        self.model.baselines = self.baselines.clone();
        self.app.baselines = self.baselines.clone();
    }

    pub fn world_mut(&mut self) -> &mut World {
        self.server.as_mut().expect("present between ticks").world_mut()
    }

    pub fn server(&self) -> &Simulation {
        self.server.as_ref().expect("present between ticks")
    }

    pub fn client(&self) -> &Simulation {
        self.app.simulation()
    }

    pub fn now(&self) -> u32 {
        self.server().tick().0
    }

    pub fn change(&mut self, change: Change) {
        self.changes.push(change);
    }

    pub fn rng(&mut self) -> &mut Rng {
        &mut self.rng
    }

    /// The document of `region` as the server's world holds it now, with the region's
    /// table as it now is.
    fn document(&self, region: RegionId) -> RegionRelevance {
        let mut document = document(self.server().world(), region, self.baselines.of(region));
        document.assets = Some(self.table(region));
        document
    }

    /// The asset table of `region` on the server: one asset, at the region's version.
    pub fn table(&self, region: RegionId) -> VersionTable {
        let version = 1 + self.tables.get(&region).copied().unwrap_or(0);
        let mut table = VersionTable::new();
        table
            .set(AssetId::from_bits(region.0), AssetVersion::from_bits(version).expect("not zero"));
        table
    }

    /// A draw between `least` and `most`, which takes nothing from the run's randomness
    /// when the two are equal, so a run that sets no delay is the run it was.
    fn between(&mut self, (least, most): (u32, u32)) -> u32 {
        if most <= least {
            return least;
        }
        least + u32::try_from(self.rng.below(u64::from(most - least) + 1)).expect("small")
    }

    /// The connection wants a full frame: a join or a gather that started over, or, with
    /// `asked`, the client's request. It is cut when its place comes. A request waits
    /// for the spacing and changes nothing for a connection that wants a frame already.
    /// A join's frame and a gather's are not delayed and do not count for the spacing,
    /// and a gather's answers a request that waits.
    fn want_full(&mut self, now: u32, asked: bool) {
        if asked {
            if self.wanted.is_none() {
                let counted = self.rules.asked_frames_alone_are_spaced;
                let last = if counted { self.asked_cut } else { self.last_cut };
                let free = last.map_or(0, |cut| cut + self.spacing);
                let at = now + self.between(self.cut_delay);
                (self.wanted, self.asked, self.spaced) = (Some(at.max(free)), true, free > at);
            }
            return;
        }
        if self.wanted.is_none() || (self.spaced && self.rules.a_gather_answers_at_once) {
            self.wanted = Some(now + self.between(self.cut_delay));
        }
        if self.rules.a_gathers_frame_does_not_count {
            self.asked = false;
        }
        self.spaced = false;
    }

    /// The home region of the model's player: the one no full frame goes out without.
    pub const OWN: RegionId = REGIONS[0];

    /// A full frame that does not fit its message is not queued. Its request is made
    /// again without the region farthest from the player's own, here the greatest, and
    /// the last time allowed with the player's own alone; if that does not fit, the
    /// connection ends. A region left out stays out until the frame is queued: it leaves
    /// the model's relevant set at the next cut, whose interest is the first without it.
    fn cut_again(&mut self, now: u32) {
        self.too_large += 1;
        let others: Vec<RegionId> = self
            .model
            .relevant
            .iter()
            .copied()
            .filter(|region| *region != Self::OWN && !self.left_out.contains(region))
            .collect();
        if others.is_empty() || self.recuts >= self.max_recuts {
            self.join_ended = true;
            return;
        }
        self.recuts += 1;
        let last = self.recuts == self.max_recuts;
        let leaving = if last { others } else { vec![*others.last().expect("not empty")] };
        self.left_out.extend(leaving);
        // The connection keeps its place: the cut is asked again at once.
        self.wanted = Some(now);
    }

    /// Whether the connection's full frame is cut and its documents not yet with the
    /// packer: nothing is queued for the connection, and nothing of its relevance
    /// changes, until the frame is queued.
    fn awaits_frame(&self) -> bool {
        let epoch = self.model.interest.epoch;
        self.late
            .iter()
            .any(|(_, late)| matches!(late, Control::Full { epoch: of, .. } if *of == epoch))
    }

    /// Whether the document of `region` under its current stamp is not yet with the
    /// packer.
    fn awaits_document(&self, region: RegionId) -> bool {
        let Some(state) = self.model.interest.regions.get(region) else { return false };
        // An open region has its document with it. One of the same stamp still in `late` is of
        // an entry in the tick of the full frame that opened it, and is dropped as it arrives.
        if state.open {
            return false;
        }
        self.late.iter().any(|(_, late)| {
            matches!(late, Control::Region { region: of, tick, .. }
                if *of == region && *tick == state.stamp)
        })
    }

    /// A message whose documents `app` is still diffing: it reaches the packer when they
    /// are done.
    fn await_documents(&mut self, now: u32, control: Control) {
        let wait = self.between(self.doc_delay);
        if wait == 0 {
            self.documents_arrived(now, control);
        } else {
            self.late.push((now + wait, control));
        }
    }

    /// The documents that reach the packer at `now`, in the order of their cuts.
    fn documents_due(&mut self, now: u32) {
        let (due, later): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.late).into_iter().partition(|&(at, _)| at <= now);
        self.late = later;
        for (_, control) in due {
            self.documents_arrived(now, control);
        }
    }

    /// The one rule of a document that arrives: it is queued only if the interest still
    /// holds its region, unopened, under the stamp it was cut at, or, for a full frame,
    /// only if no later one was cut. What changed in its regions since the cut is queued
    /// behind it.
    fn documents_arrived(&mut self, now: u32, control: Control) {
        let current = match &control {
            Control::Region { region, tick, .. } => {
                let state = self.model.interest.regions.get(*region);
                state.is_some_and(|state| state.stamp == *tick && !state.open)
            }
            Control::Full { epoch, .. } => *epoch == self.model.interest.epoch,
            Control::Failure(_) => unreachable!("a failure waits for no document"),
        };
        if !current {
            self.stale_docs += 1;
            if self.rules.drop_stale_documents {
                return;
            }
        }
        if let Control::Full { spawns, .. } = &control
            && current
        {
            if spawns.len() > self.frame_cap {
                self.cut_again(now);
                return;
            }
            // Queued: what was left out of it enters as any region does, ahead of what
            // the script asked meanwhile. The packer decides a region's relevance once a
            // gathered frame: of the changes of one region that waited, the last stands.
            // Applied one after another they made a region enter, leave and enter in
            // one tick, and queued two documents of one stamp.
            self.recuts = 0;
            let entering = std::mem::take(&mut self.left_out);
            let mut changes: Vec<Change> =
                entering.into_iter().map(|region| Change::Relevant(region, true)).collect();
            for change in std::mem::take(&mut self.changes) {
                if let Change::Relevant(region, _) = &change {
                    let region = *region;
                    changes.retain(|earlier| {
                        !matches!(earlier, Change::Relevant(other, _) if *other == region)
                    });
                }
                changes.push(change);
            }
            self.changes = changes;
        }
        let documents = control.documents();
        let full = matches!(control, Control::Full { .. });
        self.control_down.send(now, control, &self.link, &mut self.rng);
        if full {
            for event in std::mem::take(&mut self.stamped) {
                self.control_down.send(now, Control::Failure(event), &self.link, &mut self.rng);
            }
        }
        if self.rules.changes_wait {
            for (region, stated) in documents {
                if self.table(region) != stated {
                    let assets = self.assets(region, Tick(now));
                    self.control_down.send(now, assets, &self.link, &mut self.rng);
                }
            }
        }
    }

    /// The message that replaces the client's table of `region` with the server's.
    fn assets(&mut self, region: RegionId, tick: Tick) -> Control {
        let change = RegionChange::Assets(self.table(region));
        Control::Region { id: self.model.next_id(), tick, region, change }
    }

    fn residents(&self, region: RegionId) -> BTreeSet<StableKey> {
        let world = self.server().world();
        self.model
            .mirror
            .keys()
            .copied()
            .filter(|&key| world.region_of(key) == Some(region))
            .collect()
    }

    /// One server tick: the step and its gather into the mirror; the script's changes,
    /// each new region's document cut now; what the server received; the packet; what
    /// the client received; its frames handed to `app`; the client's replicated world
    /// stepped to `lag` ticks behind, and `lead` ahead; what it sends back.
    pub fn tick(&mut self, executor: &Executor) {
        let mut server = self.server.take().expect("present between ticks");
        if std::mem::take(&mut self.regather) {
            *gather_state(&mut server).expect("setup inserted it") = GatherState::new();
        }
        server = executor.block_on(server.step(executor, TickInput::default())).expect("a step");
        server = executor.block_on(server.run_passes(executor)).expect("the passes");
        let gathered = gather_state(&mut server).expect("setup inserted it").take();
        let tick = server.tick();
        let now = tick.0;
        self.model.absorb(&gathered);
        let rows = replicated_rows(server.world());
        self.server = Some(server);
        let world = self.server.as_ref().expect("just put back").world();
        for watch in &mut self.watches {
            for &key in &watch.cut {
                if world.region_of(key) != Some(watch.region) && watch.gone.insert(key) {
                    self.departures_watched += 1;
                }
            }
        }

        if self.join_ended {
            return;
        }
        if self.model.void || !self.model.joined {
            self.want_full(now, false);
        }
        // Between the cut of the connection's full frame and the queueing of the frame
        // nothing of its relevance changes: what the script asks waits, through every
        // cut of a frame that is cut again.
        let held = self.awaits_frame() || self.recuts > 0;
        let mut waiting = Vec::new();
        for change in std::mem::take(&mut self.changes) {
            let control = match change {
                Change::Relevant(..) if held => {
                    waiting.push(change);
                    None
                }
                Change::Relevant(region, true) => {
                    let document = self.document(region);
                    let control = self.model.set_relevant(region, Some(document), tick);
                    if let Some(control) = control {
                        let cut = self.residents(region);
                        let gone = BTreeSet::new();
                        self.watches.push(Watch { region, stamp: tick, cut, gone, leave: None });
                        self.await_documents(now, control);
                    }
                    None
                }
                Change::Relevant(region, false) => {
                    let control = self.model.set_relevant(region, None, tick);
                    if let Some(Control::Region { id, .. }) = &control {
                        for watch in &mut self.watches {
                            if watch.region == region && watch.leave.is_none() {
                                watch.leave = Some(*id);
                            }
                        }
                    }
                    control
                }
                Change::Claimed(key, claimed) => {
                    self.model.set_claimed(key, claimed);
                    None
                }
                Change::Resync => {
                    self.ask_resync(now);
                    None
                }
                Change::FullGather => {
                    self.regather = true;
                    None
                }
                Change::Assets(region) => {
                    *self.tables.entry(region).or_default() += 1;
                    // To a client that was sent the region, and behind the region's
                    // `Relevant` and the connection's full frame if either is not queued.
                    let sent =
                        self.model.joined && self.model.interest.regions.get(region).is_some();
                    let waits = held || self.awaits_document(region);
                    let queued = sent && !(waits && self.rules.changes_wait);
                    queued.then(|| self.assets(region, tick))
                }
                Change::Failure(failure) => {
                    // One message to a client whose first full frame is cut, behind the
                    // frame if it is not queued; an earlier failure is not sent.
                    let event = AssetFailureEvent { tick, failure };
                    if held {
                        self.stamped.push(event);
                        None
                    } else {
                        self.model.joined.then_some(Control::Failure(event))
                    }
                }
            };
            if let Some(control) = control {
                self.control_down.send(now, control, &self.link, &mut self.rng);
            }
        }
        waiting.append(&mut self.changes);
        self.changes = waiting;
        for ack in self.up.due(now) {
            self.model.interest.acknowledge(ack);
        }
        for message in self.control_up.due(now) {
            match message {
                Upward::Delivered(id) => {
                    self.watches.retain(|watch| watch.leave != Some(id));
                    self.model.delivered(id, tick);
                }
                Upward::Ready(ready) => {
                    let current = self.model.interest.regions.get(ready.region);
                    if current.is_none_or(|state| state.stamp != ready.tick) {
                        self.stale_acknowledgements += 1;
                    }
                    self.watches.retain(|watch| {
                        watch.leave.is_some()
                            || watch.region != ready.region
                            || watch.stamp != ready.tick
                    });
                    self.model.ready(ready, tick);
                }
                Upward::Resync => self.want_full(now, true),
            }
        }
        if self.wanted.is_some_and(|at| at <= now) {
            self.wanted = None;
            self.last_cut = Some(now);
            // A frame cut again for its size is the frame it was: asked for or not.
            if self.asked {
                self.asked_cut = Some(now);
            }
            self.spaced = false;
            for region in &self.left_out {
                self.model.relevant.remove(region);
            }
            self.cut_regions.push(self.model.relevant.clone());
            let regions: Vec<RegionId> = self.model.relevant.iter().copied().collect();
            let documents =
                regions.into_iter().map(|region| (region, self.document(region))).collect();
            let full = self.model.resync(tick, documents);
            self.cuts += 1;
            self.watches.clear();
            // What was stamped by the cut is not sent after the frame.
            self.stamped.clear();
            self.await_documents(now, full);
        }
        self.documents_due(now);
        let mut claimed = BTreeMap::new();
        for ((key, component), _) in rows {
            if self.model.claimed.contains(&key) {
                claimed.entry(key).or_insert_with(BTreeSet::new).insert(component);
            }
        }
        self.history.insert(tick, claimed);
        self.model.assert_owed_tombstones_follow();
        let silent = !self.rules.sent_until_the_cut && self.wanted.is_some();
        if !silent && let Some(packet) = self.model.pack(tick) {
            self.check_unopened(&packet);
            self.down.send(now, packet, &self.link, &mut self.rng);
        }

        for control in self.control_down.due(now) {
            if let Some(upward) = self.receiver.control(control) {
                self.control_up.send(now, upward, &self.link, &mut self.rng);
            }
        }
        for packet in self.down.due(now) {
            self.receiver.packet(&packet);
        }
        if let Some(ack) = self.receiver.ack()
            && !self.acks_lost
        {
            self.up.send(now, ack, &self.link, &mut self.rng);
        }
        let staged = std::mem::take(&mut self.receiver.staged);
        for frame in &staged {
            self.check_whole(frame);
        }
        if !staged.is_empty() {
            self.last_staged = Some(now);
        }
        if let Some(last) = self.last_staged {
            self.longest_unstaged = self.longest_unstaged.max(now - last);
        }
        self.held.extend(staged);
        if self.hold && self.held.len() > self.unread_cap {
            // Nobody reads. The frames that wait are dropped, and from here the receiver
            // awaits a full frame, which replaces what they would have built.
            self.overrun += u32::try_from(self.held.len()).expect("small");
            self.held.clear();
            self.receiver.request_full();
            if self.rules.asks_once_read {
                self.owes_request = true;
            } else {
                self.control_up.send(now, Upward::Resync, &self.link, &mut self.rng);
            }
        }
        if !self.hold {
            // The session read: the request owed goes now, unless a frame the server
            // sent unasked has ended the wait meanwhile.
            let awaited = self.receiver.awaiting_full || !self.rules.asks_only_if_awaited;
            if std::mem::take(&mut self.owes_request) && awaited {
                self.control_up.send(now, Upward::Resync, &self.link, &mut self.rng);
            }
            self.hand_over();
        }
        self.step_client(executor, (now + self.lead).saturating_sub(self.lag));
    }

    /// Sends `upward` to the server on the reliable channel, as a client that is not this
    /// model's might.
    pub fn send_up(&mut self, upward: Upward) {
        let now = self.now();
        self.control_up.send(now, upward, &self.link, &mut self.rng);
    }

    /// The client asks for a full frame, and nothing is staged until one arrives. Its
    /// network half drops the request while one is awaited.
    fn ask_resync(&mut self, now: u32) {
        if self.receiver.awaiting_full && self.rules.one_request_awaited {
            self.requests_dropped += 1;
            return;
        }
        self.receiver.request_full();
        self.control_up.send(now, Upward::Resync, &self.link, &mut self.rng);
    }

    /// The plan's two rules for a region sent and not open, checked against the server's
    /// world and the harness's own record of who was there at the cut: the packet names no
    /// entity residing in a region the client has not acknowledged, by a spawn, a move, a
    /// row or a removal; and it names nothing at all, a tombstone included, of an entity
    /// that has left such a region since its document, wherever that entity is now.
    fn check_unopened(&mut self, packet: &Packet) {
        if self.watches.is_empty() {
            return;
        }
        let world = self.server().world();
        let handles = &self.model.interest.handles;
        let of = |handle: EntityHandle| handles.key_of(handle).expect("a handle of the table");
        let mut stated: BTreeSet<StableKey> = packet.spawns.iter().map(WireSpawn::key).collect();
        stated.extend(packet.moves.iter().map(|&(handle, _)| of(handle)));
        stated.extend(packet.removed.iter().map(|&(handle, _)| of(handle)));
        stated.extend(packet.rows.iter().map(|row| of(row.handle)));
        let mut named = stated.clone();
        named.extend(packet.tombstones.iter().map(|&(handle, _)| of(handle)));
        named.extend(packet.key_tombstones.iter().map(|&(key, _)| key));
        for watch in &self.watches {
            if watch.leave.is_none() {
                for &key in &stated {
                    assert_ne!(
                        world.region_of(key),
                        Some(watch.region),
                        "{key:?} is named in {:?}, sent at {:?} and not acknowledged",
                        watch.region,
                        watch.stamp
                    );
                }
            }
            for key in &watch.gone {
                assert!(!named.contains(key), "{key:?} left {watch:?} and is named");
            }
        }
        self.unopened_checks += 1;
    }

    /// Every frame holding an exact row of an entity holds one of each replicated
    /// component the server's entity had at the frame's tick.
    fn check_whole(&mut self, frame: &StagedFrame) {
        let mut exact: BTreeMap<StableKey, BTreeSet<ComponentKey>> = BTreeMap::new();
        for row in frame.rows().filter(|row| row.exact) {
            exact.entry(row.key).or_default().insert(row.component);
        }
        for (key, components) in exact {
            let server = &self.history[&frame.tick][&key];
            assert_eq!(&components, server, "{key:?} in the frame for {:?}", frame.tick);
            self.whole_checks += 1;
        }
    }

    /// Hands every held frame to `app`: the first, a full frame, builds the client at its
    /// tick.
    fn hand_over(&mut self) {
        for frame in std::mem::take(&mut self.held) {
            let frame = Arc::new(frame);
            if self.app.client.is_none() {
                assert!(frame.full, "the first frame is the join's");
                self.app.build(frame.tick, self.layout);
            }
            self.app.hand(Arc::clone(&frame));
            self.frames.push(frame);
        }
    }

    /// Steps the client's replicated world to `through`, each step folding the frames
    /// due at its tick, and sends what its `app` answers: an acknowledgement of each
    /// region it loaded, and a resync request for a load it refused.
    pub fn step_client(&mut self, executor: &Executor, through: u32) {
        self.app.step(executor, through);
        let now = self.now();
        for upward in std::mem::take(&mut self.app.outbox) {
            match upward {
                Upward::Resync => self.ask_resync(now),
                other => self.control_up.send(now, other, &self.link, &mut self.rng),
            }
        }
    }

    /// The client's world equals the server's in the relevant regions: the same regions
    /// loaded, each from its current document and acknowledged; the same replicated rows;
    /// no set of departures standing; the handle mirrors equal; every unclaimed entity
    /// presented through a slot holding a state, every claimed one through none. No load
    /// was refused but for an entity the client still held elsewhere, and no spawn or
    /// move was refused for a region whose load was pending.
    pub fn assert_converged(&self, what: &str) {
        let server = self.server().world();
        let client = self.client().world();
        let relevant = &self.model.relevant;
        assert_eq!(self.app.load_failures, 0, "{what}: every region load the frames asked for");
        assert_eq!(self.app.pending_refusals, 0, "{what}: nothing named in a pending region");
        assert_eq!(&client.regions().collect::<BTreeSet<_>>(), relevant, "{what}: regions");
        let regions = &self.model.interest.regions;
        for &region in relevant {
            let state = regions.get(region).expect("relevant");
            assert!(state.open && state.ready, "{what}: {region:?} is {state:?}");
            assert_eq!(self.app.loaded.get(&region), Some(&state.stamp), "{what}: {region:?}");
            let table = self.receiver.tables.get(&region);
            assert_eq!(table, Some(&self.table(region)), "{what}: the table of {region:?}");
        }
        assert!(self.late.is_empty() && self.wanted.is_none(), "{what}: documents still awaited");
        assert!(regions.sets().is_empty(), "{what}: {:?} still stand", regions.sets());
        assert!(self.watches.is_empty(), "{what}: {:?} still watched", self.watches);
        let expected = rows_in(server, relevant);
        let held = replicated_rows(client);
        if held != expected {
            let missing: Vec<_> = expected.keys().filter(|k| !held.contains_key(k)).collect();
            let extra: Vec<_> = held.keys().filter(|k| !expected.contains_key(k)).collect();
            let differ: Vec<_> =
                held.iter().filter(|(k, v)| expected.get(k).is_some_and(|e| e != *v)).collect();
            panic!("{what}: missing {missing:?}, extra {extra:?}, differing {differ:?}");
        }
        let interest = &self.model.interest;
        assert!(interest.entities.values().all(|e| e.tombstone.is_none() && e.acked.is_some()));
        let table: Vec<_> = interest.handles.iter().collect();
        let mirror: Vec<_> = self.receiver.handles.iter().collect();
        assert_eq!(mirror, table, "{what}: handles");
        let keys: BTreeSet<StableKey> = held.keys().map(|&(key, _)| key).collect();
        if self.app.kind == WorldKind::Prediction {
            // It holds no `RemoteSlot`: it presents what is claimed.
            return;
        }
        let mut unclaimed = 0;
        for &key in &keys {
            let slot = client.get::<RemoteSlot>(key).map(|remote| remote.slot);
            assert_eq!(slot.is_none(), self.model.claimed.contains(&key), "{what}: {key:?}");
            if let Some(slot) = slot {
                assert_eq!(self.receiver.slots.get(&key), Some(&slot), "{what}: {key:?}");
                let sample = self.receiver.reader.sample(slot, at_tick(self.now()));
                assert_ne!(sample, lactose_net_host::interpolation::RemoteSample::MISSING);
                unclaimed += 1;
            }
        }
        assert_eq!(self.receiver.slots.len(), unclaimed, "{what}: slots");
    }
}

pub fn at_tick(tick: u32) -> lactose_net_host::interpolation::PresentationTime {
    lactose_net_host::interpolation::PresentationTime { tick: Tick(tick), fraction: 0 }
}

// ---- The scripts ----

/// One script step on the server between runs: a few writes, additions, removals, moves
/// and despawns of random live entities, and now and then a spawn.
pub fn churn(world: &mut World, rng: &mut Rng, next: &mut u64) {
    for _ in 0..3 {
        let target = key(1 + rng.below(*next - 1));
        if !world.contains(target) {
            continue;
        }
        let value = rng.below(1000);
        match rng.below(14) {
            0 | 1 => world.insert(target, Health(i32::try_from(value).expect("small"))).map(drop),
            2 => world.insert(target, Status(u32::try_from(value).expect("small"))).map(drop),
            3 => world.remove::<Status>(target).map(drop),
            4 => world.insert(target, Marked).map(drop),
            5 => world.remove::<Marked>(target).map(drop),
            6 => world.remove::<Health>(target).map(drop),
            7..=9 => {
                let to = REGIONS[usize::try_from(value % 4).expect("small")];
                if world.region_of(target) == Some(to) {
                    Ok(())
                } else {
                    world.move_to_region(target, to)
                }
            }
            10 => world.despawn(target),
            _ => Ok(()),
        }
        .expect("a live entity takes every change");
    }
    if rng.chance(25) {
        spawn_entity(world, *next);
        *next += 1;
    }
}

/// Toggles the relevance of one of the regions after the first but those `fixed`, and the
/// claim of a random entity, now and then.
pub fn change_interest(
    replication: &mut Replication,
    rng: &mut Rng,
    next: u64,
    fixed: &[RegionId],
) {
    if rng.chance(4) {
        let region = REGIONS[1 + usize::try_from(rng.below(3)).expect("small")];
        if !fixed.contains(&region) {
            let relevant = !replication.model.relevant.contains(&region);
            replication.change(Change::Relevant(region, relevant));
        }
    }
    if rng.chance(4) {
        let target = key(1 + rng.below(next - 1));
        let claimed = !replication.model.claimed.contains(&target);
        replication.change(Change::Claimed(target, claimed));
    }
}

/// Cooked entities in [`CookedChurn::REGION`] for the convergence scenarios (review r2: a
/// scenario without them never reaches a `Left` tombstone the hook skips). Their rows
/// change; in `window` the region leaves the client's interest for short spells, and they
/// depart, destroyed or moved to a third or fourth region the packer does not name, where a
/// tombstone of them would reach the client: always while one is owed, at the window's end,
/// and rarely else. One moved away often comes back, within a round trip or later
/// (review r3, N6).
///
/// Two gates date from milestone 3, whose rules let a region's load meet a departure
/// (the gap its README stated): the first departure fixes the region's relevance from
/// then on, and an entity departs only when its departure reaches the client whatever
/// the link does. Under milestone 4's rules neither is needed to converge, which the
/// run with `gated` unset shows; they stay for the run that counts the entities that
/// came back with their cooked rows, which they make common.
pub struct CookedChurn {
    pub keys: Vec<StableKey>,
    window: Range<u32>,
    /// Whether the two gates of milestone 3 apply.
    pub gated: bool,
    pub frozen: bool,
    pub departures: u32,
    pub returns: u32,
    returned: BTreeSet<StableKey>,
    /// Each key's region on the server from each tick on, `None` once destroyed.
    history: BTreeMap<StableKey, Vec<(Tick, Option<RegionId>)>>,
}

impl CookedChurn {
    pub const REGION: RegionId = REGIONS[1];

    /// Cooks the region with three entities and spawns them on the server; before the join.
    pub fn new(replication: &mut Replication, window: Range<u32>) -> Self {
        let keys: Vec<StableKey> = (0..3_u8)
            .map(|n| cooked_net_id(AuthoredGuid([7; 16]), AuthoredGuid([10 + n; 16]), &[]))
            .map(StableKey::Net)
            .collect();
        let at = |n: usize| Position { x: i32::try_from(n).expect("small"), y: 5 };
        let rows = keys.iter().enumerate().map(|(n, &key)| {
            let StableKey::Net(id) = key else { unreachable!("cooked keys are net keys") };
            BaselineRow { id, components: vec![data(at(n)), data(Health(5)), data(Mover(0))] }
        });
        let baseline = Baseline::from_rows(
            AssetSet::new(),
            schemas(types().registry()),
            rows.collect::<Vec<_>>(),
        );
        replication.cook(Self::REGION, baseline.expect("a cooked baseline"));
        for (n, &key) in keys.iter().enumerate() {
            let world = replication.world_mut();
            world.spawn(key, Self::REGION, (at(n), Health(5), Mover(0))).expect("spawn");
        }
        let history = keys.iter().map(|&key| (key, vec![(Tick(0), Some(Self::REGION))])).collect();
        Self {
            keys,
            window,
            gated: true,
            frozen: false,
            departures: 0,
            returns: 0,
            returned: BTreeSet::new(),
            history,
        }
    }

    /// The regions whose relevance stays as it is.
    pub fn fixed(&self) -> &'static [RegionId] {
        if self.frozen { &[Self::REGION] } else { &[] }
    }

    /// One tick's churn, before the tick and before `change_interest`.
    pub fn step(&mut self, replication: &mut Replication, rng: &mut Rng, n: u32) {
        let key = self.keys[usize::try_from(rng.below(3)).expect("small")];
        let value = rng.below(1000);
        let world = replication.world_mut();
        if rng.chance(20) && world.contains(key) {
            match value % 3 {
                0 => world.insert(key, Health(i32::try_from(value).expect("small"))).map(drop),
                1 => world.insert(key, Status(u32::try_from(value).expect("small"))).map(drop),
                _ => world.remove::<Status>(key).map(drop),
            }
            .expect("a live entity takes every change");
        }
        if !self.window.contains(&n) {
            return;
        }
        // A departure while the entity owes a tombstone is the case of review r2, N1: the
        // client may have kept the entity for a Left tombstone the departure must replace.
        // Short gaps in the region's relevance make that state common; the window's last
        // ticks make sure every entity departs. One that came back stays, mostly.
        let owes =
            replication.model.interest.entities.get(&key).is_some_and(|e| e.tombstone.is_some());
        let late = n + 30 >= self.window.end;
        let forced = (owes || late) && !self.returned.contains(&key);
        if (forced || rng.chance(1))
            && replication.server().world().region_of(key) == Some(Self::REGION)
            && (!self.gated || Self::reaches(replication, key))
        {
            // Into a region the packer does not name, so the client holds the entity only
            // in this one, which keeps `assert_cooked_rows` exact.
            let to = REGIONS[2 + usize::from(value % 3 == 2)];
            let named = replication.model.opened(to);
            let world = replication.world_mut();
            let destroyed = value.is_multiple_of(3) || named;
            if destroyed { world.despawn(key) } else { world.move_to_region(key, to) }
                .expect("a live entity departs");
            self.record(replication, key, (!destroyed).then_some(to));
            self.departures += 1;
            self.frozen = self.gated;
        }
        // Back into the region, where the tombstone owed must follow it (review r3, N5).
        let away = replication.server().world().region_of(key).is_some_and(|r| r != Self::REGION);
        if away && replication.model.opened(Self::REGION) && rng.chance(50) {
            let world = replication.world_mut();
            world.move_to_region(key, Self::REGION).expect("a live entity moves back");
            self.record(replication, key, Some(Self::REGION));
            self.returns += 1;
            self.returned.insert(key);
        }
        let relevant = replication.model.relevant.contains(&Self::REGION);
        if !self.frozen && rng.chance(if relevant { 5 } else { 50 }) {
            replication.change(Change::Relevant(Self::REGION, !relevant));
        }
    }

    /// Records a structural change of `key`, which the next tick gathers.
    fn record(&mut self, replication: &Replication, key: StableKey, region: Option<RegionId>) {
        let tick = Tick(replication.server().tick().0 + 1);
        self.history.get_mut(&key).expect("a cooked key").push((tick, region));
    }

    /// Where the server had `key` at `tick`.
    fn region_at(&self, key: StableKey, tick: Tick) -> Option<RegionId> {
        let history = &self.history[&key];
        history.iter().rev().find(|&&(from, _)| from <= tick).and_then(|&(_, region)| region)
    }

    /// The rows `Replication::assert_converged` does not compare (review r3, N6): a cooked
    /// entity the server has in the region carries the unreplicated `Mover` on the client,
    /// which only the region's load gives it, unless its departure reached the client (it
    /// staged a `Left` tombstone naming another region, where the server had the entity at
    /// the tick of the packet that carried it) and the entity came back by its re-entry
    /// spawn, with its replicated components alone. A tombstone naming a region the entity
    /// had already left when it was sent counts against the packer. Returns how many
    /// entities that moved away and back it checked.
    pub fn assert_cooked_rows(&self, replication: &Replication, what: &str) -> u32 {
        let server = replication.server().world();
        let client = replication.client().world();
        let mut returned = 0;
        for &key in &self.keys {
            let departed = replication.frames.iter().any(|frame| {
                frame.despawns.get(&key).is_some_and(|tombstone| {
                    tombstone.region != Self::REGION
                        && self.region_at(key, frame.tick) == Some(tombstone.region)
                })
            });
            if departed || server.region_of(key) != Some(Self::REGION) || !client.contains(key) {
                continue;
            }
            assert!(client.get::<Mover>(key).is_some(), "{what}: {key:?} lost its cooked row");
            returned += u32::from(self.returned.contains(&key));
        }
        returned
    }

    /// Whether a departure of `key` now reaches the client whatever the link does: the
    /// packer names the region, so the region's last load is staged before anything sent
    /// from now on; the client resolves the handle the packer holds the entity under; and
    /// no full frame is awaited.
    fn reaches(replication: &Replication, key: StableKey) -> bool {
        let model = &replication.model;
        let resolves = model
            .interest
            .entities
            .get(&key)
            .is_some_and(|entity| replication.receiver.resolves(entity.handle) == Some(key));
        model.opened(Self::REGION) && resolves && !replication.receiver.awaiting_full
    }
}

/// A replication of `entities`, each keyed by its number and spawned in its region,
/// joined and settled with `relevant` relevant over a perfect link, the client one tick
/// behind and its store answering at once.
pub fn settled(entities: &[(u64, RegionId)], relevant: &[RegionId]) -> (Replication, Executor) {
    settled_in(WorldKind::Client, entities, relevant)
}

/// [`settled`], the client's world being its `kind`.
pub fn settled_in(
    kind: WorldKind,
    entities: &[(u64, RegionId)],
    relevant: &[RegionId],
) -> (Replication, Executor) {
    let executor = executor(1);
    let mut replication = Replication::new(LayoutConfig::default(), 0, relevant, 9);
    replication.app.kind = kind;
    replication.lag = 1;
    for &(n, region) in entities {
        let at = i32::try_from(n).expect("small");
        replication
            .world_mut()
            .spawn(key(n), region, (Position { x: at, y: 0 }, Health(at)))
            .expect("a fresh key");
    }
    for _ in 0..12 {
        replication.tick(&executor);
    }
    replication.assert_converged("settled");
    (replication, executor)
}

/// Stops every mover and lets the link settle, so the client catches up.
pub fn calm(replication: &mut Replication, executor: &Executor, next: u64) {
    let world = replication.world_mut();
    for n in 1..next {
        if world.contains(key(n)) {
            let _ = world.remove::<Mover>(key(n)).unwrap();
        }
    }
    replication.link = LinkConfig::PERFECT;
    for _ in 0..40 {
        replication.tick(executor);
    }
}
