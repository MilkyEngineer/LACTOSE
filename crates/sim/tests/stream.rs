//! Streaming (README, "Streaming"; D175): the atlas of a cooked layout, a streaming target
//! that loads a region ahead of any anchor, the urgency a requested region reports, and
//! the assets a resident names beyond its region's table.
//!
//! None of these records under SOUR: what they hold is session state.

#![forbid(unsafe_code)]

use crate::common;

use std::collections::BTreeSet;

use common::*;
use lactose_asset_api::{AssetFailure, AssetId, AssetRef, AssetSet};
use lactose_bundle::{LayoutEntry, RegionLayout};
use lactose_core::{ErrorKind, NetId, StableKey, Tick};
use lactose_ecs::{Executor, RegionId, RegionMode, WorldKind};
use lactose_reflect::component;
use lactose_sim::{
    AssetFailureEvent, RegionAtlas, RegionCell, RegionPolicy, RegionRequest, RegionUrgency,
    ResidentAssets, Simulation, SimulationBuilder, StreamingAnchor, StreamingTarget, TickInput,
};

/// A marker for typed asset references.
struct Model;

/// A component that names an asset: what a resident brings into a region.
#[component(key = "stream_test::skin", persistent)]
#[derive(PartialEq, Debug)]
struct Skin {
    #[field(id = 1)]
    model: AssetRef<Model>,
}

fn skin(asset: u64) -> Skin {
    Skin { model: AssetRef::new(AssetId::from_bits(asset)) }
}

/// A transient component that names an asset: session state, which no save writes and
/// which neither reader of a region's assets reads.
#[component(key = "stream_test::glow", transient)]
#[derive(PartialEq, Debug)]
struct Glow {
    #[field(id = 1)]
    model: AssetRef<Model>,
}

fn net(id: u64) -> StableKey {
    StableKey::Net(NetId::from_bits(id).unwrap())
}

const POLICY: RegionPolicy =
    RegionPolicy { activation_radius: 0, streaming_radius: 1, release_radius: 2 };

/// The game, with `Skin`; the streaming target is among `sim`'s own types.
fn streaming_game(pinned: bool) -> SimulationBuilder {
    let mut types = types();
    types.register::<Skin>().unwrap();
    types.register::<Glow>().unwrap();
    SimulationBuilder::new(WorldKind::Server, types)
        .setup(setup)
        .systems(register_systems)
        .inputs(Box::new(Inputs::default()))
        .sessions(Box::new(Sessions::default()))
        .regions(anchored(pinned))
        .policy(POLICY)
}

fn drive(
    executor: &Executor,
    driver: &mut Driver,
    simulation: Simulation,
    mut frame: TickInput,
) -> Simulation {
    driver.fill(&mut frame);
    let mut simulation = step(executor, simulation, frame);
    driver.observe(&mut simulation);
    simulation
}

fn ring(centre: RegionId, radius: u32) -> BTreeSet<RegionId> {
    atlas().within(cell_of(centre), radius).collect()
}

fn loads(requests: &[RegionRequest]) -> BTreeSet<RegionId> {
    requests
        .iter()
        .filter_map(|request| match *request {
            RegionRequest::Load { region } => Some(region),
            _ => None,
        })
        .collect()
}

/// `RegionAtlas::from_layout` is the one reading of a layout's integers as a region and a
/// cell, and gives the atlas `insert` would.
#[test]
fn an_atlas_reads_a_cooked_layout() {
    let entry = |region: u64, x: i32, y: i32| LayoutEntry { region, x, y, seed: 1, baseline: 2 };
    let layout = RegionLayout::from_entries([entry(9, 1, 0), entry(3, -1, 2), entry(5, 0, 0)])
        .expect("a layout");
    let atlas = RegionAtlas::from_layout(&layout).expect("the atlas");
    assert_eq!(atlas.len(), 3);
    assert_eq!(atlas.cell(RegionId(3)), Some(RegionCell { x: -1, y: 2 }));
    assert_eq!(atlas.region_at(RegionCell { x: 1, y: 0 }), Some(RegionId(9)));
    assert_eq!(atlas.region_at(RegionCell { x: 2, y: 2 }), None);
    let empty = RegionLayout::from_entries([]).expect("no region");
    assert!(RegionAtlas::from_layout(&empty).expect("the empty atlas").is_empty());
}

/// Verification row 84: a target loads its region and that region's ring `Frozen` with no
/// anchor near, keeps them loaded, and stops when it is removed; under `Directed` it does
/// nothing. The game's second phase reads `World::region_mode`.
#[test]
fn a_streaming_target_loads_its_region_frozen_ahead_of_any_anchor() {
    let executor = executor();
    let mut driver = Driver::default();
    let simulation = streaming_game(true).build().unwrap();
    let mut simulation = drive(&executor, &mut driver, simulation, TickInput::default());
    simulation = drive(&executor, &mut driver, simulation, TickInput::default());
    assert_eq!(loaded(&simulation).len(), 1, "the pinned region alone");
    driver.requests.clear();

    // A marker row of the pinned region carries the target: the player has no entity yet.
    let far = region_at(3, 3);
    let marker = net(0x7000_0001);
    simulation.world_mut().spawn(marker, PINNED, (Marker, StreamingTarget::new(far, 3))).unwrap();
    assert_eq!(simulation.world().region_mode(far), None);
    simulation = drive(&executor, &mut driver, simulation, TickInput::default());
    assert_eq!(loads(&std::mem::take(&mut driver.requests)), ring(far, 1));
    simulation = drive(&executor, &mut driver, simulation, TickInput::default());
    for _ in 0..8 {
        simulation = drive(&executor, &mut driver, simulation, TickInput::default());
        for region in ring(far, 1) {
            assert_eq!(simulation.world().region_mode(region), Some(RegionMode::Frozen));
        }
        assert_eq!(loaded(&simulation).len(), 1 + ring(far, 1).len());
    }
    assert!(driver.requests.is_empty(), "a target wanted nothing twice and released nothing");

    // The second phase: the game sees the region loaded and stops wanting it by target.
    simulation.world_mut().remove::<StreamingTarget>(marker).unwrap();
    for _ in 0..ring(far, 1).len() {
        simulation = drive(&executor, &mut driver, simulation, TickInput::default());
    }
    assert_eq!(loaded(&simulation).len(), 1, "with no target and no anchor the ring unloads");

    // A target whose region the atlas lacks wants nothing.
    simulation.world_mut().insert(marker, StreamingTarget::new(RegionId(5), 0)).unwrap();
    driver.requests.clear();
    simulation = drive(&executor, &mut driver, simulation, TickInput::default());
    assert!(loads(&driver.requests).is_empty());
    drop(simulation);
}

/// A requested region reports the best of its sources: priority first, then distance, and
/// a pinned region above all. A priority changes no region's mode and no hash.
#[test]
fn a_requested_region_reports_its_best_source() {
    let executor = executor();
    let west = region_at(0, 2);
    let run = |priority: u32| {
        let mut driver = Driver::default();
        let simulation = streaming_game(true).build().unwrap();
        let mut simulation = drive(&executor, &mut driver, simulation, join(1, west));
        let lifecycle = simulation.lifecycle();
        assert_eq!(lifecycle.urgency(PINNED), Some(RegionUrgency::PINNED));
        // A held join is an anchor at its region with priority zero.
        assert_eq!(lifecycle.urgency(west), Some(RegionUrgency { priority: 0, distance: 0 }));
        let near = region_at(1, 2);
        assert_eq!(lifecycle.urgency(near), Some(RegionUrgency { priority: 0, distance: 1 }));
        assert_eq!(lifecycle.urgency(region_at(4, 4)), None, "not requested");
        simulation = drive(&executor, &mut driver, simulation, TickInput::default());
        let key = player_entity(simulation.world_mut(), lactose_core::PlayerId(1)).unwrap();
        simulation.world_mut().insert(key, StreamingAnchor { priority }).unwrap();
        // A target beside it, at a higher priority and a greater distance from `between`.
        let target = StreamingTarget::new(region_at(4, 2), priority + 1);
        simulation.world_mut().insert(key, target).unwrap();
        // The anchor moves one region east, so `between` is newly wanted; no load is
        // answered from here, so it stays requested.
        simulation.world_mut().move_to_region(key, near).unwrap();
        driver.delay = u32::MAX;
        let mut hashes = Vec::new();
        for _ in 0..4 {
            simulation = drive(&executor, &mut driver, simulation, TickInput::default());
            hashes.push((simulation.hash().unwrap(), loaded(&simulation)));
        }
        let lifecycle = simulation.lifecycle();
        // `between` is within the release radius of both: the target's priority wins.
        let between = region_at(2, 2);
        assert!(lifecycle.is_requested(between));
        let best = RegionUrgency { priority: priority + 1, distance: 2 };
        assert_eq!(lifecycle.urgency(between), Some(best));
        assert_eq!(lifecycle.urgency(near), None, "loaded, so not requested");
        hashes
    };
    assert_eq!(run(0), run(7), "a priority reaches no row, no mode and no hash");
}

/// Verification row 66's live half: a spawn that names an asset beyond the region's table
/// is reported for the driver and is the tick-stamped failure; a resident that moved in is
/// reported and is no failure; a table that names the asset ends the reports.
#[test]
fn a_resident_that_names_an_asset_beyond_the_table_is_reported() {
    let executor = executor();
    let mut driver = Driver::default();
    let (centre, east) = (region_at(2, 2), region_at(3, 2));
    let simulation = streaming_game(false).build().unwrap();
    let mut simulation = drive(&executor, &mut driver, simulation, join(1, centre));
    simulation = drive(&executor, &mut driver, simulation, TickInput::default());
    assert!(simulation.lifecycle_mut().take_resident_assets().is_empty());
    assert!(simulation.lifecycle_mut().take_asset_failures().is_empty());

    // The driver's table for a region names one asset: the region's own number. The
    // reports are stamped with the next step's tick, whose sync point finds them.
    let tick = Tick(simulation.world().tick().0 + 1);
    let world = simulation.world_mut();
    world.spawn(net(0x7000_0010), centre, (skin(900),)).unwrap();
    world.spawn(net(0x7000_0011), centre, (skin(centre.0),)).unwrap();
    world.spawn(net(0x7000_0012), centre, (skin(AssetId::NONE.to_bits()),)).unwrap();
    // A transient component's asset is the game's to keep inside the table: not read.
    let glow = Glow { model: AssetRef::new(AssetId::from_bits(901)) };
    world.spawn(net(0x7000_0015), centre, (glow,)).unwrap();
    // A resident of `east` whose asset `east`'s table names moves into `centre`.
    world.spawn(net(0x7000_0013), east, (skin(east.0),)).unwrap();
    world.move_to_region(net(0x7000_0013), centre).unwrap();
    simulation = drive(&executor, &mut driver, simulation, TickInput::default());

    let named = AssetSet::from_iter([AssetId::from_bits(900), AssetId::from_bits(east.0)]);
    let found = simulation.lifecycle_mut().take_resident_assets();
    assert_eq!(found, [ResidentAssets { tick, region: centre, assets: named }]);
    let spawn =
        AssetFailure { id: AssetId::from_bits(900), version: None, kind: ErrorKind::NotFound };
    let failures = simulation.lifecycle_mut().take_asset_failures();
    assert_eq!(failures, [AssetFailureEvent { tick, failure: spawn }], "the move is no failure");
    assert!(simulation.world().contains(net(0x7000_0010)), "the entity stays where it is");

    // Nothing is reported twice, and a table that names both ends it.
    simulation = drive(&executor, &mut driver, simulation, TickInput::default());
    assert!(simulation.lifecycle_mut().take_resident_assets().is_empty());
    let mut frame = TickInput::default();
    frame.assets.insert(centre, table(&[(centre.0, 2), (900, 1), (east.0, 2)]));
    simulation = drive(&executor, &mut driver, simulation, frame);
    simulation.world_mut().spawn(net(0x7000_0014), centre, (skin(900),)).unwrap();
    simulation = drive(&executor, &mut driver, simulation, TickInput::default());
    assert!(simulation.lifecycle_mut().take_resident_assets().is_empty());
    assert!(simulation.lifecycle_mut().take_asset_failures().is_empty());
}
