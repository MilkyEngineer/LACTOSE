//! What the client's two halves have of input and the clock: the network half's sends of
//! input and its observations, and the slot the session half reads the estimator from.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use lactose_core::Tick;
use lactose_input::PlayerInput;
use lactose_net_host::packet::AckField;
use lactose_sim::{TICK_RATE_HZ, TimeScale};

use crate::clock::{ClockConfig, ClockEstimator, ClockSample};
use crate::input::InputSender;
use crate::wire::StateDatagram;

/// A clone of the network half's estimator, as of its last observation. Held as a mailbox is:
/// for the write or the clone alone.
#[derive(Default)]
pub(crate) struct ClockSlot(Mutex<Option<ClockEstimator>>);

impl ClockSlot {
    /// The estimator, or `None` before the first observation.
    pub(crate) fn read(&self) -> Option<ClockEstimator> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn write(&self, estimator: ClockEstimator) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(estimator);
    }
}

/// The most ticks whose datagrams are owed at once: what a frame steps at most.
const MOST_OWED: u32 = 4;

/// The network half's part of input and the clock.
pub(crate) struct Steering {
    sender: InputSender,
    estimator: ClockEstimator,
    packets_per_second: u32,
    /// How many datagrams the samples have earned and not been sent in, each sample
    /// `packets_per_second` of the `TICK_RATE_HZ` that one costs. Counted by the samples and
    /// not by a clock, so that the datagrams neither wait for a turn that lies between two
    /// frames nor drift against the ticks, which are paced by the server's clock.
    owed: u32,
    /// When the last one was sent.
    sent: Option<Instant>,
    /// The newest tick sent, since the client's clock was last moved.
    newest: Option<Tick>,
}

impl Steering {
    /// Sends `packets_per_second` input datagrams for each second of samples, twenty to
    /// sixty.
    pub(crate) fn new(clock: ClockConfig, packets_per_second: u16) -> Self {
        Self {
            sender: InputSender::new(),
            estimator: ClockEstimator::new(clock),
            packets_per_second: u32::from(packets_per_second),
            owed: 0,
            sent: None,
            newest: None,
        }
    }

    /// Takes a sample the session half handed over.
    pub(crate) fn sample(&mut self, tick: Tick, sample: PlayerInput) {
        self.sender.push(tick, sample);
        self.owed = (self.owed + self.packets_per_second).min(MOST_OWED * TICK_RATE_HZ);
    }

    /// The session half gave a snap: the samples after this one's place in the mailbox are of
    /// the clock moved, and no margin tells of it until the server has answered one.
    pub(crate) fn moved(&mut self) {
        self.sender.moved();
        self.newest = None;
    }

    /// The server's scale from tick `from` on, of a message that arrived at `now`: of a
    /// `ServerMessage::TimeScale`, and of a full frame for its own tick.
    pub(crate) fn time_scale(
        &mut self,
        now: Instant,
        from: Tick,
        scale: TimeScale,
        slot: &ClockSlot,
    ) {
        self.estimator.time_scale(now, from, scale);
        if self.estimator.estimate(now).is_some() {
            slot.write(self.estimator.clone());
        }
    }

    /// Observes a state datagram that arrived at `now` and parsed, staged or not, and writes
    /// the estimator to `slot`.
    pub(crate) fn observe(&mut self, now: Instant, state: &StateDatagram, slot: &ClockSlot) {
        let header = state.header;
        let round_trip = header.ack.and_then(|ack| self.sender.round_trip(now, ack, state.held));
        let margin = self.sender.margin(header.ack, state.margin);
        self.estimator.observe(now, ClockSample { tick: header.tick, round_trip, margin });
        slot.write(self.estimator.clone());
    }

    /// Appends the input datagram that is due at `now` to `out`: `false`, appending nothing,
    /// if none is.
    pub(crate) fn datagram(
        &mut self,
        now: Instant,
        acks: Option<AckField>,
        out: &mut Vec<u8>,
    ) -> bool {
        if self.owed < TICK_RATE_HZ
            || !self.sender.has_new() && self.due().is_some_and(|due| now < due)
        {
            return false;
        }
        self.owed -= TICK_RATE_HZ;
        self.sent = Some(now);
        let has_new = self.sender.has_new();
        let is_sent = self.sender.datagram(now, acks, out).is_some();
        if let (true, Some(newest)) = (has_new, self.sender.newest()) {
            let ticks = self.newest.map(|last| newest.0.wrapping_sub(last.0) as i32);
            if let Some(ticks @ 1..) = ticks {
                self.estimator.sent(ticks as u32);
            }
            self.newest = Some(newest);
        }
        is_sent
    }

    /// When [`datagram`](Self::datagram) has one due though no sample is given before then,
    /// after a pass that sent what was due: a frame that steps two ticks has its second
    /// datagram a tick after its first, with the samples of that again, since the frame after
    /// it often steps none and a loss would leave both ticks to the one after.
    pub(crate) fn due(&self) -> Option<Instant> {
        let interval = Duration::from_secs(1) / self.packets_per_second;
        self.sent.filter(|_| self.owed >= TICK_RATE_HZ).map(|sent| sent + interval)
    }

    /// The smoothed round trip, for the reliable channel's sender.
    pub(crate) fn round_trip(&self) -> Option<Duration> {
        self.estimator.round_trip()
    }
}
