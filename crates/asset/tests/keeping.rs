//! Residency's keeping (`README.md`, "Residency", "A step's cost"): what a step does to find
//! what is kept, wanted and at which priority follows what the step changes, not what the
//! store holds. Counted by `Store::residency_work`, not timed, so that a loaded machine
//! changes nothing.

use crate::common;

use common::*;
use lactose_asset::{Storage, Store};
use lactose_asset_api::{
    AssetCatalog, AssetId, AssetResidency, AssetSet, CookedAsset, LoadPriority, PublishedAssets,
};

const NOW: LoadPriority = LoadPriority(0);

/// The keeping's work in what `act` does, settled.
fn work(env: &Env, store: &Store, act: impl FnOnce()) -> u64 {
    let before = store.residency_work();
    act();
    env.settle(store);
    store.residency_work() - before
}

/// The work of seven small steps in a store that holds `held` assets, each with one
/// dependency, under one hold: a hold of one more asset with a dependency, its release, a
/// hold on a table of that asset's version, its release, a `request_newest` of one asset, an `unload` of that version, and a mount that renames
/// one held asset, which is reloaded.
fn small_steps(held: usize) -> [u64; 7] {
    let env = Env::new(&format!("keeping_{held}")).unchecked();
    let (loaders, _) = test_loaders();
    let store = env.store(loaders);
    let mut assets: Vec<(AssetId, CookedAsset)> = Vec::new();
    for at in 0..held {
        let dependency = id(&format!("dependency {at}"));
        assets.push((dependency, text(format!("dependency {at}").as_bytes(), [])));
        assets
            .push((id(&format!("held {at}")), text(format!("held {at}").as_bytes(), [dependency])));
    }
    let (extra, extra_dependency, asked) = (id("extra"), id("extra dependency"), id("asked"));
    assets.push((extra_dependency, text(b"extra dependency", [])));
    assets.push((extra, text(b"extra", [extra_dependency])));
    assets.push((asked, text(b"asked", [])));
    env.provide(&store, &assets);
    let set: AssetSet = (0..held).map(|at| id(&format!("held {at}"))).collect();
    let all = store.hold(&set, NOW);
    env.settle(&store);

    let mut one = None;
    let hold = work(&env, &store, || one = Some(store.hold(&set_of([extra]), NOW)));
    let release = work(&env, &store, || store.release(one.unwrap()).unwrap());
    let table = table_of([(extra, text(b"extra", [extra_dependency]).version())]);
    let hold_table = work(&env, &store, || one = Some(store.hold_table(&table, NOW)));
    let release_table = work(&env, &store, || store.release(one.unwrap()).unwrap());
    let request = work(&env, &store, || store.request_newest(asked, NOW));
    let version = store.newest(asked).ready().expect("loaded").version();
    let unload = work(&env, &store, || store.unload(asked, version));
    let renamed = id("held 0");
    let pack = env.pack(&[(renamed, text(b"held 0, again", [id("dependency 0")]))], Storage::Raw);
    let mount = work(&env, &store, || env.mount(&store, pack).unwrap());
    store.release(all).unwrap();
    env.shutdown();
    [hold, release, hold_table, release_table, request, unload, mount]
}

/// The work of three steps in a store that holds `held` assets that all declare one
/// shared dependency, under one hold: a hold of one more asset that declares it too, its
/// release, and a mount that renames every held asset, each of which declares the shared
/// one again and is reloaded.
fn shared_steps(held: usize) -> [u64; 3] {
    let env = Env::new(&format!("keeping_shared_{held}")).unchecked();
    let (loaders, _) = test_loaders();
    let store = env.store(loaders);
    let shared = id("shared");
    let name = |at: usize| id(&format!("sharing {at}"));
    let mut assets: Vec<(AssetId, CookedAsset)> = vec![(shared, text(b"shared", []))];
    for at in 0..held {
        assets.push((name(at), text(format!("sharing {at}").as_bytes(), [shared])));
    }
    let extra = id("sharing extra");
    assets.push((extra, text(b"sharing extra", [shared])));
    env.provide(&store, &assets);
    let set: AssetSet = (0..held).map(name).collect();
    let all = store.hold(&set, NOW);
    env.settle(&store);

    let mut one = None;
    let hold = work(&env, &store, || one = Some(store.hold(&set_of([extra]), NOW)));
    let release = work(&env, &store, || store.release(one.unwrap()).unwrap());
    let again: Vec<(AssetId, CookedAsset)> = (0..held)
        .map(|at| (name(at), text(format!("sharing {at}, again").as_bytes(), [shared])))
        .collect();
    let pack = env.pack(&again, Storage::Raw);
    let mount = work(&env, &store, || env.mount(&store, pack).unwrap());
    store.release(all).unwrap();
    env.shutdown();
    [hold, release, mount]
}

/// Seven small steps cost the same in a store that holds 100 assets and in one that holds
/// 1,000, and little: the keeping looks below what each step changed. So do a hold and a
/// release of one more asset that declares a dependency 100 or 1,000 held assets share,
/// and a mount that renames all of those, each reloaded, costs no more for each than for
/// one. A keeping that sweeps the store at every step does work that follows what is held,
/// and one that walks every dependant of a shared dependency does work that follows how
/// many share it, and each fails here.
#[test]
fn a_steps_keeping_follows_what_it_changes_not_what_the_store_holds() {
    const BOUND: u64 = 64;
    let small = small_steps(100);
    let large = small_steps(1_000);
    assert_eq!(small, large, "the work of a small step is the same whatever is held");
    let steps =
        ["hold", "release", "table hold", "table hold's release", "request", "unload", "mount"];
    for (step, work) in steps.iter().zip(large) {
        assert!(work <= BOUND, "a {step}'s keeping visited {work} items");
    }

    let [hold, release, mount] = shared_steps(100);
    let [large_hold, large_release, large_mount] = shared_steps(1_000);
    assert_eq!(
        [hold, release],
        [large_hold, large_release],
        "a hold and a release among those that share a dependency cost the same however many do"
    );
    assert!(hold <= BOUND && release <= BOUND, "the hold visited {hold}, the release {release}");
    assert!(
        large_mount <= 10 * mount,
        "renaming ten times as many sharers visited {large_mount} items against {mount}"
    );
}

/// The keeping's own count of what a load passes on includes what a renaming asked of it
/// (`asked`), above what reaches it. A held asset `x` is loading at priority 9 under a
/// second hold when a mount renames it: its new load is asked for at 9, and declares a
/// dependency that `h` declares too. With the hold at 9 released, the new load is reached
/// at 0 and still passes 9 on; a hold of `h` at 5 and its release then find what reaches
/// the shared dependency from the count less what `h` passed. The check after every step
/// fails if the count passed the load's reach without what was asked.
#[test]
fn a_renamed_loads_asked_priority_reaches_a_shared_dependency_after_a_release() {
    // Two background workers are held in `x`'s gated loads, the first and the renamed one;
    // `h`'s load needs a third.
    let env = Env::with_background_workers("keeping_asked", 3);
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let (x, shared, h) = (id("asked x"), id("asked shared"), id("asked h"));
    env.provide(
        &store,
        &[
            (shared, text(b"asked shared", [])),
            (x, gated(b"asked x", [])),
            (h, text(b"asked h", [shared])),
        ],
    );
    gate.hold(b"asked x");
    gate.hold(b"asked x, again");
    let low = store.hold(&set_of([x]), LoadPriority(0));
    let high = store.hold(&set_of([x]), LoadPriority(9));
    gate.wait_entered(b"asked x");
    let pack = env.pack(&[(x, gated(b"asked x, again", [shared]))], Storage::Raw);
    env.mount(&store, pack).unwrap();
    store.release(high).unwrap();
    let other = store.hold(&set_of([h]), LoadPriority(5));
    eventually("h is current", || store.newest(h).ready().is_some());
    store.release(other).unwrap();
    assert!(store.newest(x).ready().is_none(), "the renamed load is still in flight");
    gate.open_all();
    env.settle(&store);
    store.release(low).unwrap();
    env.settle(&store);
    env.shutdown();
}

/// The checked twin of `tests/memory.rs`'s "50 holds released at once": a hold of a set
/// that a small window loads one member at a time, released at once, fifty times on four
/// background workers, with the check after every step. Each hold accepts a load of every
/// member, which its release either cancels or, once published, unloads.
#[test]
fn fifty_holds_released_at_once_keep_what_the_sweep_keeps() {
    const MEMBERS: u64 = 32;
    let env = Env::with_background_workers("keeping_fifty", 4);
    let (loaders, _) = test_loaders();
    let store = env.store(loaders);
    let assets: Vec<(AssetId, CookedAsset)> = (0..MEMBERS)
        .map(|at| (id(&format!("fifty {at}")), text(format!("fifty {at:04}").as_bytes(), [])))
        .collect();
    env.provide(&store, &assets);
    window(&store, 10);
    let set: AssetSet = assets.iter().map(|(asset, _)| *asset).collect();
    for _ in 0..50 {
        let held = store.hold(&set, NOW);
        std::thread::yield_now();
        store.release(held).unwrap();
    }
    env.settle(&store);
    let now = stats(&store);
    assert_eq!(now.cancelled + now.unloaded, 50 * MEMBERS, "each load cancelled or unloaded");
    assert_eq!((now.charged_bytes, now.holds), (0, 0), "nothing is left charged or held");
    env.shutdown();
}

/// What the count says of holds (`held`) is taken away with the rest of what a region
/// passes. A dependency `d` that a held `x` and a requested `y` both declare is reached
/// by `y` alone once the hold is released, and no hold reaches it then. The check after
/// every step fails if the region's own held reach were left counted as from outside.
#[test]
fn a_shared_dependency_is_unheld_once_the_hold_that_reached_it_is_released() {
    let env = Env::new("keeping_unheld");
    let (loaders, _) = test_loaders();
    let store = env.store(loaders);
    let (d, x, y) = (id("unheld d"), id("unheld x"), id("unheld y"));
    env.provide(
        &store,
        &[(d, text(b"unheld d", [])), (x, text(b"unheld x", [d])), (y, text(b"unheld y", [d]))],
    );
    store.request_newest(y, NOW);
    env.settle(&store);
    let hold = store.hold(&set_of([x]), NOW);
    env.settle(&store);
    store.release(hold).unwrap();
    env.settle(&store);
    assert!(store.newest(d).ready().is_some(), "d stays for y");
    env.shutdown();
}

/// A renaming that asks more of a load already reached counts what the load passes on
/// again. `x`'s version `b`, which declares `d`, is loading for an exact request at 0 when
/// a retirement names it again in place of the version a hold at 9 was loading, so the
/// renaming asks 9 of `b`'s load. Without the count kept at the renaming, taking away
/// what the load passes at 9 finds nothing counted there.
#[test]
fn a_renaming_that_asks_more_of_a_reached_load_counts_what_it_passes_again() {
    // Both of `x`'s gated loads are entered at once, each holding a background worker.
    let env = Env::with_background_workers("keeping_rename_asked", 2);
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let (d, x) = (id("rename asked d"), id("rename asked x"));
    let b = gated(b"rename asked x, b", [d]);
    let b_version = b.version();
    let first = env.pack(&[(d, text(b"rename asked d", [])), (x, b)], Storage::Raw);
    env.mount(&store, first).unwrap();
    let second = env.pack(&[(x, gated(b"rename asked x, a", []))], Storage::Raw);
    env.mount(&store, second.clone()).unwrap();
    gate.hold(b"rename asked x, a");
    gate.hold(b"rename asked x, b");
    store.request(x, b_version, NOW);
    let high = store.hold(&set_of([x]), LoadPriority(9));
    gate.wait_entered(b"rename asked x, a");
    store.retire(&second).unwrap();
    gate.open_all();
    env.settle(&store);
    store.release(high).unwrap();
    env.settle(&store);
    env.shutdown();
}
