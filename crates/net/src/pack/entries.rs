//! What one entity is sent, and how many bytes that takes in a state datagram.
//!
//! The sizes are counted here and not asked of the encoder, which walks a whole datagram at
//! each call: they follow the table of `lactose_net_host::wire`.

use lactose_core::{ComponentKey, StableKey, Tick};
use lactose_net_host::packet::EntityHandle;

use super::mirror::MirrorEntity;
use super::tick_after;
use crate::wire::{WireSchema, WireSpawn};

const SECTION_BYTES: usize = 1 + 2;
const HANDLE_BYTES: usize = 4;
const TICK_BYTES: usize = 4;
/// A `NetId`, a `RegionId` and a `ComponentKey`.
const ID_BYTES: usize = 8;
const ORIGIN_BYTES: usize = 12;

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
    /// Of any other: what changed since, and every row if it is claimed. A statement goes
    /// beside a claimed one.
    fn of(
        schema: &WireSchema,
        key: StableKey,
        entity: &MirrorEntity,
        claimed: bool,
        acked: Option<Tick>,
    ) -> Self {
        let value =
            |component, bytes: &[u8]| schema.component_bytes(component, bytes.len(), claimed);
        let removals = removed(entity, acked).count() * (HANDLE_BYTES + ID_BYTES);
        let transient = entity.transient.len() * ID_BYTES;
        let statements = if claimed { HANDLE_BYTES + 1 + transient } else { 0 };
        if acked.is_none() {
            let origin = if let StableKey::Predicted(_) = key { ORIGIN_BYTES } else { 0 };
            let components =
                changed(entity, None).map(|(component, _, bytes)| value(component, bytes));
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
            let rows = changed(entity, acked.filter(|_| !claimed));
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
pub(super) fn largest(schema: &WireSchema, key: StableKey, entity: &MirrorEntity) -> usize {
    let whole = Sizes::of(schema, key, entity, true, None);
    // Of rows acknowledged at the entity's last change no removal is owed.
    let rows = Sizes::of(schema, key, entity, true, Some(entity.changed));
    whole.total().max(Sizes { removals: whole.removals, ..rows }.total())
}

/// The entity's rows, those alone that changed after `since` if it is given.
fn changed(
    entity: &MirrorEntity,
    since: Option<Tick>,
) -> impl Iterator<Item = (ComponentKey, Tick, &[u8])> {
    let rows = entity.rows.iter();
    rows.filter(move |(_, (at, _))| since.is_none_or(|since| tick_after(*at, since)))
        .map(|(&component, (at, bytes))| (component, *at, bytes.as_slice()))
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
        components: changed(entity, None).map(component).collect(),
    }
}

/// The statement of an entity's transient components.
pub(super) fn statement(entity: &MirrorEntity) -> Vec<ComponentKey> {
    entity.transient.iter().copied().collect()
}
