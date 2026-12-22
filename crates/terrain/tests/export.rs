//! The collision a tile exports (`README.md`, "The collision export", "The spacing"): the
//! stated mesh, its bytes, its density count and its height at a point.

use lactose_core::xxh64;
use lactose_math::{Scalar, Vec3};
use lactose_physics_api::{DENSITY_EDGE, DENSITY_LIMIT, MeshSurface, density_count};
use lactose_terrain::HeightTile;

/// The tile of side 1 on cell `(1, -1)` whose export [`golden`] states.
fn golden_tile() -> HeightTile {
    HeightTile::new([1, -1], 1, vec![0.5, -1.0, 2.0, 0.0]).expect("valid")
}

/// The export's cooked bytes, written from `lactose-physics-api`'s statement of the form
/// ("A region's collision", the cooked form) and from `README.md`, "The collision export":
/// the vertices `(1, 0.5, -1)`, `(2, -1, -1)`, `(1, 2, 0)` and `(2, 0, 0)`, and the
/// triangles `[0, 3, 1]` and `[0, 2, 3]`. Never from `encode`'s output.
fn golden() -> Vec<u8> {
    const ZERO: [u8; 8] = [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
    const HALF: [u8; 8] = [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xe0, 0x3f];
    const ONE: [u8; 8] = [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xf0, 0x3f];
    const MINUS_ONE: [u8; 8] = [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xf0, 0xbf];
    const TWO: [u8; 8] = [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x40];
    let fields: [&[u8]; 22] = [
        &[0x01, 0x00, 0x00, 0x00], // the format version, 1
        &[0x08, 0x00, 0x00, 0x00], // the scalar's bytes, 8
        &HALF,                     // the friction, `MeshSurface::default()`'s
        &ZERO,                     // the restitution
        &[0xff, 0xff, 0xff, 0xff], // `groups.membership`, every group
        &[0xff, 0xff, 0xff, 0xff], // `groups.filter`, every group
        &[0x04, 0x00, 0x00, 0x00], // four vertices
        &ONE,
        &HALF,
        &MINUS_ONE, // (1, 0.5, -1)
        &TWO,
        &MINUS_ONE,
        &MINUS_ONE, // (2, -1, -1)
        &ONE,
        &TWO,
        &ZERO, // (1, 2, 0)
        &TWO,
        &ZERO,
        &ZERO,                     // (2, 0, 0)
        &[0x02, 0x00, 0x00, 0x00], // two triangles
        &[0x00, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00],
        &[0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00],
    ];
    fields.concat()
}

fn point(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(Scalar::from_f64(x), Scalar::from_f64(y), Scalar::from_f64(z))
}

/// The y of `(b - a) x (c - a)`, in the lattice's integers and the heights' scalars.
fn normal_y(vertices: &[Vec3], triangle: [u32; 3]) -> Scalar {
    let [a, b, c] = triangle.map(|index| vertices[index as usize]);
    (b.z - a.z) * (c.x - a.x) - (b.x - a.x) * (c.z - a.z)
}

#[test]
fn the_export_is_the_stated_mesh() {
    assert_eq!(Scalar::BYTES, 8, "the golden bytes are of the 64-bit scalar (D146)");
    let mesh = golden_tile().collision();
    let mut bytes = Vec::new();
    mesh.encode(&mut bytes).expect("the export passes the mesh rules");
    assert_eq!(bytes, golden(), "the export's bytes are the stated mesh's");

    // A tile of side 2 on cell (-3, 2), vertex by vertex and triangle by triangle.
    let heights = [0.25, -1.5, 3.0, 2.0, 0.0, -7.75, 1.0, 9.5, -0.125];
    let tile = HeightTile::new([-3, 2], 2, heights.to_vec()).expect("valid");
    let mesh = tile.collision();
    let mut expected = Vec::new();
    for j in 0..3 {
        for i in 0..3 {
            let h = f64::from(heights[j * 3 + i]);
            expected.push(point(-6.0 + i as f64, h, 4.0 + j as f64));
        }
    }
    assert_eq!(mesh.vertices, expected, "one vertex a sample, in the samples' order");
    let cells =
        [[0, 4, 1], [0, 3, 4], [1, 5, 2], [1, 4, 5], [3, 7, 4], [3, 6, 7], [4, 8, 5], [4, 7, 8]];
    assert_eq!(mesh.triangles, cells, "two a cell, `j` outer, the diagonal `v00` to `v11`");
    assert_eq!(mesh.surface, MeshSurface::default());
    mesh.validate().expect("the mesh rules");
    for &triangle in &mesh.triangles {
        assert_eq!(normal_y(&mesh.vertices, triangle), Scalar::ONE, "{triangle:?} faces up");
    }

    // The sizes `README.md` states.
    for (side, triangles, cooked) in [(32, 2_048, 50_752), (128, 32_768, 792_640)] {
        let tile = HeightTile::new([-1, 0], side, vec![1.0; ((side + 1) * (side + 1)) as usize])
            .expect("valid");
        let mesh = tile.collision();
        assert_eq!(mesh.vertices.len() as u32, (side + 1) * (side + 1));
        assert_eq!(mesh.triangles.len() as u32, triangles);
        let mut bytes = Vec::new();
        mesh.encode(&mut bytes).expect("valid");
        assert_eq!(bytes.len(), cooked, "side {side}");
        assert!(mesh.triangles.iter().all(|&t| normal_y(&mesh.vertices, t) == Scalar::ONE));
    }
}

/// A sheet of side `side` on cell `(0, 0)` whose heights are `height(x, z)`.
fn sheet(side: u32, height: impl Fn(u32, u32) -> f32) -> HeightTile {
    let mut samples = Vec::new();
    for z in 0..=side {
        for x in 0..=side {
            samples.push(height(x, z));
        }
    }
    HeightTile::new([0, 0], side, samples).expect("valid")
}

/// Value noise of the generated heights' shape (`README.md`, "The scene"): four octaves of
/// periods 128, 64, 32 and 16 m and amplitudes 8, 4, 1 and 0.25 m, each corner a hash of
/// its cell and octave in place of the scene's draw. In `Scalar`, narrowed once.
fn noise(x: u32, z: u32) -> f32 {
    const OCTAVES: [(i64, f64); 4] = [(128, 8.0), (64, 4.0), (32, 1.0), (16, 0.25)];
    let corner = |cx: i64, cz: i64, octave: usize| {
        let mut key = [0u8; 17];
        key[..8].copy_from_slice(&cx.to_le_bytes());
        key[8..16].copy_from_slice(&cz.to_le_bytes());
        key[16] = octave as u8;
        Scalar::TWO * Scalar::unit_from_bits(xxh64(&key, 0x7e44)) - Scalar::ONE
    };
    let smooth = |t: Scalar| t * t * (Scalar::from_f64(3.0) - Scalar::TWO * t);
    let mut sum = Scalar::ZERO;
    for (octave, (period, amplitude)) in OCTAVES.into_iter().enumerate() {
        let (cx, cz) = (i64::from(x).div_euclid(period), i64::from(z).div_euclid(period));
        let p = Scalar::from_i64(period);
        let fx = (Scalar::from_u32(x) - Scalar::from_i64(cx * period)) / p;
        let fz = (Scalar::from_u32(z) - Scalar::from_i64(cz * period)) / p;
        let (sx, sz) = (smooth(fx), smooth(fz));
        let near = corner(cx, cz, octave).lerp(corner(cx + 1, cz, octave), sx);
        let far = corner(cx, cz + 1, octave).lerp(corner(cx + 1, cz + 1, octave), sx);
        sum += Scalar::from_f64(amplitude) * near.lerp(far, sz);
    }
    sum.to_f32()
}

#[test]
fn a_sheet_counts_eighteen() {
    let count = |tile: &HeightTile| density_count(&tile.collision(), DENSITY_EDGE, DENSITY_LIMIT);
    let flat = count(&sheet(32, |_, _| 0.0));
    assert_eq!(flat.boxes, 18, "a flat sheet of 1 m cells");
    let generated = count(&sheet(128, noise));
    assert_eq!(generated.boxes, 18, "a region of the generated heights' shape");
    // Three metres a metre along x: steeper than the cube is tall, so a cube meets fewer
    // of a column's boxes.
    let steep = count(&sheet(32, |x, _| 3.0 * x as f32));
    println!(
        "the density counts: flat {}, generated {}, steep {}",
        flat.boxes, generated.boxes, steep.boxes
    );
    assert!(steep.boxes <= 18, "a steep sheet counts {}", steep.boxes);
    assert!(steep.boxes < flat.boxes, "a steep sheet counts {}", steep.boxes);
}

/// The scalar `a` of `f32` `b`, bit for bit.
fn same(a: Option<Scalar>, b: f32) -> bool {
    a.is_some_and(|a| a.to_canonical_bits() == Scalar::from_f32(b).to_canonical_bits())
}

#[test]
fn the_height_is_the_triangles() {
    let tiny = f32::from_bits(0x0001_1170); // about 1e-40, subnormal
    // Neighbours whose magnitudes differ by more than 2^29, a subnormal beside a large
    // sample among them: a form that adds a difference of samples to a sample rounds the
    // small one away.
    let west = [12_000.0, tiny, -9_000.5, 1e-30, 8_191.75, 9.536_743e-7, -16_000.0, 5e-39, 4.0];
    // Its eastern neighbour, which holds west's column x = 2 as its column x = 0.
    let east = [-9_000.5, 3.0e-20, 6_000.0, 9.536_743e-7, -1e-35, 2.0, 4.0, 15_000.0, 7e-41];
    let west = HeightTile::new([0, 0], 2, west.to_vec()).expect("valid");
    let east = HeightTile::new([1, 0], 2, east.to_vec()).expect("valid");

    // The sample, exactly, at every lattice point, the far edges included.
    for tile in [&west, &east] {
        let [ox, oz] = tile.origin();
        for z in oz..=oz + 2 {
            for x in ox..=ox + 2 {
                let sample = tile.at(x, z).expect("inside");
                let height = tile.height(Scalar::from_i32(x), Scalar::from_i32(z));
                assert!(same(height, sample), "({x}, {z}): {height:?} is not {sample}");
            }
        }
    }

    // Along the shared edge, x = 2, the same bits from either tile.
    let two = Scalar::from_i32(2);
    for eighths in 0..=16 {
        let z = Scalar::from_f64(f64::from(eighths) / 8.0);
        let (a, b) = (west.height(two, z), east.height(two, z));
        assert!(
            a.is_some() && a.map(Scalar::to_canonical_bits) == b.map(Scalar::to_canonical_bits),
            "z = {z}"
        );
    }

    // Inside a cell, each triangle's plane in the barycentric form: a point on the far
    // edge of the last cell is `[v00, v11, v10]`'s, and its weights are on `v10` and `v11`.
    let (h10, h11) = (Scalar::from_f32(-9_000.5), Scalar::from_f32(9.536_743e-7));
    let half = Scalar::HALF;
    let expected = (Scalar::ONE - Scalar::ONE) * Scalar::from_f32(tiny)
        + (Scalar::ONE - half) * h10
        + half * h11;
    assert_eq!(west.height(two, half), Some(expected));
    // Every point of a cell is within its triangle's three samples.
    for (x, z) in [(0.25, 0.75), (0.75, 0.25), (1.5, 1.5), (1.125, 1.875), (0.5, 0.0), (0.0, 0.5)] {
        let (sx, sz) = (Scalar::from_f64(x), Scalar::from_f64(z));
        let height = west.height(sx, sz).expect("inside");
        let (i, j) = (x as i32, z as i32);
        let corners = if x - f64::from(i) >= z - f64::from(j) {
            [(i, j), (i + 1, j + 1), (i + 1, j)]
        } else {
            [(i, j), (i, j + 1), (i + 1, j + 1)]
        };
        let samples = corners.map(|(a, b)| Scalar::from_f32(west.at(a, b).expect("inside")));
        let low = samples.into_iter().fold(Scalar::INFINITY, Scalar::min);
        let high = samples.into_iter().fold(Scalar::NEG_INFINITY, Scalar::max);
        assert!(height >= low && height <= high, "({x}, {z}): {height} in [{low}, {high}]");
    }

    // Outside the square, and a NaN: none.
    let out = [
        (-1e-9, 0.0),
        (2.000_000_1, 1.0),
        (1.0, -0.5),
        (1.0, 2.5),
        (f64::NAN, 1.0),
        (1.0, f64::INFINITY),
    ];
    for (x, z) in out {
        assert_eq!(west.height(Scalar::from_f64(x), Scalar::from_f64(z)), None, "({x}, {z})");
    }
}
