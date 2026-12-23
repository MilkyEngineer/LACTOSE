//! README, "Streaming", *What a step takes in* (D194): a poll that is no wait's puts the
//! first `StreamBudget::entering` of the ready bundles into its frame in *Order*, and what
//! is no bundle of the driver's own is neither counted nor held back.
//!
//! The driver's executor has one `Background` worker, which runs what it is given in the
//! order it was given, so [`ended`] is a fence: after it, every task the driver has spawned
//! has ended. So each test says which bundles are ready at a poll, and nothing is timed.

use lactose_persist::RegionRecords;
use lactose_sim::RegionBundle;

use super::*;

const D: RegionId = RegionId(4);

const ONE_A_STEP: StreamBudget = StreamBudget { entering: 1, ..StreamBudget::UNBOUNDED };

fn one_worker() -> Executor {
    let workers = Workers { background_workers: Some(1), ..Workers::default() };
    start_executor(workers).unwrap()
}

/// Returns once every task the driver has spawned on `executor` has ended.
fn ended(executor: &Executor) {
    executor.block_on(executor.spawn(WorkerClass::Background, async {})).unwrap();
}

/// Requests each region at its distance and polls until the driver waits for every
/// region's set alone, each set's asset closed at the gate.
fn waiting_for_sets(
    content: &Content,
    executor: &Executor,
    driver: &mut Streamer,
    regions: &[(RegionId, u32)],
) {
    for &(region, distance) in regions {
        content.gate.close(asset_of(region));
        driver.request(region, near(distance));
    }
    let mut input = TickInput::default();
    let held = || regions.iter().all(|&(region, _)| content.gate.naming(asset_of(region)) == 1);
    wait_until(driver, &mut input, held);
    ended(executor);
    wait(driver, &mut input, 1);
    // Each set whole: the region's own asset, and the one every region names.
    let published = |asset| matches!(content.store.newest(asset), Readiness::Ready(_));
    let assets = regions.iter().map(|&(region, _)| asset_of(region)).chain([shared()]);
    eventually(|| assets.clone().all(published));
    assert!(input.loaded.is_empty());
}

/// Opens each region's set; the poll that finds the sets, whose regions it returns, starts
/// their bundles, and they are built when this returns.
fn build(
    content: &Content,
    executor: &Executor,
    driver: &mut Streamer,
    regions: &[RegionId],
) -> Vec<RegionId> {
    for &region in regions {
        content.gate.open(asset_of(region));
    }
    let entered = step(driver);
    ended(executor);
    entered
}

/// One step of a world: a poll into a frame of its own, whose bundles the world loads.
fn step(driver: &mut Streamer) -> Vec<RegionId> {
    let mut input = TickInput::default();
    let frame = driver.poll(&mut input).unwrap();
    assert!(frame.refusals.is_empty(), "{:?}", frame.refusals);
    assert_eq!(input.loaded.keys().copied().collect::<Vec<_>>(), frame.entered);
    accept(driver, &input);
    frame.entered
}

/// A caller's bundle of `region`, with a seed no region of the layout has.
fn callers(content: &Content, region: RegionId) -> RegionBundle {
    RegionBundle {
        seed: 7,
        mode: RegionMode::Frozen,
        baseline: Arc::clone(&content.baselines[&region]),
        overlay: None,
        resources: Vec::new(),
        transient_resources: Vec::new(),
        assets: None,
    }
}

/// Four regions whose bundles one poll finds built enter in four polls, the nearest first
/// and, of two as near, the lower ID, whatever their IDs otherwise. Meanwhile each is
/// resident and counted as waiting, and the driver is not settled.
#[test]
fn regions_ready_at_one_poll_enter_one_a_poll_in_order() {
    let content = content(&[A, B, C, D]);
    let executor = one_worker();
    let mut driver = driver(&executor, &content, ONE_A_STEP, None, StreamPace::Free);
    waiting_for_sets(&content, &executor, &mut driver, &[(A, 3), (B, 2), (C, 1), (D, 2)]);
    assert_eq!(build(&content, &executor, &mut driver, &[A, B, C, D]), []);

    for (entered, waiting) in [(C, 3), (B, 2), (D, 1), (A, 0)] {
        assert!(!driver.settled());
        assert_eq!(step(&mut driver), [entered]);
        let stats = driver.stats();
        assert_eq!((stats.waiting_to_enter, stats.resident), (waiting, 4));
    }
    assert_eq!(settle(&mut driver, &mut TickInput::default()).entered, []);
    assert_eq!(driver.stats().entered, 4);
}

/// A nearer region whose bundle is built later enters before a farther one that waited.
#[test]
fn a_nearer_region_ready_later_enters_before_a_farther_one_that_waited() {
    let content = content(&[A, B, C, D]);
    let executor = one_worker();
    let mut driver = driver(&executor, &content, ONE_A_STEP, None, StreamPace::Free);
    waiting_for_sets(&content, &executor, &mut driver, &[(A, 4), (B, 3), (C, 2), (D, 1)]);
    assert_eq!(build(&content, &executor, &mut driver, &[A, B, C]), []);

    assert_eq!(step(&mut driver), [C]);
    assert_eq!(build(&content, &executor, &mut driver, &[D]), [B], "D's bundle is not built");
    assert_eq!(step(&mut driver), [D]);
    assert_eq!(step(&mut driver), [A]);
}

/// The order is that of the urgencies the loads have now: one that rises moves its region
/// to the front, and one that falls to the back.
#[test]
fn an_urgency_that_moves_reorders_the_regions_that_wait() {
    let content = content(&[A, B, C, D]);
    let executor = one_worker();
    let mut driver = driver(&executor, &content, ONE_A_STEP, None, StreamPace::Free);
    waiting_for_sets(&content, &executor, &mut driver, &[(A, 4), (B, 3), (C, 2), (D, 1)]);
    build(&content, &executor, &mut driver, &[A, B, C, D]);

    assert_eq!(step(&mut driver), [D]);
    driver.urgency(A, near(0));
    driver.urgency(C, near(9));
    assert_eq!(step(&mut driver), [A]);
    assert_eq!(step(&mut driver), [B]);
    assert_eq!(step(&mut driver), [C]);
}

/// A number of two takes in the first two.
#[test]
fn the_number_is_the_regions_a_poll_takes_in() {
    let content = content(&[A, B, C]);
    let executor = one_worker();
    let two = StreamBudget { entering: 2, ..StreamBudget::UNBOUNDED };
    let mut driver = driver(&executor, &content, two, None, StreamPace::Free);
    waiting_for_sets(&content, &executor, &mut driver, &[(A, 3), (B, 2), (C, 1)]);
    build(&content, &executor, &mut driver, &[A, B, C]);
    assert_eq!(step(&mut driver), [B, C]);
    assert_eq!(step(&mut driver), [A]);
}

/// Every ready region enters one frame under `Lockstep` whatever the number, and under
/// `Free` where there is none.
#[test]
fn a_lockstep_poll_and_an_unbounded_one_take_in_every_ready_region() {
    for (budget, pace) in
        [(ONE_A_STEP, StreamPace::Lockstep), (StreamBudget::UNBOUNDED, StreamPace::Free)]
    {
        let content = content(&[A, B, C]);
        let executor = one_worker();
        let mut driver = driver(&executor, &content, budget, None, pace);
        waiting_for_sets(&content, &executor, &mut driver, &[(A, 3), (B, 2), (C, 1)]);
        assert_eq!(build(&content, &executor, &mut driver, &[A, B, C]), []);
        assert_eq!(step(&mut driver), [A, B, C], "{pace:?}");
        assert_eq!(driver.stats().waiting_to_enter, 0);
    }
}

/// A load that ends in an error ends in the poll that finds it, beside bundles that wait
/// and more urgent than it: here records stored under C that are A's, which are not staged.
#[test]
fn an_error_among_ready_regions_ends_in_the_poll_that_finds_it() {
    let content = content(&[A, B, C]);
    let executor = one_worker();
    let config = StreamConfig { budget: ONE_A_STEP, ..StreamConfig::UNBOUNDED };
    let (schemas, migrations) = (Arc::clone(&content.schemas), Arc::clone(&content.migrations));
    let wrong = RegionRecords::cooked(A, 1, content.baselines[&C].content_hash());
    let stored = StoredRegion::Records { records: Arc::new(wrong), assets: None };
    let stored = BTreeMap::from([(C, stored)]);
    let mut driver =
        Streamer::new(&executor, content.cooked.clone(), schemas, migrations, config, stored);
    let baseline = baseline_of(&content, C);
    content.gate.close(baseline);
    waiting_for_sets(&content, &executor, &mut driver, &[(A, 3), (B, 2)]);
    driver.request(C, near(9));
    wait(&mut driver, &mut TickInput::default(), 1);
    ended(&executor);
    wait(&mut driver, &mut TickInput::default(), 1);
    eventually(|| matches!(content.store.newest(baseline), Readiness::Ready(_)));
    // The next poll starts A's bundle, B's and the stage of C's records.
    content.gate.open(baseline);
    assert_eq!(build(&content, &executor, &mut driver, &[A, B]), []);

    let mut input = TickInput::default();
    let frame = driver.poll(&mut input).unwrap();
    assert_eq!(frame.entered, [B]);
    let kind = ErrorKind::InvalidData;
    assert_eq!(frame.refusals, [StreamRefusal::Load { region: C, kind }]);
    assert_eq!((driver.stats().waiting_to_enter, driver.stats().refused_load), (1, 1));
    accept(&mut driver, &input);
    assert_eq!(step(&mut driver), [A]);
}

/// A caller's bundle, the stored state that replaces one, a later table and a failure are
/// neither counted nor held back: each is in the frame of the poll that has it, beside the
/// one region of the driver's own.
#[test]
fn a_callers_bundles_a_table_and_a_failure_are_neither_counted_nor_held_back() {
    let content = content(&[A, B, C, D]);
    let executor = one_worker();
    let mut driver = driver(&executor, &content, ONE_A_STEP, None, StreamPace::Free);
    // D is loaded, and A was: its records are stored.
    for region in [D, A] {
        driver.request(region, near(1));
        let mut input = TickInput::default();
        assert_eq!(settle(&mut driver, &mut input).entered, [region]);
        accept(&mut driver, &input);
    }
    driver.unloaded(export_of(A, &content.baselines[&A]));
    settle(&mut driver, &mut TickInput::default());
    assert!(driver.stored().contains_key(&A));

    waiting_for_sets(&content, &executor, &mut driver, &[(B, 2), (C, 1)]);
    assert_eq!(build(&content, &executor, &mut driver, &[B, C]), []);
    let widen = |driver: &mut Streamer, asset: AssetId| {
        let assets = AssetSet::from_iter([asset]);
        driver.widen(ResidentAssets { tick: Tick(1), region: D, assets });
        ended(&executor);
    };
    widen(&mut driver, stray());
    eventually(|| matches!(content.store.newest(stray()), Readiness::Ready(_)));

    // Region 9 is in no layout: the caller's alone.
    let ninth = RegionId(9);
    let mut input = TickInput::default();
    input.loaded.insert(ninth, callers(&content, B));
    input.loaded.insert(A, callers(&content, A));
    let frame = driver.poll(&mut input).unwrap();
    assert_eq!(frame.entered, [C], "one of the driver's own");
    assert_eq!(input.loaded.keys().copied().collect::<Vec<_>>(), [A, C, ninth]);
    assert_eq!(input.loaded[&A].seed, 1, "the stored state, in the caller's entry's place");
    assert_eq!(input.assets.keys().copied().collect::<Vec<_>>(), [D], "D's wider table");
    assert_eq!(driver.stats().waiting_to_enter, 1);
    accept(&mut driver, &input);

    widen(&mut driver, missing(D));
    let mut input = TickInput::default();
    input.loaded.insert(ninth, callers(&content, B));
    let frame = driver.poll(&mut input).unwrap();
    assert_eq!(frame.entered, [B]);
    assert_eq!(input.failures.iter().map(|failure| failure.id).collect::<Vec<_>>(), [missing(D)]);
}

/// A region that waits to enter is let go as a loading one is: by a `Cancel`, by a caller's
/// entry for it, which is then what the frame carries, and by the driver's end. Each
/// releases its holds.
#[test]
fn a_region_that_waits_to_enter_is_let_go_as_a_loading_one() {
    let content = content(&[A, B, C, D]);
    let executor = one_worker();
    let mut driver = driver(&executor, &content, ONE_A_STEP, None, StreamPace::Free);
    waiting_for_sets(&content, &executor, &mut driver, &[(A, 4), (B, 3), (C, 2), (D, 1)]);
    build(&content, &executor, &mut driver, &[A, B, C, D]);
    assert_eq!(step(&mut driver), [D]);
    assert_eq!(driver.stats().waiting_to_enter, 3);

    driver.cancel(C);
    assert_eq!((driver.stats().waiting_to_enter, driver.stats().resident), (2, 3));
    eventually(|| content.gate.naming(asset_of(C)) == 0);

    let mut input = TickInput::default();
    input.loaded.insert(B, callers(&content, B));
    let frame = driver.poll(&mut input).unwrap();
    assert_eq!(frame.entered, [A], "B's place goes to the next: its entry is the caller's");
    assert_eq!(input.loaded[&B].seed, 7);
    accept(&mut driver, &input);
    eventually(|| content.gate.naming(asset_of(B)) == 0);

    waiting_for_sets(&content, &executor, &mut driver, &[(C, 1)]);
    assert_eq!(build(&content, &executor, &mut driver, &[C]), []);
    assert_eq!(content.gate.naming(asset_of(C)), 1);
    drop(driver);
    eventually(|| content.cooked.store.stats().holds == 0);
}

/// *Threads*: the bundle of a cancelled region that waited, whose rows are the region's, is
/// dropped in the task that releases and not on the thread that cancels. The one
/// `Background` worker is kept busy meanwhile, and the bundle's reference to the region's
/// baseline is counted.
#[test]
fn a_cancelled_regions_bundle_is_not_dropped_on_the_calling_thread() {
    let content = content(&[A, B]);
    let executor = one_worker();
    let mut driver = driver(&executor, &content, ONE_A_STEP, None, StreamPace::Free);
    waiting_for_sets(&content, &executor, &mut driver, &[(A, 2), (B, 1)]);
    build(&content, &executor, &mut driver, &[A, B]);
    assert_eq!(step(&mut driver), [B]);
    ended(&executor);
    let Readiness::Ready(handle) = content.store.newest(baseline_of(&content, A)) else {
        panic!("A's hold keeps its baseline published");
    };
    let baseline = Arc::clone(handle.downcast::<RegionBaseline>().unwrap().baseline());

    let (started, busy) = std::sync::mpsc::channel::<()>();
    let (go, wait_for_go) = std::sync::mpsc::channel::<()>();
    let task = async move {
        started.send(()).unwrap();
        let _ = wait_for_go.recv();
    };
    executor.spawn(WorkerClass::Background, task).detach();
    busy.recv().unwrap();
    let before = Arc::strong_count(&baseline);
    driver.cancel(A);
    let after = Arc::strong_count(&baseline);
    go.send(()).unwrap();
    assert_eq!(after, before, "a reference was dropped on the calling thread");
    ended(&executor);
    assert!(Arc::strong_count(&baseline) < before);
}
