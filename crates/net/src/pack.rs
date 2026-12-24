//! The server's sender (architecture section 9.3; milestone 4's plan, decision 5.2): the
//! mirror of the gathered frames, each client's relevance set and interest, delta coding
//! against what a client acknowledged, the full frame of a join or a resync under the
//! join budget, each connection's reliable sender, and the state datagram's header.
//!
//! A [`Packer`] is a plain value with no thread, no clock and no transport: it takes
//! [`PackerInput`]s in the order they are given and, at [`pack`](Packer::pack), appends
//! what leaves. The server end ([`crate::server`]) feeds it from a mailbox and carries
//! its output to the network half and the session; a test feeds it by hand. Its rules are
//! `lactose-net-host`'s ("Interest and the packer", "What opens a region", "What leaves a
//! region before it opens"), over that crate's `ClientInterest` and `RegionInterest`,
//! which this type owns one of for each admitted connection.

use std::sync::Arc;
use std::time::Instant;

use lactose_core::{PlayerId, StableKey, Tick};
use lactose_ecs::RegionId;
use lactose_net_api::{RegionChange, RegionRelevance, StagingFrame};
use lactose_net_host::ClientInterest;
use lactose_net_host::interest::{RelevancePolicy, SendBudget};
use lactose_net_host::message::{ClientReady, EndReason, ResyncRequest};
use lactose_net_host::packet::{AckField, PacketSequence};
use lactose_net_host::transport::ConnectionId;
use lactose_sim::{AssetFailureEvent, RegionAtlas, TimeScale};

use crate::wire::{Receipt, WireSchema};

/// How many gathered frames pass before the packer asks again for a region the server
/// could not cut a document of: one second.
pub const CUT_RETRY_TICKS: u32 = 60;

/// The budget full frames are sent under (decision 5.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct JoinBudget {
    /// The fragments a second one connection is sent while its full frame is in flight.
    pub packets_per_second: u16,
    /// How many connections' full frames are asked for or in flight at once.
    pub clients: usize,
}

impl Default for JoinBudget {
    /// Sixty a second, to four at once.
    fn default() -> Self {
        Self { packets_per_second: 60, clients: 4 }
    }
}

/// What a packer is built with.
#[derive(Clone, Debug)]
pub struct PackerConfig {
    /// The wire's schema, the same value the clients hold.
    pub schema: Arc<WireSchema>,
    /// The deployment's relevance rule.
    pub policy: RelevancePolicy,
    /// Where each region sits, which the rule measures in.
    pub atlas: RegionAtlas,
    /// Every connection's send budget.
    pub budget: SendBudget,
    /// The join budget.
    pub join: JoinBudget,
}

/// A request for documents, unique for the packer's life.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct CutId(pub u64);

/// The packer asks for a document of each of `regions`, all cut at one tick of the
/// answerer's choosing.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CutRequest {
    /// The request.
    pub id: CutId,
    /// The connection the documents are for.
    pub connection: ConnectionId,
    /// The regions, ascending, at least one.
    pub regions: Vec<RegionId>,
    /// Whether the documents are for a full frame (a join or a resync) and not for
    /// regions entering a client's relevance.
    pub full: bool,
}

/// What a packer is told, in the order it is told it.
#[derive(Clone, Debug)]
pub enum PackerInput {
    /// The transport established a connection. Nothing is sent to it before
    /// [`Admit`](Self::Admit).
    Connected {
        /// The connection.
        connection: ConnectionId,
    },
    /// The connection ended. Everything kept for it is dropped, its place in the join
    /// budget is given back, and every later input that names it is ignored.
    Disconnected {
        /// The connection.
        connection: ConnectionId,
    },
    /// The connection's player is in the session: the join applied, or the connection
    /// took a held seat. The packer creates the connection's interest and asks for its
    /// full frame. Ignored for a connection that is not established or is admitted
    /// already. If another connection is admitted as `player`, that connection is ended
    /// first with [`EndReason::SeatTaken`].
    Admit {
        /// The connection.
        connection: ConnectionId,
        /// Its player.
        player: PlayerId,
        /// The player's own entity, which `JoinAccepted` names and whose region the
        /// relevance rule is measured from.
        entity: StableKey,
    },
    /// The gather of one tick, in ascending tick order.
    Gathered(StagingFrame),
    /// The answer to a [`CutRequest`]: its documents are cut at `tick`, which is the tick
    /// of the gathered frame given last. `unavailable` names the regions of the request
    /// the server holds no document for; the packer leaves them out and asks for them
    /// again after [`CUT_RETRY_TICKS`]. An answer whose tick is not that of the frame
    /// given last is void: it is counted, and the request is made again under a new id.
    Cut {
        /// The request answered.
        request: CutId,
        /// The tick of the cut.
        tick: Tick,
        /// The regions left out.
        unavailable: Vec<RegionId>,
    },
    /// One document of an answered request, cut at the answer's tick.
    Document {
        /// The request.
        request: CutId,
        /// The document, shared with every other connection it was cut for.
        document: Arc<RegionRelevance>,
    },
    /// A document of an answered request cannot be made after all. For a full frame the
    /// request is void and is made again without the region; for a region that was
    /// entering, the region leaves the client's relevance as any region does.
    Refused {
        /// The request.
        request: CutId,
        /// The region.
        region: RegionId,
    },
    /// Something other than relevance changed for a region, stamped with the tick it
    /// holds from: `Assets` or, once `lactose-net-api` has it, `Mode`, sent to every
    /// client the region is relevant to; or `Irrelevant`, which says the server no longer
    /// holds the region, so that it leaves every client's relevance. A `Relevant` is
    /// ignored and counted: relevance is the packer's to decide.
    Region {
        /// The stamp.
        stamp: Tick,
        /// The region.
        region: RegionId,
        /// The change.
        change: RegionChange,
    },
    /// The time scale from a tick on, sent to every admitted client.
    TimeScale {
        /// The tick it holds from.
        from: Tick,
        /// The scale.
        scale: TimeScale,
    },
    /// A failure the server's sync point stamped, sent to every admitted client.
    Failure(AssetFailureEvent),
    /// What the input queue gave the connection's player at one tick.
    Applied {
        /// The connection.
        connection: ConnectionId,
        /// The tick.
        tick: Tick,
        /// Whether the entry was a substitute.
        substituted: bool,
        /// The margin at that tick.
        margin: i8,
    },
    /// An input datagram arrived: its sequence, when, and the state datagrams its header
    /// acknowledges.
    InputReceived {
        /// The connection.
        connection: ConnectionId,
        /// The datagram's sequence.
        sequence: PacketSequence,
        /// When it arrived.
        at: Instant,
        /// The acknowledgement it carried.
        acks: Option<AckField>,
    },
    /// A receipt for the connection's reliable messages arrived.
    Receipt {
        /// The connection.
        connection: ConnectionId,
        /// The receipt.
        receipt: Receipt,
    },
    /// A `ClientReady` arrived.
    Ready {
        /// The connection.
        connection: ConnectionId,
        /// The message.
        ready: ClientReady,
    },
    /// A `ResyncRequest` arrived.
    Resync {
        /// The connection.
        connection: ConnectionId,
        /// The message.
        request: ResyncRequest,
    },
}

/// What a packer gives back at [`Packer::pack`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum PackerOutput {
    /// One finished datagram for the transport.
    Datagram {
        /// The connection.
        to: ConnectionId,
        /// The datagram, at most `MAX_DATAGRAM_BYTES`.
        bytes: Vec<u8>,
    },
    /// The connection is to be ended for `reason`. The packer sends it nothing more.
    End {
        /// The connection.
        connection: ConnectionId,
        /// Why.
        reason: EndReason,
    },
    /// Documents are wanted.
    Cut(CutRequest),
    /// The client acknowledged a region's current relevance: the server may let the
    /// player cross into it.
    Ready {
        /// The connection.
        connection: ConnectionId,
        /// Its player.
        player: PlayerId,
        /// The region.
        region: RegionId,
    },
    /// A region that was ready is so no longer: it left the client's relevance, or the
    /// client's interest started over at a full frame's cut.
    Unready {
        /// The connection.
        connection: ConnectionId,
        /// Its player.
        player: PlayerId,
        /// The region.
        region: RegionId,
    },
    /// The client asked for a resync, which the packer answers by itself; given for the
    /// session's record of it.
    Resync {
        /// The connection.
        connection: ConnectionId,
        /// Its player.
        player: PlayerId,
        /// The request.
        request: ResyncRequest,
    },
}

/// What a packer has counted.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct PackerCounters {
    /// State datagrams built.
    pub datagrams: u64,
    /// Fragments built, resends among them.
    pub fragments: u64,
    /// Full frames queued.
    pub full_frames: u64,
    /// Answers to a cut that were void.
    pub void_cuts: u64,
    /// Entities left unnamed for a pass because a client was named
    /// `MAX_ENTITIES_PER_CLIENT` already.
    pub over_cap: u64,
    /// Inputs ignored: for a connection that is not established, or a `Relevant` given
    /// as a region's change.
    pub ignored: u64,
}

/// The server's sender. See the module's text and the crate's README, "The packer".
pub struct Packer {
    config: PackerConfig,
}

impl Packer {
    /// A packer with no connection and an empty mirror.
    #[must_use]
    pub fn new(config: PackerConfig) -> Self {
        todo!()
    }

    /// Takes one input. Never fails: an input the packer cannot use is counted and
    /// changes nothing, and what a peer's input makes wrong ends that peer's connection
    /// at the next [`pack`](Self::pack).
    pub fn handle(&mut self, input: PackerInput) {
        todo!()
    }

    /// Appends everything that is due at `now`, which is never earlier than the `now` of
    /// the call before: for each admitted connection, at most one state datagram a send
    /// interval and the fragments its budget allows; then the requests, the readiness
    /// changes and the ends decided since the last call. Connections are served in
    /// ascending `ConnectionId` order, so the output is a function of the inputs, their
    /// order and the instants given.
    pub fn pack(&mut self, now: Instant, out: &mut Vec<PackerOutput>) {
        todo!()
    }

    /// The earliest instant at which [`pack`](Self::pack) will have something due with
    /// no further input, or `None` with no admitted connection.
    #[must_use]
    pub fn due(&self) -> Option<Instant> {
        todo!()
    }

    /// The interest of an admitted connection.
    #[must_use]
    pub fn interest(&self, connection: ConnectionId) -> Option<&ClientInterest> {
        todo!()
    }

    /// The connections whose full frame is asked for or in flight: at most
    /// [`JoinBudget::clients`], ascending.
    #[must_use]
    pub fn joining(&self) -> Vec<ConnectionId> {
        todo!()
    }

    /// The tick of the gathered frame given last.
    #[must_use]
    pub fn tick(&self) -> Option<Tick> {
        todo!()
    }

    /// What it has counted.
    #[must_use]
    pub fn counters(&self) -> PackerCounters {
        todo!()
    }
}
