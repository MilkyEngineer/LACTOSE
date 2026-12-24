//! The server end: three parts that one call makes together, each owned by one thread at
//! a time and joined by mailboxes.
//!
//! - [`ServerNetwork`], the network half, owns the transport and parses what arrives. The
//!   network thread pumps it ([`NetworkThread`](crate::thread::NetworkThread)), or its
//!   owner does.
//! - [`ServerSession`], the session half, is the tick's side: `app` reads the events and
//!   each tick's inputs from it and gives it the gathered frame and the cuts.
//! - [`PackerTask`] is the [`Packer`] with its mailbox, which `app` runs off the critical
//!   path.
//!
//! The crate's README, "The server end" and "What the parts share", states what crosses
//! between them, in what order, and who frees it.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use lactose_core::{PlayerId, Result, StableKey, Tick};
use lactose_ecs::RegionId;
use lactose_net_api::{RegionChange, RegionRelevance, StagingFrame};
use lactose_net_host::message::{EndReason, ResyncRequest};
use lactose_net_host::transport::{ConnectionId, PlayerKey, Transport};
use lactose_sim::{AssetFailureEvent, PlayerSample, TimeScale};

use crate::Ended;
use crate::pack::{CutId, CutRequest, Packer, PackerConfig};

/// A server end over `transport`. Fails with `InvalidInput` for a budget of no packets a
/// second or of more bytes a packet than a datagram holds, and a join budget of no
/// client.
pub fn server<T: Transport>(
    transport: T,
    config: PackerConfig,
) -> Result<(ServerNetwork<T>, ServerSession, PackerTask)> {
    todo!()
}

/// What the session half reports, in the order it happened.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ServerEvent {
    /// The transport established a connection whose handshake presented `key`. Nothing
    /// but the idle receipt is sent to it, and its inputs are dropped, until it is
    /// admitted.
    Connected {
        /// The connection.
        connection: ConnectionId,
        /// The key its peer presented: whose seat it asks for.
        key: PlayerKey,
    },
    /// The connection is over: the last event that names it, whatever the packer still
    /// says of it. Its input queue, its interest and its handles are gone.
    Disconnected {
        /// The connection.
        connection: ConnectionId,
        /// How it ended.
        ended: Ended,
    },
    /// The packer asks for documents; answered with [`ServerSession::cut`].
    Cut(CutRequest),
    /// The client acknowledged a region's current relevance.
    Ready {
        /// The connection.
        connection: ConnectionId,
        /// Its player.
        player: PlayerId,
        /// The region.
        region: RegionId,
    },
    /// A region that was ready is so no longer.
    Unready {
        /// The connection.
        connection: ConnectionId,
        /// Its player.
        player: PlayerId,
        /// The region.
        region: RegionId,
    },
    /// The client asked for a resync, which the packer answers by itself.
    Resync {
        /// The connection.
        connection: ConnectionId,
        /// Its player.
        player: PlayerId,
        /// The request.
        request: ResyncRequest,
    },
}

/// What a server's network half has counted.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ServerNetworkCounters {
    /// Datagrams that did not parse: dropped whole.
    pub malformed: u64,
    /// Input datagrams and receipts dropped because their connection had
    /// `MAX_QUEUED_DATAGRAMS_PER_CONNECTION` waiting in the mailbox they were for. Each
    /// mailbox counts alone: a tick that stalls stops no receipt from reaching the
    /// packer, and a packer that stalls stops no sample from reaching the tick.
    pub overflowed: u64,
    /// Connections this half ended with `EndReason::Protocol`.
    pub protocol_ends: u64,
    /// Datagrams the transport did not take: for a connection that had ended, or on a
    /// socket error.
    pub unsent: u64,
}

/// What waits in a server end's mailboxes for a part that has not run: read by `app`, to
/// log a packer or a network half that has fallen behind. Neither has a bound of its own;
/// the crate's README, "What the parts share", says why that is accepted.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ServerBacklog {
    /// Gathered frames the packer has not taken: one a tick while it does not run.
    pub gathered: usize,
    /// Finished datagrams the network half has not taken.
    pub datagrams: usize,
}

/// The network half of a server end.
pub struct ServerNetwork<T: Transport> {
    pub(crate) transport: T,
}

impl<T: Transport> ServerNetwork<T> {
    /// One pass, at `now`, which is never earlier than the `now` of the pass before:
    /// polls the transport once and parses every datagram that poll yields (a transport
    /// bounds what one poll reads); hands inputs and events to the session and
    /// acknowledgements, receipts and messages to the packer; sends the receipts it owes
    /// and every datagram the other parts have handed it; ends the connections it or
    /// they decided to end, each end's datagrams before its `disconnect`, and ignores a
    /// second end of one connection.
    ///
    /// Returns the earliest instant, always after `now`, at which it will have something
    /// due with no datagram arriving and nothing handed to it. The instant leaves out
    /// the transport's own timers (a dial's resend, a timeout, what an impaired link
    /// holds), which `Transport` has no call for: an owner that pumps by instants of its
    /// own pumps at least every [`MAX_WAIT`](crate::thread::MAX_WAIT), as the thread
    /// does. Does nothing once [`closed`](Self::closed).
    pub fn pump(&mut self, now: Instant) -> Instant {
        todo!()
    }

    /// Whether the end is over: [`ServerSession::shutdown`] was called, or the session
    /// half or the packer was dropped, and the pass after it has ended every connection.
    /// From then the mailboxes this half reads are marked unread, as its drop would mark
    /// them, and what another part appends is freed at once.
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
    pub fn counters(&self) -> ServerNetworkCounters {
        todo!()
    }
}

/// The session half of a server end.
pub struct ServerSession {
    _private: (),
}

impl ServerSession {
    /// Appends the events since the last call, in order. It reports nothing of a
    /// connection it has reported ended, or has replaced in [`admit`](Self::admit),
    /// whatever the packer appended of it meanwhile: a `Ready`, an `Unready`, a `Cut` or
    /// a `Resync` of such a connection is dropped here, so
    /// [`ServerEvent::Disconnected`] is the last event that names a connection and a
    /// taken seat's old connection readies nothing.
    pub fn poll(&mut self, events: &mut Vec<ServerEvent>) {
        todo!()
    }

    /// The connection's player is in the session, as `player`, with `entity` its own:
    /// called once the join has applied, or at once for a connection that takes a held
    /// seat. Its input queue begins at the next tick [`inputs`](Self::inputs) is asked
    /// for, and the packer sends it `JoinAccepted` and its full frame.
    ///
    /// If another connection is admitted as `player`, that one ends with
    /// `EndReason::SeatTaken` at this call: its queue is dropped, the end is handed to
    /// the network half by this half itself, so that it is sent whatever the packer
    /// knows of either connection by then, and nothing more is reported of it but its
    /// [`ServerEvent::Disconnected`] with `Ended::Local(SeatTaken)`. Ignored for a
    /// connection this half has reported ended or has admitted.
    pub fn admit(&mut self, connection: ConnectionId, player: PlayerId, entity: StableKey) {
        todo!()
    }

    /// The inputs of `tick`: for each admitted connection, the entry its queue gives
    /// ([`InputQueue::take`](crate::input::InputQueue::take)) inserted under its player,
    /// and the packer told what was given. Called once a tick, in ascending order,
    /// before the tick runs. Fails with `InvalidInput`, inserting nothing, for a tick
    /// that is not after the last asked for.
    pub fn inputs(
        &mut self,
        tick: Tick,
        inputs: &mut BTreeMap<PlayerId, PlayerSample>,
    ) -> Result<()> {
        todo!()
    }

    /// Hands the gather of one tick to the packer, once a tick, in ascending tick order,
    /// between runs.
    pub fn gathered(&mut self, frame: StagingFrame) {
        todo!()
    }

    /// Answers a [`CutRequest`]: the documents of its regions, but for `unavailable`,
    /// are cut from the world as it stands now, between runs. Returns the tick the
    /// answer is stamped with, which this half takes from the frame last given to
    /// [`gathered`](Self::gathered) and not from the caller, so that the order of the two
    /// calls cannot be written wrong: the world is at that tick, the documents are
    /// exported there, and the caller keeps the tick with what it exports. Fails with
    /// `InvalidInput`, answering nothing, before the first `gathered`.
    ///
    /// `app` records the tick this call returns as one of the owner's "every tick that
    /// applies a join or a leave": the join's documents are exported at the tick that
    /// answers its cut, which is after the tick the join applied in.
    pub fn cut(&mut self, request: CutId, unavailable: Vec<RegionId>) -> Result<Tick> {
        todo!()
    }

    /// One document of an answered request, whenever it is made. The packer drops one
    /// that arrives after its region left, was cut again, or was replaced by a full
    /// frame; the caller is not told, and hands over every document it finishes.
    pub fn document(&mut self, request: CutId, document: Arc<RegionRelevance>) {
        todo!()
    }

    /// A document of an answered request cannot be made after all.
    pub fn refuse(&mut self, request: CutId, region: RegionId) {
        todo!()
    }

    /// Something other than relevance changed for a region from `stamp` on: see
    /// [`PackerInput::Region`](crate::pack::PackerInput::Region).
    pub fn region(&mut self, stamp: Tick, region: RegionId, change: RegionChange) {
        todo!()
    }

    /// The time scale from `from` on, for every client.
    pub fn time_scale(&mut self, from: Tick, scale: TimeScale) {
        todo!()
    }

    /// A failure the sync point stamped, for every client.
    pub fn failure(&mut self, event: AssetFailureEvent) {
        todo!()
    }

    /// Ends a connection and tells its client why: the reason goes out as its last
    /// datagrams, and [`ServerEvent::Disconnected`] follows with `Ended::Local`. Ignored
    /// for a connection that has ended.
    pub fn end(&mut self, connection: ConnectionId, reason: EndReason) {
        todo!()
    }

    /// Ends every connection with `EndReason::Left` and closes the end.
    pub fn shutdown(&mut self) {
        todo!()
    }

    /// What waits for the packer and for the network half.
    #[must_use]
    pub fn backlog(&self) -> ServerBacklog {
        todo!()
    }

    /// Whether the network half is closed or was dropped, or the packer was dropped.
    /// The events appended before that are still there: one more [`poll`](Self::poll)
    /// after this is true returns the last of them, and nothing is reported after it.
    /// From then every call that hands something over frees it at once.
    #[must_use]
    pub fn closed(&self) -> bool {
        todo!()
    }
}

/// The packer of a server end with its mailbox.
pub struct PackerTask {
    packer: Packer,
}

impl PackerTask {
    /// One pass at `now`: gives the packer everything the other parts have handed it, in
    /// the order they did, then packs, hands the datagrams and the ends to the network
    /// half and the rest to the session. Returns the instant the packer is next due
    /// ([`Packer::due`]).
    ///
    /// `now` is read by the caller immediately before the call, on the thread that makes
    /// it: a state datagram's `held` is counted to this instant, so the time a job waits
    /// in a queue after its `now` was read, and one `pack`, are read by the client as
    /// round trip. A recorded run calls this at a fixed point of its frame, with an
    /// instant of its own.
    pub fn run(&mut self, now: Instant) -> Option<Instant> {
        todo!()
    }

    /// The packer, for its counters and for a proof's reading of an interest.
    #[must_use]
    pub fn packer(&self) -> &Packer {
        todo!()
    }
}
