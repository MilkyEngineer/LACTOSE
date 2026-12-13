//! README, "Streaming", *Failures*, *The rule*: of two failures of one hold, the lower ID's
//! enters the frame, once, whichever load ended first, over a store that meets D173's
//! amendment and over one that answers as before it (C15).

use super::*;

/// A driver over `content` with A loaded and then widened by a resident that names both
/// [`bad`] assets, their loads held by the guard it returns, and the input of the wait that
/// follows the widening, the wider hold's first look made.
fn widened_by_both(content: &Content, executor: &Executor) -> (Streamer, TickInput) {
    let mut driver = driver(executor, content, StreamBudget::UNBOUNDED, None, StreamPace::Lockstep);
    driver.request(A, near(1));
    let mut input = TickInput::default();
    settle(&mut driver, &mut input);
    accept(&mut driver, &input);
    let assets = AssetSet::from_iter([bad(1), bad(2)]);
    driver.widen(ResidentAssets { tick: Tick(1), region: A, assets });
    let mut input = TickInput::default();
    wait_until(&mut driver, &mut input, || content.gate.naming(bad(1)) == 1);
    wait(&mut driver, &mut input, 5);
    (driver, input)
}

/// What entered the frames when the loads of the two failing assets end in the order given:
/// the lower ID's first where `lower_first`.
fn two_failures(lower_first: bool) -> Vec<AssetFailure> {
    let content = content(&[A]);
    let executor = executor();
    let closed = content.faults.close();
    let (mut driver, mut input) = widened_by_both(&content, &executor);
    let store = &content.cooked.store;
    let [lower, higher] = bad_tags();
    let (first, second) = if lower_first { (lower, higher) } else { (higher, lower) };
    content.faults.open(first);
    let failed = |tag| matches!(store.newest(bad(tag)), Readiness::Failed(_));
    wait_until(&mut driver, &mut input, || failed(first));
    wait(&mut driver, &mut input, 20);
    assert!(input.failures.is_empty(), "nothing is acted on while a load of the set runs");
    content.faults.open(second);
    let frame = settle(&mut driver, &mut input);
    assert!(frame.refusals.is_empty(), "a failed wider hold adds no refusal");
    assert!(input.assets.is_empty(), "A keeps its table");
    let mut later = TickInput::default();
    settle(&mut driver, &mut later);
    assert!(later.failures.is_empty(), "a failure enters once");
    drop(closed);
    input.failures
}

#[test]
fn two_failures_of_one_hold_enter_once_as_the_lower_ids_in_either_order() {
    let lower = bad(bad_tags()[0]);
    for lower_first in [true, false] {
        let failures = two_failures(lower_first);
        let ids: Vec<AssetId> = failures.iter().map(|failure| failure.id).collect();
        assert_eq!(ids, [lower], "the lower's load ended first: {lower_first}");
        assert_eq!(failures[0].kind, ErrorKind::InvalidData);
    }
}

/// C15: the gate answers the look as a store before D173's amendment does, naming the higher
/// asset, whose load has ended, while the lower's is in flight, and lets the lower's load
/// end inside that call after the answer is made. No `newest` is then `Pending`, so the
/// driver looks a second time, and the failure that enters is the lower's, from that look.
#[test]
fn a_lower_failure_that_ends_inside_the_first_look_still_enters() {
    let content = content(&[A]);
    let executor = executor();
    let closed = content.faults.close();
    let (mut driver, mut input) = widened_by_both(&content, &executor);
    let store = &content.cooked.store;
    let [lower, higher] = bad_tags();
    content.faults.open(higher);
    eventually(|| matches!(store.newest(bad(higher)), Readiness::Failed(_)));
    content.gate.answer_before_amendment(&content.faults);
    let start = content.gate.state().newest_of_bad.len();
    // A publication, so the next poll looks whatever the failure moved before.
    content.gate.open(stray());
    settle(&mut driver, &mut input);

    let answered = content.gate.answered_before_amendment().expect("one look answered so");
    assert_eq!(answered.id, bad(higher), "the first answer names the higher asset");
    let calls = content.gate.state().newest_of_bad[start..].to_vec();
    assert!(!calls.is_empty(), "the driver asked `newest` before it acted");
    assert!(calls.iter().all(|&(_, pending)| !pending), "none was `Pending`: {calls:?}");
    let ids: Vec<AssetId> = input.failures.iter().map(|failure| failure.id).collect();
    assert_eq!(ids, [bad(lower)], "the second look's answer");
    drop(closed);
}
