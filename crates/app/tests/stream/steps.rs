//! Verification, the rows on a step of the store and on `pinned`'s cost (blocks V2 and V3):
//! the driver's steps of the store are made from `Background` tasks, never from the thread
//! that polls it, which in a client is the frame's; the longest `hold` and the longest
//! `release` are kept in `StreamStats`; and the driver's looks are the ones the row on
//! `pinned`'s cost names, each counted in `StreamStats::looks`.

use super::*;

/// The prefix of the executor's `Background` workers' thread names.
const BACKGROUND: &str = "whisk-background-";

/// A driver over `content`, `Lockstep`, with no budget.
fn over(executor: &Executor, content: &Content) -> Streamer {
    driver(executor, content, StreamBudget::UNBOUNDED, None, StreamPace::Lockstep)
}

/// Every kind of step the driver makes, two holds held back at the gate for as long as the
/// test polls ten times, a widening and an unload: each step ran on a `Background` worker,
/// none on the test's thread, which polls the driver as a frame does. `hold_longest` is at
/// least the time the test measured with both holds in the gate, and `release_longest` is
/// filled.
#[test]
fn the_drivers_store_steps_run_on_background_workers_and_the_longest_are_kept() {
    let content = content(&[A, B]);
    // A held-back hold keeps the `Background` worker it runs on and two are held back at once,
    // so the executor has two.
    let workers =
        Workers { frame_workers: Some(2), background_workers: Some(2), ..Workers::default() };
    let executor = start_executor(workers).unwrap();
    let mut driver = over(&executor, &content);
    let stats = driver.stats();
    assert_eq!((stats.hold_longest, stats.release_longest), (Duration::ZERO, Duration::ZERO));

    // The two regions' holds wait at the gate for ten polls. A hold's time starts when a
    // worker runs its task, any while after the request, so the least it can have taken is
    // counted from both seen in the gate.
    let back = content.gate.hold_back();
    let asked = std::time::Instant::now();
    driver.request(A, near(1));
    driver.request(B, near(1));
    let mut input = TickInput::default();
    wait_until(&mut driver, &mut input, || content.gate.held_back() == 2);
    let both = std::time::Instant::now();
    wait(&mut driver, &mut input, 10);
    let least = both.elapsed();
    drop(back);
    settle(&mut driver, &mut input);
    let most = asked.elapsed();
    // Every hold so far began and ended inside `most`, and two of them lasted `least` or more.
    let gated = driver.stats().hold_longest;
    assert!(least >= Duration::from_millis(10), "{least:?}");
    assert!(gated >= least, "{gated:?} of {least:?}");
    assert!(gated <= most, "{gated:?} of {most:?}");
    accept(&mut driver, &input);

    // A widening's hold and its narrower's release; an unload's release.
    driver.widen(ResidentAssets {
        tick: Tick(1),
        region: A,
        assets: AssetSet::from_iter([stray()]),
    });
    driver.unloaded(export_of(B, &content.baselines[&B]));
    let mut input = TickInput::default();
    settle(&mut driver, &mut input);
    assert!(content.gate.releases() >= 2, "the narrower hold's and the unload's");

    let steps = content.gate.state().steps.clone();
    let made: BTreeSet<&str> = steps.iter().map(|&(step, _)| step).collect();
    assert!(made.contains("hold") && made.contains("release"), "{steps:?}");
    // The driver asks for no asset by name: a set's dependencies are the store's.
    assert!(!made.contains("request") && !made.contains("request_newest"), "{steps:?}");
    let ours = std::thread::current().name().map(str::to_owned);
    for (step, thread) in &steps {
        assert_ne!(thread, &ours, "{step} on the polling thread");
        let background = thread.as_deref().is_some_and(|name| name.starts_with(BACKGROUND));
        assert!(background, "{step} on {thread:?}");
    }

    // The widening's hold, a later one, took nothing from the longest.
    let stats = driver.stats();
    assert!(stats.hold_longest >= gated, "{:?} of {gated:?}", stats.hold_longest);
    assert!(stats.release_longest > Duration::ZERO);
}

/// The row on `pinned`'s cost, phrase by phrase. `StreamStats::looks` is the `pinned`
/// calls the store saw. A poll reads the generation once. A poll whose generation has not
/// moved looks at nothing, and one whose generation has moved, by one or by more, looks
/// once at each live hold. A look that answers `Failed` is followed by `newest` of each
/// asset of that hold's set and, none `Pending`, one more `pinned` of the same hold.
#[test]
fn the_driver_looks_once_per_hold_recorded_and_per_move_and_live_hold() {
    let content = content_naming(&[A, B, C], &[(C, bad(1))]);
    let executor = executor();
    let mut driver = over(&executor, &content);
    let pinned = || {
        let looks = content.gate.state().looks.clone();
        looks.iter().filter(|look| matches!(look, Look::Pinned { .. })).count() as u64
    };

    driver.request(A, near(1));
    driver.request(B, near(1));
    let mut input = TickInput::default();
    settle(&mut driver, &mut input);
    accept(&mut driver, &input);
    assert_eq!(driver.stats().looks, pinned(), "every look is a `pinned` call");
    // Loads the driver did not start, C's among them, may still end and move the
    // generation; the counting starts once none is in flight and a poll has seen the last.
    executor.block_on(content.store.settled());
    wait(&mut driver, &mut input, 1);

    // No move: no look, and one generation read a poll.
    let (looks, generations) = (pinned(), content.gate.state().generations);
    wait(&mut driver, &mut input, 3);
    assert_eq!(pinned(), looks);
    assert_eq!(content.gate.state().generations, generations + 3, "one read a poll");

    // A move, then two between two polls: one look at each of the two live holds a poll.
    content.gate.state().moves += 1;
    wait(&mut driver, &mut input, 1);
    assert_eq!(pinned(), looks + 2);
    content.gate.state().moves += 2;
    wait(&mut driver, &mut input, 1);
    assert_eq!(pinned(), looks + 4);
    assert_eq!(content.gate.state().generations, generations + 5, "and no read at a look");
    assert_eq!(driver.stats().looks, pinned());

    // C's set names an asset whose load fails. The look that answers `Failed` is followed
    // by `newest` of each asset of C's set and one more look at the same hold, the one the
    // driver acts on.
    let before = content.gate.state().looks.len();
    driver.request(C, near(1));
    let mut input = TickInput::default();
    let frame = settle(&mut driver, &mut input);
    let refused = StreamRefusal::Load { region: C, kind: ErrorKind::InvalidData };
    assert_eq!(frame.refusals, [refused]);
    let looks = content.gate.state().looks[before..].to_vec();
    let at = looks.iter().position(|look| matches!(look, Look::Pinned { failed: true, .. }));
    let at = at.expect("a look answered `Failed`");
    let Look::Pinned { hold, .. } = looks[at] else { unreachable!() };
    let log = content.gate.state().log.clone();
    let set = log.iter().rev().find(|(held, set)| *held && set.contains(bad(1)));
    let set = set.expect("C's hold").1.clone();
    let newest: Vec<Look> = set.iter().map(Look::Newest).collect();
    let after = &looks[at + 1..];
    assert_eq!(after[..newest.len()], newest[..], "newest of each asset of the set: {looks:?}");
    assert!(
        matches!(after[newest.len()], Look::Pinned { hold: again, .. } if again == hold),
        "one more look at the same hold: {looks:?}"
    );
    assert_eq!(driver.stats().looks, pinned());
}
