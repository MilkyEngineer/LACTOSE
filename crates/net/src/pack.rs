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

mod client;
mod distance;
mod entries;
mod frames;
mod mirror;
mod state;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Instant;

use lactose_core::{ComponentKey, PlayerId, Result, StableKey, Tick};
use lactose_ecs::RegionId;
use lactose_net_api::{RegionChange, RegionRelevance, StagingFrame};
use lactose_net_host::ClientInterest;
use lactose_net_host::interest::{RelevancePolicy, SendBudget};
use lactose_net_host::message::{ClientReady, EndReason, ResyncRequest};
use lactose_net_host::packet::{AckField, PacketSequence};
use lactose_net_host::transport::ConnectionId;
use lactose_sim::{AssetFailureEvent, RegionAtlas, TimeScale};

use crate::wire::{Compressor, Receipt, ServerMessage, WireSchema};
use client::{Client, Held, HeldBack};
use mirror::Mirror;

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

/// The most datagrams one peer is sent in one pass of the thread that sends them: what
/// arrives while a socket's receive buffer is full is lost without a word, and the least of
/// the platforms' holds little more (`docs/plans/milestone-4.md`, what `net-transport`
/// settled).
pub(crate) const MAX_SENT_PER_PUMP: usize = 32;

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
    /// The replicated components an update leaves out of an entity the receiving player has
    /// not claimed (D204). A row of one is sent whenever the entity is sent whole, and from the
    /// tick the entity gains the component in each update until the client acknowledges one
    /// sent since; a change of its value alone is not sent and makes no entity due, so what a
    /// client holds of it is as old as the last send that carried it. For what a client does
    /// not read of an entity it does not predict. Empty leaves out nothing.
    ///
    /// The packer does not check the keys. The key of the schema's transform here would stop
    /// every unclaimed entity where its last whole send had it, and a key the registry does
    /// not have leaves out nothing: whoever builds the configuration from a registry refuses
    /// both.
    pub unclaimed_omits: BTreeSet<ComponentKey>,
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
    /// cut of the last frame its client asked for. The connection is sent its state
    /// datagrams until the cut is asked for, and none from there to its answer: one of the
    /// tick the frame is cut at could be staged before the frame. A request from a
    /// connection that wants a frame already changes nothing.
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

/// The ticks that divide the [`Waits`].
pub const WAIT_TICKS: [u32; 4] = [2, 4, 6, 8];

/// Waits between two sends of one entity to one client, by their length: `waits[n]` counts
/// those of at most `WAIT_TICKS[n]` ticks and of more than the one before it, and the last
/// those longer than all of them.
pub type Waits = [u64; WAIT_TICKS.len() + 1];

/// What was sent of entities at one distance from the receiving client's own, over all
/// clients.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct SendCounters {
    /// State datagrams' entities, each for every datagram it was in.
    pub sends: u64,
    /// The waits whose two sends both fell at this distance.
    pub waits: Waits,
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
    /// region's `Relevant` or `Assets`, which made the region unavailable to one client
    /// (one its channel has no room for beside what its client has not reported, too),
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
    /// Of entities the client's player has claimed.
    pub claimed: SendCounters,
    /// Of unclaimed ones within eight metres of the client's own, less the waits of
    /// [`close_in_crowd`](Self::close_in_crowd).
    pub close: SendCounters,
    /// The waits within eight metres that ended while more than sixteen unclaimed entities
    /// stood there: more than the send budget keeps at the pace the others have.
    pub close_in_crowd: Waits,
    /// Of unclaimed ones within thirty-two metres and not within eight.
    pub around: SendCounters,
    /// Of every other, those with no place to measure among them.
    pub rest: SendCounters,
}

/// The server's sender. See the module's text and the crate's README, "The packer".
pub struct Packer {
    shared: Shared,
    connections: BTreeMap<ConnectionId, Connection>,
    /// The connections with a place in the join budget, in the order they were given it.
    places: Vec<ConnectionId>,
    /// The instant of the last [`pack`](Self::pack).
    now: Option<Instant>,
}

enum Connection {
    /// Established and not admitted.
    Established,
    Admitted(Box<Client>),
    /// The packer ended it, and it is not reported disconnected yet.
    Ended,
}

/// What every connection's sender reads and writes.
struct Shared {
    config: PackerConfig,
    mirror: Mirror,
    /// How many frames were gathered: the clock of the retries and of the spacing.
    frames: u64,
    /// The time scale at the mirror's tick, and those given that hold from later ticks.
    time_scale: TimeScale,
    scales: Vec<(Tick, TimeScale)>,
    /// The time scales and the failures given with a stamp after the mirror's tick: what a
    /// connection cut its first frame at that tick is owed behind it.
    ahead: Vec<Held>,
    kept: Kept,
    /// The next place in the order of asking, and in the order of what waits behind a
    /// document.
    order: u64,
    next_cut: u64,
    /// Made for the first message.
    compressor: Option<Compressor>,
    /// A message before it is compressed. Its room is kept for the next.
    message: Vec<u8>,
    /// Each document encoded since the last gathered frame, with its region's message.
    documents: Vec<(Arc<RegionRelevance>, Arc<[u8]>)>,
    requests: Vec<CutRequest>,
    changes: Vec<PackerOutput>,
    counters: PackerCounters,
}

/// The last `Assets` and the last `Mode` of each region.
#[derive(Default)]
struct Kept(BTreeMap<RegionId, [Option<KeptChange>; 2]>);

#[derive(Clone)]
struct KeptChange {
    order: u64,
    stamp: Tick,
    /// `None` for a change that fits no message.
    bytes: Option<Arc<[u8]>>,
}

impl Kept {
    /// The changes of `region` stamped after `stamp`, in the order they were given.
    fn after(&self, region: RegionId, stamp: Tick) -> Vec<(u64, Option<Arc<[u8]>>)> {
        let kept = self.0.get(&region).into_iter().flatten().flatten();
        let mut after: Vec<_> = kept
            .filter(|kept| tick_after(kept.stamp, stamp))
            .map(|kept| (kept.order, kept.bytes.clone()))
            .collect();
        after.sort_unstable_by_key(|&(order, _)| order);
        after
    }
}

impl Shared {
    fn next_order(&mut self) -> u64 {
        self.order += 1;
        self.order
    }

    /// Asks for the documents of `regions`.
    fn request(&mut self, connection: ConnectionId, regions: Vec<RegionId>, full: bool) -> CutId {
        let id = CutId(self.next_cut);
        self.next_cut += 1;
        self.requests.push(CutRequest { id, connection, regions, full });
        id
    }

    /// The message as the channel carries it. Fails if it does not fit one.
    fn encode(&mut self, message: &ServerMessage) -> Result<Arc<[u8]>> {
        self.message.clear();
        self.config.schema.encode_message(message, &mut self.message)?;
        let compressor = self.compressor.get_or_insert_with(|| {
            Compressor::new().expect("the parameters are the library's own")
        });
        compressor.compress(&self.message)
    }

    /// The message of an entering region's document, made once for every client it was cut
    /// for.
    fn encode_document(&mut self, document: &Arc<RegionRelevance>) -> Result<Arc<[u8]>> {
        let made = self.documents.iter().find(|(of, _)| Arc::ptr_eq(of, document));
        if let Some((_, bytes)) = made {
            return Ok(Arc::clone(bytes));
        }
        let bytes = self.encode(&ServerMessage::Region {
            stamp: document.stamp,
            region: document.region,
            change: RegionChange::Relevant(RegionRelevance::clone(document)),
        })?;
        self.documents.push((Arc::clone(document), Arc::clone(&bytes)));
        Ok(bytes)
    }
}

impl Packer {
    /// A packer with no connection and an empty mirror.
    #[must_use]
    pub fn new(config: PackerConfig) -> Self {
        Self {
            shared: Shared {
                config,
                mirror: Mirror::default(),
                frames: 0,
                time_scale: TimeScale::REAL_TIME,
                scales: Vec::new(),
                ahead: Vec::new(),
                kept: Kept::default(),
                order: 0,
                next_cut: 0,
                compressor: None,
                message: Vec::new(),
                documents: Vec::new(),
                requests: Vec::new(),
                changes: Vec::new(),
                counters: PackerCounters::default(),
            },
            connections: BTreeMap::new(),
            places: Vec::new(),
            now: None,
        }
    }

    /// Takes one input. Never fails: an input the packer cannot use is counted and
    /// changes nothing, and what a peer's input makes wrong ends that peer's connection
    /// at the next [`pack`](Self::pack).
    pub fn handle(&mut self, input: PackerInput) {
        match input {
            PackerInput::Connected { connection } => {
                self.connections.entry(connection).or_insert(Connection::Established);
            }
            PackerInput::Disconnected { connection } => {
                if self.connections.remove(&connection).is_none() {
                    self.shared.counters.ignored += 1;
                }
                self.shared.requests.retain(|request| request.connection != connection);
            }
            PackerInput::Admit { connection, player, entity } => {
                self.admit(connection, player, entity);
            }
            PackerInput::Gathered(frame) => self.gathered(&frame),
            PackerInput::Cut { request, tick, unavailable } => {
                let (shared, clients) = self.split();
                match clients.into_iter().find_map(|client| client.uses(request)) {
                    Some((client, true)) => client.frame_cut(shared, request, tick, &unavailable),
                    Some((client, false)) => {
                        client.regions_cut(shared, request, tick, &unavailable);
                    }
                    // It was let go.
                    None => shared.counters.void_cuts += 1,
                }
            }
            PackerInput::Document { request, document } => {
                let (shared, clients) = self.split();
                let (region, stamp) = (document.region, document.stamp);
                let used = match clients.into_iter().find_map(|client| client.uses(request)) {
                    Some((client, true)) => client.frame_document(shared, document),
                    Some((client, false)) => {
                        let awaited = client.awaits(request, region, Some(stamp));
                        if awaited {
                            client.region_document(shared, &document);
                        }
                        awaited
                    }
                    None => false,
                };
                shared.counters.stale_documents += u64::from(!used);
            }
            PackerInput::Refused { request, region } => {
                let (shared, clients) = self.split();
                let used = match clients.into_iter().find_map(|client| client.uses(request)) {
                    Some((client, true)) => client.frame_refused(shared, region),
                    Some((client, false)) => {
                        let awaited = client.awaits(request, region, None);
                        if awaited {
                            client.region_refused(shared, region);
                        }
                        awaited
                    }
                    None => false,
                };
                shared.counters.stale_documents += u64::from(!used);
            }
            PackerInput::Region { stamp, region, change } => self.region(stamp, region, change),
            PackerInput::TimeScale { from, scale } => {
                let ahead = self.shared.mirror.tick.is_none_or(|tick| tick_after(from, tick));
                if ahead {
                    self.shared.scales.push((from, scale));
                } else {
                    self.shared.time_scale = scale;
                }
                for client in self.split().1 {
                    client.frames.correct_time_scale(from, scale);
                }
                self.tell_everyone(from, &ServerMessage::TimeScale { from, scale });
            }
            PackerInput::Failure(event) => {
                self.tell_everyone(event.tick, &ServerMessage::Failure(event));
            }
            PackerInput::Applied { connection, tick, substituted, margin } => {
                if let Some((client, _)) = self.client(connection) {
                    client.stream.applied(tick, substituted, margin);
                }
            }
            PackerInput::InputReceived { connection, sequence, at, acks } => {
                if let Some((client, _)) = self.client(connection) {
                    client.stream.heard(sequence, at);
                    if let Some(acks) = acks
                        && client.stream.acknowledged(acks)
                    {
                        client.interest.acknowledge(acks);
                    }
                }
            }
            PackerInput::Receipt { connection, at, receipt } => {
                if let Some((client, shared)) = self.client(connection) {
                    client.receipt(shared, at, &receipt);
                }
            }
            PackerInput::Ready { connection, ready } => {
                if let Some((client, shared)) = self.client(connection) {
                    client.ready(shared, ready);
                }
            }
            PackerInput::Resync { connection, request } => {
                if let Some((client, shared)) = self.client(connection) {
                    client.frames.request(shared);
                    let player = client.player();
                    shared.changes.push(PackerOutput::Resync { connection, player, request });
                }
            }
        }
        self.take_back_places();
    }

    /// Appends everything that is due at `now`, which is never earlier than the `now` of
    /// the call before: for each admitted connection, at most one state datagram a send
    /// interval and the fragments its budget allows; then the requests, the readiness
    /// changes and the ends decided since the last call. Connections are served in
    /// ascending `ConnectionId` order, so the output is a function of the inputs, their
    /// order and the instants given.
    pub fn pack(&mut self, now: Instant, out: &mut Vec<PackerOutput>) {
        self.now = Some(now);
        let (shared, clients) = self.split();
        for client in clients {
            client.keep_place(shared, now);
        }
        self.take_back_places();
        self.give_places(now);
        let (shared, clients) = self.split();
        for client in clients {
            if let Some(bytes) = client.state(shared, now) {
                out.push(PackerOutput::Datagram { to: client.connection, bytes });
            }
            client.fragments(shared, now, out);
        }
        out.extend(self.shared.requests.drain(..).map(PackerOutput::Cut));
        out.append(&mut self.shared.changes);
        for (&id, connection) in &mut self.connections {
            if let Connection::Admitted(client) = connection
                && let Some(reason) = client.end
            {
                *connection = Connection::Ended;
                out.push(PackerOutput::End { connection: id, reason });
            }
        }
        self.take_back_places();
    }

    /// The earliest instant at which [`pack`](Self::pack) will have something due with no
    /// further input: the instant of the last `pack` for what is due already, and `None`
    /// if nothing will be, as with no admitted connection, or before the first `pack`.
    #[must_use]
    pub fn due(&self) -> Option<Instant> {
        let now = self.now?;
        let shared = &self.shared;
        if !shared.requests.is_empty() || !shared.changes.is_empty() {
            return Some(now);
        }
        let is_free = self.places.len() < shared.config.join.clients;
        let due = |client: &Client| {
            let granted = || client.frames.asking().is_some() && client.may_be_asked_for(shared);
            if client.end.is_some() || client.frames.is_void() || is_free && granted() {
                return Some(now);
            }
            let due = [
                client.state_due(shared, now),
                client.fragment_due(now),
                client.frames.place_due(),
            ];
            due.into_iter().flatten().min()
        };
        self.connections
            .values()
            .filter_map(|connection| match connection {
                Connection::Admitted(client) => due(client),
                Connection::Established | Connection::Ended => None,
            })
            .min()
    }

    /// The interest of an admitted connection.
    #[must_use]
    pub fn interest(&self, connection: ConnectionId) -> Option<&ClientInterest> {
        self.admitted(connection).map(|client| &client.interest)
    }

    /// The connections that hold a place in the join budget, a full frame asked for or
    /// in flight: at most [`JoinBudget::clients`], in the order their places were given.
    #[must_use]
    pub fn joining(&self) -> Vec<ConnectionId> {
        self.places.clone()
    }

    /// The connections that want a full frame and hold no place, in the order they will
    /// be given one: the order of asking, and ascending `ConnectionId` among those one
    /// input made ask. Those that do not ask yet, for a request that came too soon or a
    /// region the server lacked, stand last. One that was sent something of the gathered
    /// frame given last is given no place before the next: whoever stands behind it goes
    /// first each time a place comes free after its tick's datagram has left, for as long as
    /// others ask. No place is held back for it, since a server that does not tick gathers no
    /// next frame and would answer no join.
    #[must_use]
    pub fn waiting(&self) -> Vec<ConnectionId> {
        let waiting = self.connections.iter().filter_map(|(&id, connection)| match connection {
            Connection::Admitted(client) => Some((client.frames.waiting()?, id)),
            Connection::Established | Connection::Ended => None,
        });
        let mut waiting: Vec<_> = waiting.collect();
        waiting.sort_unstable();
        waiting.into_iter().map(|(_, id)| id).collect()
    }

    /// The tick of the gathered frame given last.
    #[must_use]
    pub fn tick(&self) -> Option<Tick> {
        self.shared.mirror.tick
    }

    /// What it has counted.
    #[must_use]
    pub fn counters(&self) -> PackerCounters {
        self.shared.counters
    }

    /// The admitted connections in ascending order, beside what they share.
    fn split(&mut self) -> (&mut Shared, impl Iterator<Item = &mut Client>) {
        let clients = self.connections.values_mut().filter_map(|connection| match connection {
            Connection::Admitted(client) if client.end.is_none() => Some(&mut **client),
            _ => None,
        });
        (&mut self.shared, clients)
    }

    fn admitted(&self, connection: ConnectionId) -> Option<&Client> {
        match self.connections.get(&connection)? {
            Connection::Admitted(client) => Some(client),
            Connection::Established | Connection::Ended => None,
        }
    }

    /// The client an input names. One for a connection that is not established is counted;
    /// one for a connection that is not admitted, or was ended, says nothing the packer
    /// needs.
    fn client(&mut self, connection: ConnectionId) -> Option<(&mut Client, &mut Shared)> {
        match self.connections.get_mut(&connection) {
            Some(Connection::Admitted(client)) if client.end.is_none() => {
                Some((client, &mut self.shared))
            }
            Some(_) => None,
            None => {
                self.shared.counters.ignored += 1;
                None
            }
        }
    }

    fn admit(&mut self, connection: ConnectionId, player: PlayerId, entity: StableKey) {
        match self.connections.get(&connection) {
            Some(Connection::Established) => {}
            Some(_) => return,
            None => {
                self.shared.counters.ignored += 1;
                return;
            }
        }
        for client in self.split().1.filter(|client| client.player() == player) {
            client.end(EndReason::SeatTaken);
        }
        let mut client = Client::new(&self.shared, connection, player, entity);
        client.frames.admit(self.shared.next_order());
        self.connections.insert(connection, Connection::Admitted(Box::new(client)));
    }

    fn gathered(&mut self, frame: &StagingFrame) {
        let tick = frame.tick;
        let shared = &mut self.shared;
        shared.frames += 1;
        shared.documents.clear();
        let absorbed = shared.mirror.absorb(frame, &shared.config);
        while let Some(at) = shared.scales.iter().position(|&(from, _)| !tick_after(from, tick)) {
            shared.time_scale = shared.scales.remove(at).1;
        }
        shared.ahead.retain(|held| tick_after(held.stamp, tick));
        let (shared, clients) = self.split();
        for client in clients {
            client.stream.gathered(tick);
            client.find_own(shared);
            if frame.full {
                client.asked.clear();
                client.frames.regather(shared);
            } else if client.frames.is_cut() && !client.frames.is_stale() {
                client.absorb(&shared.mirror, &absorbed, tick);
            }
            client.frames.come_due(shared);
            client.relevance(shared, tick);
        }
    }

    fn region(&mut self, stamp: Tick, region: RegionId, change: RegionChange) {
        let kind = match change {
            RegionChange::Relevant(_) => {
                self.shared.counters.ignored += 1;
                return;
            }
            RegionChange::Irrelevant => {
                self.shared.kept.0.remove(&region);
                let order = self.shared.next_order();
                let (shared, clients) = self.split();
                for client in clients {
                    client.make_unavailable(shared, region);
                    let held = Held { order, stamp, what: HeldBack::Leave(region) };
                    if client.frames.hold_back(held).is_err() {
                        client.drop_region(shared, region, stamp);
                    }
                }
                return;
            }
            RegionChange::Assets(_) => 0,
            RegionChange::Mode(_) => 1,
        };
        let order = self.shared.next_order();
        let bytes = self.shared.encode(&ServerMessage::Region { stamp, region, change }).ok();
        self.shared.kept.0.entry(region).or_default()[kind] =
            Some(KeptChange { order, stamp, bytes: bytes.clone() });
        let (shared, clients) = self.split();
        for client in clients {
            if client.takes_change(region, stamp) {
                client.region_changed(shared, region, stamp, bytes.clone());
            }
        }
    }

    /// Queues one message, stamped `stamp`, to each connection whose first full frame was
    /// cut, or behind the frame that is cut and not queued unless the frame holds it.
    fn tell_everyone(&mut self, stamp: Tick, message: &ServerMessage) {
        let bytes = self.shared.encode(message).expect("a message of a few bytes");
        let order = self.shared.next_order();
        let held = Held { order, stamp, what: HeldBack::Message(Arc::clone(&bytes)) };
        if self.shared.mirror.tick.is_none_or(|tick| tick_after(stamp, tick)) {
            self.shared.ahead.push(held.clone());
        }
        for client in self.split().1.filter(|client| client.frames.is_cut()) {
            if client.frames.hold_back(held.clone()).is_err() {
                client.send(Arc::clone(&bytes));
            }
        }
    }

    /// Takes back the places whose frames were delivered, given up or ended.
    fn take_back_places(&mut self) {
        let connections = &self.connections;
        self.places.retain(|id| match connections.get(id) {
            Some(Connection::Admitted(client)) => client.end.is_none() && client.frames.has_place(),
            _ => false,
        });
    }

    /// Gives the free places to those that ask and can be cut a frame of the present tick, in
    /// the order of asking.
    fn give_places(&mut self, now: Instant) {
        while self.places.len() < self.shared.config.join.clients {
            let (shared, clients) = self.split();
            let first = clients
                .filter(|client| client.may_be_asked_for(shared))
                .filter_map(|client| Some((client.frames.asking()?, client)))
                .min_by_key(|&(order, _)| order);
            let Some((_, client)) = first else { return };
            client.take_place(shared, now);
            let connection = client.connection;
            self.places.push(connection);
        }
    }
}

/// Whether `tick` is after `than`, on a counter that wraps.
const fn tick_after(tick: Tick, than: Tick) -> bool {
    let distance = tick.0.wrapping_sub(than.0);
    distance != 0 && distance < 1 << 31
}
