//! The client end: two parts that one call makes together, joined by mailboxes, and the
//! reading end of the interpolation buffer.
//!
//! - [`ClientNetwork`], the network half, owns the transport, the reliable channel, the
//!   [`Receiver`](crate::receive::Receiver), the clock estimator and the input sender.
//!   A whole client's network thread pumps it; a caller with no thread to spare pumps it
//!   itself, which is how thirty-two ends run in one process.
//! - [`ClientSession`], the session half, is the tick's side: `app` takes the frames and
//!   the clock from it and gives it each tick's sample and its acknowledgements.
//!
//! Nothing of an end is global to a process: two ends share nothing, and an end reads no
//! clock and no source of randomness but its transport's.

use std::sync::Arc;
use std::time::Instant;

use lactose_core::{Result, Tick};
use lactose_input::PlayerInput;
use lactose_net_api::StagedFrame;
use lactose_net_host::message::{ClientReady, JoinAccepted, ResyncRequest};
use lactose_net_host::transport::Transport;
use lactose_net_host::{ClockEstimate, InterpolationReader};

use crate::Ended;
use crate::clock::ClockConfig;
use crate::receive::ReceiverCounters;
use crate::wire::WireSchema;

/// What a client end is built with.
#[derive(Clone, Debug)]
pub struct ClientConfig {
    /// The wire's schema, the same value the server holds.
    pub schema: Arc<WireSchema>,
    /// The slots of the interpolation buffer: `MAX_ENTITIES_PER_CLIENT` for a server
    /// that names that many.
    pub slots: u32,
    /// The clock estimator's.
    pub clock: ClockConfig,
    /// How many input datagrams a second leave at most, twenty to sixty.
    pub packets_per_second: u16,
}

/// A client end over `transport`, whose dial its constructor began. Fails with
/// `InvalidInput` for no slot or a send rate outside twenty to sixty.
pub fn client<T: Transport>(
    transport: T,
    config: ClientConfig,
) -> Result<(ClientNetwork<T>, ClientSession, InterpolationReader)> {
    todo!()
}

/// What the session half reports, in the order it happened.
#[derive(Clone, PartialEq, Debug)]
pub enum ClientEvent {
    /// The transport established the connection.
    Connected,
    /// The server accepted the join. The frames after it begin with the join's full
    /// frame, and frames reported before it belong to no session.
    Accepted(JoinAccepted),
    /// One staged frame, for the inboxes of the client's worlds in the order reported.
    Frame(Arc<StagedFrame>),
    /// The connection is over: the last event. The end is closed.
    Ended(Ended),
}

/// What a client's network half has counted.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ClientNetworkCounters {
    /// Datagrams that did not parse: dropped whole.
    pub malformed: u64,
    /// What the receiver counted.
    pub receiver: ReceiverCounters,
    /// Input datagrams sent.
    pub inputs_sent: u64,
    /// Datagrams the transport did not take.
    pub unsent: u64,
}

/// The network half of a client end.
pub struct ClientNetwork<T: Transport> {
    transport: T,
}

impl<T: Transport> ClientNetwork<T> {
    /// One pass, at `now`, which is never earlier than the `now` of the pass before:
    /// polls the transport and parses every datagram it yields; gives state datagrams to
    /// the estimator and the receiver and messages to the receiver, and what the
    /// receiver staged to the session; sends the input datagram, the fragments and the
    /// receipt that are due. Returns the earliest instant at which it will have
    /// something due with no datagram arriving and nothing handed to it. Does nothing
    /// once [`closed`](Self::closed).
    pub fn pump(&mut self, now: Instant) -> Instant {
        todo!()
    }

    /// Whether the end is over: the connection ended, by either side or by the session
    /// half being dropped.
    #[must_use]
    pub fn closed(&self) -> bool {
        todo!()
    }

    /// The transport, for its statistics.
    #[must_use]
    pub fn transport(&self) -> &T {
        todo!()
    }

    /// What it has counted.
    #[must_use]
    pub fn counters(&self) -> ClientNetworkCounters {
        todo!()
    }
}

/// The session half of a client end.
pub struct ClientSession {
    _private: (),
}

impl ClientSession {
    /// Appends the events since the last call, in order.
    pub fn poll(&mut self, events: &mut Vec<ClientEvent>) {
        todo!()
    }

    /// The clock estimate at `now`, from the observations the network half had made by
    /// its last pass; `None` before the first state datagram.
    #[must_use]
    pub fn clock(&self, now: Instant) -> Option<ClockEstimate> {
        todo!()
    }

    /// The client's own sample for `tick`, once a tick, ascending: the value its
    /// prediction world simulates.
    pub fn input(&mut self, tick: Tick, sample: PlayerInput) {
        todo!()
    }

    /// The client has loaded a region in both of its worlds, from the document stamped
    /// `ready.tick`.
    pub fn ready(&mut self, ready: ClientReady) {
        todo!()
    }

    /// Asks for a full frame. Frames the network half staged before it took the request
    /// may still be reported; the first full frame after this call answers it.
    pub fn resync(&mut self, request: ResyncRequest) {
        todo!()
    }

    /// Leaves: the server is told `EndReason::Left`, and [`ClientEvent::Ended`] follows
    /// with `Ended::Local`.
    pub fn leave(&mut self) {
        todo!()
    }

    /// Whether the network half was dropped: nothing more will be reported.
    #[must_use]
    pub fn closed(&self) -> bool {
        todo!()
    }
}
