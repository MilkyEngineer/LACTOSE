//! Holds on tables (`lactose-asset-api`'s `README.md`, "Residency", *A hold on a table*)
//! where `lactose-asset` has more than the conformance suite's harness offers: packs
//! mounted and retired, a budget's figures, and several threads.

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::common;

use common::*;
use lactose_asset::{Storage, Store};
use lactose_asset_api::{
    AssetCatalog, AssetFailure, AssetId, AssetResidency, AssetVersion, Budgets, CookedAsset,
    HoldId, LoadPriority, MemoryBudget, PinnedTable, PublishedAssets, Readiness, VersionTable,
};
use lactose_core::ErrorKind;

const NOW: LoadPriority = LoadPriority(0);

fn table_at(store: &Store, hold: HoldId, message: &str) -> VersionTable {
    let answer = store.pinned(hold).expect("a live hold");
    answer.ready().expect(message).table().clone()
}

/// A mount and a retirement ask for no version on a table hold's account, neither of an
/// asset its table names nor of one an entry declares, where they reload both for a hold on
/// a set: each new version's loader call is counted.
#[test]
fn a_mount_and_a_retirement_ask_for_nothing_on_a_table_holds_account() {
    for on_table in [true, false] {
        let kind = if on_table { "table" } else { "set" };
        let env = Env::new(&format!("table_holds_follow_{kind}"));
        let (loaders, gate) = test_loaders();
        let store = env.store(loaders);
        let (a, d) = (id("entry"), id("declared"));
        let one = gated(b"entry one", [d]);
        let first = [(a, one.clone()), (d, gated(b"declared one", []))];
        let second = [(a, gated(b"entry two", [d])), (d, gated(b"declared two", []))];
        let first = env.pack(&first, Storage::Raw);
        let second = env.pack(&second, Storage::Raw);
        env.mount(&store, first.clone()).unwrap();
        let table = table_of([(a, one.version())]);
        let hold =
            if on_table { store.hold_table(&table, NOW) } else { store.hold(&set_of([a]), NOW) };
        env.settle(&store);
        assert_eq!(gate.entered().len(), 2, "the entry and what it declares");
        let generation = store.generation();

        env.mount(&store, second.clone()).unwrap();
        env.settle(&store);
        let mounted = gate.entered().len();
        store.retire(&second).unwrap();
        env.settle(&store);
        let retired = gate.entered().len();
        store.retire(&first).unwrap();
        env.settle(&store);
        if on_table {
            assert_eq!(mounted, 2, "a mount asks for nothing on a table hold's account");
            assert_eq!(retired, 2, "a retirement asks for nothing on a table hold's account");
            assert_eq!(gate.entered().len(), 2, "nor the last pack's");
            assert_eq!(store.generation(), generation, "nothing was published or unloaded");
            assert_eq!(table_at(&store, hold, "kept through all three"), table);
        } else {
            assert!(mounted == 4 && retired == 6, "a set's are reloaded: {mounted}, {retired}");
        }
        store.release(hold).unwrap();
        env.settle(&store);
        assert_eq!(stats(&store).charged_bytes, 0, "the release lets go what it kept");
        env.shutdown();
    }
}

/// The load of an entry goes on through a mount that names a newer version and through the
/// retirement of the one pack that holds the entry's, whose bytes it reads to the end. The
/// loads are held before the first index change and let go after the last.
#[test]
fn a_table_holds_load_runs_on_through_a_mount_and_the_retirement_of_its_pack() {
    let env = Env::with_background_workers("table_holds_loading", 2);
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let a = id("entry");
    let one = gated(b"entry one", []);
    let first = env.pack(&[(a, one.clone())], Storage::Raw);
    env.mount(&store, first.clone()).unwrap();
    gate.hold(b"entry one");
    let table = table_of([(a, one.version())]);
    let hold = store.hold_table(&table, NOW);
    gate.wait_entered(b"entry one");
    env.provide(&store, &[(a, gated(b"entry two", []))]);
    store.retire(&first).unwrap();
    assert!(matches!(store.pinned(hold), Some(Readiness::Pending)), "its load is in flight");
    assert_eq!(stats(&store).cancelled, 0, "no change of the index cancels a table hold's load");
    gate.open(b"entry one");
    env.settle(&store);
    assert_eq!(table_at(&store, hold, "the load ran to its end"), table);
    assert_eq!(gate.entered().len(), 1, "and the newer version was asked for by nobody");
    store.release(hold).unwrap();
    env.shutdown();
}

/// A budget with no room for one of the hold's own loads: the hold answers that refusal
/// once the others have ended, and its release leaves the figures as they were before it,
/// for a hold with a refusal, for a hold that retries it with room, and for one released
/// with every load in flight.
#[test]
fn a_table_holds_release_leaves_the_accounting_as_the_hold_found_it() {
    let env = Env::with_background_workers("table_holds_accounting", 4);
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let (kept, a, b, c, d) = (id("kept"), id("a"), id("b"), id("c"), id("d"));
    let versions = [
        (kept, gated(b"kept", [])),
        (a, gated(b"four", [d])),
        (b, gated(b"larger than the room", [])),
        (c, gated(b"five5", [])),
        (d, gated(b"d", [])),
    ];
    env.provide(&store, &versions);
    // Resident before the hold, under a hold of its own, and named by the table too.
    let before = store.hold(&set_of([kept]), NOW);
    env.settle(&store);
    let figures = || {
        let now = stats(&store);
        (now.resident_bytes, now.charged_bytes, now.in_flight_bytes, now.holds)
    };
    let start = figures();
    assert_eq!(start, (4, 4, 0, 1));
    let named = |(id, cooked): &(AssetId, CookedAsset)| (*id, cooked.version());
    let table = table_of(versions[..4].iter().map(named));

    let memory = MemoryBudget { resident_bytes: 4 + 4 + 1 + 5 };
    store.set_budgets(Budgets { memory, ..Budgets::UNBOUNDED });
    let hold = store.hold_table(&table, NOW);
    env.settle(&store);
    let version = Some(versions[2].1.version());
    let refused = AssetFailure { id: b, version, kind: ErrorKind::ResourceExhausted };
    let answer = store.pinned(hold).expect("a live hold").map(|_| ());
    assert_eq!(answer, Readiness::Failed(refused), "one own load was refused");
    assert_eq!(figures(), (14, 14, 0, 2), "a refused load charges nothing");
    store.release(hold).unwrap();
    assert_eq!(figures(), start, "after a hold with a refusal");

    store.set_budgets(Budgets::UNBOUNDED);
    let hold = store.hold_table(&table, NOW);
    env.settle(&store);
    assert_eq!(table_at(&store, hold, "there is room for each"), table);
    store.release(hold).unwrap();
    assert_eq!(figures(), start, "after a hold that was ready");

    gate.hold_all();
    let hold = store.hold_table(&table, NOW);
    assert!(matches!(store.pinned(hold), Some(Readiness::Pending)));
    store.release(hold).unwrap();
    assert_eq!(figures().1, start.1, "the release cancels what is in flight");
    gate.open_all();
    env.settle(&store);
    assert_eq!(figures(), start, "after a hold released while it loaded");
    store.release(before).unwrap();
    assert_eq!(figures(), (0, 0, 0, 0));
    env.shutdown();
}

/// The assets of the several-threads test: three contents of each, every third of which
/// its loader refuses, and every asset with a dependency on the next lower even one that
/// is not refused.
const ASSETS: usize = 12;

fn asset(at: usize) -> AssetId {
    id(&format!("threads {at}"))
}

fn refused(at: usize) -> bool {
    at % 3 == 2
}

fn content(at: usize, round: usize) -> CookedAsset {
    let word = if refused(at) { "refuse" } else { "asset" };
    let dependency = (at % 2 == 1).then(|| asset(at - 1)).filter(|_| !refused(at - 1));
    gated(format!("{word} {at} of {round}").as_bytes(), dependency)
}

/// A small generator of the test's own, so that a run's calls are the same on every
/// machine; how the threads interleave is not.
struct Draws(u64);

impl Draws {
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
        ((self.0 >> 33) % bound as u64) as usize
    }
}

/// Holds on tables, their releases and `pinned` from four threads at once, beside holds on
/// sets of the same assets and a fifth thread that mounts and retires a pack of newer
/// versions, over a store that loads and that fails every third asset. Checked, with no
/// time in it:
///
/// - `pinned` of a live hold on a table is `Pending`, or what the model answers: the table
///   where the loader refuses none of its entries, and otherwise the loader's failure of
///   the lowest refused one;
/// - once answered, it answers the same until the release, so no version a live hold names
///   was unloaded, and `get` of each entry agrees;
/// - two answers read between two reads of an unchanged generation are the same;
/// - at the end every hold is gone, and `charged_bytes`, `resident_bytes` and `holds` are
///   what they were at the start.
///
/// The index changes once for each round that ends, so that every wait ends: a load waits
/// while the index renames its dependency, and its task while the tasks of cancelled loads
/// are ahead of it on the workers, so under changes without a pause a hold can stay
/// `Pending` for as long as they go on. Between two changes the other threads' loads are
/// finite, and some round ends.
///
/// The store checks its keeping against a sweep of the whole after every step.
#[test]
fn table_holds_taken_and_released_on_several_threads_keep_what_they_name() {
    const THREADS: usize = 4;
    const ROUNDS: usize = 150;
    let env = Env::with_background_workers("table_holds_threads", 4);
    let (loaders, _) = test_loaders();
    let store = env.store(loaders);
    for round in 0..2 {
        let assets: Vec<_> = (0..ASSETS).map(|at| (asset(at), content(at, round))).collect();
        env.provide(&store, &assets);
    }
    let newer: Vec<_> = (0..ASSETS).map(|at| (asset(at), content(at, 2))).collect();
    let newer = env.pack(&newer, Storage::Raw);
    let start = stats(&store);
    assert_eq!((start.charged_bytes, start.resident_bytes, start.holds), (0, 0, 0));

    let answered = Arc::new([const { AtomicBool::new(false) }; 2]);
    let ended = Arc::new(AtomicUsize::new(0));
    let threads: Vec<_> = (0..THREADS)
        .map(|thread| {
            let store = store.clone();
            let answered = Arc::clone(&answered);
            let ended = Arc::clone(&ended);
            std::thread::spawn(move || {
                let mut draws = Draws(thread as u64 + 1);
                for _ in 0..ROUNDS {
                    let on_set = (draws.below(2) == 0)
                        .then(|| store.hold(&set_of([asset(draws.below(ASSETS))]), NOW));
                    let entries: Vec<(AssetId, AssetVersion, bool)> = (0..1 + draws.below(4))
                        .map(|_| (draws.below(ASSETS), draws.below(2)))
                        .map(|(at, round)| (asset(at), content(at, round).version(), refused(at)))
                        .collect();
                    let table = table_of(entries.iter().map(|&(id, version, _)| (id, version)));
                    let fails = |id: AssetId| entries.iter().any(|entry| entry.0 == id && entry.2);
                    let failure = table.iter().find(|&(id, _)| fails(id)).map(|(id, version)| {
                        AssetFailure { id, version: Some(version), kind: ErrorKind::InvalidData }
                    });
                    let model = failure.map_or(Readiness::Ready(table.clone()), Readiness::Failed);
                    answered[usize::from(failure.is_some())].store(true, Ordering::Relaxed);

                    let hold = store.hold_table(&table, LoadPriority(draws.below(3) as u8));
                    let read = || {
                        let answer = store.pinned(hold).expect("a live hold");
                        answer.map(|pinned: PinnedTable| pinned.table().clone())
                    };
                    // Half the holds are released with their loads in flight.
                    if draws.below(2) == 0 {
                        eventually("the hold's loads ended", || {
                            let before = store.generation();
                            let answers = [read(), read()];
                            if store.generation() == before {
                                assert_eq!(answers[0], answers[1], "under one generation");
                            }
                            answers[1] != Readiness::Pending
                        });
                        for _ in 0..1 + draws.below(8) {
                            assert_eq!(read(), model, "an answer stands until the release");
                            for (id, version) in table.iter() {
                                let kept = store.get(id, version).ready().is_some();
                                assert_eq!(kept, !fails(id), "a version a live hold names");
                            }
                            std::thread::yield_now();
                        }
                    } else {
                        let answer = read();
                        assert!(answer == Readiness::Pending || answer == model, "{answer:?}");
                    }
                    store.release(hold).unwrap();
                    assert!(store.pinned(hold).is_none(), "released");
                    if let Some(on_set) = on_set {
                        store.release(on_set).unwrap();
                    }
                    ended.fetch_add(1, Ordering::Relaxed);
                }
            })
        })
        .collect();
    let finished = || threads.iter().all(|thread| thread.is_finished());
    let mut mounts = 0;
    while !finished() {
        let before = ended.load(Ordering::Relaxed);
        env.mount(&store, newer.clone()).unwrap();
        store.retire(&newer).unwrap();
        mounts += 1;
        eventually("a round ended", || ended.load(Ordering::Relaxed) > before || finished());
    }
    for thread in threads {
        thread.join().expect("a thread's assertions held");
    }
    env.settle(&store);
    assert!(mounts > 0, "the index changed under the holds");
    for (kind, seen) in ["ready", "failed"].iter().zip(answered.iter()) {
        assert!(seen.load(Ordering::Relaxed), "some table was one that ends {kind}");
    }
    let now = stats(&store);
    let left = (now.charged_bytes, now.resident_bytes, now.holds, now.in_flight_bytes);
    assert_eq!(left, (0, 0, 0, 0), "every hold is gone, and what it charged");
    assert!(now.unloaded > 0, "versions were unloaded beside the live holds");
    env.shutdown();
}
