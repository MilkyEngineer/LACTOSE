//! README, "Streaming", *Budgets*: *When a refused request is tried again*, *A refused try's
//! part charge* and *What does not start it*. Every test is `Free`: under `Lockstep` the
//! store refuses nothing for memory. Region A's set names [`stray`] beside its own blob, so
//! A needs two blobs and its baseline, and never fits where one region beside the loaded
//! ones does. A try is counted as a `hold` of a region's baseline alone, its load's first.

use super::*;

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
