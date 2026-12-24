//! What the integration tests share: a game with replicated and unreplicated components
//! and a server system that writes them, the server and client builds `app` writes, the
//! crate's client hook with its reports kept, the README's fold, a packer
//! that turns gathered frames into staged frames for one client that sees everything, and
//! the helpers.

#![allow(dead_code, reason = "each test file uses part of the shared module")]

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU64;
use std::sync::{Arc, Mutex};

use lactose_asset_api::AssetSet;
use lactose_bundle::{Baseline, BaselineRow, ComponentData, ComponentSchema, Overlay};
use lactose_core::{
    ComponentKey, Error, ErrorKind, NetId, PlayerId, PredictionKey, Result, StableKey, Tick, xxh64,
};
use lactose_ecs::{
    Executor, LayoutConfig, Mut, RegionConfig, RegionId, RegionMode, StructuralChange, World,
    WorldKind, system,
};
use lactose_net_api::{
    FrameEntry, InterpolationSlot, OverlayPayload, RegionChange, RegionRelevance, RemoteSlot,
    ReplicatedHook, StagedFrame, StagedInbox, StagedSpawn, StagingFrame, Tombstone, TombstoneCause,
    Unapplied, UnappliedReason, gather_state,
};
use lactose_reflect::{Reflect, Registry, component};
use lactose_sim::harness::{ChunkCapacity, layout_mode};
use lactose_sim::{
    RegionControl, Registration, Simulation, SimulationBuilder, Stage, StagedState, TickInput,
    TypeTable,
};

// ---- The game ----

/// Replicated, written every tick by `Mover`.
#[component(key = "test::position", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Position {
    #[field(id = 1)]
    pub x: i32,
    #[field(id = 2)]
    pub y: i32,
}

/// Replicated, written by tests between runs.
#[component(key = "test::health", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Health(#[field(id = 1)] pub i32);

/// Replicated, added and removed by tests between runs.
#[component(key = "test::status", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Status(#[field(id = 1)] pub u32);

/// Replicated and zero-sized.
#[component(key = "test::marked", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Marked;

/// Not replicated: drives `Position` on the server and never reaches a client.
#[component(key = "test::mover", persistent)]
#[derive(PartialEq, Debug)]
pub struct Mover(#[field(id = 1)] pub i32);

/// Not replicated, written every tick: never gathered.
#[component(key = "test::secret", persistent)]
#[derive(PartialEq, Debug)]
pub struct Secret(#[field(id = 1)] pub i32);

/// Transient and not replicated: what a statement names.
#[component(key = "test::impulse", transient)]
#[derive(PartialEq, Debug)]
pub struct Impulse(#[field(id = 1)] pub i32);

/// Transient and not replicated, the second a statement may name.
#[component(key = "test::grounded", transient)]
#[derive(PartialEq, Debug)]
pub struct Grounded(#[field(id = 1)] pub u32);

/// Derived: rebuilt by its owner, never stated and never sent.
#[component(key = "test::cached", derived)]
#[derive(PartialEq, Debug)]
pub struct Cached(#[field(id = 1)] pub i32);

#[system(name = "test::walk", worlds = [server])]
pub fn walk(mover: &Mover, position: Mut<Position>, secret: Option<Mut<Secret>>) {
    position.x += mover.0;
    if let Some(mut secret) = secret {
        secret.0 += 1;
    }
}

pub fn register_types(types: &mut TypeTable) -> Result<()> {
    types.register::<Position>()?;
    types.register::<Health>()?;
    types.register::<Status>()?;
    types.register::<Marked>()?;
    types.register::<Mover>()?;
    types.register::<Secret>()?;
    types.register::<Impulse>()?;
    types.register::<Grounded>()?;
    types.register::<Cached>()?;
    lactose_net_api::register_types(types)
}

pub fn types() -> TypeTable {
    let mut types = TypeTable::new();
    register_types(&mut types).expect("the game registers");
    types
}

pub fn register_game(registration: &mut Registration) {
    registration.stage(Stage::Simulation).add(&WALK);
}

/// The replicated component keys, ascending.
pub fn replicated() -> Vec<ComponentKey> {
    let mut keys = vec![Position::KEY, Health::KEY, Status::KEY, Marked::KEY];
    keys.sort();
    keys
}

// ---- Keys, regions, bytes ----

pub const REGION: RegionId = RegionId(1);
pub const OTHER_REGION: RegionId = RegionId(2);
pub const THIRD_REGION: RegionId = RegionId(3);

pub fn net(n: u64) -> NetId {
    NetId::runtime(NonZeroU64::new(n).expect("non-zero")).expect("a runtime counter")
}

pub fn key(n: u64) -> StableKey {
    StableKey::Net(net(n))
}

pub fn data<T: Reflect>(value: T) -> ComponentData {
    ComponentData { component: T::KEY, bytes: lactose_reflect::bytemuck::bytes_of(&value).to_vec() }
}

pub fn bytes<T: Reflect>(value: &T) -> &[u8] {
    lactose_reflect::bytemuck::bytes_of(value)
}

pub fn slot(index: u32) -> InterpolationSlot {
    InterpolationSlot { index, generation: 1 }
}

pub fn schemas(registry: &Registry) -> Vec<ComponentSchema> {
    registry.iter().map(|info| lactose_ecs::document_schema(info).expect("a schema")).collect()
}

/// A cooked baseline of the game's schemas holding `rows`.
pub fn baseline(rows: Vec<BaselineRow>) -> Arc<Baseline> {
    Arc::new(
        Baseline::from_rows(AssetSet::new(), schemas(types().registry()), rows)
            .expect("a baseline"),
    )
}

pub fn seed_of(region: RegionId) -> u64 {
    region.0 + 100
}

/// The message of a region whose state is its cooked baseline, cut at tick 1.
pub fn relevance(region: RegionId, baseline: &Baseline) -> RegionRelevance {
    RegionRelevance {
        region,
        stamp: Tick(1),
        mode: RegionMode::Simulated,
        seed: seed_of(region),
        baseline_hash: baseline.content_hash(),
        overlay: OverlayPayload::Cooked,
        resources: Vec::new(),
        transient_resources: Vec::new(),
        assets: None,
    }
}

// ---- Execution ----

pub fn executor(workers: u32) -> Executor {
    Executor::builder().frame_workers(workers).background_workers(1).build().expect("an executor")
}

pub fn step(executor: &Executor, simulation: Simulation, input: TickInput) -> Simulation {
    executor.block_on(simulation.step(executor, input)).expect("the step runs")
}

pub fn passes(executor: &Executor, simulation: Simulation) -> Simulation {
    executor.block_on(simulation.run_passes(executor)).expect("the passes run")
}

/// The gathered frame, taken as `app` takes it between runs.
pub fn take(simulation: &mut Simulation) -> StagingFrame {
    gather_state(simulation).expect("setup inserted it").take()
}

/// Every layout SOUR's layout mode runs, for three seeds, and the production layout.
pub fn layouts() -> Vec<LayoutConfig> {
    let mut layouts = vec![LayoutConfig::default()];
    for seed in [1, 2, 3] {
        for capacity in [
            ChunkCapacity::Rows(1),
            ChunkCapacity::Rows(7),
            ChunkCapacity::Rows(64),
            ChunkCapacity::Bytes(16 * 1024),
        ] {
            layouts.push(layout_mode(capacity, seed).expect("a layout the ECS honours"));
        }
    }
    layouts
}

// ---- The server ----

pub fn server_builder(layout: LayoutConfig) -> SimulationBuilder {
    SimulationBuilder::new(WorldKind::Server, types())
        .layout(layout)
        .regions(RegionControl::Directed)
        .setup(lactose_net_api::setup)
        .systems(register_game)
        .systems(lactose_net_api::register_systems)
}

pub fn server(layout: LayoutConfig) -> Simulation {
    server_builder(layout).build().expect("the server builds")
}

pub fn create_regions(world: &mut World, regions: &[RegionId]) {
    for &region in regions {
        let config =
            RegionConfig { id: region, seed: seed_of(region), mode: RegionMode::Simulated };
        world.create_region(config).expect("a new region");
    }
}

// ---- The client ----

/// One entry the hook did not apply but for the step's rule: what, for which key, and the
/// error's kind.
pub type Skipped = Arc<Mutex<Vec<(&'static str, StableKey, ErrorKind)>>>;

/// One entry the hook left out by the step's rule: what, for which key, and the region.
pub type LeftOut = Arc<Mutex<Vec<(&'static str, StableKey, RegionId)>>>;

/// How many times each path of the hook ran, by name: `spawn`, `upsert`, `bind`, `slot set`,
/// `slot removed`, `move`, `remove`, `row`, `tombstone` and `tombstone skipped`.
pub type Paths = Arc<Mutex<BTreeMap<&'static str, usize>>>;

/// The crate's hook with what it reports kept, and a count of the paths each frame takes it
/// through, read from the frame and the world before it applies.
pub struct ClientHook {
    pub skipped: Skipped,
    pub left_out: LeftOut,
    pub paths: Paths,
    hook: ReplicatedHook,
}

impl Default for ClientHook {
    fn default() -> Self {
        let skipped = Skipped::default();
        let left_out = LeftOut::default();
        let (skips, leaves) = (Arc::clone(&skipped), Arc::clone(&left_out));
        let hook = ReplicatedHook::new(move |unapplied: Unapplied| {
            let what = entry_name(unapplied.entry);
            match unapplied.reason {
                UnappliedReason::LeftOut(region) => {
                    leaves.lock().expect("never poisoned").push((what, unapplied.key, region));
                }
                UnappliedReason::Unreplicated(_) => {
                    let what = match unapplied.entry {
                        FrameEntry::Row(_) => "unreplicated row",
                        _ => "unreplicated component",
                    };
                    let skip = (what, unapplied.key, ErrorKind::InvalidData);
                    skips.lock().expect("never poisoned").push(skip);
                }
                UnappliedReason::Refused(error) => {
                    let skip = (what, unapplied.key, error.kind());
                    skips.lock().expect("never poisoned").push(skip);
                }
            }
        });
        Self { skipped, left_out, paths: Paths::default(), hook }
    }
}

pub fn entry_name(entry: FrameEntry) -> &'static str {
    match entry {
        FrameEntry::Spawn(_) => "spawn",
        FrameEntry::Move(_) => "move",
        FrameEntry::Removal(_) => "remove",
        FrameEntry::Row(_) => "row",
        FrameEntry::Tombstone => "tombstone",
    }
}

impl StagedState for ClientHook {
    fn apply(&mut self, world: &mut World, tick: Tick) -> Result<()> {
        let inbox = world.service::<StagedInbox>().expect("setup inserted it");
        let due: Vec<Arc<StagedFrame>> = inbox.due(tick).cloned().collect();
        for frame in &due {
            count_paths(world, frame, &mut self.paths.lock().expect("never poisoned"));
        }
        self.hook.apply(world, tick)
    }
}

/// The paths `frame` takes the hook through over `world`, as it is before the step's first
/// frame applies.
fn count_paths(world: &World, frame: &StagedFrame, paths: &mut BTreeMap<&'static str, usize>) {
    let mut ran = |path: &'static str, times: usize| *paths.entry(path).or_default() += times;
    for (&net, spawn) in &frame.spawns {
        let key = spawn.key(net);
        let live = world.contains(key);
        ran(if live { "upsert" } else { "spawn" }, 1);
        ran("bind", usize::from(!live && spawn.origin.is_some()));
        ran("slot set", usize::from(spawn.slot.is_some()));
        let had = world.get::<RemoteSlot>(key).is_some();
        ran("slot removed", usize::from(spawn.slot.is_none() && had));
    }
    for (&key, &region) in &frame.moves {
        ran("move", usize::from(world.region_of(key).is_some_and(|resides| resides != region)));
    }
    for &(key, component) in &frame.removed {
        ran("remove", usize::from(world.get_erased(key, component).is_some()));
    }
    for row in frame.rows() {
        ran("row", usize::from(world.contains(row.key)));
    }
    for (&key, tombstone) in &frame.despawns {
        let settled = tombstone.cause == TombstoneCause::Left
            && world.region_of(key) == Some(tombstone.region);
        ran("tombstone skipped", usize::from(settled));
        ran("tombstone", usize::from(!settled && world.contains(key)));
    }
}

pub fn client_builder(start: Tick, hook: ClientHook) -> SimulationBuilder {
    SimulationBuilder::new(WorldKind::Client, types())
        .tick(start)
        .regions(RegionControl::Directed)
        .setup(lactose_net_api::setup)
        .systems(register_game)
        .systems(lactose_net_api::register_systems)
        .staged_state(Box::new(hook))
}

/// A client world at `start` with the hook, and the hook's skip log.
pub fn client(start: Tick) -> (Simulation, Skipped) {
    let hook = ClientHook::default();
    let skipped = Arc::clone(&hook.skipped);
    (client_builder(start, hook).build().expect("the client builds"), skipped)
}

pub fn inbox(simulation: &mut Simulation) -> &mut StagedInbox {
    simulation.world_mut().service_mut::<StagedInbox>().expect("setup inserted it")
}

/// What a client has stored: baselines by content hash, overlays by digest.
#[derive(Default)]
pub struct Store {
    pub baselines: BTreeMap<u64, Arc<Baseline>>,
    pub overlays: BTreeMap<RegionId, Arc<Overlay>>,
}

impl Store {
    pub fn with(baseline: &Arc<Baseline>) -> Self {
        let mut store = Self::default();
        store.baselines.insert(baseline.content_hash(), Arc::clone(baseline));
        store
    }
}

/// The README's fold of one due frame into the step's `TickInput`, for a replicated world
/// with no asset store: a table and a mode enter nothing.
pub fn fold_frame(
    input: &mut TickInput,
    frame: &StagedFrame,
    loaded: &[RegionId],
    store: &Store,
) -> Result<()> {
    if let Some(scale) = frame.time_scale {
        input.time_scale = Some(scale);
    }
    if frame.full {
        input.loaded.clear();
        input.assets.clear();
        input.unloaded.extend(loaded.iter().copied());
    }
    for (&region, change) in &frame.regions {
        match change {
            RegionChange::Relevant(relevance) => {
                let baseline =
                    store.baselines.get(&relevance.baseline_hash).cloned().ok_or_else(|| {
                        Error::new(ErrorKind::NotFound, "the baseline is not in the store")
                    })?;
                let cached = store.overlays.get(&region);
                input.loaded.insert(region, relevance.to_bundle(baseline, cached, None)?);
            }
            RegionChange::Irrelevant => {
                input.loaded.remove(&region);
                input.assets.remove(&region);
                input.unloaded.insert(region);
            }
            RegionChange::Assets(_) | RegionChange::Mode(_) => {}
        }
    }
    Ok(())
}

/// `app` on a client between runs: `frames` pushed into the inbox, then the frames due at
/// the tick the next step runs folded into its `TickInput`. Returns the input and which
/// frames the inbox accepted.
pub fn between_runs(
    simulation: &mut Simulation,
    frames: impl IntoIterator<Item = StagedFrame>,
    store: &Store,
) -> (TickInput, Vec<bool>) {
    let accepted =
        frames.into_iter().map(|frame| inbox(simulation).push(Arc::new(frame))).collect();
    let loaded: Vec<RegionId> = simulation.world().regions().collect();
    let next = Tick(simulation.tick().0 + 1);
    let mut input = TickInput::default();
    let inbox = simulation.world().service::<StagedInbox>().expect("setup inserted it");
    for frame in inbox.due(next) {
        fold_frame(&mut input, frame, &loaded, store).expect("the fold");
    }
    (input, accepted)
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

/// A gathered frame as plain values, for comparisons and digests.
pub fn frame_rows(frame: &StagingFrame) -> Vec<(RegionId, StableKey, ComponentKey, Tick, Vec<u8>)> {
    frame
        .rows()
        .map(|row| (row.region, row.key, row.component, row.tick, row.bytes.to_vec()))
        .collect()
}

/// A digest of everything a gathered frame holds.
pub fn frame_digest(frame: &StagingFrame) -> u64 {
    let text = format!(
        "{} {} {:?} {:?} {:?} {:?}",
        frame.tick.0,
        frame.full,
        frame_rows(frame),
        frame.structural(),
        frame.claims,
        frame.binds
    );
    xxh64(text.as_bytes(), 0)
}

// ---- The packer: gathered frames into staged frames for one client ----

/// The player whose client [`Packer`] packs for.
pub const PLAYER: PlayerId = PlayerId(1);

/// A stand-in for `lactose-net`'s packer for one client, at full precision: its mirror of
/// the server's replicated state, the entities the client has claimed and the binds, built
/// from gathered frames alone; the regions relevant to the client and those it was told of;
/// and the slots it allocated. The client holds the mirror's entities in the regions it was told
/// are relevant.
pub struct Packer {
    baselines: BTreeMap<RegionId, Arc<Baseline>>,
    mirror: BTreeMap<StableKey, (RegionId, BTreeMap<ComponentKey, Vec<u8>>)>,
    relevant: BTreeSet<RegionId>,
    told: BTreeSet<RegionId>,
    claimed: BTreeSet<StableKey>,
    binds: BTreeMap<PredictionKey, NetId>,
    next_slot: u32,
}

impl Packer {
    /// A packer for a client to which `relevant` are relevant, each region's state its
    /// cooked baseline in `baselines`.
    pub fn new(baselines: BTreeMap<RegionId, Arc<Baseline>>, relevant: &[RegionId]) -> Self {
        Self {
            baselines,
            mirror: BTreeMap::new(),
            relevant: relevant.iter().copied().collect(),
            told: BTreeSet::new(),
            claimed: BTreeSet::new(),
            binds: BTreeMap::new(),
            next_slot: 0,
        }
    }

    /// Makes `region` relevant or not, from the next frame packed.
    pub fn set_relevant(&mut self, region: RegionId, relevant: bool) {
        if relevant {
            self.relevant.insert(region);
        } else {
            self.relevant.remove(&region);
        }
    }

    /// The regions the client was told are relevant, by the last frame packed.
    pub fn told(&self) -> &BTreeSet<RegionId> {
        &self.told
    }

    /// Whether the client had claimed `key` at the last frame packed.
    pub fn claimed(&self, key: StableKey) -> bool {
        self.claimed.contains(&key)
    }

    /// The entities the client holds after a frame: the mirror's, in the regions it knows.
    fn held(&self, regions: &BTreeSet<RegionId>) -> BTreeMap<StableKey, RegionId> {
        self.mirror
            .iter()
            .filter(|(_, entity)| regions.contains(&entity.0))
            .map(|(&key, entity)| (key, entity.0))
            .collect()
    }

    /// The spawn of `key`: under its `NetId`, with the origin the server bound for a
    /// predicted key, a fresh slot unless claimed, and every component the mirror holds.
    fn spawn_of(&mut self, key: StableKey) -> (NetId, StagedSpawn) {
        let (net, origin) = match key {
            StableKey::Net(net) => (net, None),
            StableKey::Predicted(predicted) => (self.binds[&predicted], Some(predicted)),
            StableKey::Placeholder(_) => panic!("a gathered key is never a placeholder"),
        };
        let slot = if self.claimed.contains(&key) {
            None
        } else {
            self.next_slot += 1;
            Some(slot(self.next_slot))
        };
        let (region, components) = &self.mirror[&key];
        let spawn = StagedSpawn {
            origin,
            region: *region,
            slot,
            components: components
                .iter()
                .map(|(&component, bytes)| ComponentData { component, bytes: bytes.clone() })
                .collect(),
        };
        (net, spawn)
    }

    /// The staged frame for `gathered`.
    pub fn pack(&mut self, gathered: &StagingFrame) -> StagedFrame {
        let before = self.held(&self.told);
        let claimed_before = self.claimed.clone();
        if gathered.full {
            self.mirror.clear();
            self.claimed.clear();
            self.binds.clear();
        }
        self.binds.extend(&gathered.binds);
        let mut removed = BTreeSet::new();
        for entry in gathered.structural() {
            match entry.change {
                StructuralChange::Spawned { key, region } => {
                    self.mirror.insert(key, (region, BTreeMap::new()));
                    self.claimed.remove(&key);
                }
                StructuralChange::Despawned { key, .. } => {
                    self.mirror.remove(&key);
                    self.claimed.remove(&key);
                }
                StructuralChange::Moved { key, to, .. } => {
                    if let Some(entity) = self.mirror.get_mut(&key) {
                        entity.0 = to;
                    }
                }
                StructuralChange::Removed { key, component } => {
                    if let Some(entity) = self.mirror.get_mut(&key)
                        && entity.1.remove(&component).is_some()
                    {
                        removed.insert((key, component));
                    }
                }
                StructuralChange::Added { .. } => {}
            }
        }
        for row in gathered.rows() {
            let entity =
                self.mirror.entry(row.key).or_insert_with(|| (row.region, BTreeMap::new()));
            entity.0 = row.region;
            entity.1.insert(row.component, row.bytes.to_vec());
        }
        for (&key, &claim) in &gathered.claims {
            if claim == Some(PLAYER) {
                self.claimed.insert(key);
            } else {
                self.claimed.remove(&key);
            }
        }
        let unloaded: BTreeSet<RegionId> = self.told.difference(&self.relevant).copied().collect();
        let loaded: BTreeSet<RegionId> = self.relevant.difference(&self.told).copied().collect();
        self.told.clone_from(&self.relevant);
        let after = self.held(&self.told);

        if gathered.full {
            let mut frame = StagedFrame::resync(gathered.tick);
            for &region in &self.told {
                let message = relevance(region, &self.baselines[&region]);
                frame.regions.insert(region, RegionChange::Relevant(message));
            }
            for &key in after.keys() {
                let (net, spawn) = self.spawn_of(key);
                frame.spawns.insert(net, spawn);
            }
            frame.time_scale = Some(lactose_sim::TimeScale::REAL_TIME);
            frame.acked_input = Some(gathered.tick);
            return frame;
        }

        let mut frame = StagedFrame::new(gathered.tick);
        for &region in &unloaded {
            frame.regions.insert(region, RegionChange::Irrelevant);
        }
        for &region in &loaded {
            let message = relevance(region, &self.baselines[&region]);
            frame.regions.insert(region, RegionChange::Relevant(message));
        }
        // What the client still holds when its hook runs: the step unloads first.
        let kept: BTreeMap<StableKey, RegionId> =
            before.into_iter().filter(|(_, region)| !unloaded.contains(region)).collect();
        for (&key, &region) in &kept {
            if !after.contains_key(&key) {
                let tombstone = match self.mirror.get(&key) {
                    Some(&(now, _)) => {
                        Tombstone { region: now, tick: gathered.tick, cause: TombstoneCause::Left }
                    }
                    None => {
                        Tombstone { region, tick: gathered.tick, cause: TombstoneCause::Destroyed }
                    }
                };
                frame.despawns.insert(key, tombstone);
            }
        }
        for (&key, &region) in &after {
            let fresh = !kept.contains_key(&key);
            if fresh || claimed_before.contains(&key) != self.claimed.contains(&key) {
                let (net, spawn) = self.spawn_of(key);
                frame.spawns.insert(net, spawn);
            }
            if !fresh && kept[&key] != region {
                frame.moves.insert(key, region);
            }
        }
        for (key, component) in removed {
            if kept.contains_key(&key) && after.contains_key(&key) {
                frame.removed.insert((key, component));
            }
        }
        for row in gathered.rows() {
            if kept.contains_key(&row.key) && after.contains_key(&row.key) {
                assert!(frame.push_row(row.key, row.component, row.tick, true, row.bytes));
            }
        }
        frame
    }
}

/// Ensures `result` failed with `kind`.
pub fn assert_kind<T: std::fmt::Debug>(result: Result<T>, kind: ErrorKind) {
    match result {
        Err(error) => assert_eq!(error.kind(), kind, "{error}"),
        Ok(value) => panic!("expected {kind:?}, got Ok({value:?})"),
    }
}
