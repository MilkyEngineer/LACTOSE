//! The milestone 3 plan's criterion 4, recorded under SOUR, with its control as README,
//! "Streaming", *Criterion 4's control* sets it: a region holding one of each record an
//! unload writes, and a resident that migrated in with an asset its baseline does not name,
//! is unloaded and reloaded through the store, and hashes as a control that kept it.
//!
//! Two `Lockstep` sessions of `game-sim`'s sketch, over one cooked world in one store, take
//! the same frames and the same edits at the same ticks. They differ in the policy's
//! release radius alone: three in the streamed session, ten in the control. The atlas is one
//! row of cells: the subject at 0, the source at 1, the near region at 2 and the away region
//! at 5, the source and the away region pinned. Player 1 joins in the subject, which
//! loads `Simulated`. At [`EDIT`] the test makes the subject's records and moves the
//! source's one row in; at [`LEAVE`] it moves the player's row to the away region, five
//! cells off, past the streamed release radius and inside the control's; at [`NEAR`] to the
//! near region, two cells off, which the subject reloads `Frozen` at; at [`BACK`] into the
//! subject, which both sessions step from the next tick.
//!
//! The five conditions of *What the test fixes in answer*, as this test meets each:
//! 1. The one asset that widened the subject's set, the migrant's mesh, is still named by
//!    the migrant at the unload: the rows the subject is unloaded with hold it.
//! 2. No asset is published at a new version between the unload and the reload: nothing is
//!    mounted after the store is built, and neither session counts a table nobody asked for.
//! 3. No persistent region resource, and no field written in place, names an asset beyond
//!    the baseline's two sets: the subject has no resource, the one field the sessions write,
//!    `game-sim`'s counter, names no asset, and the meshes are named by the baseline's rows
//!    and by the migrant, which moved in.
//! 4. Nothing of the subject enters the physics backend: no row of the content has a body
//!    or a collider, the content cooks no collision mesh, and at every tick the world's
//!    solver holds no body and no collision of the subject.
//! 5. The control's wider release radius keeps no other region loaded that the streamed
//!    session lets go: the source and the away region are pinned and the near region is
//!    never more than three cells from the player's row, so the subject is the one region
//!    the two policies treat differently, and at each compared tick it is loaded in both.
//!    The two worlds' loaded regions are asserted equal there before the hashes are.

use lactose_app::{CookedWorld, Server, Start, StoredRegion, WorldConfig, build_server, load};
use lactose_bundle::{BaselineRow, Record};
use lactose_core::{EntityRef, NetId, PlayerId, StableKey};
use lactose_ecs::{World, document_schema};
use lactose_input::player_entity;
use lactose_physics_api::Physics;
use lactose_present_api::{MeshAsset, MeshInstance};
use lactose_reflect::Reflect;
use lactose_sim::{RegionAtlas, RegionControl, RegionPolicy, SessionEvent};

use game_sim::Counter;
use lactose_asset_api::AssetRef;

use super::recorded::{applied, configured};
use crate::headless::{GAME, protocol_error};
use crate::protocol::Session;

use super::*;

/// The region unloaded and reloaded.
const SUBJECT: RegionId = RegionId(10);
/// The region the migrant comes from, pinned.
const SOURCE: RegionId = RegionId(11);
/// The region the player's row reloads the subject from, two cells off it.
const NEAR_REGION: RegionId = RegionId(12);
/// The region the player's row unloads the subject from, five cells off it, pinned.
const AWAY: RegionId = RegionId(13);

/// The tick after which the test makes the subject's records.
const EDIT: u32 = 4;
/// The tick after which the player's row leaves for [`AWAY`].
const LEAVE: u32 = 8;
/// The tick after which the streamed session saves, and the player's row moves to
/// [`NEAR_REGION`].
const NEAR: u32 = 12;
/// The first compared tick, after which the player's row moves into the subject.
const BACK: u32 = 16;
/// The session's last tick, the second compared.
const LAST: u32 = 24;

/// The default policy, the streamed session's.
const STREAMED: RegionPolicy =
    RegionPolicy { activation_radius: 1, streaming_radius: 2, release_radius: 3 };
/// The control's: the release radius alone wider.
const CONTROL: RegionPolicy = RegionPolicy { release_radius: 10, ..STREAMED };

/// The `n`th cooked row of `region`.
fn cooked(region: RegionId, n: u64) -> NetId {
    NetId::cooked(region.0 * 1000 + n)
}

fn net(id: NetId) -> StableKey {
    StableKey::Net(id)
}

fn data<T: Reflect>(value: T) -> ComponentData {
    ComponentData { component: T::KEY, bytes: lactose_reflect::bytemuck::bytes_of(&value).to_vec() }
}

fn mesh(asset: AssetId) -> MeshInstance {
    MeshInstance::new(AssetRef::<MeshAsset>::new(asset))
}

/// The cooked world, and the store's executor and pool, which outlive both sessions.
struct Cooked {
    cooked: CookedWorld,
    _store: (Executor, Io),
}

/// The four regions' baselines, their blobs and the layout, cooked into one pack and
/// mounted in a store whose index is fixed before anything is asked of it. The subject's
/// rows are one per record its unload writes; the source's one row is the migrant, whose
/// mesh only the source's set names. No row has a body or a collider, and nothing cooked is
/// a collision mesh (condition 4).
fn content() -> Cooked {
    let types = GAME.types().unwrap();
    let schemas: Vec<_> =
        types.registry().iter().map(|info| document_schema(info).unwrap()).collect();
    let row = |id, components| BaselineRow { id, components };
    let own = asset_of(SUBJECT);
    let cells = [
        (
            SUBJECT,
            0,
            vec![own],
            vec![
                row(cooked(SUBJECT, 1), vec![data(Counter(10))]),
                row(cooked(SUBJECT, 2), vec![data(Counter(20))]),
                row(cooked(SUBJECT, 3), vec![data(Counter(30)), data(mesh(own))]),
                row(cooked(SUBJECT, 4), vec![data(mesh(own))]),
            ],
        ),
        (
            SOURCE,
            1,
            vec![asset_of(SOURCE), stray()],
            vec![row(cooked(SOURCE, 1), vec![data(Counter(5)), data(mesh(stray()))])],
        ),
        (NEAR_REGION, 2, vec![asset_of(NEAR_REGION)], vec![]),
        (AWAY, 5, vec![asset_of(AWAY)], vec![]),
    ];
    let mut assets: Vec<(AssetId, CookedAsset)> = vec![(stray(), blob())];
    let mut entries = Vec::new();
    for (region, x, set, rows) in cells {
        assets.push((asset_of(region), blob()));
        let set = AssetSet::from_iter(set);
        let baseline = Baseline::from_rows(set, schemas.iter().cloned(), rows).unwrap();
        assets.push(RegionBaseline::cook(&baseline));
        let baseline = baseline.content_hash();
        entries.push(LayoutEntry { region: region.0, x, y: 0, seed: 100 + region.0, baseline });
    }
    let layout = RegionLayout::from_entries(entries).unwrap();
    assets.push(layout.cook());
    let mut pack = PackBuilder::new();
    for (id, cooked) in &assets {
        pack.add(*id, cooked, Storage::Raw).unwrap();
    }
    let pack = pack.finish().unwrap();

    let executor = start_executor(Workers::default()).unwrap();
    let platform = executor.platform().as_ref();
    let io = Io::start(platform, IoConfig::for_platform(platform)).unwrap();
    // A test is a process of its own under nextest, and two processes never replace into
    // one directory (`Io::replace`).
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("reload")
        .join(std::process::id().to_string());
    executor.block_on(io.create_dir_all(dir.clone())).unwrap();
    let path = dir.join("content.pack");
    executor.block_on(io.replace(path.clone(), pack)).unwrap();
    let loaders = vec![
        ErasedLoader::new(BlobLoader(Arc::new(Loads::default()))),
        ErasedLoader::new(RegionLayoutLoader),
    ];
    let store = Arc::new(Store::new(executor.clone(), io.clone(), loaders).unwrap());
    executor.block_on(store.mount(path)).unwrap();
    store.request_newest(RegionLayout::ID, LoadPriority(255));
    executor.block_on(store.settled());
    let Readiness::Ready(layout) = store.newest(RegionLayout::ID) else {
        panic!("the layout is published");
    };
    let layout = layout.downcast::<RegionLayout>().unwrap();
    Cooked { cooked: CookedWorld { store, layout }, _store: (executor, io) }
}

/// A region's rows as their persistent columns: each row's ID, owner and persistent
/// components, in the export's order.
type Rows = Vec<(NetId, Option<NetId>, Vec<ComponentData>)>;

fn rows(world: &World, region: RegionId) -> Rows {
    let exported = world.export_region(region).unwrap();
    assert!(exported.resources.is_empty(), "condition 3: the region has no resource");
    exported.rows.into_iter().map(|row| (row.id, row.owner, row.components)).collect()
}

/// Records as `(kind, row)`, in their order.
type Kinds = Vec<(&'static str, NetId)>;

/// The records the subject's unload wrote.
fn kinds(server: &Server) -> Kinds {
    let Some(StoredRegion::Records { records, .. }) = server.kept().get(&SUBJECT) else {
        panic!("the subject is kept as records");
    };
    let overlay = records.overlay.as_ref().expect("the subject is not in its cooked state");
    let kind = |record: &Record| match *record {
        Record::Spawn { id, .. } => ("Spawn", id),
        Record::SpawnFromBaseline { id, .. } => ("SpawnFromBaseline", id),
        Record::Destroy { id } => ("Destroy", id),
        Record::AddComponent { id, .. } => ("AddComponent", id),
        Record::RemoveComponent { id, .. } => ("RemoveComponent", id),
        Record::SetField { id, .. } => ("SetField", id),
        Record::OwnershipChange { id, .. } => ("OwnershipChange", id),
    };
    overlay.records().iter().map(kind).collect()
}

/// What one session recorded, and what the test compares.
struct Run {
    hashes: BTreeMap<u32, u64>,
    regions: BTreeMap<u32, Vec<RegionId>>,
    /// The subject's mode after each tick, `None` where it is not loaded.
    modes: BTreeMap<u32, Option<RegionMode>>,
    /// The version of the migrant's mesh in the subject's table after each tick.
    widened: BTreeMap<u32, Option<AssetVersion>>,
    /// The subject's rows as the player's row leaves.
    before: Rows,
    /// The subject's rows at [`BACK`].
    reloaded: Rows,
    /// The ID of the row spawned at [`EDIT`].
    spawned: NetId,
    /// The streamed session's: its unload's records, and the save it took while the
    /// subject was unloaded, encoded.
    unloaded: Option<(Kinds, Vec<u8>)>,
}

/// The test's edits at [`EDIT`]: one change of each kind an unload writes a record for,
/// and the migrant moved in. Returns the spawned row's ID.
fn edit(world: &mut World) -> NetId {
    let subject = |n| net(cooked(SUBJECT, n));
    // An owner set, a row destroyed, a component removed and one added. The first row's
    // counter changes too, counted while the subject is `Simulated`.
    world.insert(subject(1), OwnedBy { owner: EntityRef::new(subject(4)) }).unwrap();
    world.despawn(subject(2)).unwrap();
    world.remove::<Counter>(subject(3)).unwrap();
    world.insert(subject(4), Counter(40)).unwrap();
    // A row spawned at run time.
    let spawned = world.allocate_net_id().unwrap();
    world.spawn(net(spawned), SUBJECT, (Counter(0),)).unwrap();
    // The migrant: a cooked row of the source, whose mesh the subject's set does not name.
    world.move_to_region(net(cooked(SOURCE, 1)), SUBJECT).unwrap();
    spawned
}

fn move_player(server: &mut Server, region: RegionId) {
    let world = server.simulation_mut().world_mut();
    let player = player_entity(world, PlayerId(1)).expect("the player's row");
    world.move_to_region(player, region).unwrap();
}

/// One session of [`LAST`] steps under `policy`, recorded as `name`; `streamed` takes the
/// save at [`NEAR`].
fn session(runner: &Session, content: &Cooked, name: &str, policy: RegionPolicy) -> Run {
    let streamed = policy == STREAMED;
    let (executor, layout) = configured(runner);
    let atlas = RegionAtlas::from_layout(&content.cooked.layout).unwrap();
    let regions = RegionControl::Anchored { atlas, pinned: BTreeSet::from([SOURCE, AWAY]) };
    let mut config = WorldConfig { layout, regions, policy, ..WorldConfig::headless() };
    config.stream.pace = StreamPace::Lockstep;
    let mut server =
        build_server(&executor, &GAME, config, Start::Fresh, content.cooked.clone()).unwrap();
    let applied = applied(runner, &executor, &server);
    let mut recorder = runner.recorder(name, &applied).map_err(protocol_error).unwrap();

    let mut run = Run {
        hashes: BTreeMap::new(),
        regions: BTreeMap::new(),
        modes: BTreeMap::new(),
        widened: BTreeMap::new(),
        before: Rows::new(),
        reloaded: Rows::new(),
        spawned: NetId::cooked(0),
        unloaded: None,
    };
    let mut first = true;
    for _ in 0..LAST {
        let mut input = TickInput::default();
        if std::mem::take(&mut first) {
            input.sessions.insert(PlayerId(1), SessionEvent::Join { region: SUBJECT });
        }
        let stepped = executor.block_on(server.step(&executor, input)).map_err(Box::new);
        let (stepped, output) = stepped.expect("the step");
        server = stepped;
        assert!(output.failures.is_empty(), "{:?}", output.failures);
        let tick = server.tick().0;
        let hash = server.hash().unwrap();
        recorder.record(tick, hash).map_err(protocol_error).unwrap();
        run.hashes.insert(tick, hash);
        let world = server.simulation().world();
        run.regions.insert(tick, world.regions().collect());
        run.modes.insert(tick, world.region_mode(SUBJECT));
        let table = world.region_assets(SUBJECT).map(|pinned| pinned.table().get(stray()));
        run.widened.insert(tick, table.flatten());
        let physics = world.service::<Physics>().expect("the world's solver");
        assert_eq!(physics.body_count(), 0, "condition 4: no body, tick {tick}");
        assert_eq!(physics.collision(SUBJECT), None, "condition 4: no collision, tick {tick}");

        match tick {
            EDIT => {
                assert_eq!(world.region_mode(SUBJECT), Some(RegionMode::Simulated));
                assert!(world.region_mode(SOURCE).is_some(), "the source is loaded");
                run.spawned = edit(server.simulation_mut().world_mut());
            }
            LEAVE => {
                move_player(&mut server, AWAY);
                run.before = rows(server.simulation().world(), SUBJECT);
            }
            NEAR => {
                if streamed {
                    assert_eq!(world.region_mode(SUBJECT), None, "the subject is unloaded");
                    let kinds = kinds(&server);
                    let (saving, saved) =
                        executor.block_on(server.save_point(&executor)).map_err(Box::new).unwrap();
                    let encoded = executor.block_on(saving.encode_save(&executor, saved));
                    run.unloaded = Some((kinds, encoded.expect("the save encodes")));
                    server = saving;
                } else {
                    assert_eq!(world.region_mode(SUBJECT), Some(RegionMode::Frozen));
                }
                move_player(&mut server, NEAR_REGION);
            }
            BACK => {
                run.reloaded = rows(world, SUBJECT);
                move_player(&mut server, SUBJECT);
            }
            _ => {}
        }
    }
    let stats = server.stream();
    assert_eq!(stats.lockstep_unasked_tables, 0, "condition 2: no table nobody asked for");
    server.shutdown();
    if let Some(log) = executor.execution_log() {
        runner.write_execution_log(name, log.as_bytes()).map_err(protocol_error).unwrap();
    }
    executor.shutdown();
    run
}

/// Q10 of the rulings: a second world starts from the save the streamed session took while
/// the subject was unloaded, over the same store. Nothing is pinned there, since a pinned
/// region is `Simulated` whatever the anchors: player 2 joins in the near region, and the
/// join, held until that region loads, is an anchor two cells off the subject, which loads
/// `Frozen`. Its persistent columns are then the ones it was unloaded with, key by key. The
/// second world's steps are not recorded.
fn second_world(content: &Cooked, saved: &[u8]) -> Rows {
    let executor = executor();
    let saved = load(&GAME, saved).expect("the save loads");
    let atlas = RegionAtlas::from_layout(&content.cooked.layout).unwrap();
    let regions = RegionControl::Anchored { atlas, pinned: BTreeSet::new() };
    let mut config = WorldConfig { regions, ..WorldConfig::headless() };
    config.stream.pace = StreamPace::Lockstep;
    let start = Start::Loaded(saved);
    let mut server = build_server(&executor, &GAME, config, start, content.cooked.clone()).unwrap();
    let mut first = true;
    for _ in 0..8 {
        if server.simulation().world().region_mode(SUBJECT).is_some() {
            break;
        }
        let mut input = TickInput::default();
        if std::mem::take(&mut first) {
            input.sessions.insert(PlayerId(2), SessionEvent::Join { region: NEAR_REGION });
        }
        let stepped = executor.block_on(server.step(&executor, input));
        server = stepped.map_err(Box::new).expect("the step").0;
    }
    let world = server.simulation().world();
    assert_eq!(world.region_mode(SUBJECT), Some(RegionMode::Frozen), "loaded, frozen");
    let rows = rows(world, SUBJECT);
    server.shutdown();
    executor.shutdown();
    rows
}

/// The milestone 3 plan's criterion 4 and its control (module documentation).
#[test]
fn an_unloaded_region_reloads_to_the_hash_of_a_control_that_kept_it() {
    let runner = Session::from_env().map_err(protocol_error).unwrap();
    let name = "lactose_app::stream::reload::\
                an_unloaded_region_reloads_to_the_hash_of_a_control_that_kept_it";
    let content = content();
    let streamed = session(&runner, &content, &format!("{name}::streamed"), STREAMED);
    let control = session(&runner, &content, &format!("{name}::control"), CONTROL);

    // The subject's records, one of each kind an unload writes. An unload never writes
    // `SetField`: the diff writes a changed component whole (D129).
    let (kinds, saved) = streamed.unloaded.clone().expect("the streamed session's save");
    let subject = |n| cooked(SUBJECT, n);
    let mut expected = vec![
        ("AddComponent", subject(1)),
        ("OwnershipChange", subject(1)),
        ("Destroy", subject(2)),
        ("RemoveComponent", subject(3)),
        ("AddComponent", subject(4)),
        ("Spawn", streamed.spawned),
        ("SpawnFromBaseline", cooked(SOURCE, 1)),
    ];
    let mut found = kinds.clone();
    expected.sort_unstable();
    found.sort_unstable();
    assert_eq!(found, expected, "the records, in their order: {kinds:?}");

    // Condition 1: the migrant still names the asset that widened the set at the unload.
    let migrant = streamed.before.iter().find(|row| row.0 == cooked(SOURCE, 1));
    let named = migrant.is_some_and(|row| row.2.contains(&data(mesh(stray()))));
    assert!(named, "the migrant's mesh: {:?}", streamed.before);

    // The migrant's mesh widened the subject's table before the unload, in both sessions,
    // and is in the streamed session's reloaded table, resolved from the records.
    for tick in [LEAVE, BACK] {
        assert!(streamed.widened[&tick].is_some(), "widened at {tick}: {:?}", streamed.widened);
        assert_eq!(streamed.widened[&tick], control.widened[&tick]);
    }

    // The streamed session unloaded the subject and the control kept it, `Frozen`.
    let away = (LEAVE + 1)..=NEAR;
    assert!(away.clone().all(|tick| streamed.modes[&tick].is_none()), "{:?}", streamed.modes);
    let frozen = Some(RegionMode::Frozen);
    assert!(away.clone().all(|tick| control.modes[&tick] == frozen), "{:?}", control.modes);

    // Reloaded, the subject's persistent columns are the ones it was unloaded with.
    assert_eq!(streamed.before, control.before);
    assert_eq!(streamed.reloaded, streamed.before, "the reload, key by key");
    assert_eq!(control.reloaded, control.before);
    // And so are they in a second world started from the save taken while it was unloaded.
    assert_eq!(second_world(&content, &saved), streamed.before, "the save, key by key");

    // Both sessions step the subject again from the same tick.
    let stepped = |run: &Run| {
        let simulated = Some(RegionMode::Simulated);
        run.modes.iter().find(|&(&tick, &mode)| tick > BACK && mode == simulated).map(|(t, _)| *t)
    };
    assert_eq!(stepped(&streamed), Some(BACK + 1));
    assert_eq!(stepped(&control), Some(BACK + 1));

    // Condition 5, then the hashes, at the two compared ticks.
    for tick in [BACK, LAST] {
        assert_eq!(streamed.regions[&tick], control.regions[&tick], "the regions at {tick}");
        assert!(streamed.regions[&tick].contains(&SUBJECT));
        assert_eq!(streamed.hashes[&tick], control.hashes[&tick], "the hashes at {tick}");
    }
    assert_eq!((streamed.modes[&BACK], control.modes[&BACK]), (frozen, frozen));
    assert_eq!(streamed.modes[&LAST], Some(RegionMode::Simulated));
}
