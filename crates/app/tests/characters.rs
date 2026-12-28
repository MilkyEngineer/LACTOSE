//! Criterion 5(a) (README, "Proof for D190"): `game-sim`'s walk over the scene `walkers`,
//! recorded under SOUR.
//!
//! The scene is cooked in memory through `lactose-scene-gen`, beside the simulation assets no
//! source holds, and streamed from a pack by an `Anchored`, `Lockstep` server that pins the
//! walkers' region. One player joins. Each root is held, tick by tick, against
//! `HeightTile::height` of the cooked heights, which no world reads: what placed it is the
//! solver's ray onto the collision.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use game_sim::walk::{self, WALKERS, Walker};
use lactose_anim::{AnimParams, AnimRig, AnimState, RootMotion, SimPose, StateIndex};
use lactose_app::{
    CookedWorld, CrateRegistration, Game, Server, Start, StepOutput, StreamPace, Workers,
    WorldConfig, build_server, simulation_loaders, start_executor,
};
use lactose_asset::{PackBuilder, Storage, Store};
use lactose_asset_api::{
    AssetCatalog, AssetId, AssetResidency, LoadPriority, PinnedTable, Readiness,
};
use lactose_bundle::RegionLayout;
use lactose_core::{ErrorKind, PlayerId, Result, StableKey};
use lactose_ecs::{LayoutConfig, RegionId, RegionMode, SystemSet, World, system};
use lactose_io::{Io, IoConfig};
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::{
    BodyType, Collider, CollisionRefusal, Physics, RigidBody, Transform, Velocity, collision_asset,
    collision_key, sets as physics_sets, snapshot,
};
use lactose_present_api::{CameraRig, Light, MeshInstance};
use lactose_reflect::Component;
use lactose_scene_gen::Walkers;
use lactose_sim::{
    RegionAtlas, RegionControl, Registration, SessionEvent, Stage, TickInput, TypeTable,
};
use lactose_task::Executor;
use lactose_terrain::HeightTile;

use crate::spike::{RunnerSession, protocol_error};

const NAME: &str = "lactose_app::characters::the_walkers_walk_the_cooked_terrain_for_600_ticks";

/// The ticks criterion 5(a) counts.
const COUNTED: u32 = 600;

/// The ticks before the count: the first asks for the region, the second loads it, spawns the
/// crowd and binds the collision, and the third casts onto it and places every walker.
const BEFORE: u32 = 3;

/// The states of the walker's machine (`tools/scene-gen/README.md`, "The sim assets").
const IDLE: StateIndex = 0;
const WALK: StateIndex = 1;
const WAVE: StateIndex = 2;

/// The ticks a wave lasts, its clip's: the tick that enters it advances it, and the one after
/// the clip's end leaves it.
const WAVE_TICKS: u32 = 90;

const PLAYER: PlayerId = PlayerId(1);

/// The game `characters-picture` ships in the client too: the sketch's registration, whose
/// `Counter` the walk's applier spawns, then the walk's, and beside them this file's probe.
static GAME: Game = Game {
    name: "characters",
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
        CrateRegistration {
            name: "the mover's probe",
            types: no_types,
            setup: Some(probe_setup),
            systems: probe_systems,
            migrations: None,
        },
    ],
    order: Some(probe_order),
    sessions: Some(walk::sessions),
};

// ---- The probe: what the mover wrote, read before the solver has it ----

/// Each walker's translation as `Stage::Simulation` left it, in no hash and no snapshot.
#[derive(Default)]
struct Written(BTreeMap<StableKey, Vec3>);

static PROBE: SystemSet = SystemSet::new("characters_test::probe");

/// Copies what the mover wrote. In `Stage::Physics` ahead of the sync, so after every system
/// of the stage the mover is in and before the solver is given the rows.
#[system(name = "characters_test::read_written", worlds = [server], exclusive, in_set = PROBE)]
fn read_written(world: &mut World) {
    let written = walkers(world)
        .into_iter()
        .map(|(key, _)| (key, world.get::<Transform>(key).expect("placed").translation))
        .collect();
    world.insert_service(Box::new(Written(written)));
}

fn no_types(_: &mut TypeTable) -> Result<()> {
    Ok(())
}

fn probe_setup(world: &mut World) -> Result<()> {
    world.insert_service(Box::new(Written::default()));
    Ok(())
}

fn probe_systems(registration: &mut Registration) {
    registration.stage(Stage::Physics).sets(&[&PROBE]).add(&READ_WRITTEN);
}

fn probe_order(registration: &mut Registration) {
    registration.order(&PROBE, &physics_sets::SYNC);
}

// ---- The session ----

pub(crate) fn region() -> RegionId {
    RegionId(Walkers::region())
}

/// The scene cooked, in a store over one pack of its assets and the walker's simulation
/// assets.
pub(crate) struct Content {
    pub(crate) cooked: CookedWorld,
    /// The walkers' region's heights, decoded from the cooked bytes.
    tile: HeightTile,
    /// The walker's assets that the walkers' region's table must hold.
    walker: BTreeSet<AssetId>,
    /// The store's own executor, held while it is used.
    pub(crate) executor: Executor,
    _io: Io,
    /// Last, so that what reads the pack is dropped before it is removed.
    _dir: PackDir,
}

/// The directory of one test's pack, removed when dropped, so by a test that panics as well.
struct PackDir(PathBuf);

impl PackDir {
    /// A name of this process's own, since two runs may share a target, and of this call's,
    /// since one process may run several tests.
    fn new() -> Self {
        static CALLS: AtomicU32 = AtomicU32::new(0);
        let call = CALLS.fetch_add(1, Ordering::Relaxed);
        let name = format!("{}-{call}", std::process::id());
        Self(PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("characters").join(name))
    }
}

impl Drop for PackDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn content() -> Content {
    let mut assets = Walkers::cook().unwrap();
    assets.extend(Walkers::sim_assets().unwrap());
    let mut pack = PackBuilder::new();
    for (published, cooked) in &assets {
        pack.add(published.id, cooked, Storage::Raw).unwrap();
    }
    let pack = pack.finish().unwrap();
    let heights = format!("regions/{:016x}.heights", Walkers::region());
    let (_, heights) =
        assets.iter().find(|(published, _)| published.name == heights).expect("the tile");
    let tile = HeightTile::decode(&heights.bytes).unwrap();
    let named = [
        "characters/walker.mesh",
        "characters/walker.skeleton",
        "characters/walker.state-machine",
        "characters/walker.idle.clip",
        "characters/walker.walk.clip",
        "characters/walker.wave.clip",
    ];

    let dir = PackDir::new();
    let executor = start_executor(Workers::default()).unwrap();
    let platform = executor.platform().as_ref();
    let io = Io::start(platform, IoConfig::for_platform(platform)).unwrap();
    executor.block_on(io.create_dir_all(dir.0.clone())).unwrap();
    let path = dir.0.join("walkers.pack");
    executor.block_on(io.replace(path.clone(), pack)).unwrap();
    let store = Store::new(executor.clone(), io.clone(), simulation_loaders()).unwrap();
    let store = Arc::new(store);
    executor.block_on(store.mount(path)).unwrap();
    store.request_newest(RegionLayout::ID, LoadPriority(255));
    executor.block_on(store.settled());
    let Readiness::Ready(layout) = store.newest(RegionLayout::ID) else {
        panic!("the layout is published");
    };
    let layout = layout.downcast::<RegionLayout>().unwrap();
    let cooked = CookedWorld { store: store as Arc<dyn AssetResidency>, layout };
    let walker = named.map(AssetId::from_name).into_iter().collect();
    Content { cooked, tile, walker, executor, _io: io, _dir: dir }
}

/// A fresh server over `content` with the walkers' region pinned.
fn server(executor: &Executor, layout: LayoutConfig, content: &Content) -> Server {
    pinning(executor, layout, content, [region()], Start::Fresh)
}

/// A server over `content` with `pinned` pinned.
pub(crate) fn pinning(
    executor: &Executor,
    layout: LayoutConfig,
    content: &Content,
    pinned: impl IntoIterator<Item = RegionId>,
    start: Start,
) -> Server {
    let world = WorldConfig { layout, ..pinned_world(content, pinned) };
    build_server(executor, &GAME, world, start, content.cooked.clone()).unwrap()
}

/// The world over `content` with `pinned` pinned, which waits for each load it asks for.
pub(crate) fn pinned_world(
    content: &Content,
    pinned: impl IntoIterator<Item = RegionId>,
) -> WorldConfig {
    let atlas = RegionAtlas::from_layout(&content.cooked.layout).unwrap();
    let regions = RegionControl::Anchored { atlas, pinned: pinned.into_iter().collect() };
    let mut world = WorldConfig { regions, ..WorldConfig::headless() };
    world.stream.pace = StreamPace::Lockstep;
    world
}

/// The terrain's region at cell (-1, -1): no walker's place is over it.
fn elsewhere(content: &Content) -> RegionId {
    let entry = content.cooked.layout.entries().iter().find(|entry| [entry.x, entry.y] == [-1, -1]);
    RegionId(entry.expect("a region of the terrain").region)
}

/// One step and what it reports.
fn reported(executor: &Executor, server: Server, input: TickInput) -> (Server, StepOutput) {
    executor.block_on(server.step(executor, input)).map_err(Box::new).expect("the step")
}

/// One step, which refuses nothing and reports no asset failure.
pub(crate) fn step(executor: &Executor, server: Server, input: TickInput) -> Server {
    let (server, output) = reported(executor, server, input);
    let clean = output.failures.is_empty() && output.refusals.is_empty();
    assert!(clean, "at {}: {:?} {:?}", server.tick().0, output.failures, output.refusals);
    server
}

pub(crate) fn join(player: PlayerId) -> TickInput {
    let mut input = TickInput::default();
    input.sessions.insert(player, SessionEvent::Join { region: region() });
    input
}

/// The walkers of the walkers' region, by ascending key.
fn walkers(world: &World) -> Vec<(StableKey, Walker)> {
    walkers_in(world, region())
}

/// The walkers of `region`, by ascending key.
fn walkers_in(world: &World, region: RegionId) -> Vec<(StableKey, Walker)> {
    let mut walkers: Vec<(StableKey, Walker)> = world
        .entities_in(region)
        .filter_map(|key| world.get::<Walker>(key).map(|walker| (key, *walker)))
        .collect();
    walkers.sort_unstable_by_key(|&(key, _)| key);
    walkers
}

/// The walkers of `region` with their roots, by ascending key.
fn placed_in(world: &World, region: RegionId) -> Vec<(Walker, Vec3)> {
    let place = |(key, walker)| (walker, world.get::<Transform>(key).unwrap().translation);
    walkers_in(world, region).into_iter().map(place).collect()
}

/// Each walker of `now`, at `tick`, against `last`, the tick before: a tick with no hit of its
/// region's collision keeps its y and takes its x and z.
fn check_y_kept(now: &[(Walker, Vec3)], last: &[(Walker, Vec3)], tick: u32) {
    assert_eq!((now.len(), last.len()), (WALKERS as usize, WALKERS as usize));
    for ((walker, root), (_, was)) in now.iter().zip(last) {
        assert_eq!(root.y, was.y, "walker {} at {tick}: y is kept", walker.index);
        let moved = [root.x, root.z] != [was.x, was.z];
        let walking = walker.cycle_tick(tick) < walk::WALK_TICKS;
        assert_eq!(moved, walking, "walker {} at {tick}: x and z are taken", walker.index);
    }
}

/// How many rows of the walkers' region hold a `T`.
fn count<T: Component>(world: &World) -> usize {
    world.entities_in(region()).filter(|&key| world.get::<T>(key).is_some()).count()
}

/// D190's bound on a root's height, and its unit: `16 * unit`, `unit = 2^-52 * S`, with `S`
/// from the heights themselves.
struct Bound {
    unit: Scalar,
    /// The greatest difference of two samples a metre apart.
    difference: Scalar,
}

impl Bound {
    const UNITS: i32 = 16;

    fn of(tile: &HeightTile) -> Self {
        let row = tile.side() as usize + 1;
        let samples: Vec<Scalar> =
            tile.samples().iter().map(|&sample| Scalar::from_f32(sample)).collect();
        let greatest = samples.iter().fold(Scalar::ZERO, |most, sample| most.max(sample.abs()));
        assert!(walk::RAY_HEIGHT > greatest, "the ray starts above the ground");
        // Each sample against the one before it along x, and the one before it along z.
        let along_x = (0..samples.len()).filter(|at| at % row != 0).map(|at| (at, at - 1));
        let along_z = (row..samples.len()).map(|at| (at, at - row));
        let difference = along_x
            .chain(along_z)
            .map(|(at, before)| (samples[at] - samples[before]).abs())
            .fold(Scalar::ZERO, Scalar::max);
        let sum = walk::RAY_HEIGHT.abs() + greatest + Scalar::from_u32(tile.side()) * difference;
        Self { unit: sum * Scalar::from_f64(f64::EPSILON), difference }
    }

    /// How far `root` is from the heights' surface, in units.
    fn units(&self, tile: &HeightTile, root: Vec3) -> Scalar {
        let height = tile.height(root.x, root.z).expect("inside the tile");
        (root.y - height).abs() / self.unit
    }
}

/// What a walker did in the counted ticks.
#[derive(Clone, Copy)]
struct Seen {
    /// Its cycle has begun since the count did, or it was walking or standing before the wave
    /// at the start: its state is the schedule's from then on. A crowd is spawned with its
    /// walkers all over the schedule, and one past its wave's tick was never asked for it.
    scheduled: bool,
    state: Option<StateIndex>,
    translation: Vec3,
    ticks_in_state: u32,
    walked: u32,
    stopped: u32,
    idled: u32,
    waved: u32,
}

/// The state the schedule puts a walker in at `cycle_tick`: the flag or the trigger of a tick
/// is taken by the advance of that tick.
fn scheduled_state(cycle_tick: u32) -> StateIndex {
    match cycle_tick {
        0..walk::WALK_TICKS => WALK,
        walk::WAVE_TICK.. if cycle_tick < walk::WAVE_TICK + WAVE_TICKS => WAVE,
        _ => IDLE,
    }
}

/// Criterion 5(a): 256 walkers walk the terrain's collision for 600 ticks, each tick's hash
/// and the solver's recorded, and at each tick each root is inside the walkers' square and
/// within D190's bound of the cooked heights, bit for bit where its mover put it, facing the
/// step it took, in the state its schedule names, with no asset failure and no miss.
#[test]
fn the_walkers_walk_the_cooked_terrain_for_600_ticks() {
    let runner = RunnerSession::from_env().unwrap();
    let content = content();
    let mut server = server(&runner.executor, runner.layout, &content);
    let physics_name = format!("{NAME}::physics");
    let open = |name| runner.recorder(name, server.simulation().world(), StreamPace::Lockstep);
    let mut recorder = open(NAME).unwrap();
    let mut physics_recorder = open(&physics_name).unwrap();
    let mut recorded = |server: &Server| {
        let tick = server.tick().0;
        recorder.record(tick, server.hash().unwrap()).map_err(protocol_error).unwrap();
        let solver = snapshot(server.simulation().world()).unwrap().hash();
        physics_recorder.record(tick, solver).map_err(protocol_error).unwrap();
    };

    // The walkers' first cast answers from before the step that binds the region's collision.
    let mut input = join(PLAYER);
    let mut spawned = Vec::new();
    for _ in 0..BEFORE {
        server = step(&runner.executor, server, std::mem::take(&mut input));
        recorded(&server);
        spawned.push(walkers(server.simulation().world()).len());
    }
    assert_eq!(spawned, [0, 256, 256], "the walkers after each tick before the count");
    let start = server.tick();

    let bound = Bound::of(&content.tile);
    let world = server.simulation().world();
    let crowd = walkers(world);
    let table = world.region_assets(region()).expect("the region's table").table();
    let held: BTreeSet<AssetId> = table.iter().map(|(id, _)| id).collect();
    assert!(held.is_superset(&content.walker), "the mesh, the skeleton, the machine, its clips");
    let mut seen: Vec<Seen> = crowd
        .iter()
        .map(|(key, walker)| Seen {
            scheduled: walker.cycle_tick(start.0 + 1) < walk::WAVE_TICK,
            state: world.get::<AnimState>(*key).unwrap().state(),
            translation: world.get::<Transform>(*key).unwrap().translation,
            ticks_in_state: world.get::<AnimState>(*key).unwrap().ticks_in_state(),
            walked: 0,
            stopped: 0,
            idled: 0,
            waved: 0,
        })
        .collect();

    let mut worst = Scalar::ZERO;
    let mut counted = 0;
    while counted < COUNTED {
        server = step(&runner.executor, server, TickInput::default());
        recorded(&server);
        counted += 1;
        let world = server.simulation().world();
        let tick = server.tick().0;
        assert_eq!(world.region_mode(region()), Some(RegionMode::Simulated));
        let physics = world.service::<Physics>().unwrap();
        assert!(physics.collision(region()).is_some(), "the collision is bound at {tick}");
        assert_eq!(physics.collision_region(collision_key(region())), Some(region()));
        let written = &world.service::<Written>().unwrap().0;
        let now = walkers(world);
        assert_eq!(now.len(), WALKERS as usize);
        assert_eq!(written.len(), now.len());
        for (&(key, walker), seen) in now.iter().zip(&mut seen) {
            let index = walker.index;
            worst = worst.max(check_root(&content.tile, &bound, world, key, walker));
            let root = world.get::<Transform>(key).unwrap().translation;
            let bits = |v: Vec3| [v.x, v.y, v.z].map(Scalar::to_canonical_bits);
            assert_eq!(bits(root), bits(written[&key]), "{index} at {tick}: the mover's write");

            let cycle_tick = walker.cycle_tick(tick);
            let walking = cycle_tick < walk::WALK_TICKS;
            let moved = [root.x, root.z] != [seen.translation.x, seen.translation.z];
            assert_eq!(moved, walking, "walker {index} at {tick}: it moves as it walks");
            if walking {
                let mut taken = root - seen.translation;
                taken.y = Scalar::ZERO;
                let forward = Vec3::new(Scalar::ZERO, Scalar::ZERO, -Scalar::ONE);
                let faces = world.get::<Transform>(key).unwrap().rotation * forward;
                let along = faces.dot(taken) / taken.length();
                let faced = along > Scalar::from_f64(0.999);
                assert!(faced, "walker {index} at {tick}: it faces {along:?} of its step");
            }

            // Every advance moves the state on or enters one: none was a hold.
            let anim = world.get::<AnimState>(key).unwrap();
            let on = anim.entered() && anim.ticks_in_state() == 1
                || anim.ticks_in_state() == seen.ticks_in_state + 1;
            assert!(on, "walker {index} at {tick}: held in {:?}", anim.state());
            seen.scheduled |= cycle_tick == 0;
            let state = anim.state();
            if seen.scheduled {
                let expected = scheduled_state(cycle_tick);
                assert_eq!(state, Some(expected), "walker {index} at {tick}, {cycle_tick}");
            }
            seen.walked += u32::from(state == Some(WALK));
            seen.idled += u32::from(state == Some(IDLE));
            seen.stopped += u32::from(seen.state == Some(WALK) && state == Some(IDLE));
            seen.waved += u32::from(anim.entered() && state == Some(WAVE));
            seen.state = state;
            seen.translation = root;
            seen.ticks_in_state = anim.ticks_in_state();
        }
    }
    let metres = (worst * bound.unit).to_f64();
    println!("the worst root is {} units of 2^-52 S, {metres:e} m, off", worst.to_f64());

    assert_eq!(server.tick().0 - start.0, 600, "criterion 5(a)'s ticks");
    for (index, seen) in seen.iter().enumerate() {
        let did = [seen.walked, seen.stopped, seen.idled, seen.waved];
        assert!(did.iter().all(|&ticks| ticks > 0), "walker {index}: {did:?}");
    }
    let world = server.simulation().world();
    assert_eq!((count::<Light>(world), count::<CameraRig>(world)), (16, 1));
    server.shutdown();
    if let Some(log) = runner.executor.execution_log() {
        for name in [NAME, &physics_name] {
            let written = runner.session.write_execution_log(name, log.as_bytes());
            written.map_err(protocol_error).unwrap();
        }
    }
    content.executor.shutdown();
}

/// Holds the walker's row whole, its root inside the walkers' square, its ray on its region's
/// collision at every tick on which that was bound, and its root within the bound of the
/// heights.
/// Returns its distance from the heights in the bound's units.
fn check_root(
    tile: &HeightTile,
    bound: &Bound,
    world: &World,
    key: StableKey,
    walker: Walker,
) -> Scalar {
    let index = walker.index;
    let whole = world.get::<AnimRig>(key).is_some()
        && world.get::<AnimParams>(key).is_some()
        && world.get::<RootMotion>(key).is_some()
        && world.get::<SimPose>(key).is_some_and(|pose| *pose != SimPose::EMPTY)
        && world.get::<MeshInstance>(key).is_some()
        && world.get::<Collider>(key).is_some()
        && world.get::<RigidBody>(key).is_some_and(|body| body.body_type == BodyType::Kinematic);
    assert!(whole, "walker {index}'s row");
    let physics = world.service::<Physics>().unwrap();
    assert!(physics.is_body(key), "walker {index} is a body");

    let root = world.get::<Transform>(key).unwrap().translation;
    let edges = Walkers::CELL.map(|cell| {
        let edge = |cell: i32| Scalar::from_i32(cell * Walkers::SIDE as i32);
        edge(cell)..edge(cell + 1)
    });
    let inside = edges[0].contains(&root.x) && edges[1].contains(&root.z);
    assert!(inside, "walker {index} left the square: {root:?}");
    assert_eq!(walker.misses, 0, "walker {index}: a ray missed the ground");
    let units = bound.units(tile, root);
    let limit = Scalar::from_i32(Bound::UNITS);
    assert!(units <= limit, "walker {index} is {units:?} units off the heights at {root:?}");
    units
}

/// The walk's ground, constants because a world tells an applier no metres, is the ground the
/// scene cooks: its cell is the walkers' region's in the cooked layout, and its side and the
/// cell are the tile's.
#[test]
fn the_walks_square_is_the_cooked_regions() {
    assert_eq!(walk::CELL, Walkers::CELL);
    assert_eq!(walk::SIDE, Walkers::SIDE);
    let content = content();
    let entry = content.cooked.layout.entry(Walkers::region()).expect("the walkers' region");
    assert_eq!([entry.x, entry.y], walk::CELL);
    assert_eq!(content.tile.side(), walk::SIDE);
    assert_eq!(content.tile.origin(), walk::CELL.map(|cell| cell * walk::SIDE as i32));
    content.executor.shutdown();
}

/// A second player's join in the region spawns its row and no second crowd.
#[test]
fn a_second_join_spawns_no_second_crowd() {
    let executor = start_executor(Workers::default()).unwrap();
    let content = content();
    let mut server = server(&executor, LayoutConfig::default(), &content);
    let mut rows = Vec::new();
    for tick in 1..=6 {
        let input = match tick {
            1 => join(PLAYER),
            4 => join(PlayerId(2)),
            _ => TickInput::default(),
        };
        server = step(&executor, server, input);
        let world = server.simulation().world();
        rows.push([
            count::<game_sim::Counter>(world),
            count::<Walker>(world),
            count::<Light>(world),
            count::<CameraRig>(world),
        ]);
    }
    let (one, two) = ([1, 256, 16, 1], [2, 256, 16, 1]);
    assert_eq!(rows, [[0; 4], one, one, two, two, two]);
    server.shutdown();
    executor.shutdown();
    content.executor.shutdown();
}

/// `key`'s `T`, equal in two worlds.
fn same<T: Component + PartialEq + std::fmt::Debug>(a: &World, b: &World, key: StableKey) {
    assert_eq!(a.get::<T>(key), b.get::<T>(key), "{key:?}");
}

/// Architecture section 15.5's comparison of a resumed world with the one it was saved from,
/// which goes on: every discrete column is equal at every tick, `Walker::misses` among them,
/// and x, z and the yaw are the same bits. The tick that loads the region casts before its
/// collision is bound, so a walker's y on it is the one it was saved with: within what its
/// ground can rise under one step. `Velocity`, which the solver takes from two ticks' roots,
/// is behind for one tick more, and from the third the worlds hash equal.
///
/// Two saves of one run, once the player has left and every region but the pinned one after
/// it: a resumed world has none that waits to leave, and the one saved from would. On the
/// second's tick a walker takes the last step of its cycle, so its row is saved with that
/// step's `Velocity` and it stands from the first tick on.
#[test]
fn a_resumed_walk_goes_on_as_the_one_it_was_saved_from() {
    let executor = start_executor(Workers::default()).unwrap();
    let content = content();
    let layout = LayoutConfig::default();
    let mut original = server(&executor, layout, &content);
    let mut input = join(PLAYER);
    for tick in 1..=61 {
        if tick == 45 {
            input.sessions.insert(PLAYER, SessionEvent::Leave);
        }
        original = step(&executor, original, std::mem::take(&mut input));
    }
    assert!(original.simulation().world().regions().eq([region()]), "the others have left");
    let bound = Bound::of(&content.tile);
    let mut stopped = 0;
    for save in [61, 66] {
        assert_eq!(original.tick().0, save);
        let saving = executor.block_on(original.save_point(&executor));
        let saved;
        (original, saved) = saving.map_err(Box::new).expect("the save point");
        let mut resumed = pinning(&executor, layout, &content, [region()], Start::Loaded(saved));
        let world = original.simulation().world();
        let mut rows = BTreeMap::new();
        for (key, _) in walkers(world) {
            let velocity = *world.get::<Velocity>(key).unwrap();
            rows.insert(key, (*world.get::<Transform>(key).unwrap(), velocity));
        }
        for after in 1..=5 {
            original = step(&executor, original, TickInput::default());
            resumed = step(&executor, resumed, TickInput::default());
            assert_eq!(resumed.tick(), original.tick());
            let (a, b) = (original.simulation().world(), resumed.simulation().world());
            let keys = |world: &World| world.entities_in(region()).collect::<BTreeSet<StableKey>>();
            assert_eq!(keys(b), keys(a));
            let crowd = walkers(a);
            assert_eq!(crowd.len(), WALKERS as usize);
            for (key, walker) in crowd {
                assert_eq!(walker.misses, 0);
                same::<Walker>(a, b, key);
                same::<AnimState>(a, b, key);
                same::<AnimParams>(a, b, key);
                same::<SimPose>(a, b, key);
                same::<RootMotion>(a, b, key);
                let [went_on, came_back] =
                    [a, b].map(|world| *world.get::<Transform>(key).unwrap());
                let mut expected = went_on;
                if after == 1 {
                    let (was, velocity) = rows[&key];
                    // A walker that stands at a turned pose mostly keeps a velocity of 1e-12
                    // or so, and is reported for it: the save counts where it is zero.
                    let rests = *a.get::<Velocity>(key).unwrap() == Velocity::ZERO;
                    stopped += u32::from(rests && velocity != Velocity::ZERO);
                    expected.translation.y = came_back.translation.y;
                    let taken = went_on.translation - was.translation;
                    let rise = bound.difference * (taken.x.abs() + taken.z.abs());
                    let slack = bound.unit * Scalar::from_i32(2 * Bound::UNITS);
                    let apart = (went_on.translation.y - came_back.translation.y).abs();
                    assert!(apart <= rise + slack, "walker {}: {apart:?}", walker.index);
                }
                let index = walker.index;
                assert_eq!(came_back, expected, "walker {index}, {after} after the save at {save}");
            }
            let equal = resumed.hash().unwrap() == original.hash().unwrap();
            assert!(equal || after < 3, "the hashes {after} ticks after the save at {save}");
        }
        resumed.shutdown();
    }
    assert!(stopped > 0, "no walker was saved with the velocity of a step it does not repeat");
    original.shutdown();
    executor.shutdown();
    content.executor.shutdown();
}

/// A join in another region of the scene spawns a crowd there, whatever region holds one
/// already, at the walk's constant places: over the walkers' region's ground, so every ray
/// meets a collision, and none its own region's. Each is a miss, which takes x and z, keeps y
/// and is counted. The region's table names none of the walker's assets, and the world's asset
/// failures say so.
#[test]
fn a_join_elsewhere_spawns_a_crowd_that_misses() {
    let executor = start_executor(Workers::default()).unwrap();
    let content = content();
    let elsewhere = elsewhere(&content);
    let pinned = [region(), elsewhere];
    let mut server = pinning(&executor, LayoutConfig::default(), &content, pinned, Start::Fresh);
    let mut input = join(PLAYER);
    for _ in 0..5 {
        server = step(&executor, server, std::mem::take(&mut input));
    }
    let world = server.simulation().world();
    assert_eq!((walkers(world).len(), walkers_in(world, elsewhere).len()), (256, 0));
    assert!(world.service::<Physics>().unwrap().collision(elsewhere).is_some());

    input.sessions.insert(PlayerId(2), SessionEvent::Join { region: elsewhere });
    let mut last: Vec<(Walker, Vec3)> = Vec::new();
    let mut failed = Vec::new();
    for counted in 1..=6 {
        let output;
        (server, output) = reported(&executor, server, std::mem::take(&mut input));
        assert!(output.refusals.is_empty(), "{:?}", output.refusals);
        failed.extend(output.failures.assets.iter().map(|event| event.failure));
        let world = server.simulation().world();
        let tick = server.tick().0;
        let now = placed_in(world, elsewhere);
        assert_eq!(now.len(), WALKERS as usize);
        for (walker, _) in &now {
            assert_eq!(walker.misses, counted, "walker {} at {tick}", walker.index);
        }
        if counted > 1 {
            check_y_kept(&now, &last, tick);
        }
        last = now;
    }
    assert!(failed.iter().all(|failure| failure.kind == ErrorKind::NotFound), "{failed:?}");
    let named: BTreeSet<AssetId> = failed.iter().map(|failure| failure.id).collect();
    let unlisted =
        ["characters/walker.mesh", "characters/walker.skeleton", "characters/walker.state-machine"];
    assert_eq!(named, unlisted.map(AssetId::from_name).into_iter().collect());
    let at_home = walkers(server.simulation().world());
    assert!(at_home.iter().all(|(_, walker)| walker.misses == 0), "the other crowd's ground");
    server.shutdown();
    executor.shutdown();
    content.executor.shutdown();
}

/// A walker counts a miss only where its own region's collision is bound: with the entry
/// gone from its region's table and another region's collision still in the solver, its rays
/// meet nothing, its y is kept and nothing is counted.
#[test]
fn a_walker_whose_ground_is_unbound_counts_no_miss() {
    let executor = start_executor(Workers::default()).unwrap();
    let content = content();
    let elsewhere = elsewhere(&content);
    let pinned = [region(), elsewhere];
    let mut server = pinning(&executor, LayoutConfig::default(), &content, pinned, Start::Fresh);
    let mut input = join(PLAYER);
    for _ in 0..5 {
        server = step(&executor, server, std::mem::take(&mut input));
    }
    let world = server.simulation_mut().world_mut();
    let assets = world.region_assets(region()).unwrap();
    let (mut table, mut handles) = (assets.table().clone(), assets.handles().to_vec());
    let id = collision_asset(region()).id();
    assert!(table.remove(id).is_some(), "the region's table names its collision");
    handles.retain(|handle| handle.id() != id);
    world.set_region_assets(region(), PinnedTable::from_handles(table, handles).unwrap()).unwrap();
    // The tick that unbinds it still casts onto the state of the one before.
    server = step(&executor, server, TickInput::default());
    let mut last = placed_in(server.simulation().world(), region());
    for _ in 0..4 {
        server = step(&executor, server, TickInput::default());
        let world = server.simulation().world();
        let physics = world.service::<Physics>().unwrap();
        assert!(physics.collision(region()).is_none(), "unbound");
        assert!(physics.collision(elsewhere).is_some(), "another region's is bound");
        let now = placed_in(world, region());
        check_y_kept(&now, &last, server.tick().0);
        assert!(now.iter().all(|(walker, _)| walker.misses == 0), "a miss is counted");
        last = now;
    }
    server.shutdown();
    executor.shutdown();
    content.executor.shutdown();
}

/// The same where the region's collision is refused, for a world whose budget is under it.
#[test]
fn a_walker_whose_ground_is_refused_counts_no_miss() {
    let executor = start_executor(Workers::default()).unwrap();
    let content = content();
    let mut world = pinned_world(&content, [region()]);
    world.physics.region_collision_bytes = 1;
    let cooked = content.cooked.clone();
    let mut server = build_server(&executor, &GAME, world, Start::Fresh, cooked).unwrap();
    let mut input = join(PLAYER);
    for _ in 0..2 {
        server = step(&executor, server, std::mem::take(&mut input));
    }
    let mut last = placed_in(server.simulation().world(), region());
    for _ in 0..4 {
        server = step(&executor, server, TickInput::default());
        let world = server.simulation().world();
        let refusal = world.service::<Physics>().unwrap().collision_refusal(region());
        assert!(matches!(refusal, Some(CollisionRefusal::OverBudget { .. })), "{refusal:?}");
        let now = placed_in(world, region());
        check_y_kept(&now, &last, server.tick().0);
        assert!(now.iter().all(|(walker, _)| walker.misses == 0), "a miss is counted");
        last = now;
    }
    server.shutdown();
    executor.shutdown();
    content.executor.shutdown();
}
