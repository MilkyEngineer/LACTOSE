//! Timed waits held to the host's clock. `waitUntilSignaledValue:timeoutMS:` takes whole
//! milliseconds and documents no accuracy, so a wait that returns unreached before its time
//! has passed by `Instant` is made again for what is left, as the contract's timed waits end
//! unreached only once their time has passed. No single call is given more than [`SLICE`],
//! so that a wait whose event a lost device never signals sees the loss within a slice.
//!
//! A call that returned unreached in less than a tenth of the time it was given is not made
//! again at once: the host first sleeps for what is left, at most [`PAUSE`], so a wait for a
//! time below the call's accuracy costs a millisecond rather than a core.

use core::time::Duration;
use std::time::Instant;

/// The most the host sleeps between two calls that returned at once.
const PAUSE: Duration = Duration::from_millis(1);

/// The most time one call is given: the loss check's period during a wait.
pub(crate) const SLICE: Duration = Duration::from_millis(100);

#[cfg(test)]
thread_local! {
    /// How many of this thread's next waits are given half the time left: a call that
    /// returns early, for the device tests ([`return_early`]).
    static EARLY: core::cell::Cell<u32> = const { core::cell::Cell::new(0) };
}

/// Plays a call that returns early on this thread: each of its next `calls` waits made
/// through [`until`] is given half the time left, and so ends at half its time.
#[cfg(test)]
pub(crate) fn return_early(calls: u32) {
    EARLY.set(calls);
}

/// How many of the early returns [`return_early`] asked for are yet to be played.
#[cfg(test)]
pub(crate) fn early_left() -> u32 {
    EARLY.get()
}

/// When a wait of `timeout` begun now ends: `None` for one too long to have an end the clock
/// can hold, which waits with no timeout.
pub(crate) fn deadline(timeout: Duration) -> Option<Instant> {
    Instant::now().checked_add(timeout)
}

/// Calls `wait`, a timed wait given the time it may take, at most [`SLICE`], until it
/// returns `Some`, or returns `None` once `deadline` has passed by `Instant`. Between two
/// calls `stop` may end the wait with `Some`: a loss seen. A deadline already passed is one
/// call given zero, a poll.
pub(crate) fn until<T>(
    deadline: Option<Instant>,
    mut wait: impl FnMut(Duration) -> Option<T>,
    mut stop: impl FnMut() -> Option<T>,
) -> Option<T> {
    loop {
        let given = given(deadline);
        let called = Instant::now();
        if let Some(done) = wait(given) {
            return Some(done);
        }
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return None;
        }
        if let Some(stopped) = stop() {
            return Some(stopped);
        }
        if called.elapsed() < given / 10 {
            let left = deadline
                .map_or(PAUSE, |deadline| deadline.saturating_duration_since(Instant::now()));
            std::thread::sleep(left.min(PAUSE));
        }
    }
}

/// The time left until `deadline`, at most [`SLICE`].
fn given(deadline: Option<Instant>) -> Duration {
    let left = deadline
        .map_or(SLICE, |deadline| deadline.saturating_duration_since(Instant::now()).min(SLICE));
    #[cfg(test)]
    let left = match EARLY.get() {
        0 => left,
        early => {
            EARLY.set(early - 1);
            left / 2
        }
    };
    left
}

/// Whole milliseconds of `time`, rounded up so that a call never ends before it.
pub(crate) fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_nanos().div_ceil(1_000_000)).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A call that returns unreached at once `early` times, then `last`: the times it was
    /// given, in order, and what `until` returned.
    fn call(
        deadline: Option<Instant>,
        early: usize,
        last: Option<u32>,
    ) -> (Vec<Duration>, Option<u32>) {
        let mut given = Vec::new();
        let result = until(
            deadline,
            |time| {
                given.push(time);
                if given.len() <= early { None } else { last }
            },
            || None,
        );
        (given, result)
    }

    #[test]
    fn an_unreached_return_is_waited_again_for_what_is_left() {
        let (given, result) = call(deadline(Duration::from_secs(60)), 2, Some(7));
        assert_eq!(result, Some(7));
        assert_eq!(given.len(), 3, "{given:?}");
        assert!(given.iter().all(|time| *time <= SLICE), "{given:?}");
    }

    #[test]
    fn a_wait_that_times_out_returns_only_once_its_time_has_passed() {
        let timeout = Duration::from_millis(30);
        let start = Instant::now();
        let result: Option<()> = until(
            deadline(timeout),
            |time| {
                std::thread::sleep(time / 2);
                None
            },
            || None,
        );
        assert_eq!(result, None);
        assert!(start.elapsed() >= timeout, "returned after {:?}", start.elapsed());
    }

    #[test]
    fn a_call_that_returns_at_once_is_made_again_after_a_pause() {
        let timeout = Duration::from_millis(30);
        let start = Instant::now();
        let (given, result) = call(deadline(timeout), usize::MAX, Some(0));
        assert_eq!(result, None);
        assert!(start.elapsed() >= timeout, "returned after {:?}", start.elapsed());
        assert!((2..=32).contains(&given.len()), "{} calls", given.len());
    }

    #[test]
    fn a_wait_with_no_end_is_given_slices_and_ends_when_stopped() {
        assert_eq!(deadline(Duration::MAX), None);
        let calls = core::cell::Cell::new(0);
        let result = until(
            None,
            |time| {
                assert_eq!(time, SLICE);
                calls.set(calls.get() + 1);
                None::<u32>
            },
            || (calls.get() == 3).then_some(9),
        );
        assert_eq!((calls.get(), result), (3, Some(9)));
    }

    #[test]
    fn an_early_return_played_halves_the_time_given_and_is_used_up() {
        return_early(2);
        let (given, result) = call(deadline(Duration::from_secs(60)), 3, Some(1));
        assert_eq!((given.len(), result, early_left()), (4, Some(1), 0));
        assert!(given[0] <= SLICE / 2 && given[1] <= SLICE / 2, "{given:?}");
    }

    #[test]
    fn a_zero_timeout_is_one_poll() {
        let (given, result) = call(deadline(Duration::ZERO), usize::MAX, Some(0));
        assert_eq!((given, result), (vec![Duration::ZERO], None));
    }

    #[test]
    fn milliseconds_round_up() {
        assert_eq!(millis(Duration::ZERO), 0);
        assert_eq!(millis(Duration::from_nanos(1)), 1);
        assert_eq!(millis(Duration::from_millis(100)), 100);
    }
}
