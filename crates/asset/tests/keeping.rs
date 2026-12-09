//! Residency's keeping (`README.md`, "Residency", "A step's cost"): what a step does to find
//! what is kept, wanted and at which priority follows what the step changes, not what the
//! store holds. Counted by `Store::residency_work`, not timed, so that a loaded machine
//! changes nothing.

use crate::common;

use common::*;
use lactose_asset::{Storage, Store};
use lactose_asset_api::{
    AssetCatalog, AssetId, AssetResidency, AssetSet, CookedAsset, LoadPriority,
};

const NOW: LoadPriority = LoadPriority(0);

/// The keeping's work in what `act` does, settled.
fn work(env: &Env, store: &Store, act: impl FnOnce()) -> u64 {
    let before = store.residency_work();
    act();
    env.settle(store);
    store.residency_work() - before
}

/// The work of five small steps in a store that holds `held` assets, each with one
/// dependency, under one hold: a hold of one more asset with a dependency, its release, a
/// `request_newest` of one asset, an `unload` of that version, and a mount that renames
/// one held asset, which is reloaded.
fn small_steps(held: usize) -> [u64; 5] {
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
    let request = work(&env, &store, || store.request_newest(asked, NOW));
    let version = store.newest(asked).ready().expect("loaded").version();
    let unload = work(&env, &store, || store.unload(asked, version));
    let renamed = id("held 0");
    let pack = env.pack(&[(renamed, text(b"held 0, again", [id("dependency 0")]))], Storage::Raw);
    let mount = work(&env, &store, || env.mount(&store, pack).unwrap());
    store.release(all).unwrap();
    env.shutdown();
    [hold, release, request, unload, mount]
}

/// Five small steps cost the same in a store that holds 100 assets and in one that holds
/// 1,000, and little: the keeping looks below what each step changed. A keeping that
/// sweeps the store at every step does work that follows what is held, and fails here.
#[test]
fn a_steps_keeping_follows_what_it_changes_not_what_the_store_holds() {
    const BOUND: u64 = 64;
    let small = small_steps(100);
    let large = small_steps(1_000);
    assert_eq!(small, large, "the work of a small step is the same whatever is held");
    for (step, work) in ["hold", "release", "request", "unload", "mount"].iter().zip(large) {
        assert!(work <= BOUND, "a {step}'s keeping visited {work} items");
    }
}
