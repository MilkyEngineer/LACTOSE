//! The generation's promise (`README.md`, "Publication, current versions and the
//! generation"): while it stands still, `get`, `newest` and `resolve` answer as they did,
//! and it moves exactly when one of them changes.

#![forbid(unsafe_code)]

use crate::common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use common::*;
use lactose_asset::Store;
use lactose_asset_api::{
    AssetCatalog, AssetFailure, AssetId, AssetResidency, AssetSet, AssetVersion, Budgets, HoldId,
    LoadPriority, MemoryBudget, PublishedAssets, Readiness,
};
use lactose_core::ErrorKind;

const NOW: LoadPriority = LoadPriority(0);

/// What a reader sees of `ids`: each one's `newest` and `get` of `exact`, and `resolve`
/// of all of them.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Answers {
    newest: Vec<Readiness<AssetVersion>>,
    exact: Vec<Readiness<AssetVersion>>,
    resolved: Readiness<Vec<(AssetId, AssetVersion)>>,
}

fn answers(store: &Store, ids: &[AssetId], exact: &[(AssetId, AssetVersion)]) -> Answers {
    let mut set = AssetSet::new();
    for &id in ids {
        set.insert(id);
    }
    Answers {
        newest: ids.iter().map(|&id| store.newest(id).map(|handle| handle.version())).collect(),
        exact: exact
            .iter()
            .map(|&(id, version)| store.get(id, version).map(|handle| handle.version()))
            .collect(),
        resolved: store.resolve(&set).map(|table| table.iter().collect()),
    }
}

#[test]
fn a_held_retry_and_a_held_reload_change_nothing_until_they_end() {
    let env = Env::new("generation_held");
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let x = id("x");
    let refused = gated(b"refuse", []);
    env.provide(&store, &[(x, refused.clone())]);
    store.request_newest(x, NOW);
    env.settle(&store);
    let failed = answers(&store, &[x], &[(x, refused.version())]);
    let generation = store.generation();

    // A retry, held in flight: nothing changes until it ends, failed again.
    gate.hold(b"refuse");
    store.request_newest(x, NOW);
    gate.wait_entered(b"refuse");
    assert_eq!(store.generation(), generation);
    assert_eq!(answers(&store, &[x], &[(x, refused.version())]), failed);
    gate.open(b"refuse");
    env.settle(&store);
    assert_eq!(store.generation(), generation + 1, "a retry that fails again moves it once");
    assert_eq!(answers(&store, &[x], &[(x, refused.version())]), failed);

    // A mount that renames the failed asset, its load held.
    let generation = store.generation();
    let intact = gated(b"intact", []);
    gate.hold(b"intact");
    env.provide(&store, &[(x, intact.clone())]);
    gate.wait_entered(b"intact");
    assert_eq!(store.generation(), generation);
    assert_eq!(answers(&store, &[x], &[(x, refused.version())]), failed);
    gate.open(b"intact");
    env.settle(&store);
    assert_eq!(store.generation(), generation + 1, "one publish, one move");
    let published = answers(&store, &[x], &[(x, refused.version())]);
    assert_eq!(published.newest, [Readiness::Ready(intact.version())]);
    assert_eq!(published.resolved, Readiness::Ready(vec![(x, intact.version())]));
    env.shutdown();
}

#[test]
fn a_request_moves_it_only_when_an_answer_changes() {
    let env = Env::new("generation_requests");
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let unknown = id("unknown");
    for _ in 0..3 {
        let generation = store.generation();
        store.request_newest(unknown, NOW);
        assert_eq!(store.generation(), generation + 1, "each unknown request records a failure");
    }
    let failure = AssetFailure { id: unknown, version: None, kind: ErrorKind::NotFound };
    assert_eq!(store.newest(unknown).map(|_| ()), Readiness::Failed(failure));

    let (x, held) = (id("x"), id("held"));
    let cooked = text(b"x", []);
    env.provide(&store, &[(x, cooked.clone()), (held, gated(b"held", []))]);
    store.request_newest(x, NOW);
    env.settle(&store);
    gate.hold(b"held");
    store.request_newest(held, NOW);
    gate.wait_entered(b"held");
    let generation = store.generation();
    for _ in 0..3 {
        store.request_newest(x, NOW);
        store.request(x, cooked.version(), LoadPriority(9));
        store.request_newest(held, LoadPriority(9));
        store.request(AssetId::NONE, cooked.version(), NOW);
        store.request_newest(AssetId::NONE, NOW);
    }
    assert_eq!(store.generation(), generation, "published, loading or nothing at all");
    gate.open(b"held");
    env.settle(&store);
    env.shutdown();
}

/// Readers on several threads read the generation, look, and read it again; between two
/// equal reads they must all have seen one answer, while packs are mounted, loads end and
/// versions are unloaded and loaded again under them.
#[test]
fn readers_never_see_two_answers_under_one_generation() {
    const VERSIONS: usize = 40;
    let env = Env::new("generation_readers");
    let (loaders, _) = test_loaders();
    let store = env.store(loaders);
    let (a, b, c) = (id("a"), id("b"), id("c"));
    let ids = [a, b, c];
    let version = |name: AssetId, at: usize| text(format!("{name:?} {at}").as_bytes(), []);
    let mut exact = Vec::new();
    for at in 0..VERSIONS {
        exact.push((a, version(a, at).version()));
    }
    env.provide(&store, &[(a, version(a, 0)), (b, text(b"b", [c])), (c, version(c, 0))]);
    for id in ids {
        store.request_newest(id, NOW);
    }
    let held = store.hold(&set_of([a, b]), NOW);

    let stop = Arc::new(AtomicBool::new(false));
    // A reader of the hold's pinned table: once `Ready`, it stays `Ready` while the hold is
    // live, since a hold keeps the current versions it reaches until others replace them
    // and nothing here makes a version current again (README, "Lookups").
    let pinner = {
        let (store, stop) = (store.clone(), Arc::clone(&stop));
        std::thread::spawn(move || {
            let (mut ready, mut lapses) = (0_u64, Vec::new());
            while !stop.load(Ordering::Relaxed) {
                match store.pinned(held) {
                    Some(Readiness::Ready(_)) => ready += 1,
                    Some(Readiness::Pending) if ready == 0 => {}
                    other => lapses.push(format!("{:?}", other.map(|answer| answer.map(|_| ())))),
                }
            }
            (ready, lapses)
        })
    };
    let readers: Vec<_> = (0..4)
        .map(|_| {
            let (store, stop, exact) = (store.clone(), Arc::clone(&stop), exact.clone());
            std::thread::spawn(move || {
                let mut seen: Vec<(u64, Answers)> = Vec::new();
                while !stop.load(Ordering::Relaxed) {
                    let before = store.generation();
                    let answers = answers(&store, &ids, &exact);
                    if store.generation() == before {
                        seen.push((before, answers));
                    }
                }
                seen
            })
        })
        .collect();

    for at in 1..VERSIONS {
        env.provide(&store, &[(a, version(a, at)), (c, version(c, at))]);
        // The claims on the versions the index named before go, so each is unloaded once
        // the one the mount asked for replaces it; an exact request loads an old one again.
        store.unload(a, version(a, at - 1).version());
        store.unload(c, version(c, at - 1).version());
        if at % 3 == 0 {
            store.request(a, version(a, at / 2).version(), NOW);
        }
        if at % 4 == 0 {
            store.unload(a, version(a, at / 4).version());
        }
        if at % 5 == 0 {
            env.settle(&store);
        }
    }
    env.settle(&store);
    stop.store(true, Ordering::Relaxed);
    let (ready, lapses) = pinner.join().unwrap();
    assert!(ready > 0, "the pinned reader saw the hold's table");
    assert!(lapses.is_empty(), "the hold's table lapsed: {lapses:?}");
    assert!(stats(&store).unloaded > 0, "versions were unloaded under the readers");

    let mut by_generation = std::collections::BTreeMap::new();
    let mut observations = 0;
    for reader in readers {
        for (generation, answers) in reader.join().unwrap() {
            observations += 1;
            let first = by_generation.entry(generation).or_insert_with(|| answers.clone());
            assert_eq!(*first, answers, "two answers under generation {generation}");
        }
    }
    assert!(observations > 0);
    assert!(by_generation.len() > 1, "the readers saw the generation move");
    let last = answers(&store, &ids, &exact);
    assert_eq!(last.newest[0], Readiness::Ready(version(a, VERSIONS - 1).version()));
    store.release(held).unwrap();
    env.shutdown();
}

/// `pinned` reads a hold's answer and its own loads from one published value: readers
/// that bracket it with two reads of the generation never see `Failed` while the hold's
/// retry of a member refused before it is in flight or after it has ended, nor two
/// answers within one generation. Each round refuses a member's load under a memory
/// budget with no room, lifts the budget, and takes a hold whose retry is held at the gate
/// while the readers look, and then let go. An answer and a mask read from two values
/// answer the refusal in the step that ends the retry.
#[test]
fn pinned_reads_a_holds_answer_and_its_own_loads_from_one_value() {
    pinned_reads_one_value("generation_pinned_readers", |store, asset, _| {
        store.hold(&set_of([asset]), NOW)
    });
}

/// The same of a hold on a table, whose refused hold and whose retry both name the
/// member's exact version.
#[test]
fn pinned_reads_a_table_holds_answer_and_its_own_loads_from_one_value() {
    pinned_reads_one_value("generation_pinned_table_readers", |store, asset, version| {
        store.hold_table(&table_of([(asset, version)]), NOW)
    });
}

fn pinned_reads_one_value(name: &str, take: fn(&Store, AssetId, AssetVersion) -> HoldId) {
    const ROUNDS: usize = 40;
    let env = Env::new(name);
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let member = |round: usize| id(&format!("member {round}"));
    let content = |round: usize| format!("member {round}").into_bytes();
    let assets: Vec<_> = (0..ROUNDS).map(|at| (member(at), gated(&content(at), []))).collect();
    env.provide(&store, &assets);

    let stop = Arc::new(AtomicBool::new(false));
    let watched = Arc::new(Mutex::new(None));
    let readers: Vec<_> = (0..3)
        .map(|_| {
            let (store, stop, watched) = (store.clone(), Arc::clone(&stop), Arc::clone(&watched));
            std::thread::spawn(move || {
                let (mut looks, mut wrong) = (0_u64, Vec::new());
                let mut seen = std::collections::BTreeMap::new();
                while !stop.load(Ordering::Relaxed) {
                    let Some(held) = *watched.lock().unwrap() else { continue };
                    let before = store.generation();
                    let Some(answer) = store.pinned(held) else { continue };
                    let after = store.generation();
                    looks += 1;
                    let answer = answer.map(|_| ());
                    if matches!(answer, Readiness::Failed(_)) {
                        wrong.push(format!("{held:?} answered {answer:?} at {before}..{after}"));
                    }
                    if before == after {
                        let first = seen.entry((held, before)).or_insert_with(|| answer.clone());
                        if *first != answer {
                            wrong.push(format!("{held:?} answered {first:?} and {answer:?}"));
                        }
                    }
                }
                (looks, wrong)
            })
        })
        .collect();

    let budget = |resident_bytes| {
        let memory = MemoryBudget { resident_bytes };
        store.set_budgets(Budgets { memory, io: Budgets::UNBOUNDED.io });
    };
    for (round, (asset, cooked)) in assets.iter().enumerate() {
        budget(1);
        let refused = take(&store, *asset, cooked.version());
        env.settle(&store);
        assert!(matches!(store.pinned(refused), Some(Readiness::Failed(_))), "round {round}");
        store.release(refused).unwrap();
        budget(MemoryBudget::UNBOUNDED.resident_bytes);
        gate.hold(&content(round));
        let held = take(&store, *asset, cooked.version());
        *watched.lock().unwrap() = Some(held);
        gate.wait_entered(&content(round));
        gate.open(&content(round));
        env.settle(&store);
        let ready = store.pinned(held).and_then(|answer| answer.ready());
        let table = ready.expect("the retry is published");
        assert_eq!(table.table().get(*asset), Some(cooked.version()));
        *watched.lock().unwrap() = None;
        store.release(held).unwrap();
    }
    stop.store(true, Ordering::Relaxed);
    let mut looks = 0;
    for reader in readers {
        let (seen, wrong) = reader.join().unwrap();
        assert!(wrong.is_empty(), "{wrong:?}");
        looks += seen;
    }
    assert!(looks > 0, "the readers looked");
    env.shutdown();
}

/// A failure of an exact request for a version the index does not name changes `get` of
/// that version and moves the generation, but is not `newest`'s answer.
#[test]
fn an_exact_failure_of_a_version_not_named_is_not_the_newest_failure() {
    // One background worker is held in the gated load; the exact request's version check
    // needs another.
    let env = Env::with_background_workers("generation_exact_not_named", 2);
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let a = id("named twice");
    let old = stale_text(b"old");
    let old_version = old.version();
    env.provide(&store, &[(a, old)]);
    env.provide(&store, &[(a, gated(b"hold the new one", []))]);
    gate.hold(b"hold the new one");
    store.request_newest(a, NOW);
    gate.wait_entered(b"hold the new one");
    let generation = store.generation();
    store.request(a, old_version, NOW);
    let failure =
        AssetFailure { id: a, version: Some(old_version), kind: ErrorKind::VersionMismatch };
    eventually("the exact request's load failed", || {
        store.get(a, old_version).map(|_| ()) == Readiness::Failed(failure)
    });
    assert!(store.generation() > generation);
    let newest = store.newest(a).map(|handle| handle.version());
    gate.open_all();
    env.settle(&store);
    assert_eq!(newest, Readiness::Pending, "the failure of a version not named");
    env.shutdown();
}

/// An exact request of a version no mounted pack holds records a failure, which changes
/// `get`'s answer: the generation moves with it.
#[test]
fn an_exact_request_of_an_absent_version_moves_the_generation() {
    let env = Env::new("generation_absent_version");
    let (loaders, _) = test_loaders();
    let store = env.store(loaders);
    let a = id("present");
    env.provide(&store, &[(a, text(b"present", []))]);
    let absent = AssetVersion::from_bits(0x1234).unwrap();
    let generation = store.generation();
    store.request(a, absent, NOW);
    let failure = AssetFailure { id: a, version: Some(absent), kind: ErrorKind::NotFound };
    assert_eq!(store.get(a, absent).map(|_| ()), Readiness::Failed(failure));
    assert!(store.generation() > generation);
    env.shutdown();
}
