//! A world and its clients made by hand: the frames a gather would give, the answers a
//! session would, and peers that report what a test has them report, each at an instant the
//! test gives.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lactose_asset_api::{AssetId, AssetVersion, VersionTable};
use lactose_core::{ComponentKey, NetId, PlainArray, PlayerId, PredictionKey, StableKey, Tick};
use lactose_ecs::{LogEntry, RegionId, RegionMode, StructuralChange};
use lactose_math::{Quat, Vec3};
use lactose_net_api::{OverlayPayload, RegionChange, RegionRelevance, StagingFrame};
use lactose_net_host::interest::{ClientInterest, RelevancePolicy, SendBudget};
use lactose_net_host::message::{ClientReady, EndReason, ResyncReason, ResyncRequest};
use lactose_net_host::packet::{AckField, PacketSequence};
use lactose_net_host::transport::ConnectionId;
use lactose_reflect::{Reflect, Registry, component};
use lactose_sim::{RegionAtlas, RegionCell};

use crate::channel::{ChannelReceiver, Direction};
use crate::pack::{
    CutId, CutRequest, JoinBudget, Packer, PackerConfig, PackerCounters, PackerInput, PackerOutput,
};
use crate::random::{Entropy, SeededEntropy};
use crate::wire::{
    Fragment, FromServer, FullFrame, ServerMessage, StateDatagram, TransformForm, WireForm,
    WireSchema, expand,
};

/// Holds the transform.
#[component(key = "pack::stand", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Stand {
    #[field(id = 1)]
    pub translation: Vec3,
    #[field(id = 2)]
    pub rotation: Quat,
}

/// A few bytes.
#[component(key = "pack::count", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Count(#[field(id = 1)] pub u64);

/// Two of these are more than a state datagram holds.
#[component(key = "pack::bulk", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Bulk(#[field(id = 1)] pub PlainArray<u64, 75>);

/// See [`Bulk`].
#[component(key = "pack::ballast", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Ballast(#[field(id = 1)] pub PlainArray<u64, 75>);

pub const R1: RegionId = RegionId(1);
pub const R2: RegionId = RegionId(2);
pub const R3: RegionId = RegionId(3);
pub const R4: RegionId = RegionId(4);

/// The entities of one asset table that alone takes more than half of what a message
/// carries: noise, which no compressor shortens.
pub const HALF: usize = 48_000;
/// One that no message carries.
pub const OVER: usize = 90_000;

pub fn schema() -> Arc<WireSchema> {
    let mut registry = Registry::new();
    registry.register::<Stand>().expect("a new key");
    registry.register::<Count>().expect("a new key");
    registry.register::<Bulk>().expect("a new key");
    registry.register::<Ballast>().expect("a new key");
    let at = |offset| u16::try_from(offset).expect("small");
    let form = WireForm {
        transform: Some(TransformForm {
            component: Stand::KEY,
            translation: at(core::mem::offset_of!(Stand, translation)),
            rotation: at(core::mem::offset_of!(Stand, rotation)),
        }),
        phase: None,
        origins: BTreeMap::new(),
    };
    Arc::new(WireSchema::new(&registry, form).expect("the form fits the registry"))
}

/// The regions in a row, each one cell from the next.
pub fn row(regions: &[RegionId]) -> RegionAtlas {
    let mut atlas = RegionAtlas::new();
    for (&region, x) in regions.iter().zip(0..) {
        atlas.insert(region, RegionCell { x, y: 0 }).expect("each once");
    }
    atlas
}

pub fn key(n: u64) -> StableKey {
    StableKey::Net(NetId::from_bits(n).expect("not zero"))
}

pub fn count(n: u64) -> Row {
    (Count::KEY, n.to_le_bytes().to_vec())
}

pub fn bulk(n: u8) -> Row {
    (Bulk::KEY, vec![n; size_of::<Bulk>()])
}

pub fn ballast(n: u8) -> Row {
    (Ballast::KEY, vec![n; size_of::<Ballast>()])
}

pub type Row = (ComponentKey, Vec<u8>);

struct Entity {
    region: RegionId,
    rows: BTreeMap<ComponentKey, Vec<u8>>,
    claim: Option<PlayerId>,
}

/// One client, as far as the packer sees one.
pub struct Peer {
    pub id: ConnectionId,
    /// Whether nothing of it arrives.
    pub silent: bool,
    /// Whether the link loses the state datagrams it is sent.
    pub loses: bool,
    /// Whether it acknowledges the state datagrams it is sent.
    pub acknowledges: bool,
    /// Whether it acknowledges each region it is sent, as loaded.
    pub loads: bool,
    /// How long it keeps back each fragment after the last it reported.
    pub dribble: Option<Duration>,
    dribbled: Option<Instant>,
    kept: BTreeMap<(u16, u16), Vec<u8>>,
    receiver: ChannelReceiver,
    pub acks: Option<AckField>,
    input: PacketSequence,
    /// Each datagram it was sent, with its instant.
    pub datagrams: Vec<(Instant, Vec<u8>)>,
    pub states: Vec<StateDatagram>,
    /// Each fragment it was sent, with its instant: the message, the index and how many the
    /// message has.
    pub fragments: Vec<(Instant, u16, u16, u16)>,
    /// Each message, with the tick it was handed on at.
    pub messages: Vec<(u32, ServerMessage)>,
    pub ended: Option<EndReason>,
}

impl Peer {
    /// Each full frame it was handed, with the tick it was.
    pub fn frames(&self) -> Vec<(u32, &FullFrame)> {
        let mut frames = Vec::new();
        for (at, message) in &self.messages {
            if let ServerMessage::Full(frame) = message {
                frames.push((*at, frame));
            }
        }
        frames
    }

    /// What it was told of `region` outside a full frame, in order.
    pub fn changes(&self, region: RegionId) -> Vec<&RegionChange> {
        let mut changes = Vec::new();
        for (_, message) in &self.messages {
            if let ServerMessage::Region { region: of, change, .. } = message
                && *of == region
            {
                changes.push(change);
            }
        }
        changes
    }
}

/// See the module's text.
pub struct Hand {
    pub packer: Packer,
    pub tick: u32,
    /// The instant of tick zero.
    pub epoch: Instant,
    entities: BTreeMap<StableKey, Entity>,
    binds: BTreeMap<PredictionKey, NetId>,
    next: StagingFrame,
    pub peers: BTreeMap<ConnectionId, Peer>,
    /// Whether requests are answered as they are made.
    pub answers: bool,
    /// Whether an answered request's documents are handed over with the answer.
    pub documents: bool,
    pub unavailable: BTreeSet<RegionId>,
    /// The regions whose documents are refused.
    pub refused: BTreeSet<RegionId>,
    /// The entries of each region's asset table.
    pub tables: BTreeMap<RegionId, usize>,
    pub requests: Vec<(u32, CutRequest)>,
    /// What the packer gave back beside datagrams and requests.
    pub told: Vec<PackerOutput>,
    /// Every datagram of every connection, in order.
    pub sent: Vec<(ConnectionId, Vec<u8>)>,
    /// The most datagrams one call of `pack` gave one connection.
    pub burst: usize,
}

impl Hand {
    /// A packer over `regions` in a row, each client's radius wide enough for all.
    pub fn new(regions: &[RegionId]) -> Self {
        Self::with(PackerConfig {
            schema: schema(),
            policy: RelevancePolicy { radius: 8 },
            atlas: row(regions),
            budget: SendBudget { packets_per_second: 60, ..SendBudget::default() },
            join: JoinBudget::default(),
            unclaimed_omits: BTreeSet::new(),
        })
    }

    pub fn with(config: PackerConfig) -> Self {
        Self {
            packer: Packer::new(config),
            tick: 0,
            epoch: Instant::now(),
            entities: BTreeMap::new(),
            binds: BTreeMap::new(),
            next: StagingFrame::new(Tick(1)),
            peers: BTreeMap::new(),
            answers: true,
            documents: true,
            unavailable: BTreeSet::new(),
            refused: BTreeSet::new(),
            tables: BTreeMap::new(),
            requests: Vec::new(),
            told: Vec::new(),
            sent: Vec::new(),
            burst: 0,
        }
    }

    // ---- The world, each change in the next frame ----

    fn log(&mut self, change: StructuralChange) {
        self.next.push_structural(LogEntry { tick: self.next.tick, change });
    }

    pub fn spawn(&mut self, key: StableKey, region: RegionId, rows: &[Row]) {
        self.log(StructuralChange::Spawned { key, region });
        let entity = Entity { region, rows: BTreeMap::new(), claim: None };
        assert!(self.entities.insert(key, entity).is_none(), "{key:?} is live");
        for row in rows {
            self.set(key, row.clone());
        }
    }

    pub fn set(&mut self, key: StableKey, (component, bytes): Row) {
        let entity = self.entities.get_mut(&key).expect("a live entity");
        self.next.push_row(entity.region, key, component, self.next.tick, &bytes);
        entity.rows.insert(component, bytes);
    }

    pub fn unset(&mut self, key: StableKey, component: ComponentKey) {
        self.log(StructuralChange::Removed { key, component });
        self.entities.get_mut(&key).expect("a live entity").rows.remove(&component);
    }

    pub fn despawn(&mut self, key: StableKey) {
        let region = self.entities.remove(&key).expect("a live entity").region;
        self.log(StructuralChange::Despawned { key, region });
    }

    pub fn move_to(&mut self, key: StableKey, to: RegionId) {
        let entity = self.entities.get_mut(&key).expect("a live entity");
        let from = std::mem::replace(&mut entity.region, to);
        self.log(StructuralChange::Moved { key, from, to });
    }

    pub fn claim(&mut self, key: StableKey, claim: Option<PlayerId>) {
        self.entities.get_mut(&key).expect("a live entity").claim = claim;
        self.next.claims.insert(key, claim);
    }

    pub fn bind(&mut self, origin: PredictionKey, net: NetId) {
        self.binds.insert(origin, net);
        self.next.binds.insert(origin, net);
    }

    /// Has the next frame be of a gather that started over.
    pub fn regather(&mut self) {
        let mut frame = StagingFrame::new(self.next.tick);
        frame.full = true;
        for (&key, entity) in &self.entities {
            for (&component, bytes) in &entity.rows {
                frame.push_row(entity.region, key, component, frame.tick, bytes);
            }
            if entity.claim.is_some() {
                frame.claims.insert(key, entity.claim);
            }
        }
        frame.binds.clone_from(&self.binds);
        self.next = frame;
    }

    // ---- The connections ----

    /// Connects and admits a player whose entity is `own`.
    pub fn admit(&mut self, n: u64, own: StableKey) -> ConnectionId {
        let connection = self.connect(n);
        let player = player(n);
        self.packer.handle(PackerInput::Admit { connection, player, entity: own });
        connection
    }

    pub fn connect(&mut self, n: u64) -> ConnectionId {
        let connection = ConnectionId(u32::try_from(n).expect("small"));
        self.packer.handle(PackerInput::Connected { connection });
        let peer = Peer {
            id: connection,
            silent: false,
            loses: false,
            acknowledges: true,
            loads: true,
            dribble: None,
            dribbled: None,
            kept: BTreeMap::new(),
            receiver: ChannelReceiver::new(Direction::ToClient),
            acks: None,
            input: PacketSequence::default(),
            datagrams: Vec::new(),
            states: Vec::new(),
            fragments: Vec::new(),
            messages: Vec::new(),
            ended: None,
        };
        self.peers.insert(connection, peer);
        connection
    }

    pub fn peer(&mut self, connection: ConnectionId) -> &mut Peer {
        self.peers.get_mut(&connection).expect("connected")
    }

    pub fn interest(&self, connection: ConnectionId) -> &ClientInterest {
        self.packer.interest(connection).expect("admitted")
    }

    pub fn counters(&self) -> PackerCounters {
        self.packer.counters()
    }

    /// An input datagram of `connection` that acknowledges `acks`.
    pub fn acknowledge(&mut self, connection: ConnectionId, acks: Option<AckField>) {
        let at = self.now();
        let peer = self.peer(connection);
        let sequence = peer.input;
        peer.input = sequence.next();
        self.packer.handle(PackerInput::InputReceived { connection, sequence, at, acks });
    }

    /// What the input queue gave at the tick of the next frame.
    pub fn apply(&mut self, connection: ConnectionId, substituted: bool) {
        let tick = Tick(self.tick + 1);
        self.packer.handle(PackerInput::Applied { connection, tick, substituted, margin: 2 });
    }

    pub fn ask(&mut self, connection: ConnectionId) {
        let request = ResyncRequest { tick: Tick(self.tick), reason: ResyncReason::BehindCatchUp };
        self.packer.handle(PackerInput::Resync { connection, request });
    }

    // ---- Time ----

    pub fn now(&self) -> Instant {
        self.instant(self.tick)
    }

    pub fn instant(&self, tick: u32) -> Instant {
        self.epoch + Duration::from_secs(1) * tick / 60
    }

    /// One tick: the frame, what the packer makes of it and what the peers say to that, which
    /// arrives before the next.
    pub fn step(&mut self) {
        self.gather();
        self.pack_at(self.now());
        self.report();
    }

    pub fn steps(&mut self, ticks: u32) {
        for _ in 0..ticks {
            self.step();
        }
    }

    /// Steps until `done`, for `most` ticks at most, and returns how many it took.
    pub fn until(&mut self, most: u32, done: impl Fn(&Self) -> bool) -> u32 {
        for n in 0..most {
            if done(self) {
                return n;
            }
            self.step();
        }
        assert!(done(self), "not in {most} ticks");
        most
    }

    /// The next tick's frame.
    pub fn gather(&mut self) {
        self.tick += 1;
        let next = StagingFrame::new(Tick(self.tick + 1));
        let mut frame = std::mem::replace(&mut self.next, next);
        assert_eq!(frame.tick, Tick(self.tick));
        frame.finish();
        self.packer.handle(PackerInput::Gathered(frame));
    }

    /// Packs at `now` until the packer asks for nothing it is answered.
    pub fn pack_at(&mut self, now: Instant) {
        loop {
            let mut out = Vec::new();
            self.packer.pack(now, &mut out);
            let mut asked = Vec::new();
            let mut burst: BTreeMap<ConnectionId, usize> = BTreeMap::new();
            for output in out {
                match output {
                    PackerOutput::Datagram { to, bytes } => {
                        *burst.entry(to).or_default() += 1;
                        self.sent.push((to, bytes.clone()));
                        self.peer(to).datagrams.push((now, bytes.clone()));
                        self.arrive(to, now, &bytes);
                    }
                    PackerOutput::Cut(request) => {
                        self.requests.push((self.tick, request.clone()));
                        asked.push(request);
                    }
                    PackerOutput::End { connection, reason } => {
                        let ended = self.peer(connection).ended.replace(reason);
                        assert_eq!(ended, None, "ended once");
                    }
                    other => self.told.push(other),
                }
            }
            self.burst = self.burst.max(burst.into_values().max().unwrap_or(0));
            if !self.answers || asked.is_empty() {
                return;
            }
            for request in asked {
                self.answer(&request);
            }
        }
    }

    /// Answers a request at the present tick, and hands over its documents or refuses them.
    pub fn answer(&mut self, request: &CutRequest) {
        let held = |region: &&RegionId| self.unavailable.contains(region);
        let unavailable: Vec<RegionId> = request.regions.iter().filter(held).copied().collect();
        self.packer.handle(PackerInput::Cut {
            request: request.id,
            tick: Tick(self.tick),
            unavailable: unavailable.clone(),
        });
        if self.documents {
            let cut = request.regions.iter().filter(|region| !unavailable.contains(region));
            for &region in cut {
                self.hand_over(request.id, region, self.tick);
            }
        }
    }

    /// Hands over the document of `region` cut at `tick`, or refuses it.
    pub fn hand_over(&mut self, request: CutId, region: RegionId, tick: u32) {
        let input = if self.refused.contains(&region) {
            PackerInput::Refused { request, region }
        } else {
            let document = Arc::new(self.document(region, tick));
            PackerInput::Document { request, document }
        };
        self.packer.handle(input);
    }

    pub fn document(&self, region: RegionId, tick: u32) -> RegionRelevance {
        relevance(region, tick, self.tables.get(&region).copied().unwrap_or(0))
    }

    fn arrive(&mut self, to: ConnectionId, now: Instant, bytes: &[u8]) {
        let schema = Arc::clone(&self.packer.shared.config.schema);
        let tick = self.tick;
        let peer = self.peer(to);
        assert_eq!(peer.ended, None, "nothing is sent to one that ended");
        match schema.parse_from_server(bytes).expect("the packer's bytes parse") {
            FromServer::State(state) => {
                if !peer.loses {
                    peer.acks = Some(AckField::received(peer.acks, state.header.sequence));
                }
                peer.states.push(state);
            }
            FromServer::Fragment(fragment) => {
                let id = (fragment.message.0, fragment.index);
                peer.fragments.push((now, fragment.message.0, fragment.index, fragment.count));
                if peer.dribble.is_some() {
                    peer.kept.insert(id, bytes.to_vec());
                } else {
                    peer.take(&schema, now, tick, fragment);
                }
            }
            other => panic!("the packer sends no {other:?}"),
        }
    }

    /// What the peers report of what they have.
    fn report(&mut self) {
        let (now, tick) = (self.now(), Tick(self.tick));
        let schema = Arc::clone(&self.packer.shared.config.schema);
        let mut inputs = Vec::new();
        for (&connection, peer) in &mut self.peers {
            if peer.silent || peer.ended.is_some() {
                continue;
            }
            if let Some(every) = peer.dribble {
                let next = peer.dribbled.map(|at| at + every);
                if next.is_none_or(|next| next <= now)
                    && let Some((_, bytes)) = peer.kept.pop_first()
                {
                    let Ok(FromServer::Fragment(fragment)) = schema.parse_from_server(&bytes)
                    else {
                        unreachable!("kept as a fragment");
                    };
                    peer.take(&schema, now, tick.0, fragment);
                    peer.dribbled = Some(now);
                }
            }
            inputs.push(PackerInput::Receipt {
                connection,
                at: now,
                receipt: peer.receiver.receipt(),
            });
            for (_, message) in peer.messages.iter().filter(|&&(at, _)| at == tick.0) {
                if !peer.loads {
                    continue;
                }
                let mut ready = |region, stamp| {
                    let ready = ClientReady { region, tick: stamp };
                    inputs.push(PackerInput::Ready { connection, ready });
                };
                match message {
                    ServerMessage::Full(frame) => {
                        for document in &frame.regions {
                            ready(document.region, document.stamp);
                        }
                    }
                    ServerMessage::Region {
                        region,
                        stamp,
                        change: RegionChange::Relevant(_),
                        ..
                    } => ready(*region, *stamp),
                    _ => {}
                }
            }
            if peer.acknowledges {
                let sequence = peer.input;
                peer.input = sequence.next();
                let acks = peer.acks;
                inputs.push(PackerInput::InputReceived { connection, sequence, at: now, acks });
            }
        }
        for input in inputs {
            self.packer.handle(input);
        }
    }
}

impl Peer {
    fn take(&mut self, schema: &WireSchema, now: Instant, tick: u32, fragment: Fragment<'_>) {
        self.receiver.fragment(now, fragment).expect("a sender's fragment");
        while let Some((_, frame)) = self.receiver.take() {
            let message = expand(&frame).expect("one frame");
            self.messages.push((tick, schema.parse_message(&message).expect("it parses")));
        }
    }
}

pub fn player(n: u64) -> PlayerId {
    PlayerId(u32::try_from(n).expect("small"))
}

/// `entries` assets, drawn from `seed`.
/// A region as it was cooked, with a table of so many entries, or none.
pub fn relevance(region: RegionId, tick: u32, entries: usize) -> RegionRelevance {
    RegionRelevance {
        region,
        stamp: Tick(tick),
        mode: RegionMode::Simulated,
        seed: region.0,
        baseline_hash: 0,
        overlay: OverlayPayload::Cooked,
        resources: Vec::new(),
        transient_resources: Vec::new(),
        assets: (entries > 0).then(|| table(region.0, entries)),
    }
}

pub fn table(seed: u64, entries: usize) -> VersionTable {
    let mut draws = SeededEntropy::new(seed);
    let mut word = || {
        let mut word = [0; 8];
        draws.fill(&mut word).expect("a seeded source never fails");
        u64::from_le_bytes(word)
    };
    let mut table = VersionTable::new();
    for _ in 0..entries {
        let version = AssetVersion::from_bits(word() | 1).expect("not zero");
        table.set(AssetId::from_bits(word()), version);
    }
    table
}
