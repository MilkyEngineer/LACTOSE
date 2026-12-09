//! The asset interface: identity, typed references, versions, handles, the loader and
//! processor traits, and the store traits with their conformance suite.
//!
//! Foundation tier, outside the determinism boundary. See `README.md`.
//!
//! # Who holds what
//!
//! - A component holds an [`AssetRef`]: an [`AssetId`], typed at compile time, that keeps
//!   nothing alive.
//! - A region holds a [`VersionTable`] and, pinned from it, a [`PinnedTable`]. Code inside
//!   the determinism boundary reads assets only by borrowing from that pinned table, so it
//!   sees the version in its region's table, and only kinds declared [`SimulationAsset`].
//! - A world inside the boundary is handed a `dyn` [`PublishedAssets`], which answers only
//!   for an exact version.
//! - Code outside the boundary is handed the `dyn` [`AssetCatalog`], asks it for the newest
//!   version and holds an [`AssetHandle`], which keeps that one immutable version's content
//!   alive.
//! - The code that drives streaming is handed the `dyn` [`AssetResidency`]: it takes a
//!   hold on a region's [`AssetSet`], which keeps the set resident in the store, and
//!   releases it when the region leaves. A handle keeps content; only a hold or a standing
//!   request keeps the store answering.

#![forbid(unsafe_code)]

mod budget;
mod check;
#[cfg(feature = "conformance")]
pub mod conformance;
mod handle;
mod id;
mod pipeline;
mod reflect;
mod residency;
mod store;
mod version;

pub use budget::{Budgets, IoBudget, LoadPriority, MemoryBudget};
pub use check::{CheckedVersion, VersionCheck};
pub use handle::{AssetHandle, PinnedTable, UntypedHandle, WeakHandle};
pub use id::{Asset, AssetId, AssetKind, AssetRef, SimulationAsset};
pub use pipeline::{CookedAsset, CookedHeader, ErasedLoader, Loader, Processor};
pub use residency::{AssetResidency, HoldId, ResidencyStats};
pub use store::{AssetCatalog, AssetFailure, PublishedAssets, Readiness};
pub use version::{AssetSet, AssetVersion, VersionTable};

/// What the residency amendment promises at the type level (D173), pinned so that an
/// implementation cannot lose it without a compile error: the residency view is shared
/// between threads and is the catalogue, and through it the exact-version view; a hold's
/// name, the charges, the budgets and a checked version are plain values that cross
/// threads; a hold's name is never zero, so an absent one costs nothing; a pinned table
/// and a handle, strong or weak, cross threads, since a hold's table is read where the
/// store is not and a published state holds weak ones; and a version check moves to
/// whichever worker runs the next slice.
const _: () = {
    use std::sync::Arc;

    const fn shared<T: Send + Sync + ?Sized>() {}
    const fn value<T: Copy + Send + Sync + 'static>() {}

    shared::<dyn AssetResidency>();
    shared::<PinnedTable>();
    shared::<UntypedHandle>();
    shared::<WeakHandle>();
    shared::<VersionCheck>();
    value::<HoldId>();
    value::<ResidencyStats>();
    value::<Budgets>();
    value::<MemoryBudget>();
    value::<IoBudget>();
    value::<LoadPriority>();
    value::<CheckedVersion>();

    const _: fn(Arc<dyn AssetResidency>) -> Arc<dyn AssetCatalog> = |residency| residency;
    const _: fn(Arc<dyn AssetResidency>) -> Arc<dyn PublishedAssets> = |residency| residency;

    assert!(size_of::<Option<HoldId>>() == size_of::<u64>());
};
