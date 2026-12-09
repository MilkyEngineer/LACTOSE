//! A save under streaming (architecture sections 14, 15.2 and 15.4; D175): the assets a
//! region's records name beyond its baseline, the load of records against the region's
//! current baseline, a section's asset table, a section carried from one save to the next
//! without being read, and the binds beside the index.
//!
//! **Status: facade.** The signatures and the rules are final (`README.md`, "Streaming").
//! [`RegionRecords::cooked`] runs; every other body is `todo!()` until the lane
//! `persist-stream`, which owes them with container format 3 and its golden bytes. Nothing
//! here names a store: a baseline is handed in as it always was, and whoever calls fetched
//! it, so the crate stays pure over its arguments.

#![allow(
    dead_code,
    unused_variables,
    reason = "facade: streaming's part of a save is `todo!()` until `persist-stream` (D175), \
              which removes this with the last of them"
)]

use std::collections::BTreeMap;

use lactose_asset_api::{AssetSet, VersionTable};
use lactose_bundle::{Baseline, Record};
use lactose_core::{NetId, PredictionKey, Result};
use lactose_ecs::RegionId;

use crate::container::{Container, ContainerIndex, EncodedSection};
use crate::diff::RegionRecords;
use crate::load::Loader;
use crate::schema::SchemaTable;

impl RegionRecords {
    /// The records of a region in its cooked state: no overlay, no resource, no transient
    /// key. What a region that has no section in a save, and none kept by an unload, loads
    /// from: `seed` is the cooked layout's for the region and `baseline_hash` its current
    /// baseline's (`lactose_bundle::LayoutEntry`). The result passes
    /// [`check`](Self::check).
    #[must_use]
    pub fn cooked(region: RegionId, seed: u64, baseline_hash: u64) -> Self {
        Self {
            region,
            seed,
            baseline_hash,
            overlay: None,
            resources: Vec::new(),
            resource_schemas: Vec::new(),
            transient_resources: Vec::new(),
        }
    }

    /// The assets these records name (architecture section 14): the ID of every asset
    /// reference, at any depth (`lactose_reflect::FieldKind::AssetRef`), in every
    /// component value a `Spawn`, a `SpawnFromBaseline` or an `AddComponent` carries, in
    /// the field a `SetField` writes, and in every persistent resource; `AssetId::NONE`
    /// left out. These are the assets of the residents the baseline does not hold, and of
    /// what the save changed on those it does: a row of the baseline that no record
    /// touches names only assets of `Baseline::assets`, by the cooker's rule.
    ///
    /// The region's whole set is then `baseline.assets()`, `baseline.spawnable()` and this
    /// ([`Loader::stage`] returns the union). A transient component is taken by presence
    /// and names nothing.
    ///
    /// One rule decides which fields name a region's assets, for this reader and for the
    /// live one (`lactose_sim::RegionLifecycle::take_resident_assets`): the fields a save
    /// writes, those of persistent components and of persistent region resources. The
    /// live reader learns of a value from the structural log, so it sees neither a
    /// resource nor a field written in place, both of which are read here: the set of a
    /// region that reloads names them, and the table of one that stayed loaded does not
    /// (`README.md`, "Streaming").
    ///
    /// The records must pass [`check`](Self::check) and be at `schemas`' schemas, as
    /// [`Loader::migrate`] leaves them: fails as `check` fails, with `NotFound` for a type
    /// the table does not know and `VersionMismatch` for one carried at another schema or
    /// digest than the table's. One pass over the records; no baseline is read.
    pub fn assets(&self, schemas: &SchemaTable) -> Result<AssetSet> {
        todo!("persist-stream: residents' assets read from a region's records (D175)")
    }

    /// The binds these records make when they load (D142): for every record that carries
    /// whole components and among them `ecs::predicted_origin`, its prediction key and the
    /// record's `NetId`, ascending by key. What [`Loader::binds`] reads from one section,
    /// but through the schema the overlay itself carries for the component (the fields 1,
    /// 2 and 3 by ID), so it needs no table and no migration: the pairs are the same
    /// under every schema of the component a save was written with.
    ///
    /// Fails with `InvalidData` for records that fail [`check`](Self::check) and for one
    /// prediction key under two `NetId`s, and with `VersionMismatch` if the overlay's
    /// schema for the component lacks one of the three fields or gives one another size.
    pub fn binds(&self) -> Result<Vec<(PredictionKey, NetId)>> {
        todo!("persist-stream: one section's binds, for the list beside the index (D175)")
    }

    /// [`encode_section`](Self::encode_section) with the region's asset table in the
    /// section (container format 3): the table the region had entered the tick with at
    /// the save point or at its unload, or `None` for a region that had none. The table is
    /// content of the section, after the transient keys (`README.md`, "Streaming"), so a
    /// section's bytes and hash cover it; the section's [`binds`](EncodedSection::binds)
    /// are [`RegionRecords::binds`] of these records. `encode_section` is this with `None`.
    ///
    /// Fails as `encode_section` fails and as `binds` fails.
    pub fn encode_section_with(&self, assets: Option<&VersionTable>) -> Result<EncodedSection> {
        todo!("persist-stream: a section's asset table is container format 3's (D175)")
    }
}

/// A region's records made ready to load over the region's current baseline: the result of
/// [`Loader::stage`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct StagedRegion {
    /// The records at the registry's schemas and against the current baseline: what
    /// [`Loader::bundle`] takes with that baseline, and what the region's section holds
    /// from now on.
    pub records: RegionRecords,
    /// The records a rebase dropped, in order; empty when the baseline was the one the
    /// records were made against. The re-homing pass that would move them to the region a
    /// patch gave their entity is not built (`README.md`, "Not in this crate yet"): a
    /// caller counts and logs them.
    pub dropped: Vec<Record>,
    /// The region's asset set: `baseline.assets()`, `baseline.spawnable()` and
    /// `records.assets(..)`. What a caller holds in its store for the region, and resolves
    /// to the table it gives [`Loader::bundle`].
    pub assets: AssetSet,
}

impl Loader<'_> {
    /// Brings `records` to the registry's schemas and onto `baseline`, the region's
    /// current one, and reads the region's asset set: the sequence a load runs before it
    /// can hold the region's assets and build its bundle (verification row 144).
    ///
    /// In order: [`migrate`](Self::migrate); then, if `records.baseline_hash` is not
    /// `baseline.content_hash()`, [`RegionRecords::rebase`] onto `baseline`, whose dropped
    /// records are returned; then [`RegionRecords::assets`] over the result, joined with
    /// the baseline's two sets. Records made against `baseline` come back as `migrate`
    /// leaves them, the overlay the same `Arc` when nothing differs.
    ///
    /// Nothing here validates what [`bundle`](Self::bundle) validates; `bundle` over
    /// `staged.records` and `baseline` is the next call, once the caller's store has
    /// resolved `staged.assets`. Fails as the three calls fail. Pure, and independent per
    /// region: a caller runs it on a background worker.
    pub fn stage(&self, records: &RegionRecords, baseline: &Baseline) -> Result<StagedRegion> {
        todo!("persist-stream: migrate, rebase and the region's asset set (D175)")
    }
}

/// What a section holds: the region's records and the asset table saved beside them.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SectionContent {
    /// The records, as [`Container::decode_section`] gives them.
    pub records: RegionRecords,
    /// The table the region had when the section was written, or `None` if it had none or
    /// the writer gave none. A load compares it with the table its store resolves: equal,
    /// the region sees the assets it was saved with and section 15.5's hash equality is
    /// owed; unequal, the store has published since, and the region loads with the
    /// store's table (`README.md`, "Streaming").
    pub assets: Option<VersionTable>,
}

impl EncodedSection {
    /// The binds the section's records make when they load, ascending by prediction key:
    /// what the container's block states for the section beside its index entry, so a
    /// reader has every bind of a save without reading a section (verification row 159).
    #[must_use]
    pub fn binds(&self) -> &[(PredictionKey, NetId)] {
        todo!("persist-stream: the binds beside the index (D175)")
    }

    /// Decodes the section: [`Container::decode_section`] over its entry and bytes, the
    /// asset table with the records, and the check that the records' own
    /// [`binds`](RegionRecords::binds) are the ones the section states (`InvalidData`
    /// otherwise, naming the region: the block and the section disagree). What a streamed
    /// load calls when the region is wanted, on a background worker.
    pub fn decode(&self) -> Result<SectionContent> {
        todo!("persist-stream: a section read when its region loads (D175)")
    }
}

impl ContainerIndex {
    /// Every bind of the save, joined from the field `binds`, the lists the block states
    /// beside its entries: the value [`Loader::binds`] gives over every section of the
    /// same save, without a section read. For `SimulationBuilder::binds`, before the
    /// world's first region loads.
    ///
    /// Fails with `InvalidData` for one prediction key under two `NetId`s or one `NetId`
    /// under two prediction keys, naming the key, the `NetId`s and the regions in index
    /// order, as `Loader::binds` does.
    pub fn binds(&self) -> Result<BTreeMap<PredictionKey, NetId>> {
        todo!("persist-stream: the binds beside the index (D175)")
    }
}

impl Container {
    /// The section of `region` as it lies in a container, taken whole for the next save:
    /// `section` is the `compressed_bytes` bytes at the entry's `offset`, and the result
    /// is what [`RegionRecords::encode_section_with`] made when the save was written, with
    /// `offset` zero and the binds the block states for it. Nothing is decompressed: a
    /// region that never loads in a session costs its bytes and their hash.
    ///
    /// Fails with `NotFound` if `index` has no entry for `region`, and with `InvalidData`
    /// if `section` is not the entry's length or does not hash to the entry's hash.
    pub fn carry(
        index: &ContainerIndex,
        region: RegionId,
        section: &[u8],
    ) -> Result<EncodedSection> {
        todo!("persist-stream: a section carried to the next save unread (D175)")
    }

    /// Every bind of a save about to be assembled from `sections`, or of a save point
    /// held as sections: the union of each section's [`binds`](EncodedSection::binds),
    /// checked as [`ContainerIndex::binds()`] checks it. A journal's checkpoint records this
    /// value (`lactose_sim::journal::Journal::binds`).
    pub fn binds<'s>(
        sections: impl IntoIterator<Item = &'s EncodedSection>,
    ) -> Result<BTreeMap<PredictionKey, NetId>> {
        todo!("persist-stream: the binds beside the index (D175)")
    }
}
