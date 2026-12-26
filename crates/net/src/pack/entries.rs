//! What one entity is sent in a state datagram, how many bytes that takes, and the
//! datagram as it fills.
//!
//! The sizes are counted here and not asked of the encoder, which walks a whole datagram at
//! each call: they follow the table of `lactose_net_host::wire`, and a packer built with
//! assertions compares their sum with the length of every datagram it encodes.

use lactose_core::{ComponentKey, StableKey, Tick};
use lactose_net_api::Tombstone;
use lactose_net_host::packet::EntityHandle;
use lactose_net_host::wire::STATE_FIXED_BYTES_MAX;

use super::mirror::MirrorEntity;
use super::state::room;
use super::{PackerConfig, tick_after};
use crate::wire::{StateDatagram, WireRow, WireSchema, WireSpawn};

const SECTION_BYTES: usize = 1 + 2;
const HANDLE_BYTES: usize = 4;
const TICK_BYTES: usize = 4;
/// A `NetId`, a `RegionId` and a `ComponentKey`.
const ID_BYTES: usize = 8;
const ORIGIN_BYTES: usize = 12;
const TOMBSTONE_BYTES: usize = ID_BYTES + TICK_BYTES + 1;
/// What a header lacks before the packer has received an input datagram.
const ACK_BYTES: usize = 6;

/// The bytes of a datagram's entries, section by section, without the sections' heads.
#[derive(Clone, Copy, Default)]
struct Sizes {
    spawns: usize,
    moves: usize,
    removals: usize,
    rows: usize,
    tombstones: usize,
    key_tombstones: usize,
    statements: usize,
}

impl Sizes {
    /// What is sent of `entity` to a client that acknowledged it at `acked`, or of which
    /// nothing is acknowledged, and whose player has `claimed` it or not.
    ///
    /// Of an entity nothing is acknowledged of: a spawn; a move to where it resides, since
    /// the client may hold it elsewhere; and a removal of every component it no longer has.
    /// Of any other: what changed since, less what the configuration leaves out, and every
    /// row if it is claimed. A statement goes beside a claimed one.
    fn of(
        config: &PackerConfig,
        key: StableKey,
        entity: &MirrorEntity,
        claimed: bool,
        acked: Option<Tick>,
    ) -> Self {
        let schema = &config.schema;
        let value =
            |component, bytes: &[u8]| schema.component_bytes(component, bytes.len(), claimed);
        let removals = removed(entity, acked).count() * (HANDLE_BYTES + ID_BYTES);
        let transient = entity.transient.len() * ID_BYTES;
        let statements = if claimed { HANDLE_BYTES + 1 + transient } else { 0 };
        if acked.is_none() {
            let origin = if let StableKey::Predicted(_) = key { ORIGIN_BYTES } else { 0 };
            let components = every(entity).map(|(component, _, bytes)| value(component, bytes));
            Self {
                spawns: HANDLE_BYTES
                    + ID_BYTES
                    + ID_BYTES
                    + 1
                    + origin
                    + 1
                    + components.sum::<usize>(),
                moves: HANDLE_BYTES + ID_BYTES,
                removals,
                statements,
                ..Self::default()
            }
        } else {
            let rows = update(entity, acked.filter(|_| !claimed), config);
            let row = |(component, _, bytes)| HANDLE_BYTES + value(component, bytes) + TICK_BYTES;
            Self { rows: rows.map(row).sum(), removals, statements, ..Self::default() }
        }
    }

    fn plus(self, other: Self) -> Self {
        Self {
            spawns: self.spawns + other.spawns,
            moves: self.moves + other.moves,
            removals: self.removals + other.removals,
            rows: self.rows + other.rows,
            tombstones: self.tombstones + other.tombstones,
            key_tombstones: self.key_tombstones + other.key_tombstones,
            statements: self.statements + other.statements,
        }
    }

    /// What the entries take in a datagram: a section with none is not in it.
    fn total(self) -> usize {
        let Self { spawns, moves, removals, rows, tombstones, key_tombstones, statements } = self;
        [spawns, moves, removals, rows, tombstones, key_tombstones, statements]
            .into_iter()
            .filter(|&bytes| bytes > 0)
            .map(|bytes| SECTION_BYTES + bytes)
            .sum()
    }
}

/// The most bytes a datagram of nothing else needs for the entity as it is: for a client
/// whose player has claimed it, the larger of its spawn, whose head a row lacks, and a row
/// of every component, each with a handle and a tick, beside every removal.
pub(super) fn largest(config: &PackerConfig, key: StableKey, entity: &MirrorEntity) -> usize {
    let whole = Sizes::of(config, key, entity, true, None);
    // Of rows acknowledged at the entity's last change no removal is owed.
    let rows = Sizes::of(config, key, entity, true, Some(entity.changed));
    whole.total().max(Sizes { removals: whole.removals, ..rows }.total())
}

/// The entity's rows, each with the tick it changed at.
fn every(entity: &MirrorEntity) -> impl Iterator<Item = (ComponentKey, Tick, &[u8])> {
    entity.rows.iter().map(|(&component, row)| (component, row.changed, row.bytes.as_slice()))
}

/// The rows an update holds: every one, or if `since` is given those that changed after it,
/// one the configuration leaves out only if the entity gained the component after it.
fn update<'a>(
    entity: &'a MirrorEntity,
    since: Option<Tick>,
    config: &'a PackerConfig,
) -> impl Iterator<Item = (ComponentKey, Tick, &'a [u8])> {
    every(entity).filter(move |(component, changed, _)| {
        since.is_none_or(|since| {
            let omitted = config.unclaimed_omits.contains(component);
            tick_after(if omitted { entity.rows[component].gained } else { *changed }, since)
        })
    })
}

/// The components the entity lost, those alone it lost after `since` if it is given.
fn removed(entity: &MirrorEntity, since: Option<Tick>) -> impl Iterator<Item = ComponentKey> {
    let removed = entity.removed.iter();
    removed
        .filter(move |&(_, &at)| since.is_none_or(|since| tick_after(at, since)))
        .map(|(&component, _)| component)
}

/// The spawn of an entity of the mirror.
pub(super) fn spawn(
    schema: &WireSchema,
    key: StableKey,
    entity: &MirrorEntity,
    handle: EntityHandle,
    claimed: bool,
) -> WireSpawn {
    let origin = match key {
        StableKey::Predicted(origin) => Some(origin),
        StableKey::Net(_) | StableKey::Placeholder(_) => None,
    };
    let region = (!claimed).then_some(entity.region);
    let component = |(component, _, bytes)| schema.component(component, bytes, region);
    WireSpawn {
        handle,
        net: entity.net.expect("no client is named an entity without one"),
        origin,
        region: entity.region,
        claimed,
        components: every(entity).map(component).collect(),
    }
}

/// The statement of an entity's transient components.
pub(super) fn statement(entity: &MirrorEntity) -> Vec<ComponentKey> {
    entity.transient.iter().copied().collect()
}

/// A state datagram as it fills.
pub(super) struct Draft<'a> {
    config: &'a PackerConfig,
    datagram: StateDatagram,
    used: Sizes,
    room: usize,
}

impl<'a> Draft<'a> {
    /// `datagram`, which has no entry yet.
    pub(super) fn new(config: &'a PackerConfig, datagram: StateDatagram) -> Self {
        Self { config, datagram, used: Sizes::default(), room: room(config) }
    }

    /// Whether so little room is left that no entity's entries fit: the least of them is a
    /// removal.
    pub(super) fn is_full(&self) -> bool {
        self.used.total() + HANDLE_BYTES + ID_BYTES > self.room
    }

    /// Adds a tombstone if it fits: under the entity's key or under its handle.
    pub(super) fn tombstone(
        &mut self,
        key: StableKey,
        handle: EntityHandle,
        by_key: bool,
        tombstone: Tombstone,
    ) -> bool {
        let named = match key {
            StableKey::Predicted(_) => 1 + ORIGIN_BYTES,
            StableKey::Net(_) | StableKey::Placeholder(_) => 1 + ID_BYTES,
        };
        let sizes = if by_key {
            Sizes { key_tombstones: named + TOMBSTONE_BYTES, ..Sizes::default() }
        } else {
            Sizes { tombstones: HANDLE_BYTES + TOMBSTONE_BYTES, ..Sizes::default() }
        };
        if !self.take(sizes) {
            return false;
        }
        if by_key {
            self.datagram.key_tombstones.push((key, tombstone));
        } else {
            self.datagram.tombstones.push((handle, tombstone));
        }
        true
    }

    /// Adds what [`Sizes::of`] says is sent of the entity, if it fits.
    pub(super) fn entity(
        &mut self,
        key: StableKey,
        handle: EntityHandle,
        entity: &MirrorEntity,
        claimed: bool,
        acked: Option<Tick>,
    ) -> bool {
        if !self.take(Sizes::of(self.config, key, entity, claimed, acked)) {
            return false;
        }
        let schema = &self.config.schema;
        let state = &mut self.datagram;
        if acked.is_none() {
            state.spawns.push(spawn(schema, key, entity, handle, claimed));
            state.moves.push((handle, entity.region));
        } else {
            let region = (!claimed).then_some(entity.region);
            for (component, tick, bytes) in update(entity, acked.filter(|_| !claimed), self.config)
            {
                let component = schema.component(component, bytes, region);
                state.rows.push(WireRow { handle, component, tick });
            }
        }
        state.removals.extend(removed(entity, acked).map(|component| (handle, component)));
        if claimed {
            state.statements.push((handle, statement(entity)));
        }
        true
    }

    fn take(&mut self, sizes: Sizes) -> bool {
        let used = self.used.plus(sizes);
        let fits = used.total() <= self.room;
        if fits {
            self.used = used;
        }
        fits
    }

    /// Appends the datagram's bytes to `out`, each section in the order the wire asks.
    pub(super) fn encode(self, out: &mut Vec<u8>) {
        let mut state = self.datagram;
        // The entries of one entity were added together and in component order, and these
        // sorts are stable.
        state.spawns.sort_by_key(|spawn| spawn.handle.index);
        state.moves.sort_by_key(|(handle, _)| handle.index);
        state.removals.sort_by_key(|(handle, _)| handle.index);
        state.rows.sort_by_key(|row| row.handle.index);
        state.tombstones.sort_by_key(|(handle, _)| handle.index);
        state.key_tombstones.sort_by_key(|&(key, _)| key);
        state.statements.sort_by_key(|(handle, _)| handle.index);
        let start = out.len();
        self.config
            .schema
            .encode_state(&state, out)
            .expect("a packer orders and measures what it sends");
        let unacknowledged = if state.header.ack.is_none() { ACK_BYTES } else { 0 };
        debug_assert_eq!(
            out.len() - start + unacknowledged,
            STATE_FIXED_BYTES_MAX + self.used.total(),
            "the sizes counted here are the wire's"
        );
    }
}
