//! README, "Streaming", *Holds* and *A poll*: no name the store gives is lost, whatever the
//! driver stops wanting while a hold's task is in flight, and a generation that moves inside
//! a look is not missed.

use super::*;

/// *A task that may return a name is never dropped*: a `Cancel` while the region's first
/// hold waits inside the store's `hold` moves the task into a release, which takes the name
/// back once `hold` returns it.
#[test]
fn a_cancel_while_the_first_hold_is_gated_leaves_no_hold() {
    let content = content(&[A]);
    let executor = executor();
    let mut driver = driver(&executor, &content, StreamBudget::UNBOUNDED, None, StreamPace::Free);
    content.gate.hold_back();
    driver.request(A, near(1));
    let mut input = TickInput::default();
    wait_until(&mut driver, &mut input, || content.gate.held_back() == 1);
    driver.cancel(A);
    wait(&mut driver, &mut input, 5);
    assert_eq!(content.gate.releases(), 0, "the name is not back yet");

    content.gate.let_holds_in();
    let frame = settle(&mut driver, &mut input);
    assert!(frame.entered.is_empty() && input.loaded.is_empty());
    assert_eq!((content.gate.holds(), content.gate.releases()), (1, 1), "taken back, once");
    assert_eq!(content.cooked.store.stats().holds, 0);
}

/// *A hold task's body is the one `hold` call*: while the release of an unloaded region's
/// holds waits inside the store's `release`, a region requested after it is held, its own
/// holds taken and its set pinned, and it enters; nothing the hold's task awaits is a
/// release. Only the releases of holds that name B's asset wait. A waiting release keeps
/// the `Background` worker it runs on, so the executor has two: on one, the hold could not
/// run whatever the driver did.
#[test]
fn a_region_requested_while_a_release_waits_in_the_store_is_held_and_enters() {
    let content = content(&[A, B]);
    let workers =
        Workers { frame_workers: Some(2), background_workers: Some(2), ..Workers::default() };
    let executor = start_executor(workers).unwrap();
    let mut driver = driver(&executor, &content, StreamBudget::UNBOUNDED, None, StreamPace::Free);
    driver.request(B, near(1));
    let mut input = TickInput::default();
    assert_eq!(settle(&mut driver, &mut input).entered, [B]);
    accept(&mut driver, &input);

    content.gate.hold_releases_back(asset_of(B));
    driver.unloaded(export_of(B, &content.baselines[&B]));
    let mut input = TickInput::default();
    wait_until(&mut driver, &mut input, || content.gate.releases_held_back() > 0);
    let holds = content.gate.holds();
    driver.request(A, near(1));
    let mut input = TickInput::default();
    for _ in 0..5_000 {
        if input.loaded.contains_key(&A) {
            break;
        }
        driver.poll(&mut input).unwrap();
        std::thread::sleep(Duration::from_millis(1));
    }
    let (entered, held, waiting) = (
        input.loaded.contains_key(&A),
        content.gate.holds() - holds,
        content.gate.releases_held_back(),
    );
    // Let go before any assertion, so a failure ends the test rather than its drop waiting.
    content.gate.let_releases_in();
    assert!(entered, "A entered while B's release waited");
    assert!(held >= 2, "A's baseline and its set held: {held}");
    assert!(waiting > 0, "B's release still waited in the store");
    accept(&mut driver, &input);
    settle(&mut driver, &mut TickInput::default());
    drop(driver);
    eventually(|| content.cooked.store.stats().holds == 0);
}

/// *A new hold before the release of the one it replaces*: an urgency that rises while the
/// region's set is loading takes the new hold first, so the store cancels nothing the older
/// hold alone wanted, and the region enters when its load ends.
#[test]
fn an_urgency_that_rises_while_a_load_waits_cancels_nothing() {
    let content = content(&[A]);
    let executor = executor();
    let mut driver = driver(&executor, &content, StreamBudget::UNBOUNDED, None, StreamPace::Free);
    let store = &content.cooked.store;
    let closed = content.loads.close();
    driver.request(A, near(5));
    let mut input = TickInput::default();
    wait_until(&mut driver, &mut input, || content.gate.naming(asset_of(A)) == 1);
    let (cancelled, holds) = (store.stats().cancelled, content.gate.holds());

    driver.urgency(A, near(1));
    wait_until(&mut driver, &mut input, || content.gate.holds() == holds + 1);
    wait(&mut driver, &mut input, 50);
    assert_eq!(store.stats().cancelled, cancelled, "the blob's load in flight is kept");
    assert!(input.loaded.is_empty(), "the load still waits");

    drop(closed);
    let frame = settle(&mut driver, &mut input);
    assert_eq!(frame.entered, [A]);
    assert_eq!(store.stats().cancelled, cancelled);
    assert_eq!(content.gate.naming(asset_of(A)), 1, "the older hold was released");
}

/// *The driver's end releases everything*: a driver dropped while its hold waits inside the
/// store's `hold` leaves the name to its detached release, which takes it back once `hold`
/// returns it.
#[test]
fn a_driver_dropped_while_a_hold_is_gated_leaves_no_hold() {
    let content = content(&[A]);
    let executor = executor();
    let mut driver = driver(&executor, &content, StreamBudget::UNBOUNDED, None, StreamPace::Free);
    content.gate.hold_back();
    driver.request(A, near(1));
    let mut input = TickInput::default();
    wait_until(&mut driver, &mut input, || content.gate.held_back() == 1);
    drop(driver);
    content.gate.let_holds_in();
    eventually(|| content.gate.releases() == 1);
    assert_eq!(content.gate.holds(), 1);
    // The gate counts a release as it enters, before the store's `release` has run, and
    // the detached release ends on its own worker.
    eventually(|| content.cooked.store.stats().holds == 0);
}

/// *A poll*, step 1: the generation is read once, before any look. The gate publishes the
/// region's asset inside `pinned`, just after that call has answered `Pending`: a driver that
/// read the generation after its look would take the moved generation for the one it looked
/// at and never look again. The region enters.
#[test]
fn a_generation_moved_inside_pinned_still_lets_the_region_enter() {
    let content = content(&[A]);
    let executor = executor();
    let mut driver =
        driver(&executor, &content, StreamBudget::UNBOUNDED, None, StreamPace::Lockstep);
    content.gate.close(asset_of(A));
    content.gate.publish_after_pending(asset_of(A));
    driver.request(A, near(1));
    let mut input = TickInput::default();
    let frame = settle(&mut driver, &mut input);
    assert_eq!(frame.entered, [A]);
    assert!(content.gate.state().publish_after_pending.is_none(), "it moved inside a look");
}
