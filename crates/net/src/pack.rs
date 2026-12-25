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

/// How many gathered frames pass before the packer asks again for a region it holds
/// unavailable to a client: one the server could not cut a document of, one whose
/// document was refused, and one whose message did not fit. One second.
pub const CUT_RETRY_TICKS: u32 = 60;

/// The least number of gathered frames between the cuts of two full frames that a
/// connection's client asks for: five seconds, which is both the time
/// after which a client that was cut off asks and the limit of a client's hold of a
/// frame for its loads (`docs/plans/milestone-4.md`, section 1 and decision 5.2), so a
/// request made at either limit does not wait on a server that keeps its pace. A
/// `ResyncRequest` that arrives sooner after a frame the client asked for, as for a
/// second load that fails at once, waits out the rest and is never dropped. The full
/// frame of an admission or of a gather that started over is not delayed by it and does
/// not count for it: the first request after a join asks at once, as for a region whose
/// load fails a second into the session.
///
/// A frame is one the client asked for when a `ResyncRequest` was what made the
/// connection want it. A request that waits when a full gather comes is answered by the
/// gather's frame, which does not count.
pub const RESYNC_SPACING_TICKS: u32 = 300;

/// How many times the packer asks again for the cut of one full frame that could not be
/// queued as it was cut, because a document of it was refused or because it does not fit
/// a message. Each time but the last the request leaves out one region: the one refused,
/// or the one farthest from the player's own. The last time it asks for the player's own
/// region alone, which is the least a join needs; if that does not fit, the connection
/// ends with `JoinEnded`. So a frame is cut at most four times for one place, however
/// many regions a client wants and whatever they hold. A region left out stays out until
/// the frame is queued and enters afterwards as any region does, in a message of its own.
///
/// Three, since a frame over the limit by a region or two keeps the rest, and one over
/// it by more is content the server cannot send whole however it is cut: each cut is a
/// document of every region still asked for, made between the server's ticks, while the
/// connection holds one of the join budget's places.
pub const MAX_FULL_FRAME_RECUTS: u32 = 3;

/// The budget full frames are sent under (decision 5.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct JoinBudget {
    /// The fragments a second one connection is sent while it holds a place and its full
    /// frame is in flight.
    pub packets_per_second: u16,
    /// How many connections hold a place at once: have a full frame asked for or in
    /// flight, and have not outlasted the place. Places are given in the order of asking.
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
    /// Every connection's send budget: the state datagram's, and the rate of a
    /// connection's fragments outside a join place.
    pub budget: SendBudget,
    /// The join budget.
    pub join: JoinBudget,
}

/// A request for documents, unique for the packer's life.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct CutId(pub u64);

/// The packer asks for a document of each of `regions`, all cut at one tick: the tick of
/// the frame gathered last when the request is answered.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CutRequest {
    /// The request.
    pub id: CutId,
    /// The connection the documents are for.
    pub connection: ConnectionId,
    /// The regions, ascending, at least one. A full frame's begin with none left out
    /// that the client wants: the player's own region is always among them.
    pub regions: Vec<RegionId>,
    /// Whether the documents are for a full frame (a join, a resync, a gather that
    /// started over) and not for regions entering a client's relevance.
    pub full: bool,
}

/// What a packer is told, in the order it is told it.
#[derive(Clone, Debug)]
pub enum PackerInput {
    /// The transport established a connection. Nothing but the idle receipt is sent to
    /// it before [`Admit`](Self::Admit).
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
    /// took a held seat. The packer creates the connection's interest, and the
    /// connection wants a full frame from this input on. Ignored for a connection that
    /// is not established or is admitted already. If another connection is admitted as
    /// `player`, that connection is ended first with [`EndReason::SeatTaken`]: the rule
    /// of a packer driven alone, since a server end's session half sends that end itself
    /// ([`ServerSession::admit`](crate::server::ServerSession::admit)) and a second end
    /// of one connection is ignored.
    Admit {
        /// The connection.
        connection: ConnectionId,
        /// Its player.
        player: PlayerId,
        /// The player's own entity, which `JoinAccepted` names and whose region the
        /// relevance rule is measured from. Its claim, like every claim, is what the
        /// gathered frames state.
        entity: StableKey,
    },
    /// The gather of one tick, in ascending tick order. Beside its rows and its
    /// structural log the packer reads from it who has claimed what
    /// (`StagingFrame::claims`) and the `NetId` bound to each predicted spawn
    /// (`StagingFrame::binds`): a spawn's `claimed`, its `net` and its `origin` come from
    /// nowhere else. An entity the log spawned and no claim names is claimed by nobody,
    /// whatever was known of its key before, and a claim named may be the one it had
    /// (`StagingFrame::merge`).
    Gathered(StagingFrame),
    /// The answer to a [`CutRequest`]: its documents are cut at `tick`, which is the tick
    /// of the gathered frame given last. `unavailable` names the regions of the request
    /// the server holds no document for; the packer leaves them out and asks for them
    /// again after [`CUT_RETRY_TICKS`]. An answer whose tick is not that of the frame
    /// given last is void: it is counted, and the request is made again under a new id.
    /// A server end's session half stamps the tick itself
    /// ([`ServerSession::cut`](crate::server::ServerSession::cut)), so only a packer
    /// driven by hand can give a wrong one.
    Cut {
        /// The request answered.
        request: CutId,
        /// The tick of the cut.
        tick: Tick,
        /// The regions left out.
        unavailable: Vec<RegionId>,
    },
    /// One document of an answered request, cut at the answer's tick. It counts only if
    /// the connection's interest still holds its region, unopened, under the stamp it
    /// was cut at, and for a full frame's only while no later full frame was cut for the
    /// connection; any other is dropped and counted
    /// ([`PackerCounters::stale_documents`]). Nobody tells the answerer that a request
    /// was let go, so it hands over every document it finishes.
    Document {
        /// The request.
        request: CutId,
        /// The document, shared with every other connection it was cut for.
        document: Arc<RegionRelevance>,
    },
    /// A document of an answered request cannot be made after all. For a full frame the
    /// request is void and is made again without the region, as
    /// [`MAX_FULL_FRAME_RECUTS`] bounds it; for a region that was entering, the region
    /// leaves the client's relevance as any region does. Either way the region is
    /// unavailable to the client for [`CUT_RETRY_TICKS`], and one left out of a full
    /// frame until that frame is queued if that is later. Ignored, and counted, where a
    /// document of the request would be dropped.
    Refused {
        /// The request.
        request: CutId,
        /// The region.
        region: RegionId,
    },
    /// Something other than relevance changed for a region, stamped with the tick it
    /// holds from: `Assets` or, once `lactose-net-api` has it, `Mode`; or `Irrelevant`,
    /// which says the server no longer holds the region, so that it leaves every
    /// client's relevance. The packer keeps each region's last `Assets` and last `Mode`
    /// with their stamps. To a client whose interest holds the region under a stamp
    /// before the change's, the change is queued at once if the message that carries the
    /// region's document (its `Relevant`, or the connection's full frame) has been
    /// queued, and otherwise waits and is queued directly behind that message, the last
    /// `Assets` and the last `Mode` alone of several that wait. To a client whose
    /// interest holds the region under the change's stamp or a later one it is not sent:
    /// the document holds it. A `Relevant` is ignored and counted: relevance is the
    /// packer's to decide.
    Region {
        /// The stamp.
        stamp: Tick,
        /// The region.
        region: RegionId,
        /// The change.
        change: RegionChange,
    },
    /// The time scale from a tick on, sent to every admitted client whose first full
    /// frame has been cut.
    TimeScale {
        /// The tick it holds from.
        from: Tick,
        /// The scale.
        scale: TimeScale,
    },
    /// A failure the server's sync point stamped, sent to every admitted client whose
    /// first full frame has been cut.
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
        /// When it arrived, as the network half's pass read it: what the connection's
        /// sender measures its round trip by
        /// ([`ChannelSender::receipt`](crate::channel::ChannelSender::receipt)).
        at: Instant,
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
    /// A `ResyncRequest` arrived: the connection wants a full frame, whose cut is not
    /// asked for before [`RESYNC_SPACING_TICKS`] gathered frames have passed since the
    /// cut of the last frame its client asked for. Until that cut the connection is
    /// sent its state datagrams as before. A request from a connection that wants a
    /// frame already changes nothing.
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
    /// session's record of it, once for each request that arrived.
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
    /// Documents and refusals dropped because the interest no longer held the region as
    /// it was cut, or a later full frame was cut.
    pub stale_documents: u64,
    /// Entities left unnamed for a pass because a client was named
    /// `MAX_ENTITIES_PER_CLIENT` already.
    pub over_cap: u64,
    /// Entities left unnamed for a pass because their largest send does not fit one
    /// state datagram: a registration to mend.
    pub oversize: u64,
    /// Messages that did not fit `MAX_MESSAGE_BYTES` or `MAX_EXPANDED_MESSAGE_BYTES`: a
    /// region's `Relevant` or `Assets`, which made the region unavailable to one client,
    /// or a full frame, which was cut again with fewer regions or, the player's own
    /// alone, ended its connection.
    pub too_large: u64,
    /// Connections ended because they held a place in the join budget with no progress
    /// for `UNREPORTED_STALL_SECONDS`.
    pub stalled: u64,
    /// Places in the join budget given back because a frame stood queued, sent or not,
    /// for longer than a place is held; the connection stayed, and the rest of its frame
    /// left at its send rate.
    pub places_outlasted: u64,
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

    /// The connections that hold a place in the join budget, a full frame asked for or
    /// in flight: at most [`JoinBudget::clients`], in the order their places were given.
    #[must_use]
    pub fn joining(&self) -> Vec<ConnectionId> {
        todo!()
    }

    /// The connections that want a full frame and hold no place, in the order they will
    /// be given one: the order of asking, and ascending `ConnectionId` among those one
    /// input made ask.
    #[must_use]
    pub fn waiting(&self) -> Vec<ConnectionId> {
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
