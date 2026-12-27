//! What 32 clients are told of the crowd of `walkers` (D204): the bytes of a state datagram by
//! component, the ticks between two sends of one walker's transform by how far it stands, and
//! the packer's pass. The figures `crates/net/README.md` quotes, read by hand; no gate.
//!
//! The server end of `lactose-net` runs over the scene `characters` cooks, each client on a link
//! of 100 ms round trip, 8 ms of jitter and 1% of loss each way, in an instant of its own that
//! no clock drives. A player of this content is a row with no transform, so of itself each
//! client would weigh the crowd by region alone; in one reading it does, and in the other it
//! is admitted with a walker for its entity, unclaimed, and is told from where that one walks.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use game_sim::walk::Walker;
use lactose_anim::{AnimParams, AnimState};
use lactose_app::{Server, Start, Workers, start_executor};
use lactose_core::{ComponentKey, PlayerId, StableKey, Tick};
use lactose_ecs::{LayoutConfig, RegionId};
use lactose_input::PlayerInput;
use lactose_math::{Scalar, Vec3};
use lactose_net::channel::{ChannelReceiver, ChannelSender, Direction};
use lactose_net::pack::{JoinBudget, PackerConfig, PackerCounters};
use lactose_net::random::{SeededEntropy, player_key};
use lactose_net::server::{PackerTask, ServerEvent, ServerNetwork, ServerSession, server};
use lactose_net::transport::{
    Impaired, ImpairedConfig, Impairment, LoopbackClient, LoopbackConfig, LoopbackDialer,
    LoopbackServer,
};
use lactose_net::wire::{
    ClientMessage, FromServer, InputDatagram, ServerMessage, StateDatagram, TransformForm,
    WireComponent, WireForm, WireSchema, WireSpawn, WireValue, encode_input, encode_receipt,
    expand,
};
use lactose_net_host::Handshake;
use lactose_net_host::handshake::{BoundaryBuildId, CookedDataHash, ProtocolHash};
use lactose_net_host::interest::{RelevancePolicy, SendBudget};
use lactose_net_host::message::ClientReady;
use lactose_net_host::packet::{AckField, EntityHandle, PacketSequence, TickHeader};
use lactose_net_host::transport::{ConnectionId, Transport, TransportEvent};
use lactose_physics_api::{Transform, Velocity};
use lactose_reflect::Reflect;
use lactose_sim::{RegionAtlas, SessionEvent, TickInput};
use lactose_task::Executor;

use crate::characters::{content, join, pinning, region, step};

const HANDSHAKE: Handshake =
    Handshake { protocol: ProtocolHash(1), build: BoundaryBuildId(2), cooked: CookedDataHash(3) };

/// A client's one connection, as its own end numbers it.
const TO_SERVER: ConnectionId = ConnectionId(1);

const PLAYERS: u32 = 32;
/// The ticks that settle the joins, and those that are read.
const BEFORE: u32 = 900;
const READ: u32 = 1200;

/// What an update of an unclaimed entity leaves out: a client reads neither of an entity it
/// does not predict.
const OMITS: [ComponentKey; 2] = [Velocity::KEY, AnimParams::KEY];

/// One client, as far as it answers and keeps what it was sent.
struct Bot {
    link: LoopbackClient,
    player: PlayerId,
    /// The entity it is admitted with.
    own: StableKey,
    connection: Option<ConnectionId>,
    receiver: ChannelReceiver,
    sender: ChannelSender,
    acks: Option<AckField>,
    input: PacketSequence,
    joined: bool,
    names: BTreeMap<EntityHandle, StableKey>,
    /// Each state datagram and its length.
    states: Vec<(usize, StateDatagram)>,
}

impl Bot {
    fn named<'a>(&mut self, spawns: impl IntoIterator<Item = &'a WireSpawn>) {
        self.names.extend(spawns.into_iter().map(|spawn| (spawn.handle, spawn.key())));
    }

    fn receive(&mut self, now: Instant, schema: &WireSchema) {
        let mut events = Vec::new();
        self.link.poll(now, &mut events);
        for event in events {
            let TransportEvent::Received(datagram) = event else { continue };
            match schema.parse_from_server(datagram.payload()).unwrap() {
                FromServer::State(state) => {
                    self.acks = Some(AckField::received(self.acks, state.header.sequence));
                    self.named(&state.spawns);
                    self.states.push((datagram.payload().len(), state));
                }
                FromServer::Fragment(fragment) => {
                    self.receiver.fragment(now, fragment).unwrap();
                    while let Some((_, message)) = self.receiver.take() {
                        self.hear(&schema.parse_message(&expand(&message).unwrap()).unwrap());
                    }
                }
                FromServer::Receipt(receipt) => {
                    self.sender.receipt(now, &receipt, &mut Vec::new()).unwrap();
                }
                FromServer::End(reason) => panic!("{reason:?}"),
            }
        }
    }

    /// Every region is loaded as it is told of.
    fn hear(&mut self, message: &ServerMessage) {
        let ready = match message {
            ServerMessage::Full(frame) => {
                self.joined = true;
                self.named(&frame.spawns);
                frame.regions.iter().map(|document| (document.region, document.stamp)).collect()
            }
            ServerMessage::Region { region, stamp, .. } => vec![(*region, *stamp)],
            _ => Vec::new(),
        };
        for (region, tick) in ready {
            let mut bytes = Vec::new();
            ClientMessage::Ready(ClientReady { region, tick }).encode(&mut bytes);
            self.sender.queue(Arc::from(bytes)).unwrap();
        }
    }

    /// Once a tick.
    fn send(&mut self, now: Instant, tick: u32) {
        if self.connection.is_none() {
            return;
        }
        let mut bytes = Vec::new();
        while self.sender.next(now, &mut bytes).is_some() {
            self.link.send(TO_SERVER, &bytes).unwrap();
            bytes.clear();
        }
        if tick.is_multiple_of(3) {
            encode_receipt(&self.receiver.receipt(), &mut bytes).unwrap();
            self.receiver.receipt_sent();
            self.link.send(TO_SERVER, &bytes).unwrap();
            bytes.clear();
        }
        let header = TickHeader { sequence: self.input, tick: Tick(tick + 5), ack: self.acks };
        self.input = self.input.next();
        let samples = vec![PlayerInput::IDLE; 8];
        encode_input(&InputDatagram { header, samples }, &mut bytes).unwrap();
        self.link.send(TO_SERVER, &bytes).unwrap();
    }
}

struct Run {
    server: Option<Server>,
    session: ServerSession,
    packer: PackerTask,
    network: ServerNetwork<Impaired<LoopbackServer>>,
    dialer: LoopbackDialer,
    schema: Arc<WireSchema>,
    bots: Vec<Bot>,
    /// The entity each player has claimed.
    claims: BTreeMap<PlayerId, StableKey>,
    now: Instant,
    passes: Vec<Duration>,
    /// Where each entity with a transform stood at each tick.
    places: BTreeMap<u32, BTreeMap<StableKey, Vec3>>,
}

impl Run {
    fn dial(&mut self, player: PlayerId, own: StableKey) {
        let key = player_key(&mut SeededEntropy::new(player.0.into())).unwrap();
        self.bots.push(Bot {
            link: self.dialer.dial(HANDSHAKE, &key.0).unwrap(),
            player,
            own,
            connection: None,
            receiver: ChannelReceiver::new(Direction::ToClient),
            sender: ChannelSender::new(Direction::ToServer),
            acks: None,
            input: PacketSequence::default(),
            joined: false,
            names: BTreeMap::new(),
            states: Vec::new(),
        });
    }

    fn step(&mut self, executor: &Executor) {
        self.now += Duration::from_secs(1) / 60;
        let mut idle = |_| Some(TickInput::default());
        let server = self.server.take().expect("given back");
        let stepped = executor.block_on(server.frame(executor, self.now, &mut idle));
        let (server, output) = stepped.map_err(Box::new).expect("the step");
        assert_eq!(output.ticks, 1);
        for (&key, claim) in &output.gathered.claims {
            self.claims.extend(claim.map(|player| (player, key)));
        }
        self.session.gathered(output.gathered);
        let mut events = Vec::new();
        self.session.poll(&mut events);
        for event in events {
            match event {
                // Connections are numbered in the order the links were dialled.
                ServerEvent::Connected { connection, .. } => {
                    let bot = self.bots.iter_mut().find(|bot| bot.connection.is_none());
                    let bot = bot.expect("one that dialled");
                    bot.connection = Some(connection);
                    self.session.admit(connection, bot.player, bot.own);
                }
                ServerEvent::Cut(request) => {
                    self.session.cut(request.id, Vec::new()).unwrap();
                    for region in request.regions {
                        let document = Arc::new(server.relevance(executor, region).unwrap());
                        self.session.document(request.id, document);
                    }
                }
                ServerEvent::Disconnected { ended, .. } => panic!("{ended:?}"),
                _ => {}
            }
        }
        let (tick, world) = (server.tick().0, server.simulation().world());
        let walkers = world.entities_in(region());
        let stands =
            |key| world.get::<Transform>(key).map(|transform| (key, transform.translation));
        self.places.insert(tick, walkers.filter_map(stands).collect());
        self.server = Some(server);

        let at = Instant::now();
        self.packer.run(self.now);
        self.passes.push(at.elapsed());
        for quarter in 0..4 {
            let now = self.now + Duration::from_micros(4166) * quarter;
            self.network.pump(now);
            for bot in &mut self.bots {
                bot.receive(now, &self.schema);
                if quarter == 0 {
                    bot.send(now, tick);
                }
            }
        }
    }
}

/// What the bots were sent, by component.
fn print_bytes(run: &Run) -> BTreeMap<ComponentKey, usize> {
    let states: Vec<&(usize, StateDatagram)> =
        run.bots.iter().flat_map(|bot| &bot.states).collect();
    let mut by: BTreeMap<ComponentKey, (usize, usize)> = BTreeMap::new();
    let (mut bytes, mut entities) = (0, 0);
    for (length, state) in &states {
        bytes += length;
        let rows = state.rows.iter().map(|row| row.handle);
        let named: BTreeSet<EntityHandle> =
            rows.chain(state.spawns.iter().map(|spawn| spawn.handle)).collect();
        entities += named.len();
        let rows = state.rows.iter().map(|row| &row.component);
        for WireComponent { component, value } in
            rows.chain(state.spawns.iter().flat_map(|spawn| &spawn.components))
        {
            let size = match value {
                WireValue::Exact(bytes) => bytes.len(),
                WireValue::Quantised { rest, .. } => 12 + 8 + rest.len(),
            };
            let of = by.entry(*component).or_default();
            *of = (of.0 + 1, of.1 + size);
        }
    }
    let count = states.len() as f64;
    let (length, entities) = (bytes as f64 / count, entities as f64 / count);
    println!("  {count} state datagrams of {length:.0} bytes and {entities:.2} entities");
    let server = run.server.as_ref().expect("given back");
    let registry = server.simulation().world().registry();
    for (&key, &(rows, size)) in &by {
        let name = registry.iter().find(|info| info.key() == key).map_or("?", |info| info.name());
        let (rows, size) = (rows as f64 / count, size as f64 / count);
        println!("    {name}: {size:.0} bytes in {rows:.2} rows");
    }
    by.into_iter().map(|(key, (rows, _))| (key, rows)).collect()
}

/// The ticks between two sends of one walker's transform to one client, by how far the walker
/// stood from the client's own entity at the second.
fn print_waits(run: &Run) {
    let mut waits: BTreeMap<u8, Vec<u32>> = BTreeMap::new();
    for bot in &run.bots {
        let mut last: BTreeMap<StableKey, u32> = BTreeMap::new();
        for (_, state) in &bot.states {
            let tick = state.header.tick.0;
            let moved = state.rows.iter().filter(|row| row.component.component == Transform::KEY);
            for key in moved.map(|row| bot.names[&row.handle]) {
                let Some(before) = last.insert(key, tick) else { continue };
                let places = &run.places[&tick];
                let squared = places.get(&bot.own).zip(places.get(&key));
                let squared = squared.map(|(own, at)| (*at - *own).length_squared());
                let within = |metres: i32| {
                    squared.is_some_and(|squared| squared <= Scalar::from_i32(metres * metres))
                };
                let at = match () {
                    () if within(8) => 8,
                    () if within(32) => 32,
                    () => u8::MAX,
                };
                waits.entry(at).or_default().push(tick - before);
            }
        }
    }
    for (at, waits) in &mut waits {
        waits.sort_unstable();
        let at = if *at == u8::MAX { "the rest".into() } else { format!("within {at} m") };
        let mean = waits.iter().map(|&wait| f64::from(wait)).sum::<f64>() / waits.len() as f64;
        let nth = |permille: usize| waits[(waits.len() - 1) * permille / 1000];
        println!(
            "    a transform, {at}: {} waits, mean {mean:.1} ticks, median {}, P95 {}, longest {}",
            waits.len(),
            nth(500),
            nth(950),
            nth(1000)
        );
    }
}

/// One reading: whether each client is admitted with a walker for its entity, and what the
/// updates leave out.
fn read(name: &str, among: bool, omits: &[ComponentKey]) {
    println!("{name}:");
    let executor = start_executor(Workers::default()).unwrap();
    let content = content();
    let layout = &content.cooked.layout;
    let all: Vec<RegionId> = layout.entries().iter().map(|entry| RegionId(entry.region)).collect();
    let mut world = pinning(&executor, LayoutConfig::default(), &content, all, Start::Fresh);
    // The first loads the region and spawns the crowd; the others are seated once it stands.
    world = step(&executor, world, join(PlayerId(1)));
    for _ in 0..2 {
        world = step(&executor, world, TickInput::default());
    }
    let mut others = TickInput::default();
    for player in 2..=PLAYERS {
        others.sessions.insert(PlayerId(player), SessionEvent::Join { region: region() });
    }
    world = step(&executor, world, others);

    let offset = |at: usize| u16::try_from(at).unwrap();
    let form = WireForm {
        transform: Some(TransformForm {
            component: Transform::KEY,
            translation: offset(core::mem::offset_of!(Transform, translation)),
            rotation: offset(core::mem::offset_of!(Transform, rotation)),
        }),
        phase: None,
        origins: BTreeMap::new(),
    };
    let schema = WireSchema::new(world.simulation().world().registry(), form);
    let schema = Arc::new(schema.unwrap());
    let config = PackerConfig {
        schema: Arc::clone(&schema),
        policy: RelevancePolicy { radius: 3 },
        atlas: RegionAtlas::from_layout(layout).unwrap(),
        budget: SendBudget::default(),
        join: JoinBudget::default(),
        unclaimed_omits: omits.iter().copied().collect(),
    };
    let link = LoopbackConfig { handshake: HANDSHAKE, connections: 64 };
    let (link, dialer) = LoopbackServer::new(link);
    let way = Impairment {
        delay: Duration::from_millis(50),
        jitter: Duration::from_millis(8),
        loss_permille: 10,
    };
    let link = Impaired::new(link, ImpairedConfig { send: way, receive: way, seed: 1 });
    let (network, session, packer) = server(link, config).unwrap();
    let now = Instant::now();
    world.resync(now);
    let mut run = Run {
        server: Some(world),
        session,
        packer,
        network,
        dialer,
        schema,
        bots: Vec::new(),
        claims: BTreeMap::new(),
        now,
        passes: Vec::new(),
        places: BTreeMap::new(),
    };
    for _ in 0..600 {
        run.step(&executor);
    }

    let world = run.server.as_ref().unwrap().simulation().world();
    let mut crowd: Vec<StableKey> =
        world.entities_in(region()).filter(|&key| world.get::<Walker>(key).is_some()).collect();
    crowd.sort_unstable();
    println!("  {} walkers", crowd.len());
    let owns: Vec<StableKey> = if among {
        crowd.into_iter().step_by(8).collect()
    } else {
        run.claims.values().copied().collect()
    };
    assert_eq!(owns.len(), PLAYERS as usize);
    for (player, own) in (1..=PLAYERS).zip(owns) {
        run.dial(PlayerId(player), own);
    }
    for _ in 0..BEFORE {
        run.step(&executor);
    }
    assert!(run.bots.len() == PLAYERS as usize && run.bots.iter().all(|bot| bot.joined));
    run.passes.clear();
    for bot in &mut run.bots {
        bot.states.clear();
    }
    for _ in 0..READ {
        run.step(&executor);
    }

    let rows = print_bytes(&run);
    print_waits(&run);
    let PackerCounters { claimed, close, close_in_crowd, around, rest, .. } =
        run.packer.packer().counters();
    println!("  the packer's counts, from the join on:");
    println!(
        "    {claimed:?}\n    {close:?}, {close_in_crowd:?} in a crowd\n    {around:?}\n    {rest:?}"
    );
    run.passes.sort_unstable();
    let nth = |permille: usize| run.passes[(run.passes.len() - 1) * permille / 1000];
    let [median, p95, p99, most] = [500, 950, 990, 1000].map(nth);
    println!("  a pass: median {median:?}, P95 {p95:?}, P99 {p99:?}, most {most:?}");
    for omitted in omits {
        assert_eq!(rows.get(omitted), None, "{omitted:?} was sent after the join");
    }
    assert!(rows.contains_key(&AnimState::KEY));
    run.server.take().unwrap().shutdown();
    content.executor.shutdown();
}

#[test]
#[ignore = "a measurement, run by hand in release"]
fn what_32_clients_are_told_of_a_crowd() {
    read("as built before D204, by region with nothing left out", false, &[]);
    read("by region", false, &OMITS);
    read("each client from a walker's place", true, &OMITS);
}
