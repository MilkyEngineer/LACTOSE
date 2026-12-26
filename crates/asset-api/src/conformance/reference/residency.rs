//! The reference store as an [`AssetResidency`] and a [`ResidencyHarness`] (D173).

use lactose_core::Result;

use super::{ReferenceStore, key_of};
use crate::budget::{Budgets, LoadPriority};
use crate::conformance::ResidencyHarness;
use crate::handle::PinnedTable;
use crate::id::AssetId;
use crate::residency::{AssetResidency, HoldId, ResidencyStats};
use crate::store::Readiness;
use crate::version::{AssetSet, AssetVersion, VersionTable};

impl AssetResidency for ReferenceStore {
    fn hold(&self, set: &AssetSet, priority: LoadPriority) -> HoldId {
        let mut state = self.state();
        let hold = state.hold(set, priority);
        state.finish_step();
        hold
    }

    fn hold_table(&self, table: &VersionTable, priority: LoadPriority) -> HoldId {
        let mut state = self.state();
        let hold = state.hold_table(table, priority);
        state.finish_step();
        hold
    }

    fn pinned(&self, hold: HoldId) -> Option<Readiness<PinnedTable>> {
        let state = self.state();
        let held = state.holds.get(&hold)?;
        Some(state.pinned(held))
    }

    fn release(&self, hold: HoldId) -> Result<()> {
        let mut state = self.state();
        state.release(hold)?;
        state.finish_step();
        Ok(())
    }

    fn unload(&self, id: AssetId, version: AssetVersion) {
        let mut state = self.state();
        state.unload(key_of(id, version));
        state.finish_step();
    }

    fn set_budgets(&self, budgets: Budgets) {
        let mut state = self.state();
        state.set_budgets(budgets);
        state.finish_step();
    }

    fn stats(&self) -> ResidencyStats {
        self.state().stats()
    }
}

impl ResidencyHarness for ReferenceStore {
    fn residency(&self) -> &dyn AssetResidency {
        self
    }

    /// The index falls back to the version provided last of those the source still holds.
    fn withdraw(&self, id: AssetId, version: AssetVersion) {
        let mut state = self.state();
        state.withdraw(id, version);
        state.finish_step();
    }

    /// Its loads run only inside `settle`, on the caller's thread.
    fn loads_on_workers(&self) -> bool {
        false
    }
}
