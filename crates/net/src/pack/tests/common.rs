//! One server, the packer with its wire, and one client, stepped a server tick at a time:
//! what `lactose-net-host`'s model is, as its scripts and its tests see it, with the packer
//! under test in it.
//!
//! What differs from the model: relevance follows the packer's own rule, which a script
//! steers by the regions the atlas has; the player's own entity is in the world, alone in a
//! region of its own that is always relevant; every datagram and every message goes through
//! the wire's encoder and its parser; the reliable channel is the channel, over the same link
//! as the datagrams; and beside the game's components the entities of a random run hold one
//! with a transform, which the wire quantises.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lactose_asset_api::{AssetId, AssetSet, AssetVersion, VersionTable};
use lactose_bundle::{AuthoredGuid, Baseline, BaselineRow, ComponentData, cooked_net_id};
use lactose_core::{ComponentKey, PlayerId, Result, StableKey, Tick};
use lactose_ecs::{Executor, LayoutConfig, RegionConfig, RegionId, RegionMode, World, WorldKind};
use lactose_math::{Canonical, Quat, Scalar, Vec3};
use lactose_net_api::{
    GatherState, RegionChange, RegionRelevance, RemoteSlot, StagedFrame, gather_state,
};
use lactose_net_host::interest::{EntityInterest, RelevancePolicy, SendBudget};
use lactose_net_host::message::{MessageSequence, ResyncReason, ResyncRequest};
use lactose_net_host::packet::{AckField, EntityHandle, PacketSequence};
use lactose_net_host::transport::{ConnectionId, MAX_DATAGRAM_BYTES};
use lactose_net_host::wire::DATAGRAM_STATE;
use lactose_net_host::{QuantisedPosition, QuantisedRotation};
use lactose_reflect::{Reflect, component};
use lactose_sim::{AssetFailureEvent, RegionAtlas, RegionCell, Simulation, TickInput, TypeTable};

pub use super::model::*;
use crate::channel::{ChannelReceiver, Direction};
use crate::pack::{
    Connection, CutId, CutRequest, JoinBudget, MAX_SENT_PER_PUMP, Packer, PackerConfig,
    PackerInput, PackerOutput,
};
use crate::wire::{
    self, FromServer, Receipt, ServerMessage, StateDatagram, TransformForm, WireComponent,
    WireForm, WireSchema, WireValue, expand,
};

#[path = "../../../../net-host/tests/common/scripts.rs"]
#[allow(clippy::duplicate_mod, reason = "`model` has them over its own `Replication`")]
mod scripts;
pub use scripts::{CookedChurn, change_interest, churn, settled, settled_in};

/// The script's, and then for as long as the client is owed something of an entity and for
/// ten seconds at most: a datagram holds what fits it, where the model's packet holds all.
pub fn calm(replication: &mut Replication, executor: &Executor, next: u64) {
    scripts::calm(replication, executor, next);
    for _ in 0..600 {
        if !replication.owes() {
            break;
        }
        replication.tick(executor);
    }
    // What the last of it says is applied some steps later.
    for _ in 0..10 {
        replication.tick(executor);
    }
}

/// Replicated, and what the wire quantises for an entity the player has not claimed.
#[component(key = "replication::place", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Place {
    #[field(id = 1)]
    pub translation: Vec3,
    #[field(id = 2)]
    pub rotation: Quat,
}

fn register_place(types: &mut TypeTable) -> Result<()> {
    types.register::<Place>()
}

const TRANSLATION: usize = core::mem::offset_of!(Place, translation);
const ROTATION: usize = core::mem::offset_of!(Place, rotation);

/// The region of the player's own entity, which nothing else enters.
pub const HOME: RegionId = RegionId(9);
/// The player's own entity.
pub const OWN: u64 = 1_000_000;

const CONNECTION: ConnectionId = ConnectionId(1);
const PLAYER: PlayerId = PlayerId(1);

/// The schema of the game with [`Place`], each region with an origin of its own.
fn schema() -> WireSchema {
    let at = |offset| u16::try_from(offset).expect("small");
    let origin = |region: RegionId| {
        let along = |n: i32| Scalar::from_i32(n * i32::try_from(region.0).expect("small"));
        (region, Vec3::new(along(64), Scalar::ZERO, along(-16)))
    };
    let form = WireForm {
        transform: Some(TransformForm {
            component: Place::KEY,
            translation: at(TRANSLATION),
            rotation: at(ROTATION),
        }),
        phase: None,
        origins: REGIONS.into_iter().map(origin).collect(),
    };
    WireSchema::new(types().registry(), form).expect("the form fits the registry")
}

/// An atlas in which the player's region sees every one of `relevant`.
fn atlas(relevant: &BTreeSet<RegionId>) -> RegionAtlas {
    let mut atlas = RegionAtlas::new();
    atlas.insert(HOME, RegionCell { x: 0, y: 0 }).expect("empty");
    for &region in relevant {
        let x = i32::try_from(region.0).expect("small");
        atlas.insert(region, RegionCell { x, y: 0 }).expect("each once");
    }
    atlas
}

/// What the harness keeps of a region sent to the client and not open, from the server's
/// world alone: who resided in it at the cut, and who of them has left it since.
#[derive(Debug)]
struct Watch {
    region: RegionId,
    stamp: Tick,
    cut: BTreeSet<StableKey>,
    gone: BTreeSet<StableKey>,
    /// How many messages the client had been handed with the region's leave, once it was.
    leave: Option<u32>,
}

/// See the module's text.
pub struct Replication {
    pub server: Option<Simulation>,
    /// What the scripts read of the packer and write for it: the interest is the packer's
    /// after the last tick, the relevant regions and the claims are the script's.
    pub model: ServerModel,
    pub packer: Packer,
    pub receiver: ReceiverModel,
    pub app: ClientApp,
    pub skipped: Skipped,
    layout: LayoutConfig,
    baselines: Baselines,
    pub link: LinkConfig,
    rng: Rng,
    /// The instant of tick zero.
    epoch: Instant,
    schema: WireSchema,
    down: Leg<Vec<u8>>,
    acks: Leg<(PacketSequence, AckField)>,
    receipts: Leg<(Receipt, u32)>,
    up: Reliable<Upward>,
    input: PacketSequence,
    messages: ChannelReceiver,
    /// How many messages the client was handed.
    handed: u32,
    /// The region of each handle the receiver holds, and whether its player has claimed it.
    named: BTreeMap<EntityHandle, (RegionId, bool)>,
    changes: Vec<Change>,
    tables: BTreeMap<RegionId, u64>,
    /// Whether the entities hold a [`Place`].
    places: bool,
    regather: bool,
    /// The packer's requests, each with the tick it is answered at.
    requests: Vec<(u32, CutRequest)>,
    /// The documents cut and not yet handed over, each with the tick it is at.
    late: Vec<(u32, CutId, RegionRelevance)>,
    /// How many ticks a document takes from its cut to the packer, least and most.
    pub doc_delay: (u32, u32),
    /// How many ticks a request waits for its answer, least and most.
    pub cut_delay: (u32, u32),
    pub hold: bool,
    pub acks_lost: bool,
    /// Whether the link loses the channel's fragments and receipts as it does the other
    /// datagrams. The scripts taken in were written for a channel that is late and never
    /// loses anything, and give it no time to send again.
    pub channel_lossy: bool,
    /// Whether the client's requests for full frames are spaced: the model spaces none.
    pub spaced: bool,
    held: Vec<StagedFrame>,
    pub lag: u32,
    pub lead: u32,
    pub frames: Vec<Arc<StagedFrame>>,
    history: BTreeMap<Tick, BTreeMap<StableKey, BTreeSet<ComponentKey>>>,
    pub whole_checks: u32,
    watches: Vec<Watch>,
    pub unopened_checks: u32,
    pub departures_watched: u32,
    pub stale_acknowledgements: u32,
    pub requests_dropped: u32,
    /// How many full frames were cut.
    pub cuts: u32,
    /// Every datagram the packer built, in order.
    pub sent: Vec<Vec<u8>>,
}

impl Replication {
    /// As the model's `Replication` has it.
    pub const REPEATS: bool = false;

    pub fn new(layout: LayoutConfig, entities: u64, relevant: &[RegionId], seed: u64) -> Self {
        EXTENSION.get_or_init(|| (Place::KEY, register_place));
        let baselines = Baselines::default();
        let app = ClientApp::new(baselines.clone(), seed);
        let model = ServerModel::new(relevant, baselines.clone());
        let mut server = server(layout, entities);
        let world = server.world_mut();
        let home = RegionConfig { id: HOME, seed: seed_of(HOME), mode: RegionMode::Simulated };
        world.create_region(home).expect("a new region");
        world.spawn(key(OWN), HOME, (Position { x: 0, y: 0 },)).expect("a fresh key");
        // A state datagram for every gathered frame and room for the fragments of a tick, as
        // the model has it; a run that starves the packer sets less.
        let budget = SendBudget { packets_per_second: 1200, ..SendBudget::default() };
        let mut packer = Packer::new(PackerConfig {
            schema: Arc::new(schema()),
            policy: RelevancePolicy { radius: 9 },
            atlas: atlas(&model.relevant),
            budget,
            join: JoinBudget { packets_per_second: 1200, clients: 4 },
            unclaimed_omits: BTreeSet::new(),
        });
        packer.handle(PackerInput::Connected { connection: CONNECTION });
        packer.handle(PackerInput::Admit {
            connection: CONNECTION,
            player: PLAYER,
            entity: key(OWN),
        });
        Self {
            server: Some(server),
            model,
            packer,
            receiver: ReceiverModel::new(sizes(types().registry())),
            skipped: Arc::clone(&app.reports.skipped),
            app,
            layout,
            baselines,
            link: LinkConfig::PERFECT,
            rng: Rng::new(seed),
            epoch: Instant::now(),
            schema: schema(),
            down: Leg::new(),
            acks: Leg::new(),
            receipts: Leg::new(),
            up: Reliable::new(),
            input: PacketSequence::default(),
            messages: ChannelReceiver::new(Direction::ToClient),
            handed: 0,
            named: BTreeMap::new(),
            changes: Vec::new(),
            tables: BTreeMap::new(),
            places: entities > 0,
            regather: false,
            requests: Vec::new(),
            late: Vec::new(),
            doc_delay: (0, 0),
            cut_delay: (0, 0),
            hold: false,
            acks_lost: false,
            channel_lossy: false,
            spaced: false,
            held: Vec::new(),
            lag: 2,
            lead: 0,
            frames: Vec::new(),
            history: BTreeMap::new(),
            whole_checks: 0,
            watches: Vec::new(),
            unopened_checks: 0,
            departures_watched: 0,
            stale_acknowledgements: 0,
            requests_dropped: 0,
            cuts: 0,
            sent: Vec::new(),
        }
    }

    /// Sets what the packer may send, for the connection's whole life if before the first tick.
    pub fn set_budget(&mut self, budget: SendBudget, join: JoinBudget) {
        assert_eq!(self.now(), 0, "before the first tick");
        (self.packer.shared.config.budget, self.packer.shared.config.join) = (budget, join);
    }

    /// Cooks `baseline` for `region` on both ends, before the join.
    pub fn cook(&mut self, region: RegionId, baseline: Baseline) {
        assert_eq!(self.now(), 0, "cooked before the join");
        self.baselines.cook(region, baseline);
        self.app.baselines = self.baselines.clone();
    }

    pub fn world_mut(&mut self) -> &mut World {
        self.server.as_mut().expect("present between ticks").world_mut()
    }

    pub fn server(&self) -> &Simulation {
        self.server.as_ref().expect("present between ticks")
    }

    pub fn client(&self) -> &Simulation {
        self.app.simulation()
    }

    pub fn now(&self) -> u32 {
        self.server().tick().0
    }

    /// Whether a datagram that is acknowledged is wanted by an entity, or a region of the
    /// client's interest is not open.
    pub fn owes(&self) -> bool {
        let interest = self.packer.interest(CONNECTION).expect("connected");
        let owed = |key, entity: &EntityInterest| {
            entity.tombstone.is_some()
                || entity.acked.is_none()
                || self.packer.shared.mirror.get(key).is_some_and(|mirrored| {
                    !entity.claimed && entity.acked.is_some_and(|acked| acked < mirrored.changed)
                })
        };
        interest.regions.iter().any(|(_, state)| !state.open)
            || !interest.unnamed.is_empty()
            || interest.entities.iter().any(|(&key, entity)| owed(key, entity))
    }

    /// The instant of tick `tick`.
    fn instant(&self, tick: u32) -> Instant {
        self.epoch + Duration::from_secs(1) * tick / 60
    }

    pub fn change(&mut self, change: Change) {
        self.changes.push(change);
    }

    fn between(&mut self, (least, most): (u32, u32)) -> u32 {
        if most <= least {
            return least;
        }
        least + u32::try_from(self.rng.below(u64::from(most - least) + 1)).expect("small")
    }

    fn table(&self, region: RegionId) -> VersionTable {
        let version = 1 + self.tables.get(&region).copied().unwrap_or(0);
        let mut table = VersionTable::new();
        table
            .set(AssetId::from_bits(region.0), AssetVersion::from_bits(version).expect("not zero"));
        table
    }

    fn document(&self, region: RegionId) -> RegionRelevance {
        let world = self.server().world();
        let mut document = document(world, region, self.baselines.of(region));
        document.assets = Some(self.table(region));
        document
    }

    /// Gives a [`Place`] to every entity that lacks one, and moves that of every one that
    /// moves.
    fn place_entities(&mut self) {
        let world = self.server.as_mut().expect("present between ticks").world_mut();
        let keys: BTreeSet<StableKey> =
            world.columns_erased(Position::KEY).flat_map(|column| column.keys().to_vec()).collect();
        for key in keys {
            let place = world.get::<Place>(key).copied();
            // A script calms the movers it spawned, and never the cooked ones.
            let scripted = matches!(key, StableKey::Net(net) if !net.is_cooked());
            let calmed = world.get::<Mover>(key).is_none() || !scripted;
            if place.is_some() && calmed {
                continue;
            }
            let mut along = || {
                let n = i32::try_from(self.rng.below(4000)).expect("small") - 2000;
                Scalar::from_i32(n) / Scalar::from_i32(977)
            };
            let moved = Vec3::new(along(), along(), along());
            let turned = Quat::from_axis_angle(Vec3::Y, along());
            let from = place.map_or(Vec3::ZERO, |place| place.translation);
            world.insert(key, Place { translation: from + moved, rotation: turned }).expect("live");
        }
    }

    /// One server tick: the step and its gather; the script's changes; what the server
    /// received; what the packer sends, every request it makes answered from the world as it
    /// is; what the client received; its frames handed to `app`; the client's world stepped;
    /// what it sends back.
    pub fn tick(&mut self, executor: &Executor) {
        if self.places {
            self.place_entities();
        }
        let mut server = self.server.take().expect("present between ticks");
        if std::mem::take(&mut self.regather) {
            *gather_state(&mut server).expect("setup inserted it") = GatherState::new();
        }
        server = executor.block_on(server.step(executor, TickInput::default())).expect("a step");
        server = executor.block_on(server.run_passes(executor)).expect("the passes");
        let mut gathered = gather_state(&mut server).expect("setup inserted it").take();
        let (tick, now) = (server.tick(), server.tick().0);
        let rows = replicated_rows(server.world());
        self.server = Some(server);

        let mut after = Vec::new();
        if gathered.full {
            gathered.claims = self.model.claimed.iter().map(|&key| (key, Some(PLAYER))).collect();
        }
        for change in std::mem::take(&mut self.changes) {
            match change {
                Change::Relevant(region, true) => drop(self.model.relevant.insert(region)),
                Change::Relevant(region, false) => drop(self.model.relevant.remove(&region)),
                Change::Claimed(key, claimed) => {
                    gathered.claims.insert(key, claimed.then_some(PLAYER));
                    if claimed {
                        self.model.claimed.insert(key);
                    } else {
                        self.model.claimed.remove(&key);
                    }
                }
                Change::Resync => self.ask_resync(now),
                Change::FullGather => self.regather = true,
                Change::Assets(region) => {
                    *self.tables.entry(region).or_default() += 1;
                    let change = RegionChange::Assets(self.table(region));
                    after.push(PackerInput::Region { stamp: tick, region, change });
                }
                Change::Failure(failure) => {
                    after.push(PackerInput::Failure(AssetFailureEvent { tick, failure }));
                }
            }
        }
        self.steer();
        self.packer.handle(PackerInput::Gathered(gathered));
        for input in after {
            self.packer.handle(input);
        }
        let world = self.server.as_ref().expect("just put back").world();
        for watch in &mut self.watches {
            for &key in &watch.cut {
                if world.region_of(key) != Some(watch.region) && watch.gone.insert(key) {
                    self.departures_watched += 1;
                }
            }
        }
        let mut claimed = BTreeMap::new();
        for ((key, component), _) in rows {
            if self.model.claimed.contains(&key) {
                claimed.entry(key).or_insert_with(BTreeSet::new).insert(component);
            }
        }
        self.history.insert(tick, claimed);

        self.server_receives(now);
        self.pack(now);
        self.client_receives(now);
        if let Some(interest) = self.packer.interest(CONNECTION) {
            self.model.interest = interest.clone();
        }
        self.model.joined = self.cuts > 0;
        let staged = std::mem::take(&mut self.receiver.staged);
        for frame in &staged {
            self.check_whole(frame);
        }
        self.held.extend(staged);
        if !self.hold {
            self.hand_over();
        }
        self.step_client(executor, (now + self.lead).saturating_sub(self.lag));
    }

    /// Gives the packer the script's relevance, and takes from it what the scripts taken in
    /// do not reckon with.
    fn steer(&mut self) {
        self.packer.shared.config.atlas = atlas(&self.model.relevant);
        let Some(Connection::Admitted(client)) = self.packer.connections.get_mut(&CONNECTION)
        else {
            return;
        };
        if !self.spaced {
            client.frames.last_asked = None;
        }
        if self.acks_lost {
            // The model sends all it owes in every packet, and its tests with no
            // acknowledgement count on what was lost being sent again; the packer waits
            // until it knows the loss.
            client.interest.entities.values_mut().for_each(|entity| entity.in_flight = None);
        }
    }

    fn server_receives(&mut self, now: u32) {
        let at = self.instant(now);
        for (sequence, acks) in self.acks.due(now) {
            self.packer.handle(PackerInput::InputReceived {
                connection: CONNECTION,
                sequence,
                at,
                acks: Some(acks),
            });
        }
        for (receipt, handed) in self.receipts.due(now) {
            self.watches.retain(|watch| watch.leave.is_none_or(|leave| handed < leave));
            self.packer.handle(PackerInput::Receipt { connection: CONNECTION, at, receipt });
        }
        for message in self.up.due(now) {
            match message {
                Upward::Ready(ready) => {
                    let interest = self.packer.interest(CONNECTION).expect("connected");
                    let current = interest.regions.get(ready.region);
                    if current.is_none_or(|state| state.stamp != ready.tick) {
                        self.stale_acknowledgements += 1;
                    }
                    self.watches.retain(|watch| {
                        watch.leave.is_some()
                            || watch.region != ready.region
                            || watch.stamp != ready.tick
                    });
                    self.packer.handle(PackerInput::Ready { connection: CONNECTION, ready });
                }
                Upward::Resync => self.packer.handle(PackerInput::Resync {
                    connection: CONNECTION,
                    request: ResyncRequest { tick: Tick(now), reason: ResyncReason::BehindCatchUp },
                }),
                Upward::Delivered(_) => unreachable!("the channel's receipts say it"),
            }
        }
    }

    /// Packs until the packer asks for nothing that is answered in this tick.
    fn pack(&mut self, now: u32) {
        let mut left = 0;
        loop {
            let mut out = Vec::new();
            self.packer.pack(self.instant(now), &mut out);
            for output in out {
                match output {
                    PackerOutput::Datagram { to, bytes } => {
                        assert_eq!(to, CONNECTION);
                        assert!(bytes.len() <= MAX_DATAGRAM_BYTES);
                        self.check_unopened(&bytes);
                        self.sent.push(bytes.clone());
                        let link = if bytes[0] == DATAGRAM_STATE {
                            self.link
                        } else {
                            self.channel_link()
                        };
                        self.down.send(now, bytes, &link, &mut self.rng);
                        left += 1;
                    }
                    PackerOutput::Cut(request) => {
                        let at = now + self.between(self.cut_delay);
                        self.requests.push((at, request));
                    }
                    PackerOutput::End { reason, .. } => panic!("ended for {reason:?}"),
                    PackerOutput::Ready { .. }
                    | PackerOutput::Unready { .. }
                    | PackerOutput::Resync { .. } => {}
                }
            }
            let answered = self.answer(now);
            let handed = self.hand_documents(now);
            if !answered && !handed {
                break;
            }
        }
        assert!(left <= 2 * MAX_SENT_PER_PUMP, "{left} datagrams in one tick");
    }

    fn channel_link(&self) -> LinkConfig {
        LinkConfig { loss: if self.channel_lossy { self.link.loss } else { 0 }, ..self.link }
    }

    fn answer(&mut self, now: u32) -> bool {
        let (due, later): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.requests).into_iter().partition(|&(at, _)| at <= now);
        self.requests = later;
        for (_, request) in &due {
            let tick = Tick(now);
            if request.full {
                self.cuts += 1;
                self.watches.clear();
            }
            let unavailable = Vec::new();
            self.packer.handle(PackerInput::Cut { request: request.id, tick, unavailable });
            for &region in &request.regions {
                let document = self.document(region);
                let at = now + self.between(self.doc_delay);
                self.late.push((at, request.id, document));
                // One the client left while the request waited for its answer is not cut.
                let interest = self.packer.interest(CONNECTION).expect("connected");
                let state = interest.regions.get(region);
                let entering = state.is_some_and(|state| !state.open && state.stamp == tick);
                if !request.full && entering {
                    let world = self.server().world();
                    let keys = replicated_rows(world).into_keys().map(|(key, _)| key);
                    let cut = keys.filter(|&key| world.region_of(key) == Some(region)).collect();
                    let gone = BTreeSet::new();
                    self.watches.push(Watch { region, stamp: tick, cut, gone, leave: None });
                }
            }
        }
        !due.is_empty()
    }

    fn hand_documents(&mut self, now: u32) -> bool {
        let (due, later): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.late).into_iter().partition(|&(at, ..)| at <= now);
        self.late = later;
        let any = !due.is_empty();
        for (_, request, document) in due {
            self.packer.handle(PackerInput::Document { request, document: Arc::new(document) });
        }
        any
    }

    fn client_receives(&mut self, now: u32) {
        let at = self.instant(now);
        for bytes in self.down.due(now) {
            match self.schema.parse_from_server(&bytes).expect("the packer's bytes parse") {
                FromServer::State(state) => self.stage(&state),
                FromServer::Fragment(fragment) => {
                    self.messages.fragment(at, fragment).expect("a sender's fragment");
                    while let Some((id, frame)) = self.messages.take() {
                        self.handed += 1;
                        let message = expand(&frame).expect("one frame");
                        let message = self.schema.parse_message(&message).expect("it parses");
                        self.message(id, message);
                    }
                }
                other => panic!("the packer sends no {other:?}"),
            }
        }
        if self.packer.interest(CONNECTION).is_some() {
            let receipt = (self.messages.receipt(), self.handed);
            let link = self.channel_link();
            self.receipts.send(now, receipt, &link, &mut self.rng);
        }
        if let Some(ack) = self.receiver.ack()
            && !self.acks_lost
        {
            self.acks.send(now, (self.input, ack), &self.link, &mut self.rng);
            self.input = self.input.next();
        }
    }

    fn message(&mut self, id: MessageSequence, message: ServerMessage) {
        let control = match message {
            ServerMessage::Accepted(accepted) => {
                assert_eq!((accepted.player, accepted.entity), (PLAYER, key(OWN)));
                assert_eq!(self.handed, 1, "the first message");
                return;
            }
            // The model's client has no scale of its own.
            ServerMessage::TimeScale { .. } => return,
            ServerMessage::Failure(event) => Control::Failure(event),
            ServerMessage::Region { stamp, region, change } => {
                if change == RegionChange::Irrelevant {
                    let handed = self.handed;
                    for watch in &mut self.watches {
                        // The region may have been cut again since: that stay goes on.
                        if watch.region == region && watch.stamp < stamp {
                            watch.leave.get_or_insert(handed);
                        }
                    }
                }
                Control::Region { id, tick: stamp, region, change }
            }
            ServerMessage::Full(frame) => {
                self.named.clear();
                let spawns = frame.spawns.iter().map(|spawn| {
                    self.named.insert(spawn.handle, (spawn.region, spawn.claimed));
                    self.spawn(spawn)
                });
                let spawns = spawns.collect();
                let document = |document: &Arc<RegionRelevance>| {
                    (document.region, RegionRelevance::clone(document))
                };
                let regions = frame.regions.iter().map(document).collect();
                Control::Full { tick: frame.tick, epoch: frame.epoch, regions, spawns }
            }
        };
        let _reported_by_receipt = self.receiver.control(control);
    }

    /// A datagram as the model's receiver takes it, its quantised values given back as
    /// positions of the world.
    fn stage(&mut self, state: &StateDatagram) {
        let mut named = self.named.clone();
        let mut packet = Packet::new(state.header.sequence, state.header.tick, state.epoch);
        for spawn in &state.spawns {
            named.insert(spawn.handle, (spawn.region, spawn.claimed));
            packet.spawns.push(self.spawn(spawn));
        }
        for &(handle, region) in &state.moves {
            if let Some((at, _)) = named.get_mut(&handle) {
                *at = region;
            }
        }
        packet.moves.clone_from(&state.moves);
        packet.removed.clone_from(&state.removals);
        for row in &state.rows {
            // Of another epoch, or a handle not yet known: the receiver drops the datagram.
            let (region, claimed) = named.get(&row.handle).copied().unwrap_or((HOME, false));
            packet.rows.push(WireRow {
                handle: row.handle,
                component: row.component.component,
                tick: row.tick,
                exact: claimed,
                bytes: self.value(&row.component, region),
            });
        }
        packet.tombstones.clone_from(&state.tombstones);
        packet.key_tombstones.clone_from(&state.key_tombstones);
        let before = self.receiver.ack();
        self.receiver.packet(&packet);
        if self.receiver.ack() != before {
            self.named = named;
        }
    }

    fn spawn(&self, spawn: &wire::WireSpawn) -> WireSpawn {
        let component = |component: &WireComponent| ComponentData {
            component: component.component,
            bytes: self.value(component, spawn.region),
        };
        WireSpawn {
            handle: spawn.handle,
            net: spawn.net,
            origin: spawn.origin,
            region: spawn.region,
            claimed: spawn.claimed,
            components: spawn.components.iter().map(component).collect(),
        }
    }

    /// The component's bytes as a world holds them.
    fn value(&self, component: &WireComponent, region: RegionId) -> Vec<u8> {
        match &component.value {
            WireValue::Exact(bytes) => bytes.clone(),
            WireValue::Quantised { position, rotation, rest } => {
                assert!(rest.is_empty(), "a place is a transform and nothing else");
                self.place(*position, *rotation, region)
            }
        }
    }

    fn place(&self, at: QuantisedPosition, turned: QuantisedRotation, region: RegionId) -> Vec<u8> {
        let origin = self.schema.form().origins.get(&region).copied().unwrap_or(Vec3::ZERO);
        let place = Place { translation: origin + at.dequantise(), rotation: turned.dequantise() };
        data(place).bytes
    }

    /// What the client is to hold of `bytes`, a [`Place`] of an entity in `region`.
    fn quantised(&self, bytes: &[u8], region: RegionId) -> Vec<u8> {
        let read = |at: usize, len: usize| &bytes[at..at + len];
        let translation = Vec3::from_canonical_bytes(
            <Vec3 as Canonical>::Bytes::try_from(read(TRANSLATION, size_of::<Vec3>()))
                .expect("the length"),
        );
        let rotation = Quat::from_canonical_bytes(
            <Quat as Canonical>::Bytes::try_from(read(ROTATION, size_of::<Quat>()))
                .expect("the length"),
        );
        let origin = self.schema.form().origins.get(&region).copied().unwrap_or(Vec3::ZERO);
        let position = QuantisedPosition::quantise(translation - origin);
        self.place(position, QuantisedRotation::quantise(rotation), region)
    }

    /// Sends `upward` to the server on the reliable channel, as a client that is not this
    /// model's might.
    pub fn send_up(&mut self, upward: Upward) {
        let now = self.now();
        self.up.send(now, upward, &self.link, &mut self.rng);
    }

    fn ask_resync(&mut self, now: u32) {
        if self.receiver.awaiting_full {
            self.requests_dropped += 1;
            return;
        }
        self.receiver.request_full();
        self.up.send(now, Upward::Resync, &self.link, &mut self.rng);
    }

    /// As the model's: a datagram names nothing that resides in a region the client has not
    /// acknowledged, and nothing at all of what has left such a region since its document.
    fn check_unopened(&mut self, bytes: &[u8]) {
        if self.watches.is_empty() {
            return;
        }
        let Ok(FromServer::State(state)) = self.schema.parse_from_server(bytes) else { return };
        let world = self.server().world();
        let handles = &self.packer.interest(CONNECTION).expect("connected").handles;
        let of = |handle: EntityHandle| handles.key_of(handle).expect("a handle of the table");
        let mut stated: BTreeSet<StableKey> =
            state.spawns.iter().map(wire::WireSpawn::key).collect();
        stated.extend(state.moves.iter().map(|&(handle, _)| of(handle)));
        stated.extend(state.removals.iter().map(|&(handle, _)| of(handle)));
        stated.extend(state.rows.iter().map(|row| of(row.handle)));
        let mut named = stated.clone();
        named.extend(state.tombstones.iter().map(|&(handle, _)| of(handle)));
        named.extend(state.key_tombstones.iter().map(|&(key, _)| key));
        for watch in &self.watches {
            for &key in stated.iter().filter(|_| watch.leave.is_none()) {
                let (region, stamp) = (watch.region, watch.stamp);
                assert_ne!(
                    world.region_of(key),
                    Some(region),
                    "{key:?} is named in {region:?}, sent at {stamp:?} and not acknowledged"
                );
            }
            for key in &watch.gone {
                assert!(!named.contains(key), "{key:?} left {watch:?} and is named");
            }
        }
        self.unopened_checks += 1;
    }

    /// Every frame holding an exact row of an entity holds one of each replicated component
    /// the server's entity had at the frame's tick.
    fn check_whole(&mut self, frame: &StagedFrame) {
        let mut exact: BTreeMap<StableKey, BTreeSet<ComponentKey>> = BTreeMap::new();
        for row in frame.rows().filter(|row| row.exact) {
            exact.entry(row.key).or_default().insert(row.component);
        }
        for (key, components) in exact {
            let server = &self.history[&frame.tick][&key];
            assert_eq!(&components, server, "{key:?} in the frame for {:?}", frame.tick);
            self.whole_checks += 1;
        }
    }

    fn hand_over(&mut self) {
        for frame in std::mem::take(&mut self.held) {
            let frame = Arc::new(frame);
            if self.app.client.is_none() {
                assert!(frame.full, "the first frame is the join's");
                self.app.build(frame.tick, self.layout);
            }
            self.app.hand(Arc::clone(&frame));
            self.frames.push(frame);
        }
    }

    pub fn step_client(&mut self, executor: &Executor, through: u32) {
        self.app.step(executor, through);
        let now = self.now();
        for upward in std::mem::take(&mut self.app.outbox) {
            match upward {
                Upward::Resync => self.ask_resync(now),
                other => self.up.send(now, other, &self.link, &mut self.rng),
            }
        }
    }

    /// The client's world equals the server's in the relevant regions, as the model's
    /// `assert_converged` has it, a [`Place`] of an entity the player has not claimed being
    /// what the quantiser leaves of it.
    pub fn assert_converged(&self, what: &str) {
        let server = self.server().world();
        let client = self.client().world();
        let mut relevant = self.model.relevant.clone();
        relevant.insert(HOME);
        let stats = self.receiver.stats;
        assert_eq!(stats.malformed, 0, "{what}: a datagram the receiver could not stage");
        assert_eq!(self.app.load_failures, 0, "{what}: every region load the frames asked for");
        assert_eq!(self.app.pending_refusals, 0, "{what}: nothing named in a pending region");
        assert_eq!(client.regions().collect::<BTreeSet<_>>(), relevant, "{what}: regions");
        let interest = self.packer.interest(CONNECTION).expect("connected");
        for &region in &relevant {
            let state = interest.regions.get(region).expect("relevant");
            assert!(state.open && state.ready, "{what}: {region:?} is {state:?}");
            assert_eq!(self.app.loaded.get(&region), Some(&state.stamp), "{what}: {region:?}");
            let table = self.receiver.tables.get(&region);
            assert_eq!(table, Some(&self.table(region)), "{what}: the table of {region:?}");
        }
        assert_eq!(interest.regions.len(), relevant.len(), "{what}: {:?}", interest.regions);
        assert!(self.late.is_empty() && self.requests.is_empty(), "{what}: documents awaited");
        assert!(self.packer.joining().is_empty(), "{what}: a place is held");
        assert!(self.packer.waiting().is_empty(), "{what}: a full frame is wanted");
        assert!(interest.regions.sets().is_empty(), "{what}: {:?}", interest.regions.sets());
        assert!(self.watches.is_empty(), "{what}: {:?} still watched", self.watches);
        let mut expected = rows_in(server, &relevant);
        for (&(key, component), (region, bytes)) in &mut expected {
            if component == Place::KEY && !self.model.claimed.contains(&key) {
                *bytes = self.quantised(bytes, *region);
            }
        }
        let held = replicated_rows(client);
        if held != expected {
            let rows = held.keys().chain(expected.keys());
            let wrong: BTreeSet<_> = rows.filter(|&at| held.get(at) != expected.get(at)).collect();
            for (key, component) in wrong {
                let (held, expected) =
                    (held.get(&(*key, *component)), expected.get(&(*key, *component)));
                let entity = interest.entities.get(key);
                eprintln!("{what}: {key:?} {component:?}: {held:?}, not {expected:?}: {entity:?}");
            }
            panic!("{what}: the worlds differ");
        }
        assert!(interest.entities.values().all(|e| e.tombstone.is_none() && e.acked.is_some()));
        let table: Vec<_> = interest.handles.iter().collect();
        let mirror: Vec<_> = self.receiver.handles.iter().collect();
        assert_eq!(mirror, table, "{what}: handles");
        if self.app.kind == WorldKind::Prediction {
            // It holds no `RemoteSlot`: it presents what is claimed.
            return;
        }
        let keys: BTreeSet<StableKey> = held.keys().map(|&(key, _)| key).collect();
        let mut unclaimed = 0;
        for &key in &keys {
            let slot = client.get::<RemoteSlot>(key).map(|remote| remote.slot);
            assert_eq!(slot.is_none(), self.model.claimed.contains(&key), "{what}: {key:?}");
            if let Some(slot) = slot {
                assert_eq!(self.receiver.slots.get(&key), Some(&slot), "{what}: {key:?}");
                let sample = self.receiver.reader.sample(slot, at_tick(self.now()));
                assert_ne!(sample, lactose_net_host::interpolation::RemoteSample::MISSING);
                unclaimed += 1;
            }
        }
        assert_eq!(self.receiver.slots.len(), unclaimed, "{what}: slots");
    }
}
