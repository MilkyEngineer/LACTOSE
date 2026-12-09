//! The store's residency: holds, unloading, cancelling, the two budgets, and the
//! retirement of a mounted pack (the milestone 3 plan, decisions 5.11 and 5.14; D173).
//!
//! **Status: facade.** `README.md`, "Residency", is the full statement of what this store
//! adds to `lactose_asset_api::AssetResidency`; the bodies are `residency-impl`'s, with
//! the parts of the amendment that change what the store already does and need no new
//! signature: lookups read off the store's lock, a kind with no loader published from the
//! index, and the version check hashed in slices. Nothing that runs today reaches a
//! `todo!()` here: the callers are the consumer sketch, whose calls of it are type-checked
//! and never run, and the residency conformance test, which is ignored.

#![allow(
    dead_code,
    unused_variables,
    reason = "facade: every deciding body is `todo!()`; `residency-impl` removes this with \
              the module's last one"
)]

use std::path::Path;

use lactose_asset_api::{
    AssetId, AssetResidency, AssetSet, AssetVersion, Budgets, HoldId, LoadPriority, PinnedTable,
    Readiness, ResidencyStats,
};
use lactose_core::Result;

use crate::store::Store;

/// The residency half of the store: what `app`'s streaming driver is handed. The trait
/// states what every store upholds; `README.md`, "Residency", states what this one adds.
impl AssetResidency for Store {
    /// One step under the store's lock: every member is asked for as `request_newest`
    /// asks, the loads accepted are registered, charged and queued for the window, and
    /// the tasks of those the window admits are spawned after the lock is released.
    fn hold(&self, set: &AssetSet, priority: LoadPriority) -> HoldId {
        todo!()
    }

    /// A lookup: read from the published state, off the store's lock.
    fn pinned(&self, hold: HoldId) -> Option<Readiness<PinnedTable>> {
        todo!()
    }

    /// One step. A cancelled load's task is dropped after the lock is released, as the
    /// last handle's drop drops one: a read the pool has not started never starts.
    fn release(&self, hold: HoldId) -> Result<()> {
        todo!()
    }

    fn unload(&self, id: AssetId, version: AssetVersion) {
        todo!()
    }

    fn set_budgets(&self, budgets: Budgets) {
        todo!()
    }

    /// A lookup: the charges and counts are a field of the published state.
    fn stats(&self) -> ResidencyStats {
        todo!()
    }
}

impl Store {
    /// Retires every pack mounted from `path`: each leaves the mount order, in one step.
    ///
    /// `path` is compared, as given, with the path each `mount` was given; nothing is
    /// resolved or read. The named versions change as the definition says, to the version
    /// in the latest remaining pack that holds each asset or to none, and the place of a
    /// retired pack stays empty. Renaming changes no answer, as at a mount: a resident
    /// version stays resident, and current, for as long as something keeps it, whether or
    /// not a mounted pack still holds it. In the same step the store asks again, as
    /// `request_newest` does and at `LoadPriority::default()`, for every followed asset
    /// the retirement left named at another version, unless that version is current or
    /// loading. What a live hold, a wanted load or a kept version wanted of a renamed asset
    /// is asked for again in the same step, as `AssetResidency` states, and that renaming
    /// rule wins over the rest of this paragraph and the next: its load is cancelled unless
    /// a claim also wants it, and the store asks again as `request_newest` does, which for
    /// an asset the retirement left named by no pack and that has no current version
    /// records that failure, `NotFound`. Only for a load nothing but a claim wanted is an
    /// asset left named by no pack not asked for: that load runs to its end and records
    /// nothing.
    ///
    /// A load in flight that reads from a retired pack and is not cancelled runs to its
    /// end from it. A request by exact version made afterwards finds only what the
    /// remaining packs hold, so a version that only a retired pack held is `NotFound` once
    /// it is unloaded. The pack's descriptor closes, and its decoded index is freed, when
    /// the last read on it has ended. The step's cost follows the retired packs' indexes,
    /// as a mount's follows the mounted one's.
    ///
    /// `ErrorKind::NotFound` if no pack is mounted from `path`: a mount still in flight
    /// is not one. Nothing changes then.
    pub fn retire(&self, path: impl AsRef<Path>) -> Result<()> {
        todo!()
    }
}
