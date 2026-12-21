//! Terrain: cooked height tiles, the clipmap drawn through the renderer's `RenderFeature`
//! provider trait, and the collision a tile exports (architecture sections 2, 12.4 and
//! 12.5; D184). `README.md` is the contract.
//!
//! **Status: facade.** Every signature is final and every body is `todo!()`; lane
//! `terrain-impl` writes the bodies, the two stages, the cook's parts and the heights of
//! `cargo xtask scene`.
//!
//! - [`HeightTile`] is one region's heights on the metre lattice, the asset the cook
//!   publishes under [`tile_name`]; [`HeightSource`] is the scene's heights it is cut
//!   from.
//! - [`HeightTile::collision`] is the piece a region's `CollisionMesh` takes of its
//!   terrain, and [`HeightTile::height`] the height of that piece at a point.
//! - [`Terrain`] is the provider: registered with a renderer, handed each region's
//!   arrival, and drawing the clipmap [`clipmap`] states into the geometry pass.

#![forbid(unsafe_code)]
#![allow(
    dead_code,
    unused_variables,
    reason = "facade: every body is `todo!()`, so no argument and no private field is read; \
              lane `terrain-impl` removes this with the last of them"
)]

pub mod clipmap;
mod provider;
mod records;
mod source;
mod tile;

pub use provider::{
    Terrain, TerrainDesc, TerrainMemory, TerrainPool, TerrainStats, TerrainSurface, TileStatus,
};
pub use records::{TerrainPush, TileEntry};
pub use source::{CellRect, HeightSource};
pub use tile::{
    COORDINATE_MAX, HEIGHT_MAX, HeightTile, HeightTileLoader, SIDE_MAX, SPACING, region_side,
    tile_asset, tile_name,
};

// What the contract promises at the type level, so that the implementation cannot lose it
// silently (`README.md`, "Concurrency", "Records" and "The pipeline").
const _: () = {
    use core::mem::{align_of, offset_of, size_of};

    use lactose_asset_api::{Asset, Loader};
    use lactose_math::render::RenderPosition;
    use lactose_renderer::RenderFeature;
    use lactose_rhi_api::PUSH_BYTES_MAX;

    const fn owned<T: Send + Sync + 'static>() {}
    const fn feature<T: RenderFeature>() {}
    const fn plain<T: Copy + Send + Sync>() {}
    const fn asset<T: Asset>() {}
    const fn loader<L: Loader<Asset = HeightTile>>() {}

    // The provider is boxed into a renderer, which is handed between the render side's
    // jobs, and its `geometry` and recorders are called through `&self` from the
    // declaring job and the recording jobs.
    owned::<Terrain>();
    feature::<Terrain>();
    // What crosses to a budget, a report or a test by value.
    plain::<TerrainDesc<'static>>();
    plain::<TerrainSurface>();
    plain::<TerrainMemory>();
    plain::<TerrainStats>();
    plain::<TileStatus>();
    plain::<TileEntry>();
    plain::<TerrainPush>();
    plain::<CellRect>();
    plain::<clipmap::ClipVertex>();
    // The tile is an asset a store publishes and any thread reads, and its loader one a
    // store keeps and calls from its workers, several at once.
    asset::<HeightTile>();
    loader::<HeightTileLoader>();
    owned::<HeightSource>();

    // An entry of the tile table, as the vertex stage reads it: four 4-byte words.
    assert!(size_of::<TileEntry>() == TileEntry::BYTES as usize);
    assert!(align_of::<TileEntry>() == 4);
    assert!(offset_of!(TileEntry, cell) == 0);
    assert!(offset_of!(TileEntry, first) == 8);
    assert!(offset_of!(TileEntry, reserved) == 12);
    // A cooked tile's head is as long as an entry: a staging slot is an entry and the
    // samples, as the cooked form is its head and the samples.
    assert!(HeightTile::HEAD_BYTES == TileEntry::BYTES as usize);

    // The push block: two addresses, then the tail the recorder pushes as bytes.
    assert!(size_of::<TerrainPush>() == TerrainPush::BYTES as usize);
    assert!(offset_of!(TerrainPush, view) == 0);
    assert!(offset_of!(TerrainPush, tiles) == 8);
    assert!(offset_of!(TerrainPush, base_colour) == TerrainPush::TAIL as usize);
    assert!(offset_of!(TerrainPush, roughness) == 28);
    assert!(offset_of!(TerrainPush, side) == 32);
    assert!(offset_of!(TerrainPush, table) == 36);
    assert!(TerrainPush::BYTES <= PUSH_BYTES_MAX);

    // The pipeline budget of architecture section 12.5 (D119): 96 at startup. A renderer
    // with the lighting and every stage of the scene holds 59 of them before a provider's
    // (`crates/renderer/README.md`, "The count against the budget"), and neither number
    // is a constant of that crate.
    const BUDGET: u32 = 96;
    const RENDERER: u32 = 59;
    assert!(RENDERER + Terrain::PIPELINES <= BUDGET);
    assert!(Terrain::HEAP_SLOTS == 0);

    // The clipmap's numbers, which the stages are written to.
    assert!(clipmap::COARSEST == 32);
    assert!(clipmap::VERTICES == 589_824);
    assert!(clipmap::RING.is_multiple_of(4));
    assert!(SPACING == 1);
    assert!(SIDE_MAX.is_multiple_of(clipmap::COARSEST));
    // The render cell is the host's, as an integer of metres.
    assert!(RenderPosition::CELL_SIZE == clipmap::CELL as f32);

    // The lattice is an `i32` everywhere a clipmap reaches (`README.md`, "The lattice"):
    // a centre is at most `CELL_MAX` cells and `EYE_MAX` metres out, a level's origin is
    // snapped down by less than two of its cells and stepped back half its side, and its
    // far edge is a side beyond its origin.
    let centre = clipmap::CELL_MAX as i64 * clipmap::CELL as i64 + clipmap::EYE_MAX as i64;
    let reach = (clipmap::RING as i64 + 2) * clipmap::COARSEST as i64;
    assert!(clipmap::CELL_MAX as i64 * clipmap::CELL as i64 == COORDINATE_MAX as i64);
    assert!(centre + reach < i32::MAX as i64);
    // And a vertex's distance from the camera's cell on x and z is a whole number an
    // `f32` holds exactly.
    assert!(clipmap::EYE_MAX as i64 + reach < 1 << 24);

    // `Terrain::new` refuses a tiles buffer of 4 GiB or more, so that every word index is
    // below 2^30 and its byte offset a `u32`; the widest table and one tile of the longest
    // side are far inside that, and `TileEntry::EMPTY` far outside it.
    let table = 4 * Terrain::TABLE_MAX as u64 * Terrain::TABLE_MAX as u64;
    let tile = (SIDE_MAX as u64 + 1) * (SIDE_MAX as u64 + 1);
    assert!(table + tile < 1 << 30);
    assert!(TileEntry::EMPTY as u64 >= 1 << 30);
};
