//! The clipmap as the host states it (`README.md`, "The clipmap", "The centre"): the mesh
//! has no crack, the centre is the render position's, and the finest level is the
//! collision.

use std::collections::HashMap;

use lactose_math::render::RenderPosition;
use lactose_math::{Scalar, Vec3};
use lactose_terrain::clipmap::{self, COARSEST, LEVELS, RING, VERTICES};
use lactose_terrain::{HeightSource, HeightTile};

/// Centres on each side of each level's snap, the origin's among them, and far out.
fn centres() -> Vec<[i32; 2]> {
    let mut centres = vec![[0, 0], [-1, -1], [1, -1], [5, 3]];
    for level in 0..LEVELS {
        let snap = 2 << level;
        for k in [-3, 1, 7] {
            let at = k * snap;
            centres.push([at - 1, at]);
            centres.push([at, at - 1]);
        }
    }
    centres.push([1 << 29, -(1 << 29) + 37]);
    centres
}

/// The drawn triangles of a clipmap centred on `centre`, as three lattice points each,
/// with no area dropped: every quad's region assumed to have a tile.
fn triangles(centre: [i32; 2]) -> Vec<[[i64; 2]; 3]> {
    let mut out = Vec::new();
    for k in 0..VERTICES / 3 {
        let corners = [0, 1, 2].map(|n| clipmap::vertex(centre, 3 * k + n));
        if corners.iter().any(Option::is_none) {
            assert!(corners.iter().all(Option::is_none), "a quad is drawn whole or not");
            continue;
        }
        let points = corners.map(|vertex| vertex.expect("drawn").point.map(i64::from));
        out.push(points);
    }
    out
}

/// Twice the signed area of a triangle in x and z, as the y of `(b - a) x (c - a)`.
fn twice_area(t: [[i64; 2]; 3]) -> i64 {
    let [a, b, c] = t;
    (b[1] - a[1]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[1] - a[1])
}

#[test]
fn the_mesh_has_no_crack() {
    for centre in centres() {
        let outer = clipmap::origin(centre, LEVELS - 1).map(i64::from);
        let reach = i64::from(RING * COARSEST);
        let mut edges: HashMap<([i64; 2], [i64; 2]), u32> = HashMap::new();
        let mut area = 0;
        let mut drawn = [0u32; LEVELS as usize];
        for k in 0..VERTICES / 3 {
            let Some(vertex) = clipmap::vertex(centre, 3 * k) else { continue };
            drawn[vertex.level as usize] += 1;
        }
        for triangle in triangles(centre) {
            let twice = twice_area(triangle);
            assert!(twice >= 0, "centre {centre:?}: {triangle:?} faces down");
            if twice == 0 {
                continue;
            }
            area += twice;
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let (p, q) = (triangle[a], triangle[b]);
                *edges.entry((p.min(q), p.max(q))).or_default() += 1;
            }
        }
        // Each level draws its 16,384 quads but the 4,096 the finer one covers.
        let quads = RING * RING;
        assert_eq!(drawn[0], 2 * quads, "centre {centre:?}: level 0 drops nothing");
        for (level, &drawn) in drawn.iter().enumerate().skip(1) {
            assert_eq!(drawn, 2 * (quads - quads / 4), "centre {centre:?}, level {level}");
        }
        // The levels tile the coarsest square once: no overlap and no gap.
        assert_eq!(area, 2 * reach * reach, "centre {centre:?}: the area drawn");
        // Every edge is shared by two triangles, but on the mesh's outer edge.
        let on_outer = |p: [i64; 2]| {
            p[0] == outer[0]
                || p[0] == outer[0] + reach
                || p[1] == outer[1]
                || p[1] == outer[1] + reach
        };
        for ((p, q), count) in edges {
            let boundary = on_outer(p) && on_outer(q) && (p[0] == q[0] || p[1] == q[1]);
            let expected = if boundary { 1 } else { 2 };
            assert_eq!(count, expected, "centre {centre:?}: the edge {p:?} to {q:?}");
        }
    }
}

#[test]
fn the_centre_is_the_render_position_s() {
    let at = |x: f64, y: f64, z: f64| {
        clipmap::centre(RenderPosition::from_sim(Vec3::new(
            Scalar::from_f64(x),
            Scalar::from_f64(y),
            Scalar::from_f64(z),
        )))
    };
    assert_eq!(at(0.5, 48.0, 0.5), Some([0, 0]));
    assert_eq!(at(-0.5, 0.0, 31.99), Some([-1, 31]));
    assert_eq!(at(32.0, -1e6, -32.0), Some([32, -32]));
    // The eye's height is not read.
    assert_eq!(at(100.25, 1e9, -7.75), at(100.25, -3.0, -7.75));
    // Far out, where an `f32` of the whole position would round: the cell and the offset
    // are added as integers.
    let far = RenderPosition { cell: [1 << 20, 3, -(1 << 20)], offset: [-0.25, 0.0, 31.5] };
    assert_eq!(clipmap::centre(far), Some([(1 << 26) - 1, -(1 << 26) + 31]));
    assert_eq!(at(67_108_864.75, 0.0, -67_108_863.5), Some([67_108_864, -67_108_864]));
    // An offset beyond a cell is not refused: the eye is a boom from the pivot's cell.
    let boom = RenderPosition { cell: [2, 0, -1], offset: [1_000.5, 0.0, -2_000.25] };
    assert_eq!(clipmap::centre(boom), Some([2 * 64 + 1_000, -64 - 2_001]));
    // The bounds: a cell beyond `CELL_MAX`, an offset beyond `EYE_MAX` or not finite.
    let with = |cell: [i32; 3], offset: [f32; 3]| clipmap::centre(RenderPosition { cell, offset });
    let max = clipmap::CELL_MAX;
    let eye = clipmap::EYE_MAX;
    assert!(with([max, 0, -max], [eye, 0.0, -eye]).is_some());
    assert_eq!(with([max + 1, 0, 0], [0.0; 3]), None);
    assert_eq!(with([0, 0, -max - 1], [0.0; 3]), None);
    assert_eq!(with([0, 0, 0], [eye.next_up(), 0.0, 0.0]), None);
    assert_eq!(with([0, 0, 0], [0.0, 0.0, -eye.next_up()]), None);
    assert_eq!(with([0, 0, 0], [f32::NAN, 0.0, 0.0]), None);
    assert_eq!(with([0, 0, 0], [0.0, 0.0, f32::INFINITY]), None);
    // The y of either is not read.
    assert_eq!(with([0, i32::MAX, 0], [0.0, f32::NAN, 0.0]), Some([0, 0]));
}

/// The heights of the regions of side 32 from cell `(-3, -3)` to `(2, 2)`: a pattern
/// whose every sample differs from its neighbours'.
fn ground() -> HeightSource {
    let (origin, extent) = ([-96, -96], [192u32, 192u32]);
    let mut samples = Vec::new();
    for j in 0..=extent[1] as i32 {
        for i in 0..=extent[0] as i32 {
            let (x, z) = (origin[0] + i, origin[1] + j);
            samples.push(((x * 7 + z * 13).rem_euclid(41) as f32 - 20.0) / 16.0 + z as f32 / 64.0);
        }
    }
    HeightSource::new(origin, extent, samples).expect("valid")
}

#[test]
fn the_finest_level_is_the_collision() {
    let side = 32;
    let source = ground();
    let tiles: HashMap<[i32; 2], (HeightTile, Vec<[Vec3; 3]>)> = (-3..3)
        .flat_map(|z| (-3..3).map(move |x| [x, z]))
        .map(|cell| {
            let tile = source.tile(cell, side).expect("whole").expect("covered");
            let mesh = tile.collision();
            let triangles = mesh
                .triangles
                .iter()
                .map(|t| t.map(|index| mesh.vertices[index as usize]))
                .collect();
            (cell, (tile, triangles))
        })
        .collect();
    let bits = |v: Vec3| v.to_array().map(Scalar::to_canonical_bits);
    for centre in [[0, 0], [-1, 1], [17, -30], [-29, 2], [31, 31]] {
        let mut compared = 0;
        for k in 0..2 * RING * RING {
            let quad = k / 2;
            let (row, column) = (quad / RING, quad % RING);
            // The outer ring of quads, where the stitch moves corners, is not compared.
            if row == 0 || column == 0 || row == RING - 1 || column == RING - 1 {
                continue;
            }
            let corners =
                [0, 1, 2].map(|n| clipmap::vertex(centre, 3 * k + n).expect("level 0 is whole"));
            let cell = clipmap::cell_of(corners[0].quad, side);
            let (tile, collision) = &tiles[&cell];
            let drawn = corners.map(|vertex| {
                let [x, z] = vertex.point;
                let height = tile.at(x, z).expect("the quad's tile holds its points");
                Vec3::new(Scalar::from_i32(x), Scalar::from_f32(height), Scalar::from_i32(z))
            });
            // The collision's triangle of the same cell of the lattice, the same of its two.
            let [qx, qz] = corners[0].quad;
            let [ox, oz] = tile.origin();
            let (i, j) = ((qx - ox) as u32, (qz - oz) as u32);
            let index = 2 * (j * side + i) + k % 2;
            let held = collision[index as usize];
            assert_eq!(drawn.map(bits), held.map(bits), "centre {centre:?}, triangle {k}");
            compared += 1;
        }
        assert_eq!(compared, 2 * (RING - 2) * (RING - 2), "centre {centre:?}");
    }
}
