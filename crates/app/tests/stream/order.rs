//! The points the stream design's architect was least sure of, each tested where it can
//! fail: the order `Server::step` calls `unloaded`, `accepted` and `refused` in (README,
//! "Streaming", *A region loaded again before its records are kept*; the server's row of
//! "What `stream-impl` changes"), the driver's `Drop` (*The driver's end releases
//! everything*), and each distinct failure entering once for a region (*Failures*).
//! `refused` is `an_unload_keeps_its_records_and_the_region_loads_from_them`'s, and the
//! server's own order that of
//! `join_then_leave_keeps_every_region_from_the_step_that_loads_and_unloads_one`
//! (`tests/proof/store.rs`).

use super::*;

/// A driver over `content` with `regions` loaded, the world having accepted each.
fn loaded(content: &Content, executor: &Executor, regions: &[RegionId]) -> Streamer {
    let mut driver = driver(executor, content, StreamBudget::UNBOUNDED, None, StreamPace::Lockstep);
    for &region in regions {
        driver.request(region, near(1));
    }
    let mut input = TickInput::default();
    let frame = settle(&mut driver, &mut input);
    assert_eq!(frame.entered, regions);
    accept(&mut driver, &input);
    driver
}

/// A resync: one frame unloads A, loaded when its step began, and carries a caller's
/// bundle for it, so `unloaded` comes before `accepted`. The diff is superseded: its
/// records are dropped when it ends, `stored` never holds A, and the holds A had are
/// released as after any unload.
#[test]
fn an_unload_before_the_accepted_bundle_of_its_frame_is_superseded() {
    let content = content(&[A]);
    let executor = executor();
    let mut driver = loaded(&content, &executor, &[A]);
    assert!(content.cooked.store.stats().holds >= 1);

    driver.unloaded(export_of(A, &content.baselines[&A]));
    driver.accepted(A, Arc::clone(&content.baselines[&A]));
    let mut input = TickInput::default();
    let frame = settle(&mut driver, &mut input);
    assert!(frame.entered.is_empty() && input.loaded.is_empty(), "the caller's bundle loaded");
    assert!(driver.stored().is_empty(), "a loaded region is never stored");
    assert!(driver.baseline(A).is_some(), "A is loaded, from the caller's bundle");
    assert_eq!(driver.stats().unloaded, 0, "no export was kept");
    assert_eq!(content.cooked.store.stats().holds, 0, "a caller's bundle holds nothing");
}

/// A region the step itself loaded and unloaded: `accepted` comes first, so the unload
/// diffs against the baseline it records, and its records are kept.
#[test]
fn an_unload_after_the_accepted_bundle_of_its_own_step_keeps_its_records() {
    let content = content(&[A]);
    let executor = executor();
    let mut driver =
        driver(&executor, &content, StreamBudget::UNBOUNDED, None, StreamPace::Lockstep);
    driver.request(A, near(1));
    let mut input = TickInput::default();
    settle(&mut driver, &mut input);

    accept(&mut driver, &input);
    driver.unloaded(export_of(A, &content.baselines[&A]));
    let mut input = TickInput::default();
    let frame = settle(&mut driver, &mut input);
    assert!(frame.entered.is_empty());
    assert!(matches!(driver.stored().get(&A), Some(StoredRegion::Records { .. })));
    assert!(driver.baseline(A).is_none());
    assert_eq!(content.cooked.store.stats().holds, 0, "released once the records were kept");
}

/// The failures that one settled wait put into the frame, by asset.
fn failed_after(driver: &mut Streamer, region: RegionId, assets: &[AssetId]) -> Vec<AssetId> {
    let assets = AssetSet::from_iter(assets.iter().copied());
    driver.widen(ResidentAssets { tick: Tick(1), region, assets });
    let mut input = TickInput::default();
    let frame = settle(driver, &mut input);
    assert!(frame.refusals.is_empty(), "a failed wider hold adds no refusal");
    input.failures.iter().map(|failure| failure.id).collect()
}

/// Each distinct failure enters once for a region while the region stays wanted or
/// loaded: again for another region; not again for a later hold of the region that fails
/// as before; a distinct one for the region; and again once the region has been neither
/// wanted nor loaded.
#[test]
fn each_distinct_failure_enters_once_for_a_region_while_it_stays_wanted_or_loaded() {
    let content = content(&[A, B]);
    let executor = executor();
    let mut driver = loaded(&content, &executor, &[A, B]);

    assert_eq!(failed_after(&mut driver, A, &[bad(1)]), [bad(1)]);
    assert_eq!(failed_after(&mut driver, B, &[bad(1)]), [bad(1)], "another region's");
    assert_eq!(failed_after(&mut driver, A, &[bad(1), stray()]), [], "as before, for A");
    assert_eq!(failed_after(&mut driver, A, &[bad(2)]), [bad(2)], "a distinct failure");

    driver.unloaded(export_of(A, &content.baselines[&A]));
    let mut input = TickInput::default();
    settle(&mut driver, &mut input);
    assert!(matches!(driver.stored().get(&A), Some(StoredRegion::Records { .. })));
    driver.request(A, near(1));
    let mut input = TickInput::default();
    assert_eq!(settle(&mut driver, &mut input).entered, [A]);
    accept(&mut driver, &input);
    assert_eq!(failed_after(&mut driver, A, &[bad(1)]), [bad(1)], "A was gone between");
    assert_eq!(failed_after(&mut driver, B, &[bad(1), stray()]), [], "B stayed loaded");
}

/// The driver's end releases everything on every path: a loaded region's holds, a load's
/// hold whose sets' loads are in flight, and an unload's whose diff may still run.
#[test]
fn a_dropped_driver_releases_every_hold_it_had() {
    let content = content(&[A, B, C]);
    let executor = executor();
    let mut driver = loaded(&content, &executor, &[A, B]);
    let closed = content.loads.close();
    driver.request(C, near(1));
    let mut input = TickInput::default();
    wait_until(&mut driver, &mut input, || content.gate.naming(asset_of(C)) == 1);
    driver.unloaded(export_of(B, &content.baselines[&B]));
    assert!(content.cooked.store.stats().holds >= 3, "A's, B's and C's");

    drop(driver);
    drop(closed);
    eventually(|| content.cooked.store.stats().holds == 0);
}

/// On an executor that has shut down, the drop's task is dropped where it is spawned: the
/// drop neither panics nor releases anything, and the store's own end frees what the holds
/// kept.
#[test]
fn a_driver_dropped_after_its_executor_shut_down_releases_nothing() {
    let content = content(&[A]);
    let executor = executor();
    let driver = loaded(&content, &executor, &[A]);
    let held = content.cooked.store.stats().holds;
    assert!(held >= 1);
    executor.shutdown();
    drop(driver);
    for _ in 0..50 {
        assert_eq!(content.cooked.store.stats().holds, held);
        std::thread::sleep(Duration::from_millis(1));
    }
}
