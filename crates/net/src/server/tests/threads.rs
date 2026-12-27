//! The server end's parts on threads: the network half on a `NetworkThread`, whose proofs over
//! a half of the tests' own (`src/thread/tests.rs`) are repeated here over the real one, and
//! the three parts each on its own.

use std::collections::BTreeSet;
use std::fmt::Debug;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use lactose_input::Yaw;
use lactose_net_host::transport::LinkStats;
use lactose_task::StdPlatform;

use super::*;
use crate::random::Entropy;
use crate::thread::NetworkThread;
use crate::transport::{UdpClient, UdpServer, UdpServerConfig, Wait};

/// The longest any wait of these tests lasts before it fails, by what it waited for.
const BOUND: Duration = Duration::from_secs(if cfg!(miri) { 600 } else { 60 });

#[track_caller]
fn waited(began: Instant, what: &str, so_far: &impl Debug) {
    assert!(began.elapsed() < BOUND, "waited {BOUND:?} for {what}, with {so_far:?}");
}

/// A transport that counts its polls and holds one pump open inside its first `send`, by
/// when the pump has taken its mailbox.
struct Held<T> {
    inner: T,
    polls: Arc<AtomicU64>,
    /// Says that it is held; goes on once it is sent to.
    hold: Option<(Sender<()>, Receiver<()>)>,
    dropped: Option<Sender<Option<String>>>,
    /// Answers no key for any connection.
    keyless: bool,
}

impl<T: Transport> Transport for Held<T> {
    fn send(&mut self, to: ConnectionId, payload: &[u8]) -> Result<()> {
        if let Some((is_held, release)) = self.hold.take() {
            is_held.send(()).expect("the test waits for it");
            release.recv_timeout(BOUND).expect("the test releases the pump");
        }
        self.inner.send(to, payload)
    }

    fn poll(&mut self, now: Instant, events: &mut Vec<TransportEvent>) {
        self.polls.fetch_add(1, Ordering::Relaxed);
        self.inner.poll(now, events);
    }

    fn player_key(&self, connection: ConnectionId) -> Option<PlayerKey> {
        self.inner.player_key(connection).filter(|_| !self.keyless)
    }

    fn stats(&self, connection: ConnectionId) -> Option<LinkStats> {
        self.inner.stats(connection)
    }

    fn disconnect(&mut self, connection: ConnectionId) {
        self.inner.disconnect(connection);
    }
}

impl<T: Wait> Wait for Held<T> {
    fn wait(&mut self, at_most: Duration) {
        self.inner.wait(at_most);
    }
}

impl<T> Drop for Held<T> {
    fn drop(&mut self) {
        if let Some(dropped) = &self.dropped {
            let _ = dropped.send(thread::current().name().map(str::to_owned));
        }
    }
}

/// A server end over a held transport, and one client of it that both ends know.
struct Pair<S: Transport, C> {
    network: ServerNetwork<Held<S>>,
    session: ServerSession,
    packer: PackerTask,
    connection: ConnectionId,
    client: C,
}

fn pair<S: Transport, C: Transport>(transport: S, mut client: C) -> Pair<S, C> {
    let held =
        Held { inner: transport, polls: Arc::default(), hold: None, dropped: None, keyless: false };
    let (mut network, mut session, packer) = server(held, config()).expect("a server end");
    let (began, mut events, mut heard) = (Instant::now(), Vec::new(), Vec::new());
    while events.is_empty() || heard.is_empty() {
        waited(began, "both ends to connect", &(&events, &heard));
        network.pump(Instant::now());
        session.poll(&mut events);
        client.poll(Instant::now(), &mut heard);
        thread::yield_now();
    }
    assert!(matches!(heard[..], [TransportEvent::Connected(_)]), "{heard:?}");
    let [ServerEvent::Connected { connection, .. }] = events[..] else { panic!("{events:?}") };
    Pair { network, session, packer, connection, client }
}

fn over_loopback() -> Pair<LoopbackServer, LoopbackClient> {
    let (server, dialer) = loopback();
    let key = player_key(&mut SeededEntropy::new(1)).expect("a key");
    pair(server, dialer.dial(HANDSHAKE, &key.0).expect("a dial"))
}

fn over_udp() -> Pair<UdpServer, UdpClient> {
    let any: SocketAddr = "127.0.0.1:0".parse().expect("an address");
    let config = UdpServerConfig { handshake: HANDSHAKE, connections: 4, per_address: 4 };
    let server = UdpServer::bind(any, config, Box::new(SeededEntropy::new(2))).expect("a socket");
    let key = player_key(&mut SeededEntropy::new(1)).expect("a key");
    let entropy = Box::new(SeededEntropy::new(3));
    let client = UdpClient::dial(server.local_address(), HANDSHAKE, &key.0, entropy);
    pair(server, client.expect("a socket"))
}

/// Holds the next pump that sends open: the first channel says that it is, and the pump goes
/// on once the second is sent to.
fn held_open<T: Transport>(network: &mut ServerNetwork<Held<T>>) -> (Receiver<()>, Sender<()>) {
    let (is_held, held) = channel();
    let (release, released) = channel();
    network.transport.hold = Some((is_held, released));
    (held, release)
}

/// Has the network half something to send to `connection`: a receipt of nothing.
fn something_to_send(session: &ServerSession, connection: ConnectionId) {
    let mut bytes = Vec::new();
    let receipt = Receipt { next: Default::default(), partial: Vec::new() };
    encode_receipt(&receipt, &mut bytes).expect("a receipt");
    session.shared.to_network.push(ToNetwork::Datagram { to: connection, bytes });
}

/// Polls `client` until its connection ends, and gives the reasons it heard and why it ended.
fn hear(client: &mut impl Transport) -> (Vec<EndReason>, DisconnectReason) {
    let (began, schema, mut heard) = (Instant::now(), schema(), Vec::new());
    loop {
        waited(began, "the end of the connection", &heard);
        let mut events = Vec::new();
        client.poll(Instant::now(), &mut events);
        for event in events {
            match event {
                TransportEvent::Received(datagram) => {
                    if let Ok(FromServer::End(reason)) =
                        schema.parse_from_server(datagram.payload())
                    {
                        heard.push(reason);
                    }
                }
                TransportEvent::Disconnected { reason, .. } => return (heard, reason),
                TransportEvent::Connected(_) => unreachable!("connected before"),
            }
        }
        thread::sleep(Duration::from_micros(200));
    }
}

fn left() -> (Vec<EndReason>, DisconnectReason) {
    (vec![EndReason::Left; CLOSE_REPEATS], DisconnectReason::Remote)
}

/// A transport that knows no key of what it connected: nobody hears of it, and it is closed.
#[test]
fn a_connection_without_a_key_is_closed_and_reported_to_nobody() {
    let (transport, dialer) = loopback();
    let held =
        Held { inner: transport, polls: Arc::default(), hold: None, dropped: None, keyless: true };
    let (mut network, mut session, mut packer) = server(held, config()).expect("a server end");
    let mut bot = Bot::new(&dialer, 1);
    let now = Instant::now();
    network.pump(now);
    network.pump(now);
    let mut events = Vec::new();
    session.poll(&mut events);
    assert_eq!(events, []);
    packer.run(now);
    assert_eq!(packer.packer().counters().ignored, 0);
    bot.hear(now);
    assert_eq!(bot.ended, Some(DisconnectReason::Remote));
}

/// A shutdown handed over while a pump is held, and then `stop`: the pump that follows takes
/// it, and every client hears why.
fn a_shutdown_handed_to_a_held_pump_is_heard<S, C>(pair: Pair<S, C>)
where
    S: Transport + Wait,
    C: Transport,
{
    let Pair { mut network, mut session, packer: _packer, connection, mut client } = pair;
    let (held, release) = held_open(&mut network);
    something_to_send(&session, connection);
    let thread = NetworkThread::spawn(&StdPlatform, "network", network).expect("a thread");
    held.recv_timeout(BOUND).expect("the pump that is held open");
    session.shutdown();
    let (stopped, stops) = channel();
    thread::spawn(move || stopped.send(thread.stop()));
    // `stop` waits for the pump: nothing has come back, and the end is not over.
    assert!(stops.try_recv().is_err() && !session.closed());
    release.send(()).expect("the pump waits");
    let network = stops.recv_timeout(BOUND).expect("`stop` returns").expect("the half");
    assert!(network.closed() && session.closed());
    assert_eq!(hear(&mut client), left());
    let mut events = Vec::new();
    session.poll(&mut events);
    assert_eq!(events, [ended(connection, Ended::Local(EndReason::Left))]);
}

#[test]
fn a_shutdown_and_a_stop_against_a_held_pump_send_the_reason() {
    a_shutdown_handed_to_a_held_pump_is_heard(over_loopback());
}

#[test]
#[cfg_attr(miri, ignore = "a socket")]
fn a_shutdown_and_a_stop_against_a_held_pump_send_the_reason_over_udp() {
    a_shutdown_handed_to_a_held_pump_is_heard(over_udp());
}

/// The handle dropped while a pump runs: the drop does not wait for it, the reason is sent,
/// the half is dropped on its thread and the session reads the end.
#[test]
fn a_handle_dropped_against_a_running_pump_ends_the_thread_behind_the_reason() {
    let Pair { mut network, mut session, packer: _packer, connection, mut client } =
        over_loopback();
    let (held, release) = held_open(&mut network);
    let (dropped, was_dropped) = channel();
    network.transport.dropped = Some(dropped);
    something_to_send(&session, connection);
    let thread = NetworkThread::spawn(&StdPlatform, "network", network).expect("a thread");
    held.recv_timeout(BOUND).expect("the pump that is held open");
    session.shutdown();
    drop(thread);
    // The pump is still held: the drop returned without it.
    release.send(()).expect("the pump waits");
    let by = was_dropped.recv_timeout(BOUND).expect("the half is dropped");
    assert_eq!(by.as_deref(), Some("network"));
    assert_eq!(hear(&mut client), left());
    let mut events = Vec::new();
    session.poll(&mut events);
    assert_eq!(events, [ended(connection, Ended::Local(EndReason::Left))]);
}

/// The handle dropped with nothing said: the thread ends, its half's drop closes the session,
/// and the peer hears of it as the transport has it.
#[test]
fn a_handle_dropped_alone_ends_the_thread() {
    let Pair { mut network, mut session, packer: _packer, mut client, .. } = over_loopback();
    let (dropped, was_dropped) = channel();
    network.transport.dropped = Some(dropped);
    drop(NetworkThread::spawn(&StdPlatform, "network", network).expect("a thread"));
    let by = was_dropped.recv_timeout(BOUND).expect("the half is dropped");
    assert_eq!(by.as_deref(), Some("network"));
    assert_eq!(hear(&mut client), (Vec::new(), DisconnectReason::Remote));
    let began = Instant::now();
    while !session.closed() {
        waited(began, "the session to see it", &());
        thread::yield_now();
    }
    let mut events = Vec::new();
    session.poll(&mut events);
    assert_eq!(events, []);
}

/// An idle half with a client sleeps: its thread pumps about once a wait and no more, for as
/// long as the test runs. One whose pump named an instant that has passed would spin.
#[test]
fn an_idle_half_does_not_spin() {
    let Pair { network, session, packer: _packer, mut client, .. } = over_loopback();
    let polls = Arc::clone(&network.transport.polls);
    let thread = NetworkThread::spawn(&StdPlatform, "network", network).expect("a thread");
    let (began, before) = (Instant::now(), polls.load(Ordering::Relaxed));
    let long = Duration::from_millis(if cfg!(miri) { 50 } else { 1_100 });
    // Under Miri the thread may not have pumped once by then.
    while began.elapsed() < long || polls.load(Ordering::Relaxed) == before {
        waited(began, "a pump", &());
        client.poll(Instant::now(), &mut Vec::new());
        thread::sleep(Duration::from_millis(10));
    }
    let pumps = polls.load(Ordering::Relaxed) - before;
    // No sleep is shorter than what is asked, and what is asked is a millisecond, but for the
    // waits that end at the idle receipt.
    let most = began.elapsed().as_millis() as u64 + 5;
    assert!(pumps <= most, "{pumps} pumps, at most {most}");
    println!("{pumps} pumps in {:?}", began.elapsed());
    drop(session);
    thread.stop().expect("the half");
}

/// What one connection has been said to be, as `app` would keep it.
#[derive(Debug)]
struct Known {
    player: PlayerId,
    /// Another connection took its seat.
    taken: bool,
}

/// The three parts, each on its thread, under clients that come, ask, trade seats, say that
/// they leave or fall silent, by a seeded script: every connection is reported once as made
/// and once as over, in that order; nothing of the packer's is reported of one that is over
/// or that lost its seat; and at the shutdown every client that is left is told.
///
/// What the parts interleave is the scheduler's, which Miri draws from its own seed. The
/// interleavings that have a name are made by hand in this module's parent.
#[test]
fn three_parts_on_three_threads_report_each_connection_once_and_in_order() {
    const PLAYERS: u64 = 3;
    let dials: u64 = if cfg!(miri) { 10 } else { 300 };
    let keys: BTreeMap<PlayerKey, u64> = (0..dials)
        .map(|seed| (player_key(&mut SeededEntropy::new(seed)).expect("a key"), seed))
        .collect();
    let (transport, dialer) = loopback();
    // The script waits for the network half and for the session between its rounds, or it
    // would be over before either had read a connection.
    let (polls, rounds) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
    let held = Held {
        inner: transport,
        polls: Arc::clone(&polls),
        hold: None,
        dropped: None,
        keyless: false,
    };
    let (network, mut session, mut packer) = server(held, config()).expect("a server end");
    let network = NetworkThread::spawn(&StdPlatform, "network", network).expect("a thread");
    let over = Arc::new(AtomicBool::new(false));
    let packing = {
        let over = Arc::clone(&over);
        thread::spawn(move || {
            while !over.load(Ordering::Acquire) {
                packer.run(Instant::now());
                thread::yield_now();
            }
            packer.packer().counters()
        })
    };
    let paces = [polls, Arc::clone(&rounds)];
    // The session asks for a tick once the network half has had two passes at its samples, or
    // it would be over the script's ticks before one arrived.
    let sampled = Arc::new(AtomicU32::new(0));
    let samples = Arc::clone(&sampled);
    let dialling = thread::spawn(move || {
        let mut draws = SeededEntropy::new(99);
        let mut draw = move |below: u8| {
            let mut byte = [0];
            draws.fill(&mut byte).expect("a seeded source");
            byte[0] % below
        };
        let mut bots: Vec<Bot> = Vec::new();
        let (mut newest, mut read_by) = (0, 0);
        for seed in 0..dials {
            if paces[0].load(Ordering::Relaxed) >= read_by {
                samples.store(newest, Ordering::Release);
                newest += 4;
                read_by = u64::MAX;
            }
            bots.push(Bot::new(&dialer, seed));
            for bot in &mut bots {
                let now = Instant::now();
                bot.hear(now);
                bot.report();
                if draw(3) == 0 && bot.sender.unreported() < 8 {
                    bot.say(&resync(1));
                }
                for region in [R1, R2] {
                    if let Some(tick) = loaded(bot, region) {
                        bot.say(&ClientMessage::Ready(ClientReady { region, tick }));
                    }
                }
                bot.flush(now);
                bot.input(newest, (0..4).map(|back| facing(newest - back)).collect());
            }
            if read_by == u64::MAX {
                read_by = paces[0].load(Ordering::Relaxed) + 2;
            }
            while bots.len() > usize::from(1 + draw(5)) {
                let mut bot = bots.swap_remove(usize::from(draw(200)) % bots.len());
                if draw(2) == 0 {
                    let mut bytes = Vec::new();
                    encode_end(EndReason::Left, &mut bytes);
                    bot.send(&bytes);
                }
            }
            for pace in &paces {
                let (began, until) =
                    (Instant::now(), pace.load(Ordering::Relaxed) + u64::from(draw(3)));
                while pace.load(Ordering::Relaxed) < until {
                    waited(began, "the end to go on", &seed);
                    thread::yield_now();
                }
            }
        }
        bots
    });
    let mut live: BTreeMap<ConnectionId, Option<Known>> = BTreeMap::new();
    let (mut tick, mut made, mut ended) = (0, 0, BTreeSet::new());
    let (mut told, mut received) = (0, 0);
    let began = Instant::now();
    let mut is_last = false;
    let mut bots = Vec::new();
    let mut dialling = Some(dialling);
    loop {
        waited(began, "the script", &(made, ended.len()));
        rounds.fetch_add(1, Ordering::Relaxed);
        if dialling.as_ref().is_some_and(|dialling| dialling.is_finished()) {
            bots = dialling.take().expect("held").join().expect("the script");
            session.shutdown();
        }
        let mut events = Vec::new();
        is_last |= session.closed();
        session.poll(&mut events);
        // Whose seat a trade of this batch took: what the batch says of one was reported
        // before its trade.
        let mut taken = Vec::new();
        for event in events {
            let known = |live: &BTreeMap<ConnectionId, Option<Known>>,
                         connection,
                         player: Option<PlayerId>| {
                let known = live.get(&connection).expect("it is not over").as_ref();
                let known = known.expect("it is in the session");
                assert!(!known.taken, "it lost its seat");
                assert!(player.is_none_or(|player| player == known.player));
            };
            match event {
                ServerEvent::Connected { connection, key } => {
                    made += 1;
                    assert!(live.insert(connection, None).is_none(), "made twice");
                    let of = player(keys[&key] % PLAYERS + 1);
                    session.admit(connection, of, key_of(of));
                    let seat = session.live.get(&connection);
                    if !matches!(seat, Some(Seat::Of(player, _)) if *player == of) {
                        // The end was over by then, as after the shutdown it may be at any
                        // instant: nobody was admitted, and no seat was taken.
                        live.insert(connection, Some(Known { player: of, taken: false }));
                        continue;
                    }
                    let old = live.iter().filter(|(_, known)| {
                        known.as_ref().is_some_and(|known| known.player == of)
                    });
                    taken.extend(old.map(|(&old, _)| old));
                    live.insert(connection, Some(Known { player: of, taken: false }));
                }
                ServerEvent::Disconnected { connection, ended: how } => {
                    let known = live.remove(&connection).expect("over once").expect("admitted");
                    assert!(ended.insert(connection));
                    let by_trade = how == Ended::Local(EndReason::SeatTaken);
                    assert_eq!(known.taken, by_trade, "{how:?}");
                }
                ServerEvent::Cut(request) => {
                    told += 1;
                    known(&live, request.connection, None);
                    // zstd is a C library.
                    if !cfg!(miri) {
                        let cut_at = session.cut(request.id, Vec::new()).expect("a frame");
                        for region in request.regions {
                            let document = Arc::new(relevance(region, cut_at.0, 0));
                            session.document(request.id, document);
                        }
                    }
                }
                ServerEvent::Ready { connection, player, .. }
                | ServerEvent::Unready { connection, player, .. }
                | ServerEvent::Resync { connection, player, .. } => {
                    told += 1;
                    known(&live, connection, Some(player));
                }
            }
        }
        for old in taken {
            if let Some(known) = live.get_mut(&old) {
                known.as_mut().expect("admitted").taken = true;
            }
        }
        if is_last {
            break;
        }
        if tick < sampled.load(Ordering::Acquire) {
            tick += 1;
            let mut inputs = BTreeMap::new();
            session.inputs(Tick(tick), &mut inputs).expect("ascending");
            for (of, entry) in inputs {
                let seated = |known: &Known| known.player == of && !known.taken;
                assert!(live.values().flatten().any(seated), "{of:?} has no seat");
                assert_eq!(entry.input_tick, Tick(tick));
                if !entry.substituted {
                    received += 1;
                    let sample = PlayerInput::from_sample_bytes(&entry.sample).expect("an image");
                    assert_eq!(sample.yaw, facing(tick).yaw, "a sample for another tick");
                }
            }
            session.gathered(frame(tick));
        }
        thread::yield_now();
    }
    assert!(live.is_empty(), "each is reported over: {live:?}");
    assert_eq!(made, ended.len());
    over.store(true, Ordering::Release);
    let packed = packing.join().expect("the packer");
    let network = network.stop().expect("the half");
    assert_eq!(network.counters().malformed, 0);
    assert_eq!(network.counters().protocol_ends, 0);
    for bot in &mut bots {
        bot.hear(Instant::now());
        assert!(bot.ended.is_some(), "every client is told");
    }
    println!("{made} connections, {told} events of the packer's, {received} samples, {packed:?}");
    assert!(made > 0 && told > 0);
    assert!(cfg!(miri) || received > 0);
}

/// A sample that says which tick it is of.
fn facing(tick: u32) -> PlayerInput {
    PlayerInput { yaw: Yaw(tick as u16), ..PlayerInput::IDLE }
}

fn key_of(player: PlayerId) -> StableKey {
    key(u64::from(player.0))
}

/// The stamp of `region`'s document in the last full frame, once.
fn loaded(bot: &mut Bot, region: lactose_ecs::RegionId) -> Option<Tick> {
    bot.messages.iter_mut().rev().find_map(|message| match message {
        ServerMessage::Full(frame) => {
            let at = frame.regions.iter().position(|document| document.region == region)?;
            Some(frame.regions.swap_remove(at).stamp)
        }
        _ => None,
    })
}
