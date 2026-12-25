//! What one client step does with frames that name an entity and change its region's
//! relevance, and what the packer sends of an entity that left a region between the cut
//! of its document and its opening (milestone 4's plan, decision 5.2, and the notes of
//! the plan's eighth review).
//!
//! First the hook's rule for a step that pops several frames, over frames built by hand
//! and a world with no network: an entry of a frame is left out when a later frame of
//! the same step changes the relevance of the region the entry would put its entity in,
//! or of the region its entity resides in. Each case runs twice, with every frame popped
//! in the step of its own tick and with all of them popped in one step, and the two
//! worlds must be equal: the step's sync point unloads and loads before the hook writes,
//! so without the rule one step leaves an entity or a value the separate steps do not.
//! Every test of the file runs over the replicated world and over the prediction world,
//! each with the hook it ships with.
//!
//! Then the orders the plan's reviewer found with a model of the rules, each written out
//! over the model packer, the model receiver and a real client world: the tombstone that
//! must name a key, the entity two documents placed, the two orders of a load refused
//! for an entity the client still holds, and the full frame held back with a region that
//! left and returned behind it.

use crate::common;

use std::collections::BTreeMap;

use common::*;
use lactose_asset_api::AssetSet;
use lactose_bundle::{AuthoredGuid, Baseline, BaselineRow, cooked_net_id};
use lactose_core::{ComponentKey, PlayerId, PredictionKey, StableKey, Tick};
use lactose_ecs::{Executor, RegionId, WorldKind};
use lactose_net_api::{RegionChange, StagedFrame, StagedSpawn, Tombstone, TombstoneCause};
use lactose_reflect::Reflect;

const R1: RegionId = REGIONS[0];
const R2: RegionId = REGIONS[1];
const R3: RegionId = REGIONS[2];

/// The client worlds every order runs over.
const BOTH: [WorldKind; 2] = [WorldKind::Client, WorldKind::Prediction];

// ---- Frames built by hand ----

/// A client world of `kind` at tick 20 with `regions` loaded from a full frame for tick 1.
fn client_with(kind: WorldKind, regions: &[RegionId]) -> (LoneClient, Executor) {
    let executor = executor(1);
    let mut client = LoneClient::new(kind, Tick(0));
    let mut full = StagedFrame::resync(Tick(1));
    for &region in regions {
        let message = relevance(region, client.app.baselines.of(region), Tick(1));
        full.regions.insert(region, RegionChange::Relevant(message));
    }
    client.push(full);
    client.step_to(&executor, 20);
    assert_eq!(client.world().regions().collect::<Vec<_>>(), regions);
    (client, executor)
}

fn spawn_frame(tick: u32, key: StableKey, region: RegionId, x: i32) -> StagedFrame {
    let mut frame = StagedFrame::new(Tick(tick));
    let spawn = StagedSpawn {
        origin: None,
        region,
        slot: None,
        components: vec![data(Position { x, y: 2 })],
    };
    frame.spawns.insert(net_of(key), spawn);
    frame
}

fn region_frame(tick: u32, region: RegionId, relevant: bool, client: &LoneClient) -> StagedFrame {
    let mut frame = StagedFrame::new(Tick(tick));
    let change = if relevant {
        RegionChange::Relevant(relevance(region, client.app.baselines.of(region), Tick(tick)))
    } else {
        RegionChange::Irrelevant
    };
    frame.regions.insert(region, change);
    frame
}

fn left(region: RegionId, tick: u32) -> Tombstone {
    Tombstone { region, tick: Tick(tick), cause: TombstoneCause::Left }
}

/// What the tests compare of a client's world: its regions, its replicated rows, and the
/// entities that carry the unreplicated `Mover`, which only a region's load gives.
type Held =
    (Vec<RegionId>, BTreeMap<(StableKey, ComponentKey), (RegionId, Vec<u8>)>, Vec<StableKey>);

fn held(client: &LoneClient) -> Held {
    let world = client.world();
    let rows = replicated_rows(world);
    let mut movers: Vec<StableKey> = rows.keys().map(|&(key, _)| key).collect();
    movers.dedup();
    movers.retain(|&key| world.get::<Mover>(key).is_some());
    (world.regions().collect(), rows, movers)
}

/// [`popped_in`] over each client world, handing `check` the client that popped the frames
/// in one step; the replicated world's has left out `left_out` and nothing else.
fn popped_in_one_step(
    setup: fn(WorldKind) -> (LoneClient, Executor),
    build: &dyn Fn(&LoneClient) -> Vec<StagedFrame>,
    left_out: &[(&'static str, StableKey, RegionId)],
    check: &dyn Fn(&LoneClient),
) {
    for kind in BOTH {
        let client = popped_in(kind, setup, build);
        check(&client);
        if kind == WorldKind::Client {
            assert_eq!(client.left_out(), left_out);
        }
    }
}

/// Runs the frames `build` makes, all for ticks 21 to 29, through two clients `setup`
/// makes: one that pops each frame in the step of its own tick, and one that is at tick
/// 30 when they arrive and pops them all in one step, as after a hold. Returns the
/// second, having checked that no load was refused and that both hold the same.
fn popped_in(
    kind: WorldKind,
    setup: fn(WorldKind) -> (LoneClient, Executor),
    build: &dyn Fn(&LoneClient) -> Vec<StagedFrame>,
) -> LoneClient {
    let (mut apart, executor) = setup(kind);
    for frame in build(&apart) {
        apart.push(frame);
    }
    apart.step_to(&executor, 31);
    assert!(apart.left_out().is_empty(), "nothing is left out of a frame popped alone");

    let (mut together, executor) = setup(kind);
    together.step_to(&executor, 30);
    for frame in build(&together) {
        together.push(frame);
    }
    together.step_to(&executor, 31);
    for app in [&apart.app, &together.app] {
        assert_eq!((app.load_failures, app.refused_in_replays, app.asked_by_predictor), (0, 0, 0));
        assert_eq!(*app.reports.skipped.lock().unwrap(), [], "no entry is refused");
    }
    assert_eq!(
        held(&together),
        held(&apart),
        "one step of {kind:?} leaves what separate steps leave"
    );
    together
}

/// The eighth review's suspected ghost. The server spawned the entity into R1, R1 left
/// the client's relevance with the entity in it (the tombstone `Left(R1)` the client
/// settles by the unload), the entity moved on, and R1 came back with a document that
/// lacks it. One step pops all three frames: it unloads and loads R1 first, so the spawn
/// of the first frame must not enter the R1 the third frame loaded.
#[test]
fn a_spawn_into_a_region_a_later_frame_of_the_step_takes_out_leaves_no_ghost() {
    let build = |client: &LoneClient| {
        let mut leave = region_frame(23, R1, false, client);
        leave.despawns.insert(key(7), left(R1, 23));
        vec![spawn_frame(22, key(7), R1, 1), leave, region_frame(24, R1, true, client)]
    };
    let setup = |kind| client_with(kind, &[R1]);
    popped_in_one_step(setup, &build, &[("spawn", key(7), R1)], &|client| {
        assert_eq!(client.world().regions().collect::<Vec<_>>(), [R1]);
        assert!(!client.world().contains(key(7)), "the entity left with the region it was in");
    });
}

/// The same hazard for a move: the entity moves from R2 into R1, and R1 leaves and
/// returns without it in later frames of the step. The move must not carry the entity
/// into the R1 the step loaded; where it then stands is settled by its `Left` tombstone.
#[test]
fn a_move_into_a_region_a_later_frame_of_the_step_takes_out_leaves_no_ghost() {
    fn setup(kind: WorldKind) -> (LoneClient, Executor) {
        let (mut client, executor) = client_with(kind, &[R1, R2]);
        client.push(spawn_frame(2, key(7), R2, 1));
        client.step_to(&executor, 21);
        assert_eq!(client.world().region_of(key(7)), Some(R2));
        (client, executor)
    }
    let build = |client: &LoneClient| {
        let mut moved = StagedFrame::new(Tick(22));
        moved.moves.insert(key(7), R1);
        let mut leave = region_frame(23, R1, false, client);
        leave.despawns.insert(key(7), left(R1, 23));
        vec![moved, leave, region_frame(24, R1, true, client)]
    };
    popped_in_one_step(setup, &build, &[("move", key(7), R1)], &|client| {
        let world = client.world();
        assert!(!world.contains(key(7)), "the entity left with the region it moved into");
    });
}

/// A full frame behind an older frame in one step: the step loads exactly the full
/// frame's regions, so nothing of the older frame reaches them: the entity it spawned,
/// which the full frame does not name, is left out, and its older row of an entity the
/// full frame names finds no entity, since that one went with its region and comes back
/// by the full frame's own spawn.
#[test]
fn a_frame_before_a_full_frame_of_the_same_step_writes_nothing() {
    fn setup(kind: WorldKind) -> (LoneClient, Executor) {
        let (mut client, executor) = client_with(kind, &[R1]);
        client.push(spawn_frame(2, key(8), R1, 1));
        client.step_to(&executor, 21);
        (client, executor)
    }
    let build = |client: &LoneClient| {
        let mut older = spawn_frame(22, key(7), R1, 1);
        let stale = data(Position { x: 5, y: 2 }).bytes;
        assert!(older.push_row(key(8), Position::KEY, Tick(22), false, &stale));
        let mut full = StagedFrame::resync(Tick(24));
        let message = relevance(R1, client.app.baselines.of(R1), Tick(24));
        full.regions.insert(R1, RegionChange::Relevant(message));
        full.spawns.extend(spawn_frame(24, key(8), R1, 9).spawns);
        vec![older, full]
    };
    popped_in_one_step(setup, &build, &[("spawn", key(7), R1)], &|client| {
        assert!(!client.world().contains(key(7)), "the full frame does not name the entity");
        assert_eq!(client.world().get::<Position>(key(8)).map(|at| at.x), Some(9));
    });
}

/// What only the full frame says: no frame of the step names R2, which the full frame's
/// regions leave out and so unload. The older frame's spawn into it is left out, as one into
/// a region a frame takes out by name is, and not refused by a world that lacks the region;
/// and no alias is made for an entity that did not enter.
#[test]
fn a_spawn_into_a_region_a_full_frame_of_the_step_drops_is_left_out() {
    let origin = PredictionKey { player: PlayerId(2), input_tick: Tick(3), ordinal: 1 };
    let shot = StableKey::Predicted(origin);
    let build = |client: &LoneClient| {
        let mut older = StagedFrame::new(Tick(22));
        let components = vec![data(Position { x: 1, y: 2 })];
        let spawn = StagedSpawn { origin: Some(origin), region: R2, slot: None, components };
        older.spawns.insert(net_of(key(77)), spawn);
        let mut full = StagedFrame::resync(Tick(24));
        let message = relevance(R1, client.app.baselines.of(R1), Tick(24));
        full.regions.insert(R1, RegionChange::Relevant(message));
        vec![older, full]
    };
    let setup = |kind| client_with(kind, &[R1, R2]);
    popped_in_one_step(setup, &build, &[("spawn", shot, R2)], &|client| {
        assert_eq!(client.world().regions().collect::<Vec<_>>(), [R1]);
        assert!(!client.world().contains(shot));
        assert_eq!(client.world().alias(origin), None);
    });
}

/// A cooked entity of R1, with the unreplicated `Mover` no spawn carries.
fn cooked_key() -> StableKey {
    StableKey::Net(cooked_net_id(AuthoredGuid([7; 16]), AuthoredGuid([3; 16]), &[]))
}

/// A client with R2 loaded and the cooked entity spawned into it by a frame, as an
/// entity the server named under a handle; R1 is cooked with that entity and not loaded.
fn held_in_r2_and_cooked_in_r1(kind: WorldKind) -> (LoneClient, Executor) {
    let (mut client, executor) = client_with(kind, &[R2]);
    let components = vec![data(Position { x: 9, y: 9 }), data(Health(9)), data(Mover(0))];
    let rows = vec![BaselineRow { id: net_of(cooked_key()), components }];
    let baseline = Baseline::from_rows(AssetSet::new(), schemas(types().registry()), rows);
    client.cook(R1, baseline.expect("a cooked baseline"));
    let mut spawn = spawn_frame(2, cooked_key(), R2, 1);
    spawn
        .spawns
        .get_mut(&net_of(cooked_key()))
        .expect("just made")
        .components
        .push(data(Health(1)));
    client.push(spawn);
    client.step_to(&executor, 21);
    assert_eq!(client.world().region_of(cooked_key()), Some(R2));
    (client, executor)
}

/// Why the rule reads "the region its entity resides in" and "changes", not only "takes
/// out". The entity was in R2 when the first frame was packed; R2 then left, the entity
/// moved to R1, and R1 was sent with a document that holds it. One step unloads R2 and
/// loads R1, so the first frame's row and removal would land on what the newer document
/// placed: R1 is not taken out by any frame, it is brought in.
#[test]
fn a_row_of_an_earlier_frame_does_not_reach_what_a_later_frame_of_the_step_loaded() {
    let build = |client: &LoneClient| {
        let mut older = StagedFrame::new(Tick(22));
        let stale = data(Position { x: 5, y: 5 }).bytes;
        assert!(older.push_row(cooked_key(), Position::KEY, Tick(22), false, &stale));
        older.removed.insert((cooked_key(), Health::KEY));
        vec![older, region_frame(23, R2, false, client), region_frame(24, R1, true, client)]
    };
    let left_out = [("removal", cooked_key(), R1), ("row", cooked_key(), R1)];
    popped_in_one_step(held_in_r2_and_cooked_in_r1, &build, &left_out, &|client| {
        let world = client.world();
        assert_eq!(world.region_of(cooked_key()), Some(R1));
        assert_eq!(world.get::<Position>(cooked_key()).map(|at| at.x), Some(9), "the document's");
        assert_eq!(world.get::<Health>(cooked_key()), Some(&Health(9)), "the document's");
    });
}

/// The same order with a tombstone: the entity left R2 for a region the client does not
/// have, which the first frame says, and was in R1 when R1's document was cut. Applied
/// after the step's load, the tombstone would despawn the entity the document placed,
/// which would then come back by a spawn without its unreplicated rows.
#[test]
fn a_tombstone_of_an_earlier_frame_does_not_despawn_what_a_later_frame_of_the_step_loaded() {
    let build = |client: &LoneClient| {
        let mut older = StagedFrame::new(Tick(22));
        older.despawns.insert(cooked_key(), left(R3, 22));
        // The tombstone owed follows the entity, so the newest frame names where it is.
        let mut newest = region_frame(24, R1, true, client);
        newest.despawns.insert(cooked_key(), left(R1, 24));
        vec![older, region_frame(23, R2, false, client), newest]
    };
    let left_out = [("tombstone", cooked_key(), R1)];
    popped_in_one_step(held_in_r2_and_cooked_in_r1, &build, &left_out, &|client| {
        let world = client.world();
        assert_eq!(world.region_of(cooked_key()), Some(R1));
        assert!(world.get::<Mover>(cooked_key()).is_some(), "as the document placed it");
    });
}

// ---- The reviewer's orders, over the model ----

fn ticks(replication: &mut Replication, executor: &Executor, n: u32) {
    for _ in 0..n {
        replication.tick(executor);
    }
}

fn full_frames(replication: &Replication) -> usize {
    replication.frames.iter().filter(|frame| frame.full).count()
}

/// A tombstone must name the key of an entity nothing of which is acknowledged under its
/// present handle. The region's document places the entity; it leaves and comes back
/// before the region opens; at the opening it is sent whole, and that packet is lost; it
/// leaves again for a region the client does not have. The client holds the entity from
/// the document and never heard a handle for it, so a tombstone under the handle would
/// be dropped as unknown and the entity would stand for good.
#[test]
fn an_entity_never_acknowledged_under_its_handle_leaves_by_a_tombstone_that_names_its_key() {
    for kind in BOTH {
        let (mut replication, executor) = settled_in(kind, &[(1, R1), (2, R2)], &[R1]);
        let entity = key(2);
        replication.change(Change::Relevant(R2, true));
        replication.tick(&executor);
        replication.world_mut().move_to_region(entity, R3).unwrap();
        replication.tick(&executor);
        assert!(replication.model.interest.regions.withholds(entity), "it left after the cut");
        assert_eq!(replication.client().world().region_of(entity), Some(R2), "the document's");

        replication.world_mut().move_to_region(entity, R2).unwrap();
        replication.link.loss = 100;
        replication.tick(&executor);
        replication.link.loss = 0;
        assert!(replication.model.opened(R2), "the client answered on the reliable channel");
        let interest = replication.model.interest.entities[&entity];
        assert!(interest.acked.is_none() && interest.tombstone.is_none(), "sent whole, and lost");

        replication.world_mut().move_to_region(entity, R3).unwrap();
        replication.tick(&executor);
        assert!(replication.model.interest.entities[&entity].tombstone_by_key());
        assert_eq!(replication.receiver.handles.handle_of(entity), None, "no handle ever arrived");
        assert!(replication.client().world().contains(entity));

        ticks(&mut replication, &executor, 6);
        assert!(!replication.client().world().contains(entity), "the tombstone found it by key");
        let stats = replication.receiver.stats;
        assert!(stats.key_tombstones > 0 && stats.unknown_tombstones == 0, "{stats:?}");
        replication.assert_converged("a tombstone by key");
    }
}

/// An entity two documents placed is sent what became of it when the last of them is let
/// go, and a region that left unopened is let go at the delivery of its leave. R3's
/// document holds the entity; it moves to R2, whose document holds it too; it is
/// destroyed. R3 opens: the entity waits, since R2's set still holds it. R2 leaves before
/// the client's store answered for it, so it never opens. When the reliable channel
/// reports that leave delivered the set ends, and the `Destroyed` tombstone goes out by
/// key to the client that holds the entity in R3 as R3's document placed it.
#[test]
fn an_entity_two_documents_placed_is_settled_when_the_last_of_them_is_let_go() {
    for kind in BOTH {
        let (mut replication, executor) = settled_in(kind, &[(1, R1), (2, R3)], &[R1]);
        let entity = key(2);
        replication.app.store_delay = (2, 2);
        replication.change(Change::Relevant(R3, true));
        replication.tick(&executor);
        replication.world_mut().move_to_region(entity, R2).unwrap();
        replication.tick(&executor);
        // The store's answer for R3 is fixed; the one for R2 comes after R2 has left.
        replication.app.store_delay = (8, 8);
        replication.change(Change::Relevant(R2, true));
        replication.tick(&executor);
        replication.world_mut().despawn(entity).unwrap();
        ticks(&mut replication, &executor, 2);

        assert!(replication.model.opened(R3) && !replication.model.opened(R2));
        let sets = replication.model.interest.regions.sets();
        assert_eq!(sets.len(), 1, "R3's ended at its opening: {sets:?}");
        assert!(sets[0].region == R2 && sets[0].keys.contains(&entity), "{sets:?}");
        assert!(
            !replication.model.interest.entities.contains_key(&entity),
            "it waits for R2's set"
        );
        assert_eq!(replication.client().world().region_of(entity), Some(R3), "R3's document's");

        replication.change(Change::Relevant(R2, false));
        replication.tick(&executor);
        replication.tick(&executor);
        assert_eq!(
            replication.model.interest.regions.sets().len(),
            1,
            "until the leave is delivered"
        );
        assert!(replication.client().world().contains(entity));

        ticks(&mut replication, &executor, 8);
        assert!(!replication.client().world().contains(entity), "no ghost in R3");
        assert!(replication.receiver.stats.key_tombstones > 0);
        assert!(!replication.app.loaded.contains_key(&R2), "R2 left before its store answered");
        assert_eq!(full_frames(&replication), 1, "no resync");
        replication.assert_converged("the set of a region that left unopened");
    }
}

/// A load refused for an entity the client still holds under a handle. The entity moves
/// from an open region into one sent in the same tick, so that region's document holds
/// it and its `Left` tombstone travels beside the `Relevant`. A store that answers at
/// once loads in the step that pops both, where the load runs before the hook applies
/// the tombstone and meets the entity where the client still has it. The load is refused
/// through no fault of the region's: one resync, and nothing counted against it.
#[test]
fn a_load_that_meets_an_entity_held_under_a_handle_is_resynced_once() {
    for kind in BOTH {
        let (mut replication, executor) = settled_in(kind, &[(1, R1), (2, R1)], &[R1]);
        let entity = key(1);
        replication.world_mut().move_to_region(entity, R2).unwrap();
        replication.change(Change::Relevant(R2, true));
        ticks(&mut replication, &executor, 12);

        let app = &replication.app;
        assert_eq!((app.held_by_handle, app.held_by_document, app.load_failures), (1, 0, 0));
        assert_eq!(full_frames(&replication), 2, "the join's and the one the refusal asked for");
        assert_eq!(replication.client().world().region_of(entity), Some(R2));
        replication.assert_converged("refused by handle");
    }
}

/// The same order with a store that answers a tick late: the tombstone is applied in the
/// step before the load, which then meets nothing.
#[test]
fn a_late_load_meets_no_entity_its_tombstone_has_removed() {
    for kind in BOTH {
        let (mut replication, executor) = settled_in(kind, &[(1, R1), (2, R1)], &[R1]);
        replication.app.store_delay = (1, 1);
        replication.world_mut().move_to_region(key(1), R2).unwrap();
        replication.change(Change::Relevant(R2, true));
        ticks(&mut replication, &executor, 12);

        let app = &replication.app;
        assert_eq!((app.held_by_handle, app.held_by_document, app.load_failures), (0, 0, 0));
        assert_eq!(full_frames(&replication), 1);
        assert_eq!(replication.client().world().region_of(key(1)), Some(R2));
        replication.assert_converged("a late load");
    }
}

/// A load refused because two documents of different stamps place one entity. A full
/// frame's document of R3 holds the entity; the client holds the frame back while its
/// store answers. Meanwhile the entity moves to R2, which is sent with a document that
/// holds it too. The step that releases the full frame loads both documents, and the
/// second meets the entity the first placed: one resync, and nothing counted against
/// either region.
#[test]
fn two_documents_that_place_one_entity_are_resynced_once() {
    for kind in BOTH {
        let (mut replication, executor) = settled_in(kind, &[(1, R1), (2, R3)], &[R1, R3]);
        let entity = key(2);
        replication.app.store_delay = (6, 6);
        replication.change(Change::Resync);
        ticks(&mut replication, &executor, 2);
        replication.world_mut().move_to_region(entity, R2).unwrap();
        replication.change(Change::Relevant(R2, true));
        replication.tick(&executor);
        assert_eq!(replication.app.full_holds, 1, "the full frame waits for its regions");
        // R2's lookup, first asked when the full frame is released, answers in that step.
        replication.app.store_delay = (0, 0);
        ticks(&mut replication, &executor, 16);

        let app = &replication.app;
        assert_eq!((app.held_by_document, app.held_by_handle, app.load_failures), (1, 0, 0));
        assert!(app.full_holds > 1, "{} steps held the full frame", app.full_holds);
        assert_eq!(full_frames(&replication), 3, "the join's, the one asked for, the refusal's");
        assert_eq!(replication.client().world().region_of(entity), Some(R2));
        replication.assert_converged("refused by document");
    }
}

/// The ghost of the plan's eighth review, reached through the rules and not by hand. A
/// full frame names the entity in R2 and is held back while the client's store answers.
/// Behind it R2 leaves, the entity's `Left(R2)` tombstone is acknowledged, the entity
/// moves on, and R2 returns with a document that lacks it. The step that releases the
/// full frame pops all of it: it loads R2 from the newer document, so the full frame's
/// spawn must not enter it. Nothing would ever take the entity out again: the server
/// owes this client nothing of it.
#[test]
fn a_full_frame_spawn_into_a_region_that_left_and_returned_behind_it_leaves_no_ghost() {
    for kind in BOTH {
        let (mut replication, executor) = settled_in(kind, &[(1, R1), (2, R2)], &[R1, R2]);
        let entity = key(2);
        replication.app.store_delay = (6, 6);
        replication.change(Change::Resync);
        ticks(&mut replication, &executor, 2);
        replication.change(Change::Relevant(R2, false));
        replication.tick(&executor);
        replication.app.store_delay = (0, 0);
        ticks(&mut replication, &executor, 2);
        assert!(!replication.model.interest.entities.contains_key(&entity), "acknowledged");
        replication.world_mut().move_to_region(entity, R3).unwrap();
        replication.tick(&executor);
        replication.change(Change::Relevant(R2, true));
        replication.tick(&executor);
        assert!(replication.app.full_holds > 0, "the full frame waits for its regions");
        assert!(replication.client().world().contains(entity), "as before the resync, until then");

        ticks(&mut replication, &executor, 8);
        if kind == WorldKind::Client {
            let left_out = replication.app.reports.notes.lock().unwrap().left_out.clone();
            assert!(left_out.contains(&("spawn", entity, R2)), "{left_out:?}");
        }
        assert!(!replication.client().world().contains(entity), "no ghost in R2");
        assert_eq!(full_frames(&replication), 2, "no resync beyond the one asked for");
        replication.assert_converged("a region that left and returned behind a full frame");
    }
}
