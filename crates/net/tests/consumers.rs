//! Compile-only consumer sketches against the facade: what each lane the plan names
//! writes against this crate (`net-transport`, `net-wire`, `net-pack`, `net-client`,
//! `net-input`) and what each caller above it writes (`server-net` and `client-worlds` in
//! `lactose-app`, `swarm`), type-checked and never run, since every body of the crate is
//! `todo!()`. They pin the surface the README promises: a change that breaks one is a
//! signature change to list. Where a caller's own crate cannot be named from here (`app`
//! sits above this crate), its part is a parameter.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lactose_core::{PlayerId, Result, StableKey, Tick};
use lactose_ecs::RegionId;
use lactose_input::PlayerInput;
use lactose_net::Ended;
use lactose_net::channel::{ChannelReceiver, ChannelSender, Direction};
use lactose_net::client::{ClientConfig, ClientEvent, ClientNetwork, ClientSession, client};
use lactose_net::clock::{ClockConfig, ClockEstimator, ClockSample};
use lactose_net::input::{InputQueue, InputSender};
use lactose_net::pack::{CutRequest, JoinBudget, Packer, PackerConfig, PackerInput, PackerOutput};
use lactose_net::random::{Entropy, SeededEntropy, SystemEntropy, player_key};
use lactose_net::receive::{Received, Receiver};
use lactose_net::server::{PackerTask, ServerEvent, ServerNetwork, ServerSession, server};
use lactose_net::thread::NetworkThread;
use lactose_net::transport::{
    Impaired, ImpairedConfig, Impairment, LoopbackClient, LoopbackConfig, LoopbackDialer,
    LoopbackServer, UdpClient, UdpPacket, UdpServer, UdpServerConfig,
};
use lactose_net::wire::{
    ClientMessage, FromClient, FromServer, ServerMessage, WireForm, WireSchema, compress, expand,
    parse_from_client,
};
use lactose_net_api::{RegionRelevance, StagedFrame, StagingFrame};
use lactose_net_host::conformance::{self, Link};
use lactose_net_host::interest::{RelevancePolicy, SendBudget};
use lactose_net_host::message::{
    ClientReady, EndReason, JoinAccepted, ResyncReason, ResyncRequest,
};
use lactose_net_host::transport::{ConnectionId, PlayerKey, Transport, TransportEvent};
use lactose_net_host::wire::{DEFAULT_CONNECTIONS_PER_ADDRESS, MAX_ENTITIES_PER_CLIENT};
use lactose_net_host::{ClockEstimate, Handshake, InterpolationBuffer, InterpolationReader};
use lactose_reflect::Registry;
use lactose_sim::{PlayerSample, RegionAtlas, TickInput};
use lactose_task::Platform;

// ---- 1. `net-transport`: the three transports under the conformance suite ----

/// The loopback as the suite's link: one server's end and one client of its dialer a
/// pair, every poll at one instant.
struct LoopbackLink {
    handshake: Handshake,
    now: Instant,
}

impl Link for LoopbackLink {
    type Server = LoopbackServer;
    type Client = LoopbackClient;

    fn pair(&mut self, key: PlayerKey) -> (LoopbackServer, LoopbackClient) {
        let config = LoopbackConfig { handshake: self.handshake, connections: 1 };
        let (server, dialer) = LoopbackServer::new(config);
        let client = dialer.dial(self.handshake, &key.0).expect("sixteen bytes");
        (server, client)
    }

    fn now(&mut self) -> Instant {
        self.now
    }

    fn lossless(&self) -> bool {
        true
    }
}

/// The UDP transport as the suite's link, over the machine's own loopback address, with
/// instants a fixed step apart: the transport reads no clock, so the test's time is the
/// link's to give.
struct UdpLink {
    handshake: Handshake,
    now: Instant,
    seed: u64,
}

impl Link for UdpLink {
    type Server = UdpServer;
    type Client = UdpClient;

    fn pair(&mut self, key: PlayerKey) -> (UdpServer, UdpClient) {
        let any: SocketAddr = "127.0.0.1:0".parse().expect("an address");
        let config = UdpServerConfig {
            handshake: self.handshake,
            connections: 1,
            per_address: DEFAULT_CONNECTIONS_PER_ADDRESS,
        };
        self.seed += 2;
        let server = UdpServer::bind(any, config, Box::new(SeededEntropy::new(self.seed)))
            .expect("a socket");
        let client = UdpClient::dial(
            server.local_address(),
            self.handshake,
            &key.0,
            Box::new(SeededEntropy::new(self.seed + 1)),
        )
        .expect("a socket");
        (server, client)
    }

    fn now(&mut self) -> Instant {
        self.now += Duration::from_micros(200);
        self.now
    }

    fn lossless(&self) -> bool {
        false
    }
}

/// The impaired wrapper as the suite's link: a loopback under a link that delays, with
/// no loss, so that every check of the suite still applies to it.
struct DelayedLink {
    handshake: Handshake,
    now: Instant,
}

impl Link for DelayedLink {
    type Server = LoopbackServer;
    type Client = Impaired<LoopbackClient>;

    fn pair(&mut self, key: PlayerKey) -> (LoopbackServer, Impaired<LoopbackClient>) {
        let config = LoopbackConfig { handshake: self.handshake, connections: 1 };
        let (server, dialer) = LoopbackServer::new(config);
        let client = dialer.dial(self.handshake, &key.0).expect("sixteen bytes");
        let delay = Impairment {
            delay: Duration::from_millis(40),
            jitter: Duration::from_millis(10),
            loss_permille: 0,
        };
        let link = ImpairedConfig { send: delay, receive: delay, seed: 7 };
        (server, Impaired::new(client, link))
    }

    fn now(&mut self) -> Instant {
        self.now += Duration::from_millis(1);
        self.now
    }

    fn lossless(&self) -> bool {
        true
    }
}

fn net_transport_runs_the_suite(handshake: Handshake, start: Instant) {
    conformance::run(&mut LoopbackLink { handshake, now: start });
    conformance::run(&mut UdpLink { handshake, now: start, seed: 0 });
    conformance::run(&mut DelayedLink { handshake, now: start });
}

/// The handshake's parser reached with no socket, as the mutation harness reaches it, and
/// the proof that a datagram without its connection's token changes nothing read from
/// the transport's own counters.
fn net_transport_reaches_its_parser(bytes: &[u8], server: &UdpServer) -> Result<u64> {
    match UdpPacket::parse(bytes)? {
        UdpPacket::Hello { nonce } => {
            let mut reply = Vec::new();
            UdpPacket::Cookie { nonce, cookie: &[0; 32] }.encode(&mut reply)?;
            assert!(reply.len() <= bytes.len(), "no reply is larger than what it answers");
        }
        UdpPacket::Data { token, payload } => {
            let _data = (token, payload);
        }
        _ => {}
    }
    Ok(server.counters().without_token + server.counters().bad_cookie)
}

/// The network thread over each half, stopped and its half read afterwards.
fn net_transport_runs_the_thread(
    platform: &dyn Platform,
    server: ServerNetwork<UdpServer>,
    client: ClientNetwork<Impaired<UdpClient>>,
) -> Result<u64> {
    let server = NetworkThread::spawn(platform, "net-server", server)?;
    let client = NetworkThread::spawn(platform, "net-client", client)?;
    let client = client.stop()?;
    let server = server.stop()?;
    Ok(server.counters().malformed + client.counters().malformed + client.transport().dropped())
}

/// A player's key drawn once, from either source.
fn net_transport_draws_a_key(seed: Option<u64>) -> Result<PlayerKey> {
    match seed {
        Some(seed) => player_key(&mut SeededEntropy::new(seed)),
        None => {
            let mut system = SystemEntropy;
            let mut bytes = [0; 8];
            system.fill(&mut bytes)?;
            player_key(&mut system)
        }
    }
}

// ---- 2. `net-wire`: round trips, the two parse entries, the channel under its caps ----

fn net_wire_round_trips(
    registry: &Registry,
    form: WireForm,
    message: &ServerMessage,
) -> Result<()> {
    let schema = WireSchema::new(registry, form)?;
    let mut bytes = Vec::new();
    schema.encode_message(message, &mut bytes)?;
    let frame = compress(&bytes)?;
    assert_eq!(&schema.parse_message(&expand(&frame)?)?, message);
    let _protocol = schema.protocol();
    Ok(())
}

/// The mutation harness's two entries: every datagram either end can be sent goes
/// through one of these, and neither panics on any input.
fn net_wire_parses_anything(schema: &WireSchema, bytes: &[u8]) {
    match schema.parse_from_server(bytes) {
        Ok(FromServer::State(state)) => {
            let _len = schema.state_len(&state);
        }
        Ok(FromServer::Fragment(_) | FromServer::Receipt(_) | FromServer::End(_)) | Err(_) => {}
    }
    match parse_from_client(bytes) {
        Ok(FromClient::Fragment(fragment)) => {
            let _message = ClientMessage::parse(fragment.piece);
        }
        Ok(FromClient::Input(_) | FromClient::Receipt(_) | FromClient::End(_)) | Err(_) => {}
    }
}

/// A message through the channel: queued, fragmented within a budget, reassembled, handed
/// on, reported delivered.
fn net_wire_delivers_a_message(schema: &WireSchema, frame: Arc<[u8]>, now: Instant) -> Result<()> {
    let mut sender = ChannelSender::new(Direction::ToClient);
    let mut receiver = ChannelReceiver::new(Direction::ToClient);
    let sequence = sender.queue(frame)?;
    let round_trip = Duration::from_millis(80);
    let mut datagram = Vec::new();
    while sender.next(now, round_trip, &mut datagram).is_some() {
        if let FromServer::Fragment(fragment) = schema.parse_from_server(&datagram)? {
            receiver.fragment(now, fragment)?;
        }
        datagram.clear();
    }
    assert!(sender.begun(sequence));
    while let Some((_, message)) = receiver.take() {
        let _parsed = schema.parse_message(&expand(&message)?)?;
    }
    let mut delivered = Vec::new();
    sender.receipt(&receiver.receipt(), &mut delivered)?;
    receiver.receipt_sent();
    assert_eq!(delivered, [sequence]);
    assert!(!receiver.expired(now) && !receiver.owes_receipt() && sender.unreported() == 0);
    Ok(())
}

// ---- 3. `net-pack`: the packer by hand, as the ported models drive it ----

fn packer_config(schema: Arc<WireSchema>, atlas: RegionAtlas) -> PackerConfig {
    PackerConfig {
        schema,
        policy: RelevancePolicy { radius: 1, always: Default::default() },
        atlas,
        budget: SendBudget::default(),
        join: JoinBudget::default(),
    }
}

/// One tick of a model over the real packer: the gather, the answers to what it asked,
/// what a client's datagrams told, and what leaves. `document` is the model's cut of a
/// region at the tick, as `crates/net-host/tests/common` makes it.
fn net_pack_runs_a_model_tick(
    packer: &mut Packer,
    gathered: StagingFrame,
    now: Instant,
    document: &mut dyn FnMut(RegionId) -> Option<RegionRelevance>,
    upward: Vec<PackerInput>,
) -> Vec<(ConnectionId, Vec<u8>)> {
    let tick = gathered.tick;
    packer.handle(PackerInput::Gathered(gathered));
    for input in upward {
        packer.handle(input);
    }
    let mut out = Vec::new();
    packer.pack(now, &mut out);
    let mut datagrams = Vec::new();
    for output in out {
        match output {
            PackerOutput::Datagram { to, bytes } => datagrams.push((to, bytes)),
            PackerOutput::Cut(CutRequest { id, regions, .. }) => {
                let mut documents = Vec::new();
                let mut unavailable = Vec::new();
                for region in regions {
                    match document(region) {
                        Some(document) => documents.push(Arc::new(document)),
                        None => unavailable.push(region),
                    }
                }
                packer.handle(PackerInput::Cut { request: id, tick, unavailable });
                for document in documents {
                    packer.handle(PackerInput::Document { request: id, document });
                }
            }
            PackerOutput::End { .. }
            | PackerOutput::Ready { .. }
            | PackerOutput::Unready { .. }
            | PackerOutput::Resync { .. } => {}
        }
    }
    datagrams
}

/// What the proofs read: that no entity of an unopened region is named, and who holds a
/// place in the join budget.
fn net_pack_reads_an_interest(packer: &Packer, connection: ConnectionId, region: RegionId) -> bool {
    let named = packer.interest(connection).is_some_and(|interest| {
        interest.regions.is_open(region) && !interest.regions.is_ready(region)
    });
    named && !packer.joining().contains(&connection) && packer.counters().void_cuts == 0
}

// ---- 4. `net-client`: the receiver against a model packer's messages and datagrams ----

fn net_client_stages(
    schema: Arc<WireSchema>,
    messages: Vec<ServerMessage>,
    datagrams: &[Vec<u8>],
) -> Result<(Vec<Arc<StagedFrame>>, InterpolationReader)> {
    let (writer, reader) = InterpolationBuffer::split(MAX_ENTITIES_PER_CLIENT as u32);
    let mut receiver = Receiver::new(Arc::clone(&schema), writer);
    for message in messages {
        receiver.message(message)?;
    }
    for bytes in datagrams {
        if let Ok(FromServer::State(state)) = schema.parse_from_server(bytes) {
            // `Err` is a spawn with no slot: the connection ends and no claim was staged.
            let _staged: bool = receiver.state(&state)?;
        }
    }
    let _acks = receiver.acks();
    let mut received = Vec::new();
    receiver.take(&mut received);
    let frames = received
        .into_iter()
        .filter_map(|received| match received {
            Received::Frame(frame) => Some(frame),
            Received::Accepted(JoinAccepted { .. }) => None,
        })
        .collect();
    if receiver.counters().malformed > 0 {
        receiver.request_full();
    }
    Ok((frames, reader))
}

// ---- 5. `net-input`: both ends of input and the estimator ----

fn net_input_carries_a_sample(sample: PlayerInput, now: Instant) -> Result<Option<PlayerSample>> {
    let mut sender = InputSender::new();
    sender.push(Tick(100), sample);
    let mut datagram = Vec::new();
    let _sequence = sender.datagram(now, None, &mut datagram);
    let mut queue = InputQueue::new(Tick(100));
    if let FromClient::Input(input) = parse_from_client(&datagram)? {
        queue.receive(&input);
    }
    let taken = queue.take(Tick(100))?;
    let _applied: Option<Tick> = queue.applied();
    Ok(taken.map(|taken| taken.sample))
}

fn net_input_estimates(
    sender: &mut InputSender,
    schema: &WireSchema,
    datagram: &[u8],
    now: Instant,
) -> Option<ClockEstimate> {
    let mut estimator = ClockEstimator::new(ClockConfig::default());
    if let Ok(FromServer::State(state)) = schema.parse_from_server(datagram) {
        let round_trip = state.header.ack.and_then(|acks| sender.round_trip(now, acks, state.held));
        let sample = ClockSample { tick: state.header.tick, round_trip, margin: state.margin };
        estimator.observe(now, sample);
    }
    estimator.estimate(now)
}

// ---- 6. `server-net`: `lactose-app`'s `Server` over the server end ----

/// One frame of a server. `seat` is `app`'s table of player keys: the player and its
/// entity for a key whose seat is held or whose join has applied. `step` runs the tick
/// with its inputs and returns the gather. `cut` makes a region's document from the
/// world between runs, which `app` does on a background task.
#[expect(clippy::too_many_arguments, reason = "app's parts, each a parameter of the sketch")]
fn server_net_frame(
    session: &mut ServerSession,
    packer: &mut PackerTask,
    tick: Tick,
    now: Instant,
    seat: &mut dyn FnMut(PlayerKey) -> Option<(PlayerId, StableKey)>,
    step: &mut dyn FnMut(TickInput) -> StagingFrame,
    cut: &mut dyn FnMut(RegionId) -> Option<Arc<RegionRelevance>>,
    readiness: &mut BTreeMap<(PlayerId, RegionId), bool>,
) -> Result<()> {
    let mut events = Vec::new();
    session.poll(&mut events);
    let mut requests = Vec::new();
    for event in events {
        match event {
            ServerEvent::Connected { connection, key } => match seat(key) {
                Some((player, entity)) => session.admit(connection, player, entity),
                None => session.end(connection, EndReason::JoinEnded),
            },
            // A `Leave` in the next frame, unless another connection took the seat.
            ServerEvent::Disconnected { ended, .. } => {
                let _seat_taken = ended == Ended::Local(EndReason::SeatTaken);
            }
            ServerEvent::Cut(request) => requests.push(request),
            ServerEvent::Ready { player, region, .. } => {
                readiness.insert((player, region), true);
            }
            ServerEvent::Unready { player, region, .. } => {
                readiness.insert((player, region), false);
            }
            ServerEvent::Resync { request, .. } => {
                let _failed = matches!(request.reason, ResyncReason::AssetFailure(_));
            }
        }
    }
    let mut input = TickInput::default();
    session.inputs(tick, &mut input.inputs)?;
    let gathered = step(input);
    session.gathered(gathered);
    // Between runs, at the tick the gather was taken at: every request is answered here,
    // so two clients that ask in one frame share each document.
    for request in requests {
        let mut documents = Vec::new();
        let mut unavailable = Vec::new();
        for region in request.regions {
            match cut(region) {
                Some(document) => documents.push(document),
                None => unavailable.push(region),
            }
        }
        session.cut(request.id, tick, unavailable);
        for document in documents {
            session.document(request.id, document);
        }
    }
    let _next = packer.run(now);
    Ok(())
}

/// A server end made and its network half given to the thread.
fn server_net_starts(
    platform: &dyn Platform,
    address: SocketAddr,
    handshake: Handshake,
    config: PackerConfig,
) -> Result<(NetworkThread<ServerNetwork<UdpServer>>, ServerSession, PackerTask)> {
    let udp = UdpServerConfig {
        handshake,
        connections: 32,
        per_address: DEFAULT_CONNECTIONS_PER_ADDRESS,
    };
    let transport = UdpServer::bind(address, udp, Box::new(SystemEntropy))?;
    let (network, session, packer) = server(transport, config)?;
    Ok((NetworkThread::spawn(platform, "network", network)?, session, packer))
}

// ---- 7. `client-worlds`: `lactose-app`'s `Client` over the client end ----

/// One frame of a client. `push` hands a frame to the hold and the inboxes of both
/// worlds; `loaded` yields each region the client finished loading in both worlds, with
/// the stamp of its document; `failed` yields the resync the client asks for instead.
fn client_worlds_frame(
    session: &mut ClientSession,
    tick: Tick,
    sample: PlayerInput,
    now: Instant,
    push: &mut dyn FnMut(Arc<StagedFrame>),
    loaded: &mut dyn FnMut() -> Option<(RegionId, Tick)>,
    failed: &mut dyn FnMut() -> Option<ResyncRequest>,
) -> Option<Ended> {
    let mut events = Vec::new();
    session.poll(&mut events);
    let mut ended = None;
    for event in events {
        match event {
            ClientEvent::Connected => {}
            // The worlds are built at `accepted.tick`, and the hold is emptied.
            ClientEvent::Accepted(JoinAccepted { .. }) => {}
            ClientEvent::Frame(frame) => push(frame),
            ClientEvent::Ended(how) => ended = Some(how),
        }
    }
    while let Some((region, stamp)) = loaded() {
        session.ready(ClientReady { region, tick: stamp });
    }
    if let Some(request) = failed() {
        session.resync(request);
    }
    session.input(tick, sample);
    let _estimate: Option<ClockEstimate> = session.clock(now);
    ended
}

// ---- 8. `swarm` and the recorded `session`: many ends in one process, no thread ----

/// Thirty-two client ends and a server end over one loopback, each client behind a link
/// of its own seed, every half pumped from this thread at instants a fixed step apart:
/// what leaves is a function of the seeds.
fn swarm_pumps_its_ends(
    handshake: Handshake,
    schema: &Arc<WireSchema>,
    config: PackerConfig,
    start: Instant,
) -> Result<()> {
    let loopback = LoopbackConfig { handshake, connections: 32 };
    let (transport, dialer): (LoopbackServer, LoopbackDialer) = LoopbackServer::new(loopback);
    let (mut server_network, mut server_session, mut packer) = server(transport, config)?;
    let mut bots = Vec::new();
    for bot in 0..32u64 {
        let key = player_key(&mut SeededEntropy::new(bot))?;
        let poor = Impairment {
            delay: Duration::from_millis(50),
            jitter: Duration::from_millis(15),
            loss_permille: 20,
        };
        let link = ImpairedConfig { send: poor, receive: poor, seed: bot };
        let transport = Impaired::new(dialer.dial(handshake, &key.0)?, link);
        let config = ClientConfig {
            schema: Arc::clone(schema),
            slots: MAX_ENTITIES_PER_CLIENT as u32,
            clock: ClockConfig::default(),
            packets_per_second: 30,
        };
        bots.push(client(transport, config)?);
    }
    let mut now = start;
    let mut events = Vec::new();
    for _step in 0..600 {
        now += Duration::from_millis(1);
        let _due = server_network.pump(now);
        server_session.poll(&mut events);
        let _next = packer.run(now);
        for (network, session, _reader) in &mut bots {
            let _due = network.pump(now);
            let mut heard = Vec::new();
            session.poll(&mut heard);
        }
    }
    server_session.shutdown();
    let _closed = server_network.pump(now) >= now && server_network.closed();
    for (network, session, _reader) in &mut bots {
        session.leave();
        let _closed = network.closed() || session.closed();
    }
    Ok(())
}

/// The transport is read through the trait alone by everything above it.
fn any_transport_serves(transport: impl Transport, now: Instant) -> Vec<TransportEvent> {
    let mut transport = transport;
    let mut events = Vec::new();
    transport.poll(now, &mut events);
    events
}
