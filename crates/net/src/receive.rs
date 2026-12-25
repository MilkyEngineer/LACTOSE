//! The client's receiver (architecture sections 9.3 and 9.6): from parsed state datagrams
//! and the messages of the reliable channel, in the order they are given, the
//! `StagedFrame`s the client's worlds apply and the states the interpolation buffer
//! presents. It owns the connection's handle mirror, the entities' interpolation slots
//! and the buffer's writer.
//!
//! A plain value with no thread, no clock and no transport; the client end
//! ([`crate::client`]) owns one on its network half. Its rules are `lactose-net-host`'s
//! ("Handles and packets", "The interpolation buffer") and `lactose-net-api`'s ("The
//! staged frame"); the crate's README, "The receiver", states what it adds.

use std::sync::Arc;

use lactose_core::{Result, StableKey};
use lactose_net_api::StagedFrame;
use lactose_net_host::InterpolationWriter;
use lactose_net_host::message::JoinAccepted;
use lactose_net_host::packet::{AckField, EntityHandle};

use crate::wire::{ServerMessage, StateDatagram, WireSchema};

/// What a receiver hands the session, in order.
#[derive(Clone, PartialEq, Debug)]
pub enum Received {
    /// The join was accepted. The frames after it begin with the join's full frame.
    Accepted(JoinAccepted),
    /// One frame, for `StagedInbox::push` in the order given.
    Frame(Arc<StagedFrame>),
}

/// What a receiver has counted.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ReceiverCounters {
    /// Frames staged, full frames among them.
    pub staged: u64,
    /// Full frames staged.
    pub full_frames: u64,
    /// State datagrams dropped for a tick not after the newest staged, or while a full
    /// frame the client asked for was awaited.
    pub late: u64,
    /// State datagrams dropped for an epoch other than that of the last full frame
    /// staged: packed for the handles of the frame before, or of one still on its way.
    pub other_epoch: u64,
    /// State datagrams dropped whole because an entry broke the handle rules.
    pub malformed: u64,
    /// Frames staged with region changes alone, because one frame would have held two
    /// changes of one region; the datagram that met them was dropped.
    pub split: u64,
    /// Tombstones under a handle the mirror did not hold and no staged `Left` tombstone
    /// had released: skipped.
    pub unknown_tombstones: u64,
    /// Tombstones staged by key.
    pub key_tombstones: u64,
    /// Substituted ticks left out of a frame because the datagram that first named them
    /// came after one staged at or after them: a sender's defect, and the datagram was
    /// staged without them.
    pub late_substituted: u64,
}

/// The receiver of one connection.
pub struct Receiver {
    schema: Arc<WireSchema>,
}

impl Receiver {
    /// A receiver that awaits a join's full frame and stages nothing before it: it has
    /// no epoch until it stages one. `writer` is the writing end of the client's
    /// interpolation buffer, whose capacity is at least `MAX_ENTITIES_PER_CLIENT` for a
    /// server that names that many.
    #[must_use]
    pub fn new(schema: Arc<WireSchema>, writer: InterpolationWriter) -> Self {
        todo!()
    }

    /// Takes one message of the reliable channel, in channel order. From its return the
    /// message is held: a region's change, a stamped failure and a time scale wait for
    /// the first frame staged whose tick is not before their stamp; a `JoinAccepted` and
    /// a full frame are appended to what [`take`](Self::take) yields at once.
    ///
    /// A full frame is staged whenever it arrives, asked for or not: it clears the
    /// handle mirror and releases every slot, drops every pending entry stamped at or
    /// before its tick, ends the wait of [`request_full`](Self::request_full), and makes
    /// its epoch the one a state datagram must carry. Fails with `ResourceExhausted` for
    /// a full frame with a spawn the buffer has no slot for; the caller ends the
    /// connection, and nothing of the message is staged. There is no other failure.
    pub fn message(&mut self, message: ServerMessage) -> Result<()> {
        todo!()
    }

    /// Takes one state datagram. Returns whether it was staged, as one frame; a datagram
    /// that is not staged changes nothing and is not acknowledged. It is staged only if
    /// no full frame is awaited, its epoch is [`epoch`](Self::epoch), its tick is after
    /// the newest staged, and every entry keeps the handle rules. Fails with
    /// `ResourceExhausted`, staging nothing, if a spawn of an entity the receiving
    /// player has not claimed gets no slot: the caller ends the connection, since a
    /// spawn staged without a slot would state a claim.
    pub fn state(&mut self, datagram: &StateDatagram) -> Result<bool> {
        todo!()
    }

    /// The client asks for a full frame: from this call no state datagram is staged
    /// until a full frame arrives, of any epoch and whichever request it was cut for.
    /// The network half calls it when it sends a `ResyncRequest`, and sends none while
    /// [`awaiting_full`](Self::awaiting_full).
    pub fn request_full(&mut self) {
        todo!()
    }

    /// Appends what was staged since the last call, in order, leaving the receiver
    /// holding none of it.
    pub fn take(&mut self, out: &mut Vec<Received>) {
        todo!()
    }

    /// The acknowledgement of the state datagrams staged, for the next input datagram's
    /// header; `None` before the first.
    #[must_use]
    pub fn acks(&self) -> Option<AckField> {
        todo!()
    }

    /// Whether a full frame is awaited: since creation, or since
    /// [`request_full`](Self::request_full).
    #[must_use]
    pub fn awaiting_full(&self) -> bool {
        todo!()
    }

    /// The epoch of the last full frame staged, which a state datagram must carry to be
    /// staged; `None` before the first.
    #[must_use]
    pub fn epoch(&self) -> Option<u8> {
        todo!()
    }

    /// The key a tombstone under `handle` would despawn: the mirror's, or the key of a
    /// handle a staged `Left` tombstone released.
    #[must_use]
    pub fn resolves(&self, handle: EntityHandle) -> Option<StableKey> {
        todo!()
    }

    /// What it has counted.
    #[must_use]
    pub fn counters(&self) -> ReceiverCounters {
        todo!()
    }
}
