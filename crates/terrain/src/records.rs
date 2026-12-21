//! The records the host and the terrain's stages agree on (`README.md`, "Records"): an
//! entry of the tile table, and the push block. Each is stated once, here; a shader
//! declares it as the same fields in the same order, in 4-byte scalars and 8-byte
//! addresses, and `src/lib.rs` holds each size and offset.

/// One entry of the tile table: which region's tile an entry holds, and where the tile's
/// samples are. The table is the first `table * table` entries of the tiles buffer, a
/// torus over the regions' cells: the entry of a region at `cell` is at
/// [`index`](Self::index).
///
/// 16 bytes, little-endian: the cell's two `i32` (0, 4), `first` (8) and four reserved
/// bytes written as zero (12).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(C)]
pub struct TileEntry {
    /// The region's cell: its x along the world's x, its y along the world's z. A stage
    /// compares it with the cell it looked up, so a region that shares the entry of
    /// another, a whole number of table widths away, is never drawn with that one's
    /// heights.
    pub cell: [i32; 2],
    /// Where the tile's first sample is in the tiles buffer, as an index of 4-byte words
    /// from the buffer's start; or [`EMPTY`](Self::EMPTY). Sample `(i, j)` is the `f32`
    /// at word `first + j * (side + 1) + i`.
    pub first: u32,
    /// Written as zero, and read by no stage.
    pub reserved: u32,
}

impl TileEntry {
    /// The bytes of an entry.
    pub const BYTES: u32 = 16;

    /// The `first` of an entry that holds no tile.
    pub const EMPTY: u32 = u32::MAX;

    /// The entry that holds no tile: what every entry of a new provider's table is, and
    /// what a release writes.
    pub const NONE: Self = Self { cell: [0, 0], first: Self::EMPTY, reserved: 0 };

    /// The index, in a table `table` entries wide, of the entry of a region at `cell`:
    /// `(cell[0] & (table - 1)) + (cell[1] & (table - 1)) * table`, the cells in two's
    /// complement. `table` is a power of two, which `Terrain::new` holds.
    #[must_use]
    pub const fn index(cell: [i32; 2], table: u32) -> u32 {
        let mask = table.wrapping_sub(1);
        (cell[0] as u32 & mask) + (cell[1] as u32 & mask) * table
    }

    /// The entry's bytes, as the tiles buffer holds them.
    #[must_use]
    pub fn to_bytes(self) -> [u8; Self::BYTES as usize] {
        let mut bytes = [0; Self::BYTES as usize];
        bytes[0..4].copy_from_slice(&self.cell[0].to_le_bytes());
        bytes[4..8].copy_from_slice(&self.cell[1].to_le_bytes());
        bytes[8..12].copy_from_slice(&self.first.to_le_bytes());
        bytes[12..16].copy_from_slice(&self.reserved.to_le_bytes());
        bytes
    }
}

/// The push block of the terrain's two stages, each of which declares it whole.
///
/// 40 bytes, little-endian. The two addresses are written by the recorder's
/// `push_address`, from the graph's ids, and the host never holds either; the rest is
/// [`tail`](Self::tail), pushed as bytes at [`TAIL`](Self::TAIL).
#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(C)]
pub struct TerrainPush {
    /// The address of the frame's camera buffer, `FeatureView::camera`: the view
    /// (`ViewData`), then the motion (`MotionView`).
    pub view: u64,
    /// The address of the tiles buffer: the table, then the tiles' samples.
    pub tiles: u64,
    /// The surface's base colour, linear ([`TerrainSurface`](crate::TerrainSurface)).
    pub base_colour: [f32; 3],
    /// The surface's perceptual roughness.
    pub roughness: f32,
    /// The regions' side, in metres.
    pub side: u32,
    /// The table's width, in entries.
    pub table: u32,
}

impl TerrainPush {
    /// The bytes of the block.
    pub const BYTES: u32 = 40;

    /// The offset of the first byte the recorder pushes as bytes: `base_colour`'s.
    pub const TAIL: u32 = 16;

    /// The block's bytes from [`TAIL`](Self::TAIL) on: the base colour, the roughness,
    /// the side and the table's width.
    #[must_use]
    pub fn tail(&self) -> [u8; (Self::BYTES - Self::TAIL) as usize] {
        let words = [
            self.base_colour[0].to_bits(),
            self.base_colour[1].to_bits(),
            self.base_colour[2].to_bits(),
            self.roughness.to_bits(),
            self.side,
            self.table,
        ];
        let mut bytes = [0; (Self::BYTES - Self::TAIL) as usize];
        for (chunk, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
            *chunk = word.to_le_bytes();
        }
        bytes
    }
}
