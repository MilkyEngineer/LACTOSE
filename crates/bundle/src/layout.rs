//! The cooked region layout (architecture section 14; D175): which regions a cooked world
//! has, and for each its atlas cell, its seed and the content hash of its current baseline.
//!
//! **Status: facade.** The signatures and the rules are final. The bodies that read or write
//! the document are `todo!()` until the lane `cook-region`, which owes them with the golden
//! bytes of `tests/format.rs`; the accessors run.

#![allow(
    dead_code,
    unused_variables,
    reason = "facade: the layout's codec is `todo!()` until `cook-region` (D175), which \
              removes this with the last of them"
)]

use lactose_asset_api::{Asset, AssetId, AssetKind, CookedAsset, Loader};
use lactose_core::Result;

use crate::LAYOUT_FORMAT_VERSION;

const MAGIC: [u8; 4] = *b"LLAY";

/// One region of a cooked world, as the layout places it.
///
/// The fields are plain integers because this crate names neither a region nor a cell
/// (`README.md`): `region` is the bits of `lactose_ecs::RegionId`, and `x` and `y` are
/// `lactose_sim::RegionCell`'s. `lactose_sim::RegionAtlas::from_layout` is the one reading
/// of them as those types.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct LayoutEntry {
    /// The region.
    pub region: u64,
    /// The region's atlas cell, first axis.
    pub x: i32,
    /// The region's atlas cell, second axis.
    pub y: i32,
    /// The seed the region is created with when it loads in its cooked state. A region
    /// that loads from saved records takes the seed its records carry, so the streams a
    /// save drew from go on after a re-cook that gave the region another seed.
    pub seed: u64,
    /// `Baseline::content_hash` of the region's current baseline: the one a load fetches,
    /// as `region_baseline/<hash>` (`lactose_asset::RegionBaseline`). Records made against
    /// another baseline are rebased onto this one before they load.
    pub baseline: u64,
}

/// The cooked region layout of one cooked world: its regions, each with its cell, its seed
/// and its current baseline.
///
/// A document like [`Baseline`](crate::Baseline) and [`Overlay`](crate::Overlay): immutable
/// and canonical, with the shared frame and a format version of its own
/// ([`LAYOUT_FORMAT_VERSION`]). Entries are in ascending `region` order, no region appears
/// twice and no two regions share a cell. Two regions may name one baseline: equal cooked
/// content is one asset.
///
/// A cooked world has one layout, published under the one name [`RegionLayout::NAME`]. A
/// re-cook that moves a region's baseline publishes the layout again, as a new version of
/// that one asset, beside the new baseline.
///
/// # Encoding
///
/// After the shared header (see the crate documentation), with the magic `LLAY`:
///
/// | Part | Layout |
/// |---|---|
/// | entries | `u32` count, then each entry, strictly ascending by region |
/// | entry | `u64` region, `i32` cell x, `i32` cell y, `u64` seed, `u64` baseline content hash: 32 bytes |
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RegionLayout {
    /// Strictly ascending by region.
    entries: Vec<LayoutEntry>,
    hash: u64,
}

impl RegionLayout {
    /// The declared name of a cooked world's layout. One name, since a pack set is one
    /// world: the cooker passes it to its collision check with every other name it
    /// publishes.
    pub const NAME: &'static str = "region_layout";

    /// The layout's ID: `AssetId::from_name` of [`RegionLayout::NAME`].
    pub const ID: AssetId = AssetId::from_name(Self::NAME);

    /// Builds a layout from entries given in any order.
    ///
    /// Fails with `ErrorKind::InvalidData` if a region appears twice or two regions share
    /// a cell, naming the regions, and with `ErrorKind::ResourceExhausted` if the encoding
    /// would exceed [`MAX_DOCUMENT_BYTES`](crate::MAX_DOCUMENT_BYTES). A layout of no
    /// region is a document.
    pub fn from_entries(entries: impl IntoIterator<Item = LayoutEntry>) -> Result<Self> {
        todo!("cook-region: the region layout document (D175)")
    }

    /// Every region, in ascending `region` order.
    #[must_use]
    pub fn entries(&self) -> &[LayoutEntry] {
        &self.entries
    }

    /// The entry of `region`, by binary search.
    #[must_use]
    pub fn entry(&self, region: u64) -> Option<&LayoutEntry> {
        let at = self.entries.binary_search_by_key(&region, |entry| entry.region).ok()?;
        Some(&self.entries[at])
    }

    /// The layout's content hash: the hash that ends the canonical encoding, kept from
    /// construction or decoding.
    #[must_use]
    pub fn content_hash(&self) -> u64 {
        self.hash
    }

    /// The canonical encoding. Equal layouts encode to equal bytes.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        todo!("cook-region: the region layout document (D175)")
    }

    /// Decodes and validates untrusted bytes.
    ///
    /// Fails with `ErrorKind::ResourceExhausted` for more than
    /// [`MAX_DOCUMENT_BYTES`](crate::MAX_DOCUMENT_BYTES), with `ErrorKind::VersionMismatch`
    /// for another format version, and with `ErrorKind::InvalidData` for anything that is
    /// not the canonical encoding of a layout, a region named twice and a shared cell
    /// among them. A successful decode re-encodes to exactly `bytes`. It never panics.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        todo!("cook-region: the region layout document (D175)")
    }

    /// What the cooker adds to a pack for this layout: [`RegionLayout::ID`], and
    /// [`encode`](Self::encode) as cooked bytes of this kind with no dependencies. The
    /// pair to pass to `PackBuilder::add`. A baseline is not a dependency of the layout
    /// that names it: a world reads the layout whole at start-up and fetches each
    /// baseline when its region is wanted.
    #[must_use]
    pub fn cook(&self) -> (AssetId, CookedAsset) {
        todo!("cook-region: the region layout document (D175)")
    }
}

impl Asset for RegionLayout {
    const KIND: AssetKind = AssetKind::from_name("region_layout");

    /// The format of [`RegionLayout::encode`]: [`LAYOUT_FORMAT_VERSION`], so the two
    /// cannot drift.
    const FORMAT_VERSION: u32 = LAYOUT_FORMAT_VERSION as u32;
}

/// The loader of [`RegionLayout`]: [`RegionLayout::decode`] over the cooked bytes, a pure
/// decoder. A binary that streams a world registers it with its store
/// (`lactose_app::simulation_loaders` lists it).
#[derive(Clone, Copy, Default, Debug)]
pub struct RegionLayoutLoader;

impl Loader for RegionLayoutLoader {
    type Asset = RegionLayout;

    /// Fails as [`RegionLayout::decode`] fails, and with `ErrorKind::InvalidData` if
    /// `dependencies` is not empty.
    fn load(&self, bytes: &[u8], dependencies: &[AssetId]) -> Result<RegionLayout> {
        todo!("cook-region: the region layout document (D175)")
    }
}
