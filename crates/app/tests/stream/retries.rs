//! README, "Streaming", *Budgets*: *When a refused request is tried again*, *A refused try's
//! part charge* and *What does not start it*. Every test is `Free`: under `Lockstep` the
//! store refuses nothing for memory. Region A's set names [`stray`] beside its own blob, so
//! A needs two blobs and its baseline, and never fits where one region beside the loaded
//! ones does. A try is counted as a `hold` of a region's baseline alone, its load's first.
//!
//! The tests from [`roomy`] on hold a region's releases apart: each keeps one `release` call
//! at the gate while the later ones of its try, or of its region, reach the store, and none
//! of them starts another request's try before the kept one is back.

use std::time::Instant;

use lactose_app::{Server, Start, WorldConfig, build_server};
use lactose_core::PlayerId;
use lactose_ecs::World;
use lactose_input::player_entity;
use lactose_sim::{RegionAtlas, RegionControl, RegionPolicy, SessionEvent};

use super::*;
use crate::headless::GAME;

const D: RegionId = RegionId(4);

/// Content of A to D, A's set naming [`stray`] too; a driver with C loaded; and what a
/// baseline of two assets charges, C's load having charged its baseline and two blobs, its
/// own and [`shared`]. A's baseline, of three, charges a little more, and less than twice
/// that.
fn with_c_loaded(executor: &Executor) -> (Content, Streamer, u64) {
    let content = content_naming(&[A, B, C, D], &[(A, stray())]);
    let store = &content.cooked.store;
    let before = store.stats().charged_bytes;
    let mut driver = driver(executor, &content, StreamBudget::UNBOUNDED, None, StreamPace::Free);
    driver.request(C, near(5));
    let mut input = TickInput::default();
    assert_eq!(settle(&mut driver, &mut input).entered, [C]);
    accept(&mut driver, &input);
    let baseline = store.stats().charged_bytes - before - 2 * BLOB_BYTES;
    assert!(baseline > 0 && baseline < BLOB_BYTES, "{baseline}");
    (content, driver, baseline)
}

/// The store's memory budget at `resident_bytes`.
fn budget(resident_bytes: u64) -> Budgets {
    Budgets { memory: MemoryBudget { resident_bytes }, ..Budgets::UNBOUNDED }
}

/// Polls into `input`, a millisecond apart, until `done`, keeping what the polls report.
fn polls_until(
    driver: &mut Streamer,
    input: &mut TickInput,
    done: impl Fn(&Streamer) -> bool,
) -> StreamFrame {
    let mut all = StreamFrame::default();
    for _ in 0..5_000 {
        if done(driver) {
            return all;
        }
        let mut frame = driver.poll(input).unwrap();
        all.entered.append(&mut frame.entered);
        all.refusals.append(&mut frame.refusals);
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("what the test waited for did not come");
}

/// A hundred polls, over which no `hold` is called and nothing enters or is reported.
fn a_hundred_polls_hold_nothing(content: &Content, driver: &mut Streamer) {
    let holds = content.gate.holds();
    let mut input = TickInput::default();
    wait(driver, &mut input, 100);
    assert_eq!(content.gate.holds(), holds, "no try started");
    assert!(input.loaded.is_empty());
}

/// Where in the gate's log each try of `region`'s load started.
fn tries_at(content: &Content, region: RegionId) -> Vec<usize> {
    let first = AssetSet::from_iter([baseline_of(content, region)]);
    let log = content.gate.log();
    (0..log.len()).filter(|&i| log[i].0 && log[i].1 == first).collect()
}

/// Where in the gate's log each release of a hold naming `region`'s baseline was.
fn releases_at(content: &Content, region: RegionId) -> Vec<usize> {
    let baseline = baseline_of(content, region);
    let log = content.gate.log();
    (0..log.len()).filter(|&i| !log[i].0 && log[i].1.contains(baseline)).collect()
}

/// Where in the gate's log each release of a hold naming `asset` was.
fn releases_naming(content: &Content, asset: AssetId) -> Vec<usize> {
    let log = content.gate.log();
    (0..log.len()).filter(|&i| !log[i].0 && log[i].1.contains(asset)).collect()
}

fn refused_store(driver: &Streamer) -> u64 {
    driver.stats().refused_store
}

/// R1's start: under a budget that holds C and one region beside it, and less than a second
/// baseline beside A's charge, A's try is refused at its own set with its baseline and one
/// blob charged, and B's, made while A's blob is in flight, at its first hold. Returns with B's refusal reported and A's blob's load let
/// end; A's has not been reported yet.
fn a_and_b_refused_overlapping(content: &Content, driver: &mut Streamer, baseline: u64) {
    let store = &content.cooked.store;
    let room = 2 * baseline + BLOB_BYTES - 1;
    store.set_budgets(budget(store.stats().charged_bytes + room));
    let closed = content.loads.close();
    driver.request(A, near(1));
    let mut input = TickInput::default();
    wait_until(driver, &mut input, || content.gate.naming(stray()) == 1);
    driver.request(B, near(2));
    let frame = polls_until(driver, &mut input, |driver| refused_store(driver) == 1);
    let [StreamRefusal::Store { region: B, failure }] = frame.refusals[..] else {
        panic!("{:?}", frame.refusals);
    };
    assert_eq!(failure.id, baseline_of(content, B), "refused at its first hold");
    assert_eq!(failure.kind, ErrorKind::ResourceExhausted);
    assert_eq!(tries_at(content, A).len(), 1, "A's try is in flight");
    drop(closed);
}

/// R1: two regions the store refuses in tries that overlap are each tried once more, one
/// after the other, in *Order*, since one poll left both owed: A first, refused again and
/// not reported again, and B only after A's release is taken back. B fits once A's part
/// charge is given back, and enters on that try. Then neither is tried again.
#[test]
fn two_regions_refused_in_overlapping_tries_are_each_tried_once_more_in_order() {
    let executor = executor();
    let (content, mut driver, baseline) = with_c_loaded(&executor);
    a_and_b_refused_overlapping(&content, &mut driver, baseline);

    let mut input = TickInput::default();
    let frame = settle(&mut driver, &mut input);
    assert_eq!(frame.entered, [B], "B entered on its owed try");
    let [StreamRefusal::Store { region: A, .. }] = frame.refusals[..] else {
        panic!("A's first refusal alone: {:?}", frame.refusals);
    };
    assert_eq!(refused_store(&driver), 2, "A's second refusal is not reported again");
    let failures = &input.failures;
    assert!(!failures.is_empty(), "A's refusal enters");
    let once = failures.iter().enumerate().all(|(at, failure)| !failures[..at].contains(failure));
    assert!(once, "a failure of a region's try enters once, not at each try: {failures:?}");
    let (a, b) = (tries_at(&content, A), tries_at(&content, B));
    assert_eq!((a.len(), b.len()), (2, 2), "each tried once more");
    assert!(a[1] < b[1], "in Order: A's owed try first");
    let a_released = releases_at(&content, A);
    assert!(a_released.iter().any(|&at| at > a[1] && at < b[1]), "B after A's release");
    accept(&mut driver, &input);
    a_hundred_polls_hold_nothing(&content, &mut driver);
}

/// C2: of two regions owed together, the first in *Order*, A, is refused again at its owed
/// try, which a refused wider hold of C overlapped, so A is owed again. It comes to be owed
/// at a later poll than B, so its next try starts only after B's, and B enters.
#[test]
fn a_request_owed_again_starts_behind_one_owed_before_it() {
    let executor = executor();
    let (content, mut driver, baseline) = with_c_loaded(&executor);
    a_and_b_refused_overlapping(&content, &mut driver, baseline);

    // A's first try ends; its owed try's blob is kept in flight.
    let mut input = TickInput::default();
    polls_until(&mut driver, &mut input, |driver| refused_store(driver) == 2);
    let closed = content.loads.close();
    let mut input = TickInput::default();
    wait_until(&mut driver, &mut input, || tries_at(&content, A).len() == 2);
    wait_until(&mut driver, &mut input, || content.gate.naming(stray()) == 1);
    assert_eq!(tries_at(&content, B).len(), 1, "B waits for A's owed try");

    // C widens by D's blob, which A's charge leaves no room for.
    let assets = AssetSet::from_iter([asset_of(D)]);
    driver.widen(ResidentAssets { tick: Tick(1), region: C, assets });
    wait_until(&mut driver, &mut input, || !releases_naming(&content, asset_of(D)).is_empty());
    let failed: Vec<_> = input.failures.iter().map(|failure| (failure.id, failure.kind)).collect();
    assert_eq!(failed, [(asset_of(D), ErrorKind::ResourceExhausted)], "a refused wider hold");
    drop(closed);

    let mut input = TickInput::default();
    let frame = settle(&mut driver, &mut input);
    assert_eq!(frame.entered, [B]);
    assert!(frame.refusals.is_empty(), "A's refusals are not reported again");
    let (a, b) = (tries_at(&content, A), tries_at(&content, B));
    assert_eq!((a.len(), b.len()), (3, 2));
    assert!(b[1] < a[2], "A's next try after B's");
    accept(&mut driver, &input);
    a_hundred_polls_hold_nothing(&content, &mut driver);
}

/// C5: a request whose try overlapped two refused tries is owed one try, started only
/// after the later of their two releases is taken back. B's and D's first holds are
/// refused by the store and kept `Pending` at the gate; A's try, made meanwhile, is
/// refused at once. The budget then has room for A, which the driver does not see. B's
/// try ends: A waits. D's ends: A is tried, and enters.
#[test]
fn a_try_that_overlapped_two_refused_tries_is_owed_one_after_the_later_release() {
    let executor = executor();
    let (content, mut driver, baseline) = with_c_loaded(&executor);
    let store = &content.cooked.store;
    let charged = store.stats().charged_bytes;
    store.set_budgets(budget(charged));
    content.gate.close(baseline_of(&content, B));
    content.gate.close(baseline_of(&content, D));
    driver.request(B, near(2));
    driver.request(D, near(3));
    let mut input = TickInput::default();
    wait_until(&mut driver, &mut input, || {
        content.gate.naming(baseline_of(&content, B)) == 1
            && content.gate.naming(baseline_of(&content, D)) == 1
    });

    driver.request(A, near(1));
    let frame = polls_until(&mut driver, &mut input, |_| !releases_at(&content, A).is_empty());
    let [StreamRefusal::Store { region: A, .. }] = frame.refusals[..] else {
        panic!("{:?}", frame.refusals);
    };
    // A fits now, its blob and [`stray`] beside its baseline.
    store.set_budgets(budget(charged + 2 * baseline + 2 * BLOB_BYTES));

    content.gate.open(baseline_of(&content, B));
    let frame = polls_until(&mut driver, &mut input, |_| !releases_at(&content, B).is_empty());
    let mut input = TickInput::default();
    wait(&mut driver, &mut input, 50);
    assert!(input.loaded.is_empty());
    assert_eq!(tries_at(&content, A).len(), 1, "A waits for D's release");
    let refused: Vec<RegionId> = frame.refusals.iter().map(region_of).collect();
    assert!(refused.iter().all(|&region| region == B), "{refused:?}");

    content.gate.open(baseline_of(&content, D));
    let mut input = TickInput::default();
    let frame = settle(&mut driver, &mut input);
    assert_eq!(frame.entered, [A]);
    let a = tries_at(&content, A);
    assert_eq!(a.len(), 2, "one owed try");
    assert!(releases_at(&content, D)[0] < a[1], "after the later release");
    accept(&mut driver, &input);
    a_hundred_polls_hold_nothing(&content, &mut driver);
}

/// N2's rules and the first of the hundred polls: a `Store` request whose driver lets
/// nothing go is not held again, its refused load's own release starting no try; an
/// unload, another region's cancelled load and a wider hold that failed for a missing
/// asset each start one try, which the store refuses as before and the driver does not
/// report again.
#[test]
fn each_release_that_counts_starts_one_try_and_nothing_else_does() {
    let executor = executor();
    let (content, mut driver, _) = with_c_loaded(&executor);
    let store = &content.cooked.store;
    driver.request(B, near(4));
    let mut input = TickInput::default();
    assert_eq!(settle(&mut driver, &mut input).entered, [B]);
    accept(&mut driver, &input);
    store.set_budgets(budget(store.stats().charged_bytes));

    driver.request(A, near(1));
    let mut input = TickInput::default();
    let frame = settle(&mut driver, &mut input);
    let [StreamRefusal::Store { region: A, .. }] = frame.refusals[..] else {
        panic!("{:?}", frame.refusals);
    };
    a_hundred_polls_hold_nothing(&content, &mut driver);
    assert_eq!(tries_at(&content, A).len(), 1, "its own release starts no try");

    let tried = |driver: &mut Streamer, tries: usize| {
        let mut input = TickInput::default();
        let frame = settle(driver, &mut input);
        assert!(frame.entered.is_empty() && frame.refusals.is_empty(), "{frame:?}");
        assert_eq!(tries_at(&content, A).len(), tries);
        a_hundred_polls_hold_nothing(&content, driver);
        assert_eq!(tries_at(&content, A).len(), tries, "one try");
        assert_eq!(refused_store(driver), 1, "refused as before, and not reported again");
    };

    driver.unloaded(export_of(B, &content.baselines[&B]));
    tried(&mut driver, 2);

    let closed = content.loads.close();
    driver.request(D, near(2));
    let mut input = TickInput::default();
    wait_until(&mut driver, &mut input, || content.gate.naming(asset_of(D)) == 1);
    driver.cancel(D);
    wait_until(&mut driver, &mut input, || tries_at(&content, A).len() == 3);
    drop(closed);
    tried(&mut driver, 3);

    let assets = AssetSet::from_iter([missing(C)]);
    driver.widen(ResidentAssets { tick: Tick(1), region: C, assets });
    tried(&mut driver, 4);
}

/// An executor whose `Background` workers are enough for every `release` call a test keeps
/// waiting, each on a worker of its own, and for the driver's other tasks beside them.
fn roomy() -> Executor {
    let workers =
        Workers { frame_workers: Some(2), background_workers: Some(8), ..Workers::default() };
    start_executor(workers).unwrap()
}

/// The set of a load's first hold of `region`.
fn first_set(content: &Content, region: RegionId) -> AssetSet {
    AssetSet::from_iter([baseline_of(content, region)])
}

/// Fifty polls over which `region`'s tries stay as many as they are, the driver not settled
/// and nothing entering: a release is still to come.
fn waits_for_a_release(content: &Content, driver: &mut Streamer, region: RegionId) {
    let tries = tries_at(content, region).len();
    let mut input = TickInput::default();
    for _ in 0..50 {
        driver.poll(&mut input).unwrap();
        std::thread::sleep(Duration::from_millis(1));
        assert!(!driver.settled(), "a release is in flight");
    }
    assert_eq!(tries_at(content, region).len(), tries, "tried before the last release was back");
    assert!(input.loaded.is_empty());
}

/// A region's load releases its first hold, of its baseline alone, by a task of its own once
/// its set's hold is taken. That release is a part of its refused try: B, which A's part
/// charge kept out, is not tried while it is outstanding, though the release of the holds
/// the try ended with is back, and enters on its one owed try once it is.
#[test]
fn a_refused_try_lasts_until_the_release_of_its_baselines_hold_is_back() {
    let executor = roomy();
    let (content, mut driver, baseline) = with_c_loaded(&executor);
    let kept = content.gate.hold_releases_back(Kept::Of(first_set(&content, A)));
    a_and_b_refused_overlapping(&content, &mut driver, baseline);
    let mut input = TickInput::default();
    polls_until(&mut driver, &mut input, |_| {
        !releases_naming(&content, asset_of(A)).is_empty()
            && content.gate.releases_held_back().len() == 1
    });
    assert_eq!(refused_store(&driver), 2);
    waits_for_a_release(&content, &mut driver, B);
    assert_eq!(tries_at(&content, A).len(), 1);

    drop(kept);
    let mut input = TickInput::default();
    assert_eq!(settle(&mut driver, &mut input).entered, [B]);
    assert_eq!((tries_at(&content, A).len(), tries_at(&content, B).len()), (2, 2));
    accept(&mut driver, &input);
    a_hundred_polls_hold_nothing(&content, &mut driver);
}

/// The same of a hold of A's baseline taken at a risen priority, whose task is in flight
/// when A's set's hold is taken: it goes to a release of its own, a part of the try too.
#[test]
fn a_refused_try_lasts_until_the_release_of_a_raised_hold_is_back() {
    let executor = roomy();
    let (content, mut driver, baseline) = with_c_loaded(&executor);
    let store = &content.cooked.store;
    store.set_budgets(budget(store.stats().charged_bytes + 2 * baseline + BLOB_BYTES - 1));
    let kept = content.gate.hold_releases_back(Kept::Of(first_set(&content, A)));
    let closed = content.loads.close();
    content.gate.close(baseline_of(&content, A));
    driver.request(A, near(9));
    let mut input = TickInput::default();
    wait_until(&mut driver, &mut input, || content.gate.naming(baseline_of(&content, A)) == 1);
    let holds = content.gate.hold_back();
    driver.urgency(A, near(1));
    wait_until(&mut driver, &mut input, || content.gate.held_back() == 1);
    content.gate.open(baseline_of(&content, A));
    wait_until(&mut driver, &mut input, || content.gate.held_back() == 2);
    drop(holds);
    // Both holds of the baseline alone are released, the first one's reaching the store.
    wait_until(&mut driver, &mut input, || content.gate.releases_held_back().len() == 2);
    let [first, raised] = content.gate.releases_held_back()[..] else { unreachable!() };
    content.gate.let_by(first);

    driver.request(B, near(2));
    let refused = polls_until(&mut driver, &mut input, |driver| refused_store(driver) == 1);
    assert_eq!(refused.refusals.iter().map(region_of).collect::<Vec<_>>(), [B]);
    drop(closed);
    polls_until(&mut driver, &mut input, |_| !releases_naming(&content, asset_of(A)).is_empty());
    assert_eq!(content.gate.releases_held_back(), [raised]);
    waits_for_a_release(&content, &mut driver, B);

    drop(kept);
    let mut input = TickInput::default();
    assert_eq!(settle(&mut driver, &mut input).entered, [B]);
    accept(&mut driver, &input);
    a_hundred_polls_hold_nothing(&content, &mut driver);
}

/// The same of a widening: C's wider hold gives its place to a wider one still, which the
/// store refuses, and the release of the first is a part of the refused try. B, which the
/// first one's charge kept out, waits for it.
#[test]
fn a_refused_widening_lasts_until_the_release_of_the_hold_it_replaced_is_back() {
    let executor = roomy();
    let (content, mut driver, baseline) = with_c_loaded(&executor);
    let store = &content.cooked.store;
    // Room for B, or for D's blob, and not for both, nor for D's blob and [`stray`].
    store.set_budgets(budget(store.stats().charged_bytes + baseline + BLOB_BYTES));
    let mut wider = AssetSet::from_iter([asset_of(C), shared(), baseline_of(&content, C)]);
    wider.insert(asset_of(D));
    let kept = content.gate.hold_releases_back(Kept::Of(wider.clone()));
    let closed = content.loads.close();
    driver.widen(ResidentAssets { tick: Tick(1), region: C, assets: wider });
    let mut input = TickInput::default();
    wait_until(&mut driver, &mut input, || content.gate.naming(asset_of(D)) == 1);
    driver.request(B, near(2));
    polls_until(&mut driver, &mut input, |driver| refused_store(driver) == 1);

    let more = AssetSet::from_iter([stray()]);
    driver.widen(ResidentAssets { tick: Tick(2), region: C, assets: more });
    wait_until(&mut driver, &mut input, || content.gate.releases_held_back().len() == 1);
    drop(closed);
    wait_until(&mut driver, &mut input, || !releases_naming(&content, stray()).is_empty());
    waits_for_a_release(&content, &mut driver, B);

    drop(kept);
    let mut input = TickInput::default();
    assert_eq!(settle(&mut driver, &mut input).entered, [B]);
    accept(&mut driver, &input);
    a_hundred_polls_hold_nothing(&content, &mut driver);
}

/// A cancelled load counts as let go once the last of its releases is back, its baseline's
/// hold's among them: B, refused beside it, is tried then and enters, and not before.
#[test]
fn a_cancelled_load_counts_once_the_release_of_its_baselines_hold_is_back() {
    let executor = roomy();
    let (content, mut driver, baseline) = with_c_loaded(&executor);
    let store = &content.cooked.store;
    store.set_budgets(budget(store.stats().charged_bytes + baseline + BLOB_BYTES));
    let kept = content.gate.hold_releases_back(Kept::Of(first_set(&content, D)));
    let closed = content.loads.close();
    driver.request(D, near(1));
    let mut input = TickInput::default();
    wait_until(&mut driver, &mut input, || content.gate.releases_held_back().len() == 1);
    driver.request(B, near(2));
    polls_until(&mut driver, &mut input, |driver| refused_store(driver) == 1);

    driver.cancel(D);
    drop(closed);
    wait_until(&mut driver, &mut input, || !releases_naming(&content, asset_of(D)).is_empty());
    waits_for_a_release(&content, &mut driver, B);

    drop(kept);
    let mut input = TickInput::default();
    assert_eq!(settle(&mut driver, &mut input).entered, [B]);
    assert_eq!(tries_at(&content, B).len(), 2, "one try more");
    accept(&mut driver, &input);
    a_hundred_polls_hold_nothing(&content, &mut driver);
}

/// A release that counts, taken back while a refused load is in flight and before the driver
/// has looked at the refusal, starts that request's next try as a later one would: B's first
/// hold is refused by the store and kept `Pending` at the gate while C is unloaded.
#[test]
fn a_release_taken_back_before_a_refusal_is_looked_at_counts() {
    let executor = executor();
    let (content, mut driver, _) = with_c_loaded(&executor);
    let store = &content.cooked.store;
    store.set_budgets(budget(store.stats().charged_bytes));
    content.gate.close(baseline_of(&content, B));
    driver.request(B, near(1));
    let mut input = TickInput::default();
    wait_until(&mut driver, &mut input, || content.gate.naming(baseline_of(&content, B)) == 1);
    driver.unloaded(export_of(C, &content.baselines[&C]));
    wait_until(&mut driver, &mut input, || !releases_naming(&content, asset_of(C)).is_empty());
    // The driver settles but for B's load once the release is taken back.
    wait(&mut driver, &mut input, 50);
    assert_eq!(tries_at(&content, B).len(), 1);

    content.gate.open(baseline_of(&content, B));
    let mut input = TickInput::default();
    let frame = settle(&mut driver, &mut input);
    assert_eq!(frame.entered, [B]);
    let [StreamRefusal::Store { region: B, .. }] = frame.refusals[..] else {
        panic!("{:?}", frame.refusals);
    };
    assert_eq!(tries_at(&content, B).len(), 2, "one try more");
    accept(&mut driver, &input);
    a_hundred_polls_hold_nothing(&content, &mut driver);
}

/// A widening ends with the loaded region a caller's bundle replaces: a try that overlapped
/// it waits for no release that will not come.
#[test]
fn a_widening_of_a_region_a_bundle_replaces_is_over() {
    let executor = executor();
    let (content, mut driver, baseline) = with_c_loaded(&executor);
    driver.request(D, near(1));
    let mut input = TickInput::default();
    assert_eq!(settle(&mut driver, &mut input).entered, [D]);
    accept(&mut driver, &input);

    let closed = content.loads.close();
    let assets = AssetSet::from_iter([stray()]);
    driver.widen(ResidentAssets { tick: Tick(1), region: D, assets });
    let mut input = TickInput::default();
    wait_until(&mut driver, &mut input, || content.gate.naming(stray()) == 1);
    driver.accepted(D, Arc::clone(&content.baselines[&D]));
    drop(closed);
    settle(&mut driver, &mut input);
    assert_eq!(content.gate.naming(baseline_of(&content, D)), 0, "D holds nothing");

    a_and_b_refused_overlapping(&content, &mut driver, baseline);
    let mut input = TickInput::default();
    assert_eq!(settle(&mut driver, &mut input).entered, [B]);
}

/// Lets the releases kept at the gate in, and polls into `input` until the driver has taken
/// one of them back: each is made to last longer than any before it, and the driver counts
/// the longest where it takes a release back.
fn let_in_and_take_back(
    content: &Content,
    driver: &mut Streamer,
    input: &mut TickInput,
    kept: ReleasesBack<'_>,
) {
    wait_until(driver, input, || !content.gate.releases_held_back().is_empty());
    let (since, longest) = (Instant::now(), driver.stats().release_longest);
    while since.elapsed() <= longest {
        std::thread::sleep(Duration::from_millis(1));
    }
    drop(kept);
    polls_until(driver, input, |driver| driver.stats().release_longest > longest);
}

/// C loaded, held with [`stray`] for a resident that is gone, then unloaded with one that
/// names [`spare`] and asked for again, in a store with room for C and one of the two: C fits,
/// and not beside what its own last holds charge.
fn c_asked_for_again(content: &Content, driver: &mut Streamer) {
    let assets = AssetSet::from_iter([stray()]);
    driver.widen(ResidentAssets { tick: Tick(1), region: C, assets });
    settle(driver, &mut TickInput::default());
    let store = &content.cooked.store;
    store.set_budgets(budget(store.stats().charged_bytes));
    driver.unloaded(export_naming(C, &content.baselines[&C], Some(spare())));
    driver.request(C, near(1));
}

/// The release of a region's last holds counts for the next request of that region as for any
/// other: C, refused while its unload's release is out, enters on one try more once it is back.
#[test]
fn a_regions_own_unload_starts_its_refused_request_again() {
    let executor = roomy();
    let (content, mut driver, _) = with_c_loaded(&executor);
    let before = tries_at(&content, C).len();
    let kept = content.gate.hold_releases_back(Kept::Naming(stray()));
    c_asked_for_again(&content, &mut driver);
    let mut input = TickInput::default();
    let frame = polls_until(&mut driver, &mut input, |driver| refused_store(driver) == 1);
    assert_eq!(frame.refusals.iter().map(region_of).collect::<Vec<_>>(), [C]);
    assert_eq!(content.gate.releases_held_back().len(), 1, "its unload's");
    waits_for_a_release(&content, &mut driver, C);

    drop(kept);
    let mut input = TickInput::default();
    assert_eq!(settle(&mut driver, &mut input).entered, [C]);
    assert_eq!(tries_at(&content, C).len(), before + 2, "one try more");
    accept(&mut driver, &input);
    a_hundred_polls_hold_nothing(&content, &mut driver);
}

/// The same where the release is back before the driver has looked at the refusal: C's set's
/// hold is refused by the store and kept `Pending` at the gate meanwhile.
#[test]
fn a_regions_own_unload_taken_back_before_its_refusal_is_looked_at_counts() {
    let executor = roomy();
    let (content, mut driver, _) = with_c_loaded(&executor);
    let before = tries_at(&content, C).len();
    let refused = content.cooked.store.stats().refused_resident;
    content.gate.close(spare());
    let kept = content.gate.hold_releases_back(Kept::Naming(stray()));
    c_asked_for_again(&content, &mut driver);
    let mut input = TickInput::default();
    wait_until(&mut driver, &mut input, || {
        content.cooked.store.stats().refused_resident == refused + 1
    });
    let_in_and_take_back(&content, &mut driver, &mut input, kept);
    assert_eq!(tries_at(&content, C).len(), before + 1);
    assert_eq!(refused_store(&driver), 0, "not looked at yet");

    content.gate.open(spare());
    let mut input = TickInput::default();
    let frame = settle(&mut driver, &mut input);
    assert_eq!(frame.entered, [C]);
    assert_eq!(frame.refusals.iter().map(region_of).collect::<Vec<_>>(), [C]);
    assert_eq!(tries_at(&content, C).len(), before + 2, "one try more");
    accept(&mut driver, &input);
    a_hundred_polls_hold_nothing(&content, &mut driver);
}

/// A release that counts, taken back while a load is in flight and before the hold the store
/// then refuses was asked for, had freed what it freed already, and starts nothing.
#[test]
fn a_release_taken_back_before_the_refused_hold_was_asked_for_starts_nothing() {
    let executor = roomy();
    let (content, mut driver, _) = with_c_loaded(&executor);
    driver.request(D, near(1));
    let mut input = TickInput::default();
    assert_eq!(settle(&mut driver, &mut input).entered, [D]);
    accept(&mut driver, &input);

    content.gate.close(baseline_of(&content, B));
    driver.request(B, near(1));
    let mut input = TickInput::default();
    wait_until(&mut driver, &mut input, || content.gate.naming(baseline_of(&content, B)) == 1);
    let kept = content.gate.hold_releases_back(Kept::Naming(asset_of(D)));
    driver.unloaded(export_of(D, &content.baselines[&D]));
    let_in_and_take_back(&content, &mut driver, &mut input, kept);

    let store = &content.cooked.store;
    store.set_budgets(budget(store.stats().charged_bytes));
    content.gate.open(baseline_of(&content, B));
    let frame = settle(&mut driver, &mut input);
    assert_eq!(frame.refusals.iter().map(region_of).collect::<Vec<_>>(), [B], "at its set");
    a_hundred_polls_hold_nothing(&content, &mut driver);
    assert_eq!(tries_at(&content, B).len(), 1, "no try more");
}

/// One taken back in the poll that starts the refused hold's task counts, since nothing says
/// which came first: C's release has ended, and no poll has seen it, when B is asked for.
#[test]
fn a_release_taken_back_in_the_poll_that_asks_for_the_refused_hold_counts() {
    let executor = roomy();
    let (content, mut driver, _) = with_c_loaded(&executor);
    let store = &content.cooked.store;
    let counts = Arc::strong_count(store);
    let kept = content.gate.hold_releases_back(Kept::Naming(asset_of(C)));
    driver.unloaded(export_of(C, &content.baselines[&C]));
    let mut input = TickInput::default();
    wait_until(&mut driver, &mut input, || !content.gate.releases_held_back().is_empty());
    drop(kept);
    // The release's task drops its store last.
    eventually(|| Arc::strong_count(store) == counts);
    std::thread::sleep(Duration::from_millis(5));

    store.set_budgets(budget(0));
    driver.request(B, near(1));
    let mut input = TickInput::default();
    settle(&mut driver, &mut input);
    assert_eq!(tries_at(&content, B).len(), 2, "one try more");
    a_hundred_polls_hold_nothing(&content, &mut driver);
}

/// A raised hold that the set's takes the place of gives back nothing the load does not still
/// hold: D, refused before A was asked for, is not tried when A's raised hold is released.
#[test]
fn the_release_of_a_raised_hold_starts_no_try() {
    let executor = roomy();
    let (content, mut driver, _) = with_c_loaded(&executor);
    let store = &content.cooked.store;
    store.set_budgets(budget(store.stats().charged_bytes));
    driver.request(D, near(9));
    let mut input = TickInput::default();
    let frame = settle(&mut driver, &mut input);
    assert_eq!(frame.refusals.iter().map(region_of).collect::<Vec<_>>(), [D]);
    // Room for both, which the driver does not see.
    store.set_budgets(Budgets::UNBOUNDED);

    content.gate.close(baseline_of(&content, A));
    driver.request(A, near(9));
    let mut input = TickInput::default();
    wait_until(&mut driver, &mut input, || content.gate.naming(baseline_of(&content, A)) == 1);
    let holds = content.gate.hold_back();
    driver.urgency(A, near(1));
    wait_until(&mut driver, &mut input, || content.gate.held_back() == 1);
    content.gate.open(baseline_of(&content, A));
    wait_until(&mut driver, &mut input, || content.gate.held_back() == 2);
    drop(holds);
    let mut input = TickInput::default();
    assert_eq!(settle(&mut driver, &mut input).entered, [A]);
    assert_eq!(releases_at(&content, A).len(), 2, "its first hold's and the raised one's");
    assert_eq!(tries_at(&content, D).len(), 1, "no try");
}

/// A server and what its steps reported.
struct Steps<'a> {
    executor: &'a Executor,
    server: Option<Server>,
    refused: Vec<RegionId>,
}

impl Steps<'_> {
    fn world(&self) -> &World {
        self.server.as_ref().expect("a step gave it back").simulation().world()
    }

    fn world_mut(&mut self) -> &mut World {
        self.server.as_mut().expect("a step gave it back").simulation_mut().world_mut()
    }

    fn loaded(&self) -> Vec<RegionId> {
        let mut loaded: Vec<_> = self.world().regions().collect();
        loaded.sort_unstable();
        loaded
    }

    fn step(&mut self, input: TickInput) {
        let server = self.server.take().expect("a step gave it back");
        let stepped = self.executor.block_on(server.step(self.executor, input));
        let (server, output) = stepped.map_err(Box::new).expect("the step");
        self.refused.extend(output.refusals.iter().map(region_of));
        self.server = Some(server);
        std::thread::sleep(Duration::from_millis(1));
    }

    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        for _ in 0..5_000 {
            if done(self) {
                return;
            }
            self.step(TickInput::default());
        }
        panic!("{what} did not come");
    }

    /// Moves the player's row to `region`.
    fn jump(&mut self, region: RegionId) {
        let world = self.world_mut();
        let player = player_entity(world, PlayerId(1)).expect("the player's row");
        world.move_to_region(player, region).unwrap();
    }

    /// Spawns a row in A that names `asset`.
    fn name_in_a(&mut self, asset: AssetId) -> StableKey {
        let world = self.world_mut();
        let key = StableKey::Net(world.allocate_net_id().unwrap());
        world.spawn(key, A, (mesh(asset),)).unwrap();
        key
    }
}

/// What `a_regions_own_unload_starts_its_refused_request_again` shows of the driver, by a
/// world's steps. A to D are a row. A resident of A names [`stray`] and goes, another names
/// [`spare`] with the store full, and the player jumps from C to D and back to B, so A goes
/// and is asked for again: it needs what [`stray`] charges, which its last holds keep.
#[test]
fn a_region_its_own_last_holds_kept_out_enters_in_a_worlds_steps() {
    let executor = roomy();
    let content = content(&[A, B, C, D]);
    let store = &content.cooked.store;
    // Room for what the four regions name and one blob more, as one hold of it all charges.
    let mut all = AssetSet::from_iter([shared(), stray()]);
    for region in [A, B, C, D] {
        all.extend([asset_of(region), baseline_of(&content, region)]);
    }
    let hold = content.store.hold(&all, LoadPriority(1));
    executor.block_on(content.store.settled());
    let full = store.stats().charged_bytes;
    content.store.release(hold).unwrap();
    store.set_budgets(budget(full));

    let atlas = RegionAtlas::from_layout(&content.cooked.layout).unwrap();
    let regions = RegionControl::Anchored { atlas, pinned: BTreeSet::new() };
    let policy = RegionPolicy { activation_radius: 0, streaming_radius: 1, release_radius: 2 };
    let config = WorldConfig { regions, policy, ..WorldConfig::headless() };
    let server = build_server(&executor, &GAME, config, Start::Fresh, content.cooked.clone());
    let mut steps =
        Steps { executor: &executor, server: Some(server.unwrap()), refused: Vec::new() };
    let mut join = TickInput::default();
    join.sessions.insert(PlayerId(1), SessionEvent::Join { region: B });
    steps.step(join);
    steps.until("the ring and the player", |steps| {
        steps.loaded() == [A, B, C] && player_entity(steps.world(), PlayerId(1)).is_some()
    });

    let gone = steps.name_in_a(stray());
    steps.until("the wider table", |steps| {
        let table = steps.world().region_assets(A);
        table.is_some_and(|table| table.table().get(stray()).is_some())
    });
    steps.world_mut().despawn(gone).unwrap();
    steps.jump(C);
    steps.until("D", |steps| steps.loaded() == [A, B, C, D]);
    assert_eq!(store.stats().charged_bytes, full);
    let refused = store.stats().refused_resident;
    steps.name_in_a(spare());
    steps.until("the wider hold's refusal", |_| store.stats().refused_resident == refused + 1);
    // Its release, which names [`stray`] too, is not one the gate is to keep.
    steps.until("its release", |_| !releases_naming(&content, spare()).is_empty());
    assert!(steps.refused.is_empty(), "{:?}", steps.refused);

    let kept = content.gate.hold_releases_back(Kept::Naming(stray()));
    steps.jump(D);
    steps.until("A's unload", |steps| steps.loaded() == [B, C, D]);
    steps.jump(B);
    steps.until("A's refusal", |steps| !steps.refused.is_empty());
    assert_eq!(steps.refused, [A]);
    assert_eq!(content.gate.releases_held_back().len(), 1, "its unload's");
    drop(kept);
    steps.until("A, which fits", |steps| steps.loaded().contains(&A));
}

/// The next of a seeded sequence below `below` (splitmix64).
fn next(seed: &mut u64, below: usize) -> usize {
    *seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *seed;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    usize::try_from((z ^ (z >> 31)) % below as u64).unwrap()
}

/// Whatever the order the store takes the releases in, B enters and A does not: every
/// `release` call waits at the gate, and a seeded script lets them in one at a time, any of
/// those that wait, while D's load comes and is cancelled and C's widening fails for a
/// missing asset.
#[test]
fn a_region_that_fits_enters_whatever_the_order_the_releases_reach_the_store_in() {
    let executor = roomy();
    for seed in 0..16 {
        let mut state = seed;
        let (content, mut driver, baseline) = with_c_loaded(&executor);
        content.gate.close(asset_of(D));
        let kept = content.gate.hold_releases_back(Kept::Every);
        a_and_b_refused_overlapping(&content, &mut driver, baseline);
        let (come, gone) = (next(&mut state, 30), next(&mut state, 30));
        let widened = next(&mut state, 60);
        let mut input = TickInput::default();
        let mut entered = Vec::new();
        for turn in 0..5_000 {
            if turn == come {
                driver.request(D, near(3));
            }
            if turn == come + gone {
                driver.cancel(D);
            }
            if turn == widened {
                let assets = AssetSet::from_iter([missing(C)]);
                driver.widen(ResidentAssets { tick: Tick(1), region: C, assets });
            }
            entered.extend(driver.poll(&mut input).unwrap().entered);
            let waiting = content.gate.releases_held_back();
            // Three at least stay free of the eight workers.
            if !waiting.is_empty() && (waiting.len() > 4 || next(&mut state, 4) == 0) {
                content.gate.let_by(waiting[next(&mut state, waiting.len())]);
            }
            if turn >= 60 && driver.settled() {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(driver.settled(), "seed {seed}");
        assert_eq!(entered, [B], "seed {seed}");
        drop(kept);
    }
}
