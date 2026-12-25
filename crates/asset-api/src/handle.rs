//! Handles to published assets and the pinned table a region reads through.

use core::any::Any;
use core::ops::Deref;
use std::sync::Arc;

use lactose_core::ErrorKind;

use crate::id::{Asset, AssetId, AssetKind, AssetRef, SimulationAsset};
use crate::store::{AssetFailure, PublishedAssets, Readiness};
use crate::version::{AssetVersion, VersionTable};

/// A loaded asset: shared ownership of one published `(AssetId, AssetVersion)`.
///
/// The handle dereferences to the asset. That version's content stays in memory for as
/// long as any handle to it exists, and it never changes, so a holder never observes a
/// reload, nor an unloading: a store that unloads the version stops answering for it and
/// the handle reads on ([`AssetResidency`](crate::AssetResidency)). A holder observes
/// either by asking the store again. Cloning is an atomic increment, which is why
/// per-entity code inside the boundary borrows from a [`PinnedTable`] instead.
///
/// It holds a pointer, so it is not plain data and cannot be a component field. A component
/// stores an [`AssetRef`].
pub struct AssetHandle<T> {
    id: AssetId,
    version: AssetVersion,
    asset: Arc<T>,
}

impl<T> AssetHandle<T> {
    /// The asset this handle refers to.
    #[must_use]
    pub fn id(&self) -> AssetId {
        self.id
    }

    /// The published version this handle keeps alive.
    #[must_use]
    pub fn version(&self) -> AssetVersion {
        self.version
    }
}

impl<T> Clone for AssetHandle<T> {
    fn clone(&self) -> Self {
        Self { id: self.id, version: self.version, asset: Arc::clone(&self.asset) }
    }
}

impl<T> Deref for AssetHandle<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.asset
    }
}

impl<T> core::fmt::Debug for AssetHandle<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "AssetHandle({:#018x} at {:#018x})", self.id.to_bits(), self.version.to_bits())
    }
}

/// An [`AssetHandle`] whose asset type is known only at run time. This is what crosses the
/// `dyn` store traits; it keeps its version's content alive exactly as the typed handle
/// does.
///
/// It comes in two forms. One made with [`UntypedHandle::new`] carries a loaded asset.
/// One made with [`UntypedHandle::from_index`] is **index-only**: a published version of
/// a kind the binary has no loader for, known by its identity, version and kind and
/// carrying no asset (the milestone 3 plan, decision 5.11). Both are published versions:
/// a table names either, and a pinned table holds either.
#[derive(Clone)]
pub struct UntypedHandle {
    id: AssetId,
    version: AssetVersion,
    kind: AssetKind,
    /// `None` for an index-only handle.
    asset: Option<Arc<dyn Any + Send + Sync>>,
}

impl UntypedHandle {
    /// Wraps a loaded asset as version `version` of `id`. Stores and loaders call this;
    /// the result is visible to readers only once the store publishes it.
    #[must_use]
    pub fn new<T: Asset>(id: AssetId, version: AssetVersion, asset: T) -> Self {
        Self { id, version, kind: T::KIND, asset: Some(Arc::new(asset)) }
    }

    /// The index-only handle of `version` of `id`, of kind `kind` as the store's index
    /// records it. A store publishes one for a version whose kind it has no loader for,
    /// having read none of the version's bytes; nothing else makes one.
    #[must_use]
    pub fn from_index(id: AssetId, version: AssetVersion, kind: AssetKind) -> Self {
        Self { id, version, kind, asset: None }
    }

    /// Whether this is an index-only handle: it names a published version and carries no
    /// asset, so every typed read of it fails with `ErrorKind::Unsupported`.
    #[must_use]
    pub fn is_index_only(&self) -> bool {
        self.asset.is_none()
    }

    /// The asset this handle refers to.
    #[must_use]
    pub fn id(&self) -> AssetId {
        self.id
    }

    /// The published version this handle keeps alive.
    #[must_use]
    pub fn version(&self) -> AssetVersion {
        self.version
    }

    /// The kind of the asset.
    #[must_use]
    pub fn kind(&self) -> AssetKind {
        self.kind
    }

    /// The typed handle. The failure is `ErrorKind::InvalidData` if the asset is not of
    /// kind `T`, and otherwise `ErrorKind::Unsupported` if the handle is index-only: the
    /// binary has no loader for the kind it was asked to read.
    pub fn downcast<T: Asset>(self) -> Result<AssetHandle<T>, AssetFailure> {
        let Self { id, version, kind, asset } = self;
        if kind != T::KIND {
            return Err(wrong_kind(id, version));
        }
        let Some(asset) = asset else {
            return Err(no_loader(id, version));
        };
        match asset.downcast() {
            Ok(asset) => Ok(AssetHandle { id, version, asset }),
            Err(_) => Err(wrong_kind(id, version)),
        }
    }

    fn downcast_ref<T: Asset>(&self) -> Result<&T, AssetFailure> {
        if self.kind != T::KIND {
            return Err(wrong_kind(self.id, self.version));
        }
        let Some(asset) = &self.asset else {
            return Err(no_loader(self.id, self.version));
        };
        asset.downcast_ref().ok_or(wrong_kind(self.id, self.version))
    }
}

impl core::fmt::Debug for UntypedHandle {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "UntypedHandle({:#018x} at {:#018x})", self.id.to_bits(), self.version.to_bits())
    }
}

fn wrong_kind(id: AssetId, version: AssetVersion) -> AssetFailure {
    AssetFailure { id, version: Some(version), kind: ErrorKind::InvalidData }
}

fn no_loader(id: AssetId, version: AssetVersion) -> AssetFailure {
    AssetFailure { id, version: Some(version), kind: ErrorKind::Unsupported }
}

/// The failure of a pinning answered with `answered` where `asked` was asked for: at the
/// lowest identity whose entry differs, whichever table holds it.
fn another_table(asked: &VersionTable, answered: &VersionTable) -> AssetFailure {
    let differs = |id: AssetId| asked.get(id) != answered.get(id);
    let id = asked
        .iter()
        .map(|(id, _)| id)
        .filter(|&id| differs(id))
        .chain(answered.iter().map(|(id, _)| id).filter(|&id| differs(id)))
        .min()
        .expect("the tables differ");
    AssetFailure { id, version: asked.get(id), kind: ErrorKind::InvalidData }
}

/// A region's [`VersionTable`] together with a handle to every version in it.
///
/// This is the only route by which code inside the determinism boundary reads an asset: a
/// lookup borrows from the table, names no version, touches no store and no atomic, and
/// keeps giving the same answer whatever is published meanwhile. A region owns one as a
/// region resource and replaces it only at the input sync point.
///
/// The table holds every asset the region declares, which keeps the content of them all
/// alive, but only a [`SimulationAsset`] can be read out of it. An entry of a kind the
/// binary has no loader for is an index-only handle: the table names its version, and a
/// read of it fails.
///
/// A pinned table outlives what the store does: its lookups answer the same after the
/// store has unloaded a version it names, and after the store is dropped.
#[derive(Clone, Debug)]
pub struct PinnedTable {
    table: VersionTable,
    // In the order of `table.iter()`, which is ascending `AssetId`.
    assets: Vec<UntypedHandle>,
}

impl PinnedTable {
    /// Takes a handle to every `(AssetId, AssetVersion)` of `table` from `store`.
    ///
    /// The answer is `Failed` with the failure of the lowest failed [`AssetId`], otherwise
    /// `Pending` if any entry is not published, otherwise `Ready`. An entry is not
    /// published before its load ends and, in a store that unloads, after the version was
    /// unloaded: a table pins for certain only while something keeps every version it
    /// names ([`AssetResidency`](crate::AssetResidency)), and
    /// [`AssetResidency::pinned`](crate::AssetResidency::pinned) is the pinning that no
    /// unloading can come between.
    ///
    /// The answer is what `get` of each entry gives, and the store gives it through
    /// [`PublishedAssets::pin_table`]: a store whose lookups read a published state reads
    /// it once for the whole table, so the pinning is one lookup.
    ///
    /// A `Ready` answer that pins another table than `table` is a broken store, and this
    /// answers `Failed` with `ErrorKind::InvalidData` for the lowest [`AssetId`] at which
    /// the two differ, at the version `table` names for it: a store's bug fails the region
    /// that asked and does not abort the frame.
    pub fn pin(store: &dyn PublishedAssets, table: &VersionTable) -> Readiness<Self> {
        match store.pin_table(table) {
            Readiness::Ready(pinned) if pinned.table != *table => {
                Readiness::Failed(another_table(table, &pinned.table))
            }
            answer => answer,
        }
    }

    /// The pinned table of `table` with `handles`, one for each entry in the table's
    /// order, which is ascending [`AssetId`]; or `None` unless each handle names its
    /// entry's identity and version, one for one.
    ///
    /// For a store, which builds the table of [`AssetResidency::pinned`] and of
    /// [`PublishedAssets::pin_table`] from one reading of its own state and hands the
    /// handles over whole: nothing is asked of a store, and no lock is taken. A caller
    /// with a table to pin calls [`PinnedTable::pin`].
    ///
    /// [`AssetResidency::pinned`]: crate::AssetResidency::pinned
    #[must_use]
    pub fn from_handles(table: VersionTable, handles: Vec<UntypedHandle>) -> Option<Self> {
        let matches = handles.len() == table.len()
            && table
                .iter()
                .zip(&handles)
                .all(|((id, version), handle)| (handle.id(), handle.version()) == (id, version));
        matches.then_some(Self { table, assets: handles })
    }

    /// The table this was pinned from.
    #[must_use]
    pub fn table(&self) -> &VersionTable {
        &self.table
    }

    /// A handle to every version of the table, in ascending [`AssetId`] order: the
    /// table's entries one for one, index-only ones included. The slice is closed under
    /// declared dependencies when the table is one [`AssetCatalog::resolve`] gave, or one
    /// [`AssetResidency::pinned`] gave for a hold on a set. For a hold on a table
    /// ([`AssetResidency::hold_table`]) `pinned` gives the table the hold was given, which
    /// is closed only where its caller made it so. This is the region's asset set as the
    /// store pinned it, for the code outside the boundary that takes a region's assets
    /// whole; a clone of a handle keeps that version's content alive after the table is
    /// dropped.
    ///
    /// [`AssetCatalog::resolve`]: crate::AssetCatalog::resolve
    /// [`AssetResidency::pinned`]: crate::AssetResidency::pinned
    /// [`AssetResidency::hold_table`]: crate::AssetResidency::hold_table
    #[must_use]
    pub fn handles(&self) -> &[UntypedHandle] {
        &self.assets
    }

    /// The asset `reference` names, at this table's version.
    ///
    /// Fails with `ErrorKind::NotFound` if the reference is empty or names an asset outside
    /// the table (the region's asset set does not declare it), with
    /// `ErrorKind::InvalidData` if the asset is not of kind `T`, and with
    /// `ErrorKind::Unsupported` if it is of kind `T` and the entry is index-only.
    pub fn get<T: SimulationAsset>(&self, reference: AssetRef<T>) -> Result<&T, AssetFailure> {
        let id = reference.id();
        match self.assets.binary_search_by_key(&id, UntypedHandle::id) {
            Ok(index) => self.assets[index].downcast_ref(),
            Err(_) => Err(AssetFailure { id, version: None, kind: ErrorKind::NotFound }),
        }
    }
}

/// The provided body of [`PublishedAssets::pin_table`]: one `get` for each entry.
pub(crate) fn pin_each<S: PublishedAssets + ?Sized>(
    store: &S,
    table: &VersionTable,
) -> Readiness<PinnedTable> {
    let mut assets = Vec::with_capacity(table.len());
    let mut pending = false;
    for (id, version) in table.iter() {
        match store.get(id, version) {
            Readiness::Ready(handle) => assets.push(handle),
            Readiness::Pending => pending = true,
            Readiness::Failed(failure) => return Readiness::Failed(failure),
        }
    }
    if pending {
        Readiness::Pending
    } else {
        Readiness::Ready(PinnedTable { table: table.clone(), assets })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Text(String);

    impl Asset for Text {
        const KIND: AssetKind = AssetKind::from_name("test.text");
        const FORMAT_VERSION: u32 = 1;
    }

    struct Other;

    impl Asset for Other {
        const KIND: AssetKind = AssetKind::from_name("test.other");
        const FORMAT_VERSION: u32 = 1;
    }

    #[test]
    fn untyped_handle_downcasts_only_to_its_kind() {
        let id = AssetId::from_bits(5);
        let version = AssetVersion::from_bits(2).unwrap();
        let untyped = UntypedHandle::new(id, version, Text("hello".into()));
        assert_eq!((untyped.id(), untyped.version(), untyped.kind()), (id, version, Text::KIND));
        let typed = untyped.clone().downcast::<Text>().unwrap();
        assert_eq!(typed.0, "hello");
        assert_eq!((typed.id(), typed.version()), (id, version));
        assert_eq!(typed.clone().0, "hello");
        let failure = untyped.downcast::<Other>().unwrap_err();
        assert_eq!(
            failure,
            AssetFailure { id, version: Some(version), kind: ErrorKind::InvalidData }
        );
    }

    #[test]
    fn an_index_only_handle_names_a_version_and_reads_as_unsupported() {
        let id = AssetId::from_bits(5);
        let version = AssetVersion::from_bits(2).unwrap();
        let indexed = UntypedHandle::from_index(id, version, Text::KIND);
        assert!(indexed.is_index_only());
        assert_eq!((indexed.id(), indexed.version(), indexed.kind()), (id, version, Text::KIND));
        let loaded = UntypedHandle::new(id, version, Text("hello".into()));
        assert!(!loaded.is_index_only());

        let failure = |kind| AssetFailure { id, version: Some(version), kind };
        // Its own kind has no loader here; another kind is the wrong kind, as for a
        // loaded asset.
        let own = indexed.clone().downcast::<Text>().unwrap_err();
        assert_eq!(own, failure(ErrorKind::Unsupported));
        let other = indexed.clone().downcast::<Other>().unwrap_err();
        assert_eq!(other, failure(ErrorKind::InvalidData));
        assert_eq!(indexed.downcast_ref::<Text>().err(), Some(failure(ErrorKind::Unsupported)));
        assert_eq!(indexed.downcast_ref::<Other>().err(), Some(failure(ErrorKind::InvalidData)));
    }

    /// A store of fixed answers, for the pinned table alone.
    struct Fixed(Vec<UntypedHandle>);

    impl PublishedAssets for Fixed {
        fn request(&self, _id: AssetId, _version: AssetVersion, _priority: crate::LoadPriority) {}

        fn get(&self, id: AssetId, version: AssetVersion) -> Readiness<UntypedHandle> {
            let found = self.0.iter().find(|held| (held.id(), held.version()) == (id, version));
            found.cloned().map_or(Readiness::Pending, Readiness::Ready)
        }
    }

    impl SimulationAsset for Text {}

    #[test]
    fn a_pinned_table_lends_its_handles_and_outlives_the_store() {
        let (low, high) = (AssetId::from_bits(3), AssetId::from_bits(9));
        let version = AssetVersion::from_bits(2).unwrap();
        let store = Fixed(vec![
            UntypedHandle::from_index(high, version, Text::KIND),
            UntypedHandle::new(low, version, Text("low".into())),
        ]);
        let mut table = VersionTable::new();
        table.set(high, version);
        table.set(low, version);
        let pinned = PinnedTable::pin(&store, &table).ready().expect("both are published");
        drop(store);

        let ids: Vec<AssetId> = pinned.handles().iter().map(UntypedHandle::id).collect();
        assert_eq!(ids, [low, high], "one handle per entry, in ascending order");
        assert_eq!(pinned.handles().len(), pinned.table().len());
        assert_eq!(pinned.get(AssetRef::<Text>::new(low)).map(|text| text.0.as_str()), Ok("low"));
        let unread =
            AssetFailure { id: high, version: Some(version), kind: ErrorKind::Unsupported };
        assert_eq!(pinned.get(AssetRef::<Text>::new(high)).err(), Some(unread));
    }

    /// A store that answers a whole table at once, as one whose lookups read a published
    /// state does, and answers no single `get`.
    struct Whole(Vec<UntypedHandle>);

    impl PublishedAssets for Whole {
        fn request(&self, _id: AssetId, _version: AssetVersion, _priority: crate::LoadPriority) {}

        fn get(&self, _id: AssetId, _version: AssetVersion) -> Readiness<UntypedHandle> {
            Readiness::Pending
        }

        fn pin_table(&self, table: &VersionTable) -> Readiness<PinnedTable> {
            PinnedTable::from_handles(table.clone(), self.0.clone())
                .map_or(Readiness::Pending, Readiness::Ready)
        }
    }

    #[test]
    fn a_table_is_pinned_through_the_store_or_built_from_its_handles() {
        let (low, high) = (AssetId::from_bits(3), AssetId::from_bits(9));
        let (one, two) = (AssetVersion::from_bits(1).unwrap(), AssetVersion::from_bits(2).unwrap());
        let handle = |id, version| UntypedHandle::from_index(id, version, Text::KIND);
        let mut table = VersionTable::new();
        table.set(low, one);
        table.set(high, two);

        let whole = Whole(vec![handle(low, one), handle(high, two)]);
        let pinned = PinnedTable::pin(&whole, &table).ready().expect("the store's whole answer");
        assert_eq!(pinned.table(), &table);

        let from = |handles: Vec<UntypedHandle>| PinnedTable::from_handles(table.clone(), handles);
        assert!(from(vec![handle(low, one), handle(high, two)]).is_some());
        assert!(from(vec![handle(high, two), handle(low, one)]).is_none(), "out of order");
        assert!(from(vec![handle(low, one)]).is_none(), "one short");
        assert!(from(vec![handle(low, one), handle(high, one)]).is_none(), "another version");
        let extra = vec![handle(low, one), handle(high, two), handle(high, two)];
        assert!(from(extra).is_none(), "one too many");
        assert!(PinnedTable::from_handles(VersionTable::new(), Vec::new()).is_some());
    }

    #[test]
    fn a_store_that_pins_another_table_fails_the_pinning() {
        let (low, high) = (AssetId::from_bits(3), AssetId::from_bits(9));
        let (one, two) = (AssetVersion::from_bits(1).unwrap(), AssetVersion::from_bits(2).unwrap());
        let handle = |id, version| UntypedHandle::from_index(id, version, Text::KIND);
        let mut asked = VersionTable::new();
        asked.set(low, one);
        asked.set(high, two);

        // Each answers a table of its own, built and checked by `from_handles`.
        let other = |handles: Vec<UntypedHandle>| AnotherTable(handles);
        let failure =
            |id, version| Some(AssetFailure { id, version, kind: ErrorKind::InvalidData });
        let pin = |store: &AnotherTable| match PinnedTable::pin(store, &asked) {
            Readiness::Failed(failure) => Some(failure),
            Readiness::Ready(_) | Readiness::Pending => None,
        };
        let at_another_version = other(vec![handle(low, one), handle(high, one)]);
        assert_eq!(pin(&at_another_version), failure(high, Some(two)));
        let one_short = other(vec![handle(high, two)]);
        assert_eq!(pin(&one_short), failure(low, Some(one)));
        let one_more = other(vec![handle(AssetId::from_bits(1), one), handle(low, one)]);
        assert_eq!(pin(&one_more), failure(AssetId::from_bits(1), None));
        let right = other(vec![handle(low, one), handle(high, two)]);
        assert!(PinnedTable::pin(&right, &asked).ready().is_some());
    }

    /// A broken store: it pins the table of its own handles, whatever it is asked.
    struct AnotherTable(Vec<UntypedHandle>);

    impl PublishedAssets for AnotherTable {
        fn request(&self, _id: AssetId, _version: AssetVersion, _priority: crate::LoadPriority) {}

        fn get(&self, _id: AssetId, _version: AssetVersion) -> Readiness<UntypedHandle> {
            Readiness::Pending
        }

        fn pin_table(&self, _table: &VersionTable) -> Readiness<PinnedTable> {
            let mut own = VersionTable::new();
            for handle in &self.0 {
                own.set(handle.id(), handle.version());
            }
            Readiness::Ready(PinnedTable::from_handles(own, self.0.clone()).expect("its own"))
        }
    }

    #[test]
    fn handles_cross_threads_and_are_not_plain_data() {
        fn assert_shared<T: Send + Sync + Clone + 'static>() {}
        assert_shared::<AssetHandle<Text>>();
        assert_shared::<UntypedHandle>();
        assert_shared::<PinnedTable>();
    }
}
