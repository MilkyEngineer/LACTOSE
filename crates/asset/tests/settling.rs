//! Settling (`README.md`, "Settling, cancellation and shutdown"), and where a load runs:
//! the memory tag and the thread a loader sees, and the store's lock never held across
//! a loader's call.

#![forbid(unsafe_code)]

use crate::common;

use std::future::Future;
use std::pin::{Pin, pin};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::task::{Context, Poll, Wake, Waker};

use common::*;
use lactose_asset::Settled;
use lactose_asset_api::{
    AssetCatalog, AssetResidency, AssetSet, LoadPriority, PublishedAssets, Readiness,
};
use lactose_core::AllocTag;

const NOW: LoadPriority = LoadPriority(0);

fn poll(settled: Pin<&mut Settled>) -> Poll<()> {
    settled.poll(&mut Context::from_waker(Waker::noop()))
}

#[test]
fn settled_waits_for_the_loads_accepted_before_its_first_poll_and_no_others() {
    // The held call keeps one background worker; the other load's own steps need another.
    let env = Env::with_background_workers("settling_marks", 2);
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let (first, later) = (id("first"), id("later"));
    env.provide(&store, &[(first, gated(b"first", [])), (later, gated(b"later", []))]);
    gate.hold(b"first");
    gate.hold(b"later");
    store.request_newest(first, NOW);

    let mut settled = pin!(store.settled());
    assert_eq!(poll(settled.as_mut()), Poll::Pending);
    store.request_newest(later, NOW);
    gate.wait_entered(b"first");
    assert_eq!(poll(settled.as_mut()), Poll::Pending, "the held load has not ended");
    gate.open(b"first");
    env.wait(settled);
    assert!(store.newest(first).ready().is_some());
    assert_eq!(store.newest(later).map(|_| ()), Readiness::Pending, "still held");
    gate.open(b"later");
    env.settle(&store);
    assert!(store.newest(later).ready().is_some());
    env.shutdown();
}

#[test]
fn settled_covers_the_dependencies_and_the_loads_a_mount_accepted() {
    let env = Env::new("settling_cover");
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let (dependant, dependency) = (id("dependant"), id("dependency"));
    env.provide(
        &store,
        &[(dependant, text(b"dependant", [dependency])), (dependency, gated(b"one", []))],
    );
    gate.hold(b"one");
    store.request_newest(dependant, NOW);
    let mut settled = pin!(store.settled());
    assert_eq!(poll(settled.as_mut()), Poll::Pending);
    gate.wait_entered(b"one");
    assert_eq!(poll(settled.as_mut()), Poll::Pending);
    gate.open(b"one");
    env.wait(settled);
    assert!(store.newest(dependant).ready().is_some());

    // A mount's loads are accepted when it resolves: a `Settled` polled after waits.
    gate.hold(b"two");
    env.provide(&store, &[(dependency, gated(b"two", []))]);
    let mut settled = pin!(store.settled());
    assert_eq!(poll(settled.as_mut()), Poll::Pending);
    gate.wait_entered(b"two");
    assert_eq!(poll(settled.as_mut()), Poll::Pending);
    gate.open(b"two");
    env.wait(settled);
    let reloaded = store.newest(dependency).ready().unwrap();
    assert_eq!(reloaded.downcast::<Gated>().unwrap().0, b"two");
    env.shutdown();
}

#[test]
fn settled_resolves_after_an_executor_shutdown() {
    let env = Env::new("settling_shutdown");
    let (loaders, _) = test_loaders();
    let store = env.store(loaders);
    let x = id("x");
    env.provide(&store, &[(x, text(b"x", []))]);
    env.executor.clone().shutdown();
    store.request_newest(x, NOW);
    let mut settled = pin!(store.settled());
    assert_eq!(poll(settled.as_mut()), Poll::Ready(()));
    env.io.clone().shutdown();
}

#[test]
fn a_loader_runs_under_the_asset_tag_on_a_background_worker() {
    let env = Env::new("settling_tags");
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let x = id("x");
    env.provide(&store, &[(x, gated(b"tagged", []))]);
    {
        let _scope = AllocTag::Render.scope();
        store.request_newest(x, NOW);
    }
    env.settle(&store);
    let (tag, thread) = gate.seen(b"tagged").expect("the loader ran");
    assert_eq!(tag, AllocTag::Asset);
    let thread = thread.expect("a named worker");
    assert!(thread.starts_with("whisk-background"), "{thread}");
    env.shutdown();
}

#[test]
fn lookups_return_while_a_loader_is_held() {
    let env = Env::new("settling_lock");
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let (held, other) = (id("held"), id("other"));
    env.provide(&store, &[(held, gated(b"held", [])), (other, text(b"other", []))]);
    store.request_newest(other, NOW);
    env.settle(&store);
    gate.hold(b"held");
    store.request_newest(held, NOW);
    gate.wait_entered(b"held");

    let (answered, answers) = mpsc::channel();
    let (returned, returns) = mpsc::channel();
    let reader = store.clone();
    std::thread::spawn(move || {
        let mut set = AssetSet::new();
        set.insert(other);
        let newest = reader.newest(held).map(|_| ());
        let resolved = reader.resolve(&set).map(|table| table.len());
        let _ = reader.generation();
        reader.request_newest(held, NOW);
        returned.send(()).unwrap();
        answered.send((newest, resolved)).unwrap();
    });
    returns_or_exit(&returns, "a lookup while a loader's call is held");
    let (newest, resolved) = answers.recv().unwrap();
    assert_eq!(newest, Readiness::Pending);
    assert_eq!(resolved, Readiness::Ready(1));
    gate.open(b"held");
    env.settle(&store);
    env.shutdown();
}

/// A waker that counts its wakes.
#[derive(Default)]
struct Counting(AtomicU64);

impl Wake for Counting {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// A `Settled` first polled while `asset`'s held load is in flight is woken by the step
/// that ends it. The executor's shutdown joins the worker that ran the step, which wakes
/// before its poll returns, so the count is read after any wake: no wait bounds it.
fn woken_when(name: &str, bytes: &'static [u8]) -> (u64, bool) {
    let env = Env::new(name);
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let x = id("x");
    env.provide(&store, &[(x, gated(bytes, []))]);
    gate.hold(bytes);
    store.request_newest(x, NOW);
    let counting = Arc::new(Counting::default());
    let waker = Waker::from(Arc::clone(&counting));
    let mut settled = pin!(store.settled());
    assert_eq!(settled.as_mut().poll(&mut Context::from_waker(&waker)), Poll::Pending);
    gate.wait_entered(bytes);
    gate.open(bytes);
    eventually("the load ended", || store.newest(x).map(|_| ()) != Readiness::Pending);
    env.executor.clone().shutdown();
    let published = store.newest(x).ready().is_some();
    let woken = counting.0.load(Ordering::SeqCst);
    assert_eq!(poll(settled.as_mut()), Poll::Ready(()));
    env.io.clone().shutdown();
    (woken, published)
}

#[test]
fn a_wait_is_woken_by_the_publish_that_ends_it() {
    assert_eq!(woken_when("settling_woken_publish", b"published"), (1, true));
}

#[test]
fn a_wait_is_woken_by_the_failure_that_ends_it() {
    assert_eq!(woken_when("settling_woken_failure", b"refuse"), (1, false));
}

/// A load cancelled inside its loader's call has left the window and every answer, but
/// `settled()` waits for its task: the call returns and its result is dropped, and only
/// then does the wait end (`README.md`, "Settling").
#[test]
fn settled_waits_for_the_task_of_a_load_cancelled_inside_its_call() {
    let env = Env::with_background_workers("settling_cancelled", 2);
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let x = id("cancelled in its call");
    env.provide(&store, &[(x, gated(b"cancelled", []))]);
    gate.hold(b"cancelled");
    let held = store.hold(&set_of([x]), NOW);
    gate.wait_entered(b"cancelled");
    store.release(held).unwrap();
    let now = stats(&store);
    assert_eq!((now.cancelled, now.in_flight_bytes), (1, 0), "cancelled, out of the window");
    assert_eq!((now.started, now.left_running), (1, 1), "and its task still runs");

    let mut settled = pin!(store.settled());
    for _ in 0..3 {
        assert_eq!(poll(settled.as_mut()), Poll::Pending, "the cancelled call is still held");
        std::thread::yield_now();
    }
    assert!(gate.returned().is_empty());
    gate.open(b"cancelled");
    env.wait(settled);
    assert_eq!(gate.returned(), [b"cancelled".to_vec()], "settled after the call returned");
    assert_eq!(store.newest(x).map(|_| ()), Readiness::Pending, "published nothing");
    let now = stats(&store);
    assert_eq!((now.resident_bytes, now.left_running, now.left_running_peak), (0, 0, 1));
    env.shutdown();
}

/// The tasks of cancelled loads are counted each from its load's end to its own
/// (`README.md`, "Settling"): with the one worker held in the first load's call, each round
/// that holds two other assets and lets them go leaves two behind it, a version's later run
/// beside its earlier ones, and all are gone once the worker has cleared them.
#[test]
fn the_tasks_of_cancelled_loads_are_counted_until_they_end() {
    const ROUNDS: u64 = 4;
    let env = Env::with_background_workers("settling_left_running", 1);
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let assets = [id("left a"), id("left b"), id("left c")];
    let cooked = |n: usize| gated(&[b'a' + n as u8; 5], []);
    env.provide(&store, &[0, 1, 2].map(|n| (assets[n], cooked(n))));
    gate.hold(b"aaaaa");
    let kept = store.hold(&set_of([assets[0]]), NOW);
    gate.wait_entered(b"aaaaa");
    for round in 1..=ROUNDS {
        let held = store.hold(&set_of([assets[1], assets[2]]), NOW);
        assert_eq!(stats(&store).left_running, 2 * (round - 1), "a wanted load's is not one");
        store.release(held).unwrap();
        let now = stats(&store);
        assert_eq!((now.left_running, now.started), (2 * round, 1 + 2 * round));
    }
    gate.open(b"aaaaa");
    env.settle(&store);
    let now = stats(&store);
    assert_eq!((now.left_running, now.left_running_peak), (0, 2 * ROUNDS));
    assert_eq!((now.cancelled, now.started), (2 * ROUNDS, 1 + 2 * ROUNDS));
    assert!(store.pinned(kept).unwrap().ready().is_some(), "the wanted load was not one of them");
    assert_eq!(gate.entered(), [b"aaaaa".to_vec()], "and no cancelled one called its loader");
    store.release(kept).unwrap();

    // The peak stands when the count rises again to less.
    gate.hold(b"aaaaa");
    let again = store.hold(&set_of([assets[0]]), NOW);
    eventually("the call began", || gate.entered().len() == 2);
    store.release(again).unwrap();
    let now = stats(&store);
    assert_eq!((now.left_running, now.left_running_peak), (1, 2 * ROUNDS));
    gate.open(b"aaaaa");
    env.settle(&store);
    env.shutdown();
}

/// The run comparison of a load's end ("Settling, cancellation and shutdown"): the result of
/// a cancelled run that arrives while a later run of the same version is in flight is
/// dropped, and the later run reads and calls its loader. The one worker is held in the
/// first run's loader's call while the version is cancelled and accepted again, so the
/// second run has started, in the window, and waits for the worker when the first ends.
#[test]
fn a_stale_runs_result_is_dropped_while_a_later_run_of_its_version_is_in_flight() {
    let env = Env::with_background_workers("settling_stale_run", 1);
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let (x, y) = (id("stale x"), id("stale y"));
    env.provide(&store, &[(x, gated(b"xxxxx", [])), (y, gated(b"yyyyy", []))]);
    window(&store, 5);
    gate.hold(b"xxxxx");
    let first = store.hold(&set_of([x]), NOW);
    gate.wait_entered(b"xxxxx");
    store.release(first).unwrap();
    let second = store.hold(&set_of([x]), NOW);
    // Y waits for the window the second run of X holds.
    let other = store.hold(&set_of([y]), NOW);
    let now = stats(&store);
    assert_eq!((now.cancelled, now.left_running), (1, 1), "the first run, beside the second");
    gate.open(b"xxxxx");
    env.settle(&store);
    assert_eq!(stats(&store).left_running, 0, "the first ended while the second was in flight");
    let order = [b"xxxxx".to_vec(), b"xxxxx".to_vec(), b"yyyyy".to_vec()];
    assert_eq!(gate.entered(), order, "the second run read and loaded before the window let Y in");
    assert!(store.pinned(second).unwrap().ready().is_some());
    for hold in [second, other] {
        store.release(hold).unwrap();
    }
    env.shutdown();
}

/// The second check of a load's run ("Settling, cancellation and shutdown"): a load
/// cancelled once its run has passed its version check calls no loader, though the store
/// is open. The run is held there by the store's load hook while the hold is released.
#[test]
fn a_load_cancelled_after_its_version_check_calls_no_loader() {
    let env = Env::new("settling_second_check");
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let x = id("checked, then cancelled");
    let cooked = gated(b"never loaded", []);
    let version = cooked.version();
    env.provide(&store, &[(x, cooked)]);
    let (arrived, at_hook) = mpsc::channel();
    let (go, resume) = mpsc::channel::<()>();
    let resume = Mutex::new(resume);
    store.pause_loads(Some(Arc::new(move |asset| {
        if asset == x {
            arrived.send(()).unwrap();
            let resume = resume.lock().unwrap();
            resume.recv_timeout(LIMIT).expect("the test lets the run go on");
        }
    })));
    let held = store.hold(&set_of([x]), NOW);
    at_hook.recv_timeout(LIMIT).expect("the run passed its version check");
    store.release(held).unwrap();
    assert_eq!(store.stats().cancelled, 1, "cancelled in the release's step");
    go.send(()).unwrap();
    env.settle(&store);
    store.pause_loads(None);
    assert!(gate.entered().is_empty(), "no loader's call begins for a cancelled load");
    assert!(matches!(store.get(x, version), Readiness::Pending), "and nothing is recorded");
    env.shutdown();
}

/// The cancellation that wakes ("Settling, cancellation and shutdown"): a wait whose last
/// load is cancelled before it started, so that no run of it ends to wake the wait, is
/// woken by the step that cancels it. One load holds the window; a load of a lower priority
/// is accepted, the wait first polled, and a load of a higher priority accepted after that
/// starts first once the window frees. Releasing the waiting load then ends the wait.
#[test]
fn a_wait_is_woken_by_the_cancellation_of_a_load_that_never_started() {
    let env = Env::new("settling_cancel_wakes");
    let (loaders, gate) = test_loaders();
    let store = env.store(loaders);
    let (z, y, w) = (id("wake z"), id("wake y"), id("wake w"));
    let cooked = [(z, gated(b"zzzzz", [])), (y, gated(b"yyyyy", [])), (w, gated(b"wwwww", []))];
    env.provide(&store, &cooked);
    window(&store, 5);
    gate.hold(b"zzzzz");
    gate.hold(b"wwwww");
    let first = store.hold(&set_of([z]), NOW);
    gate.wait_entered(b"zzzzz");
    let low = store.hold(&set_of([y]), LoadPriority(0));
    let mut settled = pin!(store.settled());
    let woken = Arc::new(Counting::default());
    let waker = Waker::from(Arc::clone(&woken));
    let mut cx = Context::from_waker(&waker);
    assert!(settled.as_mut().poll(&mut cx).is_pending(), "Z and Y are in flight");
    let high = store.hold(&set_of([w]), LoadPriority(10));
    gate.open(b"zzzzz");
    // W starts only once Z's end has freed the window, and that step woke the wait.
    gate.wait_entered(b"wwwww");
    assert!(settled.as_mut().poll(&mut cx).is_pending(), "Y waits behind W");
    let before = woken.0.load(Ordering::SeqCst);
    store.release(low).unwrap();
    assert!(woken.0.load(Ordering::SeqCst) > before, "the cancelling step woke the wait");
    assert_eq!(settled.as_mut().poll(&mut cx), Poll::Ready(()), "and it is over");
    assert!(!gate.entered().iter().any(|bytes| bytes == b"yyyyy"), "Y never started");
    gate.open(b"wwwww");
    env.settle(&store);
    for hold in [first, high] {
        store.release(hold).unwrap();
    }
    env.shutdown();
}
