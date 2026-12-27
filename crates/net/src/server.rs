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

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lactose_core::{Error, ErrorKind, PlayerId, Result, StableKey, Tick};
use lactose_ecs::RegionId;
use lactose_net_api::{RegionChange, RegionRelevance, StagingFrame};
use lactose_net_host::message::{EndReason, ResyncRequest};
use lactose_net_host::transport::{
    ConnectionId, MAX_DATAGRAM_BYTES, PlayerKey, Transport, TransportEvent,
};
use lactose_net_host::wire::{CLOSE_REPEATS, IDLE_RECEIPT_MILLIS, RECEIPT_INTERVAL_MILLIS};
use lactose_sim::{AssetFailureEvent, PlayerSample, TimeScale};

use crate::Ended;
use crate::channel::{ChannelReceiver, Direction};
use crate::input::InputQueue;
use crate::mailbox::Mailbox;
use crate::pack::{
    CutId, CutRequest, MAX_SENT_PER_PUMP, Packer, PackerConfig, PackerInput, PackerOutput,
};
use crate::thread::MAX_WAIT;
use crate::wire::{
    ClientMessage, FromClient, InputDatagram, encode_end, encode_receipt, parse_from_client,
};

/// What the three parts share: a mailbox to each, and nothing else.
struct Shared {
    to_session: Mailbox<ToSession>,
    to_packer: Mailbox<PackerInput>,
    to_network: Mailbox<ToNetwork>,
}

/// What the other parts hand the session half.
enum ToSession {
    Event(ServerEvent),
    /// The samples of an input datagram, which the network half has parsed.
    Input {
        connection: ConnectionId,
        input: InputDatagram,
    },
}

/// What the other parts hand the network half.
enum ToNetwork {
    Datagram { to: ConnectionId, bytes: Vec<u8> },
    End { connection: ConnectionId, reason: EndReason },
    Shutdown,
}

/// A server end over `transport`. Fails with `InvalidData` for a budget of no packets a
/// second or of more bytes a packet than a datagram holds, and a join budget of no
/// client.
pub fn server<T: Transport>(
    transport: T,
    config: PackerConfig,
) -> Result<(ServerNetwork<T>, ServerSession, PackerTask)> {
    let invalid = |what| Err(Error::new(ErrorKind::InvalidData, what));
    if config.budget.packets_per_second == 0 {
        return invalid("a send budget of no packets a second sends nothing");
    }
    if config.budget.bytes_per_packet as usize > MAX_DATAGRAM_BYTES {
        return invalid("a send budget's packet is larger than a datagram");
    }
    if config.join.clients == 0 {
        return invalid("a join budget of no client admits nobody");
    }
    let shared = Arc::new(Shared {
        to_session: Mailbox::new(),
        to_packer: Mailbox::new(),
        to_network: Mailbox::new(),
    });
    let network = ServerNetwork {
        transport,
        shared: Arc::clone(&shared),
        peers: BTreeMap::new(),
        closed: false,
        counters: ServerNetworkCounters::default(),
    };
    let session = ServerSession {
        shared: Arc::clone(&shared),
        live: BTreeMap::new(),
        waiting: Vec::new(),
        asked: None,
        tick: None,
    };
    Ok((network, session, PackerTask { packer: Packer::new(config), shared }))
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
    /// Datagrams that did not leave: the transport did not take one, on a socket error, or
    /// it was for a connection that had ended or that ended before a pass came to it.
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
    shared: Arc<Shared>,
    /// The connections the transport holds and nobody has ended.
    peers: BTreeMap<ConnectionId, Peer>,
    closed: bool,
    counters: ServerNetworkCounters,
}

/// What the network half keeps of one connection.
struct Peer {
    receiver: ChannelReceiver,
    /// What the packer made and no pass has sent.
    outgoing: VecDeque<Vec<u8>>,
    last_receipt: Option<Instant>,
    /// When it was last sent a datagram: at first, when it connected.
    last_sent: Instant,
    /// Why it ends in this pass: the first reason given.
    ending: Option<EndReason>,
}

const RECEIPT_INTERVAL: Duration = Duration::from_millis(RECEIPT_INTERVAL_MILLIS);
const IDLE_RECEIPT: Duration = Duration::from_millis(IDLE_RECEIPT_MILLIS);

impl Peer {
    fn new(now: Instant) -> Self {
        Self {
            receiver: ChannelReceiver::new(Direction::ToServer),
            outgoing: VecDeque::new(),
            last_receipt: None,
            last_sent: now,
            ending: None,
        }
    }

    fn end(&mut self, reason: EndReason) {
        self.ending.get_or_insert(reason);
    }

    /// When the receipt it owes may be sent.
    fn receipt_due(&self) -> Option<Instant> {
        let from = self.last_receipt.map_or(self.last_sent, |last| last + RECEIPT_INTERVAL);
        self.receiver.owes_receipt().then_some(from)
    }

    /// The next instant that it has something due, once it was served at `now`.
    fn due(&self, now: Instant) -> Instant {
        let rest = (!self.outgoing.is_empty()).then_some(now + MAX_WAIT);
        let earlier = [self.receipt_due(), self.receiver.expires(), rest];
        earlier.into_iter().flatten().fold(self.last_sent + IDLE_RECEIPT, Instant::min)
    }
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
        let mut due = now + IDLE_RECEIPT;
        if self.closed {
            return due;
        }
        let mut events = Vec::new();
        self.transport.poll(now, &mut events);
        for event in events {
            self.event(now, event);
        }
        for (&connection, peer) in &mut self.peers {
            take_messages(connection, peer, &self.shared.to_packer);
            if peer.receiver.expired(now) {
                peer.end(EndReason::Protocol);
            }
        }
        // Read before the mailbox is taken: what a part appended before it was dropped is
        // there for this pass.
        let mut is_over = !self.shared.to_session.is_read() || !self.shared.to_packer.is_read();
        #[cfg(test)]
        tests::between_the_look_and_the_take();
        for entry in self.shared.to_network.take() {
            match entry {
                ToNetwork::Datagram { to, bytes } => match self.peers.get_mut(&to) {
                    Some(peer) => peer.outgoing.push_back(bytes),
                    None => self.counters.unsent += 1,
                },
                ToNetwork::End { connection, reason } => {
                    if let Some(peer) = self.peers.get_mut(&connection) {
                        peer.end(reason);
                    }
                }
                ToNetwork::Shutdown => is_over = true,
            }
        }
        let connections: Vec<ConnectionId> = self.peers.keys().copied().collect();
        for connection in connections {
            let peer = self.peers.get_mut(&connection).expect("a peer");
            if is_over {
                peer.end(EndReason::Left);
            }
            serve(now, connection, peer, &mut self.transport, &mut self.counters);
            if let Some(reason) = peer.ending {
                self.counters.protocol_ends += u64::from(reason == EndReason::Protocol);
                self.transport.disconnect(connection);
                self.over(connection, Ended::Local(reason));
            } else {
                due = due.min(peer.due(now));
            }
        }
        if is_over {
            self.closed = true;
            self.shared.to_network.close();
        }
        due.max(now + Duration::from_nanos(1))
    }

    /// Whether the end is over: [`ServerSession::shutdown`] was called, or the session
    /// half or the packer was dropped, and the pass after it has ended every connection.
    /// From then the mailboxes this half reads are marked unread, as its drop would mark
    /// them, and what another part appends is freed at once.
    #[must_use]
    pub fn closed(&self) -> bool {
        self.closed
    }

    /// The transport, for its statistics.
    #[must_use]
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// What it has counted.
    #[must_use]
    pub fn counters(&self) -> ServerNetworkCounters {
        self.counters
    }
}

impl<T: Transport> ServerNetwork<T> {
    fn event(&mut self, now: Instant, event: TransportEvent) {
        match event {
            TransportEvent::Connected(connection) => {
                // One whose close the same poll yields has no key any more, and is
                // reported to nobody.
                let Some(key) = self.transport.player_key(connection) else {
                    return self.transport.disconnect(connection);
                };
                self.peers.insert(connection, Peer::new(now));
                // The packer's first: an `Admit` follows the session's.
                self.shared.to_packer.push(PackerInput::Connected { connection });
                let event = ServerEvent::Connected { connection, key };
                self.shared.to_session.push(ToSession::Event(event));
            }
            TransportEvent::Received(datagram) => {
                self.datagram(now, datagram.connection, datagram.payload());
            }
            TransportEvent::Disconnected { connection, reason } => {
                // Unknown for one this half ended, which was reported then.
                if self.peers.contains_key(&connection) {
                    self.over(connection, Ended::Transport(reason));
                }
            }
        }
    }

    fn datagram(&mut self, now: Instant, connection: ConnectionId, bytes: &[u8]) {
        let Some(peer) = self.peers.get_mut(&connection) else { return };
        let input = match parse_from_client(bytes) {
            Err(_) => {
                self.counters.malformed += 1;
                return;
            }
            Ok(FromClient::End(reason)) => {
                self.transport.disconnect(connection);
                return self.over(connection, Ended::Peer(reason));
            }
            Ok(FromClient::Fragment(fragment)) => {
                if peer.receiver.fragment(now, fragment).is_err() {
                    peer.end(EndReason::Protocol);
                }
                return;
            }
            Ok(FromClient::Receipt(receipt)) => {
                PackerInput::Receipt { connection, at: now, receipt }
            }
            // The session has the samples and the packer the acknowledgement, each counted
            // in its own mailbox. The samples go first: one the packer acknowledges is there
            // for the tick after.
            Ok(FromClient::Input(input)) => {
                let header = input.header;
                let samples = ToSession::Input { connection, input };
                if !self.shared.to_session.push_from(connection, samples) {
                    self.counters.overflowed += 1;
                }
                PackerInput::InputReceived {
                    connection,
                    sequence: header.sequence,
                    at: now,
                    acks: header.ack,
                }
            }
        };
        if !self.shared.to_packer.push_from(connection, input) {
            self.counters.overflowed += 1;
        }
    }

    /// The connection is over: the last this half says of it, to either part. What the packer
    /// made for it and no pass has sent is counted unsent.
    fn over(&mut self, connection: ConnectionId, ended: Ended) {
        if let Some(peer) = self.peers.remove(&connection) {
            self.counters.unsent += peer.outgoing.len() as u64;
        }
        self.shared.to_packer.push(PackerInput::Disconnected { connection });
        let event = ServerEvent::Disconnected { connection, ended };
        self.shared.to_session.push(ToSession::Event(event));
    }
}

/// Hands the packer the messages that are whole, as far as its mailbox has room for the
/// connection's: one that is not taken stays unreported and is lost by nobody.
fn take_messages(connection: ConnectionId, peer: &mut Peer, to_packer: &Mailbox<PackerInput>) {
    while peer.ending.is_none() && to_packer.has_room(connection) {
        let Some((_, bytes)) = peer.receiver.take() else { return };
        let input = match ClientMessage::parse(&bytes) {
            Ok(ClientMessage::Ready(ready)) => PackerInput::Ready { connection, ready },
            Ok(ClientMessage::Resync(request)) => PackerInput::Resync { connection, request },
            Err(_) => return peer.end(EndReason::Protocol),
        };
        let taken = to_packer.push_from(connection, input);
        debug_assert!(taken, "this half alone appends a connection's");
    }
}

/// Sends one peer what is due to it, at most [`MAX_SENT_PER_PUMP`] datagrams: the receipt
/// it is owed, what the packer made in its order, and, if the connection ends, the reason
/// alone behind that, for which the room is always kept.
fn serve<T: Transport>(
    now: Instant,
    connection: ConnectionId,
    peer: &mut Peer,
    transport: &mut T,
    counters: &mut ServerNetworkCounters,
) {
    let mut send = |bytes: &[u8]| {
        counters.unsent += u64::from(transport.send(connection, bytes).is_err());
    };
    let receipt = |peer: &mut Peer, send: &mut dyn FnMut(&[u8])| {
        let mut bytes = Vec::new();
        encode_receipt(&peer.receiver.receipt(), &mut bytes).expect("a receiver's own receipt");
        send(&bytes);
        peer.receiver.receipt_sent();
        (peer.last_receipt, peer.last_sent) = (Some(now), now);
    };
    let is_over = peer.ending.is_some();
    if !is_over && peer.receipt_due().is_some_and(|due| now >= due) {
        receipt(peer, &mut send);
    }
    let most = (MAX_SENT_PER_PUMP - CLOSE_REPEATS - 1).min(peer.outgoing.len());
    for bytes in peer.outgoing.drain(..most) {
        send(&bytes);
        peer.last_sent = now;
    }
    if let Some(reason) = peer.ending {
        let mut bytes = Vec::new();
        encode_end(reason, &mut bytes);
        for _ in 0..CLOSE_REPEATS {
            send(&bytes);
        }
    } else if now >= peer.last_sent + IDLE_RECEIPT {
        receipt(peer, &mut send);
    }
}

impl<T: Transport> Drop for ServerNetwork<T> {
    fn drop(&mut self) {
        self.shared.to_network.close();
    }
}

/// The session half of a server end.
pub struct ServerSession {
    shared: Arc<Shared>,
    /// The connections reported and not reported ended.
    live: BTreeMap<ConnectionId, Seat>,
    /// The events [`inputs`](Self::inputs) found among the samples, for the next
    /// [`poll`](Self::poll).
    waiting: Vec<ServerEvent>,
    /// The tick [`inputs`](Self::inputs) was last asked for.
    asked: Option<Tick>,
    /// The tick of the frame last given to [`gathered`](Self::gathered).
    tick: Option<Tick>,
}

/// Whose a reported connection is.
enum Seat {
    /// Nobody's yet.
    Waiting,
    /// A player's, with the samples of the ticks to come: no queue before the first tick is
    /// asked for.
    Of(PlayerId, Option<Box<InputQueue>>),
    /// Another connection took it.
    Taken,
}

impl ServerSession {
    /// Appends the events since the last call, in order. It reports nothing of a
    /// connection it has reported ended, or has replaced in [`admit`](Self::admit),
    /// whatever the packer appended of it meanwhile: a `Ready`, an `Unready`, a `Cut` or
    /// a `Resync` of such a connection is dropped here, so
    /// [`ServerEvent::Disconnected`] is the last event that names a connection and a
    /// taken seat's old connection readies nothing. An `admit` made while the events of a
    /// call are read takes back none of them: what they say of the old connection behind
    /// the event that led to it was reported before.
    ///
    /// A connection that is over by the first call that would report it is not reported at
    /// all, so that no seat is given to one whose end this half has by then: every connection
    /// a call reports made can be admitted until the next call. One that ends after the call
    /// still takes the seat it is admitted to, and is reported over by a later one.
    pub fn poll(&mut self, events: &mut Vec<ServerEvent>) {
        // Read before the mailbox is taken: what was appended before the end closed is there.
        let last = self.closed();
        #[cfg(test)]
        tests::between_the_look_and_the_take();
        let from = events.len();
        self.take();
        for event in std::mem::take(&mut self.waiting) {
            let Some(event) = self.event(event) else { continue };
            if let ServerEvent::Disconnected { connection: over, .. } = &event {
                let made = events[from..].iter().position(|event| match event {
                    ServerEvent::Connected { connection, .. } => connection == over,
                    _ => false,
                });
                if let Some(made) = made {
                    events.remove(from + made);
                    continue;
                }
            }
            events.push(event);
        }
        if last {
            // Nothing is reported after this call, and what is appended is freed.
            self.shared.to_session.close();
        }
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
        if self.closed() || !matches!(self.live.get(&connection), Some(Seat::Waiting)) {
            return;
        }
        let held = self
            .live
            .iter_mut()
            .find(|(_, seat)| matches!(seat, Seat::Of(holder, _) if *holder == player));
        if let Some((&old, seat)) = held {
            *seat = Seat::Taken;
            let reason = EndReason::SeatTaken;
            self.shared.to_network.push(ToNetwork::End { connection: old, reason });
        }
        let next = self.asked.map(|asked| Tick(asked.0.wrapping_add(1)));
        self.live
            .insert(connection, Seat::Of(player, next.map(|next| Box::new(InputQueue::new(next)))));
        self.hand(PackerInput::Admit { connection, player, entity });
    }

    /// The inputs of `tick`: for each admitted connection, the entry its queue gives
    /// ([`InputQueue::take`](crate::input::InputQueue::take)) inserted under its player,
    /// and the packer told what was given. Called once a tick, in ascending order,
    /// before the tick runs. Fails with `InvalidData`, inserting nothing, for a tick
    /// that is not after the last asked for.
    pub fn inputs(
        &mut self,
        tick: Tick,
        inputs: &mut BTreeMap<PlayerId, PlayerSample>,
    ) -> Result<()> {
        if self.asked.is_some_and(|asked| tick.0.wrapping_sub(asked.0) as i32 <= 0) {
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!("the inputs of {tick:?} were asked for after those of {:?}", self.asked),
            ));
        }
        self.asked = Some(tick);
        for seat in self.live.values_mut() {
            if let Seat::Of(_, queue @ None) = seat {
                *queue = Some(Box::new(InputQueue::new(tick)));
            }
        }
        self.take();
        let mut applied = Vec::new();
        for (&connection, seat) in &mut self.live {
            let Seat::Of(player, Some(queue)) = seat else { continue };
            let taken = queue.take(tick).expect("a queue is asked for no tick this half was not");
            let Some(taken) = taken else { continue };
            applied.push(PackerInput::Applied {
                connection,
                tick,
                substituted: taken.sample.substituted,
                margin: taken.margin,
            });
            inputs.insert(*player, taken.sample);
        }
        if !self.closed() {
            self.shared.to_packer.append(applied);
        }
        Ok(())
    }

    /// Hands the gather of one tick to the packer, once a tick, in ascending tick order,
    /// between runs.
    pub fn gathered(&mut self, frame: StagingFrame) {
        self.tick = Some(frame.tick);
        self.hand(PackerInput::Gathered(frame));
    }

    /// Answers a [`CutRequest`]: the documents of its regions, but for `unavailable`,
    /// are cut from the world as it stands now, between runs. Returns the tick the
    /// answer is stamped with, which this half takes from the frame last given to
    /// [`gathered`](Self::gathered) and not from the caller, so that the order of the two
    /// calls cannot be written wrong: the world is at that tick, the documents are
    /// exported there, and the caller keeps the tick with what it exports. Fails with
    /// `InvalidData`, answering nothing, before the first `gathered`.
    ///
    /// `app` records the tick this call returns as one of the owner's "every tick that
    /// applies a join or a leave": the join's documents are exported at the tick that
    /// answers its cut, which is after the tick the join applied in.
    pub fn cut(&mut self, request: CutId, unavailable: Vec<RegionId>) -> Result<Tick> {
        let tick = self.tick.ok_or_else(|| {
            Error::new(ErrorKind::InvalidData, "a cut is answered before the first gathered frame")
        })?;
        self.hand(PackerInput::Cut { request, tick, unavailable });
        Ok(tick)
    }

    /// One document of an answered request, whenever it is made. The packer drops one
    /// that arrives after its region left, was cut again, or was replaced by a full
    /// frame; the caller is not told, and hands over every document it finishes.
    pub fn document(&mut self, request: CutId, document: Arc<RegionRelevance>) {
        self.hand(PackerInput::Document { request, document });
    }

    /// A document of an answered request cannot be made after all.
    pub fn refuse(&mut self, request: CutId, region: RegionId) {
        self.hand(PackerInput::Refused { request, region });
    }

    /// Something other than relevance changed for a region from `stamp` on: see
    /// [`PackerInput::Region`](crate::pack::PackerInput::Region).
    pub fn region(&mut self, stamp: Tick, region: RegionId, change: RegionChange) {
        self.hand(PackerInput::Region { stamp, region, change });
    }

    /// The time scale from `from` on, for every client.
    pub fn time_scale(&mut self, from: Tick, scale: TimeScale) {
        self.hand(PackerInput::TimeScale { from, scale });
    }

    /// A failure the sync point stamped, for every client.
    pub fn failure(&mut self, event: AssetFailureEvent) {
        self.hand(PackerInput::Failure(event));
    }

    /// Ends a connection and tells its client why: the reason goes out as its last
    /// datagrams, and [`ServerEvent::Disconnected`] follows with `Ended::Local`. Ignored
    /// for a connection that has ended.
    pub fn end(&mut self, connection: ConnectionId, reason: EndReason) {
        if matches!(self.live.get(&connection), Some(Seat::Waiting | Seat::Of(..))) {
            self.shared.to_network.push(ToNetwork::End { connection, reason });
        }
    }

    /// Ends every connection with `EndReason::Left` and closes the end.
    pub fn shutdown(&mut self) {
        self.shared.to_network.push(ToNetwork::Shutdown);
    }

    /// What waits for the packer and for the network half.
    #[must_use]
    pub fn backlog(&self) -> ServerBacklog {
        let is_frame = |input: &PackerInput| matches!(input, PackerInput::Gathered(_));
        let is_datagram = |entry: &ToNetwork| matches!(entry, ToNetwork::Datagram { .. });
        ServerBacklog {
            gathered: self.shared.to_packer.count(is_frame),
            datagrams: self.shared.to_network.count(is_datagram),
        }
    }

    /// Whether the network half is closed or was dropped, or the packer was dropped.
    /// The events appended before that are still there: one more [`poll`](Self::poll)
    /// after this is true returns the last of them, and nothing is reported after it.
    /// From then every call that hands something over frees it at once.
    #[must_use]
    pub fn closed(&self) -> bool {
        !self.shared.to_network.is_read() || !self.shared.to_packer.is_read()
    }
}

impl ServerSession {
    /// Takes the mailbox: each datagram's samples to the queue of its connection, if that is
    /// admitted, and the events in their order to the ones that wait to be reported.
    fn take(&mut self) {
        for entry in self.shared.to_session.take() {
            match entry {
                ToSession::Event(event) => self.waiting.push(event),
                ToSession::Input { connection, input } => {
                    if let Some(Seat::Of(_, Some(queue))) = self.live.get_mut(&connection) {
                        queue.receive(&input);
                    }
                }
            }
        }
    }

    /// Hands the packer an input, or frees it if the end is closed.
    fn hand(&self, input: PackerInput) {
        if !self.closed() {
            self.shared.to_packer.push(input);
        }
    }

    /// What of `event` is reported.
    fn event(&mut self, event: ServerEvent) -> Option<ServerEvent> {
        let connection = match &event {
            ServerEvent::Connected { connection, .. } => {
                if let Entry::Vacant(entry) = self.live.entry(*connection) {
                    entry.insert(Seat::Waiting);
                }
                return Some(event);
            }
            ServerEvent::Disconnected { connection, ended } => {
                let connection = *connection;
                // A seat this half gave away ended for that, whatever ended it first.
                let ended = match self.live.remove(&connection)? {
                    Seat::Taken => Ended::Local(EndReason::SeatTaken),
                    Seat::Waiting | Seat::Of(..) => *ended,
                };
                return Some(ServerEvent::Disconnected { connection, ended });
            }
            ServerEvent::Cut(request) => request.connection,
            ServerEvent::Ready { connection, .. }
            | ServerEvent::Unready { connection, .. }
            | ServerEvent::Resync { connection, .. } => *connection,
        };
        matches!(self.live.get(&connection), Some(Seat::Of(..))).then_some(event)
    }
}

impl Drop for ServerSession {
    fn drop(&mut self) {
        self.shared.to_session.close();
    }
}

/// The packer of a server end with its mailbox.
pub struct PackerTask {
    packer: Packer,
    shared: Arc<Shared>,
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
        self.take();
        self.give(now)
    }

    /// Gives the packer everything the other parts have handed it.
    fn take(&mut self) {
        for input in self.shared.to_packer.take() {
            self.packer.handle(input);
        }
    }

    /// Packs, and hands the other parts what comes of it.
    fn give(&mut self, now: Instant) -> Option<Instant> {
        let mut out = Vec::new();
        self.packer.pack(now, &mut out);
        let (mut to_network, mut to_session) = (Vec::new(), Vec::new());
        for output in out {
            match output {
                PackerOutput::Datagram { to, bytes } => {
                    to_network.push(ToNetwork::Datagram { to, bytes });
                }
                PackerOutput::End { connection, reason } => {
                    to_network.push(ToNetwork::End { connection, reason });
                }
                PackerOutput::Cut(request) => to_session.push(ServerEvent::Cut(request)),
                PackerOutput::Ready { connection, player, region } => {
                    to_session.push(ServerEvent::Ready { connection, player, region });
                }
                PackerOutput::Unready { connection, player, region } => {
                    to_session.push(ServerEvent::Unready { connection, player, region });
                }
                PackerOutput::Resync { connection, player, request } => {
                    to_session.push(ServerEvent::Resync { connection, player, request });
                }
            }
        }
        self.shared.to_network.append(to_network);
        self.shared.to_session.append(to_session.into_iter().map(ToSession::Event).collect());
        self.packer.due()
    }

    /// The packer, for its counters and for a proof's reading of an interest.
    #[must_use]
    pub fn packer(&self) -> &Packer {
        &self.packer
    }
}

impl Drop for PackerTask {
    fn drop(&mut self) {
        self.shared.to_packer.close();
    }
}

#[cfg(test)]
mod tests;
