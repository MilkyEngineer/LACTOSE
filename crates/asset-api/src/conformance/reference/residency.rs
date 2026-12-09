//! The reference store as an [`AssetResidency`] and a [`ResidencyHarness`] (D173).
//!
//! **Status: facade.** `residency-impl` writes these bodies, and with them the reference
//! store's part of the amendment that needs no new signature: holds and standing claims in
//! its state; its loads accepted, and charged or refused, in the step of the call that
//! asks, where today a request is only queued; the accepted loads run by `settle` one at
//! a time in the order `LoadPriority` gives; a version of a kind with no loader published
//! from the index; and a source that remembers the order its versions were provided in,
//! so that a withdrawal names the one behind. Until then nothing that runs reaches them:
//! the one caller is `conformance::run_residency`, and every test that calls it is
//! ignored.

#![allow(
    dead_code,
    unused_variables,
    reason = "facade: every deciding body is `todo!()`; `residency-impl` removes this with \
              the module's last one"
)]

use lactose_core::Result;

use super::ReferenceStore;
use crate::budget::{Budgets, LoadPriority};
use crate::conformance::ResidencyHarness;
use crate::handle::PinnedTable;
use crate::id::AssetId;
use crate::residency::{AssetResidency, HoldId, ResidencyStats};
use crate::store::Readiness;
use crate::version::{AssetSet, AssetVersion};

impl AssetResidency for ReferenceStore {
    fn hold(&self, set: &AssetSet, priority: LoadPriority) -> HoldId {
        todo!()
    }

    fn pinned(&self, hold: HoldId) -> Option<Readiness<PinnedTable>> {
        todo!()
    }

    fn release(&self, hold: HoldId) -> Result<()> {
        todo!()
    }

    fn unload(&self, id: AssetId, version: AssetVersion) {
        todo!()
    }

    fn set_budgets(&self, budgets: Budgets) {
        todo!()
    }

    fn stats(&self) -> ResidencyStats {
        todo!()
    }
}

impl ResidencyHarness for ReferenceStore {
    fn residency(&self) -> &dyn AssetResidency {
        self
    }

    fn withdraw(&self, id: AssetId, version: AssetVersion) {
        todo!()
    }

    /// Its loads run only inside `settle`, on the caller's thread.
    fn loads_on_workers(&self) -> bool {
        false
    }
}
