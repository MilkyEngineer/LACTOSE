//! The drop rule for a replaced table (`README.md`, "Streaming", *Threads*; C23, D1 and N2
//! of the design's reviews): a table a later one replaced is kept until the first poll that
//! finds in its `input`, at the poll's start and before it adds an entry, no `assets` entry
//! the driver made for the table's region, and is then moved into a background task.
//!
//! The tables are watched through [`shared`]'s blob. Each version is published, and the
//! version before it unloaded from the store, before the poll that brings it, so the last
//! reference to a version's blob is a table and the blob records the thread it was dropped
//! on; and each poll that should bring a later table finds it published.

use super::*;

/// The prefix of the executor's `Background` workers' thread names.
const BACKGROUND: &str = "whisk-background-";

/// The fills of [`shared`]'s blobs dropped so far, each with its thread.
fn dropped(content: &Content) -> Vec<(u8, Option<String>)> {
    let dropped = content.loads.dropped.lock().unwrap_or_else(PoisonError::into_inner);
    dropped.iter().filter(|(fill, _)| *fill > 0).cloned().collect()
}

/// Whether the blob of `fill` has been dropped, waiting for it a millisecond at a time up
/// to a bound that only a broken rule reaches.
fn gone(content: &Content, fill: u8) -> bool {
    for _ in 0..5_000 {
        if dropped(content).iter().any(|&(dropped, _)| dropped == fill) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    false
}

/// Publishes [`shared`] at `fill` and unloads `old` from the store, then waits until the
/// store has published the new version, and returns it.
fn publish(content: &Content, fill: u8, old: AssetVersion) -> AssetVersion {
    content.publish_shared(fill);
    content.gate.unload(shared(), old);
    for _ in 0..5_000 {
        if let Readiness::Ready(handle) = content.store.newest(shared())
            && handle.version() != old
        {
            return handle.version();
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("fill {fill} was never published");
}

/// One poll into `input`, which brings A's later table at `version`.
fn poll_in(driver: &mut Streamer, input: &mut TickInput, version: AssetVersion) {
    driver.poll(input).unwrap();
    let entry = input.assets.get(&A).and_then(|table| table.table().get(shared()));
    assert_eq!(entry, Some(version), "the poll brings A's later table");
}

/// D1's case and then N2's, over one loaded region whose [`shared`] the test publishes at
/// a new version, fill 2 to 5, each a step apart:
///
/// 1. the world holds A's bundle's table (fill 1), and a poll brings the table of fill 2;
/// 2. the step fails before its sync point, so that entry stays in `input`, and the next
///    poll replaces it with the table of fill 3: the table of fill 2 never reached the
///    world and goes at once, and the world's, of fill 1, is still kept;
/// 3. the step carries fill 3, and the world drops its table of fill 1, which is not the
///    blob's last reference;
/// 4. then a later table at every poll, each carried by the step after it: the poll of
///    fill 4 finds no entry at its start and moves the table of fill 1, the poll of fill 5
///    the table of fill 3, and the poll after the last the table of fill 4.
///
/// Every table is dropped on a `Background` worker and none on the thread that polls,
/// which is the frame's in a client.
#[test]
fn a_replaced_table_is_kept_by_its_region_until_a_poll_finds_no_entry_then_dropped_off_the_frame() {
    let content = content(&[A]);
    content.publish_shared(1);
    let executor = executor();
    let mut driver =
        driver(&executor, &content, StreamBudget::UNBOUNDED, None, StreamPace::Lockstep);
    driver.request(A, near(1));
    let mut input = TickInput::default();
    settle(&mut driver, &mut input);
    accept(&mut driver, &input);
    let bundle = input.loaded.remove(&A).expect("A's bundle");
    // What the world holds: the table its last sync point took.
    let mut world = bundle.assets.expect("A's table");
    let one = world.table().get(shared()).expect("A's set names the shared blob");
    let ours = std::thread::current().name().map(str::to_owned);

    // 1 and 2: the entry of fill 2 stays in `input`, and fill 3's replaces it.
    let mut input = TickInput::default();
    let two = publish(&content, 2, one);
    poll_in(&mut driver, &mut input, two);
    let three = publish(&content, 3, two);
    poll_in(&mut driver, &mut input, three);
    assert!(gone(&content, 2), "the replaced entry never reached the world: it goes at once");

    // 3: the step carries fill 3. The world's table of fill 1 is not its blob's last
    // reference: the driver keeps it until its next poll.
    std::thread::sleep(Duration::from_millis(10));
    world = input.assets.remove(&A).expect("the entry of fill 3");
    std::thread::sleep(Duration::from_millis(10));
    assert!(!dropped(&content).iter().any(|&(fill, _)| fill == 1), "{:?}", dropped(&content));

    // 4: a later table at every poll, each carried.
    let mut version = three;
    for (fill, moved) in [(4, 1), (5, 3)] {
        let next = publish(&content, fill, version);
        let mut input = TickInput::default();
        poll_in(&mut driver, &mut input, next);
        assert!(gone(&content, moved), "the poll of fill {fill} moves the table of {moved}");
        world = input.assets.remove(&A).expect("the entry");
        version = next;
    }
    driver.poll(&mut TickInput::default()).unwrap();
    assert!(gone(&content, 4), "the poll after the last step moves the table of fill 4");

    let mut fills: Vec<u8> = dropped(&content).iter().map(|&(fill, _)| fill).collect();
    fills.sort_unstable();
    assert_eq!(fills, [1, 2, 3, 4], "each table dropped once; the world's, of fill 5, kept");
    for (fill, thread) in dropped(&content) {
        assert_ne!(thread, ours, "fill {fill} dropped on the polling thread");
        let background = thread.as_deref().is_some_and(|name| name.starts_with(BACKGROUND));
        assert!(background, "fill {fill} dropped on {thread:?}");
    }
    assert_eq!(world.table().get(shared()), Some(version));
}

/// *Threads*: the last reference to an unloaded region's baseline is dropped in the task
/// that releases, never on the thread that polls. A caller's region, which the driver holds
/// no name for, is unloaded; once its diff has ended, the one `Background` worker is kept
/// busy and a poll runs. The baseline is still alive when the poll returns, and gone once
/// the worker is let go.
#[test]
fn an_unloaded_callers_baseline_is_not_dropped_on_the_polling_thread() {
    let content = content(&[A]);
    let workers =
        Workers { frame_workers: Some(2), background_workers: Some(1), ..Workers::default() };
    let executor = start_executor(workers).unwrap();
    let mut driver = driver(&executor, &content, StreamBudget::UNBOUNDED, None, StreamPace::Free);
    let baseline = Arc::new(Baseline::from_rows(AssetSet::new(), [], []).unwrap());
    let weak = Arc::downgrade(&baseline);
    let export = export_of(B, &baseline);
    driver.accepted(B, baseline);
    assert_eq!(weak.strong_count(), 1, "the driver's reference alone");
    driver.unloaded(export);
    // The diff's task holds a reference until it ends.
    eventually(|| weak.strong_count() == 1);
    let (started, busy) = std::sync::mpsc::channel::<()>();
    let (go, wait_for_go) = std::sync::mpsc::channel::<()>();
    let task = async move {
        started.send(()).unwrap();
        let _ = wait_for_go.recv();
    };
    executor.spawn(lactose_task::WorkerClass::Background, task).detach();
    busy.recv().unwrap();
    driver.poll(&mut TickInput::default()).unwrap();
    let alive = weak.strong_count();
    go.send(()).unwrap();
    assert_eq!(alive, 1, "the baseline was dropped on the polling thread");
    eventually(|| weak.strong_count() == 0);
}
