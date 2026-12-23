//! The count the cook's density rule refuses a region's collision by (D174; the milestone 3
//! plan's decision 5.12; `README.md`, "A region's collision", the count), with the rule's two
//! figures and the cook's bound on the same mesh's bytes. The count is beside
//! [`MeshSource::validate`] and not in it, so that the cook and the
//! solver's test in `lactose-physics-rapier` read one count and one pair of figures. Nothing a
//! world runs calls it or reads a figure: no loader, no bind, no `validate` and no `encode`.
//! It counts and refuses nothing. Its caller gives it the limit, so that it can stop at the
//! first cube over it; it reads no figure, and the refusal is the cook's.

use core::cmp::Ordering;
use core::ops::Range;

use lactose_math::{Scalar, Vec3};

use crate::collision::MeshSource;

/// The edge of the cube the cook's density rule places anywhere, in metres: 1.25, which
/// holds what a body whose box is up to 1 m across reaches on Rapier. A figure of the cook's
/// rule (D194); nothing a world runs reads it.
pub const DENSITY_EDGE: Scalar = Scalar::from_f64(1.25);

/// The most triangles' bounding boxes the cook's density rule lets a cube of edge
/// [`DENSITY_EDGE`] meet: 32, the greatest count of a flat sheet of 0.5 m cells. A figure of
/// the cook's rule (D194); nothing a world runs reads it.
pub const DENSITY_LIMIT: u32 = 32;

/// The most cooked bytes a region's collision has: 1 MiB (D194). The cook refuses a longer
/// one, and a binary sets it as
/// [`PhysicsConfig::region_collision_bytes`](crate::PhysicsConfig::region_collision_bytes),
/// so no mesh a pack holds is one a bind refuses. It holds the sheet of 1 m cells of a region
/// 128 m a side, 792,640 bytes, and about 10,000 triangles of scenery.
pub const REGION_COLLISION_BYTES: u64 = 1 << 20;

/// What [`density_count`] finds of a mesh.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DensityCount {
    /// The triangles' bounding boxes the cube at `corner` meets. Where that is at or under
    /// the limit the count was given, it is the most any cube meets. Where it is over, it is
    /// what the first cube compared over the limit meets, and another cube may meet more.
    pub boxes: u32,
    /// The low corner of that cube. At or under the limit: of the cubes the count compares
    /// that meet the most, the least by x, then y, then z. Over it: the first cube the count
    /// compares that meets more than the limit. Its coordinates are high sides of boxes, and
    /// its y may be of a box the cube does not meet. The origin for a mesh of no triangle.
    pub corner: Vec3,
}

/// Counts `mesh`'s triangles' bounding boxes as the cook's density rule does (D174):
/// whether a cube of edge `edge`, placed anywhere, meets more than `limit` of them, and
/// where.
///
/// Where no cube meets more than `limit`, the answer is the greatest number a cube meets
/// and a cube that meets it. Where one does, the count stops at the first such cube it
/// compares, and the answer is that cube and what it meets: more than `limit`, and not the
/// greatest. So `boxes` is above `limit` exactly when a cube meets more than `limit`, and a
/// `limit` of `u32::MAX` gives the greatest count of any mesh. The count reads no figure
/// and refuses nothing: the cook gives it [`DENSITY_EDGE`] and [`DENSITY_LIMIT`] and
/// refuses by the answer.
///
/// A triangle's box is closed: the least and the greatest of its vertices' components on
/// each axis. The cube is closed too: a box is in the cube whose low corner is `a` when, on
/// every axis, its high side is at or above `a` and its low side is at or below `a + edge`,
/// compared exactly and not as `a + edge` rounds. Touching counts, as parry's `intersects`
/// counts it. The count is the rule's own and has no margin: it is of every place a cube
/// can stand, and of the mesh as its vertices are written. A flat sheet laid along two
/// axes, of square cells of 2 m, 1 m or 0.5 m cut in two triangles each, counts 8, 18 and
/// 32 for [`DENSITY_EDGE`] wherever it is moved to, whether its vertices hold the offset
/// exactly or round: the cube's far side falls at least a quarter of a metre inside a cell
/// of each. A sheet of 0.25 m cells counts 98, and one of 0.125 m cells 288, where its
/// vertices are exact in binary. There the cube's far side lies on a row of cells' low
/// sides and touches it; where the vertices round, a row may stand off by the rounding, so
/// the count is that or less, and exact still.
///
/// The greatest count is reached at a cube whose low corner's coordinate on each axis is
/// the high side of a box in it, since a cube moved up an axis to the least high side of
/// the boxes it meets loses none of them. So the cubes compared come from the boxes. A box
/// is near another when, on every axis, each one's low side is at or below the other's high
/// side and `edge`, as two boxes in one cube are. For each box, in the triangles' order,
/// the cubes compared are those that hold it and whose low corner's x is its high side: by
/// y ascending, each y the high side of a box near it that meets the cube on x, and then by
/// z ascending, each z the high side of such a box that meets the cube on y too. The corner
/// the answer gives is one of these, so its y may be the high side of a box its cube does
/// not meet. At or under `limit` the answer is a function of the boxes and not of the
/// triangles' order; over it, which cube is first depends on that order.
///
/// A box's near boxes are found when it is counted and dropped before the next is, through
/// a grid of cells in levels of doubling edge, each box at the level of its size, so that
/// one large triangle among small ones is looked up as a small one is. Time grows with the
/// boxes counted and, for each, with the boxes in the grid's cells about it at each level
/// that holds a box, and with the boxes in its slab on x once for each distinct high side
/// on y among them that a cube holding it can start at: one on a flat sheet, and up to as
/// many as the slab holds on a surface whose heights differ. Triangles much longer than
/// `edge` share the cells of their level whether they are near or not, and each is compared
/// with every other there. Memory is the grid, a few entries a triangle, and one box's near
/// boxes. The count runs until the first cube over `limit`: a mesh that is dense throughout
/// stops at one of its first boxes, and a mesh at or under `limit` is counted whole. So is
/// every mesh at a `limit` of `u32::MAX`, where thousands of triangles within a few metres
/// cost by nearly the cube of their number (`README.md`, "The density count", has the
/// figures). The arithmetic is IEEE addition, subtraction, division, floor and comparison
/// of scalars, so the answer is the same on every host.
///
/// Stated for a mesh [`MeshSource::validate`] accepts, a component of `f32::MAX` among
/// them; the answer for another is unspecified, and it may panic. Panics if `edge` is not
/// above zero or not finite.
#[must_use]
pub fn density_count(mesh: &MeshSource, edge: Scalar, limit: u32) -> DensityCount {
    counted(mesh, edge, limit).0
}

/// A triangle's closed bounding box: the least and the greatest component on each axis,
/// each zero `+0.0`, so that equal places compare and order alike.
#[derive(Clone, Copy)]
struct Bounds {
    low: [Scalar; 3],
    high: [Scalar; 3],
}

impl Bounds {
    fn of(mesh: &MeshSource, triangle: [u32; 3]) -> Self {
        let [a, b, c] = triangle.map(|corner| mesh.vertices[corner as usize].to_array());
        let positive = |value: Scalar| if value == Scalar::ZERO { Scalar::ZERO } else { value };
        Self {
            low: core::array::from_fn(|d| positive(a[d].min(b[d]).min(c[d]))),
            high: core::array::from_fn(|d| positive(a[d].max(b[d]).max(c[d]))),
        }
    }

    /// Whether `self` and `other` can be in one cube of edge `edge` on axis `d`: each one's
    /// low side at or below the other's high side and `edge`.
    fn near(&self, other: &Self, d: usize, edge: Scalar) -> bool {
        at_or_below(self.low[d], other.high[d], edge)
            && at_or_below(other.low[d], self.high[d], edge)
    }

    /// Whether the box is in the cube at `a` on axis `d`.
    fn within(&self, d: usize, a: Scalar, edge: Scalar) -> bool {
        self.high[d] >= a && at_or_below(self.low[d], a, edge)
    }

    /// The least level of [`Grid`]'s whose cells' edge, `edge * 2^level`, the box's extent
    /// on every axis is within, and that edge. An extent is at most twice `f32::MAX`, so the
    /// level is below 140 and the edge finite.
    fn level(&self, edge: Scalar) -> (u32, Scalar) {
        let extent = (0..3).map(|d| self.high[d] - self.low[d]).fold(Scalar::ZERO, Scalar::max);
        let (mut level, mut size) = (0, edge);
        while extent > size {
            (level, size) = (level + 1, size + size);
        }
        (level, size)
    }
}

/// Whether `x <= a + edge` exactly. `a + edge` is rounded to `s`, and Knuth's two-sum gives
/// the rounding's error `e`, exactly, so that `a + edge` is `s + e`: `x` is at or below it
/// when it is below `s`, or equal to `s` with `e` at or above zero. A finite value never
/// overflows here, since a vertex is within `f32::MAX` of zero.
fn at_or_below(x: Scalar, a: Scalar, edge: Scalar) -> bool {
    let s = a + edge;
    if x != s {
        return x < s;
    }
    let edge_part = s - a;
    let a_part = s - edge_part;
    (a - a_part) + (edge - edge_part) >= Scalar::ZERO
}

/// The order of two finite scalars.
fn order(a: &Scalar, b: &Scalar) -> Ordering {
    a.partial_cmp(b).expect("a validated mesh's components are finite")
}

/// Whether the count `found` at `corner` is to replace `best`: more boxes, or as many at a
/// lesser corner by x, then y, then z.
fn better(found: (u32, [Scalar; 3]), best: (u32, [Scalar; 3])) -> bool {
    match found.0.cmp(&best.0) {
        Ordering::Equal => {
            let at = (0..3).map(|d| order(&found.1[d], &best.1[d])).find(|o| o.is_ne());
            at == Some(Ordering::Less)
        }
        more => more == Ordering::Greater,
    }
}

/// [`density_count`], and the work it did: each grid entry it visited while finding a box's
/// near boxes, and each box in each candidate's comparisons, a figure the tests hold against
/// a triangle's size and against where the count stops.
fn counted(mesh: &MeshSource, edge: Scalar, limit: u32) -> (DensityCount, u64) {
    assert!(edge > Scalar::ZERO && edge.is_finite(), "the cube's edge is above zero and finite");
    let boxes: Vec<Bounds> = mesh.triangles.iter().map(|&t| Bounds::of(mesh, t)).collect();
    let grid = Grid::of(&boxes, edge);
    let mut work = 0;
    let mut near = Vec::new();
    let mut best = (0, [Scalar::ZERO; 3]);
    for (index, anchor) in boxes.iter().enumerate() {
        grid.near(&boxes, index, &mut near, &mut work);
        let found = around(&boxes, anchor, &near, edge, limit, &mut work);
        if found.0 > limit {
            best = found;
            break;
        }
        if better(found, best) {
            best = found;
        }
    }
    let [x, y, z] = best.1;
    (DensityCount { boxes: best.0, corner: Vec3::new(x, y, z) }, work)
}

/// A box's entry in the [`Grid`]: its level, one cell of that level it meets, as the cell's
/// index on each axis, and the box.
#[derive(Clone, Copy)]
struct Entry {
    level: u32,
    cell: [Scalar; 3],
    index: usize,
}

/// The grid a box's near boxes are found through. Level `l` is cut in cubes of edge
/// `edge * 2^l`, and a box is entered at the least level whose edge its extent on every axis
/// is within, in each cell of that level it meets, at most three a side. A box looks, at
/// every level that holds a box, through the cells that its extent grown by `edge` on each
/// side meets, so that a large box looks down through the cells that hold a box and not
/// through every cell it covers. A cell's index is a scalar, the floor of a coordinate over
/// the level's edge, so it fits wherever a vertex does; the grid is held as one sorted list,
/// and the cells a box looks through as ranges of it, so that no index is ever stepped
/// through.
struct Grid {
    edge: Scalar,
    /// Every box's entries, by level, then cell, then box.
    entries: Vec<Entry>,
    /// Each level that holds a box: its cells' edge, and the range of its entries.
    levels: Vec<(Scalar, Range<usize>)>,
}

impl Grid {
    fn of(boxes: &[Bounds], edge: Scalar) -> Self {
        let mut entries = Vec::new();
        for (index, b) in boxes.iter().enumerate() {
            let (level, size) = b.level(edge);
            let [xs, ys, zs] = core::array::from_fn(|d| cells(b.low[d], b.high[d], size));
            for &x in &xs {
                for &y in &ys {
                    for &z in &zs {
                        entries.push(Entry { level, cell: [x, y, z], index });
                    }
                }
            }
        }
        entries.sort_unstable_by(|p, q| {
            let cells = (0..3).map(|d| order(&p.cell[d], &q.cell[d]));
            let by_cell = cells.fold(Ordering::Equal, Ordering::then);
            p.level.cmp(&q.level).then(by_cell).then(p.index.cmp(&q.index))
        });
        let mut levels = Vec::new();
        let mut rest = 0;
        while let Some(first) = entries.get(rest) {
            let end = rest + entries[rest..].partition_point(|entry| entry.level == first.level);
            levels.push((size_of(first.level, edge), rest..end));
            rest = end;
        }
        Self { edge, entries, levels }
    }

    /// Fills `near` with the boxes [`Bounds::near`] `boxes[index]` on every axis, itself among
    /// them, each once, in ascending order, adding each entry it visits to `work`.
    fn near(&self, boxes: &[Bounds], index: usize, near: &mut Vec<usize>, work: &mut u64) {
        near.clear();
        let (b, edge) = (&boxes[index], self.edge);
        // A box near this one meets its extent grown by `edge`, closed, also as the sums
        // round, since rounding is monotonic and the box's sides are scalars.
        let reach: [(Scalar, Scalar); 3] =
            core::array::from_fn(|d| (b.low[d] - edge, b.high[d] + edge));
        for (size, range) in &self.levels {
            let span = reach.map(|(from, to)| (index_of(from, *size), index_of(to, *size)));
            for x in groups(&self.entries[range.clone()], 0, span[0]) {
                for y in groups(x, 1, span[1]) {
                    for z in groups(y, 2, span[2]) {
                        for entry in z {
                            *work += 1;
                            if (0..3).all(|d| b.near(&boxes[entry.index], d, edge)) {
                                near.push(entry.index);
                            }
                        }
                    }
                }
            }
        }
        near.sort_unstable();
        near.dedup();
    }
}

/// The edge of level `level`'s cells, `edge * 2^level`.
fn size_of(level: u32, edge: Scalar) -> Scalar {
    (0..level).fold(edge, |size, _| size + size)
}

/// The index of the cell of edge `size` that `x` is in on its axis.
fn index_of(x: Scalar, size: Scalar) -> Scalar {
    (x / size).floor()
}

/// The indices of the cells of edge `size` that `[low, high]` meets on one axis, where its
/// extent is within `size`: every index from the low end's to the high end's. The quotient
/// and the floor are monotonic, so no index outside that range is met, and the extent puts
/// at most one between them, which is written only where it is a scalar of its own.
fn cells(low: Scalar, high: Scalar, size: Scalar) -> Vec<Scalar> {
    let (first, last) = (index_of(low, size), index_of(high, size));
    let between = first + Scalar::ONE;
    let mut met = vec![first];
    if first < between && between < last {
        met.push(between);
    }
    if first < last {
        met.push(last);
    }
    met
}

/// The runs of `entries`, sorted on axis `d` of their cells, whose index on that axis is
/// within `span`, each run one index.
fn groups(entries: &[Entry], d: usize, (from, to): (Scalar, Scalar)) -> Vec<&[Entry]> {
    let start = entries.partition_point(|entry| entry.cell[d] < from);
    let end = entries.partition_point(|entry| entry.cell[d] <= to);
    let mut rest = &entries[start..end];
    let mut runs = Vec::new();
    while let Some(first) = rest.first() {
        let run = rest.partition_point(|entry| entry.cell[d] <= first.cell[d]);
        runs.push(&rest[..run]);
        rest = &rest[run..];
    }
    runs
}

/// The cubes whose low corner's x is `anchor`'s high side and that hold `anchor`, among
/// `near`, the boxes near it, compared by y and then by z ascending: the first that meets
/// more than `limit` and what it meets, or, where none does, the greatest count among them
/// and where. A cube that reaches the greatest count of all holds the box whose high side
/// its x is, and its y and z are high sides of boxes in it; every box in a cube with
/// `anchor` is near it; so every candidate is here, and each count is of every box in its
/// cube.
///
/// The boxes in the cube on x are sorted once by their high side on z and once by their low
/// side, so that each y's column is read off both in order and its cubes on z are counted
/// in one pass: as `c` rises, the boxes whose high side is below `c`, and those whose low
/// side is at or below `c + edge`, only grow. The pass returns at the first cube over
/// `limit`, before the column's rest and the rest of the heights are read.
fn around(
    boxes: &[Bounds],
    anchor: &Bounds,
    near: &[usize],
    edge: Scalar,
    limit: u32,
    work: &mut u64,
) -> (u32, [Scalar; 3]) {
    let a = anchor.high[0];
    let mut by_high: Vec<&Bounds> =
        near.iter().map(|&k| &boxes[k]).filter(|k| k.within(0, a, edge)).collect();
    let mut ys: Vec<Scalar> =
        by_high.iter().map(|k| k.high[1]).filter(|&b| anchor.within(1, b, edge)).collect();
    ys.sort_unstable_by(order);
    ys.dedup();
    let mut by_low = by_high.clone();
    by_high.sort_unstable_by(|p, q| order(&p.high[2], &q.high[2]));
    by_low.sort_unstable_by(|p, q| order(&p.low[2], &q.low[2]));
    let (mut highs, mut lows) = (Vec::new(), Vec::new());
    let mut best = (0, [a, Scalar::ZERO, Scalar::ZERO]);
    for b in ys {
        highs.clear();
        lows.clear();
        highs.extend(by_high.iter().filter(|k| k.within(1, b, edge)).map(|k| k.high[2]));
        lows.extend(by_low.iter().filter(|k| k.within(1, b, edge)).map(|k| k.low[2]));
        *work += by_high.len() as u64 + highs.len() as u64;
        // A box is in the cube at `c` when its high side is at or above `c` and its low side
        // at or below `c + edge`; one whose low side is not lies wholly past `c`, so it is
        // among the first and is taken off.
        let (mut short, mut short_of_past) = (0, 0);
        let mut previous = None;
        for &c in &highs {
            if previous == Some(c) || !anchor.within(2, c, edge) {
                continue;
            }
            previous = Some(c);
            while highs[short] < c {
                short += 1;
            }
            while short_of_past < lows.len() && at_or_below(lows[short_of_past], c, edge) {
                short_of_past += 1;
            }
            let reaching = highs.len() - short;
            let past = lows.len() - short_of_past;
            let count = u32::try_from(reaching - past).unwrap_or(u32::MAX);
            if count > limit {
                return (count, [a, b, c]);
            }
            if better((count, [a, b, c]), best) {
                best = (count, [a, b, c]);
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collision::MeshSurface;

    fn at(x: f64, y: f64, z: f64) -> Vec3 {
        Vec3::new(Scalar::from_f64(x), Scalar::from_f64(y), Scalar::from_f64(z))
    }

    /// A flat sheet in the plane `y = height` of `cells` square cells a side, each `cell`
    /// metres and cut in two triangles, its corner at `(x, height, z)`: each vertex the
    /// double nearest `x + cell * i`, and so on.
    fn sheet(cell: f64, cells: u32, [x, height, z]: [f64; 3]) -> MeshSource {
        let side = cells + 1;
        let vertex = |i: u32, j: u32| at(x + cell * f64::from(i), height, z + cell * f64::from(j));
        let vertices = (0..side).flat_map(|j| (0..side).map(move |i| vertex(i, j))).collect();
        let index = |i: u32, j: u32| j * side + i;
        let triangles = (0..cells)
            .flat_map(|j| (0..cells).map(move |i| (i, j)))
            .flat_map(|(i, j)| {
                [
                    [index(i, j), index(i, j + 1), index(i + 1, j)],
                    [index(i + 1, j), index(i, j + 1), index(i + 1, j + 1)],
                ]
            })
            .collect();
        MeshSource { vertices, triangles, surface: MeshSurface::default() }
    }

    /// `mesh` in each of the three planes: as it is, its x and y swapped, and its y and z.
    fn planes(mesh: &MeshSource) -> [MeshSource; 3] {
        let swap = |order: [usize; 3]| MeshSource {
            vertices: mesh
                .vertices
                .iter()
                .map(|v| {
                    let v = v.to_array();
                    Vec3::new(v[order[0]], v[order[1]], v[order[2]])
                })
                .collect(),
            ..mesh.clone()
        };
        [swap([0, 1, 2]), swap([1, 0, 2]), swap([0, 2, 1])]
    }

    /// `count` copies of one triangle, a metre's on each side, at `corner`.
    fn equal(count: u32, [x, y, z]: [f64; 3]) -> MeshSource {
        MeshSource {
            vertices: vec![at(x, y, z), at(x + 1.0, y, z), at(x, y, z + 1.0)],
            triangles: vec![[0, 1, 2]; count as usize],
            surface: MeshSurface::default(),
        }
    }

    /// The greatest count.
    fn count(mesh: &MeshSource) -> u32 {
        mesh.validate().unwrap();
        density_count(mesh, DENSITY_EDGE, u32::MAX).boxes
    }

    /// The boxes the cube of edge `edge` at `corner` meets, box by box.
    fn in_cube(mesh: &MeshSource, corner: [Scalar; 3], edge: Scalar) -> u32 {
        let boxes = mesh.triangles.iter().map(|&t| Bounds::of(mesh, t));
        let inside = boxes.filter(|b| (0..3).all(|d| b.within(d, corner[d], edge)));
        u32::try_from(inside.count()).unwrap()
    }

    /// The next double above `x`.
    fn up(x: f64) -> f64 {
        x.next_up()
    }

    /// The 2 m, 1 m and 0.5 m sheets count as the cube does, 8, 18 and 32, moved by offsets
    /// their vertices round, in each of the three planes, and the count at the limit gives
    /// the same answer; the 0.25 m and 0.125 m sheets there count no more than on the
    /// lattice, 98 and 288 on 24 cells, and the 0.125 m sheet of 16 cells 264 at the first
    /// three offsets.
    #[test]
    fn sheets_whose_vertices_round_count_as_the_cube_does() {
        let offsets = [[0.1, 0.0, 0.3], [0.1, 0.0, 0.0], [0.3, 0.0, 0.7], [12.34, 0.0, -5.67]];
        for offset in offsets {
            for (cell, expected) in [(2.0, 8), (1.0, 18), (0.5, 32)] {
                for (plane, mesh) in planes(&sheet(cell, 24, offset)).iter().enumerate() {
                    assert_eq!(count(mesh), expected, "{cell} m at {offset:?}, plane {plane}");
                    let at_limit = density_count(mesh, DENSITY_EDGE, DENSITY_LIMIT);
                    assert_eq!(at_limit, density_count(mesh, DENSITY_EDGE, u32::MAX));
                }
            }
            for (cell, cells, expected) in [(0.25, 24, 98), (0.125, 24, 288)] {
                for (plane, mesh) in planes(&sheet(cell, cells, offset)).iter().enumerate() {
                    assert_eq!(count(mesh), expected, "{cell} m at {offset:?}, plane {plane}");
                }
            }
        }
        for offset in &offsets[..3] {
            assert_eq!(count(&sheet(0.125, 16, *offset)), 264, "16 cells at {offset:?}");
        }
    }

    /// The sheets count as the cube does, 8, 18, 32, 98 and 288, laid on the lattice of
    /// their cells and off it by offsets their vertices hold exactly, in each of the three
    /// planes.
    #[test]
    fn the_four_sheets_count_as_the_cube_does_on_the_lattice_and_off_it() {
        for (cell, expected) in [(2.0, 8), (1.0, 18), (0.5, 32), (0.25, 98), (0.125, 288)] {
            for offset in [
                [0.0, 0.0, 0.0],
                [0.125, 0.0, 0.375],
                [-3.375, 7.0, 0.0625],
                [1e5, -2.0, 99_999.812_5],
            ] {
                for (plane, mesh) in planes(&sheet(cell, 24, offset)).iter().enumerate() {
                    assert_eq!(count(mesh), expected, "{cell} m at {offset:?}, plane {plane}");
                }
            }
        }
    }

    /// A sheet turned about its normal is counted as its boxes meet the cube, not as its cells
    /// do: turned by a little over 16 degrees, its boxes are larger and its cells' corners no
    /// longer in rows, and the 2 m, 1 m, 0.5 m and 0.25 m sheets count 8, 16, 30 and 77, the
    /// cube at each corner found meeting that many.
    #[test]
    fn a_turned_sheet_counts_as_its_boxes_do() {
        let mut all = Vec::new();
        for cell in [2.0, 1.0, 0.5, 0.25] {
            let mut turned = sheet(cell, 16, [0.0, 0.0, 0.0]);
            let (sin, cos) = (Scalar::from_f64(0.28), Scalar::from_f64(0.96));
            for vertex in &mut turned.vertices {
                let [x, y, z] = vertex.to_array();
                *vertex = Vec3::new(cos * x - sin * z, y, sin * x + cos * z);
            }
            let found = density_count(&turned, DENSITY_EDGE, u32::MAX);
            assert_eq!(in_cube(&turned, found.corner.to_array(), DENSITY_EDGE), found.boxes);
            all.push(found.boxes);
        }
        assert_eq!(all, [8, 16, 30, 77]);
    }

    /// 33 equal triangles count 33, and 32 count the limit.
    #[test]
    fn equal_triangles_count_each() {
        assert_eq!(count(&equal(33, [5.0, 1.0, -2.0])), 33);
        assert_eq!(count(&equal(32, [5.0, 1.0, -2.0])), DENSITY_LIMIT);
        let found = density_count(&equal(32, [5.0, 1.0, -2.0]), DENSITY_EDGE, DENSITY_LIMIT);
        assert_eq!(found, DensityCount { boxes: 32, corner: at(6.0, 1.0, -1.0) });
    }

    /// The cube is closed: two boxes 1.25 m apart on every axis, or on one axis alone,
    /// touch one cube and count two, and two the next scalar above 1.25 m apart on any one
    /// axis count one.
    #[test]
    fn touching_boxes_count_together_and_the_far_side_is_closed() {
        // The first box is [0, 1] x [0, 0] x [0, 1]; the second [x, x + 1] x [y, y + 1] x
        // [z, z + 1].
        let pair = |[x, y, z]: [f64; 3]| {
            let mut mesh = equal(1, [0.0, 0.0, 0.0]);
            mesh.vertices.extend([at(x, y, z), at(x + 1.0, y + 1.0, z), at(x, y, z + 1.0)]);
            mesh.triangles.push([3, 4, 5]);
            mesh
        };
        assert_eq!(count(&pair([2.25, 1.25, 2.25])), 2, "1.25 m apart on every axis");
        assert_eq!(count(&pair([2.25, 0.0, 0.0])), 2, "1.25 m apart on x");
        assert_eq!(count(&pair([0.0, 1.25, 0.0])), 2, "1.25 m apart on y");
        assert_eq!(count(&pair([0.0, 0.0, 2.25])), 2, "1.25 m apart on z");
        assert_eq!(count(&pair([up(2.25), 0.0, 0.0])), 1, "past the far side on x");
        assert_eq!(count(&pair([0.0, up(1.25), 0.0])), 1, "past the far side on y");
        assert_eq!(count(&pair([0.0, 0.0, up(2.25)])), 1, "past the far side on z");
        assert_eq!(count(&pair([1.0, 0.0, 1.0])), 2, "boxes that share a corner");
    }

    /// The far side is compared exactly: where `a + edge` rounds up, a box whose low side is
    /// the rounded sum is not in the cube; where the sum is exact, a box at it is in and one
    /// at the next scalar above is not.
    #[test]
    fn the_far_side_is_compared_exactly_and_not_as_the_sum_rounds() {
        let edge = DENSITY_EDGE;
        // 2^53 + 1.25 is not a double: it rounds to 2^53 + 2, above the exact sum.
        let a = Scalar::from_f64(9_007_199_254_740_992.0);
        let s = a + edge;
        assert_eq!(s, Scalar::from_f64(9_007_199_254_740_994.0));
        assert!(!at_or_below(s, a, edge), "the rounded sum is above the exact one");
        assert!(at_or_below(a, a, edge));
        // 2^50 + 0.25 is a double, and 2^50 + 0.25 + 1.25 is exact, 2^50 + 1.5.
        // Each difference from 2^50 below is exact, so it shows what the sum holds.
        let power = 1_125_899_906_842_624.0;
        let a = Scalar::from_f64(power + 0.25);
        assert_eq!(a.to_f64() - power, 0.25, "2^50 + 0.25 is a double");
        let s = a + edge;
        assert_eq!(s.to_f64() - power, 1.5);
        assert!(at_or_below(s, a, edge), "the exact sum is at or below itself");
        assert!(!at_or_below(Scalar::from_f64(up(s.to_f64())), a, edge), "the next above is not");
        // 1 + 2^-53 rounds to 1, below the exact sum: 1 is at or below it.
        let tiny = Scalar::from_f64(1.0 / 9_007_199_254_740_992.0);
        assert!(at_or_below(Scalar::ONE, Scalar::ONE, tiny), "1 <= 1 + 2^-53 exactly");
    }

    /// The triangles in reverse order, with their corners turned, give the same greatest
    /// count at the same corner. The mesh counts 35, over the limit; at the limit each order
    /// is answered over it, by a cube that meets what it says.
    #[test]
    fn the_triangles_order_changes_nothing() {
        let mut mesh = sheet(0.5, 12, [0.375, 0.0, -0.6875]);
        mesh.vertices.extend([at(2.0, -0.2, 2.0), at(3.0, 0.4, 2.5), at(2.2, 0.1, 3.1)]);
        let last = u32::try_from(mesh.vertices.len()).unwrap();
        for _ in 0..3 {
            mesh.triangles.push([last - 3, last - 2, last - 1]);
        }
        let forward = density_count(&mesh, DENSITY_EDGE, u32::MAX);
        assert_eq!(forward.boxes, 35);
        let mut reversed = mesh.clone();
        reversed.triangles.reverse();
        for triangle in &mut reversed.triangles {
            triangle.rotate_left(1);
        }
        assert_eq!(density_count(&reversed, DENSITY_EDGE, u32::MAX), forward);
        for written in [&mesh, &reversed] {
            let found = density_count(written, DENSITY_EDGE, DENSITY_LIMIT);
            assert!(found.boxes > DENSITY_LIMIT, "{found:?}");
            assert_eq!(in_cube(written, found.corner.to_array(), DENSITY_EDGE), found.boxes);
        }
    }

    /// A component of `f32::MAX`, either sign, in a box: no sum overflows, no cell's index
    /// fails to fit, and the boxes count as anywhere else, the far side compared exactly
    /// where `a + edge` rounds to `a`; a triangle from `-f32::MAX` to `f32::MAX` meets every
    /// cube.
    #[test]
    fn a_component_of_f32_max_counts() {
        let max = f64::from(f32::MAX);
        let mut far = equal(3, [0.0, 0.0, 0.0]);
        far.vertices = vec![at(max, max, max), at(max, max, 0.0), at(max, 0.0, max)];
        assert_eq!(count(&far), 3);
        let found = density_count(&far, DENSITY_EDGE, u32::MAX);
        assert_eq!(found.corner, at(max, max, max));
        // A box whose low side on x is `f32::MAX` and whose others span every scalar a
        // vertex may hold.
        let first = u32::try_from(far.vertices.len()).unwrap();
        far.vertices.extend([at(max, max, max), at(max, max, -max), at(max, -max, max)]);
        far.triangles.push([first, first + 1, first + 2]);
        assert_eq!(count(&far), 4);
        let mut mesh = sheet(0.5, 8, [0.0, 0.0, 0.0]);
        let first = u32::try_from(mesh.vertices.len()).unwrap();
        mesh.vertices.extend([at(-max, -max, -max), at(max, max, max), at(max, -max, 0.0)]);
        mesh.triangles.push([first, first + 1, first + 2]);
        assert_eq!(count(&mesh), 33);
        let mut both = far.clone();
        let first = u32::try_from(both.vertices.len()).unwrap();
        both.vertices.extend([at(-max, -max, -max), at(max, max, max), at(max, -max, 0.0)]);
        both.triangles.push([first, first + 1, first + 2]);
        assert_eq!(count(&both), 5);
        both.vertices.extend([at(-max, -max, -max), at(-max, -max, 0.0), at(-max, 0.0, -max)]);
        both.triangles.push([first + 3, first + 4, first + 5]);
        assert_eq!(count(&both), 5, "the far corner's boxes and the near one's share no cube");
    }

    /// One triangle 4 km across, beside a sheet and in its plane, is counted with the work
    /// of one 4 m across, where a count that visits each cell its box covers would visit
    /// millions: the grid looks a large box up as it does a small one. Counted whole.
    #[test]
    fn one_triangle_4_km_across_is_counted_in_the_time_of_a_few() {
        let whole = |mesh: &MeshSource| counted(mesh, DENSITY_EDGE, u32::MAX);
        let alone = sheet(0.5, 16, [0.0, 0.0, 0.0]);
        let (found, work) = whole(&alone);
        assert_eq!(found.boxes, 32);
        let with = |mut mesh: MeshSource, across: f64, y: f64| {
            let first = u32::try_from(mesh.vertices.len()).unwrap();
            let half = across / 2.0;
            mesh.vertices.extend([at(-half, y, -half), at(half, y, -half), at(-half, y, half)]);
            mesh.triangles.push([first, first + 1, first + 2]);
            mesh
        };
        let (beside, beside_work) = whole(&with(alone.clone(), 4000.0, -10.0));
        assert_eq!(beside.boxes, 32, "a floor 10 m below meets no cube the sheet does");
        let (under, under_work) = whole(&with(alone.clone(), 4000.0, 0.0));
        assert_eq!(under.boxes, 33, "a floor in the sheet's plane meets every cube");
        let (_, small_beside) = whole(&with(alone.clone(), 4.0, -10.0));
        let (_, small_under) = whole(&with(alone.clone(), 4.0, 0.0));
        assert!(beside_work <= small_beside + 4 * 512, "{beside_work} against {small_beside}");
        assert!(beside_work <= 2 * work, "{beside_work} against the sheet's {work}");
        assert!(under_work <= 3 * work, "{under_work} against the sheet's {work}");
        assert!(small_under <= under_work, "{small_under} against {under_work}");
        let (one, one_work) = whole(&with(MeshSource::default(), 4000.0, 0.0));
        let (small, small_work) = whole(&with(MeshSource::default(), 4.0, 0.0));
        assert_eq!((one.boxes, small.boxes), (1, 1));
        assert!(one_work <= 16 && small_work <= 16, "{one_work} and {small_work}");
    }

    /// A sheet across x, all its boxes at one x, costs what the same sheet along it does,
    /// and a sheet of four times the triangles about four times the work: no axis is swept,
    /// and no triangle is compared with every other. Counted whole.
    #[test]
    fn a_sheet_across_any_axis_costs_alike() {
        let across = |cells: u32| {
            let flat = sheet(0.5, cells, [0.0, 0.0, 0.0]);
            let [_, across, _] = planes(&flat);
            (across, flat)
        };
        let (small, _) = across(24);
        let (large, flat) = across(48);
        let (small_count, small_work) = counted(&small, DENSITY_EDGE, u32::MAX);
        let (large_count, large_work) = counted(&large, DENSITY_EDGE, u32::MAX);
        let (flat_count, flat_work) = counted(&flat, DENSITY_EDGE, u32::MAX);
        assert_eq!([small_count.boxes, large_count.boxes, flat_count.boxes], [32; 3]);
        assert!(large_work <= 4 * flat_work, "{large_work} against {flat_work}");
        assert!(large_work <= 5 * small_work, "{large_work} against {small_work}");
    }

    /// 300 meshes of a few triangles each, with corners on a coarse grid so that boxes touch
    /// and share sides.
    fn generated() -> Vec<MeshSource> {
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = |range: u64| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) % range
        };
        let mut meshes = Vec::new();
        for _ in 0..300 {
            let triangles = 1 + next(12);
            let mut mesh = MeshSource::default();
            for _ in 0..triangles {
                let mut corner = || {
                    let mut c = || f64::from(u32::try_from(next(13)).unwrap()) * 0.25 - 1.0;
                    at(c(), c(), c())
                };
                let (a, b, c) = (corner(), corner(), corner());
                if a == b || b == c || a == c {
                    continue;
                }
                let first = u32::try_from(mesh.vertices.len()).unwrap();
                mesh.vertices.extend([a, b, c]);
                mesh.triangles.push([first, first + 1, first + 2]);
            }
            if !mesh.triangles.is_empty() {
                mesh.validate().unwrap();
                meshes.push(mesh);
            }
        }
        meshes
    }

    /// The greatest count of the cubes whose corner's coordinate on each axis is one of
    /// `sides`' on it, box by box.
    fn greatest_over(mesh: &MeshSource, sides: &[[Scalar; 3]]) -> u32 {
        let mut greatest = 0;
        for x in sides {
            for y in sides {
                for z in sides {
                    greatest = greatest.max(in_cube(mesh, [x[0], y[1], z[2]], DENSITY_EDGE));
                }
            }
        }
        greatest
    }

    /// On the generated meshes the count is the greatest of every cube whose corner is a
    /// triple of the boxes' high sides, compared box by box, and the cube at the corner it
    /// gives meets that many; no cube that is no candidate, its corner's coordinates taken
    /// from the boxes' low sides less the edge as well, meets more.
    #[test]
    fn the_count_is_the_greatest_over_every_cube_box_by_box() {
        for mesh in generated() {
            let boxes: Vec<Bounds> = mesh.triangles.iter().map(|&t| Bounds::of(&mesh, t)).collect();
            let highs: Vec<[Scalar; 3]> = boxes.iter().map(|b| b.high).collect();
            let greatest = greatest_over(&mesh, &highs);
            let found = density_count(&mesh, DENSITY_EDGE, u32::MAX);
            assert_eq!(found.boxes, greatest, "{mesh:?}");
            assert_eq!(in_cube(&mesh, found.corner.to_array(), DENSITY_EDGE), greatest, "{mesh:?}");
            let below = boxes.iter().map(|b| b.low.map(|low| low - DENSITY_EDGE));
            let sides: Vec<[Scalar; 3]> = highs.iter().copied().chain(below).collect();
            assert_eq!(greatest_over(&mesh, &sides), greatest, "{mesh:?}");
        }
    }

    /// On the generated meshes, at limits of 0, 1, 2 and 3, the greatest count less one and
    /// the greatest: at or above the greatest, the answer is the greatest count's, count and
    /// corner; under it, `boxes` is over the limit and is what the cube at `corner` meets.
    #[test]
    fn the_limit_answers_the_greatest_or_a_cube_over_it() {
        for mesh in generated() {
            let whole = density_count(&mesh, DENSITY_EDGE, u32::MAX);
            let greatest = whole.boxes;
            for limit in [0, 1, 2, 3, greatest.saturating_sub(1), greatest] {
                let found = density_count(&mesh, DENSITY_EDGE, limit);
                if greatest <= limit {
                    assert_eq!(found, whole, "at {limit}: {mesh:?}");
                } else {
                    assert!(found.boxes > limit, "at {limit}: {found:?}, {mesh:?}");
                    let met = in_cube(&mesh, found.corner.to_array(), DENSITY_EDGE);
                    assert_eq!(met, found.boxes, "at {limit}: {mesh:?}");
                }
            }
        }
    }

    /// 33 equal triangles, then 40 equal triangles 10 m away: at the limit the count stops at
    /// the first cube over it, 33 at the first's high corner, with less work than the
    /// greatest count's, 40 at the second's; with the 40 written first, 40 at either.
    #[test]
    fn the_first_cube_over_the_limit_is_answered_not_the_greatest() {
        let mut mesh = equal(33, [0.0, 0.0, 0.0]);
        let other = equal(40, [10.0, 0.0, 0.0]);
        mesh.vertices.extend(&other.vertices);
        mesh.triangles.extend(core::iter::repeat_n([3, 4, 5], 40));
        mesh.validate().unwrap();
        let (first, first_work) = counted(&mesh, DENSITY_EDGE, DENSITY_LIMIT);
        assert_eq!(first, DensityCount { boxes: 33, corner: at(1.0, 0.0, 1.0) });
        let (greatest, greatest_work) = counted(&mesh, DENSITY_EDGE, u32::MAX);
        assert_eq!(greatest, DensityCount { boxes: 40, corner: at(11.0, 0.0, 1.0) });
        assert!(first_work < greatest_work, "{first_work} against {greatest_work}");
        println!("work: {first_work} at the limit, {greatest_work} at u32::MAX");
        mesh.triangles.rotate_left(33);
        for limit in [DENSITY_LIMIT, u32::MAX] {
            let found = density_count(&mesh, DENSITY_EDGE, limit);
            assert_eq!(found, DensityCount { boxes: 40, corner: at(11.0, 0.0, 1.0) }, "{limit}");
        }
    }

    /// `n` triangles of about 0.1 m, scattered by a xorshift through a cube of edge `edge` at
    /// the origin: a detailed prop listed as collision by mistake.
    fn scattered(n: u32, edge: f64) -> MeshSource {
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            f64::from(u32::try_from(state >> 40).unwrap()) / f64::from(1_u32 << 24)
        };
        let mut mesh = MeshSource::default();
        for _ in 0..n {
            let (x, y, z) = (next() * edge, next() * edge, next() * edge);
            let first = u32::try_from(mesh.vertices.len()).unwrap();
            mesh.vertices.extend([
                at(x, y, z),
                at(x + 0.1 * next(), y + 0.1 * next(), z),
                at(x, y + 0.1 * next(), z + 0.1 * next()),
            ]);
            mesh.triangles.push([first, first + 1, first + 2]);
        }
        mesh
    }

    /// The scattered triangles, 1,000, 4,000 and 16,000 in a 2 m cube, and a flat sheet of
    /// 1/32 m cells, 64 a side, are each over the limit and refused at its first cube over
    /// it, in the work of entering the grid's cells about the first box and reading its slab:
    /// under two units a triangle, held to eight, and four times the triangles at most five
    /// times the work. A count that went on past that cube, or found every box's near boxes
    /// before the first box's cubes, would read each box's cells about it.
    #[test]
    fn a_dense_mesh_is_refused_in_the_work_of_reading_it() {
        let mut works = Vec::new();
        let meshes = [1000, 4000, 16_000].map(|n| scattered(n, 2.0));
        for mesh in meshes.iter().chain([&sheet(1.0 / 32.0, 64, [0.0, 0.0, 0.0])]) {
            mesh.validate().unwrap();
            let (found, work) = counted(mesh, DENSITY_EDGE, DENSITY_LIMIT);
            let triangles = mesh.triangles.len() as u64;
            assert!(found.boxes > DENSITY_LIMIT, "{triangles} triangles: {found:?}");
            assert!(work <= 8 * triangles, "{triangles} triangles: {work} units");
            works.push(work);
        }
        assert!(works[2] <= 5 * works[1], "{works:?}");
        println!("work: {works:?}");
    }

    /// The 0.5 m sheet, which is at the limit, is answered and costs alike at the limit and
    /// at `u32::MAX`; with a copy of one of its triangles written first, the count at the
    /// limit stops at that triangle, with a hundredth of the sheet's work.
    #[test]
    fn the_limit_costs_a_mesh_within_it_nothing() {
        let mut mesh = sheet(0.5, 24, [0.0, 0.0, 0.0]);
        let (within, work) = counted(&mesh, DENSITY_EDGE, DENSITY_LIMIT);
        assert_eq!((within, work), counted(&mesh, DENSITY_EDGE, u32::MAX));
        assert_eq!(within.boxes, DENSITY_LIMIT);
        let middle = mesh.triangles[2 * (12 * 24 + 12)];
        mesh.triangles.insert(0, middle);
        let (over, over_work) = counted(&mesh, DENSITY_EDGE, DENSITY_LIMIT);
        assert_eq!(over.boxes, DENSITY_LIMIT + 1, "{over:?}");
        assert_eq!(over.corner.x, mesh.vertices[middle[2] as usize].x, "the copy's high side");
        assert!(100 * over_work <= work, "{over_work} against {work}");
        println!("work: the sheet {work}, with the copy first {over_work}");
    }

    /// No triangle, no box: zero at the origin.
    #[test]
    fn no_triangle_counts_zero() {
        let found = density_count(&MeshSource::default(), DENSITY_EDGE, DENSITY_LIMIT);
        assert_eq!(found, DensityCount { boxes: 0, corner: Vec3::ZERO });
    }
}
