//! The cooked height tile (`README.md`, "The tile"): one region's heights on the metre
//! lattice, the asset kind and its loader, the name a region's tile is published under,
//! the collision the tile exports and the height of that collision at a point.

use lactose_asset_api::{Asset, AssetId, AssetKind, AssetRef, Loader};
use lactose_core::{Error, ErrorKind, Result, xxh64};
use lactose_ecs::RegionId;
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::{MeshSource, MeshSurface};

use crate::clipmap;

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

/// The bits of `-0.0`, which no tile holds.
const NEGATIVE_ZERO: u32 = 0x8000_0000;

/// The name the cook publishes a region's height tile under: `regions/`, the region's ID
/// as sixteen lowercase hexadecimal digits, `.heights`;
/// `regions/000000000000002a.heights` for region 42. The one rule by which a region names
/// its tile, as `lactose_physics_api::collision_name` is for its collision: a region has
/// at most one tile, and every reader asks for [`tile_asset`] of the region.
#[must_use]
pub fn tile_name(region: RegionId) -> String {
    String::from_utf8_lossy(&name_bytes(region)).into_owned()
}

/// The asset a region's height tile is: `AssetId::from_name` of [`tile_name`]. A region
/// whose asset set does not hold it has no terrain. [`Terrain::admit`](crate::Terrain::admit)
/// finds a region's tile by this ID among the handles of its arrival, and scans for no
/// kind.
#[must_use]
pub const fn tile_asset(region: RegionId) -> AssetRef<HeightTile> {
    AssetRef::new(AssetId::from_bits(xxh64(&name_bytes(region), 0)))
}

/// The bytes of [`tile_name`]: `regions/`, sixteen lowercase hexadecimal digits, most
/// significant first, `.heights`.
const fn name_bytes(region: RegionId) -> [u8; 32] {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    const PREFIX: &[u8; 8] = b"regions/";
    const SUFFIX: &[u8; 8] = b".heights";
    let mut out = [0; 32];
    let mut index = 0;
    while index < 8 {
        out[index] = PREFIX[index];
        out[24 + index] = SUFFIX[index];
        index += 1;
    }
    index = 0;
    while index < 16 {
        out[8 + index] = DIGITS[((region.0 >> (60 - 4 * index)) & 0xf) as usize];
        index += 1;
    }
    out
}

/// An `InvalidData` error.
pub(crate) fn invalid(message: String) -> Error {
    Error::new(ErrorKind::InvalidData, message)
}

/// The first rule a sample breaks of the two both formats hold: not finite, then over
/// [`HEIGHT_MAX`] in magnitude. IEEE comparisons alone.
pub(crate) fn sample_rule(sample: f32) -> Option<&'static str> {
    if !sample.is_finite() {
        Some("is not finite")
    } else if sample > HEIGHT_MAX || sample < -HEIGHT_MAX {
        Some("is over `HEIGHT_MAX` in magnitude")
    } else {
        None
    }
}

/// Whether the lattice points from `first` to `first + length`, on one axis, lie within
/// [`COORDINATE_MAX`] either way.
pub(crate) fn within_lattice(first: i64, length: u64) -> bool {
    let bound = i64::from(COORDINATE_MAX);
    first >= -bound && first.saturating_add_unsigned(length) <= bound
}

/// The little-endian `u32` at `at`, which the caller has bounded.
pub(crate) fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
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
    let rule = if !side.is_finite() {
        "is not finite"
    } else if side.floor() != side {
        "is not a whole number of metres"
    } else if side <= Scalar::ZERO {
        "is not above zero"
    } else if side > Scalar::from_u32(SIDE_MAX) {
        "is over `SIDE_MAX`, 1024"
    } else {
        // A whole number from one to 1024, so the conversion is exact.
        let whole = side.to_i64() as u32;
        match side_rule(whole) {
            Some(rule) => rule,
            None => return Ok(whole),
        }
    };
    Err(invalid(format!("the region side {side} {rule}")))
}

/// The rule [`region_side`] holds a side to, for a side that is a whole number of metres:
/// above zero, at most [`SIDE_MAX`] and a multiple of [`clipmap::COARSEST`].
pub(crate) fn side_rule(side: u32) -> Option<&'static str> {
    if side == 0 {
        Some("is not above zero")
    } else if side > SIDE_MAX {
        Some("is over `SIDE_MAX`, 1024")
    } else if !side.is_multiple_of(clipmap::COARSEST) {
        Some("is not a multiple of `clipmap::COARSEST`, 32")
    } else {
        None
    }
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
        Self::check_head(cell, side)?;
        let count = (side as usize + 1) * (side as usize + 1);
        if samples.len() != count {
            return Err(invalid(format!(
                "a height tile of side {side} holds {count} samples, not {}",
                samples.len()
            )));
        }
        for (index, &sample) in samples.iter().enumerate() {
            let rule = if sample.to_bits() == NEGATIVE_ZERO {
                Some("is `-0.0`")
            } else {
                sample_rule(sample)
            };
            if let Some(rule) = rule {
                return Err(invalid(format!("the height tile's sample {index} {rule}")));
            }
        }
        Ok(Self { cell, side, samples })
    }

    /// The rules of the head, in their order: the side, then the cell's reach.
    fn check_head(cell: [i32; 2], side: u32) -> Result<()> {
        if side == 0 || side > SIDE_MAX {
            return Err(invalid(format!(
                "a height tile's side, {side}, is not from one to `SIDE_MAX`, 1024"
            )));
        }
        for (axis, value) in ["x", "z"].into_iter().zip(cell) {
            let first = i64::from(value) * i64::from(side);
            if !within_lattice(first, u64::from(side)) {
                return Err(invalid(format!(
                    "a height tile on cell {cell:?} of side {side} holds a sample beyond \
                     `COORDINATE_MAX` on {axis}"
                )));
            }
        }
        Ok(())
    }

    /// The region's cell: its x along the world's x, its y along the world's z.
    #[must_use]
    pub fn cell(&self) -> [i32; 2] {
        self.cell
    }

    /// The tile's side, in metres and in cells of the lattice: the region's.
    #[must_use]
    pub fn side(&self) -> u32 {
        self.side
    }

    /// The world's x and z of sample `(0, 0)`, in metres: `cell * side`, on each axis.
    #[must_use]
    pub fn origin(&self) -> [i32; 2] {
        // Inside `COORDINATE_MAX`, which `new` holds, so an `i32`.
        self.cell.map(|value| (i64::from(value) * i64::from(self.side)) as i32)
    }

    /// The samples, row by row: `(side + 1) * (side + 1)` of them, sample `(i, j)` at
    /// index `j * (side + 1) + i`.
    #[must_use]
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    /// The sample at the world's lattice point `(x, z)`, in metres, or `None` for a
    /// point outside the tile's square. A point on the tile's edge is inside it.
    #[must_use]
    pub fn at(&self, x: i32, z: i32) -> Option<f32> {
        let [ox, oz] = self.origin();
        let side = i64::from(self.side);
        let i = i64::from(x) - i64::from(ox);
        let j = i64::from(z) - i64::from(oz);
        if !(0..=side).contains(&i) || !(0..=side).contains(&j) {
            return None;
        }
        Some(self.samples[(j * (side + 1) + i) as usize])
    }

    /// The length of the cooked form of a tile of side `side`:
    /// `HEAD_BYTES + 4 * (side + 1) * (side + 1)`.
    #[must_use]
    pub const fn cooked_len(side: u32) -> u64 {
        // No side a tile has comes near the bound; beyond `u64` the answer saturates.
        let row = side as u64 + 1;
        row.saturating_mul(row).saturating_mul(4).saturating_add(Self::HEAD_BYTES as u64)
    }

    /// The cooked bytes of the tile: what the cook's terrain part writes. Integers and
    /// each sample's bits, little-endian, nothing computed, so equal tiles give equal
    /// bytes on every host and [`decode`](Self::decode) reads every byte string this
    /// returns.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(Self::cooked_len(self.side) as usize);
        bytes.extend_from_slice(&<Self as Asset>::FORMAT_VERSION.to_le_bytes());
        bytes.extend_from_slice(&self.side.to_le_bytes());
        bytes.extend_from_slice(&self.cell[0].to_le_bytes());
        bytes.extend_from_slice(&self.cell[1].to_le_bytes());
        for sample in &self.samples {
            bytes.extend_from_slice(&sample.to_bits().to_le_bytes());
        }
        bytes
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
        if bytes.len() < Self::HEAD_BYTES {
            return Err(invalid(format!(
                "a cooked height tile of {} bytes ends inside its head of {}",
                bytes.len(),
                Self::HEAD_BYTES
            )));
        }
        let version = word(bytes, 0);
        if version != <Self as Asset>::FORMAT_VERSION {
            return Err(Error::new(
                ErrorKind::VersionMismatch,
                format!(
                    "a cooked height tile of format version {version}, not {}",
                    <Self as Asset>::FORMAT_VERSION
                ),
            ));
        }
        let side = word(bytes, 4);
        let cell = [word(bytes, 8) as i32, word(bytes, 12) as i32];
        Self::check_head(cell, side)?;
        let expected = Self::cooked_len(side);
        if bytes.len() as u64 != expected {
            return Err(invalid(format!(
                "a cooked height tile of side {side} is {expected} bytes, not {}",
                bytes.len()
            )));
        }
        let samples = bytes[Self::HEAD_BYTES..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&chunk| f32::from_bits(u32::from_le_bytes(chunk)))
            .collect();
        Self::new(cell, side, samples)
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
        let row = self.side + 1;
        let [ox, oz] = self.origin();
        let mut vertices = Vec::with_capacity(self.samples.len());
        for j in 0..row {
            for i in 0..row {
                vertices.push(Vec3::new(
                    Scalar::from_i64(i64::from(ox) + i64::from(i)),
                    Scalar::from_f32(self.samples[(j * row + i) as usize]),
                    Scalar::from_i64(i64::from(oz) + i64::from(j)),
                ));
            }
        }
        let mut triangles = Vec::with_capacity(2 * (self.side * self.side) as usize);
        for j in 0..self.side {
            for i in 0..self.side {
                let v00 = j * row + i;
                let v10 = v00 + 1;
                let v01 = v00 + row;
                let v11 = v01 + 1;
                triangles.push([v00, v11, v10]);
                triangles.push([v00, v01, v11]);
            }
        }
        MeshSource { vertices, triangles, surface: MeshSurface::default() }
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
        let [ox, oz] = self.origin();
        let side = Scalar::from_u32(self.side);
        let u = x - Scalar::from_i32(ox);
        let v = z - Scalar::from_i32(oz);
        // A NaN fails both comparisons, and is outside.
        let inside = |w: Scalar| w >= Scalar::ZERO && w <= side;
        if !inside(u) || !inside(v) {
            return None;
        }
        let last = i64::from(self.side) - 1;
        let i = u.floor().to_i64().min(last);
        let j = v.floor().to_i64().min(last);
        let fx = u - Scalar::from_i64(i);
        let fz = v - Scalar::from_i64(j);
        let row = i64::from(self.side) + 1;
        let sample =
            |di: i64, dj: i64| Scalar::from_f32(self.samples[((j + dj) * row + i + di) as usize]);
        let (h00, h11) = (sample(0, 0), sample(1, 1));
        // Left to right, one operation at a time: Rust fuses no multiply with an add.
        Some(if fx >= fz {
            (Scalar::ONE - fx) * h00 + (fx - fz) * sample(1, 0) + fz * h11
        } else {
            (Scalar::ONE - fz) * h00 + (fz - fx) * sample(0, 1) + fx * h11
        })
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
        let tile = HeightTile::decode(bytes)?;
        if !dependencies.is_empty() {
            return Err(invalid(format!(
                "a height tile names no other asset, and this one names {}",
                dependencies.len()
            )));
        }
        Ok(tile)
    }
}
