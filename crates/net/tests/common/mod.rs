//! What the wire's tests share: a registry with a component of each shape the wire tells
//! apart, every datagram and message of the wire drawn from a seed, valid as
//! `lactose_net_host::wire` states it, and a second reader of them all ([`reader`]).

#![allow(dead_code, reason = "each test binary uses part of the shared module")]

pub mod reader;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use lactose_asset_api::{AssetFailure, AssetId, AssetVersion, VersionTable};
use lactose_bundle::{ComponentData, Overlay, Record};
use lactose_core::{ComponentKey, ErrorKind, NetId, PlayerId, PredictionKey, StableKey, Tick};
use lactose_ecs::{RegionId, RegionMode};
use lactose_input::{AXIS_SCALE, Actions, Axis2, Pitch, PlayerInput, REDUNDANT_SAMPLES, Yaw};
use lactose_math::{Quat, Scalar, Vec3};
use lactose_net::random::{Entropy, SeededEntropy};
use lactose_net::wire::{
    ClientMessage, FullFrame, InputDatagram, PhaseForm, Receipt, ReceiptEntry, ServerMessage,
    StateDatagram, TransformForm, WireComponent, WireForm, WireRow, WireSchema, WireSpawn,
    WireValue,
};
use lactose_net_api::{OverlayPayload, RegionChange, RegionRelevance, Tombstone, TombstoneCause};
use lactose_net_host::message::{
    ClientReady, JoinAccepted, MessageSequence, ResyncReason, ResyncRequest,
};
use lactose_net_host::packet::{AckField, EntityHandle, PacketSequence, TickHeader};
use lactose_net_host::wire::SUBSTITUTED_WINDOW_TICKS;
use lactose_net_host::{QuantisedPosition, QuantisedRotation};
use lactose_reflect::{Padding, Reflect, Registry, component};
use lactose_sim::{AssetFailureEvent, TimeScale};

/// The component that holds the transform, with fields before, between and after what the
/// wire quantises, one of which not every byte is a value of.
#[component(key = "wire::body", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Body {
    #[field(id = 1)]
    pub kind: u32,
    #[field(id = 2)]
    pub alert: bool,
    #[field(padding)]
    pad: Padding<3>,
    #[field(id = 3)]
    pub translation: Vec3,
    #[field(id = 4)]
    pub speed: Scalar,
    #[field(id = 5)]
    pub rotation: Quat,
    #[field(id = 6)]
    pub grip: u32,
    #[field(padding)]
    tail: Padding<4>,
}

/// The component that holds the phase.
#[component(key = "wire::clip", transient, replicated)]
#[derive(PartialEq, Debug)]
pub struct Clip {
    #[field(id = 1)]
    pub of: u32,
    #[field(id = 2)]
    pub phase: u32,
}

/// A component whose bytes are not all values.
#[component(key = "wire::awake", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Awake(#[field(id = 1)] pub bool);

/// A component of no bytes.
#[component(key = "wire::marked", persistent, replicated)]
#[derive(PartialEq, Debug)]
pub struct Marked;

/// Not replicated and not transient: neither a row nor a statement may name it.
#[component(key = "wire::purse", persistent)]
#[derive(PartialEq, Debug)]
pub struct Purse(#[field(id = 1)] pub i64);

/// What a statement may name.
#[component(key = "wire::grounded", transient)]
#[derive(PartialEq, Debug)]
pub struct Grounded(#[field(id = 1)] pub u32);

/// Another.
#[component(key = "wire::stunned", transient)]
#[derive(PartialEq, Debug)]
pub struct Stunned(#[field(id = 1)] pub u32);

pub fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register::<Body>().expect("a new key");
    registry.register::<Clip>().expect("a new key");
    registry.register::<Awake>().expect("a new key");
    registry.register::<Marked>().expect("a new key");
    registry.register::<Purse>().expect("a new key");
    registry.register::<Grounded>().expect("a new key");
    registry.register::<Stunned>().expect("a new key");
    registry
}

fn at(offset: usize) -> u16 {
    u16::try_from(offset).expect("a small component")
}

pub fn transform_form() -> TransformForm {
    TransformForm {
        component: Body::KEY,
        translation: at(core::mem::offset_of!(Body, translation)),
        rotation: at(core::mem::offset_of!(Body, rotation)),
    }
}

pub fn phase_form() -> PhaseForm {
    PhaseForm {
        component: Clip::KEY,
        of: at(core::mem::offset_of!(Clip, of)),
        phase: at(core::mem::offset_of!(Clip, phase)),
    }
}

pub fn form() -> WireForm {
    WireForm {
        transform: Some(transform_form()),
        phase: Some(phase_form()),
        origins: BTreeMap::new(),
    }
}

pub fn schema() -> WireSchema {
    WireSchema::new(&registry(), form()).expect("the form fits the registry")
}

/// The bytes of a `Body` that a quantised value carries as they are.
pub const BODY_REST: usize = size_of::<Body>() - size_of::<Vec3>() - size_of::<Quat>();

pub struct Draws(SeededEntropy);

impl Draws {
    pub fn new(seed: u64) -> Self {
        Self(SeededEntropy::new(seed))
    }

    pub fn word(&mut self) -> u64 {
        let mut word = [0; 8];
        self.0.fill(&mut word).expect("a seeded source never fails");
        u64::from_le_bytes(word)
    }

    /// Below `bound`, or zero for a bound of zero.
    pub fn below(&mut self, bound: usize) -> usize {
        (self.word() % bound.max(1) as u64) as usize
    }

    pub fn range(&mut self, len: usize) -> std::ops::Range<usize> {
        let (a, b) = (self.below(len + 1), self.below(len + 1));
        a.min(b)..a.max(b)
    }

    pub fn flip(&mut self) -> bool {
        self.word() & 1 == 1
    }

    pub fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.word() as u8).collect()
    }

    /// At most `most` of what `draw` draws, ascending and none twice.
    pub fn set<T: Ord>(&mut self, most: usize, mut draw: impl FnMut(&mut Self) -> T) -> Vec<T> {
        let count = self.below(most + 1);
        let set: BTreeSet<T> = (0..count).map(|_| draw(self)).collect();
        set.into_iter().collect()
    }

    pub fn tick(&mut self) -> Tick {
        Tick(self.word() as u32)
    }

    pub fn region(&mut self) -> RegionId {
        RegionId(self.word())
    }

    pub fn net(&mut self) -> NetId {
        NetId::from_bits(self.word() | 1).expect("not zero")
    }

    pub fn origin(&mut self) -> PredictionKey {
        PredictionKey {
            player: PlayerId(self.below(3) as u32),
            input_tick: self.tick(),
            ordinal: self.word() as u32,
        }
    }

    pub fn key(&mut self) -> StableKey {
        if self.flip() { StableKey::Net(self.net()) } else { StableKey::Predicted(self.origin()) }
    }

    /// Handles in the order a section has them, no index twice.
    pub fn handles(&mut self, most: usize) -> Vec<EntityHandle> {
        let indices = self.set(most, |draws| draws.word() as u16);
        let named = |index| EntityHandle { index, generation: self.word() as u16 | 1 };
        indices.into_iter().map(named).collect()
    }

    pub fn acks(&mut self) -> Option<AckField> {
        self.flip().then(|| AckField {
            latest: PacketSequence(self.word() as u16),
            bits: self.word() as u32,
        })
    }

    pub fn header(&mut self) -> TickHeader {
        TickHeader {
            sequence: PacketSequence(self.word() as u16),
            tick: self.tick(),
            ack: self.acks(),
        }
    }

    /// A value of `component`: for the one that holds the transform, in the form asked for.
    pub fn component(&mut self, component: ComponentKey, quantised: bool) -> WireComponent {
        let body = |mut bytes: Vec<u8>, alert| {
            // `alert`, the padding after it and the padding at the end.
            bytes[4..8].copy_from_slice(&[u8::from(alert), 0, 0, 0]);
            let tail = bytes.len() - 4;
            bytes[tail..].fill(0);
            bytes
        };
        let alert = self.flip();
        let value = if component == Body::KEY && quantised {
            WireValue::Quantised {
                position: QuantisedPosition {
                    x: self.word() as i32,
                    y: self.word() as i32,
                    z: self.word() as i32,
                },
                rotation: QuantisedRotation {
                    x: self.word() as i16,
                    y: self.word() as i16,
                    z: self.word() as i16,
                    w: self.word() as i16,
                },
                rest: body(self.bytes(BODY_REST), alert),
            }
        } else if component == Body::KEY {
            WireValue::Exact(body(self.bytes(size_of::<Body>()), alert))
        } else if component == Clip::KEY {
            WireValue::Exact(self.bytes(size_of::<Clip>()))
        } else if component == Awake::KEY {
            WireValue::Exact(vec![u8::from(alert)])
        } else {
            assert_eq!(component, Marked::KEY);
            WireValue::Exact(Vec::new())
        };
        WireComponent { component, value }
    }

    pub fn replicated(&mut self) -> ComponentKey {
        [Body::KEY, Clip::KEY, Awake::KEY, Marked::KEY][self.below(4)]
    }

    pub fn spawns(&mut self, most: usize) -> Vec<WireSpawn> {
        let handles = self.handles(most);
        let spawn = |handle| {
            let origin = self.flip().then(|| self.origin());
            let (keys, claimed) = (self.set(4, Self::replicated), self.flip());
            let component = |key| self.component(key, !claimed);
            let components = keys.into_iter().map(component).collect();
            WireSpawn {
                handle,
                net: self.net(),
                origin,
                region: self.region(),
                claimed,
                components,
            }
        };
        handles.into_iter().map(spawn).collect()
    }

    pub fn tombstone(&mut self) -> Tombstone {
        let cause = if self.flip() { TombstoneCause::Destroyed } else { TombstoneCause::Left };
        Tombstone { region: self.region(), tick: self.tick(), cause }
    }

    pub fn statements(&mut self, most: usize) -> Vec<(EntityHandle, Vec<ComponentKey>)> {
        let named = |draws: &mut Self| [Grounded::KEY, Stunned::KEY][draws.below(2)];
        let handles = self.handles(most);
        handles.into_iter().map(|handle| (handle, self.set(2, named))).collect()
    }

    /// Ticks as a state datagram of `tick` names the substituted ones: any of its window.
    pub fn substituted(&mut self, tick: Tick) -> Vec<Tick> {
        let bits = self.word() as u32 & self.word() as u32;
        let window = (0..SUBSTITUTED_WINDOW_TICKS as u32).rev();
        let named = window.filter(|back| bits >> back & 1 == 1);
        named.map(|back| Tick(tick.0.wrapping_sub(back))).collect()
    }

    /// A state datagram of up to `most` entries a section. Two always fit a datagram.
    pub fn state(&mut self, most: usize) -> StateDatagram {
        let pairs = |draws: &mut Self| {
            let handles = draws.handles(2);
            let pairs = draws.set(most, |draws| (draws.below(handles.len()), draws.replicated()));
            let named = |(at, key): (usize, ComponentKey)| Some((*handles.get(at)?, key));
            pairs.into_iter().filter_map(named).collect::<Vec<_>>()
        };
        // No row states whether its entity is claimed, so either form is one.
        let row = |draws: &mut Self, (handle, key)| {
            let quantised = draws.flip();
            WireRow { handle, component: draws.component(key, quantised), tick: draws.tick() }
        };
        let header = self.header();
        StateDatagram {
            header,
            epoch: self.word() as u8,
            applied_input: self.tick(),
            margin: self.word() as i8,
            held: self.word() as u8,
            substituted: self.substituted(header.tick),
            spawns: self.spawns(most),
            moves: self.handles(most).into_iter().map(|handle| (handle, self.region())).collect(),
            removals: pairs(self),
            rows: pairs(self).into_iter().map(|pair| row(self, pair)).collect(),
            tombstones: {
                let handles = self.handles(most);
                handles.into_iter().map(|handle| (handle, self.tombstone())).collect()
            },
            key_tombstones: {
                let keys = self.set(most, Self::key);
                keys.into_iter().map(|key| (key, self.tombstone())).collect()
            },
            statements: self.statements(most),
        }
    }

    pub fn sample(&mut self) -> PlayerInput {
        // Inside the unit disc whatever the two are.
        let axis = |word: u64| (word as i16) / 2;
        let held = self.word() as u32;
        let input = PlayerInput {
            movement: Axis2 { x: axis(self.word()), y: axis(self.word()) },
            yaw: Yaw(self.word() as u16),
            pitch: Pitch((self.word() as i16) / 4),
            held: Actions(held),
            pressed: Actions(self.word() as u32 & held),
            released: Actions(self.word() as u32 & !held),
        };
        const { assert!(AXIS_SCALE == i16::MAX) };
        input.validate().expect("a valid sample");
        input
    }

    pub fn input(&mut self) -> InputDatagram {
        let samples = 1 + self.below(REDUNDANT_SAMPLES);
        InputDatagram {
            header: self.header(),
            samples: (0..samples).map(|_| self.sample()).collect(),
        }
    }

    /// A receipt whose messages have at most `most` fragments each.
    pub fn receipt(&mut self, most: usize) -> Receipt {
        let next = MessageSequence(self.word() as u16);
        let entry = |ahead: u16, draws: &mut Self| {
            let count = 1 + draws.below(most.min(1024));
            let mut held = vec![0; count.div_ceil(8)];
            for _ in 0..=draws.below(2 * count) {
                let index = draws.below(count);
                held[index / 8] |= 1 << (index % 8);
            }
            let message = MessageSequence(next.0.wrapping_add(ahead));
            ReceiptEntry { message, count: count as u16, held }
        };
        let ahead = self.set(5, |draws| draws.below(32) as u16);
        Receipt { next, partial: ahead.into_iter().map(|ahead| entry(ahead, self)).collect() }
    }

    pub fn versions(&mut self) -> VersionTable {
        let named = |draws: &mut Self| {
            let version = AssetVersion::from_bits(draws.word() | 1).expect("not zero");
            (AssetId::from_bits(draws.word() | 1), version)
        };
        (0..self.below(4)).map(|_| named(self)).collect()
    }

    pub fn overlay(&mut self) -> Overlay {
        let registry = registry();
        let schemas: Vec<_> = registry
            .iter()
            .map(|info| lactose_ecs::document_schema(info).expect("a schema"))
            .collect();
        let spawns = self.set(3, |draws| draws.word() >> 1 | 1);
        let record = |id: u64| Record::Spawn {
            id: NetId::from_bits(id).expect("not zero"),
            components: vec![ComponentData {
                component: Purse::KEY,
                bytes: self.word().to_le_bytes().to_vec(),
            }],
        };
        let records: Vec<_> = spawns.into_iter().map(record).collect();
        Overlay::new(self.word(), schemas, records).expect("a valid overlay")
    }

    pub fn relevance(&mut self, region: RegionId, stamp: Tick) -> RegionRelevance {
        let overlay = if self.flip() {
            OverlayPayload::Full(Arc::new(self.overlay()))
        } else {
            OverlayPayload::Cooked
        };
        let resources = self.set(3, |draws| ComponentKey(draws.word()));
        let resource = |component| {
            let len = self.below(20);
            ComponentData { component, bytes: self.bytes(len) }
        };
        let resources = resources.into_iter().map(resource).collect();
        RegionRelevance {
            region,
            stamp,
            mode: self.mode(),
            overlay,
            resources,
            seed: self.word(),
            baseline_hash: self.word(),
            transient_resources: self.set(3, |draws| ComponentKey(draws.word())),
            assets: self.flip().then(|| self.versions()),
        }
    }

    pub fn mode(&mut self) -> RegionMode {
        if self.flip() { RegionMode::Simulated } else { RegionMode::Frozen }
    }

    pub fn full(&mut self, spawns: usize) -> FullFrame {
        let tick = self.tick();
        let regions = self.set(3, Self::region);
        FullFrame {
            tick,
            epoch: self.word() as u8,
            time_scale: TimeScale { thousandths: self.word() as u32 },
            applied_input: self.tick(),
            regions: regions
                .into_iter()
                .map(|region| Arc::new(self.relevance(region, tick)))
                .collect(),
            spawns: self.spawns(spawns),
            statements: self.statements(spawns),
        }
    }

    pub fn failure(&mut self) -> AssetFailureEvent {
        let kinds = [ErrorKind::NotFound, ErrorKind::InvalidData, ErrorKind::Io];
        let failure = AssetFailure {
            id: AssetId::from_bits(self.word()),
            version: self.flip().then(|| AssetVersion::from_bits(self.word() | 1)).flatten(),
            kind: kinds[self.below(3)],
        };
        AssetFailureEvent { tick: self.tick(), failure }
    }

    /// The message of the `which`th kind of [`SERVER_MESSAGES`](Self::SERVER_MESSAGES).
    pub fn server_message(&mut self, which: usize) -> ServerMessage {
        let (stamp, region) = (self.tick(), self.region());
        let change = match which {
            0 => {
                let (player, tick) = (PlayerId(self.word() as u32), self.tick());
                return ServerMessage::Accepted(JoinAccepted { player, tick, entity: self.key() });
            }
            1 => return ServerMessage::Full(self.full(4)),
            2 => return ServerMessage::Failure(self.failure()),
            3 => {
                let scale = TimeScale { thousandths: self.word() as u32 };
                return ServerMessage::TimeScale { from: stamp, scale };
            }
            4 => RegionChange::Relevant(self.relevance(region, stamp)),
            5 => RegionChange::Irrelevant,
            6 => RegionChange::Assets(self.versions()),
            _ => RegionChange::Mode(self.mode()),
        };
        ServerMessage::Region { stamp, region, change }
    }

    pub const SERVER_MESSAGES: usize = 8;

    pub fn client_message(&mut self, which: usize) -> ClientMessage {
        let (region, tick) = (self.region(), self.tick());
        let reason = match which {
            0 => return ClientMessage::Ready(ClientReady { region, tick }),
            1 => ResyncReason::AssetFailure(self.failure()),
            2 => ResyncReason::BehindCatchUp,
            _ => ResyncReason::Divergence { region },
        };
        ClientMessage::Resync(ResyncRequest { tick, reason })
    }

    pub const CLIENT_MESSAGES: usize = 4;
}
