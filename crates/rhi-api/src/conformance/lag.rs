//! A lag sized by time on the device under test. The device tests of `lactose-rhi-vulkan`,
//! `lactose-render-graph` and `lactose-renderer` hold work in flight behind a shader's rounds
//! of a dependent multiply-add, and check that the lag held. A count of rounds sized on one
//! GPU is no time on another: the M1 takes 2^25 of `store.slang`'s rounds in about a second,
//! and a desktop GPU, whose compiler may also fold several rounds into one, in milliseconds,
//! which a validator's host work at a submit outlasts. A test times the rounds on its own
//! device first, under its own validation, and asks for a time.

use std::time::{Duration, Instant};

use super::kit::PATIENCE;
use crate::{
    BufferDesc, BufferReach, BufferState, BufferTransition, BufferUsage, ComputePass,
    ComputePipelineHandle, Device, MemoryClass, PassReach, QueueRole, Sharing, StateOn, Submit,
    TimelinePoint,
};

/// The least time a timed run must take: the host's submit, its wake from the wait and a
/// validator's work beside them, a few milliseconds, are then a small part of it.
const TIMED: Duration = Duration::from_millis(50);

/// The rounds [`LagRate::store`] times from: about 2 ms on the M1.
const STORE_FIRST: u32 = 1 << 16;

/// The variable that names the rounds a timed run starts from in place of the caller's, so
/// that a run can start from a lag far too short on any machine. `cargo xtask gpu` never
/// sets it.
const FIRST_VARIABLE: &str = "LACTOSE_LAG_FIRST_ROUNDS";

/// How long a lagging work's rounds took on the device under test, in one run the host
/// timed from its submit to the end of its wait: what a lag of a given time takes there
/// ([`rounds`](Self::rounds)).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LagRate {
    rounds: u32,
    took: Duration,
}

impl LagRate {
    /// Times `run`, which submits the work at the rounds it is given, waits for it and
    /// returns the host's time from the submit to the wait's end: from `first` rounds, or
    /// the rounds `LACTOSE_LAG_FIRST_ROUNDS` names, doubled until a run takes 50 ms or the
    /// rounds pass `u32::MAX / 2`. Prints the run it keeps.
    ///
    /// # Panics
    ///
    /// Where `first` is zero, or `LACTOSE_LAG_FIRST_ROUNDS` is set and is not a count of
    /// rounds above zero.
    pub fn time(first: u32, run: impl FnMut(u32) -> Duration) -> Self {
        let first = match std::env::var(FIRST_VARIABLE) {
            Ok(text) => match text.parse::<u32>() {
                Ok(rounds) if rounds > 0 => rounds,
                _ => panic!("{FIRST_VARIABLE}={text}: not a count of rounds above zero"),
            },
            Err(_) => first,
        };
        assert!(first > 0, "a lag is timed from one round or more");
        let rate = Self::time_from(first, run);
        eprintln!("a lag's rounds timed from {first}: {} in {:?}", rate.rounds, rate.took);
        rate
    }

    fn time_from(first: u32, mut run: impl FnMut(u32) -> Duration) -> Self {
        let mut rounds = first;
        loop {
            let took = run(rounds);
            if took >= TIMED || rounds > u32::MAX / 2 {
                return Self { rounds, took };
            }
            rounds *= 2;
        }
    }

    /// Times one invocation of `store.slang`, whose pipeline `store` is, on `role`'s queue of
    /// `device`, each run a submit of its own, as a test's lagging dispatch is. The queue
    /// must have nothing pending that waits on the caller.
    ///
    /// # Panics
    ///
    /// Where a call a run makes fails, or a run is not seen to end within 20 s.
    pub fn store(device: &dyn Device, store: ComputePipelineHandle, role: QueueRole) -> Self {
        let timeline = device.create_timeline(0).expect("the lag rate's timeline");
        let on = |state| StateOn { state, queue: role };
        let mut value = 0;
        let rate = Self::time(STORE_FIRST, |rounds| {
            value += 1;
            let scratch = device
                .create_buffer(&BufferDesc {
                    label: "lag rate",
                    size: 4,
                    usage: BufferUsage::DEVICE_ADDRESS,
                    memory: MemoryClass::Device,
                    sharing: Sharing::Exclusive,
                })
                .expect("the lag rate's buffer");
            let mut encoder = device.create_encoder(role, "lag rate").expect("an encoder");
            encoder.transition_buffers(&[BufferTransition {
                buffer: scratch,
                from: on(BufferState::Undefined),
                to: on(BufferState::ShaderWrite),
            }]);
            let declared = [BufferReach { buffer: scratch, state: BufferState::ShaderWrite }];
            encoder.begin_compute_pass(&ComputePass {
                label: "lag rate",
                reach: PassReach { slots: &[], buffers: &declared },
            });
            encoder.bind_compute_pipeline(store);
            // `store.slang`'s block: one word of 7, after `rounds` rounds.
            encoder.push_address(0, scratch, 0);
            encoder.push_bytes(8, &1u32.to_le_bytes());
            encoder.push_bytes(12, &rounds.to_le_bytes());
            encoder.push_bytes(16, &7u32.to_le_bytes());
            encoder.dispatch([1, 1, 1]);
            encoder.end_pass();
            let point = TimelinePoint { timeline, value };
            // An encoder's drop waits for its submit: it is kept until the point is reached.
            let mut encoders = [encoder];
            let start = Instant::now();
            let submit = Submit { encoders: &mut encoders, waits: &[], signals: &[point] };
            device.submit(role, submit).expect("the lag rate's submit");
            let ended = device.wait_timeline(point, PATIENCE).expect("the lag rate's wait");
            let took = start.elapsed();
            assert!(ended, "the lag rate's run of {rounds} rounds did not end in {PATIENCE:?}");
            drop(encoders);
            device.destroy_buffer(scratch).expect("the lag rate's buffer destroyed");
            took
        });
        device.destroy_timeline(timeline).expect("the lag rate's timeline destroyed");
        rate
    }

    /// The rounds that last `lasting` at this rate, at least one and at most `u32::MAX`, the
    /// most a push block's word holds. The rate counts the host's submit and wake as the
    /// work's, so the lag is shorter than asked by their share of the timed run.
    pub fn rounds(self, lasting: Duration) -> u32 {
        let took = self.took.as_nanos().max(1);
        let rounds = (u128::from(self.rounds) * lasting.as_nanos()).div_ceil(took);
        u32::try_from(rounds).unwrap_or(u32::MAX).max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A device whose rounds take `per_round` each.
    fn device(per_round: Duration) -> impl FnMut(u32) -> Duration {
        move |rounds| per_round * rounds
    }

    #[test]
    fn a_run_too_short_to_time_is_doubled_until_it_is_timed() {
        let mut tried = Vec::new();
        let mut run = device(Duration::from_nanos(30));
        let rate = LagRate::time_from(1, |rounds| {
            tried.push(rounds);
            run(rounds)
        });
        assert_eq!(tried.first(), Some(&1));
        assert!(tried.windows(2).all(|pair| pair[1] == 2 * pair[0]), "{tried:?}");
        assert!(rate.took >= TIMED && rate.took < 2 * TIMED, "{rate:?}");
    }

    #[test]
    fn a_rate_timed_from_one_round_sizes_a_lag_as_one_timed_from_the_usual_start() {
        // A GPU that takes a round in 0.3 ns, a hundred times the M1's.
        let fast = |first| LagRate::time_from(first, device(Duration::from_nanos(3) / 10));
        let second = Duration::from_secs(1);
        let (usual, short) = (fast(STORE_FIRST).rounds(second), fast(1).rounds(second));
        assert!(usual.abs_diff(short) <= usual / 100, "{usual} and {short}");
        assert!(short >= 3_000_000_000, "{short}");
    }

    #[test]
    fn a_lag_is_sized_by_time() {
        let rate = LagRate { rounds: 1 << 21, took: Duration::from_millis(64) };
        assert_eq!(rate.rounds(Duration::from_millis(64)), 1 << 21);
        assert_eq!(rate.rounds(Duration::from_millis(1024)), 1 << 25);
        assert_eq!(rate.rounds(Duration::ZERO), 1, "at least one round");
        assert_eq!(rate.rounds(Duration::from_secs(1 << 20)), u32::MAX, "at most a word");
    }

    #[test]
    fn a_device_that_ends_every_count_at_once_stops_at_the_cap() {
        let rate = LagRate::time_from(1, |_| Duration::from_micros(10));
        assert!(rate.rounds > u32::MAX / 2, "{rate:?}");
        assert_eq!(rate.rounds(Duration::from_secs(1)), u32::MAX);
    }
}
