//! What the lifecycle gives a streaming driver (architecture section 14; D175): the atlas of
//! a cooked layout, the region a game system wants ahead of any anchor, how urgently each
//! requested region is wanted, and the assets a loaded region's residents name beyond its
//! table.
//!
//! Nothing here is hashed, saved or replicated, and nothing here names a store: the driver
//! is `lactose-app`'s.

use core::cmp::Ordering;

use std::collections::{BTreeMap, BTreeSet};

use lactose_asset_api::{AssetFailure, AssetId, AssetSet};
use lactose_bundle::RegionLayout;
use lactose_core::{ComponentKey, ErrorKind, PlainArray, Result, StableKey, Tick};
use lactose_ecs::{LogCursor, RegionId, StructuralChange, World};
use lactose_reflect::{FieldKind, Padding, Persistence, TypeRole, ZeroByte, component};

use crate::region::{AssetFailureEvent, RegionAtlas, RegionCell, RegionLifecycle};

impl RegionAtlas {
    /// The atlas of a cooked world: every region of `layout` at its cell, read as
    /// `RegionId(entry.region)` at `RegionCell { x: entry.x, y: entry.y }`. The one
    /// reading of a layout's integers as those types.
    ///
    /// Fails as [`insert`](Self::insert) fails, which a layout that
    /// `RegionLayout::from_entries` or `RegionLayout::decode` accepted never makes it do:
    /// the document already refuses a region or a cell placed twice.
    pub fn from_layout(layout: &RegionLayout) -> Result<Self> {
        let mut atlas = Self::new();
        for entry in layout.entries() {
            atlas.insert(RegionId(entry.region), RegionCell { x: entry.x, y: entry.y })?;
        }
        Ok(atlas)
    }
}

/// Marks an entity that wants a region loaded ahead of any anchor: the destination of a
/// teleport or a respawn, which stays a two-phase operation of the game (verification row
/// 84; D175). The frame-level request for a region a game system wants.
///
/// Under [`RegionControl::Anchored`](crate::RegionControl::Anchored), while a row of a
/// loaded region carries it, every region within the streaming radius of `region`'s cell
/// is wanted and every region within the release radius is kept, exactly as for an anchor
/// that resided in `region`; none of them is made active by it. So the destination and
/// its ring load `Frozen`, and stay loaded, with no anchor near them. The game's second
/// phase moves the entity once `World::region_mode(region)` is `Some`, the entity's own
/// [`StreamingAnchor`](crate::StreamingAnchor) then activates the region at the next sync
/// point, and the game removes this component. A target whose region the atlas lacks is
/// logged at target `curd` at each sync point and wants nothing. The row that carries it
/// may be any row of a loaded region: the entity that will move, or a marker the game
/// keeps in a pinned region for a player who has no entity yet.
///
/// It is read where the anchors are, at `sim::apply_region_policy`, so a target a system
/// adds in tick `T` is wanted from the sync point of tick `T + 1`. Under `Directed` it has
/// no effect, as an anchor has none.
///
/// Session state like `StreamingAnchor`: `derived`, so not saved, not hashed and not
/// replicated. The game's own record of the pending teleport is the persistent state, and
/// a system of the game writes this component from it, which is what puts the target back
/// after a load. What the hash sees of a target is what it sees of an anchor: the regions
/// that are loaded at each tick.
///
/// Every world knows it: [`TypeTable::new`](crate::TypeTable::new) registers it.
#[component(key = "sim::streaming_target", derived)]
#[derive(PartialEq, Eq, Debug)]
pub struct StreamingTarget {
    /// The region wanted.
    #[field(id = 1)]
    pub region: RegionId,
    /// The target's priority, with the meaning of
    /// [`StreamingAnchor::priority`](crate::StreamingAnchor::priority).
    #[field(id = 2)]
    pub priority: u32,
    #[field(padding)]
    _pad: Padding<4>,
}

impl StreamingTarget {
    /// A target that wants `region` at `priority`.
    #[must_use]
    pub const fn new(region: RegionId, priority: u32) -> Self {
        Self { region, priority, _pad: PlainArray([ZeroByte::Zero; 4]) }
    }
}

/// How urgently a requested region is wanted: the best, over everything that wants it, of
/// the wanting source's priority and its distance to the region.
///
/// The order is the urgency: a greater value is wanted sooner. A higher `priority` is more
/// urgent whatever the distances, and among equal priorities the nearer is. The driver
/// outside the boundary turns it into the store's load priority
/// (`lactose_app::load_priority`); nothing inside the boundary orders anything by it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct RegionUrgency {
    /// The priority of the source: [`StreamingAnchor::priority`](crate::StreamingAnchor)
    /// for an anchor, [`StreamingTarget::priority`] for a target, zero for a held `Join`.
    pub priority: u32,
    /// The distance from the source's cell to the region's, in regions
    /// ([`RegionCell::distance`]). For a target the source's cell is its `region`'s.
    pub distance: u32,
}

impl RegionUrgency {
    /// A pinned region's urgency: at or above every other, the greatest value there is.
    /// A source of priority `u32::MAX` in the region's own cell equals it; no priority is
    /// reserved for pinned regions.
    pub const PINNED: Self = Self { priority: u32::MAX, distance: 0 };
}

impl Ord for RegionUrgency {
    fn cmp(&self, other: &Self) -> Ordering {
        self.priority.cmp(&other.priority).then(other.distance.cmp(&self.distance))
    }
}

impl PartialOrd for RegionUrgency {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The assets the residents of one loaded region name beyond the region's asset table, as
/// one input sync point found them (architecture section 14; verification row 66): what
/// the driver adds to the region's set before it resolves the set again.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ResidentAssets {
    /// The tick whose sync point found them.
    pub tick: Tick,
    /// The region.
    pub region: RegionId,
    /// The assets named and absent from the region's table at that sync point. Never
    /// empty, and never holds `AssetId::NONE`.
    pub assets: AssetSet,
}

impl RegionLifecycle {
    /// How urgently requested `region` is wanted, as the last sync point's policy found
    /// it, or `None` for a region that is not requested
    /// ([`is_requested`](Self::is_requested)).
    ///
    /// It is the greatest [`RegionUrgency`] over the sources within the release radius of
    /// the region: each row with a `StreamingAnchor`, at the cell of the region it resides
    /// in; each held `Join`, at its region's cell with priority zero; each row with a
    /// [`StreamingTarget`], at its target's cell. A pinned region is
    /// [`RegionUrgency::PINNED`]. A requested region always has one: it was requested
    /// because a source was within the streaming radius, and it is cancelled at the sync
    /// point no source is within the release radius.
    ///
    /// The value is session state like the rest of the lifecycle: it reaches no row, no
    /// region resource and no hash. A driver reads it after each step, for each region it
    /// is still loading, and moves the load's priority when the value does.
    #[must_use]
    pub fn urgency(&self, region: RegionId) -> Option<RegionUrgency> {
        self.urgencies.get(&region).copied().filter(|_| self.is_requested(region))
    }

    /// Takes the assets that residents named beyond their region's table since the last
    /// call, in the order the sync points found them and ascending by region within one
    /// sync point: at most one entry for a region and a tick.
    ///
    /// On a `Server` world, at every input sync point after the frame's bundles and tables
    /// are applied, the lifecycle reads the structural log's entries since the previous
    /// sync point. For each entity a `Spawned` entry put in a loaded region, each a
    /// `Moved` entry moved into one, and each that gained a component by an `Added` entry,
    /// it reads every asset reference the entity's persistent components hold, at any
    /// depth (`lactose_reflect::FieldKind::AssetRef`), the gained component's alone for
    /// `Added`. An ID that is not `AssetId::NONE` and that the region's table does not
    /// name joins the region's entry. A region that has no table yet is passed over.
    ///
    /// The fields read are the ones a save writes, so that a region that stays loaded and
    /// one that reloads from its records come to the same set: a transient or a derived
    /// component is not read, as `lactose_persist::RegionRecords::assets` reads none
    /// (`README.md`, "Streaming"). An asset such a component names is the game's to keep
    /// inside the region's table.
    ///
    /// A spawn or a gained component that names such an asset is also the tick-stamped
    /// asset failure of architecture section 14: one
    /// [`AssetFailureEvent`](crate::AssetFailureEvent) for each ID, in ascending ID order,
    /// stamped with the sync point's tick, its failure the ID with no version and
    /// `ErrorKind::NotFound`, among those [`take_asset_failures`](Self::take_asset_failures)
    /// yields. An entity that moved in is no failure: its assets were in the table of the
    /// region it left. In both cases the entity stays where it is, and a system's read of
    /// the asset through the region's table fails until a table that names it enters
    /// through `TickInput::assets`.
    ///
    /// A world that is not a `Server` records nothing here: a client's table is the one
    /// its server's region has. A field written in place and a region resource are not
    /// seen, since neither leaves a structural entry; a save does write both, so a
    /// reload's set names what they name and the live region's does not (`README.md`,
    /// "Not in this crate yet").
    pub fn take_resident_assets(&mut self) -> Vec<ResidentAssets> {
        core::mem::take(&mut self.resident_assets)
    }

    /// Starts a `Server` world's reading of residents at `cursor`, the log's end once the
    /// builder has set the world up.
    pub(crate) fn start_reading_residents(&mut self, cursor: LogCursor) {
        self.residents_read = Some(cursor);
    }

    /// The log position the reader of residents still needs, for the trim after a step:
    /// `None` on a world that reads none.
    pub(crate) fn residents_cursor(&self) -> Option<LogCursor> {
        self.residents_read
    }

    /// At the input sync point of a `Server` world, after the frame's bundles and tables:
    /// the reading [`take_resident_assets`](Self::take_resident_assets) states.
    pub(crate) fn read_residents(&mut self, world: &World) {
        let Some(cursor) = self.residents_read.as_mut() else { return };
        let fields = self.asset_fields.get_or_insert_with(|| AssetFields::of(world));
        let Some(entries) = world.structural_log().since(cursor) else {
            // A restore or a whole-world load emptied the log: a loaded world's sets come
            // with its regions, so reading starts again at the end.
            tracing::debug!(target: "curd", "the structural log was emptied: residents read from its end");
            *cursor = world.structural_log().cursor();
            return;
        };
        let tick = world.tick();
        let mut found: BTreeMap<RegionId, AssetSet> = BTreeMap::new();
        let mut failed: BTreeSet<AssetId> = BTreeSet::new();
        for entry in entries {
            // The entity, where it must still reside, the components to read (all, or the
            // gained one) and whether a name is a failure.
            let (key, region, only, failure) = match entry.change {
                StructuralChange::Spawned { key, region } => (key, region, None, true),
                StructuralChange::Moved { key, to, .. } => (key, to, None, false),
                StructuralChange::Added { key, component } => {
                    let Some(region) = world.region_of(key) else { continue };
                    (key, region, Some(component), true)
                }
                StructuralChange::Despawned { .. } | StructuralChange::Removed { .. } => continue,
            };
            if world.region_of(key) != Some(region) {
                continue;
            }
            let Some(table) = world.region_assets(region) else { continue };
            let table = table.table();
            let mut named = Vec::new();
            fields.read(world, key, only, &mut named);
            for id in named {
                if id.is_none() || table.get(id).is_some() {
                    continue;
                }
                found.entry(region).or_default().insert(id);
                if failure {
                    failed.insert(id);
                }
            }
        }
        for (region, assets) in found {
            self.resident_assets.push(ResidentAssets { tick, region, assets });
        }
        for id in failed {
            let failure = AssetFailure { id, version: None, kind: ErrorKind::NotFound };
            self.push_asset_failure(AssetFailureEvent { tick, failure });
        }
    }
}

/// The asset references of the registry's persistent components: for each one that holds
/// any, the byte offset of every `FieldKind::AssetRef` leaf at any depth. The fields a save
/// writes, as `lactose_persist` collects them.
#[derive(Debug)]
pub(crate) struct AssetFields {
    components: Vec<(ComponentKey, Vec<usize>)>,
}

impl AssetFields {
    fn of(world: &World) -> Self {
        let mut components = Vec::new();
        for info in world.registry().iter() {
            if info.role() != TypeRole::Component || info.persistence() != Persistence::Persistent {
                continue;
            }
            let mut offsets = Vec::new();
            for field in info.layout().fields() {
                asset_leaves(&field.kind(), field.offset(), field.size(), &mut offsets);
            }
            if !offsets.is_empty() {
                components.push((info.key(), offsets));
            }
        }
        Self { components }
    }

    /// Adds to `out` every asset ID `key`'s persistent components hold, or `only`'s alone.
    fn read(
        &self,
        world: &World,
        key: StableKey,
        only: Option<ComponentKey>,
        out: &mut Vec<AssetId>,
    ) {
        for (component, offsets) in &self.components {
            if only.is_some_and(|only| only != *component) {
                continue;
            }
            let Some(bytes) = world.get_erased(key, *component) else { continue };
            for &offset in offsets {
                if let Some(leaf) = bytes.get(offset..offset + 8) {
                    let bits = u64::from_le_bytes(leaf.try_into().expect("an asset ID's width"));
                    out.push(AssetId::from_bits(bits));
                }
            }
        }
    }
}

/// Collects the offset of every asset reference of a field of `kind` at `offset`, at any
/// depth, in layout order.
fn asset_leaves(kind: &FieldKind, offset: usize, size: usize, out: &mut Vec<usize>) {
    match kind {
        FieldKind::AssetRef { .. } => out.push(offset),
        FieldKind::Struct(info) => {
            for field in info.fields() {
                asset_leaves(&field.kind(), offset + field.offset(), field.size(), out);
            }
        }
        FieldKind::Array { element, len, .. } => {
            let element_size = size.checked_div(*len).unwrap_or(0);
            for index in 0..*len {
                asset_leaves(element, offset + index * element_size, element_size, out);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::RegionUrgency;

    fn urgency(priority: u32, distance: u32) -> RegionUrgency {
        RegionUrgency { priority, distance }
    }

    #[test]
    fn a_higher_priority_outranks_any_distance_and_the_nearer_wins_a_tie() {
        assert!(urgency(1, 9) > urgency(0, 0));
        assert!(urgency(2, 1) > urgency(2, 3));
        assert!(urgency(2, 3) < urgency(2, 1));
        assert_eq!(urgency(2, 3).cmp(&urgency(2, 3)), core::cmp::Ordering::Equal);
        assert!(RegionUrgency::PINNED > urgency(u32::MAX, 1));
        assert!(RegionUrgency::PINNED >= urgency(u32::MAX, 0));
        let mut all = [urgency(0, 2), urgency(3, 5), urgency(0, 0), urgency(3, 1)];
        all.sort();
        assert_eq!(all, [urgency(0, 2), urgency(0, 0), urgency(3, 5), urgency(3, 1)]);
    }
}
