//! Whole sessions drawn from a seed: a few clients whose players walk, a server that answers
//! late or not at all, and a link that loses, repeats and reorders. Each part is drawn anew:
//! what is sent, how often the packer runs in one tick, how many of the frames given are two
//! merged, how many a client applies in one step.
//!
//! It is a second model beside the one of `common`. The two share what ships and nothing
//! else, so that what one leaves out by its shape the other may meet: here the player's own
//! entity crosses regions, and the packer runs up to eight times a tick or never.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lactose_asset_api::{AssetFailure, AssetId, VersionTable};
use lactose_core::{ComponentKey, ErrorKind, NetId, PlayerId, PredictionKey, StableKey, Tick};
use lactose_ecs::{LogEntry, RegionId, RegionMode, StructuralChange};
use lactose_math::{Quat, Scalar, Vec3};
use lactose_net_api::{RegionChange, StagingFrame};
use lactose_net_host::interest::{RelevancePolicy, SendBudget};
use lactose_net_host::message::{ClientReady, ResyncReason, ResyncRequest};
use lactose_net_host::packet::{AckField, PacketSequence};
use lactose_net_host::transport::ConnectionId;
use lactose_reflect::{Reflect, bytemuck};
use lactose_sim::{AssetFailureEvent, TimeScale};

use super::hand::*;
use super::model::Rng;
use crate::pack::{CutId, CutRequest, JoinBudget, Packer, PackerConfig, PackerInput, PackerOutput};
use crate::wire::{Receipt, WireSchema, WireValue};

mod client;

use client::{Client, Placed, Rows, Side};

/// The parts of a tick at which something arrives, is answered, is packed and is applied.
const QUARTERS: u64 = 4;

struct Entity {
    region: RegionId,
    rows: Rows,
    claim: Option<PlayerId>,
    net: NetId,
}

/// What a client sends.
#[derive(Clone)]
enum Said {
    Input(PacketSequence, Option<AckField>),
    Receipt(Receipt),
    Ready(ClientReady),
    Resync,
}

/// What one session is like. The chances are of a thousand, the delays the most, in quarters
/// of a tick.
#[derive(Clone, Copy, Debug)]
struct Setup {
    players: u64,
    regions: u64,
    ticks: u32,
    budget: SendBudget,
    places: usize,
    loss: u64,
    repeats: u64,
    latency: u64,
    /// How many times a tick at most something of an entity changes.
    churn: u64,
    /// A tick's chance that a player's own entity crosses into another region.
    crossing: u64,
    gather: u64,
    merge: u64,
    reconnect: u64,
    let_go: u64,
    resync: u64,
    /// Whether regions are unavailable and documents refused.
    refuses: bool,
    cut_delay: u64,
    document_delay: u64,
    ready_delay: u64,
    /// Whether some clients send few receipts.
    slow: bool,
    /// Whether a client's step applies all that it staged, some steps nothing.
    batches: bool,
    /// The most entries of an asset table.
    entries: u64,
}

fn pick<T: Copy>(rng: &mut Rng, of: &[T]) -> T {
    of[usize::try_from(rng.below(of.len() as u64)).expect("small")]
}

fn thousandth(rng: &mut Rng, chance: u64) -> bool {
    rng.below(1000) < chance
}

impl Setup {
    fn draw(rng: &mut Rng) -> Self {
        Self {
            players: 1 + rng.below(4),
            regions: 3 + rng.below(4),
            ticks: 500 + u32::try_from(rng.below(400)).expect("small"),
            budget: SendBudget {
                bytes_per_packet: pick(rng, &[275, 300, 700, 1100, 1200]),
                packets_per_second: pick(rng, &[10, 30, 60, 120]),
            },
            places: pick(rng, &[1, 2, 4]),
            loss: pick(rng, &[0, 50, 200, 400]),
            repeats: pick(rng, &[0, 100, 300]),
            latency: pick(rng, &[1, 4, 12, 30]),
            churn: pick(rng, &[1, 4, 12]),
            crossing: pick(rng, &[0, 10, 60]),
            gather: pick(rng, &[0, 3, 20]),
            merge: pick(rng, &[0, 100, 400]),
            reconnect: pick(rng, &[0, 0, 4]),
            let_go: pick(rng, &[0, 10]),
            resync: pick(rng, &[0, 5, 30]),
            refuses: rng.chance(50),
            cut_delay: pick(rng, &[0, 3, 12]),
            document_delay: pick(rng, &[0, 4, 20, 100]),
            ready_delay: pick(rng, &[0, 8, 40]),
            slow: rng.chance(30),
            batches: rng.chance(50),
            entries: pick(rng, &[3, 3, 600]),
        }
    }
}

/// See the module's text.
struct Session {
    setup: Setup,
    rng: Rng,
    schema: Arc<WireSchema>,
    packer: Packer,
    epoch: Instant,
    /// In quarters of a tick.
    time: u64,
    tick: Tick,

    entities: BTreeMap<StableKey, Entity>,
    /// Each player's own.
    owns: BTreeMap<PlayerId, StableKey>,
    sides: BTreeMap<RegionId, Side>,
    time_scale: TimeScale,
    failures: Vec<Tick>,
    keys: u64,

    log: Vec<StructuralChange>,
    written: BTreeSet<(StableKey, ComponentKey)>,
    claimed: BTreeSet<StableKey>,
    regather: bool,
    /// A frame that is given merged with the next.
    held: Option<StagingFrame>,
    /// The tick of the frame given last.
    given: Tick,

    requests: Vec<(u64, CutRequest)>,
    documents: Vec<(u64, CutId, RegionId, Tick, Side)>,
    placed: Placed,

    /// What is on its way, by when it arrives and in the order it was sent.
    down: BTreeMap<(u64, u64), (ConnectionId, Vec<u8>)>,
    up: BTreeMap<(u64, u64), (ConnectionId, Said)>,
    sent: u64,
    clients: BTreeMap<ConnectionId, Client>,
    connections: u32,
    /// The regions the packer reported ready.
    ready: BTreeSet<(ConnectionId, RegionId)>,
    /// Whether nothing changes any more, and nothing is lost or late.
    calm: bool,
}

fn stand(x: i32) -> Row {
    let x = Scalar::from_i32(x);
    let value = Stand { translation: Vec3::new(x, Scalar::ZERO, -x), rotation: Quat::IDENTITY };
    (Stand::KEY, bytemuck::bytes_of(&value).to_vec())
}

impl Session {
    fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let setup = Setup::draw(&mut rng);
        let regions: Vec<RegionId> = (1..=setup.regions).map(RegionId).collect();
        let config = PackerConfig {
            schema: schema(),
            policy: RelevancePolicy { radius: 1 },
            atlas: row(&regions),
            budget: setup.budget,
            join: JoinBudget { clients: setup.places, ..JoinBudget::default() },
            unclaimed_omits: BTreeSet::new(),
        };
        let side = Side { mode: RegionMode::Simulated, assets: None };
        let mut session = Self {
            setup,
            rng,
            schema: Arc::clone(&config.schema),
            packer: Packer::new(config),
            epoch: Instant::now(),
            time: 0,
            tick: Tick(0),
            entities: BTreeMap::new(),
            owns: BTreeMap::new(),
            sides: regions.into_iter().map(|region| (region, side.clone())).collect(),
            time_scale: TimeScale::REAL_TIME,
            failures: Vec::new(),
            keys: 0,
            log: Vec::new(),
            written: BTreeSet::new(),
            claimed: BTreeSet::new(),
            regather: false,
            held: None,
            given: Tick(0),
            requests: Vec::new(),
            documents: Vec::new(),
            placed: Placed::new(),
            down: BTreeMap::new(),
            up: BTreeMap::new(),
            sent: 0,
            clients: BTreeMap::new(),
            connections: 0,
            ready: BTreeSet::new(),
            calm: false,
        };
        for n in 1..=setup.players {
            let own = session.spawn(Some(player(n)), false);
            session.owns.insert(player(n), own);
        }
        for _ in 0..10 + session.rng.below(30) {
            session.spawn(None, false);
        }
        for n in 1..=setup.players {
            session.connect(player(n));
        }
        session
    }

    // ---- The world ----

    fn any_region(&mut self) -> RegionId {
        RegionId(1 + self.rng.below(self.setup.regions))
    }

    fn spawn(&mut self, claim: Option<PlayerId>, predicted: bool) -> StableKey {
        self.keys += 1;
        let net = NetId::from_bits(self.keys).expect("not zero");
        let ordinal = u32::try_from(self.keys).expect("few");
        let origin = PredictionKey { player: player(1), input_tick: self.tick, ordinal };
        let key = if predicted { StableKey::Predicted(origin) } else { StableKey::Net(net) };
        let region = self.any_region();
        self.log.push(StructuralChange::Spawned { key, region });
        self.entities.insert(key, Entity { region, rows: Rows::new(), claim, net });
        self.claimed.insert(key);
        self.stand(key);
        if self.rng.chance(70) {
            let n = self.rng.next();
            self.set(key, count(n));
        }
        key
    }

    fn entity(&mut self, key: StableKey) -> &mut Entity {
        self.entities.get_mut(&key).expect("a live entity")
    }

    fn stand(&mut self, key: StableKey) {
        let x = i32::try_from(self.rng.below(1000)).expect("small");
        self.set(key, stand(x));
    }

    fn set(&mut self, key: StableKey, (component, bytes): Row) {
        if self.entity(key).rows.insert(component, bytes).is_none() {
            self.log.push(StructuralChange::Added { key, component });
        }
        self.written.insert((key, component));
    }

    fn unset(&mut self, key: StableKey, component: ComponentKey) {
        if self.entity(key).rows.remove(&component).is_some() {
            self.log.push(StructuralChange::Removed { key, component });
        }
    }

    fn move_to(&mut self, key: StableKey, to: RegionId) {
        let from = std::mem::replace(&mut self.entity(key).region, to);
        if from != to {
            self.log.push(StructuralChange::Moved { key, from, to });
        }
    }

    fn despawn(&mut self, key: StableKey) {
        let region = self.entities.remove(&key).expect("a live entity").region;
        self.log.push(StructuralChange::Despawned { key, region });
    }

    fn change(&mut self) {
        for _ in 0..self.rng.below(self.setup.churn + 1) {
            let keys: Vec<StableKey> = self.entities.keys().copied().collect();
            let key = pick(&mut self.rng, &keys);
            let own = self.owns.values().any(|&own| own == key);
            match self.rng.below(12) {
                0..=2 => self.stand(key),
                3 | 4 => {
                    let n = self.rng.next();
                    self.set(key, count(n));
                }
                5 => self.unset(key, Count::KEY),
                6 if !own => {
                    // On, and in one of five on again or back in the same tick.
                    for _ in 0..1 + u64::from(self.rng.chance(20)) {
                        let to = self.any_region();
                        self.move_to(key, to);
                    }
                }
                7 if !own => self.despawn(key),
                8 => {
                    let predicted = self.rng.chance(30);
                    let key = self.spawn(None, predicted);
                    if self.rng.chance(10) {
                        self.despawn(key);
                    } else if self.rng.chance(10) {
                        let to = self.any_region();
                        self.move_to(key, to);
                    }
                }
                9 => {
                    let claimant = player(1 + self.rng.below(self.setup.players));
                    self.entity(key).claim = self.rng.chance(50).then_some(claimant);
                    self.claimed.insert(key);
                }
                // More than a datagram holds, or no longer.
                10 if !own || self.rng.chance(10) => {
                    if self.rng.chance(30) {
                        self.set(key, bulk(1));
                        self.set(key, ballast(2));
                    } else {
                        self.unset(key, Bulk::KEY);
                        self.unset(key, Ballast::KEY);
                    }
                }
                _ => {}
            }
        }
        for own in self.owns.clone().into_values() {
            if thousandth(&mut self.rng, self.setup.crossing) {
                let at = self.entity(own).region.0;
                let to = match self.rng.below(10) {
                    0..3 => self.any_region().0,
                    3..7 => (at + 1).min(self.setup.regions),
                    _ => (at - 1).max(1),
                };
                self.move_to(own, RegionId(to));
            }
        }
    }

    /// What the session tells the packer beside its frames, stamped with the present tick.
    fn tell(&mut self) {
        let stamp = self.tick;
        if self.rng.chance(5) {
            let region = self.any_region();
            let side = self.sides.get_mut(&region).expect("each has one");
            side.mode = match side.mode {
                RegionMode::Simulated => RegionMode::Frozen,
                _ => RegionMode::Simulated,
            };
            let change = RegionChange::Mode(side.mode);
            self.packer.handle(PackerInput::Region { stamp, region, change });
        }
        if self.rng.chance(5) {
            let region = self.any_region();
            let table = self.table();
            self.sides.get_mut(&region).expect("each has one").assets = Some(table.clone());
            let change = RegionChange::Assets(table);
            self.packer.handle(PackerInput::Region { stamp, region, change });
        }
        if self.rng.chance(3) {
            let thousandths = u32::try_from(self.rng.below(1000)).expect("small");
            self.time_scale = TimeScale { thousandths };
            let scale = self.time_scale;
            self.packer.handle(PackerInput::TimeScale { from: stamp, scale });
        }
        if self.rng.chance(5) {
            let id = AssetId::from_bits(u64::from(stamp.0));
            let failure = AssetFailure { id, version: None, kind: ErrorKind::NotFound };
            self.failures.push(stamp);
            self.packer.handle(PackerInput::Failure(AssetFailureEvent { tick: stamp, failure }));
        }
        if thousandth(&mut self.rng, self.setup.let_go) {
            let region = self.any_region();
            let change = RegionChange::Irrelevant;
            self.packer.handle(PackerInput::Region { stamp, region, change });
        }
    }

    fn table(&mut self) -> VersionTable {
        let entries = 1 + self.rng.below(self.setup.entries);
        table(self.rng.next(), usize::try_from(entries).expect("small"))
    }

    /// The frame of the present tick.
    fn frame(&mut self) -> StagingFrame {
        let tick = self.tick;
        let mut frame = StagingFrame::new(tick);
        let (log, written) = (std::mem::take(&mut self.log), std::mem::take(&mut self.written));
        let claimed = std::mem::take(&mut self.claimed);
        if std::mem::take(&mut self.regather) {
            frame.full = true;
            for (&key, entity) in &self.entities {
                for (&component, bytes) in &entity.rows {
                    frame.push_row(entity.region, key, component, tick, bytes);
                }
                if entity.claim.is_some() {
                    frame.claims.insert(key, entity.claim);
                }
                if let StableKey::Predicted(origin) = key {
                    frame.binds.insert(origin, entity.net);
                }
            }
        } else {
            for change in log {
                if let StructuralChange::Spawned { key, .. } = change
                    && let StableKey::Predicted(origin) = key
                    && let Some(entity) = self.entities.get(&key)
                {
                    frame.binds.insert(origin, entity.net);
                }
                frame.push_structural(LogEntry { tick, change });
            }
            for (key, component) in written {
                if let Some(entity) = self.entities.get(&key)
                    && let Some(bytes) = entity.rows.get(&component)
                {
                    frame.push_row(entity.region, key, component, tick, bytes);
                }
            }
            for key in claimed {
                if let Some(entity) = self.entities.get(&key) {
                    frame.claims.insert(key, entity.claim);
                }
            }
        }
        frame.finish();
        frame
    }

    // ---- The connections and their links ----

    fn connect(&mut self, player: PlayerId) {
        self.connections += 1;
        let (connection, entity) = (ConnectionId(self.connections), self.owns[&player]);
        self.packer.handle(PackerInput::Connected { connection });
        self.packer.handle(PackerInput::Admit { connection, player, entity });
        let slow = self.setup.slow && self.rng.chance(50);
        let every = if slow { 40 + self.rng.below(200) } else { 2 };
        self.clients.insert(connection, Client::new(connection, player, entity, every));
    }

    /// The player dials again, its old connection heard to end or not.
    fn reconnect(&mut self) {
        let player = player(1 + self.rng.below(self.setup.players));
        let told = self.rng.chance(50);
        for client in self.clients.values_mut().filter(|client| client.player == player) {
            if told && !client.over {
                self.packer.handle(PackerInput::Disconnected { connection: client.id });
            }
            client.over = true;
        }
        self.connect(player);
    }

    fn now(&self) -> Instant {
        self.epoch + Duration::from_secs(1) / 240 * u32::try_from(self.time).expect("short")
    }

    fn delay(&mut self, most: u64) -> u64 {
        if self.calm { 0 } else { self.rng.below(most + 1) }
    }

    /// When each copy of a datagram that leaves now arrives.
    fn arrivals(&mut self) -> Vec<u64> {
        if self.calm {
            return vec![self.time + 1];
        }
        let copies = match self.rng.below(1000) {
            lost if lost < self.setup.loss => 0,
            _ => 1 + u32::from(thousandth(&mut self.rng, self.setup.repeats)),
        };
        (0..copies).map(|_| self.time + 1 + self.rng.below(self.setup.latency)).collect()
    }

    fn say(&mut self, client: ConnectionId, said: &Said) {
        let arrivals = match said {
            Said::Input(..) | Said::Receipt(_) => self.arrivals(),
            // Sent again until it arrives, and in its order.
            Said::Ready(_) | Said::Resync => {
                let at = self.time + 1 + self.delay(self.setup.latency + self.setup.ready_delay);
                let client = self.clients.get_mut(&client).expect("connected");
                client.said_until = client.said_until.max(at);
                vec![client.said_until]
            }
        };
        for at in arrivals {
            self.sent += 1;
            self.up.insert((at, self.sent), (client, said.clone()));
        }
    }

    fn deliver_up(&mut self) {
        while let Some(first) = self.up.first_entry()
            && first.key().0 <= self.time
        {
            let (connection, said) = first.remove();
            if self.clients[&connection].over {
                continue;
            }
            let at = self.now();
            self.packer.handle(match said {
                Said::Input(sequence, acks) => {
                    PackerInput::InputReceived { connection, sequence, at, acks }
                }
                Said::Receipt(receipt) => PackerInput::Receipt { connection, at, receipt },
                Said::Ready(ready) => PackerInput::Ready { connection, ready },
                Said::Resync => {
                    let reason = ResyncReason::BehindCatchUp;
                    let request = ResyncRequest { tick: self.tick, reason };
                    PackerInput::Resync { connection, request }
                }
            });
        }
    }

    fn deliver_down(&mut self) {
        while let Some(first) = self.down.first_entry()
            && first.key().0 <= self.time
        {
            let (connection, bytes) = first.remove();
            let now = self.now();
            let client = self.clients.get_mut(&connection).expect("connected");
            if !client.over {
                client.receive(&self.schema, now, &bytes);
            }
        }
    }

    // ---- The server's parts ----

    fn pack(&mut self) {
        let now = self.now();
        let mut out = Vec::new();
        self.packer.pack(now, &mut out);
        // One that sleeps until `due` does not spin: what is due at once and was not made is
        // made by the next call, or nothing was due.
        let is_due = |packer: &Packer| packer.due().is_some_and(|due| due <= now);
        if out.is_empty() && is_due(&self.packer) {
            self.packer.pack(now, &mut out);
            assert!(!out.is_empty() || !is_due(&self.packer), "due at once, with nothing to do");
        }
        for output in out {
            match output {
                PackerOutput::Datagram { to, bytes } => {
                    for at in self.arrivals() {
                        self.sent += 1;
                        self.down.insert((at, self.sent), (to, bytes.clone()));
                    }
                }
                PackerOutput::Cut(request) => {
                    let at = self.time + self.delay(self.setup.cut_delay);
                    self.requests.push((at, request));
                }
                PackerOutput::Ready { connection, region, .. } => {
                    self.ready.insert((connection, region));
                }
                PackerOutput::Unready { connection, region, .. } => {
                    assert!(self.ready.remove(&(connection, region)), "{region:?} was not ready");
                }
                PackerOutput::End { connection, .. } => {
                    self.clients.get_mut(&connection).expect("connected").over = true;
                    self.packer.handle(PackerInput::Disconnected { connection });
                }
                PackerOutput::Resync { .. } => {}
            }
        }
    }

    /// Answers the requests that are due while the world stands at the tick given last, and
    /// hands over the documents that are.
    fn answer(&mut self) {
        let now = self.time;
        let refuses = self.setup.refuses && !self.calm;
        if self.given == self.tick {
            let due: Vec<_> = self.requests.extract_if(.., |(at, _)| *at <= now).collect();
            for (_, CutRequest { id, mut regions, .. }) in due {
                let unavailable: Vec<RegionId> =
                    regions.extract_if(.., |_| refuses && self.rng.chance(8)).collect();
                let tick = self.tick;
                self.packer.handle(PackerInput::Cut { request: id, tick, unavailable });
                for region in regions {
                    let resident = |(_, entity): &(_, &Entity)| entity.region == region;
                    let residents = self.entities.iter().filter(resident);
                    let residents = residents.map(|(&key, entity)| (key, entity.rows.clone()));
                    self.placed.insert((region, tick), residents.collect());
                    let at = now + self.delay(self.setup.document_delay);
                    self.documents.push((at, id, region, tick, self.sides[&region].clone()));
                }
            }
        }
        let due: Vec<_> = self.documents.extract_if(.., |(at, ..)| *at <= now).collect();
        for (_, request, region, tick, Side { mode, assets }) in due {
            self.packer.handle(if refuses && self.rng.chance(5) {
                PackerInput::Refused { request, region }
            } else {
                let document = Arc::new(lactose_net_api::RegionRelevance {
                    mode,
                    assets,
                    ..relevance(region, tick.0, 0)
                });
                PackerInput::Document { request, document }
            });
        }
    }

    // ---- The clients ----

    /// Each client's step, and what it says after.
    fn act(&mut self) {
        let clients: Vec<ConnectionId> =
            self.clients.values().filter(|client| !client.over).map(|client| client.id).collect();
        for id in clients {
            let idle = self.setup.batches && !self.calm && self.rng.chance(60);
            let most = if self.setup.batches { usize::MAX } else { 1 };
            let resyncs = !self.calm && thousandth(&mut self.rng, self.setup.resync / QUARTERS);
            let client = self.clients.get_mut(&id).expect("connected");
            let mut said = Vec::new();
            if !idle {
                said.extend(client.step(most, &self.placed).into_iter().map(Said::Ready));
            }
            if self.time.is_multiple_of(QUARTERS) {
                let (sequence, acks) = client.input();
                said.push(Said::Input(sequence, acks));
            }
            let every = if self.calm { 2 } else { client.reports_every };
            if self.time.is_multiple_of(every) {
                said.push(Said::Receipt(client.receipt()));
            }
            let wants = std::mem::take(&mut client.met) || resyncs;
            if wants && !client.awaits {
                client.awaits = true;
                said.push(Said::Resync);
            }
            for said in &said {
                self.say(id, said);
            }
        }
    }

    // ---- Time ----

    fn step(&mut self) {
        self.tick = Tick(self.tick.0 + 1);
        let tell_first = self.rng.chance(50);
        if !self.calm {
            self.change();
            self.regather |= thousandth(&mut self.rng, self.setup.gather);
            if thousandth(&mut self.rng, self.setup.reconnect) {
                self.reconnect();
            }
            for &connection in self.clients.keys() {
                let (tick, substituted) = (self.tick, self.rng.chance(10));
                self.packer.handle(PackerInput::Applied {
                    connection,
                    tick,
                    substituted,
                    margin: 1,
                });
            }
            if tell_first {
                self.tell();
            }
        }
        let mut frame = self.frame();
        if let Some(mut held) = self.held.take() {
            held.merge(frame);
            frame = held;
        }
        if !self.calm && thousandth(&mut self.rng, self.setup.merge) {
            self.held = Some(frame);
        } else {
            self.packer.handle(PackerInput::Gathered(frame));
            self.given = self.tick;
        }
        if !self.calm && !tell_first {
            self.tell();
        }
        for _ in 0..QUARTERS {
            self.time += 1;
            self.deliver_up();
            self.answer();
            for _ in 0..if self.calm { 1 } else { self.rng.below(3) } {
                self.pack();
                if self.rng.chance(50) {
                    self.answer();
                }
            }
            self.deliver_down();
            self.act();
        }
    }

    fn steps(&mut self, ticks: u32) {
        for _ in 0..ticks {
            self.step();
        }
    }

    /// What a client holds against what it is to hold, or the first that differs.
    fn differs(&self, client: &Client) -> Option<String> {
        let interest = self.packer.interest(client.id).expect("admitted");
        let home = self.entities[&client.own].region.0;
        let near = |region: &&RegionId| region.0.abs_diff(home) <= 1;
        let wanted: BTreeSet<RegionId> = self.sides.keys().filter(near).copied().collect();
        let set = |regions: &mut dyn Iterator<Item = RegionId>| regions.collect::<BTreeSet<_>>();
        let held = set(&mut interest.regions.iter().map(|(region, _)| region));
        let ready = interest.regions.iter().filter(|(_, state)| state.open && state.ready);
        let ready = set(&mut ready.map(|(region, _)| region));
        let told = self.ready.iter().filter(|(connection, _)| *connection == client.id);
        let told = set(&mut told.map(|&(_, region)| region));
        let loaded = set(&mut client.regions.keys().copied());
        if [&held, &ready, &told, &loaded].into_iter().any(|regions| *regions != wanted) {
            let all = format!("holds {held:?}, ready {ready:?}, told {told:?}, loaded {loaded:?}");
            return Some(format!("wants {wanted:?}, {all}"));
        }
        if let Some((region, side)) =
            client.regions.iter().find(|(region, side)| self.sides[region] != **side)
        {
            return Some(format!("{region:?} is {side:?} and not {:?}", self.sides[region]));
        }
        if !client.is_at_rest() || client.time_scale != Some(self.time_scale) {
            return Some(format!("awaits {}, scale {:?}", client.awaits, client.time_scale));
        }
        let frame = client.frames.last().copied();
        for &failure in self.failures.iter().filter(|&&failure| Some(failure) > frame) {
            let times = client.failures.iter().filter(|&&told| told == failure).count();
            if times != 1 {
                return Some(format!("was told of the failure of {failure:?} {times} times"));
            }
        }
        for (key, entity) in &self.entities {
            // One too large to be named is what the region's document placed.
            if !wanted.contains(&entity.region) || interest.unnamed.contains(key) {
                continue;
            }
            let Some(copy) = client.entities.get(key) else {
                return Some(format!("lacks {key:?}"));
            };
            let claimed = entity.claim == Some(client.player);
            let region = (!claimed).then_some(entity.region);
            let row = |(&component, bytes): (&ComponentKey, &Vec<u8>)| {
                (component, self.schema.component(component, bytes, region).value)
            };
            let rows: BTreeMap<ComponentKey, WireValue> = entity.rows.iter().map(row).collect();
            if copy.region != entity.region || copy.rows != rows {
                let at = (copy.region, entity.region);
                return Some(format!("{key:?}, claimed {claimed}, differs, in {at:?}"));
            }
        }
        for (key, copy) in &client.entities {
            let lives =
                self.entities.get(key).is_some_and(|entity| wanted.contains(&entity.region));
            if !lives && !interest.unnamed.contains(key) {
                return Some(format!("keeps {key:?} in {:?}", copy.region));
            }
        }
        if interest.entities.values().any(|entity| entity.tombstone.is_some()) {
            return Some("is owed a tombstone".into());
        }
        let handles: Vec<_> = interest.handles.iter().collect();
        (handles != client.names()).then(|| "has other handles".into())
    }

    /// Lets everything arrive, and compares.
    fn settle(&mut self) {
        self.calm = true;
        let mut differs = None;
        // The first is a request's spacing, a frame and its regions. A small budget and a
        // long backlog take more.
        for ticks in std::iter::once(700).chain([400; 20]) {
            self.steps(ticks);
            let clients = self.clients.values().filter(|client| !client.over);
            differs = clients
                .filter_map(|client| Some((client.id, client.player, self.differs(client)?)))
                .next();
            if differs.is_none() {
                break;
            }
        }
        assert_eq!(differs, None, "{:?}", self.setup);
        self.calm = false;
    }
}

/// Two rounds of what `seed` draws, each let come to rest.
fn run(seed: u64) {
    println!("seed {seed}");
    let mut session = Session::new(seed);
    for _ in 0..2 {
        session.steps(session.setup.ticks);
        session.settle();
    }
}

/// The last two are the first that have a client ask between two packs of one tick, behind the
/// datagram of that tick, for a frame that nothing else has it take.
#[test]
fn every_client_comes_to_hold_what_the_server_has() {
    (1..=12).chain([31, 51]).for_each(run);
}

#[test]
#[ignore = "400 seeds"]
fn every_client_comes_to_hold_what_the_server_has_over_many_seeds() {
    (1000..1400).for_each(run);
}
