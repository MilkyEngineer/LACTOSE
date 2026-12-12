//! The count the cook's density rule refuses a region's collision by (D174; the milestone 3
//! plan's decision 5.12; `README.md`, "A region's collision", the count), with the rule's two
//! figures. It is beside [`MeshSource::validate`] and not in it, so that the cook and the
//! solver's test in `lactose-physics-rapier` read one count and one pair of figures. Nothing a
//! world runs calls it or reads a figure: no loader, no bind, no `validate` and no `encode`.
//! It counts and refuses nothing; the comparison with the limit is the cook's.

use core::cmp::Ordering;

use lactose_math::{Scalar, Vec3};

use crate::collision::MeshSource;

/// The edge of the cube the cook's density rule places anywhere, in metres: 1.25, which
/// holds what a body whose box is up to 1 m across reaches on Rapier. A figure of the cook's
/// rule, provisional, and `budgets`' to set; nothing a world runs reads it.
pub const DENSITY_EDGE: Scalar = Scalar::from_f64(1.25);

/// The most triangles' bounding boxes the cook's density rule lets a cube of edge
/// [`DENSITY_EDGE`] meet: 32, the greatest count of a flat sheet of 0.5 m cells. A figure of
/// the cook's rule, provisional, and `budgets`' to set; nothing a world runs reads it.
pub const DENSITY_LIMIT: u32 = 32;

/// What [`density_count`] finds of a mesh.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DensityCount {
    /// The most triangles' bounding boxes one window meets.
    pub boxes: u32,
    /// The low corner of a window that meets that many: of the windows the count compares
    /// that do, the least by x, then y, then z. The origin for a mesh of no triangle.
    pub corner: Vec3,
}

/// The greatest number of `mesh`'s triangles' bounding boxes that one window meets, and
/// where: the count the cook's density rule compares with [`DENSITY_LIMIT`] for a cube of
/// edge `edge`.
///
/// A triangle's box is closed: the least and the greatest of its vertices' components on
/// each axis. The window is a cube of edge `w`, `edge` and a fifth of it (1.5 m for
/// [`DENSITY_EDGE`]), open on its far side: a box is in the window whose low corner is `a`
/// when, on every axis, its high side is at or above `a` and its low side is below `a + w`,
/// strictly, compared exactly and not as `a + w` rounds. Every cube of edge `edge`, closed,
/// whose low corner is `p` lies in the window at `p`, so the count is never below the
/// greatest number of boxes such a cube meets, touching counted, as parry's `intersects`
/// counts it. The window lies in a closed cube of edge `w`, so the count is never above that
/// cube's greatest count: that is its margin. A flat sheet laid along two axes, of square
/// cells of 2 m, 1 m, 0.5 m or 0.25 m cut in two triangles each, counts as the cube does,
/// 8, 18, 32 and 98, wherever it is moved to by an offset its vertices hold exactly; at
/// 0.125 m the count is 338 and the cube's 288. A sheet whose vertices round may count more,
/// since the far side is compared exactly: moved by (0.1, 0, 0.3), the 0.5 m sheet counts 50
/// and the 0.25 m sheet 128.
///
/// The greatest count is reached at a window whose low corner's coordinate on each axis is
/// some box's high side there, a box in it, so the candidates come from the boxes: for each
/// box, the windows at its high side on x, among the boxes near it. A box is near another
/// when, on every axis, each one's low side is below the other's high side and `w`, as two
/// boxes in one window are; the boxes near each are found through a grid of cells in levels
/// of doubling edge, each box at the level of its size, so that a large triangle is looked
/// up as a small one is. Time and memory grow with the triangles, with how many boxes are
/// near each, and with how many boxes lie in the cells about each at the levels of the
/// boxes larger than it, a few levels for a mesh of a few sizes of triangle; not with a
/// triangle's size. The arithmetic is IEEE addition, subtraction, division, floor and
/// comparison of scalars, so the answer is the same on every host, and it is a function of
/// the boxes and not of the triangles' order.
///
/// Stated for a mesh [`MeshSource::validate`] accepts, a component of `f32::MAX` among
/// them; the answer for another is unspecified, and it may panic. Panics if `edge` is not
/// above zero, or not finite with a fifth of it added.
#[must_use]
pub fn density_count(mesh: &MeshSource, edge: Scalar) -> DensityCount {
    counted(mesh, edge).0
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

    /// Whether `self`'s windows can share a corner with `other`'s on axis `d`: a corner
    /// whose coordinate is above `low - w` and at most `high` for both.
    fn near(&self, other: &Self, d: usize, w: Scalar) -> bool {
        below(self.low[d], other.high[d], w) && below(other.low[d], self.high[d], w)
    }

    /// Whether the box is in the window at `a` on axis `d`.
    fn within(&self, d: usize, a: Scalar, w: Scalar) -> bool {
        self.high[d] >= a && below(self.low[d], a, w)
    }

    /// The least level of [`neighbours`]' grid whose cells' edge, `w * 2^level`, the box's
    /// extent on every axis is within, and that edge. An extent is at most twice `f32::MAX`,
    /// so the level is below 140 and the edge finite.
    fn level(&self, w: Scalar) -> (u32, Scalar) {
        let extent = (0..3).map(|d| self.high[d] - self.low[d]).fold(Scalar::ZERO, Scalar::max);
        let (mut level, mut size) = (0, w);
        while extent > size {
            (level, size) = (level + 1, size + size);
        }
        (level, size)
    }
}

/// Whether `x < a + w` exactly. `a + w` is rounded to `s`, and Knuth's two-sum gives the
/// rounding's error `e`, exactly, so that `a + w` is `s + e`: `x` is below it when it is
/// below `s`, or equal to `s` with `e` above zero. A finite value never overflows here, since
/// a vertex is within `f32::MAX` of zero.
fn below(x: Scalar, a: Scalar, w: Scalar) -> bool {
    let s = a + w;
    if x != s {
        return x < s;
    }
    let w_part = s - a;
    let a_part = s - w_part;
    (a - a_part) + (w - w_part) > Scalar::ZERO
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

/// [`density_count`], and the work it did: each box it compared with another while finding
/// the boxes near each, and each box in each candidate's comparisons, a figure a test holds
/// against a triangle's size.
fn counted(mesh: &MeshSource, edge: Scalar) -> (DensityCount, u64) {
    let w = edge + edge / Scalar::from_u32(5);
    assert!(
        edge > Scalar::ZERO && w.is_finite(),
        "the cube's edge is above zero, and finite with a fifth of it added"
    );
    let boxes: Vec<Bounds> = mesh.triangles.iter().map(|&t| Bounds::of(mesh, t)).collect();
    let mut work = 0;
    let near = neighbours(&boxes, w, &mut work);
    let mut best = (0, [Scalar::ZERO; 3]);
    for (anchor, near) in boxes.iter().zip(&near) {
        let found = around(&boxes, anchor, near, w, &mut work);
        if better(found, best) {
            best = found;
        }
    }
    let [x, y, z] = best.1;
    (DensityCount { boxes: best.0, corner: Vec3::new(x, y, z) }, work)
}

/// A box's entry in the grid [`neighbours`] finds near boxes through: its level, one cell
/// of that level it meets, as the cell's index on each axis, and the box.
#[derive(Clone, Copy)]
struct Entry {
    level: u32,
    cell: [Scalar; 3],
    index: usize,
}

/// For each box, the boxes [`Bounds::near`] it on every axis, itself among them, each once,
/// in ascending order.
///
/// They are found through a grid of levels: level `l` is cut in cubes of edge `w * 2^l`, and
/// a box is entered at the least level whose edge its extent on every axis is within, in
/// each cell of that level it meets, at most three a side. Each box then looks, at its own
/// level and at each greater level that holds a box, through the cells that its extent
/// grown by `w` on each side meets, so that a pair is found by the lesser of the two and a
/// large box costs no more than a small one. A cell's index is a scalar, the floor of a
/// coordinate over the level's edge, so it fits wherever a vertex does; the grid is held as
/// one sorted list, and the cells a box looks through as ranges of it, so that no index is
/// ever stepped through.
fn neighbours(boxes: &[Bounds], w: Scalar, work: &mut u64) -> Vec<Vec<usize>> {
    let levels: Vec<(u32, Scalar)> = boxes.iter().map(|b| b.level(w)).collect();
    let mut grid = Vec::new();
    for (index, (b, &(level, size))) in boxes.iter().zip(&levels).enumerate() {
        let [xs, ys, zs] = core::array::from_fn(|d| cells(b.low[d], b.high[d], size));
        for &x in &xs {
            for &y in &ys {
                for &z in &zs {
                    grid.push(Entry { level, cell: [x, y, z], index });
                }
            }
        }
    }
    grid.sort_unstable_by(|p, q| {
        let cells = (0..3).map(|d| order(&p.cell[d], &q.cell[d]));
        let by_cell = cells.fold(Ordering::Equal, Ordering::then);
        p.level.cmp(&q.level).then(by_cell).then(p.index.cmp(&q.index))
    });
    let mut held: Vec<u32> = grid.iter().map(|entry| entry.level).collect();
    held.dedup();
    let mut near = vec![Vec::new(); boxes.len()];
    for (index, (b, &(own, _))) in boxes.iter().zip(&levels).enumerate() {
        // A box near this one meets its extent grown by `w`, closed: an exact `x < y + w`
        // gives `x <= y + w` rounded, since rounding is monotonic and `x` a scalar.
        let reach: [(Scalar, Scalar); 3] = core::array::from_fn(|d| (b.low[d] - w, b.high[d] + w));
        for &level in held.iter().filter(|&&level| level >= own) {
            let size = size_of(level, w);
            let span = reach.map(|(from, to)| (index_of(from, size), index_of(to, size)));
            let from = grid.partition_point(|entry| entry.level < level);
            let to = grid.partition_point(|entry| entry.level <= level);
            for x in groups(&grid[from..to], 0, span[0]) {
                for y in groups(x, 1, span[1]) {
                    for z in groups(y, 2, span[2]) {
                        for entry in z {
                            *work += 1;
                            let other = &boxes[entry.index];
                            if (0..3).all(|d| b.near(other, d, w)) {
                                near[index].push(entry.index);
                                // A box at a greater level does not look at this one's.
                                if level > own {
                                    near[entry.index].push(index);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    for list in &mut near {
        list.sort_unstable();
        list.dedup();
    }
    near
}

/// The edge of level `level`'s cells, `w * 2^level`.
fn size_of(level: u32, w: Scalar) -> Scalar {
    (0..level).fold(w, |size, _| size + size)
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

/// The greatest count of the windows whose low corner's x is `anchor`'s high side and that
/// hold `anchor`, among `near`, the boxes near it, and where. A window that reaches the
/// greatest count of all holds the box whose high side its x is, and its y and z are high
/// sides of boxes in it; every box in a window with `anchor` is near it; so every candidate
/// is here, and each count is of every box in its window.
///
/// The boxes in the window on x are sorted once by their high side on z and once by their
/// low side, so that each y's column is read off both in order and its windows on z are
/// counted in one pass: as `c` rises, the boxes whose high side is below `c`, and those whose
/// low side is below `c + w`, only grow.
fn around(
    boxes: &[Bounds],
    anchor: &Bounds,
    near: &[usize],
    w: Scalar,
    work: &mut u64,
) -> (u32, [Scalar; 3]) {
    let a = anchor.high[0];
    let mut by_high: Vec<&Bounds> =
        near.iter().map(|&k| &boxes[k]).filter(|k| k.within(0, a, w)).collect();
    let mut ys: Vec<Scalar> =
        by_high.iter().map(|k| k.high[1]).filter(|&b| anchor.within(1, b, w)).collect();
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
        highs.extend(by_high.iter().filter(|k| k.within(1, b, w)).map(|k| k.high[2]));
        lows.extend(by_low.iter().filter(|k| k.within(1, b, w)).map(|k| k.low[2]));
        *work += by_high.len() as u64 + highs.len() as u64;
        // A box is in the window at `c` when its high side is at or above `c` and its low
        // side below `c + w`; one whose low side is not lies wholly past `c`, so it is among
        // the first and is taken off.
        let (mut short, mut short_of_past) = (0, 0);
        let mut previous = None;
        for &c in &highs {
            if previous == Some(c) || !anchor.within(2, c, w) {
                continue;
            }
            previous = Some(c);
            while highs[short] < c {
                short += 1;
            }
            while short_of_past < lows.len() && below(lows[short_of_past], c, w) {
                short_of_past += 1;
            }
            let reaching = highs.len() - short;
            let past = lows.len() - short_of_past;
            let count = u32::try_from(reaching - past).unwrap_or(u32::MAX);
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
    /// metres and cut in two triangles, its corner at `(x, height, z)`.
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

    /// `count` copies of one triangle, a metre's on each side, at `corner`.
    fn equal(count: u32, [x, y, z]: [f64; 3]) -> MeshSource {
        MeshSource {
            vertices: vec![at(x, y, z), at(x + 1.0, y, z), at(x, y, z + 1.0)],
            triangles: vec![[0, 1, 2]; count as usize],
            surface: MeshSurface::default(),
        }
    }

    fn count(mesh: &MeshSource) -> u32 {
        mesh.validate().unwrap();
        density_count(mesh, DENSITY_EDGE).boxes
    }

    /// The four sheets count as the cube does, 8, 18, 32 and 98, laid on the lattice of
    /// their cells and off it, at offsets that are no multiple of a cell, in each of the
    /// three planes along two axes; the half-open window counts 338 at 0.125 m, where the
    /// cube counts 288.
    #[test]
    fn the_four_sheets_count_as_the_cube_does_on_the_lattice_and_off_it() {
        for (cell, expected) in [(2.0, 8), (1.0, 18), (0.5, 32), (0.25, 98), (0.125, 338)] {
            for offset in [
                [0.0, 0.0, 0.0],
                [0.125, 0.0, 0.375],
                [-3.375, 7.0, 0.0625],
                [1e5, -2.0, 99_999.812_5],
            ] {
                let flat = sheet(cell, 24, offset);
                assert_eq!(count(&flat), expected, "a sheet of {cell} m at {offset:?}");
                // The same sheet in the planes x = c and z = c.
                let swap = |order: [usize; 3]| MeshSource {
                    vertices: flat
                        .vertices
                        .iter()
                        .map(|v| {
                            let v = v.to_array();
                            Vec3::new(v[order[0]], v[order[1]], v[order[2]])
                        })
                        .collect(),
                    ..flat.clone()
                };
                assert_eq!(count(&swap([1, 0, 2])), expected, "{cell} m, in x = c");
                assert_eq!(count(&swap([0, 2, 1])), expected, "{cell} m, in z = c");
            }
        }
    }

    /// A sheet turned about its normal has larger boxes, and counts none of the four, its own
    /// among them.
    #[test]
    fn a_turned_sheet_counts_none_of_the_four() {
        for cell in [2.0, 1.0, 0.5, 0.25] {
            let mut turned = sheet(cell, 16, [0.0, 0.0, 0.0]);
            let (sin, cos) = (Scalar::from_f64(0.28), Scalar::from_f64(0.96));
            for vertex in &mut turned.vertices {
                let [x, y, z] = vertex.to_array();
                *vertex = Vec3::new(cos * x - sin * z, y, sin * x + cos * z);
            }
            let counted = count(&turned);
            assert!(![8, 18, 32, 98].contains(&counted), "{cell} m turned counts {counted}");
        }
    }

    /// 33 equal triangles count 33, and 32 count the limit.
    #[test]
    fn equal_triangles_count_each() {
        assert_eq!(count(&equal(33, [5.0, 1.0, -2.0])), 33);
        assert_eq!(count(&equal(32, [5.0, 1.0, -2.0])), DENSITY_LIMIT);
        let found = density_count(&equal(32, [5.0, 1.0, -2.0]), DENSITY_EDGE);
        assert_eq!(found.corner, at(6.0, 1.0, -1.0), "the boxes' high corner");
    }

    /// Boxes that touch are met together, by a cube and so by the window: two triangles
    /// whose boxes are 1.25 m apart on each axis count two, and the same 1.5 m apart, the
    /// window's far side, count one; 1.5 m apart on one axis alone count one too.
    #[test]
    fn touching_boxes_count_together_and_the_far_side_is_open() {
        let pair = |gap: [f64; 3]| {
            let mut mesh = equal(1, [0.0, 0.0, 0.0]);
            let [x, y, z] = gap;
            // The first box is [0, 1] x [0, 0] x [0, 1]; the second starts `gap` past its
            // high corner.
            mesh.vertices.extend([
                at(1.0 + x, y, 1.0 + z),
                at(2.0 + x, y + 1.0, 1.0 + z),
                at(1.0 + x, y, 2.0 + z),
            ]);
            mesh.triangles.push([3, 4, 5]);
            mesh
        };
        assert_eq!(count(&pair([1.25, 1.25, 1.25])), 2, "touching a cube of 1.25 m");
        assert_eq!(count(&pair([1.4999, 1.4999, 1.4999])), 2, "within the window");
        assert_eq!(count(&pair([1.5, 1.5, 1.5])), 1, "the window's far side is open");
        assert_eq!(count(&pair([1.5, 0.0, 0.0])), 1, "far on x alone");
        assert_eq!(count(&pair([0.0, 1.5, 0.0])), 1, "far on y alone");
        assert_eq!(count(&pair([0.0, 0.0, 1.5])), 1, "far on z alone");
        assert_eq!(count(&pair([0.0, 0.0, 0.0])), 2, "boxes that share a corner");
    }

    /// The far side is compared exactly: a box whose low side is the next scalar above
    /// `a + w`, where `a + w` rounds down to it, is not in the window, and one at the
    /// rounded sum where the sum rounds up is.
    #[test]
    fn the_far_side_is_compared_exactly_and_not_as_the_sum_rounds() {
        let w = Scalar::from_f64(1.5);
        // 2^53 + 1.5 is not a double: it rounds to 2^53 + 2, above the exact sum.
        let a = Scalar::from_f64(9_007_199_254_740_992.0);
        let s = a + w;
        assert_eq!(s, Scalar::from_f64(9_007_199_254_740_994.0));
        assert!(!below(s, a, w), "the rounded sum is above the exact one");
        assert!(below(a, a, w));
        // 2^52 + 0.5 + 1.5 is exact, 2^52 + 2.
        let a = Scalar::from_f64(4_503_599_627_370_496.5);
        assert!(!below(a + w, a, w), "the exact sum is not below itself");
        // 1 + 2^-53 rounds to 1 below the exact sum: 1 is below it.
        let tiny = Scalar::from_f64(1.0 / 9_007_199_254_740_992.0);
        assert!(below(Scalar::ONE, Scalar::ONE, tiny), "1 < 1 + 2^-53 exactly");
    }

    /// The triangles in reverse order, and with their corners turned, give the same count
    /// at the same corner.
    #[test]
    fn the_triangles_order_changes_nothing() {
        let mut mesh = sheet(0.5, 12, [0.375, 0.0, -0.6875]);
        mesh.vertices.extend([at(2.0, -0.2, 2.0), at(3.0, 0.4, 2.5), at(2.2, 0.1, 3.1)]);
        let last = u32::try_from(mesh.vertices.len()).unwrap();
        for _ in 0..3 {
            mesh.triangles.push([last - 3, last - 2, last - 1]);
        }
        let forward = density_count(&mesh, DENSITY_EDGE);
        assert_eq!(forward.boxes, 35);
        let mut reversed = mesh.clone();
        reversed.triangles.reverse();
        for triangle in &mut reversed.triangles {
            triangle.rotate_left(1);
        }
        assert_eq!(density_count(&reversed, DENSITY_EDGE), forward);
    }

    /// A component of `f32::MAX`, either sign, in a box: no sum overflows, no cell's index
    /// fails to fit, and the boxes count as anywhere else, the far side compared exactly
    /// where `a + w` rounds to `a`; a triangle from `-f32::MAX` to `f32::MAX` meets every
    /// window.
    #[test]
    fn a_component_of_f32_max_counts() {
        let max = f64::from(f32::MAX);
        let mut far = equal(3, [0.0, 0.0, 0.0]);
        far.vertices = vec![at(max, max, max), at(max, max, 0.0), at(max, 0.0, max)];
        assert_eq!(count(&far), 3);
        let found = density_count(&far, DENSITY_EDGE);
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
        assert_eq!(count(&both), 5, "the far corner's boxes and the near one's share no window");
    }

    /// One triangle 4 km across, beside a sheet and in its plane, is counted with the work
    /// of one 4 m across, where a count that visits each cell its box covers would visit
    /// millions: the grid looks a large box up as it does a small one.
    #[test]
    fn one_triangle_4_km_across_is_counted_in_the_time_of_a_few() {
        let alone = sheet(0.5, 16, [0.0, 0.0, 0.0]);
        let (found, work) = counted(&alone, DENSITY_EDGE);
        assert_eq!(found.boxes, 32);
        let with = |mut mesh: MeshSource, across: f64, y: f64| {
            let first = u32::try_from(mesh.vertices.len()).unwrap();
            let half = across / 2.0;
            mesh.vertices.extend([at(-half, y, -half), at(half, y, -half), at(-half, y, half)]);
            mesh.triangles.push([first, first + 1, first + 2]);
            mesh
        };
        let (beside, beside_work) = counted(&with(alone.clone(), 4000.0, -10.0), DENSITY_EDGE);
        assert_eq!(beside.boxes, 32, "a floor 10 m below meets no window the sheet does");
        let (under, under_work) = counted(&with(alone.clone(), 4000.0, 0.0), DENSITY_EDGE);
        assert_eq!(under.boxes, 33, "a floor in the sheet's plane meets every window");
        let (_, small_beside) = counted(&with(alone.clone(), 4.0, -10.0), DENSITY_EDGE);
        let (_, small_under) = counted(&with(alone.clone(), 4.0, 0.0), DENSITY_EDGE);
        assert!(beside_work <= small_beside + 4 * 512, "{beside_work} against {small_beside}");
        assert!(beside_work <= 2 * work, "{beside_work} against the sheet's {work}");
        assert!(under_work <= 3 * work, "{under_work} against the sheet's {work}");
        assert!(small_under <= under_work, "{small_under} against {under_work}");
        let (one, one_work) = counted(&with(MeshSource::default(), 4000.0, 0.0), DENSITY_EDGE);
        let (small, small_work) = counted(&with(MeshSource::default(), 4.0, 0.0), DENSITY_EDGE);
        assert_eq!((one.boxes, small.boxes), (1, 1));
        assert!(one_work <= 16 && small_work <= 16, "{one_work} and {small_work}");
    }

    /// A sheet across x, all its boxes at one x, costs what the same sheet along it does,
    /// and a sheet of four times the triangles about four times the work: no axis is swept,
    /// and no triangle is compared with every other.
    #[test]
    fn a_sheet_across_any_axis_costs_alike() {
        let across = |cells: u32| {
            let flat = sheet(0.5, cells, [0.0, 0.0, 0.0]);
            let vertices = flat.vertices.iter().map(|v| {
                let [x, y, z] = v.to_array();
                Vec3::new(y, x, z)
            });
            (MeshSource { vertices: vertices.collect(), ..flat.clone() }, flat)
        };
        let (small, _) = across(24);
        let (large, flat) = across(48);
        let (small_count, small_work) = counted(&small, DENSITY_EDGE);
        let (large_count, large_work) = counted(&large, DENSITY_EDGE);
        let (flat_count, flat_work) = counted(&flat, DENSITY_EDGE);
        assert_eq!([small_count.boxes, large_count.boxes, flat_count.boxes], [32; 3]);
        assert!(large_work <= 4 * flat_work, "{large_work} against {flat_work}");
        assert!(large_work <= 5 * small_work, "{large_work} against {small_work}");
    }

    /// The count of the window at `corner`, box by box.
    fn in_window(mesh: &MeshSource, corner: [Scalar; 3], w: Scalar) -> u32 {
        let boxes = mesh.triangles.iter().map(|&t| Bounds::of(mesh, t));
        let inside = boxes.filter(|b| (0..3).all(|d| b.within(d, corner[d], w)));
        u32::try_from(inside.count()).unwrap()
    }

    /// On meshes of a few triangles each, with corners on a coarse grid so that boxes touch
    /// and share sides, the count is the greatest of every window whose corner is a triple of
    /// the boxes' high sides, compared box by box, and the window at the corner it gives
    /// holds that many.
    #[test]
    fn the_count_is_the_greatest_over_every_window_box_by_box() {
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = |range: u64| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) % range
        };
        let w = DENSITY_EDGE + DENSITY_EDGE / Scalar::from_u32(5);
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
            if mesh.triangles.is_empty() {
                continue;
            }
            mesh.validate().unwrap();
            let highs: Vec<[Scalar; 3]> =
                mesh.triangles.iter().map(|&t| Bounds::of(&mesh, t).high).collect();
            let mut greatest = 0;
            for x in &highs {
                for y in &highs {
                    for z in &highs {
                        greatest = greatest.max(in_window(&mesh, [x[0], y[1], z[2]], w));
                    }
                }
            }
            let found = density_count(&mesh, DENSITY_EDGE);
            assert_eq!(found.boxes, greatest, "{mesh:?}");
            assert_eq!(in_window(&mesh, found.corner.to_array(), w), greatest, "{mesh:?}");
        }
    }

    /// No triangle, no box: zero at the origin.
    #[test]
    fn no_triangle_counts_zero() {
        let found = density_count(&MeshSource::default(), DENSITY_EDGE);
        assert_eq!(found, DensityCount { boxes: 0, corner: Vec3::ZERO });
    }
}
