//! What a connection's state datagrams and full frames state of its input. The datagrams
//! themselves are not built yet.

use std::time::Instant;

use lactose_core::Tick;
use lactose_net_host::packet::{AckField, PacketSequence};
use lactose_net_host::transport::MAX_DATAGRAM_BYTES;
use lactose_net_host::wire::{STATE_FIXED_BYTES_MAX, SUBSTITUTED_WINDOW_TICKS};

use super::client::Client;
use super::{PackerConfig, Shared, tick_after};

/// See the module's text.
#[derive(Default)]
pub(super) struct Stream {
    /// The input datagrams received, and when the newest of them arrived.
    heard: Option<AckField>,
    heard_at: Option<Instant>,
    /// The newest tick a sample was applied at.
    applied: Option<Tick>,
    margin: i8,
    /// The ticks a substitute was applied at that no acknowledged datagram has named and
    /// that are not past the window, in the order they were applied.
    owed: Vec<Tick>,
    /// The tick of the last full frame's cut.
    cut: Tick,
}

impl Stream {
    /// What the input queue gave at a tick.
    pub(super) fn applied(&mut self, tick: Tick, substituted: bool, margin: i8) {
        self.margin = margin;
        if substituted {
            if !self.owed.contains(&tick) {
                self.owed.push(tick);
            }
        } else if self.applied.is_none_or(|applied| tick_after(tick, applied)) {
            self.applied = Some(tick);
        }
    }

    /// An input datagram arrived.
    pub(super) fn heard(&mut self, sequence: PacketSequence, at: Instant) {
        if self.heard.is_none_or(|heard| sequence.after(heard.latest)) {
            self.heard_at = Some(at);
        }
        self.heard = Some(AckField::received(self.heard, sequence));
    }

    /// The datagrams of `ack` are staged. `false` while none is sent.
    pub(super) fn acknowledged(&mut self, _ack: AckField) -> bool {
        false
    }

    /// A gathered frame of `tick` came: a tick no datagram may name again is dropped.
    pub(super) fn gathered(&mut self, tick: Tick) {
        self.owed.retain(|&owed| tick_after(owed, tick) || in_window(owed, tick));
    }

    /// A full frame was cut at `tick`.
    pub(super) fn cut(&mut self, tick: Tick) {
        self.cut = tick;
    }

    /// The tick a datagram or a full frame states as the newest a sample was applied at.
    pub(super) fn applied_input(&self) -> Tick {
        self.applied.unwrap_or(self.cut)
    }
}

/// Whether a datagram of `tick` can name `owed`: it is not after it, and less than the
/// window before it.
fn in_window(owed: Tick, tick: Tick) -> bool {
    (tick.0.wrapping_sub(owed.0) as usize) < SUBSTITUTED_WINDOW_TICKS
}

/// What a state datagram has for its entries, its head taken at its longest.
pub(super) fn room(config: &PackerConfig) -> usize {
    let bytes = (config.budget.bytes_per_packet as usize).min(MAX_DATAGRAM_BYTES);
    bytes.saturating_sub(STATE_FIXED_BYTES_MAX)
}

impl Client {
    /// The connection's state datagram, if one is due at `now`.
    pub(super) fn state(&mut self, _shared: &mut Shared, _now: Instant) -> Option<Vec<u8>> {
        None
    }

    /// When the next state datagram leaves, `now` or later, if one is to be made.
    pub(super) fn state_due(&self, shared: &Shared, now: Instant) -> Option<Instant> {
        None
    }
}
