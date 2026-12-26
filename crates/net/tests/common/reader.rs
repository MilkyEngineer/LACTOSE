//! A second reader of every datagram and message above the transport, written from the text
//! of `lactose_net_host::wire` alone and sharing nothing with the crate's own parsers but
//! the types it answers with. An encoder and a parser that agree with each other prove one
//! encoding and not the text's: the two may leave out one check, or swap one pair of
//! fields. This reader is what they are both held to, so it is never mended by reading
//! `crates/net/src/wire`: its numbers are the text's, typed again, and its schema is the
//! layout of this module's own components. It answers `None` for whatever the text calls a
//! parse error. An overlay's bytes are `lactose-bundle`'s format and are read by it.

use std::collections::BTreeSet;
use std::sync::Arc;

use lactose_asset_api::{AssetFailure, AssetId, AssetVersion, VersionTable};
use lactose_bundle::{ComponentData, Overlay};
use lactose_core::{ComponentKey, ErrorKind, NetId, PlayerId, PredictionKey, StableKey, Tick};
use lactose_ecs::{RegionId, RegionMode};
use lactose_input::{Actions, Axis2, Pitch, PlayerInput, Yaw};
use lactose_math::Scalar;
use lactose_net::wire::{
    ClientMessage, Fragment, FromClient, FromServer, FullFrame, InputDatagram, Receipt,
    ReceiptEntry, ServerMessage, StateDatagram, WireComponent, WireRow, WireSpawn, WireValue,
};
use lactose_net_api::{OverlayPayload, RegionChange, RegionRelevance, Tombstone, TombstoneCause};
use lactose_net_host::message::{
    ClientReady, EndReason, JoinAccepted, MessageSequence, ResyncReason, ResyncRequest,
};
use lactose_net_host::packet::{AckField, EntityHandle, PacketSequence, TickHeader};
use lactose_net_host::{QuantisedPosition, QuantisedRotation};
use lactose_reflect::Reflect;
use lactose_sim::{AssetFailureEvent, TimeScale};

use super::{Awake, Body, Clip, Grounded, Marked, Stunned};

/// A datagram a server sent.
pub fn from_server(bytes: &[u8]) -> Option<FromServer<'_>> {
    ok(bytes.len() <= 1200)?;
    let mut left = Left(bytes);
    let parsed = match left.u8()? {
        0x10 => FromServer::State(state(&mut left)?),
        0x12 => FromServer::Fragment(fragment(&mut left, 1024)?),
        0x13 => FromServer::Receipt(receipt(&mut left, 1)?),
        0x14 => FromServer::End(end(&mut left)?),
        _ => return None,
    };
    ok(left.0.is_empty())?;
    Some(parsed)
}

/// A datagram a client sent.
pub fn from_client(bytes: &[u8]) -> Option<FromClient<'_>> {
    ok(bytes.len() <= 1200)?;
    let mut left = Left(bytes);
    let parsed = match left.u8()? {
        0x11 => {
            let (header, count) = (header(&mut left)?, left.u8()?);
            ok((1..=8).contains(&count))?;
            let samples = many(&mut left, count.into(), sample)?;
            FromClient::Input(InputDatagram { header, samples })
        }
        0x12 => FromClient::Fragment(fragment(&mut left, 1)?),
        0x13 => FromClient::Receipt(receipt(&mut left, 1024)?),
        0x14 => FromClient::End(end(&mut left)?),
        _ => return None,
    };
    ok(left.0.is_empty())?;
    Some(parsed)
}

/// A message a server sent, expanded.
pub fn server_message(bytes: &[u8]) -> Option<ServerMessage> {
    let mut left = Left(bytes);
    let message = match left.u8()? {
        0x01 => ServerMessage::Accepted(JoinAccepted {
            player: PlayerId(left.u32()?),
            tick: left.tick()?,
            entity: key(&mut left)?,
        }),
        0x02 => ServerMessage::Full(full(&mut left)?),
        0x03 => {
            let (stamp, region) = (left.tick()?, RegionId(left.u64()?));
            let change = match left.u8()? {
                1 => RegionChange::Relevant(relevance(&mut left, stamp, region)?),
                2 => RegionChange::Irrelevant,
                3 => RegionChange::Assets(table(&mut left)?),
                4 => RegionChange::Mode(mode(&mut left)?),
                _ => return None,
            };
            ServerMessage::Region { stamp, region, change }
        }
        0x04 => ServerMessage::Failure(failure(&mut left)?),
        0x05 => ServerMessage::TimeScale {
            from: left.tick()?,
            scale: TimeScale { thousandths: left.u32()? },
        },
        _ => return None,
    };
    ok(left.0.is_empty())?;
    Some(message)
}

/// A message a client sent.
pub fn client_message(bytes: &[u8]) -> Option<ClientMessage> {
    let mut left = Left(bytes);
    let message = match left.u8()? {
        0x21 => {
            let (region, tick) = (RegionId(left.u64()?), left.tick()?);
            ClientMessage::Ready(ClientReady { region, tick })
        }
        0x22 => {
            let tick = left.tick()?;
            let reason = match left.u8()? {
                1 => ResyncReason::AssetFailure(failure(&mut left)?),
                2 => ResyncReason::BehindCatchUp,
                3 => ResyncReason::Divergence { region: RegionId(left.u64()?) },
                _ => return None,
            };
            ClientMessage::Resync(ResyncRequest { tick, reason })
        }
        _ => return None,
    };
    ok(left.0.is_empty())?;
    Some(message)
}

// ---- What they are made of ----

/// What is left of the bytes.
struct Left<'a>(&'a [u8]);

impl<'a> Left<'a> {
    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        ok(len <= self.0.len())?;
        let (taken, left) = self.0.split_at(len);
        self.0 = left;
        Some(taken)
    }

    /// A number of `len` bytes, the least significant first.
    fn number(&mut self, len: usize) -> Option<u64> {
        Some(self.take(len)?.iter().rev().fold(0, |word, &byte| word << 8 | u64::from(byte)))
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.number(1)? as u8)
    }

    fn u16(&mut self) -> Option<u16> {
        Some(self.number(2)? as u16)
    }

    fn u32(&mut self) -> Option<u32> {
        Some(self.number(4)? as u32)
    }

    fn u64(&mut self) -> Option<u64> {
        self.number(8)
    }

    fn tick(&mut self) -> Option<Tick> {
        self.u32().map(Tick)
    }
}

fn ok(holds: bool) -> Option<()> {
    holds.then_some(())
}

fn many<T>(
    left: &mut Left<'_>,
    count: usize,
    mut one: impl FnMut(&mut Left<'_>) -> Option<T>,
) -> Option<Vec<T>> {
    (0..count).map(|_| one(left)).collect()
}

/// Strictly, so none is there twice.
fn ascends<T: Ord>(items: impl IntoIterator<Item = T>) -> Option<()> {
    let items: Vec<T> = items.into_iter().collect();
    ok(items.windows(2).all(|pair| pair[0] < pair[1]))
}

fn header(left: &mut Left<'_>) -> Option<TickHeader> {
    let (sequence, tick) = (PacketSequence(left.u16()?), left.tick()?);
    let ack = match left.u8()? {
        0 => None,
        1 => Some(AckField { latest: PacketSequence(left.u16()?), bits: left.u32()? }),
        _ => return None,
    };
    Some(TickHeader { sequence, tick, ack })
}

fn handle(left: &mut Left<'_>) -> Option<EntityHandle> {
    let handle = EntityHandle { index: left.u16()?, generation: left.u16()? };
    ok(handle.generation != 0)?;
    Some(handle)
}

fn prediction(left: &mut Left<'_>) -> Option<PredictionKey> {
    let (player, input_tick) = (PlayerId(left.u32()?), left.tick()?);
    Some(PredictionKey { player, input_tick, ordinal: left.u32()? })
}

fn key(left: &mut Left<'_>) -> Option<StableKey> {
    match left.u8()? {
        0 => NetId::from_bits(left.u64()?).map(StableKey::Net),
        1 => prediction(left).map(StableKey::Predicted),
        _ => None,
    }
}

/// A key as the numbers it ascends by.
fn numbers(key: &StableKey) -> (u8, u64, u32, u32) {
    match key {
        StableKey::Net(id) => (0, id.to_bits(), 0, 0),
        StableKey::Predicted(key) => (1, key.player.0.into(), key.input_tick.0, key.ordinal),
        StableKey::Placeholder(_) => unreachable!("no byte form"),
    }
}

// ---- The state datagram ----

const SCALAR: usize = size_of::<Scalar>();
/// `Body` before its transform: `kind`, `alert` and three bytes of padding.
const HEAD: usize = 4 + 1 + 3;
/// And after the rotation: `grip` and four bytes of padding.
const TAIL: usize = 4 + 4;
/// The translation, the speed and the rotation lie between.
const BODY: usize = HEAD + 3 * SCALAR + SCALAR + 4 * SCALAR + TAIL;
const REPLICATED: [ComponentKey; 4] = [Body::KEY, Clip::KEY, Awake::KEY, Marked::KEY];
const STATED: [ComponentKey; 2] = [Grounded::KEY, Stunned::KEY];

/// Whether the bytes of a `Body`, with its transform or without, are a value of it: a
/// bool is 0 or 1 and padding is zero.
fn is_body(bytes: &[u8]) -> bool {
    bytes[4] <= 1 && bytes[5..HEAD] == [0; 3] && bytes[bytes.len() - 4..] == [0; 4]
}

fn component(left: &mut Left<'_>) -> Option<WireComponent> {
    let (component, form) = (ComponentKey(left.u64()?), left.u8()?);
    let value = match form {
        0 => {
            let len = [BODY, 8, 1, 0][REPLICATED.iter().position(|&key| key == component)?];
            let bytes = left.take(len)?;
            ok(component != Body::KEY || is_body(bytes))?;
            ok(component != Awake::KEY || bytes[0] <= 1)?;
            WireValue::Exact(bytes.to_vec())
        }
        1 => {
            ok(component == Body::KEY)?;
            let position = QuantisedPosition {
                x: left.u32()? as i32,
                y: left.u32()? as i32,
                z: left.u32()? as i32,
            };
            let rotation = QuantisedRotation {
                x: left.u16()? as i16,
                y: left.u16()? as i16,
                z: left.u16()? as i16,
                w: left.u16()? as i16,
            };
            let rest = left.take(HEAD + SCALAR + TAIL)?;
            ok(is_body(rest))?;
            WireValue::Quantised { position, rotation, rest: rest.to_vec() }
        }
        _ => return None,
    };
    Some(WireComponent { component, value })
}

fn spawns(left: &mut Left<'_>, count: usize) -> Option<Vec<WireSpawn>> {
    let spawns = many(left, count, |left| {
        let (handle, net) = (handle(left)?, NetId::from_bits(left.u64()?)?);
        let (region, flags) = (RegionId(left.u64()?), left.u8()?);
        ok(flags < 4)?;
        let claimed = flags & 1 != 0;
        let origin = if flags & 2 != 0 { Some(prediction(left)?) } else { None };
        let count = left.u8()?.into();
        let components = many(left, count, component)?;
        ascends(components.iter().map(|component| component.component.0))?;
        for component in &components {
            // The transform alone has two forms.
            let exact = matches!(component.value, WireValue::Exact(_));
            ok(component.component != Body::KEY || exact == claimed)?;
        }
        Some(WireSpawn { handle, net, origin, region, claimed, components })
    })?;
    ascends(spawns.iter().map(|spawn| spawn.handle.index))?;
    let nets: BTreeSet<_> = spawns.iter().map(|spawn| spawn.net).collect();
    ok(nets.len() == spawns.len())?;
    let origins: Vec<_> = spawns.iter().filter_map(|spawn| spawn.origin).collect();
    ok(origins.iter().collect::<BTreeSet<_>>().len() == origins.len())?;
    Some(spawns)
}

fn tombstone(left: &mut Left<'_>) -> Option<Tombstone> {
    let (region, tick) = (RegionId(left.u64()?), left.tick()?);
    let cause = match left.u8()? {
        1 => TombstoneCause::Destroyed,
        2 => TombstoneCause::Left,
        _ => return None,
    };
    Some(Tombstone { region, tick, cause })
}

type Statements = Vec<(EntityHandle, Vec<ComponentKey>)>;

fn statements(left: &mut Left<'_>, count: usize) -> Option<Statements> {
    let statements = many(left, count, |left| {
        let (handle, count) = (handle(left)?, left.u8()?.into());
        let keys = many(left, count, |left| left.u64().map(ComponentKey))?;
        ascends(keys.iter().map(|key| key.0))?;
        ok(keys.iter().all(|key| STATED.contains(key)))?;
        Some((handle, keys))
    })?;
    ascends(statements.iter().map(|(handle, _)| handle.index))?;
    Some(statements)
}

fn state(left: &mut Left<'_>) -> Option<StateDatagram> {
    let header = header(left)?;
    let (epoch, applied_input) = (left.u8()?, left.tick()?);
    let (margin, held, bits) = (left.u8()? as i8, left.u8()?, left.u32()?);
    let named = (0..32).rev().filter(|back| bits >> back & 1 == 1);
    let mut state = StateDatagram {
        header,
        epoch,
        applied_input,
        margin,
        held,
        substituted: named.map(|back| Tick(header.tick.0.wrapping_sub(back))).collect(),
        spawns: Vec::new(),
        moves: Vec::new(),
        removals: Vec::new(),
        rows: Vec::new(),
        tombstones: Vec::new(),
        key_tombstones: Vec::new(),
        statements: Vec::new(),
    };
    let mut before = 0;
    while !left.0.is_empty() {
        let (tag, count) = (left.u8()?, usize::from(left.u16()?));
        ok(tag > before && count > 0)?;
        before = tag;
        match tag {
            1 => state.spawns = spawns(left, count)?,
            2 => {
                state.moves =
                    many(left, count, |left| Some((handle(left)?, RegionId(left.u64()?))))?;
                ascends(state.moves.iter().map(|(handle, _)| handle.index))?;
            }
            3 => {
                state.removals =
                    many(left, count, |left| Some((handle(left)?, ComponentKey(left.u64()?))))?;
                ascends(state.removals.iter().map(|(handle, key)| (handle.index, key.0)))?;
                ok(state.removals.iter().all(|(_, key)| REPLICATED.contains(key)))?;
            }
            4 => {
                state.rows = many(left, count, |left| {
                    let (handle, component) = (handle(left)?, component(left)?);
                    Some(WireRow { handle, component, tick: left.tick()? })
                })?;
                let named = |row: &WireRow| (row.handle.index, row.component.component.0);
                ascends(state.rows.iter().map(named))?;
            }
            5 => {
                state.tombstones =
                    many(left, count, |left| Some((handle(left)?, tombstone(left)?)))?;
                ascends(state.tombstones.iter().map(|(handle, _)| handle.index))?;
            }
            6 => {
                state.key_tombstones =
                    many(left, count, |left| Some((key(left)?, tombstone(left)?)))?;
                ascends(state.key_tombstones.iter().map(|(key, _)| numbers(key)))?;
            }
            7 => state.statements = statements(left, count)?,
            _ => return None,
        }
    }
    Some(state)
}

// ---- Input, and the channel's datagrams ----

fn sample(left: &mut Left<'_>) -> Option<PlayerInput> {
    let (x, y) = (left.u16()? as i16, left.u16()? as i16);
    let (yaw, pitch) = (left.u16()?, left.u16()? as i16);
    let (held, pressed, released) = (left.u32()?, left.u32()?, left.u32()?);
    ok((-16_384..=16_384).contains(&pitch) && x != i16::MIN && y != i16::MIN)?;
    let square = |axis: i16| i64::from(axis).pow(2);
    ok(square(x) + square(y) <= 32_767 * 32_767 + 2 * 32_767)?;
    ok(pressed & !held == 0 && released & held == 0)?;
    Some(PlayerInput {
        movement: Axis2 { x, y },
        yaw: Yaw(yaw),
        pitch: Pitch(pitch),
        held: Actions(held),
        pressed: Actions(pressed),
        released: Actions(released),
    })
}

fn fragment<'a>(left: &mut Left<'a>, most: u16) -> Option<Fragment<'a>> {
    let (message, index, count) = (MessageSequence(left.u16()?), left.u16()?, left.u16()?);
    ok((1..=most).contains(&count) && index < count)?;
    let piece = left.take(left.0.len())?;
    ok((1..=1193).contains(&piece.len()) && (index + 1 == count || piece.len() == 1193))?;
    Some(Fragment { message, index, count, piece })
}

fn receipt(left: &mut Left<'_>, most: u16) -> Option<Receipt> {
    let (next, count) = (MessageSequence(left.u16()?), left.u8()?.into());
    let partial = many(left, count, |left| {
        let (message, count) = (MessageSequence(left.u16()?), left.u16()?);
        ok((1..=most).contains(&count))?;
        let held = left.take(usize::from(count).div_ceil(8))?;
        let mut set = (0..held.len() * 8).filter(|bit| held[bit / 8] >> (bit % 8) & 1 == 1);
        ok(set.next_back()? < usize::from(count))?;
        Some(ReceiptEntry { message, count, held: held.to_vec() })
    })?;
    let past = |entry: &ReceiptEntry| entry.message.0.wrapping_sub(next.0);
    ascends(partial.iter().map(past))?;
    ok(partial.iter().all(|entry| past(entry) < 32))?;
    let fragments: usize = partial.iter().map(|entry| usize::from(entry.count)).sum();
    ok(fragments * 1193 <= 2 * 1024 * 1024)?;
    Some(Receipt { next, partial })
}

fn end(left: &mut Left<'_>) -> Option<EndReason> {
    Some(match left.u8()? {
        1 => EndReason::Left,
        2 => EndReason::SeatTaken,
        3 => EndReason::JoinEnded,
        4 => EndReason::Protocol,
        _ => return None,
    })
}

// ---- The messages ----

fn full(left: &mut Left<'_>) -> Option<FullFrame> {
    let (tick, epoch) = (left.tick()?, left.u8()?);
    let time_scale = TimeScale { thousandths: left.u32()? };
    let applied_input = left.tick()?;
    let count = left.u16()?.into();
    let regions = many(left, count, |left| {
        let region = RegionId(left.u64()?);
        relevance(left, tick, region).map(Arc::new)
    })?;
    ascends(regions.iter().map(|relevance| relevance.region.0))?;
    let count = left.u16()?.into();
    let spawns = spawns(left, count)?;
    ok(count <= 4096)?;
    let count = left.u16()?.into();
    let statements = statements(left, count)?;
    Some(FullFrame { tick, epoch, time_scale, applied_input, regions, spawns, statements })
}

fn relevance(left: &mut Left<'_>, stamp: Tick, region: RegionId) -> Option<RegionRelevance> {
    let (seed, baseline_hash, mode) = (left.u64()?, left.u64()?, mode(left)?);
    let overlay = match left.u8()? {
        0 => OverlayPayload::Cooked,
        1 => {
            let len = left.u32()? as usize;
            OverlayPayload::Full(Arc::new(Overlay::decode(left.take(len)?).ok()?))
        }
        _ => return None,
    };
    let count = left.u16()?.into();
    let resources = many(left, count, |left| {
        let (component, len) = (ComponentKey(left.u64()?), left.u16()?.into());
        Some(ComponentData { component, bytes: left.take(len)?.to_vec() })
    })?;
    ascends(resources.iter().map(|resource| resource.component.0))?;
    let count = left.u16()?.into();
    let transient_resources = many(left, count, |left| left.u64().map(ComponentKey))?;
    ascends(transient_resources.iter().map(|key| key.0))?;
    let assets = match left.u8()? {
        0 => None,
        1 => Some(table(left)?),
        _ => return None,
    };
    Some(RegionRelevance {
        region,
        stamp,
        mode,
        seed,
        baseline_hash,
        overlay,
        resources,
        transient_resources,
        assets,
    })
}

fn mode(left: &mut Left<'_>) -> Option<RegionMode> {
    match left.u8()? {
        0 => Some(RegionMode::Simulated),
        1 => Some(RegionMode::Frozen),
        _ => None,
    }
}

fn table(left: &mut Left<'_>) -> Option<VersionTable> {
    let count = left.u32()? as usize;
    let rows = many(left, count, |left| {
        let (id, version) = (left.u64()?, left.u64()?);
        ok(id != 0)?;
        Some((id, AssetVersion::from_bits(version)?))
    })?;
    ascends(rows.iter().map(|&(id, _)| id))?;
    Some(rows.into_iter().map(|(id, version)| (AssetId::from_bits(id), version)).collect())
}

fn failure(left: &mut Left<'_>) -> Option<AssetFailureEvent> {
    let (tick, id, version) = (left.tick()?, left.u64()?, left.u64()?);
    let failure = AssetFailure {
        id: AssetId::from_bits(id),
        version: AssetVersion::from_bits(version),
        kind: ErrorKind::from_u8(left.u8()?)?,
    };
    Some(AssetFailureEvent { tick, failure })
}
