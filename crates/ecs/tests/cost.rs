//! What a region costs as it leaves the world and as it enters it (README, Regions): an
//! unload with the export before it, and a load of the same rows, in worlds of different
//! sizes. A figure, not a gate: the times are measured by an ignored test, run by hand, and
//! reported, never asserted.

#![forbid(unsafe_code)]

use crate::common::*;

use lactose_asset_api::AssetSet;
use lactose_bundle::{Baseline, BaselineRow, ComponentData};
use lactose_core::{NetId, StableKey};
use lactose_ecs::{
    LayoutConfig, RegionConfig, RegionId, RegionMode, World, WorldBuilder, WorldKind,
};
use lactose_reflect::{Reflect, Registry};

/// A cooked `NetId` as the cook makes one: a hash (the finaliser of splitmix64). A load spawns
/// a document's rows in ascending key order, so a region that was loaded lies in key order in
/// its chunks, whatever the hashes; [`spawn`] makes one that does not.
fn cooked(row: u64) -> NetId {
    let mut hash = row.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    hash = (hash ^ (hash >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    hash = (hash ^ (hash >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    NetId::cooked(hash ^ (hash >> 31))
}

/// The baseline of region `region`, of `rows` rows that move and are replicated.
fn baseline(registry: &Registry, region: u64, rows: u64) -> Baseline {
    fn data<T: Reflect>(value: T) -> ComponentData {
        ComponentData { component: T::KEY, bytes: bytemuck::bytes_of(&value).to_vec() }
    }
    let rows = (0..rows).map(|row| BaselineRow {
        id: cooked(region * rows + row),
        components: vec![
            data(pos(1, 2)),
            data(vel(3, 4)),
            data(Health(5)),
            data(Counter(region * rows + row)),
        ],
    });
    Baseline::from_rows(AssetSet::new(), schemas(registry), rows).unwrap()
}

fn load(world: &mut World, region: u64, baseline: &Baseline) {
    let id = RegionId(region);
    world.create_region(RegionConfig { id, seed: region, mode: RegionMode::Simulated }).unwrap();
    world.load_region(id, baseline, None).unwrap();
}

/// The same region as [`load`] makes, its rows spawned in the order of their numbers, which is
/// scattered against the order of their keys.
fn spawn(world: &mut World, region: u64, rows: u64) {
    let id = RegionId(region);
    world.create_region(RegionConfig { id, seed: region, mode: RegionMode::Simulated }).unwrap();
    for number in region * rows..(region + 1) * rows {
        let key = StableKey::Net(cooked(number));
        let row = (pos(1, 2), vel(3, 4), Health(5), Counter(number));
        world.spawn(key, id, row).unwrap();
    }
}

/// One region's unload with its export, and its load again, in a `Server` world of 1, of 35
/// and of 144 regions of 347 rows and in one of a single region of 100,000 rows; and the
/// list of the region's entities alone, which the export and the unload each make once. The
/// largest two are measured again with rows scattered in their chunks, where the list's sort
/// has work to do. The regions leave in turn, and the structural log is trimmed before each,
/// as the server's consumers trim it. Run with `cargo nextest run -p lactose-ecs --run-ignored only
/// --cargo-profile release --no-capture -E 'test(cost_)'`.
#[test]
#[ignore = "a measurement, run by hand: timings are reported, not asserted"]
#[expect(clippy::disallowed_types, reason = "test code measuring the world, outside a tick")]
fn cost_of_a_region_leaving_and_entering() {
    use std::time::Instant;

    let registry = registry();
    for (regions, rows, rounds, scattered) in [
        (1, 347, 144, false),
        (35, 347, 144, false),
        (144, 347, 144, false),
        (144, 347, 144, true),
        (1, 100_000, 48, false),
        (1, 100_000, 48, true),
    ] {
        let baselines: Vec<Baseline> =
            (0..regions).map(|region| baseline(&registry, region, rows)).collect();
        let mut world = WorldBuilder::new(WorldKind::Server, registry.clone())
            .layout(LayoutConfig::default())
            .build()
            .unwrap();
        for (region, baseline) in (0..).zip(&baselines) {
            if scattered {
                spawn(&mut world, region, rows);
            } else {
                load(&mut world, region, baseline);
            }
        }
        let mut times = ["list", "export", "unload", "export and unload", "load"]
            .map(|name| (name, Vec::with_capacity(rounds)));
        for (region, baseline) in (0..).zip(&baselines).cycle().take(rounds) {
            world.trim_structural_log(world.structural_log().cursor());
            let id = RegionId(region);
            let start = Instant::now();
            let listed = world.entities_in(id).count();
            let list = start.elapsed();
            let start = Instant::now();
            let exported = world.export_region(id).unwrap();
            let export = start.elapsed();
            let start = Instant::now();
            world.unload_region(id).unwrap();
            let unload = start.elapsed();
            let start = Instant::now();
            load(&mut world, region, baseline);
            let load = start.elapsed();
            assert_eq!((listed as u64, exported.rows.len() as u64), (rows, rows));
            let round = [list, export, unload, export + unload, load];
            for ((_, times), time) in times.iter_mut().zip(round) {
                times.push(time);
            }
            if scattered {
                world.unload_region(id).unwrap();
                spawn(&mut world, region, rows);
            }
        }
        let order = if scattered { "scattered" } else { "as loaded" };
        println!("{regions} region(s) of {rows} rows {order}, {rounds} rounds:");
        for (name, times) in &mut times {
            times.sort_unstable();
            println!(
                "  {name:<18} median {:>10.1?}, worst {:>10.1?}",
                times[rounds / 2],
                times[rounds - 1]
            );
        }
    }
}
