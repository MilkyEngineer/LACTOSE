//! The three parts over the loopback: first from one thread, at instants the test gives, with
//! every interleaving that has a name made by the order of the calls; then on their threads.
//!
//! Under Miri nothing is answered that would be compressed: zstd is a C library.

mod inputs;
mod threads;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Barrier;
use std::thread;

use lactose_core::PlayerId;
use lactose_ecs::{LogEntry, StructuralChange};
use lactose_input::PlayerInput;
use lactose_net_host::Handshake;
use lactose_net_host::handshake::{BoundaryBuildId, CookedDataHash, ProtocolHash};
use lactose_net_host::interest::{RelevancePolicy, SendBudget};
use lactose_net_host::message::{ClientReady, ResyncReason};
use lactose_net_host::packet::{AckField, PacketSequence, TickHeader};
use lactose_net_host::transport::DisconnectReason;
use lactose_net_host::wire::{
    FRAGMENT_PAYLOAD_BYTES, MAX_QUEUED_DATAGRAMS_PER_CONNECTION, PARTIAL_MESSAGE_SECONDS,
};

use super::*;
use crate::channel::ChannelSender;
use crate::pack::JoinBudget;
use crate::pack::tests::hand::{R1, R2, count, key, relevance, row, schema};
use crate::random::{SeededEntropy, player_key};
use crate::transport::{LoopbackClient, LoopbackConfig, LoopbackDialer, LoopbackServer};
use crate::wire::{
    Fragment, FromServer, InputDatagram, Receipt, ServerMessage, WireSchema, encode_fragment,
    encode_input, expand,
};

const HANDSHAKE: Handshake =
    Handshake { protocol: ProtocolHash(1), build: BoundaryBuildId(2), cooked: CookedDataHash(3) };

/// The server, as a client's transport names it.
const THE_SERVER: ConnectionId = ConnectionId(1);

fn config() -> PackerConfig {
    PackerConfig {
        schema: schema(),
        policy: RelevancePolicy { radius: 8 },
        atlas: row(&[R1, R2]),
        budget: SendBudget { packets_per_second: 60, ..SendBudget::default() },
        join: JoinBudget::default(),
        unclaimed_omits: BTreeSet::new(),
    }
}

fn player(n: u64) -> PlayerId {
    PlayerId(u32::try_from(n).expect("small"))
}

fn loopback() -> (LoopbackServer, LoopbackDialer) {
    LoopbackServer::new(LoopbackConfig { handshake: HANDSHAKE, connections: 40 })
}

thread_local! {
    /// What the next pump or poll of this thread has happen between its look at whether the
    /// end is over and its take of the mailbox.
    static BETWEEN: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
}

fn between(run: impl FnOnce() + 'static) {
    BETWEEN.set(Some(Box::new(run)));
}

pub(super) fn between_the_look_and_the_take() {
    if let Some(run) = BETWEEN.take() {
        run();
    }
}

/// Waits until another thread has made `done` true.
fn until(what: &str, done: impl Fn() -> bool) {
    let began = Instant::now();
    while !done() {
        assert!(began.elapsed() < Duration::from_secs(if cfg!(miri) { 600 } else { 10 }), "{what}");
        thread::yield_now();
    }
}

/// The frame of `tick`: at tick 1 the players' entities, `key(1)` to `key(8)`, all in one
/// region, and each entity's count at every tick.
fn frame(tick: u32) -> StagingFrame {
    let mut frame = StagingFrame::new(Tick(tick));
    for n in 1..=8 {
        if tick == 1 {
            let change = StructuralChange::Spawned { key: key(n), region: R1 };
            frame.push_structural(LogEntry { tick: Tick(tick), change });
            frame.claims.insert(key(n), Some(player(n)));
        }
        let (component, bytes) = count(u64::from(tick));
        frame.push_row(R1, key(n), component, Tick(tick), &bytes);
    }
    frame.finish();
    frame
}

/// One client's end, as raw as a hostile one's.
struct Bot {
    link: LoopbackClient,
    schema: Arc<WireSchema>,
    receiver: ChannelReceiver,
    sender: ChannelSender,
    acks: Option<AckField>,
    input: PacketSequence,
    /// The datagrams of each poll, by what they were.
    states: usize,
    fragments: usize,
    receipts: Vec<Receipt>,
    messages: Vec<ServerMessage>,
    /// Each end datagram's reason.
    reasons: Vec<EndReason>,
    ended: Option<DisconnectReason>,
}

impl Bot {
    fn new(dialer: &LoopbackDialer, seed: u64) -> Self {
        let key = player_key(&mut SeededEntropy::new(seed)).expect("a seeded source");
        Self {
            link: dialer.dial(HANDSHAKE, &key.0).expect("a dial"),
            schema: schema(),
            receiver: ChannelReceiver::new(Direction::ToClient),
            sender: ChannelSender::new(Direction::ToServer),
            acks: None,
            input: PacketSequence::default(),
            states: 0,
            fragments: 0,
            receipts: Vec::new(),
            messages: Vec::new(),
            reasons: Vec::new(),
            ended: None,
        }
    }

    /// Reads everything that has arrived, and answers how many datagrams it was.
    fn hear(&mut self, now: Instant) -> usize {
        let mut events = Vec::new();
        self.link.poll(now, &mut events);
        let mut heard = 0;
        for event in events {
            let bytes = match event {
                TransportEvent::Connected(server) => {
                    assert_eq!(server, THE_SERVER);
                    continue;
                }
                TransportEvent::Disconnected { reason, .. } => {
                    self.ended = Some(reason);
                    continue;
                }
                TransportEvent::Received(datagram) => datagram.into_payload(),
            };
            heard += 1;
            match self.schema.parse_from_server(&bytes).expect("a server's datagram") {
                FromServer::State(state) => {
                    self.states += 1;
                    self.acks = Some(AckField::received(self.acks, state.header.sequence));
                }
                FromServer::Fragment(fragment) => {
                    self.fragments += 1;
                    self.receiver.fragment(now, fragment).expect("a sender's fragment");
                    while let Some((_, message)) = self.receiver.take() {
                        let message = expand(&message).expect("one frame");
                        self.messages.push(self.schema.parse_message(&message).expect("parses"));
                    }
                }
                FromServer::Receipt(receipt) => {
                    self.sender.receipt(now, &receipt, &mut Vec::new()).expect("a receipt");
                    self.receipts.push(receipt);
                }
                FromServer::End(reason) => self.reasons.push(reason),
            }
        }
        heard
    }

    fn say(&mut self, message: &ClientMessage) {
        let mut bytes = Vec::new();
        message.encode(&mut bytes);
        self.sender.queue(Arc::from(bytes)).expect("room");
    }

    fn send(&mut self, bytes: &[u8]) {
        // One that is over is refused, as any transport refuses it.
        let _ = self.link.send(THE_SERVER, bytes);
    }

    /// Sends the fragments that are due.
    fn flush(&mut self, now: Instant) {
        let mut bytes = Vec::new();
        while self.sender.next(now, &mut bytes).is_some() {
            self.send(&bytes);
            bytes.clear();
        }
    }

    fn report(&mut self) {
        let mut bytes = Vec::new();
        encode_receipt(&self.receiver.receipt(), &mut bytes).expect("a receipt");
        self.send(&bytes);
    }

    fn sample(&mut self, tick: u32) {
        self.input(tick, vec![PlayerInput::IDLE]);
    }

    /// Sends the samples of the ticks down from `tick`.
    fn input(&mut self, tick: u32, samples: Vec<PlayerInput>) {
        let header = TickHeader { sequence: self.input, tick: Tick(tick), ack: self.acks };
        self.input = self.input.next();
        let mut bytes = Vec::new();
        let datagram = InputDatagram { header, samples };
        encode_input(&datagram, &mut bytes).expect("an input datagram");
        self.send(&bytes);
    }
}

fn resync(tick: u32) -> ClientMessage {
    let reason = ResyncReason::BehindCatchUp;
    ClientMessage::Resync(ResyncRequest { tick: Tick(tick), reason })
}

/// A server end's three parts, run from one thread.
struct End {
    network: ServerNetwork<LoopbackServer>,
    session: ServerSession,
    packer: PackerTask,
    dialer: LoopbackDialer,
    now: Instant,
    tick: u32,
    events: Vec<ServerEvent>,
}

impl End {
    fn new() -> Self {
        let (transport, dialer) = loopback();
        let (network, session, packer) = server(transport, config()).expect("a server end");
        let now = Instant::now();
        Self { network, session, packer, dialer, now, tick: 0, events: Vec::new() }
    }

    fn pump(&mut self) -> Instant {
        self.network.pump(self.now)
    }

    /// What the session reports since it was last asked.
    fn poll(&mut self) -> Vec<ServerEvent> {
        let mut events = Vec::new();
        self.session.poll(&mut events);
        self.events.extend(events.iter().cloned());
        events
    }

    /// Hands over the frame of the next tick, a sixtieth of a second later.
    fn gather(&mut self) {
        self.tick += 1;
        self.now += Duration::from_secs(1) / 60;
        self.session.gathered(frame(self.tick));
    }

    /// A client connected and reported, with its connection.
    fn connect(&mut self, seed: u64) -> (Bot, ConnectionId) {
        let mut bot = Bot::new(&self.dialer, seed);
        self.pump();
        let events = self.poll();
        let [ServerEvent::Connected { connection, key }] = events[..] else {
            panic!("one connection: {events:?}");
        };
        assert_eq!(key, player_key(&mut SeededEntropy::new(seed)).expect("a key"));
        assert_eq!(bot.hear(self.now), 0);
        (bot, connection)
    }

    /// A client whose player is `n`, in the session.
    fn admit(&mut self, seed: u64, n: u64) -> (Bot, ConnectionId) {
        let (bot, connection) = self.connect(seed);
        self.session.admit(connection, player(n), key(n));
        (bot, connection)
    }

    /// Answers each request of the last poll, at the present tick.
    fn answer(&mut self, events: &[ServerEvent]) {
        for event in events {
            if let ServerEvent::Cut(request) = event {
                let tick = self.session.cut(request.id, Vec::new()).expect("a frame was given");
                assert_eq!(tick, Tick(self.tick), "the session stamps the answer");
                for &region in &request.regions {
                    self.session.document(request.id, Arc::new(relevance(region, tick.0, 0)));
                }
            }
        }
    }

    fn overflowed(&self) -> u64 {
        self.network.counters().overflowed
    }
}

/// What a message says to a bot whose connection is over.
fn over(bot: &mut Bot, now: Instant) -> (Vec<EndReason>, Option<DisconnectReason>) {
    bot.hear(now);
    (std::mem::take(&mut bot.reasons), bot.ended)
}

fn ended(connection: ConnectionId, ended: Ended) -> ServerEvent {
    ServerEvent::Disconnected { connection, ended }
}

#[test]
fn a_config_that_sends_nothing_is_refused() {
    let refused = |change: fn(&mut PackerConfig)| {
        let mut config = config();
        change(&mut config);
        let made = server(loopback().0, config);
        assert_eq!(made.err().map(|error| error.kind()), Some(ErrorKind::InvalidData));
    };
    refused(|config| config.budget.packets_per_second = 0);
    refused(|config| config.budget.bytes_per_packet = MAX_DATAGRAM_BYTES as u32 + 1);
    refused(|config| config.join.clients = 0);
    let mut most = config();
    most.budget.bytes_per_packet = MAX_DATAGRAM_BYTES as u32;
    assert!(server(loopback().0, most).is_ok());
}

/// A join, a region acknowledged, input and an end, each through every part it passes.
#[test]
#[cfg_attr(miri, ignore = "zstd")]
fn a_join_passes_through_the_three_parts() {
    let mut end = End::new();
    let (mut bot, connection) = end.admit(1, 1);
    for _ in 0..30 {
        end.gather();
        let events = end.poll();
        end.answer(&events);
        end.packer.run(end.now);
        let events = end.poll();
        end.answer(&events);
        end.packer.run(end.now);
        end.pump();
        let known = bot.messages.len();
        bot.hear(end.now);
        for message in known..bot.messages.len() {
            if let ServerMessage::Full(frame) = &bot.messages[message] {
                let stamps: Vec<_> =
                    frame.regions.iter().map(|region| (region.region, region.stamp)).collect();
                for (region, tick) in stamps {
                    bot.say(&ClientMessage::Ready(ClientReady { region, tick }));
                }
            }
        }
        bot.report();
        bot.sample(end.tick + 2);
        bot.flush(end.now);
        end.pump();
    }
    assert!(matches!(bot.messages[..], [ServerMessage::Accepted(_), ServerMessage::Full(_)]));
    assert!(bot.states > 20, "{} state datagrams", bot.states);
    assert_eq!(bot.sender.unreported(), 0, "each message is reported");
    let ready = |region| ServerEvent::Ready { connection, player: player(1), region };
    let told: Vec<_> = end.events.iter().skip(1).cloned().collect();
    assert!(matches!(told[..], [ServerEvent::Cut(_), _, _]), "{told:?}");
    assert_eq!(told[1..], [ready(R1), ready(R2)]);
    // The packer had the samples' acknowledgements: what it sent it knows to be held.
    let interest = end.packer.packer().interest(connection).expect("admitted");
    let acked = interest.entities[&key(8)].acked.expect("a frame at least");
    assert!(acked > Tick(20), "{acked:?}");
    assert_eq!(end.network.counters(), ServerNetworkCounters::default());
    assert_eq!(end.session.backlog(), ServerBacklog::default());
    end.session.end(connection, EndReason::JoinEnded);
    end.pump();
    assert_eq!(end.poll(), [ended(connection, Ended::Local(EndReason::JoinEnded))]);
    end.packer.run(end.now);
    assert!(end.packer.packer().interest(connection).is_none());
    let said = vec![EndReason::JoinEnded; CLOSE_REPEATS];
    assert_eq!(over(&mut bot, end.now), (said, Some(DisconnectReason::Remote)));
}

/// The packer has taken a client's messages when its connection ends, and says what they
/// come to after the end was reported.
#[test]
#[cfg_attr(miri, ignore = "zstd")]
fn a_ready_behind_the_end_of_its_connection_is_not_reported() {
    let mut end = End::new();
    let (mut bot, connection) = end.admit(1, 1);
    end.gather();
    end.packer.run(end.now);
    let events = end.poll();
    end.answer(&events);
    end.packer.run(end.now);
    end.pump();
    bot.hear(end.now);
    let messages = [
        ClientMessage::Ready(ClientReady { region: R1, tick: Tick(1) }),
        ClientMessage::Ready(ClientReady { region: R2, tick: Tick(1) }),
        resync(1),
    ];
    for message in &messages {
        bot.say(message);
    }
    bot.report();
    bot.flush(end.now);
    end.pump();
    end.packer.take();
    // The connection ends between the packer's reading and its answer.
    drop(bot);
    end.pump();
    let gone = ended(connection, Ended::Transport(DisconnectReason::Remote));
    assert_eq!(end.poll(), [gone]);
    end.packer.give(end.now);
    let waits = end.session.shared.to_session.count(|entry| {
        matches!(entry, ToSession::Event(ServerEvent::Ready { .. } | ServerEvent::Resync { .. }))
    });
    assert_eq!(waits, 3, "they lie behind the end");
    assert_eq!(end.poll(), []);
    end.packer.run(end.now);
    assert_eq!(end.poll(), []);
}

/// The same of what needs no message to a client: a request for documents and a resync.
#[test]
fn a_cut_and_a_resync_behind_the_end_of_their_connection_are_not_reported() {
    let mut end = End::new();
    let (mut bot, connection) = end.admit(1, 1);
    end.gather();
    bot.say(&resync(1));
    bot.flush(end.now);
    end.pump();
    end.packer.take();
    drop(bot);
    end.pump();
    let gone = ended(connection, Ended::Transport(DisconnectReason::Remote));
    assert_eq!(end.poll(), [gone]);
    end.packer.give(end.now);
    let waits = end.session.shared.to_session.count(|entry| {
        matches!(entry, ToSession::Event(ServerEvent::Cut(_) | ServerEvent::Resync { .. }))
    });
    assert_eq!(waits, 2, "they lie behind the end");
    assert_eq!(end.poll(), []);
}

/// A seat is traded for a connection that is over by then, with the packer's reading at
/// every place among the calls, and the drop known to the network half before the trade or
/// after it: the old connection ends as a seat taken, and nobody else is ended or let in.
#[test]
fn a_seat_traded_while_the_new_connection_drops_ends_the_old_alone() {
    for (reads, known) in (0..5).flat_map(|reads| [(reads, true), (reads, false)]) {
        let place = format!("read at {reads}, known {known}");
        let mut end = End::new();
        let (mut old, first) = end.admit(1, 1);
        end.gather();
        end.packer.run(end.now);
        assert!(end.packer.packer().interest(first).is_some());
        end.poll();
        let (new, second) = end.connect(2);
        let read = |end: &mut End, place| {
            if reads == place {
                end.packer.run(end.now);
            }
        };
        read(&mut end, 0);
        drop(new);
        read(&mut end, 1);
        if known {
            end.pump();
        }
        read(&mut end, 2);
        // The session has not polled since: it knows the new connection as live.
        end.session.admit(second, player(1), key(1));
        read(&mut end, 3);
        end.pump();
        read(&mut end, 4);
        let gone = ended(second, Ended::Transport(DisconnectReason::Remote));
        let taken = ended(first, Ended::Local(EndReason::SeatTaken));
        let mut events = end.poll();
        // Let in for as long as nobody knew: its request, answered, is one let go.
        if (reads, known) == (3, false) {
            let asked = events.remove(0);
            assert!(matches!(&asked, ServerEvent::Cut(cut) if cut.connection == second));
        }
        assert_eq!(events, [gone, taken], "{place}");
        end.packer.run(end.now);
        assert!(end.packer.packer().interest(first).is_none(), "{place}");
        assert!(end.packer.packer().interest(second).is_none(), "{place}");
        end.pump();
        assert_eq!(end.poll(), []);
        let said = vec![EndReason::SeatTaken; CLOSE_REPEATS];
        assert_eq!(over(&mut old, end.now), (said, Some(DisconnectReason::Remote)));
    }
}

/// The old connection of a taken seat is over already where the seat is traded, and is
/// still reported as the seat's trade left it, with nothing of what the packer said since.
#[test]
fn a_taken_seats_old_connection_is_reported_as_that_whatever_ended_it() {
    let mut end = End::new();
    let (mut old, first) = end.admit(1, 1);
    end.gather();
    let (_new, second) = end.connect(2);
    old.say(&resync(1));
    old.flush(end.now);
    end.pump();
    end.packer.run(end.now);
    old.link.disconnect(THE_SERVER);
    end.pump();
    end.session.admit(second, player(1), key(1));
    // The resync and the request for documents were appended before the end.
    assert_eq!(end.poll(), [ended(first, Ended::Local(EndReason::SeatTaken))]);
    // Admitted once: again, and one that is gone, change nothing.
    end.session.admit(second, player(2), key(2));
    end.session.admit(first, player(1), key(1));
    end.pump();
    assert_eq!(end.poll(), []);
    // It holds the first player's seat alone: the second's is another's to take.
    let (_other, third) = end.connect(3);
    end.session.admit(third, player(2), key(2));
    end.pump();
    end.packer.run(end.now);
    let events = end.poll();
    let asked = events.iter().map(|event| match event {
        ServerEvent::Cut(cut) => cut.connection,
        other => panic!("{other:?}"),
    });
    assert_eq!(Vec::from_iter(asked), [second, third]);
}

#[test]
fn a_second_end_is_ignored_and_the_first_reason_is_sent() {
    let mut end = End::new();
    let (mut bot, connection) = end.admit(1, 1);
    end.session.end(connection, EndReason::JoinEnded);
    end.session.end(connection, EndReason::Left);
    end.pump();
    end.session.end(connection, EndReason::Left);
    end.pump();
    assert_eq!(end.poll(), [ended(connection, Ended::Local(EndReason::JoinEnded))]);
    end.session.end(connection, EndReason::Left);
    end.pump();
    assert_eq!(end.poll(), []);
    let said = vec![EndReason::JoinEnded; CLOSE_REPEATS];
    assert_eq!(over(&mut bot, end.now), (said, Some(DisconnectReason::Remote)));
    assert_eq!(end.network.counters().protocol_ends, 0);
}

#[test]
fn a_peers_reason_is_reported_and_nothing_is_sent_back() {
    let mut end = End::new();
    let (mut bot, connection) = end.connect(1);
    let mut bytes = Vec::new();
    encode_end(EndReason::Left, &mut bytes);
    for _ in 0..CLOSE_REPEATS {
        bot.send(&bytes);
    }
    bot.link.disconnect(THE_SERVER);
    end.pump();
    assert_eq!(end.poll(), [ended(connection, Ended::Peer(EndReason::Left))]);
    end.pump();
    assert_eq!(end.poll(), []);
    assert_eq!(bot.hear(end.now), 0);
}

/// A connection whose client left before a pass read it is nobody's: no key says whose.
#[test]
fn a_connection_that_is_over_when_it_is_made_is_not_reported() {
    let mut end = End::new();
    drop(Bot::new(&end.dialer, 1));
    end.pump();
    assert_eq!(end.poll(), []);
    end.packer.run(end.now);
    assert_eq!(end.packer.packer().counters().ignored, 0);
}

/// One that is over by the first `poll` that would report it, by any way it ends: the
/// session is told of neither, and a connection that stays is reported among them.
#[test]
fn a_connection_that_is_over_when_it_would_be_reported_is_not() {
    let mut end = End::new();
    let _first = Bot::new(&end.dialer, 1);
    let gone = Bot::new(&end.dialer, 2);
    let _last = Bot::new(&end.dialer, 3);
    end.pump();
    drop(gone);
    end.pump();
    let events = end.poll();
    let made = |event: &ServerEvent, seed| match event {
        ServerEvent::Connected { key, .. } => {
            *key == player_key(&mut SeededEntropy::new(seed)).expect("a key")
        }
        _ => false,
    };
    assert!(events.len() == 2 && made(&events[0], 1) && made(&events[1], 3), "{events:?}");
    end.pump();
    assert_eq!(end.poll(), []);
}

/// What a peer sends that no client of ours would.
#[test]
fn a_peer_that_breaks_the_channel_ends_with_protocol_and_one_that_babbles_stays() {
    let broken = |bytes: &[u8]| {
        let mut end = End::new();
        let (mut bot, connection) = end.connect(1);
        bot.send(bytes);
        end.pump();
        let over = over(&mut bot, end.now);
        let protocol = vec![EndReason::Protocol; CLOSE_REPEATS];
        if over.1.is_some() {
            assert_eq!(over, (protocol, Some(DisconnectReason::Remote)));
            let events = end.poll();
            assert_eq!(events, [ended(connection, Ended::Local(EndReason::Protocol))]);
        }
        let counters = end.network.counters();
        (counters.malformed, counters.protocol_ends)
    };
    let fragment = |index, count, piece| {
        let mut bytes = Vec::new();
        let fragment = Fragment { message: Default::default(), index, count, piece };
        encode_fragment(&fragment, &mut bytes).expect("a fragment");
        bytes
    };
    assert_eq!(broken(&[0xff; 40]), (1, 0), "it does not parse");
    // A client's message is one fragment, which the parser holds it to, and one of a kind.
    assert_eq!(broken(&fragment(0, 1, &[0xee; 9])), (0, 1), "no message");
    let piece = [0; FRAGMENT_PAYLOAD_BYTES];
    assert_eq!(broken(&fragment(0, 2, &piece)), (1, 0), "one of two fragments");
    let mut state = Vec::new();
    encode_receipt(&Receipt { next: Default::default(), partial: Vec::new() }, &mut state)
        .expect("a receipt");
    assert_eq!(broken(&state), (0, 0), "a receipt of nothing");
}

/// A message behind one that never comes ends its connection, at the instant the pass
/// before said it would.
#[test]
fn a_gap_that_is_never_filled_ends_its_connection_at_the_instant_given() {
    let mut end = End::new();
    let (mut bot, connection) = end.connect(1);
    // A receipt is sent at one instant and the gap begins at another: what is idle is due
    // apart from it.
    bot.say(&resync(1));
    bot.flush(end.now);
    end.pump();
    end.now += Duration::from_millis(10);
    let mut piece = Vec::new();
    resync(1).encode(&mut piece);
    let mut bytes = Vec::new();
    let fragment = Fragment {
        message: lactose_net_host::message::MessageSequence(2),
        index: 0,
        count: 1,
        piece: &piece,
    };
    encode_fragment(&fragment, &mut bytes).expect("a fragment");
    bot.send(&bytes);
    let began = end.now;
    let (mut at, mut passes) = (began, 0);
    while end.poll().is_empty() {
        at = end.now;
        end.now = end.pump();
        passes += 1;
        assert!(passes < 100, "it never ends");
    }
    let limit = Duration::from_secs(PARTIAL_MESSAGE_SECONDS);
    assert_eq!(end.events.last(), Some(&ended(connection, Ended::Local(EndReason::Protocol))));
    assert_eq!(at, began + limit);
}

/// The most one pump sends one peer, with what waits kept in order for the next, and the
/// room for a reason among it.
#[test]
fn a_pump_sends_one_peer_no_more_than_its_most() {
    let mut end = End::new();
    let (mut bot, connection) = end.connect(1);
    let hand = |end: &End, n: u16| {
        let bytes = {
            let fragment = Fragment {
                message: lactose_net_host::message::MessageSequence(n),
                index: 0,
                count: 1,
                piece: &[1],
            };
            let mut bytes = Vec::new();
            encode_fragment(&fragment, &mut bytes).expect("a fragment");
            bytes
        };
        end.session.shared.to_network.push(ToNetwork::Datagram { to: connection, bytes });
    };
    let read = |bot: &mut Bot| {
        let mut events = Vec::new();
        bot.link.poll(Instant::now(), &mut events);
        let mut numbers = Vec::new();
        for event in &events {
            if let TransportEvent::Received(datagram) = event
                && let Ok(FromServer::Fragment(fragment)) =
                    bot.schema.parse_from_server(datagram.payload())
            {
                numbers.push(fragment.message.0);
            }
        }
        (events.len(), numbers)
    };
    for n in 0..70 {
        hand(&end, n);
    }
    assert_eq!(end.session.backlog(), ServerBacklog { gathered: 0, datagrams: 70 });
    let most = MAX_SENT_PER_PUMP - CLOSE_REPEATS - 1;
    let mut heard = Vec::new();
    while heard.len() < 70 {
        // A receipt is owed and sent beside them.
        bot.report();
        end.now += Duration::from_millis(RECEIPT_INTERVAL_MILLIS);
        let next = end.pump();
        let (datagrams, numbers) = read(&mut bot);
        assert!(datagrams <= MAX_SENT_PER_PUMP, "{datagrams} in one pump");
        assert_eq!(numbers.len(), most.min(70 - heard.len()));
        heard.extend(numbers);
        if heard.len() < 70 {
            assert_eq!(next, end.now + MAX_WAIT, "what waits is due");
        }
    }
    assert_eq!(heard, Vec::from_iter(0..70), "in order");
    // An end sends what goes before it as far as the pump goes, and its reason always.
    for n in 0..70 {
        hand(&end, n);
    }
    end.session.end(connection, EndReason::Left);
    end.pump();
    let (datagrams, numbers) = read(&mut bot);
    // The transport's own close is an event of the same poll.
    assert_eq!((datagrams - 1, numbers.len()), (most + CLOSE_REPEATS, most));
    assert_eq!(end.network.counters().unsent, 70 - most as u64);
    hand(&end, 0);
    end.pump();
    assert_eq!(end.network.counters().unsent, 71 - most as u64, "for one that is over");
}

/// A half with nothing to say says so once a second, and its pump names the instant.
#[test]
fn an_idle_connection_is_sent_a_receipt_a_second() {
    let mut end = End::new();
    let (mut bot, _) = end.connect(1);
    let (began, mut pumps) = (end.now, 0);
    while end.now < began + Duration::from_secs(10) {
        let next = end.pump();
        assert!(next > end.now, "a pump is due after its own instant");
        end.now = next;
        pumps += 1;
        assert!(pumps <= 11, "{pumps} pumps in ten seconds");
    }
    bot.hear(end.now);
    assert!((9..=10).contains(&bot.receipts.len()), "{} receipts", bot.receipts.len());
}

/// The receipt a fragment owes: at once after a silence, and then no two of them nearer
/// than their interval, the last of them at the instant the pump names.
#[test]
fn receipts_that_are_owed_keep_their_distance() {
    let mut end = End::new();
    let (mut bot, _) = end.connect(1);
    let mut at = Vec::new();
    let began = end.now;
    for step in 0..40 {
        end.now = began + Duration::from_millis(5) * step;
        if step < 20 {
            bot.say(&resync(step));
            bot.flush(end.now);
        }
        end.pump();
        if bot.hear(end.now) > 0 {
            at.push((end.now - began).as_millis());
        }
        end.packer.run(end.now);
    }
    assert_eq!(at, [0, 50, 100], "in milliseconds");
    assert_eq!(bot.sender.unreported(), 0);
}

/// A packer that does not run holds up its own mailbox and nothing else: receipts past
/// the cap are dropped and counted, a message waits in its channel, and the session hears
/// of who comes and goes.
#[test]
fn a_mailbox_at_its_cap_drops_datagrams_and_no_message() {
    let mut end = End::new();
    let (mut bot, first) = end.admit(1, 1);
    let cap = MAX_QUEUED_DATAGRAMS_PER_CONNECTION as u64;
    for _ in 0..cap + 5 {
        bot.report();
    }
    bot.say(&resync(7));
    bot.flush(end.now);
    end.pump();
    assert_eq!(end.overflowed(), 5);
    // The fragment is covered, and the message is not passed: its sender keeps it.
    bot.hear(end.now);
    assert_eq!(bot.sender.unreported(), 1);
    // Another connection has room of its own.
    let (mut other, second) = end.connect(2);
    other.report();
    end.pump();
    assert_eq!(end.overflowed(), 5);
    end.packer.run(end.now);
    end.now += Duration::from_millis(RECEIPT_INTERVAL_MILLIS);
    end.pump();
    bot.hear(end.now);
    assert_eq!(bot.sender.unreported(), 0, "taken once there is room");
    end.packer.run(end.now);
    let events = end.poll();
    let ServerEvent::Resync { connection, player: of, request } = &events[0] else {
        panic!("{events:?}");
    };
    assert_eq!((*connection, *of, request.tick), (first, player(1), Tick(7)));
    // A connection's count goes with what waits: the next is at nothing again.
    for _ in 0..cap {
        other.sample(1);
    }
    end.pump();
    assert_eq!(end.overflowed(), 5);
    let _ = second;
}

#[test]
fn a_cut_is_stamped_with_the_frame_given_last() {
    let mut end = End::new();
    let (_bot, _) = end.admit(1, 1);
    let request = |end: &mut End| {
        end.packer.run(end.now);
        end.poll().iter().find_map(|event| match event {
            ServerEvent::Cut(request) => Some(request.clone()),
            _ => None,
        })
    };
    assert_eq!(request(&mut end), None, "there is nothing to cut");
    end.gather();
    let asked = request(&mut end).expect("a request");
    end.gather();
    end.gather();
    assert_eq!(end.session.cut(asked.id, vec![R2]).expect("a tick"), Tick(3));
    assert_eq!(end.session.backlog().gathered, 2);
    end.packer.run(end.now);
    assert_eq!(end.packer.packer().counters().void_cuts, 0);
    let (_, mut session, _packer) = server(loopback().0, config()).expect("a server end");
    let error = session.cut(asked.id, Vec::new()).expect_err("no frame was given");
    assert_eq!(error.kind(), ErrorKind::InvalidData);
}

/// Every way an end is over: each client is told, the session reads what happened before
/// it, once, and what is handed over later is freed.
#[test]
fn an_end_that_is_over_tells_its_clients_and_frees_what_it_is_handed() {
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum By {
        Shutdown,
        Packer,
        Session,
    }
    for by in [By::Shutdown, By::Packer, By::Session] {
        let End { mut network, session, packer, dialer, now, .. } = End::new();
        let (mut session, mut packer) = (Some(session), Some(packer));
        let mut bots = [Bot::new(&dialer, 1), Bot::new(&dialer, 2)];
        network.pump(now);
        let mut events = Vec::new();
        session.as_mut().expect("held").poll(&mut events);
        assert_eq!(events.len(), 2);
        match by {
            By::Shutdown => session.as_mut().expect("held").shutdown(),
            By::Packer => drop(packer.take()),
            By::Session => drop(session.take()),
        }
        assert!(!network.closed());
        // One that arrives as the end is over is told too.
        let mut late = Bot::new(&dialer, 3);
        network.pump(now);
        assert!(network.closed(), "{by:?}");
        for bot in bots.iter_mut().chain([&mut late]) {
            let said = vec![EndReason::Left; CLOSE_REPEATS];
            assert_eq!(over(bot, now), (said, Some(DisconnectReason::Remote)), "{by:?}");
        }
        let after = network.pump(now);
        assert!(after > now);
        if let Some(session) = &mut session {
            assert!(session.closed());
            let document = Arc::new(relevance(R1, 1, 0));
            session.document(CutId(1), Arc::clone(&document));
            assert_eq!(Arc::strong_count(&document), 1, "freed at once");
            session.gathered(frame(1));
            session.end(ConnectionId(1), EndReason::Left);
            assert_eq!(session.backlog(), ServerBacklog::default());
            session.poll(&mut events);
            let mut open = BTreeMap::new();
            for event in &events {
                match event {
                    ServerEvent::Connected { connection, .. } => {
                        open.insert(*connection, ());
                    }
                    ServerEvent::Disconnected { connection, ended } => {
                        assert_eq!(*ended, Ended::Local(EndReason::Left));
                        open.remove(connection).expect("reported before");
                    }
                    other => panic!("{other:?}"),
                }
            }
            // The late one was over before it could be reported.
            assert_eq!((events.len(), open.len()), (4, 0), "{by:?}");
            session.poll(&mut events);
            assert_eq!(events.len(), 4, "nothing after it");
        }
        if let Some(packer) = &mut packer {
            packer.run(now);
        }
    }
}

/// What is appended before a half is dropped is there for the pass that finds it dropped, so
/// a pump looks before it takes: here a reason is given and the session dropped between.
#[test]
fn an_end_and_a_drop_inside_a_pump_leave_the_reason_to_be_sent() {
    let mut end = End::new();
    let (mut bot, connection) = end.connect(1);
    let End { mut network, mut session, packer: _packer, now, .. } = end;
    between(move || {
        session.end(connection, EndReason::JoinEnded);
        drop(session);
    });
    network.pump(now);
    assert!(!network.closed(), "the next pass finds it");
    network.pump(now);
    assert!(network.closed());
    let said = vec![EndReason::JoinEnded; CLOSE_REPEATS];
    assert_eq!(over(&mut bot, now), (said, Some(DisconnectReason::Remote)));
}

/// The same of a poll, and the network half's last pass between its look and its take.
#[test]
fn a_last_pass_inside_a_poll_is_reported_once() {
    let mut end = End::new();
    let (_bot, connection) = end.connect(1);
    end.session.shutdown();
    let End { mut network, mut session, packer: _packer, now, .. } = end;
    between(move || {
        network.pump(now);
        assert!(network.closed());
    });
    let mut events = Vec::new();
    for _ in 0..3 {
        session.poll(&mut events);
    }
    assert_eq!(events, [ended(connection, Ended::Local(EndReason::Left))]);
}

/// The packer hears of a connection before the session does, whose `admit` it would not know
/// what to do with.
#[test]
fn a_connection_is_told_to_the_packer_before_the_session() {
    let End { mut network, session, packer: _packer, dialer, now, .. } = End::new();
    let _bot = Bot::new(&dialer, 1);
    let shared = Arc::clone(&session.shared);
    // The pump stands still where it tells the session.
    let telling = shared.to_session.slot();
    thread::scope(|scope| {
        scope.spawn(move || network.pump(now));
        until("the packer to be told", || shared.to_packer.count(|_| true) > 0);
        drop(telling);
    });
    assert_eq!(session.shared.to_session.count(|_| true), 1);
}

/// The session is closed once the last connection's end is appended and not before, or a poll
/// between the two would be the last and lack it.
#[test]
fn an_end_is_not_over_before_its_last_connection_is_told_over() {
    let mut end = End::new();
    let (_bot, connection) = end.connect(1);
    end.session.shutdown();
    let End { mut network, mut session, packer: _packer, now, .. } = end;
    let is_told = || {
        session.shared.to_packer.count(|input| matches!(input, PackerInput::Disconnected { .. }))
    };
    let (looked, held) = (Arc::new(Barrier::new(2)), Arc::new(Barrier::new(2)));
    let (looks, holds) = (Arc::clone(&looked), Arc::clone(&held));
    thread::scope(|scope| {
        scope.spawn(move || {
            between(move || {
                looks.wait();
                holds.wait();
            });
            network.pump(now);
            assert!(network.closed());
        });
        looked.wait();
        // It has looked, and stands still where it tells the session.
        let telling = session.shared.to_session.slot();
        held.wait();
        until("the packer to be told", || is_told() > 0);
        let closed = session.closed();
        drop(telling);
        assert!(!closed, "the session has not been told");
    });
    assert!(session.closed());
    let mut events = Vec::new();
    session.poll(&mut events);
    assert_eq!(events, [ended(connection, Ended::Local(EndReason::Left))]);
}

/// A network half that is dropped closes the session's side too.
#[test]
fn a_network_half_that_is_dropped_closes_the_session() {
    let End { network, mut session, mut packer, now, .. } = End::new();
    assert!(!session.closed());
    drop(network);
    assert!(session.closed());
    session.gathered(frame(1));
    assert_eq!(session.backlog().gathered, 0);
    assert_eq!(packer.run(now), None);
}
