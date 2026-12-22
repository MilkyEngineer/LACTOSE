//! The heights file and the cut (`README.md`, "The heights file", "The cut"): its bytes,
//! its refusals and `region_side`'s, and the cut from it to a region's tile.

use lactose_core::{ErrorKind, Result};
use lactose_math::Scalar;
use lactose_terrain::{CellRect, HEIGHT_MAX, HeightSource, region_side};

/// The heights from `(-2, 5)` over `(1, 2)` whose bytes [`GOLDEN`] states: six samples, a
/// `-0.0` among them, which the file holds as it is.
fn golden_source() -> HeightSource {
    HeightSource::new([-2, 5], [1, 2], vec![1.0, -2.0, 0.5, 3.0, -0.0, 8.0])
        .expect("the golden heights are valid")
}

/// Written from `README.md`'s table and the IEEE bits of each sample; never from
/// `encode`'s output.
const GOLDEN: [u8; 52] = [
    b'h', b'e', b'i', b'g', b'h', b't', b's', 0x00, // `MAGIC`
    0x01, 0x00, 0x00, 0x00, // `VERSION`, 1
    0xfe, 0xff, 0xff, 0xff, // origin[0], -2
    0x05, 0x00, 0x00, 0x00, // origin[1], 5
    0x01, 0x00, 0x00, 0x00, // extent[0], 1
    0x02, 0x00, 0x00, 0x00, // extent[1], 2
    0x00, 0x00, 0x80, 0x3f, // sample (0, 0): 1.0
    0x00, 0x00, 0x00, 0xc0, // sample (1, 0): -2.0
    0x00, 0x00, 0x00, 0x3f, // sample (0, 1): 0.5
    0x00, 0x00, 0x40, 0x40, // sample (1, 1): 3.0
    0x00, 0x00, 0x00, 0x80, // sample (0, 2): -0.0
    0x00, 0x00, 0x00, 0x41, // sample (1, 2): 8.0
];

#[test]
fn the_heights_file_is_these_bytes() {
    let source = golden_source();
    assert_eq!(source.encode(), GOLDEN, "the file's bytes are the README's table");
    let back = HeightSource::decode(&GOLDEN).expect("the golden bytes decode");
    assert_eq!((back.origin(), back.extent()), ([-2, 5], [1, 2]));
    let bits =
        |source: &HeightSource| source.samples().iter().map(|s| s.to_bits()).collect::<Vec<_>>();
    assert_eq!(bits(&back), bits(&source), "bit for bit, the `-0.0` kept");
    assert_eq!(back.encode(), GOLDEN);
    assert_eq!(HeightSource::HEAD_BYTES, 28);
    assert_eq!(HeightSource::ENDING, ".heightfield");
}

/// Asserts `result` is an `InvalidData` naming `rule`.
#[track_caller]
fn invalid<T: std::fmt::Debug>(result: Result<T>, rule: &str) {
    let error = result.expect_err("refused");
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{}", error.message());
    assert!(error.message().contains(rule), "`{}` names `{rule}`", error.message());
}

/// A file's bytes, as `GOLDEN` is laid out, from its fields.
fn file(
    magic: &[u8],
    version: u32,
    origin: [i32; 2],
    extent: [u32; 2],
    samples: &[f32],
) -> Vec<u8> {
    let mut bytes = magic.to_vec();
    for word in [version, origin[0] as u32, origin[1] as u32, extent[0], extent[1]] {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    for sample in samples {
        bytes.extend_from_slice(&sample.to_bits().to_le_bytes());
    }
    bytes
}

#[test]
fn each_rule_is_refused_by_name() {
    let new = |origin: [i32; 2], extent: [u32; 2], samples: Vec<f32>| {
        HeightSource::new(origin, extent, samples)
    };
    // The extent.
    invalid(new([0, 0], [0, 1], vec![0.0; 2]), "extent along x is zero");
    invalid(new([0, 0], [1, 0], vec![0.0; 2]), "extent along z is zero");
    // The rectangle: to 2^30 is inside, a metre further is not, on either side.
    assert!(new([(1 << 30) - 1, -(1 << 30)], [1, 1], vec![0.0; 4]).is_ok());
    invalid(new([1 << 30, 0], [1, 1], vec![0.0; 4]), "beyond `COORDINATE_MAX` on x");
    invalid(new([0, -(1 << 30) - 1], [1, 1], vec![0.0; 4]), "beyond `COORDINATE_MAX` on z");
    invalid(new([0, 0], [1, u32::MAX], vec![]), "beyond `COORDINATE_MAX` on z");
    // The count.
    invalid(new([0, 0], [2, 1], vec![0.0; 5]), "hold 6 samples, not 5");
    // Each sample, naming its index, in sample order; a `-0.0` is accepted.
    invalid(new([0, 0], [1, 1], vec![0.0, 0.0, f32::NAN, 0.0]), "sample 2 is not finite");
    invalid(new([0, 0], [1, 1], vec![f32::INFINITY, 0.0, 0.0, 0.0]), "sample 0 is not finite");
    invalid(new([0, 0], [1, 1], vec![0.0, 0.0, 0.0, -HEIGHT_MAX.next_up()]), "sample 3 is over");
    invalid(new([0, 0], [1, 1], vec![0.0, 1e5, f32::NAN, 0.0]), "sample 1 is over");
    assert!(new([0, 0], [1, 1], vec![-0.0, HEIGHT_MAX, -HEIGHT_MAX, 0.0]).is_ok());
    // The first in the stated order is the answer.
    invalid(new([1 << 30, 0], [0, 1], vec![]), "extent along x is zero");
    invalid(new([1 << 30, 0], [1, 1], vec![]), "beyond `COORDINATE_MAX`");
    invalid(new([0, 0], [1, 1], vec![f32::NAN]), "hold 4 samples, not 1");

    // `decode`: the head and the magic, then the version, then `new`'s rules with the
    // length in the count's place.
    invalid(HeightSource::decode(&GOLDEN[..27]), "27 bytes ends inside its head of 28");
    invalid(HeightSource::decode(b"heights"), "ends inside its head");
    let four = [0.0; 4];
    invalid(
        HeightSource::decode(&file(b"heights\x01", 1, [0, 0], [1, 1], &four)),
        "does not begin",
    );
    invalid(HeightSource::decode(&file(b"Heights\0", 1, [0, 0], [1, 1], &four)), "does not begin");
    let error = HeightSource::decode(&file(b"heights\0", 7, [0, 0], [0, 0], &[]))
        .expect_err("another version");
    assert_eq!(error.kind(), ErrorKind::VersionMismatch, "{}", error.message());
    assert!(error.message().contains("version 7"), "{}", error.message());
    invalid(HeightSource::decode(&file(b"heights\0", 1, [0, 0], [1, 0], &[])), "along z is zero");
    invalid(HeightSource::decode(&file(b"heights\0", 1, [0, 0], [u32::MAX, 1], &[])), "beyond");
    invalid(
        HeightSource::decode(&file(b"heights\0", 1, [0, 0], [1, 1], &[0.0; 3])),
        "is 44 bytes, not 40",
    );
    // The widest file inside the lattice, claimed by a head alone: refused by its length,
    // before anything is allocated for its samples.
    invalid(
        HeightSource::decode(&file(
            b"heights\0",
            1,
            [-(1 << 30), -(1 << 30)],
            [1 << 31, 1 << 31],
            &[],
        )),
        "not 28",
    );
    invalid(
        HeightSource::decode(&file(b"heights\0", 1, [0, 0], [1, 1], &[0.0, f32::NAN, 0.0, 0.0])),
        "sample 1 is not finite",
    );

    // `region_side`: not finite, not whole, not above zero, over `SIDE_MAX`, not a
    // multiple of 32.
    let side = |metres: f64| region_side(Scalar::from_f64(metres));
    invalid(side(f64::NAN), "is not finite");
    invalid(side(f64::INFINITY), "is not finite");
    invalid(side(128.5), "is not a whole number of metres");
    invalid(side(0.0), "is not above zero");
    invalid(side(-0.0), "is not above zero");
    invalid(side(-32.0), "is not above zero");
    invalid(side(1056.0), "is over `SIDE_MAX`");
    invalid(side(1e300), "is over `SIDE_MAX`");
    invalid(side(48.0), "is not a multiple of `clipmap::COARSEST`");
    invalid(side(16.0), "is not a multiple of `clipmap::COARSEST`");
    invalid(side(-0.5), "is not a whole number");
    for metres in [32, 64, 96, 128, 256, 1024] {
        assert_eq!(side(f64::from(metres)).expect("a side a terrain lies under"), metres);
    }

    // `cells`: the side as `region_side` holds it, then whole cells.
    let source = HeightSource::new([-64, 32], [128, 32], vec![0.0; 129 * 33]).expect("valid");
    invalid(source.cells(0), "is not above zero");
    invalid(source.cells(1056), "is over `SIDE_MAX`");
    invalid(source.cells(48), "is not a multiple of `clipmap::COARSEST`");
    invalid(source.cells(64), "origin on z, 32, is not a multiple of the region side 64");
    let source = HeightSource::new([-64, 64], [96, 64], vec![0.0; 97 * 65]).expect("valid");
    invalid(source.cells(64), "extent along x, 96, is not a multiple of the region side 64");
    invalid(source.tile([0, 1], 64), "extent along x");
    let source = HeightSource::new([-32, 0], [64, 32], vec![0.0; 65 * 33]).expect("valid");
    invalid(source.cells(64), "origin on x, -32");
    assert_eq!(source.cells(32).expect("whole cells"), CellRect { first: [-1, 0], count: [2, 1] });
}

/// A sample whose bits differ from every neighbour's: a pattern over the point, with a
/// `-0.0`, a subnormal and the bounds among them.
fn pattern(x: i32, z: i32) -> f32 {
    match (x, z) {
        (0, 5) | (-32, 0) | (31, 32) => -0.0,
        (1, 1) => f32::from_bits(3),
        (-1, 2) => HEIGHT_MAX,
        (2, 30) => -HEIGHT_MAX,
        _ => ((x * 31 + z * 17).rem_euclid(97) as f32 - 48.0) / 8.0 + (x as f32) / 1024.0,
    }
}

#[test]
fn the_cut_copies_and_neighbours_agree() {
    // Two cells of 32 m along x and one along z, from (-32, 0).
    let (origin, extent) = ([-32, 0], [64u32, 32u32]);
    let mut samples = Vec::new();
    for j in 0..=extent[1] as i32 {
        for i in 0..=extent[0] as i32 {
            samples.push(pattern(origin[0] + i, origin[1] + j));
        }
    }
    let source = HeightSource::new(origin, extent, samples).expect("valid");
    assert_eq!(source.cells(32).expect("whole"), CellRect { first: [-1, 0], count: [2, 1] });

    let west = source.tile([-1, 0], 32).expect("whole").expect("covered");
    let east = source.tile([0, 0], 32).expect("whole").expect("covered");
    for (tile, cell) in [(&west, [-1, 0]), (&east, [0, 0])] {
        assert_eq!((tile.cell(), tile.side()), (cell, 32));
        assert_eq!(tile.samples().len(), 33 * 33, "every sample, both edges included");
        let [ox, oz] = tile.origin();
        for j in 0..=32 {
            for i in 0..=32 {
                let (x, z) = (ox + i, oz + j);
                let cut = tile.at(x, z).expect("inside").to_bits();
                let held = pattern(x, z);
                let expected = if held == 0.0 { 0 } else { held.to_bits() };
                assert_eq!(cut, expected, "the sample at ({x}, {z}), copied");
                assert_eq!(tile.samples()[(j * 33 + i) as usize].to_bits(), expected);
            }
        }
    }
    // The shared edge, x = 0, is the same bits in both, the `-0.0` at (0, 5) as `0.0`.
    for z in 0..=32 {
        assert_eq!(west.at(0, z).map(f32::to_bits), east.at(0, z).map(f32::to_bits), "z = {z}");
    }
    assert_eq!(east.at(0, 5).map(f32::to_bits), Some(0));
    assert_eq!(west.at(-32, 0).map(f32::to_bits), Some(0));

    // Outside the rectangle: no tile.
    for cell in [[-2, 0], [1, 0], [0, 1], [0, -1], [-1, -1], [i32::MAX, i32::MIN]] {
        assert_eq!(source.tile(cell, 32).expect("whole"), None, "cell {cell:?}");
    }
    // The same heights under a side they do not cover whole: refused, as `cells` is.
    invalid(source.tile([0, 0], 64), "origin on x, -32");
    // A grid of one cell, the whole rectangle: the cut is the source.
    let whole = HeightSource::new([0, 0], [32, 32], vec![1.5; 33 * 33]).expect("valid");
    let tile = whole.tile([0, 0], 32).expect("whole").expect("covered");
    assert_eq!(tile.samples(), whole.samples());
}
