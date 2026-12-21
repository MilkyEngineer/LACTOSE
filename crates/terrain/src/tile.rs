//! The cooked height tile (`README.md`, "The tile"): one region's heights on the metre
//! lattice, the asset kind and its loader, the name a region's tile is published under,
//! the collision the tile exports and the height of that collision at a point.

use lactose_asset_api::{Asset, AssetId, AssetKind, AssetRef, Loader};
use lactose_core::Result;
use lactose_ecs::RegionId;
use lactose_math::Scalar;
use lactose_physics_api::MeshSource;

/// The distance between neighbouring samples along x and along z, in metres: one. It is
/// the cooked lattice's, the collision export's and the clipmap's finest level's, and it
/// is not a parameter: a sample's index is its distance from the tile's origin in metres,
/// and every rule of the crate is written in those integers. Another spacing is another
/// `FORMAT_VERSION` (`README.md`, "The spacing").
pub const SPACING: u32 = 1;

/// The longest side a tile has, in metres and in cells of the lattice: 1024, which bounds
/// a tile at 1025 by 1025 samples.
pub const SIDE_MAX: u32 = 1024;

/// The largest magnitude a sample has, in metres: 16,384. At it neighbouring `f32` values
/// are 2^-10 m apart, under a millimetre, so every height the format holds is exact to
/// that or finer.
pub const HEIGHT_MAX: f32 = 16_384.0;

/// The bound of the lattice, in metres: no sample of a tile is at an x or a z beyond it
/// either way, 2^30. Inside it every sum the crate takes of a lattice point and a
/// clipmap's reach is an `i32` (`README.md`, "The lattice").
pub const COORDINATE_MAX: i32 = 1 << 30;

/// The name the cook publishes a region's height tile under: `regions/`, the region's ID
/// as sixteen lowercase hexadecimal digits, `.heights`;
/// `regions/000000000000002a.heights` for region 42. The one rule by which a region names
/// its tile, as `lactose_physics_api::collision_name` is for its collision: a region has
/// at most one tile, and every reader asks for [`tile_asset`] of the region.
#[must_use]
pub fn tile_name(region: RegionId) -> String {
    todo!()
}

/// The asset a region's height tile is: `AssetId::from_name` of [`tile_name`]. A region
/// whose asset set does not hold it has no terrain. [`Terrain::admit`](crate::Terrain::admit)
/// finds a region's tile by this ID among the handles of its arrival, and scans for no
/// kind.
#[must_use]
pub const fn tile_asset(region: RegionId) -> AssetRef<HeightTile> {
    todo!()
}

/// A region's side as the terrain takes it: `side`, the scene's, as a whole number of
/// metres. The one statement of which sides a terrain can lie under, called by the cook's
/// two terrain parts with `Region::side`; [`HeightSource`](crate::HeightSource)'s cut and
/// [`Terrain::new`](crate::Terrain::new) hold the same rule to the `u32` they are given.
///
/// # Errors
///
/// `ErrorKind::InvalidData`, naming the side and the rule, for a side that is not finite,
/// not a whole number, not above zero, over [`SIDE_MAX`], or not a multiple of
/// [`clipmap::COARSEST`](crate::clipmap::COARSEST): a quad of the clipmap's coarsest
/// level then lies in one region, and reads one tile.
pub fn region_side(side: Scalar) -> Result<u32> {
    todo!()
}

/// One region's heights: a square of `side + 1` by `side + 1` samples on the metre
/// lattice, from the region's corner of least x and z to the corner of greatest, both
/// edges included. A value of this type is valid: [`new`](Self::new) and
/// [`decode`](Self::decode) are the only ways to one, and each holds the rules below.
///
/// - The tile is its region's: it lies on the region's cell, whose x is along the
///   world's x and whose y is along the world's z, as a scene source's `cell` is, and its
///   side is the region's. Sample `(i, j)` is at the world's `x = cell[0] * side + i` and
///   `z = cell[1] * side + j`, in metres, and is the height there: the world's y.
/// - The samples are stored row by row, `j` outer and `i` inner: sample `(i, j)` is at
///   index `j * (side + 1) + i`.
/// - A sample is an `f32` in metres, finite, at most [`HEIGHT_MAX`] in magnitude, and
///   never `-0.0`.
/// - `side` is at least one and at most [`SIDE_MAX`], and no sample's x or z is beyond
///   [`COORDINATE_MAX`] either way.
/// - A tile holds heights and nothing else: no normal, no material and no hole.
///
/// The samples on an edge two regions share are in both regions' tiles, and equal bit
/// for bit where both were cut from one [`HeightSource`](crate::HeightSource). The cooked
/// byte form, `FORMAT_VERSION` one, is this crate's both ways
/// ([`encode`](Self::encode), [`decode`](Self::decode)); `README.md`, "The tile", states
/// it field by field.
#[derive(Clone, PartialEq, Debug)]
pub struct HeightTile {
    cell: [i32; 2],
    side: u32,
    samples: Vec<f32>,
}

impl Asset for HeightTile {
    const KIND: AssetKind = AssetKind::from_name("terrain::height_tile");
    const FORMAT_VERSION: u32 = 1;
}

impl HeightTile {
    /// The bytes of the cooked form's head, before the first sample: the format version
    /// (0), the side (4) and the cell's two integers (8, 12), each four bytes,
    /// little-endian.
    pub const HEAD_BYTES: usize = 16;

    /// A tile of `samples` on `cell`, of side `side`.
    ///
    /// # Errors
    ///
    /// `ErrorKind::InvalidData`, the first of these the answer: a side of zero or over
    /// [`SIDE_MAX`]; a cell whose tile would hold a sample beyond [`COORDINATE_MAX`];
    /// a sample count other than `(side + 1) * (side + 1)`; then, in sample order and
    /// naming the sample's index, a sample that is not finite, that is `-0.0`, or that
    /// is over [`HEIGHT_MAX`] in magnitude. Every test is an integer or an IEEE
    /// comparison, or a comparison of a sample's bits, and nothing is computed, so the
    /// answer is the same on every host.
    pub fn new(cell: [i32; 2], side: u32, samples: Vec<f32>) -> Result<Self> {
        todo!()
    }

    /// The region's cell: its x along the world's x, its y along the world's z.
    #[must_use]
    pub fn cell(&self) -> [i32; 2] {
        todo!()
    }

    /// The tile's side, in metres and in cells of the lattice: the region's.
    #[must_use]
    pub fn side(&self) -> u32 {
        todo!()
    }

    /// The world's x and z of sample `(0, 0)`, in metres: `cell * side`, on each axis.
    #[must_use]
    pub fn origin(&self) -> [i32; 2] {
        todo!()
    }

    /// The samples, row by row: `(side + 1) * (side + 1)` of them, sample `(i, j)` at
    /// index `j * (side + 1) + i`.
    #[must_use]
    pub fn samples(&self) -> &[f32] {
        todo!()
    }

    /// The sample at the world's lattice point `(x, z)`, in metres, or `None` for a
    /// point outside the tile's square. A point on the tile's edge is inside it.
    #[must_use]
    pub fn at(&self, x: i32, z: i32) -> Option<f32> {
        todo!()
    }

    /// The length of the cooked form of a tile of side `side`:
    /// `HEAD_BYTES + 4 * (side + 1) * (side + 1)`.
    #[must_use]
    pub const fn cooked_len(side: u32) -> u64 {
        todo!()
    }

    /// The cooked bytes of the tile: what the cook's terrain part writes. Integers and
    /// each sample's bits, little-endian, nothing computed, so equal tiles give equal
    /// bytes on every host and [`decode`](Self::decode) reads every byte string this
    /// returns.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        todo!()
    }

    /// The tile `bytes` hold: the reverse of [`encode`](Self::encode), bit for bit.
    ///
    /// # Errors
    ///
    /// `ErrorKind::VersionMismatch` for another format version. `ErrorKind::InvalidData`
    /// for bytes that end inside the head, for a length that is not
    /// [`cooked_len`](Self::cooked_len) of the side the head states, refused before
    /// anything is allocated for the samples, and for whatever [`new`](Self::new)
    /// refuses. No value this returns holds a `-0.0`.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        todo!()
    }

    /// The collision the tile exports: one piece of its region's `CollisionMesh` (D174),
    /// which the cook's terrain part hands the collision's assembly after the scenery's.
    /// `README.md`, "The collision export", is the full statement.
    ///
    /// - **Vertices.** One for each sample, in the samples' order: vertex
    ///   `j * (side + 1) + i` is `(cell[0] * side + i, h, cell[1] * side + j)`, where
    ///   `h` is sample `(i, j)`. Every component is an integer or an `f32` widened to the
    ///   build's `Scalar`, each exact, so the vertices are the same bits on every host and
    ///   the collision's heights are the tile's.
    /// - **Triangles.** Two for each cell of the lattice, `2 * side * side` in all, cell
    ///   by cell with `j` outer and `i` inner. With `v00` the vertex of sample `(i, j)`,
    ///   `v10` of `(i + 1, j)`, `v01` of `(i, j + 1)` and `v11` of `(i + 1, j + 1)`, a
    ///   cell's are `[v00, v11, v10]` and then `[v00, v01, v11]`: the diagonal from
    ///   `v00` to `v11`, and a winding whose normal, `(b - a) x (c - a)`, has a positive
    ///   y. They are the split and the winding of `lactose-physics-api`'s conformance
    ///   terrain, and the clipmap's ([`clipmap`](crate::clipmap)).
    /// - **Surface.** `MeshSurface::default()`. The scenery that stands on a terrain
    ///   carries the same, or the cook's assembly refuses the region.
    ///
    /// The mesh passes `MeshSource::validate` for every tile: its vertices are distinct
    /// in x or z, finite and far inside `f32::MAX`, and it holds at least two triangles.
    #[must_use]
    pub fn collision(&self) -> MeshSource {
        todo!()
    }

    /// The height of the exported collision's surface at the world's `(x, z)`, in
    /// metres, or `None` for a point outside the tile's square, a NaN among them. What a
    /// test asserts a body's height against (criterion 5(a)); nothing a world runs
    /// reads it.
    ///
    /// With `u = x - origin[0]` and `v = z - origin[1]`, the point is inside where both
    /// are at least zero and at most `side`. Its cell is `i = min(floor(u), side - 1)`
    /// and `j = min(floor(v), side - 1)`, and its place in the cell `fx = u - i` and
    /// `fz = v - j`. With `h00`, `h10`, `h01` and `h11` the cell's four samples widened,
    /// named as [`collision`](Self::collision) names their vertices, the answer is
    /// `(1 - fx) * h00 + (fx - fz) * h10 + fz * h11` where `fx >= fz`, the triangle
    /// `[v00, v11, v10]`, and `(1 - fz) * h00 + (fz - fx) * h01 + fx * h11` otherwise, the
    /// triangle `[v00, v01, v11]`. Each operation is one `Scalar` addition, subtraction
    /// or multiplication, in the order written, left to right, and no fused
    /// multiply-add: the answer is the same bits on every host.
    ///
    /// At every lattice point of the tile, its far edges included, the answer is the
    /// sample exactly, and along an edge two tiles share it is the same bits from either
    /// tile: the weight of each sample off the point, or off the edge, is zero. A form that
    /// adds a difference of samples to a sample is the same plane and is neither, since
    /// the difference rounds.
    #[must_use]
    pub fn height(&self, x: Scalar, z: Scalar) -> Option<Scalar> {
        todo!()
    }
}

/// The loader of [`HeightTile`]: [`HeightTile::decode`], and nothing else. It holds no
/// state, so any number of loads run at once.
#[derive(Clone, Copy, Default, Debug)]
pub struct HeightTileLoader;

impl Loader for HeightTileLoader {
    type Asset = HeightTile;

    /// [`HeightTile::decode`], then `ErrorKind::InvalidData` if `dependencies` is not
    /// empty: a tile names no other asset. Runs where the store runs loaders, and uses
    /// no float beyond the comparisons `decode` makes.
    fn load(&self, bytes: &[u8], dependencies: &[AssetId]) -> Result<HeightTile> {
        todo!()
    }
}
