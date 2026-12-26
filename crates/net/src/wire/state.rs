//! The state datagram and the entries a full frame shares with it: each list's order and
//! each component's value, checked by one function on both sides, so that an encoder
//! refuses what its parser would.

use core::cmp::Reverse;
use core::ops::Range;

use lactose_core::{ComponentKey, Error, Result, Tick};
use lactose_ecs::RegionId;
use lactose_math::{Canonical, Quat, Vec3};
use lactose_net_api::{Tombstone, TombstoneCause};
use lactose_net_host::packet::EntityHandle;
use lactose_net_host::transport::MAX_DATAGRAM_BYTES;
use lactose_net_host::wire::{DATAGRAM_STATE, SUBSTITUTED_WINDOW_TICKS};
use lactose_net_host::{QuantisedPosition, QuantisedRotation};

use super::bytes::{Length, Reader, Sink, append, ascending, invalid};
use super::datagrams::{read_header, write_header};
use super::{
    StateDatagram, TransformForm, WireComponent, WireRow, WireSchema, WireSpawn, WireValue,
};

const SPAWNS: u8 = 1;
const MOVES: u8 = 2;
const REMOVALS: u8 = 3;
const ROWS: u8 = 4;
const TOMBSTONES: u8 = 5;
const KEY_TOMBSTONES: u8 = 6;
const STATEMENTS: u8 = 7;

/// The least bytes of an entry of each section, and of a component.
const LEAST_SPAWN: usize = 22;
const LEAST_MOVE: usize = 12;
const LEAST_REMOVAL: usize = 12;
const LEAST_ROW: usize = 17;
const LEAST_TOMBSTONE: usize = 17;
const LEAST_KEY_TOMBSTONE: usize = 22;
const LEAST_STATEMENT: usize = 5;
const LEAST_COMPONENT: usize = 9;
/// A `QuantisedPosition` and a `QuantisedRotation`.
const QUANTISED_TRANSFORM_BYTES: usize = 3 * 4 + 4 * 2;
const COMPONENT_KEY_BYTES: usize = 8;

const FORM_EXACT: u8 = 0;
const FORM_QUANTISED: u8 = 1;

const CLAIMED: u8 = 1 << 0;
const HAS_ORIGIN: u8 = 1 << 1;

const DESTROYED: u8 = 1;
const LEFT: u8 = 2;

pub(super) type Statement = (EntityHandle, Vec<ComponentKey>);

impl WireSchema {
    pub(super) fn append_state(&self, datagram: &StateDatagram, out: &mut Vec<u8>) -> Result<()> {
        append(out, |out| {
            let start = out.len();
            self.write_state(datagram, out)?;
            fits(out.len() - start)
        })
    }

    pub(super) fn measure_state(&self, datagram: &StateDatagram) -> Result<usize> {
        let mut length = Length::default();
        self.write_state(datagram, &mut length)?;
        fits(length.0)?;
        Ok(length.0)
    }

    fn write_state<S: Sink>(&self, state: &StateDatagram, out: &mut S) -> Result<()> {
        self.check_state(state)?;
        out.u8(DATAGRAM_STATE);
        write_header(state.header, out);
        out.u8(state.epoch);
        out.u32(state.applied_input.0);
        out.bytes(&state.margin.to_le_bytes());
        out.u8(state.held);
        out.u32(substituted_bits(state.header.tick, &state.substituted)?);
        write_section(out, SPAWNS, &state.spawns, |out, spawn| self.write_spawn(spawn, out))?;
        write_section(out, MOVES, &state.moves, |out, &(handle, region)| {
            out.handle(handle);
            out.u64(region.0);
            Ok(())
        })?;
        write_section(out, REMOVALS, &state.removals, |out, &(handle, component)| {
            out.handle(handle);
            out.u64(component.0);
            Ok(())
        })?;
        write_section(out, ROWS, &state.rows, |out, row| {
            out.handle(row.handle);
            self.write_component(&row.component, out)?;
            out.u32(row.tick.0);
            Ok(())
        })?;
        write_section(out, TOMBSTONES, &state.tombstones, |out, &(handle, tombstone)| {
            out.handle(handle);
            write_tombstone(tombstone, out);
            Ok(())
        })?;
        write_section(out, KEY_TOMBSTONES, &state.key_tombstones, |out, &(key, tombstone)| {
            out.key(key)?;
            write_tombstone(tombstone, out);
            Ok(())
        })?;
        write_section(out, STATEMENTS, &state.statements, write_statement)
    }

    /// Reads a state datagram whose kind has been read.
    pub(super) fn read_state(&self, mut bytes: Reader<'_>) -> Result<StateDatagram> {
        let header = read_header(&mut bytes)?;
        let mut state = StateDatagram {
            header,
            epoch: bytes.u8()?,
            applied_input: bytes.tick()?,
            margin: bytes.i8()?,
            held: bytes.u8()?,
            substituted: substituted_ticks(header.tick, bytes.u32()?),
            spawns: Vec::new(),
            moves: Vec::new(),
            removals: Vec::new(),
            rows: Vec::new(),
            tombstones: Vec::new(),
            key_tombstones: Vec::new(),
            statements: Vec::new(),
        };
        let mut last = 0;
        while !bytes.is_empty() {
            let tag = bytes.u8()?;
            if tag <= last {
                return Err(invalid("a section is out of order or given twice"));
            }
            last = tag;
            let count = usize::from(bytes.u16()?);
            if count == 0 {
                return Err(invalid("a section with no entry is left out"));
            }
            match tag {
                SPAWNS => state.spawns = self.read_spawns(count, &mut bytes)?,
                MOVES => {
                    state.moves = bytes
                        .list(count, LEAST_MOVE, |bytes| Ok((bytes.handle()?, bytes.region()?)))?;
                }
                REMOVALS => {
                    state.removals = bytes.list(count, LEAST_REMOVAL, |bytes| {
                        Ok((bytes.handle()?, bytes.component()?))
                    })?;
                }
                ROWS => {
                    state.rows = bytes.list(count, LEAST_ROW, |bytes| {
                        Ok(WireRow {
                            handle: bytes.handle()?,
                            component: self.read_component(bytes)?,
                            tick: bytes.tick()?,
                        })
                    })?;
                }
                TOMBSTONES => {
                    state.tombstones = bytes.list(count, LEAST_TOMBSTONE, |bytes| {
                        Ok((bytes.handle()?, read_tombstone(bytes)?))
                    })?;
                }
                KEY_TOMBSTONES => {
                    state.key_tombstones = bytes.list(count, LEAST_KEY_TOMBSTONE, |bytes| {
                        Ok((bytes.key()?, read_tombstone(bytes)?))
                    })?;
                }
                STATEMENTS => state.statements = read_statements(count, &mut bytes)?,
                _ => return Err(invalid("a section's tag is not listed")),
            }
        }
        self.check_state(&state)?;
        Ok(state)
    }

    /// Everything the text says of a state datagram that its shape does not.
    fn check_state(&self, state: &StateDatagram) -> Result<()> {
        self.check_spawns(&state.spawns)?;
        check_handles(state.moves.iter().map(|&(handle, _)| handle))?;
        check_pairs(&state.removals, |&(handle, component)| (handle, component))?;
        for &(_, component) in &state.removals {
            self.replicated(component)?;
        }
        check_pairs(&state.rows, |row| (row.handle, row.component.component))?;
        for row in &state.rows {
            self.check_component(&row.component)?;
        }
        check_handles(state.tombstones.iter().map(|&(handle, _)| handle))?;
        ascending(
            state.key_tombstones.iter().map(|&(key, _)| key),
            "the tombstones by key are out of order",
        )?;
        self.check_statements(&state.statements)
    }

    pub(super) fn write_spawn<S: Sink>(&self, spawn: &WireSpawn, out: &mut S) -> Result<()> {
        out.handle(spawn.handle);
        out.u64(spawn.net.to_bits());
        out.u64(spawn.region.0);
        let claimed = if spawn.claimed { CLAIMED } else { 0 };
        let origin = if spawn.origin.is_some() { HAS_ORIGIN } else { 0 };
        out.u8(claimed | origin);
        if let Some(origin) = spawn.origin {
            out.prediction_key(origin);
        }
        out.count_u8(spawn.components.len())?;
        for component in &spawn.components {
            self.write_component(component, out)?;
        }
        Ok(())
    }

    pub(super) fn read_spawns(
        &self,
        count: usize,
        bytes: &mut Reader<'_>,
    ) -> Result<Vec<WireSpawn>> {
        bytes.list(count, LEAST_SPAWN, |bytes| {
            let (handle, net, region) = (bytes.handle()?, bytes.net_id()?, bytes.region()?);
            let flags = bytes.u8()?;
            if flags & !(CLAIMED | HAS_ORIGIN) != 0 {
                return Err(invalid("a reserved bit of a spawn's flags is set"));
            }
            let origin = if flags & HAS_ORIGIN != 0 { Some(bytes.prediction_key()?) } else { None };
            let components = usize::from(bytes.u8()?);
            Ok(WireSpawn {
                handle,
                net,
                origin,
                region,
                claimed: flags & CLAIMED != 0,
                components: bytes
                    .list(components, LEAST_COMPONENT, |bytes| self.read_component(bytes))?,
            })
        })
    }

    pub(super) fn check_spawns(&self, spawns: &[WireSpawn]) -> Result<()> {
        check_handles(spawns.iter().map(|spawn| spawn.handle))?;
        check_distinct(spawns.iter().map(|spawn| spawn.net), "two spawns share a network ID")?;
        check_distinct(
            spawns.iter().filter_map(|spawn| spawn.origin),
            "two spawns share an origin",
        )?;
        let transform = self.form.transform.as_ref().map(|form| form.component);
        for spawn in spawns {
            ascending(
                spawn.components.iter().map(|component| component.component),
                "a spawn's components are out of order",
            )?;
            for component in &spawn.components {
                self.check_component(component)?;
                let quantised = matches!(component.value, WireValue::Quantised { .. });
                if transform == Some(component.component) && quantised == spawn.claimed {
                    return Err(invalid("a spawn's transform is not in the form its claim says"));
                }
            }
        }
        Ok(())
    }

    fn write_component<S: Sink>(&self, component: &WireComponent, out: &mut S) -> Result<()> {
        out.u64(component.component.0);
        match &component.value {
            WireValue::Exact(bytes) => {
                out.u8(FORM_EXACT);
                out.bytes(bytes);
            }
            WireValue::Quantised { position, rotation, rest } => {
                out.u8(FORM_QUANTISED);
                for axis in [position.x, position.y, position.z] {
                    out.bytes(&axis.to_le_bytes());
                }
                for part in [rotation.x, rotation.y, rotation.z, rotation.w] {
                    out.bytes(&part.to_le_bytes());
                }
                out.bytes(rest);
            }
        }
        Ok(())
    }

    fn read_component(&self, bytes: &mut Reader<'_>) -> Result<WireComponent> {
        let component = bytes.component()?;
        let size = self.replicated(component)?.layout().size();
        let value = match bytes.u8()? {
            FORM_EXACT => WireValue::Exact(bytes.take(size)?.to_vec()),
            FORM_QUANTISED => {
                let (translation, rotation) = self.quantised(component)?;
                WireValue::Quantised {
                    position: QuantisedPosition {
                        x: bytes.i32()?,
                        y: bytes.i32()?,
                        z: bytes.i32()?,
                    },
                    rotation: QuantisedRotation {
                        x: bytes.i16()?,
                        y: bytes.i16()?,
                        z: bytes.i16()?,
                        w: bytes.i16()?,
                    },
                    rest: bytes.take(size - translation.len() - rotation.len())?.to_vec(),
                }
            }
            _ => return Err(invalid("a component's form is not listed")),
        };
        Ok(WireComponent { component, value })
    }

    /// The component is replicated and its bytes are one value of its type. A quantised
    /// transform's are judged with zeroes where the transform lies, which hold numbers
    /// alone ([`WireSchema::new`]): any bits are a value of those.
    fn check_component(&self, component: &WireComponent) -> Result<()> {
        let info = self.replicated(component.component)?;
        let valid = match &component.value {
            WireValue::Exact(bytes) => info.validate(bytes),
            WireValue::Quantised { rest, .. } => {
                let (translation, rotation) = self.quantised(component.component)?;
                let size = info.layout().size();
                if rest.len() + translation.len() + rotation.len() != size {
                    return Err(not_a_value());
                }
                let mut image = Vec::with_capacity(size);
                let mut rest = rest.as_slice();
                while image.len() < size {
                    let at = image.len();
                    match [&translation, &rotation].into_iter().find(|part| part.start == at) {
                        Some(part) => image.resize(part.end, 0),
                        None => {
                            let end = [translation.start, rotation.start]
                                .into_iter()
                                .filter(|&start| start > at)
                                .fold(size, usize::min);
                            let (taken, left) = rest.split_at(end - at);
                            image.extend_from_slice(taken);
                            rest = left;
                        }
                    }
                }
                info.validate(&image)
            }
        };
        valid.map_err(|_| not_a_value())
    }

    /// Where the translation and the rotation lie in the transform's component. Fails for
    /// any other component.
    fn quantised(&self, component: ComponentKey) -> Result<(Range<usize>, Range<usize>)> {
        let form = self
            .form
            .transform
            .filter(|form| form.component == component)
            .ok_or_else(|| invalid("a quantised value of a component with no transform"))?;
        let (translation, rotation) = (usize::from(form.translation), usize::from(form.rotation));
        Ok((translation..translation + size_of::<Vec3>(), rotation..rotation + size_of::<Quat>()))
    }

    /// The translation in `bytes`, one value of the component that `form`, this schema's
    /// transform, names.
    pub(crate) fn translation(&self, form: TransformForm, bytes: &[u8]) -> Vec3 {
        let at = usize::from(form.translation);
        read(&bytes[at..at + size_of::<Vec3>()])
    }

    /// The component as the wire carries it, from `bytes`, one value of it as a gather gives
    /// them: exact with no `region`, and for an entity that resides in `region` and that the
    /// receiving player has not claimed, in the form that is that component's.
    pub(crate) fn component(
        &self,
        component: ComponentKey,
        bytes: &[u8],
        region: Option<RegionId>,
    ) -> WireComponent {
        let quantised = region.and_then(|region| Some((region, self.quantised(component).ok()?)));
        let value = match quantised {
            None => WireValue::Exact(bytes.to_vec()),
            Some((region, (translation, rotation))) => {
                let origin = self.form.origins.get(&region).copied().unwrap_or(Vec3::ZERO);
                let rest = bytes.iter().enumerate();
                let rest =
                    rest.filter(|(at, _)| !translation.contains(at) && !rotation.contains(at));
                WireValue::Quantised {
                    position: QuantisedPosition::quantise(
                        read::<Vec3>(&bytes[translation.clone()]) - origin,
                    ),
                    rotation: QuantisedRotation::quantise(read(&bytes[rotation.clone()])),
                    rest: rest.map(|(_, &byte)| byte).collect(),
                }
            }
        };
        WireComponent { component, value }
    }

    /// The bytes a component's entry takes, for a value of `size` bytes: what
    /// [`component`](Self::component) gives for `exact`, or for the other form.
    pub(crate) fn component_bytes(
        &self,
        component: ComponentKey,
        size: usize,
        exact: bool,
    ) -> usize {
        let transform = self.form.transform.is_some_and(|form| form.component == component);
        let saved = size_of::<Vec3>() + size_of::<Quat>() - QUANTISED_TRANSFORM_BYTES;
        LEAST_COMPONENT + if transform && !exact { size - saved } else { size }
    }

    pub(super) fn check_statements(&self, statements: &[Statement]) -> Result<()> {
        check_handles(statements.iter().map(|&(handle, _)| handle))?;
        for (_, components) in statements {
            ascending(components, "a statement's components are out of order")?;
            if !components.iter().all(|component| self.transient.contains(component)) {
                return Err(invalid("a statement of a component that is not a transient one"));
            }
        }
        Ok(())
    }
}

/// The value whose canonical bytes are `bytes`, as many as it has.
fn read<T: Canonical>(bytes: &[u8]) -> T {
    let bytes = T::Bytes::try_from(bytes).ok().expect("the form's places are the value's length");
    T::from_canonical_bytes(bytes)
}

fn not_a_value() -> Error {
    invalid("a component's bytes are no value of its type")
}

fn fits(len: usize) -> Result<()> {
    if len <= MAX_DATAGRAM_BYTES {
        Ok(())
    } else {
        Err(invalid("a state datagram is longer than a datagram"))
    }
}

fn check_handles(handles: impl Iterator<Item = EntityHandle> + Clone) -> Result<()> {
    if handles.clone().any(EntityHandle::is_none) {
        return Err(invalid("an entry names no entity"));
    }
    ascending(handles.map(|handle| handle.index), "a list's handles are out of order")
}

fn check_pairs<T>(entries: &[T], pair: fn(&T) -> (EntityHandle, ComponentKey)) -> Result<()> {
    let pairs = entries.iter().map(pair);
    if pairs.clone().any(|(handle, _)| handle.is_none()) {
        return Err(invalid("an entry names no entity"));
    }
    ascending(
        pairs.map(|(handle, component)| (handle.index, component)),
        "a list's handles and components are out of order",
    )
}

fn check_distinct<T: Ord>(items: impl Iterator<Item = T>, message: &'static str) -> Result<()> {
    let mut items: Vec<T> = items.collect();
    items.sort_unstable();
    ascending(items, message)
}

fn write_section<S: Sink, T>(
    out: &mut S,
    tag: u8,
    entries: &[T],
    mut write: impl FnMut(&mut S, &T) -> Result<()>,
) -> Result<()> {
    if entries.is_empty() {
        return Ok(());
    }
    out.u8(tag);
    out.count_u16(entries.len())?;
    entries.iter().try_for_each(|entry| write(out, entry))
}

pub(super) fn write_statement<S: Sink>(
    out: &mut S,
    (handle, components): &Statement,
) -> Result<()> {
    out.handle(*handle);
    out.count_u8(components.len())?;
    components.iter().for_each(|component| out.u64(component.0));
    Ok(())
}

pub(super) fn read_statements(count: usize, bytes: &mut Reader<'_>) -> Result<Vec<Statement>> {
    bytes.list(count, LEAST_STATEMENT, |bytes| {
        let handle = bytes.handle()?;
        let count = usize::from(bytes.u8()?);
        Ok((handle, bytes.list(count, COMPONENT_KEY_BYTES, Reader::component)?))
    })
}

fn write_tombstone<S: Sink>(tombstone: Tombstone, out: &mut S) {
    out.u64(tombstone.region.0);
    out.u32(tombstone.tick.0);
    out.u8(match tombstone.cause {
        TombstoneCause::Destroyed => DESTROYED,
        TombstoneCause::Left => LEFT,
    });
}

fn read_tombstone(bytes: &mut Reader<'_>) -> Result<Tombstone> {
    Ok(Tombstone {
        region: bytes.region()?,
        tick: bytes.tick()?,
        cause: match bytes.u8()? {
            DESTROYED => TombstoneCause::Destroyed,
            LEFT => TombstoneCause::Left,
            _ => return Err(invalid("a tombstone's cause is not listed")),
        },
    })
}

/// The substituted ticks as the bits a datagram of `tick` states them by. The other way
/// round refuses nothing: every value is one set.
fn substituted_bits(tick: Tick, substituted: &[Tick]) -> Result<u32> {
    let back = |named: &Tick| tick.0.wrapping_sub(named.0);
    if substituted.iter().any(|named| back(named) >= SUBSTITUTED_WINDOW_TICKS as u32) {
        return Err(invalid("a substituted tick is outside the datagram's window"));
    }
    ascending(
        substituted.iter().map(|named| Reverse(back(named))),
        "the substituted ticks are out of order",
    )?;
    Ok(substituted.iter().fold(0, |bits, named| bits | 1 << back(named)))
}

fn substituted_ticks(tick: Tick, bits: u32) -> Vec<Tick> {
    let mut substituted = Vec::with_capacity(bits.count_ones() as usize);
    let oldest_first = (0..SUBSTITUTED_WINDOW_TICKS as u32).rev();
    let named = oldest_first.filter(|back| bits >> back & 1 == 1);
    substituted.extend(named.map(|back| Tick(tick.0.wrapping_sub(back))));
    substituted
}
