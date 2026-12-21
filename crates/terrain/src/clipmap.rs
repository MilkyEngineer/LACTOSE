//! The clipmap, as the host states it (`README.md`, "The clipmap"): the mesh the
//! terrain's one draw is, vertex by vertex, as a function of the latched camera and of
//! nothing else. The vertex stage is a transcription of these functions, and the
//! reference a drawn terrain is compared with is these functions and the cooked tiles
//! (`README.md`, "The reference").
//!
//! Every function here is integer arithmetic on the metre lattice, but
//! [`relative`], which is the one place a lattice point becomes a float.

use lactose_math::render::RenderPosition;

/// The levels: six. Level `l` has a spacing of `2^l` metres, so level zero is the cooked
/// lattice's and the collision's ([`SPACING`](crate::SPACING)) and the coarsest is
/// [`COARSEST`].
pub const LEVELS: u32 = 6;

/// The cells along each side of a level's square: 128, so a level holds `RING * RING`
/// quads and `RING + 1` lattice points a side, and reaches `RING / 2` of its cells from
/// its centre: 64 m at level zero, 2048 m at the coarsest.
pub const RING: u32 = 128;

/// The coarsest level's spacing in metres: `2^(LEVELS - 1)`, 32. A region's side is a
/// multiple of it ([`region_side`](crate::region_side)), so every quad of every level
/// lies in one region and reads one tile.
pub const COARSEST: u32 = 1 << (LEVELS - 1);

/// The quads of the mesh, every level's: `RING * RING * LEVELS`, 98,304.
pub const QUADS: u32 = RING * RING * LEVELS;

/// The vertices of the terrain's one draw, six for each quad: 589,824. The draw is
/// `draw(0..VERTICES, 0..1)`, and a vertex is told from its index alone ([`vertex`]).
pub const VERTICES: u32 = 6 * QUADS;

/// The edge of a render cell in metres, as an integer: `RenderPosition::CELL_SIZE`, which
/// `src/lib.rs` asserts.
pub const CELL: i32 = 64;

/// The farthest cell, on x and on z, a camera draws a terrain from: 2^24 either way.
/// With [`EYE_MAX`] it keeps every lattice point of the mesh inside an `i32` and every
/// distance from the camera's cell exact in an `f32`.
pub const CELL_MAX: i32 = 1 << 24;

/// The farthest the eye is from the centre of the camera's cell, on x and on z, for a
/// terrain to be drawn: 2^20 metres either way.
pub const EYE_MAX: f32 = 1_048_576.0;

/// The lattice point the clipmap is centred on, its x and z in metres, for a camera
/// whose eye is at `eye`; or `None` for a camera no terrain is drawn from.
///
/// `eye` is the eye in render space as the latched view holds it: `cell` is the camera's
/// cell (`ViewData::camera.cell`, the pivot's) and `offset` the eye's distance from that
/// cell's centre (`ViewData::eye`), which is not held to half a cell. On each of x and z
/// the centre is `cell * CELL + floor(offset)`. The y is not read: the mesh does not
/// depend on the eye's height.
///
/// `None` where `cell` is beyond [`CELL_MAX`] on x or z either way, or `offset` is not
/// finite or beyond [`EYE_MAX`] on x or z either way: the vertex stage then writes every
/// vertex outside the clip volume.
///
/// This is the one way a position reaches the clipmap, and it takes the render-space
/// type alone (architecture section 12.4). The vertex stage computes it from the camera
/// buffer the frame latched, so the centre is the latched camera's and the late latch
/// moves nothing after it is chosen (`README.md`, "The centre").
#[must_use]
pub fn centre(eye: RenderPosition) -> Option<[i32; 2]> {
    let mut centre = [0; 2];
    for (at, axis) in [0, 2].into_iter().enumerate() {
        let cell = eye.cell[axis];
        let offset = eye.offset[axis];
        if !(-CELL_MAX..=CELL_MAX).contains(&cell) {
            return None;
        }
        // A NaN fails the comparison.
        if !offset.is_finite() || !(-EYE_MAX..=EYE_MAX).contains(&offset) {
            return None;
        }
        // At most 2^30 + 2^20 in magnitude (`src/lib.rs`), so an `i32`; the floor of an
        // `f32` of at most 2^20 is exact and converts exactly.
        centre[at] = cell * CELL + offset.floor() as i32;
    }
    Some(centre)
}

/// The lattice point of a level's corner of least x and z, for a clipmap centred on
/// `centre`: on each axis `(centre & !(2^(level + 1) - 1)) - (RING / 2) * 2^level`, the
/// centre snapped down to the next coarser lattice and stepped back half the level's
/// side. So a level's square lies on the lattice of the level above it, and inside that
/// level's square with at least 31 of that level's cells to spare on each side.
///
/// # Panics
///
/// Where `level` is not below [`LEVELS`].
#[must_use]
pub fn origin(centre: [i32; 2], level: u32) -> [i32; 2] {
    assert!(level < LEVELS, "level {level} is not below `LEVELS`");
    let snap = !((2 << level) - 1);
    let back = (RING as i32 / 2) << level;
    // Wrapping, as the vertex stage's 32-bit arithmetic does; a centre `centre` gives
    // never wraps.
    centre.map(|axis| (axis & snap).wrapping_sub(back))
}

/// The cell of a region grid of `side` metres that holds a lattice point: on each axis
/// `floor(point / side)`, the division an integer one that rounds down
/// (`i32::div_euclid`). The rule a scene source's placements are sorted by, on the
/// lattice.
///
/// # Panics
///
/// Where `side` is zero.
#[must_use]
pub fn cell_of(point: [i32; 2], side: u32) -> [i32; 2] {
    assert!(side != 0, "a region side of zero");
    // `|point| / side` is at most `|point|`, so an `i32`.
    point.map(|axis| i64::from(axis).div_euclid(i64::from(side)) as i32)
}

/// One vertex of the terrain's draw.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ClipVertex {
    /// The vertex's level, below [`LEVELS`].
    pub level: u32,
    /// The lattice point of its quad's corner of least x and z. The quad's tile is the
    /// tile of the region at [`cell_of`] this point, and every vertex of the quad takes
    /// its height from that tile.
    pub quad: [i32; 2],
    /// The lattice point the vertex is drawn at, after the stitch: its x and z in
    /// metres. Its height is the sample at this point of the quad's tile, which always
    /// holds it.
    pub point: [i32; 2],
}

/// Vertex `vertex` of the draw, for a clipmap centred on `centre`; or `None` for a vertex
/// of a quad the next finer level covers, which the vertex stage writes outside the clip
/// volume.
///
/// - **The index.** Quad `vertex / 6`, corner `vertex % 6`. The quad's level is
///   `quad / (RING * RING)`, and within the level its row along z is
///   `(quad % (RING * RING)) / RING` and its column along x is `quad % RING`. With the
///   quad's four corners named as `HeightTile::collision` names a cell's, the six corners
///   are `[v00, v11, v10, v00, v01, v11]`: the collision's two triangles, its diagonal
///   and its winding. Vertices `3k`, `3k + 1` and `3k + 2` are triangle `k`.
/// - **The point.** Corner `(i, j)` of a level's grid, each from zero to [`RING`], is at
///   `origin(centre, level) + (i, j) * 2^level`.
/// - **Covered quads.** A quad of a level above zero is dropped where it lies inside the
///   square of the level below it, edges included. That square lies on this level's
///   lattice, so a quad is inside it or outside it and none is cut.
/// - **The stitch.** On every level but the coarsest, a corner on the level's outer edge
///   whose index along that edge is odd is drawn at the corner one below it along the
///   edge, point and height: with `i` zero or `RING` and `j` odd, at `(i, j - 1)`; with
///   `j` zero or `RING` and `i` odd, at `(i - 1, j)`. The edge of a level is then the
///   edge of the coarser quads around it, vertex for vertex: the quads along it are drawn
///   as wider triangles and some of no area, which cover the same ground, and every
///   triangle with an area keeps a normal whose y is positive. The stitched point is in
///   the quad's own region, so its height is in the quad's tile.
///
/// A triangle is drawn where its quad is not dropped and the quad's region has a tile on
/// the device. Its three vertices are then functions of their lattice points and of
/// samples alone, so two triangles that share a point share the vertex, bit for bit, and
/// the mesh has no crack: inside a level, across the stitch, and across a region's edge,
/// where both tiles hold the same sample.
///
/// # Panics
///
/// Where `vertex` is not below [`VERTICES`].
#[must_use]
pub fn vertex(centre: [i32; 2], vertex: u32) -> Option<ClipVertex> {
    assert!(vertex < VERTICES, "vertex {vertex} is not below `VERTICES`");
    // The six corners of a quad, as `(di, dj)`: `[v00, v11, v10, v00, v01, v11]`.
    const CORNERS: [[u32; 2]; 6] = [[0, 0], [1, 1], [1, 0], [0, 0], [0, 1], [1, 1]];
    let quad = vertex / 6;
    let [di, dj] = CORNERS[(vertex % 6) as usize];
    let level = quad / (RING * RING);
    let row = (quad % (RING * RING)) / RING;
    let column = quad % RING;
    let base = origin(centre, level);
    if level > 0 {
        // The finer level's square, in this level's cells from this level's origin: it
        // lies on this lattice, so the division is exact.
        let finer = origin(centre, level - 1);
        let first = [0, 1].map(|axis| finer[axis].wrapping_sub(base[axis]) >> level);
        let covers = |index: u32, axis: usize| {
            let index = index as i32;
            index >= first[axis] && index < first[axis] + RING as i32 / 2
        };
        if covers(column, 0) && covers(row, 1) {
            return None;
        }
    }
    let mut i = column + di;
    let mut j = row + dj;
    if level < LEVELS - 1 {
        if (i == 0 || i == RING) && j % 2 == 1 {
            j -= 1;
        }
        if (j == 0 || j == RING) && i % 2 == 1 {
            i -= 1;
        }
    }
    let at =
        |index: [u32; 2]| [0, 1].map(|axis| base[axis].wrapping_add((index[axis] as i32) << level));
    Some(ClipVertex { level, quad: at([column, row]), point: at([i, j]) })
}

/// A vertex's position in metres from the centre of the camera's cell `cell`, as the
/// vertex stage computes it: what `CameraData::clip` is given. On x and z it is
/// `point - cell * CELL` as integers, wrapping, then converted, which is exact for every
/// vertex of a clipmap [`centre`] gives; on y it is `height - cell[1] as f32 * 64.0`, in
/// `f32`.
#[must_use]
pub fn relative(point: [i32; 2], height: f32, cell: [i32; 3]) -> [f32; 3] {
    let across = |axis: i32, cell: i32| axis.wrapping_sub(cell.wrapping_mul(CELL)) as f32;
    [across(point[0], cell[0]), height - cell[1] as f32 * CELL as f32, across(point[1], cell[2])]
}
