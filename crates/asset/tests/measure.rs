//! Measurements for `docs/verification.md`, each ignored: run them in release, one at a
//! time, with `cargo nextest run -p lactose-asset --release --run-ignored only --no-capture
//! -E 'test(measure::)'`, and record the machine's load averages beside the figures they
//! print. None asserts a time.

use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

use common::*;
use lactose_asset::{RegionBaseline, RegionBaselineLoader, Storage};
use lactose_asset_api::{
    AssetCatalog, AssetId, AssetResidency, AssetSet, CookedAsset, ErasedLoader, LoadPriority,
    Readiness, VersionCheck,
};
use lactose_bundle::{Baseline, BaselineRow, ComponentData, ComponentSchema, FieldLayout};
use lactose_core::{ComponentKey, FieldId, NetId};
use lactose_task::WorkerClass;

const NOW: LoadPriority = LoadPriority(0);
const SLICE: Duration = Duration::from_micros(500);

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1e3
}

/// The design review's baseline (asset facade r1): four components of 48, 16, 8 and 4
/// bytes on each of `rows` rows, and 64 assets.
fn baseline(rows: u64) -> Baseline {
    let sizes = [(0x10, 48_u32), (0x11, 16), (0x12, 8), (0x13, 4)];
    let schema = |key: u64, size: u32| {
        let fields = (0..size / 4).map(|at| FieldLayout {
            id: FieldId(at as u16 + 1),
            offset: at * 4,
            size: 4,
        });
        ComponentSchema::new(ComponentKey(key), 1, size, key, fields).unwrap()
    };
    let schemas: Vec<_> = sizes.iter().map(|&(key, size)| schema(key, size)).collect();
    let rows = (1..=rows).map(|row| BaselineRow {
        id: NetId::cooked(row.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
        components: sizes
            .iter()
            .map(|&(key, size)| ComponentData {
                component: ComponentKey(key),
                bytes: (0..size).map(|at| (row as u8).wrapping_add(at as u8)).collect(),
            })
            .collect(),
    });
    let assets: AssetSet = (1..=64).map(|at| AssetId::from_name(&format!("mesh/{at}"))).collect();
    Baseline::from_rows(assets, schemas, rows).unwrap()
}

/// Row 136: the version check's rate and its longest piece at several piece lengths, and
/// the region baseline's load with the hash out of it (`ErasedLoader::load_checked`, the
/// loader's one call), each against the 0.5 ms slice; best of five.
#[test]
#[ignore = "a measurement: `--release --run-ignored only --no-capture`"]
fn the_version_check_and_the_baseline_load_against_the_slice() {
    let loader = ErasedLoader::new(RegionBaselineLoader);
    for rows in [1_000_u64, 10_000, 100_000] {
        let (id, cooked) = RegionBaseline::cook(&baseline(rows));
        let version = cooked.version();
        let check = || {
            let mut check = VersionCheck::new();
            check.update(&cooked.bytes);
            check.finish(&cooked.header, version).unwrap()
        };
        let (mut hash, mut decode) = (Duration::MAX, Duration::MAX);
        for _ in 0..5 {
            let start = Instant::now();
            let checked = check();
            hash = hash.min(start.elapsed());
            let start = Instant::now();
            let handle = loader.load_checked(id, checked, &cooked.header, &cooked.bytes).unwrap();
            decode = decode.min(start.elapsed());
            drop(handle);
        }
        println!(
            "baseline {rows:>7} rows, {:>9} bytes: hash {:.3} ms ({:.2} GB/s), load_checked \
             {:.3} ms ({:.1} slices)",
            cooked.bytes.len(),
            ms(hash),
            cooked.bytes.len() as f64 / hash.as_secs_f64() / 1e9,
            ms(decode),
            decode.as_secs_f64() / SLICE.as_secs_f64(),
        );
    }

    let (_, cooked) = RegionBaseline::cook(&baseline(100_000));
    for piece in [64 * 1024, 128 * 1024, 256 * 1024, 512 * 1024, 1024 * 1024] {
        let mut longest = Duration::ZERO;
        let mut all = Vec::new();
        for _ in 0..5 {
            let mut check = VersionCheck::new();
            for bytes in cooked.bytes.chunks(piece) {
                let start = Instant::now();
                check.update(bytes);
                let took = start.elapsed();
                longest = longest.max(took);
                all.push(took);
            }
            let checked = check.finish(&cooked.header, cooked.version()).unwrap();
            assert_eq!(checked.version(), cooked.version());
        }
        all.sort();
        println!(
            "piece {:>4} KiB: median {:.1} us, longest {:.1} us, of the slice {:.0}%",
            piece / 1024,
            all[all.len() / 2].as_secs_f64() * 1e6,
            longest.as_secs_f64() * 1e6,
            100.0 * longest.as_secs_f64() / SLICE.as_secs_f64(),
        );
    }
}

/// C20: how long a step's writer waits for each slot's write lock behind lookups on 1, 4
/// and 8 reader threads, timed around `write` itself (`Store::time_slot_writes`), with no
/// hook armed, so that steps and lookups take the path they ship with. The writer is a
/// `Background` task, as a driver's steps are. The readers either loop back to back
/// (`resolve` of a set of 64 resident assets and `generation`, with no pause), or read one
/// frame's lookups (`generation`, `stats` and `pinned` of four holds of 16) and sleep to the
/// next 16.7 ms frame. Each step is a request of an asset no pack holds, which records its
/// failure and publishes; a configuration stops after 2,000 steps or 30 s, whichever is
/// first, and prints how many it made.
#[test]
#[ignore = "a measurement: `--release --run-ignored only --no-capture`"]
fn the_writers_wait_behind_lookups() {
    const STEPS: usize = 2_000;
    const BUDGET: Duration = Duration::from_secs(30);
    const FRAME: Duration = Duration::from_micros(16_667);
    let env = Env::new("measure_writer_wait").unchecked();
    let (loaders, _) = test_loaders();
    let store = env.store(loaders);
    let assets: Vec<(AssetId, CookedAsset)> =
        (0..64).map(|at| (id(&format!("read {at}")), text(&[at as u8; 256], []))).collect();
    env.provide(&store, &assets);
    let set: AssetSet = assets.iter().map(|(asset, _)| *asset).collect();
    let mut holds = vec![store.hold(&set, NOW)];
    for quarter in assets.chunks(16) {
        holds.push(store.hold(&quarter.iter().map(|(asset, _)| *asset).collect(), NOW));
    }
    env.settle(&store);
    let mut configuration = 0;
    for paced in [false, true] {
        for readers in [1, 4, 8] {
            configuration += 1;
            let stop = Arc::new(AtomicBool::new(false));
            let threads: Vec<_> = (0..readers)
                .map(|_| {
                    let (store, stop, set) = (store.clone(), Arc::clone(&stop), set.clone());
                    let quarters = holds[1..].to_vec();
                    std::thread::spawn(move || {
                        let mut longest = Duration::ZERO;
                        let mut next = Instant::now();
                        while !stop.load(Ordering::Relaxed) {
                            let start = Instant::now();
                            if paced {
                                std::hint::black_box(store.generation());
                                std::hint::black_box(store.stats());
                                for &hold in &quarters {
                                    let _ = std::hint::black_box(store.pinned(hold));
                                }
                            } else {
                                let _ = std::hint::black_box(store.resolve(&set));
                                std::hint::black_box(store.generation());
                            }
                            longest = longest.max(start.elapsed());
                            if paced {
                                next += FRAME;
                                let now = Instant::now();
                                if next > now {
                                    std::thread::sleep(next - now);
                                } else {
                                    next = now;
                                }
                            }
                        }
                        longest
                    })
                })
                .collect();
            std::thread::sleep(Duration::from_millis(50));
            store.time_slot_writes(true);
            let writer = {
                let store = store.clone();
                env.executor.spawn(WorkerClass::Background, async move {
                    let start = Instant::now();
                    let mut steps = 0;
                    while steps < STEPS && start.elapsed() < BUDGET {
                        store.request_newest(id(&format!("absent {configuration} {steps}")), NOW);
                        steps += 1;
                    }
                    (steps, start.elapsed())
                })
            };
            let (steps, took) = wait_on(&env.executor, writer, LONG_LIMIT).unwrap();
            store.time_slot_writes(false);
            stop.store(true, Ordering::Relaxed);
            let lookup = threads.into_iter().map(|thread| thread.join().unwrap()).max().unwrap();
            let waits = store.take_slot_waits();
            let mut slot: Vec<Duration> = waits.iter().flatten().copied().collect();
            let mut both: Vec<Duration> = waits.iter().map(|[one, two]| *one + *two).collect();
            slot.sort();
            both.sort();
            let at = |waits: &[Duration], share: f64| {
                waits[((waits.len() - 1) as f64 * share) as usize].as_secs_f64() * 1e6
            };
            println!(
                "{} x{readers}, {steps} steps in {:.0} ms: a slot's wait median {:.2} us, p99 \
                 {:.2} us, longest {:.2} us; a step's two median {:.2} us, p99 {:.2} us, \
                 longest {:.2} us; longest lookup {:.1} us",
                if paced { "frame-paced" } else { "back to back" },
                ms(took),
                at(&slot, 0.5),
                at(&slot, 0.99),
                at(&slot, 1.0),
                at(&both, 0.5),
                at(&both, 0.99),
                at(&both, 1.0),
                lookup.as_secs_f64() * 1e6,
            );
        }
    }
    for hold in holds {
        store.release(hold).unwrap();
    }
    env.shutdown();
}

/// B1: a step's cost against what the store holds. 8,000 assets requested one call at a
/// time (each call one step that accepts one load); the reload of 8,000 followed assets
/// after a mount renames every one (each reload's end replaces a current version); and
/// one asset's hold, its release and one `request_newest` in stores that hold 1,000, 10,000
/// and 50,000 assets, each the median of five.
#[test]
#[ignore = "a measurement: `--release --run-ignored only --no-capture`"]
fn a_steps_cost_against_what_the_store_holds() {
    const MEMBERS: usize = 8_000;
    {
        let env = Env::long("measure_one_by_one");
        let (loaders, _) = test_loaders();
        let store = env.store(loaders);
        let assets: Vec<(AssetId, CookedAsset)> = (0..MEMBERS)
            .map(|at| (id(&format!("one by one {at}")), text(format!("{at}").as_bytes(), [])))
            .collect();
        env.provide(&store, &assets);
        let start = Instant::now();
        let mut last = Duration::ZERO;
        for (at, (asset, _)) in assets.iter().enumerate() {
            let call = Instant::now();
            store.request_newest(*asset, NOW);
            if at >= MEMBERS - 100 {
                last += call.elapsed();
            }
        }
        let requests = start.elapsed();
        let start = Instant::now();
        env.settle(&store);
        println!(
            "{MEMBERS} requests one at a time: all calls {:.1} ms, the last 100 {:.3} ms each, \
             settled in {:.1} ms",
            ms(requests),
            ms(last) / 100.0,
            ms(start.elapsed()),
        );
        env.shutdown();
    }
    {
        let env = Env::long("measure_reload");
        let (loaders, _) = test_loaders();
        let store = env.store(loaders);
        let version = |round: &str| -> Vec<(AssetId, CookedAsset)> {
            (0..MEMBERS)
                .map(|at| {
                    (id(&format!("reload {at}")), text(format!("{round}{at}").as_bytes(), []))
                })
                .collect()
        };
        let (first, second) = (version("a"), version("b"));
        env.provide(&store, &first);
        for (asset, _) in &first {
            store.request_newest(*asset, NOW);
        }
        env.settle(&store);
        let path = env.pack(&second, Storage::Raw);
        let start = Instant::now();
        env.mount(&store, path).unwrap();
        let mount = start.elapsed();
        let start = Instant::now();
        env.settle(&store);
        let reload = start.elapsed();
        let (asset, cooked) = &second[MEMBERS - 1];
        assert_eq!(store.newest(*asset).ready().unwrap().version(), cooked.version());
        println!(
            "reload of {MEMBERS} followed assets: the mount {:.1} ms, reloaded and settled in \
             {:.1} ms",
            ms(mount),
            ms(reload),
        );
        env.shutdown();
    }
    for held in [1_000_usize, 10_000, 50_000] {
        const TRIES: usize = 5;
        let env = Env::long("measure_one_in_many");
        let (loaders, _) = test_loaders();
        let store = env.store(loaders);
        let assets: Vec<(AssetId, CookedAsset)> = (0..held + 2 * TRIES)
            .map(|at| (id(&format!("one in many {at}")), text(format!("{at}").as_bytes(), [])))
            .collect();
        env.provide(&store, &assets);
        let set: AssetSet = assets[..held].iter().map(|(asset, _)| *asset).collect();
        let all = store.hold(&set, NOW);
        env.settle(&store);
        let (mut holding, mut releasing, mut requesting) = (Vec::new(), Vec::new(), Vec::new());
        for at in 0..TRIES {
            let one: AssetSet = [assets[held + at].0].into_iter().collect();
            let start = Instant::now();
            let hold = store.hold(&one, NOW);
            holding.push(start.elapsed());
            env.settle(&store);
            let start = Instant::now();
            store.release(hold).unwrap();
            releasing.push(start.elapsed());
            let start = Instant::now();
            store.request_newest(assets[held + TRIES + at].0, NOW);
            requesting.push(start.elapsed());
            env.settle(&store);
        }
        let median = |times: &mut Vec<Duration>| {
            times.sort();
            ms(times[TRIES / 2])
        };
        println!(
            "{held} assets held: a hold of one {:.3} ms, its release {:.3} ms, a request of \
             one {:.3} ms",
            median(&mut holding),
            median(&mut releasing),
            median(&mut requesting),
        );
        store.release(all).unwrap();
        env.shutdown();
    }
}

/// Rows 141 and 145: the longest `generation()` and `newest` on a reader thread while one
/// request accepts a chain of 100,000 links and while its loads end, and the same for a
/// cycle of 100,000, on one background worker; and each accepting call's length.
#[test]
#[ignore = "a measurement: `--release --run-ignored only --no-capture`"]
fn the_longest_lookup_during_a_long_step() {
    const LINKS: usize = 100_000;
    for cycle in [false, true] {
        let env = Env::with_background_workers("measure_long_step", 1).unchecked();
        let (loaders, _) = test_loaders();
        let store = env.store(loaders);
        let name = |at: usize| id(&format!("link {cycle} {at}"));
        let links: Vec<(AssetId, CookedAsset)> = (0..LINKS)
            .map(|at| {
                let next = if at + 1 < LINKS { Some(name(at + 1)) } else { cycle.then(|| name(0)) };
                (name(at), text(format!("{at}").as_bytes(), next))
            })
            .collect();
        env.provide(&store, &links);

        // 0 before the request, 1 while it accepts, 2 while the loads end, 3 after.
        let phase = Arc::new(AtomicU8::new(0));
        let reader = {
            let (store, phase, first) = (store.clone(), Arc::clone(&phase), name(0));
            std::thread::spawn(move || {
                let mut longest = [Duration::ZERO; 4];
                loop {
                    let now = phase.load(Ordering::Relaxed);
                    if now == 3 {
                        return longest;
                    }
                    let start = Instant::now();
                    std::hint::black_box(store.generation());
                    std::hint::black_box(store.newest(first).ready().is_some());
                    let took = start.elapsed();
                    longest[usize::from(now)] = longest[usize::from(now)].max(took);
                }
            })
        };
        std::thread::sleep(Duration::from_millis(20));
        phase.store(1, Ordering::Relaxed);
        let start = Instant::now();
        store.request_newest(name(0), NOW);
        let accepting = start.elapsed();
        phase.store(2, Ordering::Relaxed);
        let start = Instant::now();
        wait_on(&env.executor, store.settled(), LONG_LIMIT);
        let ending = start.elapsed();
        phase.store(3, Ordering::Relaxed);
        let longest = reader.join().unwrap();
        println!(
            "{} of {LINKS}: accepting call {:.1} ms, loads ended in {:.1} ms; longest lookup \
             {:.1} us while accepting, {:.1} us while ending",
            if cycle { "cycle" } else { "chain" },
            ms(accepting),
            ms(ending),
            longest[1].as_secs_f64() * 1e6,
            longest[2].as_secs_f64() * 1e6,
        );
        env.shutdown();
    }
}

/// The longest hold and release of a region-sized set: a hold that accepts every member,
/// a second hold of the set once resident (no load), and the two releases, the last of
/// which unloads the set, at 1,000 and 10,000 members.
#[test]
#[ignore = "a measurement: `--release --run-ignored only --no-capture`"]
fn a_region_sized_hold_and_release() {
    for members in [1_000_usize, 10_000] {
        let env = Env::new("measure_region_hold").unchecked();
        let (loaders, _) = test_loaders();
        let store = env.store(loaders);
        let assets: Vec<(AssetId, CookedAsset)> = (0..members)
            .map(|at| (id(&format!("member {at}")), text(format!("{at}").as_bytes(), [])))
            .collect();
        let path = env.pack(&assets, Storage::Raw);
        env.mount(&store, path).unwrap();
        let set: AssetSet = assets.iter().map(|(asset, _)| *asset).collect();
        let timed = |call: &mut dyn FnMut()| {
            let start = Instant::now();
            call();
            start.elapsed()
        };
        let mut first = None;
        let accepting = timed(&mut || first = Some(store.hold(&set, NOW)));
        wait_on(&env.executor, store.settled(), LONG_LIMIT);
        let mut second = None;
        let resident = timed(&mut || second = Some(store.hold(&set, NOW)));
        let kept = timed(&mut || store.release(second.unwrap()).unwrap());
        let unloading = timed(&mut || store.release(first.unwrap()).unwrap());
        assert_eq!(store.stats().unloaded, members as u64);
        println!(
            "{members} members: hold accepting {:.2} ms, hold of the resident set {:.2} ms, \
             release keeping it {:.2} ms, release unloading it {:.2} ms",
            ms(accepting),
            ms(resident),
            ms(kept),
            ms(unloading),
        );
        env.shutdown();
    }
}

/// A hold on a table of a region's size, beside the hold on the region's set: the step that
/// accepts every load, `pinned` while they load and once it is `Ready`, a second hold with
/// every version resident, its release, and the last release, which unloads them. The two
/// sizes are the cooked fixtures' largest regions, counted over their layouts and baselines
/// (`tools/scene-gen`): `walkers`' region at the cell (0, 0) names 6 assets, reaches 10 and
/// declares 7 dependencies among them; each of `field-500k`'s 144 names its block and 64
/// meshes, the block declares the meshes and each mesh one material, so its table has 129
/// entries. The content is a few bytes, since a step reads none.
#[test]
#[ignore = "a measurement: `--release --run-ignored only --no-capture`"]
fn a_table_hold_of_a_regions_size() {
    const TRIES: usize = 201;
    let name = |scene: &str, at: usize| id(&format!("{scene} {at}"));
    let asset = |scene: &str, at: usize, declares: Vec<usize>| {
        let declares = declares.into_iter().map(|at| name(scene, at));
        (name(scene, at), text(format!("{scene} {at}").as_bytes(), declares))
    };
    let walkers: Vec<_> = (0..10)
        .map(|at| {
            let declares = match at {
                0 => (6..10).collect(),
                1 => (6..9).collect(),
                _ => Vec::new(),
            };
            asset("walkers", at, declares)
        })
        .collect();
    let field: Vec<_> = (0..129)
        .map(|at| {
            let declares = match at {
                0 => (1..65).collect(),
                1..65 => vec![at + 64],
                _ => Vec::new(),
            };
            asset("field-500k", at, declares)
        })
        .collect();
    for (scene, set, assets) in [("walkers", 6, walkers), ("field-500k", 65, field)] {
        let env = Env::long("measure_table_hold");
        let (loaders, _) = test_loaders();
        let store = env.store(loaders);
        env.provide(&store, &assets);
        let set = set_of(assets[..set].iter().map(|(asset, _)| *asset));
        let table = table_of(assets.iter().map(|(asset, cooked)| (*asset, cooked.version())));
        for on_table in [true, false] {
            let take = || {
                if on_table { store.hold_table(&table, NOW) } else { store.hold(&set, NOW) }
            };
            let mut times: [Vec<Duration>; 6] = Default::default();
            for _ in 0..TRIES {
                let start = Instant::now();
                let first = take();
                times[0].push(start.elapsed());
                let start = Instant::now();
                std::hint::black_box(store.pinned(first));
                times[1].push(start.elapsed());
                env.settle(&store);
                let start = Instant::now();
                let answer = store.pinned(first).and_then(Readiness::ready);
                times[2].push(start.elapsed());
                assert_eq!(answer.expect("resident").table(), &table, "the set reaches the table");
                let start = Instant::now();
                let second = take();
                times[3].push(start.elapsed());
                let start = Instant::now();
                store.release(second).unwrap();
                times[4].push(start.elapsed());
                let start = Instant::now();
                store.release(first).unwrap();
                times[5].push(start.elapsed());
            }
            let on = if on_table { "table" } else { "set" };
            println!("{scene}, {} entries, a hold on its {on}:", table.len());
            let calls = [
                "hold accepting every load",
                "pinned while they load",
                "pinned, ready",
                "hold with all resident",
                "release that keeps all",
                "release that unloads all",
            ];
            for (call, times) in calls.iter().zip(&mut times) {
                times.sort();
                let us = |at: usize| times[at].as_secs_f64() * 1e6;
                println!(
                    "  {call}: median {:.1} us, p95 {:.1} us, longest {:.1} us",
                    us(TRIES / 2),
                    us(TRIES * 95 / 100),
                    us(TRIES - 1),
                );
            }
        }
        env.shutdown();
    }
}

/// A held region's reload: a hold of `members` assets, each resident and current, and then
/// a pack that names a new version of every member, each of which the store loads and makes
/// current, so that every member's current version is replaced in a step of its own. The
/// new versions declare what the old ones did, nothing, so no step changes what the hold's
/// set reaches or lacks. Timed from the mount until the store has settled, beside the same
/// reload of assets that `request_newest` follows and no hold reaches.
#[test]
#[ignore = "a measurement: `--release --run-ignored only --no-capture`"]
fn a_held_regions_reload() {
    let version = |tag: &str, round: &str, members: usize| -> Vec<(AssetId, CookedAsset)> {
        (0..members)
            .map(|at| (id(&format!("{tag} {at}")), text(format!("{round}{at}").as_bytes(), [])))
            .collect()
    };
    let members = 16_000;
    let reload = |held: bool| {
        let env = Env::long("measure_held_reload");
        let (loaders, _) = test_loaders();
        let store = env.store(loaders);
        let tag = if held { "held" } else { "followed" };
        let (first, second) = (version(tag, "a", members), version(tag, "b", members));
        env.provide(&store, &first);
        let set: AssetSet = first.iter().map(|(asset, _)| *asset).collect();
        let hold = held.then(|| store.hold(&set, NOW));
        if !held {
            for (asset, _) in &first {
                store.request_newest(*asset, NOW);
            }
        }
        env.settle(&store);
        let path = env.pack(&second, Storage::Raw);
        let start = Instant::now();
        env.mount(&store, path).unwrap();
        env.settle(&store);
        let took = start.elapsed();
        for (asset, cooked) in [&second[0], &second[members - 1]] {
            assert_eq!(store.newest(*asset).ready().unwrap().version(), cooked.version());
        }
        if let Some(hold) = hold {
            assert!(store.pinned(hold).unwrap().ready().is_some(), "the hold is ready again");
            store.release(hold).unwrap();
        }
        env.shutdown();
        took
    };
    let (followed, held) = (reload(false), reload(true));
    println!(
        "{members} members reloaded: followed by `request_newest` {:.1} ms, held by one hold \
         {:.1} ms",
        ms(followed),
        ms(held),
    );
}

/// A held region's reload whose new versions each declare one more dependency than the old,
/// the same asset, current before the reload: a hold of `members` assets, then a pack that
/// names a new version of every member, so that each step replaces a current version with
/// one that declares more and the hold reaches the added asset through each. Timed from the
/// mount until the store has settled, beside the same reload of assets that
/// `request_newest` follows and no hold reaches, at three sizes.
#[test]
#[ignore = "a measurement: `--release --run-ignored only --no-capture`"]
fn a_held_regions_reload_that_adds_a_dependency() {
    let version = |tag: &str, round: &str, members: usize, added: Option<AssetId>| {
        let versions = (0..members)
            .map(|at| (id(&format!("{tag} {at}")), text(format!("{round}{at}").as_bytes(), added)));
        versions.collect::<Vec<(AssetId, CookedAsset)>>()
    };
    for members in [1_000, 4_000, 16_000] {
        let reload = |held: bool| {
            let env = Env::long("measure_held_reload_adds");
            let (loaders, _) = test_loaders();
            let store = env.store(loaders);
            let tag = if held { "held" } else { "followed" };
            let added = id(&format!("{tag} added"));
            let mut first = version(tag, "a", members, None);
            first.push((added, text(b"added", [])));
            let second = version(tag, "b", members, Some(added));
            env.provide(&store, &first);
            store.request_newest(added, NOW);
            let set: AssetSet = first[..members].iter().map(|(asset, _)| *asset).collect();
            let hold = held.then(|| store.hold(&set, NOW));
            if !held {
                for (asset, _) in &first[..members] {
                    store.request_newest(*asset, NOW);
                }
            }
            env.settle(&store);
            let path = env.pack(&second, Storage::Raw);
            let start = Instant::now();
            env.mount(&store, path).unwrap();
            env.settle(&store);
            let took = start.elapsed();
            for (asset, cooked) in [&second[0], &second[members - 1]] {
                assert_eq!(store.newest(*asset).ready().unwrap().version(), cooked.version());
            }
            if let Some(hold) = hold {
                assert!(store.pinned(hold).unwrap().ready().is_some(), "the hold is ready again");
                store.release(hold).unwrap();
            }
            env.shutdown();
            took
        };
        let (followed, held) = (reload(false), reload(true));
        println!(
            "{members} members reloaded, each new version declaring one more dependency: \
             followed by `request_newest` {:.1} ms, held by one hold {:.1} ms",
            ms(followed),
            ms(held),
        );
    }
}
