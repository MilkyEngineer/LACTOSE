//! Measurements for `docs/verification.md`, each ignored: run them in release, one at a
//! time, with `cargo nextest run -p lactose-asset --release --run-ignored only --no-capture
//! -E 'test(measure::)'`, and record the machine's load averages beside the figures they
//! print. None asserts a time.

use crate::common;

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use lactose_asset::pause::StepPoint;
use lactose_asset::{RegionBaseline, RegionBaselineLoader, Storage};
use lactose_asset_api::{
    AssetCatalog, AssetId, AssetResidency, AssetSet, CookedAsset, ErasedLoader, LoadPriority,
    VersionCheck,
};
use lactose_bundle::{Baseline, BaselineRow, ComponentData, ComponentSchema, FieldLayout};
use lactose_core::{ComponentKey, FieldId, NetId};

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

/// Item C20: a step's longest wait to write the two slots behind lookups on 1, 4 and 8
/// reader threads. Each step is a request of an asset no pack holds, which records its
/// failure and publishes; the step hook times the wait from `Locked` to `FirstSlot` (the
/// first slot's write lock taken) and to `SecondSlot` (the second's). The readers resolve a
/// set of 64 resident assets and read the generation, in a loop.
#[test]
#[ignore = "a measurement: `--release --run-ignored only --no-capture`"]
fn the_writers_wait_behind_lookups() {
    const STEPS: usize = 4_000;
    let env = Env::new("measure_writer_wait");
    let (loaders, _) = test_loaders();
    let store = env.store(loaders);
    let assets: Vec<(AssetId, CookedAsset)> =
        (0..64).map(|at| (id(&format!("read {at}")), text(&[at as u8; 256], []))).collect();
    env.provide(&store, &assets);
    let set: AssetSet = assets.iter().map(|(asset, _)| *asset).collect();
    let held = store.hold(&set, NOW);
    env.settle(&store);

    let marks = Arc::new(Mutex::new(Vec::with_capacity(3 * STEPS)));
    let hook_marks = Arc::clone(&marks);
    store.pause_steps(Some(Arc::new(move |point| {
        hook_marks.lock().unwrap().push((point, Instant::now()));
    })));
    for readers in [1, 4, 8] {
        let stop = Arc::new(AtomicBool::new(false));
        let threads: Vec<_> = (0..readers)
            .map(|_| {
                let (store, stop, set) = (store.clone(), Arc::clone(&stop), set.clone());
                std::thread::spawn(move || {
                    let mut longest = Duration::ZERO;
                    while !stop.load(Ordering::Relaxed) {
                        let start = Instant::now();
                        let _ = std::hint::black_box(store.resolve(&set));
                        std::hint::black_box(store.generation());
                        longest = longest.max(start.elapsed());
                    }
                    longest
                })
            })
            .collect();
        std::thread::sleep(Duration::from_millis(50));
        marks.lock().unwrap().clear();
        for step in 0..STEPS {
            store.request_newest(id(&format!("absent {readers} {step}")), NOW);
        }
        stop.store(true, Ordering::Relaxed);
        let lookup = threads.into_iter().map(|thread| thread.join().unwrap()).max().unwrap();
        let marks = std::mem::take(&mut *marks.lock().unwrap());
        let (mut first, mut both) = (Vec::new(), Vec::new());
        for step in marks.as_chunks::<3>().0 {
            let [
                (StepPoint::Locked, locked),
                (StepPoint::FirstSlot, one),
                (StepPoint::SecondSlot, two),
            ] = step
            else {
                panic!("a step's marks out of order: {step:?}")
            };
            first.push(*one - *locked);
            both.push(*two - *locked);
        }
        first.sort();
        both.sort();
        let at = |waits: &[Duration], share: f64| {
            waits[((waits.len() - 1) as f64 * share) as usize].as_secs_f64() * 1e6
        };
        println!(
            "{readers} readers, {} steps: first slot median {:.2} us, p99 {:.2} us, longest \
             {:.2} us; both slots median {:.2} us, p99 {:.2} us, longest {:.2} us; longest \
             lookup {:.1} us",
            both.len(),
            at(&first, 0.5),
            at(&first, 0.99),
            at(&first, 1.0),
            at(&both, 0.5),
            at(&both, 0.99),
            at(&both, 1.0),
            lookup.as_secs_f64() * 1e6,
        );
    }
    store.pause_steps(None);
    store.release(held).unwrap();
    env.shutdown();
}

/// Rows 141 and 145: the longest `generation()` and `newest` on a reader thread while one
/// request accepts a chain of 100,000 links and while its loads end, and the same for a
/// cycle of 100,000, on one background worker; and each accepting call's length.
#[test]
#[ignore = "a measurement: `--release --run-ignored only --no-capture`"]
fn the_longest_lookup_during_a_long_step() {
    const LINKS: usize = 100_000;
    for cycle in [false, true] {
        let env = Env::with_background_workers("measure_long_step", 1);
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
        let env = Env::new("measure_region_hold");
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
