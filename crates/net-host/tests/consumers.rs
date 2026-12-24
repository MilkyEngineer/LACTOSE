//! Consumer sketches: what `lactose-net`'s packer and receiver, the presentation
//! schedule, `app`'s join and a throwaway transport write, type-checked against the
//! surface. They pin the surface the README promises: a change that breaks one is a
//! signature change to list. The loopback transport is also run, at the end, against the
//! trait's contract; the packer and receiver run as models in `replication.rs`.

#![forbid(unsafe_code)]
#![allow(dead_code, unused_variables, missing_docs, clippy::too_many_arguments)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lactose_bundle::ComponentData;
use lactose_core::{
    ComponentKey, Error, ErrorKind, NetId, PlayerId, PredictionKey, Result, StableKey, Tick,
};
use lactose_ecs::{RegionId, World, WorldKind};
use lactose_math::render::RenderPosition;
use lactose_math::{Quat, Scalar, Vec3};
use lactose_net_api::{
    InterpolationSlot, RemoteSlot, StagedFrame, StagedSpawn, StagingFrame, Tombstone,
    TombstoneCause,
};
use lactose_net_host::conformance::{self, Delivery, Link};
use lactose_net_host::handshake::{BoundaryBuildId, CookedDataHash, Handshake, ProtocolHash};
use lactose_net_host::interest::{ClientInterest, SendBudget};
use lactose_net_host::interpolation::{
    InterpolationBuffer, InterpolationReader, InterpolationWriter, PresentationTime, ReceivedPhase,
    ReceivedState, RemoteSample, SampleStatus,
};
use lactose_net_host::message::JoinAccepted;
use lactose_net_host::packet::{
    ConnectionHandles, EntityHandle, PacketRecord, PacketSequence, TickHeader,
};
use lactose_net_host::transport::{
    ConnectionId, Datagram, DisconnectReason, LinkStats, MAX_DATAGRAM_BYTES, PlayerKey, Transport,
    TransportEvent,
};
use lactose_net_host::{QuantisedPosition, QuantisedRotation};
use lactose_reflect::{Reflect, component, decode};
use lactose_sim::{Simulation, SimulationBuilder, TypeTable};

/// The sketch's replicated transform: three scalars and a teleport tick, as the physics
/// crate's components are shaped.
#[component(key = "sketch::position", persistent, replicated)]
pub struct Position {
    #[field(id = 1)]
    pub x: Scalar,
    #[field(id = 2)]
    pub y: Scalar,
    #[field(id = 3)]
    pub z: Scalar,
}

#[component(key = "sketch::teleported", persistent, replicated)]
pub struct Teleported(#[field(id = 1)] pub Tick);

// ---- 1. The packer: a mirror built from the gather's frames, packed per client ----

/// Every replicated row of every relevant region, as the server last gathered it: rows
/// replace, `Despawned` removes the entity's rows, `Removed` drops that row, `Moved`
/// re-homes; a full frame replaces the mirror outright.
#[derive(Default)]
struct Mirror {
    rows: BTreeMap<(StableKey, ComponentKey), (RegionId, Tick, Vec<u8>)>,
}

impl Mirror {
    fn absorb(&mut self, frame: &StagingFrame) {
        if frame.full {
            self.rows.clear();
        }
        for row in frame.rows() {
            self.rows.insert((row.key, row.component), (row.region, row.tick, row.bytes.to_vec()));
        }
        for entry in frame.structural() {
            match entry.change {
                lactose_ecs::StructuralChange::Despawned { key, .. } => {
                    self.rows.retain(|(k, _), _| *k != key);
                }
                lactose_ecs::StructuralChange::Removed { key, component } => {
                    self.rows.remove(&(key, component));
                }
                lactose_ecs::StructuralChange::Moved { key, to, .. } => {
                    for ((k, _), (region, _, _)) in self.rows.iter_mut() {
                        if *k == key {
                            *region = to;
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

/// A packer that fell behind merges the frames it finds, newest last.
fn packer_frame(from_gather: &Receiver<StagingFrame>) -> Option<StagingFrame> {
    let mut merged: Option<StagingFrame> = None;
    while let Ok(frame) = from_gather.try_recv() {
        match &mut merged {
            Some(older) => older.merge(frame),
            None => merged = Some(frame),
        }
    }
    merged
}

fn pack_one(
    frame: &StagingFrame,
    mirror: &Mirror,
    client: &mut ClientInterest,
    region_origin: &dyn Fn(RegionId) -> Vec3,
    sequence: PacketSequence,
) -> Result<PacketRecord> {
    let mut record =
        PacketRecord { sequence, tick: frame.tick, entities: Vec::new(), tombstones: Vec::new() };
    let header = TickHeader { sequence, tick: frame.tick, ack: None };
    let regions: Vec<RegionId> = client.regions.iter().map(|(region, _)| region).collect();
    for region in regions {
        let origin = region_origin(region);
        for row in frame.region(region) {
            let Some(interest) = client.entities.get_mut(&row.key) else { continue };
            if interest.tombstone.is_some() || interest.sends_whole() {
                continue;
            }
            if interest.acked.is_some_and(|acked| acked == row.tick) {
                continue;
            }
            if row.component == Position::KEY {
                let value: Position = decode(row.bytes)?;
                let relative = Vec3::new(value.x, value.y, value.z) - origin;
                // The wire names the handle and the quantised value. A row carries no
                // region: the position is relative to the origin of the region the
                // client's mirror has the entity in, which spawns and moves keep.
                let _on_the_wire = (interest.handle, QuantisedPosition::quantise(relative));
            }
            record.entities.push((interest.handle, row.tick));
        }
    }
    // An entity entering, a lost row or a claimed entity: whole from the mirror, not from
    // the frame.
    for (key, interest) in &client.entities {
        if interest.tombstone.is_none() && interest.sends_whole() {
            for ((k, component), (region, tick, bytes)) in &mirror.rows {
                if k == key {
                    let _whole = (interest.handle, *region, *component, *tick, bytes.as_slice());
                }
            }
            record.entities.push((interest.handle, frame.tick));
        }
    }
    for entry in frame.structural() {
        match entry.change {
            lactose_ecs::StructuralChange::Despawned { key, region } => client.leave(
                key,
                Tombstone { region, tick: entry.tick, cause: TombstoneCause::Destroyed },
            )?,
            lactose_ecs::StructuralChange::Removed { key, component } => {
                // On the wire as a removal, into `StagedFrame::removed` at the receiver.
                let _removal_on_the_wire = client.entities.get(&key).map(|e| (e.handle, component));
            }
            _ => {}
        }
    }
    for interest in client.entities.values() {
        if let Some(tombstone) = interest.tombstone
            && interest.in_flight.is_none()
        {
            record.tombstones.push((interest.handle, tombstone));
        }
    }
    client.sent(record.clone());
    let _ = header;
    Ok(record)
}

fn on_ack(client: &mut ClientInterest, header: &TickHeader) {
    if let Some(ack) = header.ack {
        client.acknowledge(ack);
    }
}

fn client_joins(player: PlayerId, connection: ConnectionId) -> ClientInterest {
    ClientInterest::new(player, connection, SendBudget::default())
}

/// The server at the cut of a full frame, for a join, a `ResyncRequest` or a gather that
/// started over: one call replaces the interest by the frame's regions and the entities
/// the mirror has in them, so the frame's spawns carry fresh handles and its epoch.
fn on_full_frame(
    client: &mut ClientInterest,
    mirror: &Mirror,
    regions: &BTreeSet<RegionId>,
    claimed: &BTreeSet<StableKey>,
    tick: Tick,
) {
    let entities: BTreeMap<StableKey, bool> = mirror
        .rows
        .iter()
        .filter(|(_, (region, ..))| regions.contains(region))
        .map(|(&(key, _), _)| (key, claimed.contains(&key)))
        .collect();
    client.resync(tick, regions.iter().copied(), entities);
    let _the_frame_names = (client.epoch, client.entities.keys(), &client.unnamed);
}

// ---- 2. The client's network thread: wire values into a staged frame and the
// interpolation buffer, with the server's handles mirrored ----

struct ClientReceiver {
    handles: ConnectionHandles,
    slots: BTreeMap<StableKey, InterpolationSlot>,
    newest: BTreeMap<(StableKey, ComponentKey), Tick>,
    /// The tick of the newest frame staged: a packet is staged only if its tick is after.
    staged: Option<Tick>,
    /// The epoch of the last full frame staged, which a state datagram must carry: one of
    /// another epoch names the handles of another frame's table.
    epoch: u8,
    /// Set from creation and from a `ResyncRequest` until a full frame is staged: no
    /// state datagram is staged meanwhile.
    awaiting_full: bool,
    writer: InterpolationWriter,
    to_app: Sender<Arc<StagedFrame>>,
}

/// What the receiver does with one server packet, by the rules of the README.
enum Admission {
    /// Stage it: its tick is after the newest frame staged.
    Stage,
    /// Drop it whole and do not acknowledge it, so the server resends what it carried.
    Drop,
}

impl ClientReceiver {
    fn new(to_app: Sender<Arc<StagedFrame>>) -> (Self, InterpolationReader) {
        let (writer, reader) = InterpolationBuffer::split(4096);
        let receiver = Self {
            handles: ConnectionHandles::new(),
            slots: BTreeMap::new(),
            newest: BTreeMap::new(),
            staged: None,
            epoch: 0,
            // A join's full frame is awaited from the start.
            awaiting_full: true,
            writer,
            to_app,
        };
        (receiver, reader)
    }

    /// A `ResyncRequest` sent: from now until a full frame is staged, no state datagram
    /// is.
    fn expect_full(&mut self) {
        self.awaiting_full = true;
    }

    /// The gate every server packet passes first. A full frame is staged whenever it
    /// arrives, asked for or not: a full gather cuts one for every client, and it ends a
    /// wait as the awaited one does. A state datagram is staged only if no full frame is
    /// awaited, its epoch is that of the last full frame staged and its header tick is
    /// after the newest frame staged.
    fn admit(&self, header: &TickHeader, epoch: u8, full: bool) -> Admission {
        let after_newest = self.staged.is_none_or(|newest| header.tick > newest);
        match (self.awaiting_full, full) {
            (_, true) => Admission::Stage,
            (false, false) if epoch == self.epoch && after_newest => Admission::Stage,
            (_, false) => Admission::Drop,
        }
    }

    /// A delta packet admitted: the frame it is staged into.
    fn begin_delta(&mut self, header: &TickHeader) -> StagedFrame {
        self.staged = Some(header.tick);
        StagedFrame::new(header.tick)
    }

    /// A full frame, admitted: the mirror and the slots start over now, not when a
    /// request was sent, since packets from before it were still being staged; and its
    /// epoch is from now the one a state datagram must carry.
    fn begin_full(&mut self, tick: Tick, epoch: u8) -> Result<StagedFrame> {
        self.awaiting_full = false;
        self.epoch = epoch;
        self.staged = Some(tick);
        self.handles.clear();
        for (_, slot) in std::mem::take(&mut self.slots) {
            self.writer.release(slot)?;
        }
        self.newest.clear();
        Ok(StagedFrame::resync(tick))
    }

    /// A component the server removed from a live entity.
    fn removed(
        &mut self,
        frame: &mut StagedFrame,
        handle: EntityHandle,
        component: ComponentKey,
    ) -> Result<()> {
        let key = self
            .handles
            .key_of(handle)
            .ok_or_else(|| Error::new(ErrorKind::NotFound, "a stale handle"))?;
        self.newest.remove(&(key, component));
        frame.removed.insert((key, component));
        Ok(())
    }

    fn spawn(
        &mut self,
        frame: &mut StagedFrame,
        net: NetId,
        origin: Option<PredictionKey>,
        region: RegionId,
        handle: EntityHandle,
        claimed: bool,
        components: Vec<ComponentData>,
    ) -> Result<()> {
        let key = origin.map_or(StableKey::Net(net), StableKey::Predicted);
        self.handles.insert(handle, key)?;
        let slot = if claimed {
            if let Some(slot) = self.slots.remove(&key) {
                self.writer.release(slot)?;
            }
            None
        } else {
            Some(match self.slots.get(&key) {
                Some(&slot) => slot,
                None => {
                    let slot = self.writer.allocate()?;
                    self.slots.insert(key, slot);
                    slot
                }
            })
        };
        frame.spawns.insert(net, StagedSpawn { origin, region, slot, components });
        Ok(())
    }

    fn row(
        &mut self,
        frame: &mut StagedFrame,
        handle: EntityHandle,
        tick: Tick,
        region: RegionId,
        origin_of: &dyn Fn(RegionId) -> Vec3,
        position: QuantisedPosition,
        rotation: QuantisedRotation,
        teleported: Tick,
    ) -> Result<()> {
        let key = self
            .handles
            .key_of(handle)
            .ok_or_else(|| Error::new(ErrorKind::NotFound, "a stale handle"))?;
        // Never a row older than one already staged for (key, component).
        if self.newest.get(&(key, Position::KEY)).is_some_and(|&newest| tick <= newest) {
            return Ok(());
        }
        self.newest.insert((key, Position::KEY), tick);
        let position = position.dequantise() + origin_of(region);
        let image = Position { x: position.x, y: position.y, z: position.z };
        let _ = frame.push_row(
            key,
            Position::KEY,
            tick,
            false,
            lactose_reflect::bytemuck::bytes_of(&image),
        );
        if let Some(&slot) = self.slots.get(&key) {
            let state = ReceivedState {
                tick,
                teleported,
                position,
                rotation: rotation.dequantise(),
                phase: ReceivedPhase::NONE,
            };
            self.writer.push(slot, state)?;
        }
        Ok(())
    }

    fn moved(&mut self, frame: &mut StagedFrame, handle: EntityHandle, to: RegionId) -> Result<()> {
        let key = self
            .handles
            .key_of(handle)
            .ok_or_else(|| Error::new(ErrorKind::NotFound, "a stale handle"))?;
        frame.moves.insert(key, to);
        Ok(())
    }

    fn tombstone(
        &mut self,
        frame: &mut StagedFrame,
        handle: EntityHandle,
        tombstone: Tombstone,
    ) -> Result<()> {
        // A tombstone for a handle the mirror does not hold: the entity left before its
        // spawn was ever staged.
        let Some(key) = self.handles.release(handle) else { return Ok(()) };
        if let Some(slot) = self.slots.remove(&key) {
            self.writer.release(slot)?;
        }
        frame.despawns.insert(key, tombstone);
        Ok(())
    }

    fn finish(&mut self, frame: StagedFrame) {
        let _ = self.to_app.send(Arc::new(frame));
    }
}

// ---- 3. The presentation schedule: slots from the rows, one batch sample, render space ----

fn present_remote(
    world: &World,
    reader: &InterpolationReader,
    at: PresentationTime,
    samples: &mut Vec<RemoteSample>,
    uploads: &mut Vec<(StableKey, RenderPosition, Quat)>,
) {
    let mut keys = Vec::new();
    let mut slots = Vec::new();
    for column in world.columns::<RemoteSlot>() {
        for (key, value) in column.keys().iter().zip(column.values()) {
            keys.push(*key);
            slots.push(value.slot);
        }
    }
    samples.clear();
    samples.resize(slots.len(), RemoteSample::MISSING);
    reader.sample_batch(&slots, at, samples);
    for (key, sample) in keys.iter().zip(samples.iter()) {
        if sample.status != SampleStatus::Missing {
            uploads.push((*key, RenderPosition::from_sim(sample.position), sample.rotation));
        }
    }
}

// ---- 4. The handshake and the join ----

fn our_handshake(types: &TypeTable, build: BoundaryBuildId, cooked: CookedDataHash) -> Handshake {
    Handshake { protocol: ProtocolHash::of(types.registry()), build, cooked }
}

fn accept(ours: Handshake, first_datagram: &[u8]) -> Result<()> {
    let bytes: &[u8; Handshake::ENCODED_LEN] = first_datagram
        .try_into()
        .map_err(|_| Error::new(ErrorKind::InvalidData, "a handshake is 24 bytes"))?;
    ours.check(Handshake::from_bytes(bytes))?;
    Ok(())
}

/// `app` on a client: the worlds start at the server's tick, so the full frame for that
/// tick is due at their first sync point.
fn client_worlds(accepted: JoinAccepted) -> Result<(Simulation, Simulation)> {
    let build = |kind| {
        let mut types = TypeTable::new();
        lactose_net_api::register_types(&mut types)?;
        SimulationBuilder::new(kind, types)
            .tick(accepted.tick)
            .setup(lactose_net_api::setup)
            .systems(lactose_net_api::register_systems)
            .build()
    };
    let _local = accepted.player;
    Ok((build(WorldKind::Client)?, build(WorldKind::Prediction)?))
}

// ---- 5. A loopback transport of many clients: the whole implementation, a page ----

/// What crosses a wire: a datagram, or an end's close, behind the datagrams the end sent
/// before it.
enum Crossing {
    Data(Vec<u8>),
    Close,
}

/// One client's wire to the server, shared by its two ends.
#[derive(Default)]
struct Wire {
    up: VecDeque<Crossing>,
    down: VecDeque<Crossing>,
    /// Set when the server has yielded `Connected` for the dial.
    accepted: bool,
}

type Shared = Arc<Mutex<Wire>>;
type Dials = Arc<Mutex<Vec<(PlayerKey, Shared)>>>;

/// What a loopback does wrong, for the tests that hold the suite to failing a wrong
/// transport. `None` is the transport.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Fault {
    None,
    /// A close overtakes the datagrams sent before it, which are discarded: the reason an
    /// end gives just before `disconnect` is never heard.
    CloseDropsWhatWasSent,
    /// The server's `disconnect` tells nobody and closes nothing.
    ServerCloseIsDeaf,
    /// The server reports every datagram under its newest connection, closes every
    /// connection when one is closed, and gives a new connection the least ID that is free.
    CrossesConnections,
    /// The server's `disconnect` of one connection ends every connection, and nothing else
    /// of the transport is wrong.
    ServerCloseEndsAll,
    /// Once the server has closed one connection, what it sends on the others is lost.
    ServerCloseMutesOthers,
}

struct Peer {
    wire: Shared,
    key: PlayerKey,
    stats: LinkStats,
}

/// The end that accepts. One `poll` yields the dials in the order they were made, then
/// what arrived, by ascending connection ID and in the order sent on each.
struct LoopbackServer {
    fault: Fault,
    dials: Dials,
    peers: BTreeMap<u32, Peer>,
    last: u32,
    closed: Vec<TransportEvent>,
    /// Set by `Fault::ServerCloseMutesOthers` at the server's first close.
    muted: bool,
}

/// What dials a [`LoopbackServer`].
#[derive(Clone)]
struct Dialer {
    fault: Fault,
    dials: Dials,
}

/// The end that dialled; it names the server by one connection ID.
struct LoopbackClient {
    fault: Fault,
    wire: Shared,
    stats: LinkStats,
    connected: bool,
    open: bool,
    closing: Option<DisconnectReason>,
}

const THE_SERVER: ConnectionId = ConnectionId(1);

fn loopback(fault: Fault) -> (LoopbackServer, Dialer) {
    let dials = Dials::default();
    let server = LoopbackServer {
        fault,
        dials: Arc::clone(&dials),
        peers: BTreeMap::new(),
        last: 0,
        closed: Vec::new(),
        muted: false,
    };
    (server, Dialer { fault, dials })
}

fn fresh_stats() -> LinkStats {
    LinkStats { rtt: Some(Duration::ZERO), ..LinkStats::default() }
}

fn sendable(payload: &[u8]) -> Result<()> {
    if payload.is_empty() || payload.len() > MAX_DATAGRAM_BYTES {
        return Err(Error::new(ErrorKind::InvalidData, "a datagram of one byte to the limit"));
    }
    Ok(())
}

fn no_connection() -> Error {
    Error::new(ErrorKind::NotFound, "no such connection")
}

fn counted(stats: &mut LinkStats, payload: &[u8], sent: bool) {
    let (datagrams, bytes) = if sent {
        (&mut stats.datagrams_sent, &mut stats.bytes_sent)
    } else {
        (&mut stats.datagrams_received, &mut stats.bytes_received)
    };
    *datagrams += 1;
    *bytes += payload.len() as u64;
}

/// What a faulty close does to the datagrams queued before it.
fn overtaken(fault: Fault, queue: &mut VecDeque<Crossing>) {
    let closes = queue.iter().any(|crossing| matches!(crossing, Crossing::Close));
    if closes && fault == Fault::CloseDropsWhatWasSent {
        queue.retain(|crossing| matches!(crossing, Crossing::Close));
    }
}

impl Dialer {
    fn dial(&self, key: PlayerKey) -> LoopbackClient {
        let wire = Shared::default();
        self.dials.lock().expect("no end panics holding it").push((key, Arc::clone(&wire)));
        LoopbackClient {
            fault: self.fault,
            wire,
            stats: fresh_stats(),
            connected: false,
            open: true,
            closing: None,
        }
    }
}

impl Transport for LoopbackServer {
    fn send(&mut self, to: ConnectionId, payload: &[u8]) -> Result<()> {
        sendable(payload)?;
        let peer = self.peers.get_mut(&to.0).ok_or_else(no_connection)?;
        let mut wire = peer.wire.lock().expect("no end panics holding it");
        if !self.muted {
            wire.down.push_back(Crossing::Data(payload.to_vec()));
        }
        counted(&mut peer.stats, payload, true);
        Ok(())
    }

    fn poll(&mut self, _now: Instant, events: &mut Vec<TransportEvent>) {
        events.append(&mut self.closed);
        let dials = std::mem::take(&mut *self.dials.lock().expect("no end panics holding it"));
        for (key, wire) in dials {
            let id = if self.fault == Fault::CrossesConnections {
                (1..).find(|id| !self.peers.contains_key(id)).expect("some ID is free")
            } else {
                self.last += 1;
                self.last
            };
            wire.lock().expect("no end panics holding it").accepted = true;
            self.peers.insert(id, Peer { wire, key, stats: fresh_stats() });
            events.push(TransportEvent::Connected(ConnectionId(id)));
        }
        let newest = self.peers.keys().next_back().copied();
        let mut ended = Vec::new();
        for (&id, peer) in &mut self.peers {
            let under = match (self.fault, newest) {
                (Fault::CrossesConnections, Some(newest)) => newest,
                _ => id,
            };
            let mut wire = peer.wire.lock().expect("no end panics holding it");
            overtaken(self.fault, &mut wire.up);
            while let Some(crossing) = wire.up.pop_front() {
                match crossing {
                    Crossing::Data(payload) => {
                        counted(&mut peer.stats, &payload, false);
                        let datagram = Datagram::new(ConnectionId(under), payload);
                        events.push(TransportEvent::Received(datagram.expect("checked when sent")));
                    }
                    Crossing::Close => {
                        ended.push(id);
                        let (connection, reason) = (ConnectionId(id), DisconnectReason::Remote);
                        events.push(TransportEvent::Disconnected { connection, reason });
                        break;
                    }
                }
            }
        }
        for id in ended {
            self.peers.remove(&id);
        }
    }

    fn player_key(&self, connection: ConnectionId) -> Option<PlayerKey> {
        self.peers.get(&connection.0).map(|peer| peer.key)
    }

    fn stats(&self, connection: ConnectionId) -> Option<LinkStats> {
        self.peers.get(&connection.0).map(|peer| peer.stats)
    }

    fn disconnect(&mut self, connection: ConnectionId) {
        if self.fault == Fault::ServerCloseIsDeaf || !self.peers.contains_key(&connection.0) {
            return;
        }
        let all = matches!(self.fault, Fault::CrossesConnections | Fault::ServerCloseEndsAll);
        let closing: Vec<u32> =
            if all { self.peers.keys().copied().collect() } else { vec![connection.0] };
        self.muted |= self.fault == Fault::ServerCloseMutesOthers;
        for id in closing {
            let peer = self.peers.remove(&id).expect("listed");
            peer.wire.lock().expect("no end panics holding it").down.push_back(Crossing::Close);
            let (connection, reason) = (ConnectionId(id), DisconnectReason::Local);
            self.closed.push(TransportEvent::Disconnected { connection, reason });
        }
    }
}

impl Transport for LoopbackClient {
    fn send(&mut self, to: ConnectionId, payload: &[u8]) -> Result<()> {
        sendable(payload)?;
        if to != THE_SERVER || !self.open || !self.connected {
            return Err(no_connection());
        }
        let mut wire = self.wire.lock().expect("no end panics holding it");
        wire.up.push_back(Crossing::Data(payload.to_vec()));
        counted(&mut self.stats, payload, true);
        Ok(())
    }

    fn poll(&mut self, _now: Instant, events: &mut Vec<TransportEvent>) {
        if let Some(reason) = self.closing.take() {
            events.push(TransportEvent::Disconnected { connection: THE_SERVER, reason });
        }
        if !self.open {
            return;
        }
        let mut wire = self.wire.lock().expect("no end panics holding it");
        if !self.connected && wire.accepted {
            self.connected = true;
            events.push(TransportEvent::Connected(THE_SERVER));
        }
        overtaken(self.fault, &mut wire.down);
        while let Some(crossing) = wire.down.pop_front() {
            match crossing {
                Crossing::Data(payload) => {
                    counted(&mut self.stats, &payload, false);
                    let datagram = Datagram::new(THE_SERVER, payload).expect("checked when sent");
                    events.push(TransportEvent::Received(datagram));
                }
                Crossing::Close => {
                    self.open = false;
                    let reason = DisconnectReason::Remote;
                    events.push(TransportEvent::Disconnected { connection: THE_SERVER, reason });
                    break;
                }
            }
        }
    }

    fn player_key(&self, _connection: ConnectionId) -> Option<PlayerKey> {
        None
    }

    fn stats(&self, connection: ConnectionId) -> Option<LinkStats> {
        (connection == THE_SERVER && self.open && self.connected).then_some(self.stats)
    }

    fn disconnect(&mut self, connection: ConnectionId) {
        if connection == THE_SERVER && self.open && self.connected {
            self.open = false;
            self.closing = Some(DisconnectReason::Local);
            self.wire.lock().expect("no end panics holding it").up.push_back(Crossing::Close);
        }
    }
}

/// The network thread's loop shape: a transport behind the trait, events in, datagrams
/// out, bounded by the datagram size.
fn network_thread_step(
    transport: &mut dyn Transport,
    now: Instant,
    events: &mut Vec<TransportEvent>,
) {
    events.clear();
    transport.poll(now, events);
    for event in events.drain(..) {
        match event {
            TransportEvent::Connected(connection) => {
                let _ = transport.send(connection, &[0; MAX_DATAGRAM_BYTES]);
            }
            TransportEvent::Received(datagram) => {
                let _ = (datagram.connection, datagram.payload());
            }
            TransportEvent::Disconnected { connection, reason } => {
                let _ = (connection, reason);
            }
        }
    }
}

// ---- 6. Values the spike pins ----

fn constants_pinned() {
    let _: usize = Handshake::ENCODED_LEN;
    let _ = EntityHandle::CAPACITY;
    let _ = lactose_net_host::quant::POSITION_UNITS_PER_METRE;
    let _ = lactose_net_host::interpolation::STATES_PER_SLOT;
    let _ = lactose_net_host::clock::MAX_RATE_ADJUST_THOUSANDTHS;
    let _ = lactose_net_host::handshake::PROTOCOL_VERSION;
}

// ---- 7. The loopback, run under the conformance suite ----

/// The sketch as the suite's link: its time does not pass, and it loses nothing.
struct LoopbackLink {
    now: Instant,
    fault: Fault,
    dialer: Option<Dialer>,
}

impl LoopbackLink {
    fn new(fault: Fault) -> Self {
        Self { now: Instant::now(), fault, dialer: None }
    }
}

impl Link for LoopbackLink {
    type Server = LoopbackServer;
    type Client = LoopbackClient;

    fn pair(&mut self, key: PlayerKey) -> (LoopbackServer, LoopbackClient) {
        let (server, dialer) = loopback(self.fault);
        let client = dialer.dial(key);
        self.dialer = Some(dialer);
        (server, client)
    }

    fn dial(&mut self, key: PlayerKey) -> LoopbackClient {
        self.dialer.as_ref().expect("a pair is made first").dial(key)
    }

    fn now(&mut self) -> Instant {
        self.now
    }

    fn delivery(&self) -> Delivery {
        Delivery::Ordered
    }
}

#[test]
fn the_loopback_establishes_a_connection() {
    conformance::establishes(&mut LoopbackLink::new(Fault::None));
}

#[test]
fn the_loopback_carries_datagrams_whole() {
    conformance::carries_datagrams_whole(&mut LoopbackLink::new(Fault::None));
}

#[test]
fn the_loopback_refuses_what_it_cannot_send() {
    conformance::refuses_what_it_cannot_send(&mut LoopbackLink::new(Fault::None));
}

#[test]
fn the_loopback_ends_a_connection() {
    conformance::ends_a_connection(&mut LoopbackLink::new(Fault::None));
}

#[test]
fn the_loopback_delivers_what_was_sent_before_a_close() {
    conformance::delivers_what_was_sent_before_a_close(&mut LoopbackLink::new(Fault::None));
}

#[test]
fn the_loopback_keeps_connections_apart() {
    conformance::keeps_connections_apart(&mut LoopbackLink::new(Fault::None));
}

#[test]
fn the_loopback_passes_the_suite() {
    conformance::run(&mut LoopbackLink::new(Fault::None));
}

/// Review A6 of milestone 4's facade: three wrong transports passed the suite. Each
/// fails it now, at the check that names what it breaks.
#[test]
#[should_panic(expected = "last datagrams before its close")]
fn a_close_that_drops_what_was_sent_fails_the_suite() {
    conformance::run(&mut LoopbackLink::new(Fault::CloseDropsWhatWasSent));
}

#[test]
#[should_panic(expected = "a server's close")]
fn a_server_whose_close_is_deaf_fails_the_suite() {
    conformance::run(&mut LoopbackLink::new(Fault::ServerCloseIsDeaf));
}

#[test]
#[should_panic(expected = "under the first")]
fn a_server_that_crosses_its_connections_fails_the_suite() {
    conformance::run(&mut LoopbackLink::new(Fault::CrossesConnections));
}

/// The second review of the facade: two more passed, since the suite closed one connection
/// of several from the client's end alone. The server's close of one is checked now too.
#[test]
#[should_panic(expected = "the server's close of one connection leaves another")]
fn a_server_whose_close_ends_every_connection_fails_the_suite() {
    conformance::run(&mut LoopbackLink::new(Fault::ServerCloseEndsAll));
}

#[test]
#[should_panic(expected = "what the server sends the second after it closed the third")]
fn a_server_whose_close_mutes_its_other_connections_fails_the_suite() {
    conformance::run(&mut LoopbackLink::new(Fault::ServerCloseMutesOthers));
}

/// The suite's check of a refused dial, which this loopback cannot make: type-checked
/// for the transports that can.
fn a_refused_dial_is_checked(
    link: &mut LoopbackLink,
    server: &mut LoopbackServer,
    client: &mut LoopbackClient,
) {
    let refusal = lactose_net_host::transport::Refusal::Full;
    conformance::refuses_a_dial(link, server, client, refusal);
}

/// A link that loses every datagram still passes, and so proves nothing of delivery: the
/// suite expects no arrival of a link that says it is lossy, which is why the test of a
/// transport that ships must answer otherwise over a link that loses nothing.
struct Lossy<T>(T);

impl<T: Transport> Transport for Lossy<T> {
    fn send(&mut self, to: ConnectionId, payload: &[u8]) -> Result<()> {
        sendable(payload)?;
        match self.0.stats(to) {
            Some(_) => Ok(()),
            None => Err(no_connection()),
        }
    }

    fn poll(&mut self, now: Instant, events: &mut Vec<TransportEvent>) {
        self.0.poll(now, events);
    }

    fn player_key(&self, connection: ConnectionId) -> Option<PlayerKey> {
        self.0.player_key(connection)
    }

    fn stats(&self, connection: ConnectionId) -> Option<LinkStats> {
        self.0.stats(connection)
    }

    fn disconnect(&mut self, connection: ConnectionId) {
        self.0.disconnect(connection);
    }
}

struct LossyLink(LoopbackLink);

impl Link for LossyLink {
    type Server = Lossy<LoopbackServer>;
    type Client = Lossy<LoopbackClient>;

    fn pair(&mut self, key: PlayerKey) -> (Lossy<LoopbackServer>, Lossy<LoopbackClient>) {
        let (server, client) = self.0.pair(key);
        (Lossy(server), Lossy(client))
    }

    fn dial(&mut self, key: PlayerKey) -> Lossy<LoopbackClient> {
        Lossy(self.0.dial(key))
    }

    fn now(&mut self) -> Instant {
        self.0.now()
    }

    fn delivery(&self) -> Delivery {
        Delivery::Lossy
    }
}

#[test]
fn a_link_that_loses_everything_passes_the_suite() {
    conformance::run(&mut LossyLink(LoopbackLink::new(Fault::None)));
}

/// What the suite holds a link to that says it loses nothing: a link that loses every
/// datagram and says so fails at the first check that sends one.
struct Liar(LossyLink);

impl Link for Liar {
    type Server = Lossy<LoopbackServer>;
    type Client = Lossy<LoopbackClient>;

    fn pair(&mut self, key: PlayerKey) -> (Lossy<LoopbackServer>, Lossy<LoopbackClient>) {
        self.0.pair(key)
    }

    fn dial(&mut self, key: PlayerKey) -> Lossy<LoopbackClient> {
        self.0.dial(key)
    }

    fn now(&mut self) -> Instant {
        self.0.now()
    }

    fn delivery(&self) -> Delivery {
        Delivery::Unordered
    }
}

#[test]
#[should_panic(expected = "every datagram arrives")]
fn a_link_that_loses_datagrams_and_says_it_does_not_fails_the_suite() {
    conformance::run(&mut Liar(LossyLink(LoopbackLink::new(Fault::None))));
}
