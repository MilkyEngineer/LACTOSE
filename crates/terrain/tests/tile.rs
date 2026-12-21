//! The cooked height tile (`README.md`, "The tile"): its bytes, its refusals and its name.

use lactose_asset_api::{AssetId, Loader};
use lactose_core::ErrorKind;
use lactose_ecs::RegionId;
use lactose_physics_api::collision_name;
use lactose_terrain::{HEIGHT_MAX, HeightTile, HeightTileLoader, SIDE_MAX, tile_asset, tile_name};

/// The tile of side 2 on cell `(-1, 3)` whose bytes [`GOLDEN`] states: nine samples, each
/// distinct, so a sample written in another's place moves a byte.
fn golden_tile() -> HeightTile {
    let samples = vec![0.0, 1.0, 2.5, -1.0, 0.5, HEIGHT_MAX, -HEIGHT_MAX, 0.25, 1.5];
    HeightTile::new([-1, 3], 2, samples).expect("the golden tile is valid")
}

/// Written from `README.md`'s table, field by field, and from the IEEE bits of each
/// sample; never from `encode`'s output.
const GOLDEN: [u8; 52] = [
    0x01, 0x00, 0x00, 0x00, // the format version, 1
    0x02, 0x00, 0x00, 0x00, // the side, 2
    0xff, 0xff, 0xff, 0xff, // cell[0], -1
    0x03, 0x00, 0x00, 0x00, // cell[1], 3
    0x00, 0x00, 0x00, 0x00, // sample (0, 0): 0.0
    0x00, 0x00, 0x80, 0x3f, // sample (1, 0): 1.0, 0x3f80_0000
    0x00, 0x00, 0x20, 0x40, // sample (2, 0): 2.5, 0x4020_0000
    0x00, 0x00, 0x80, 0xbf, // sample (0, 1): -1.0, 0xbf80_0000
    0x00, 0x00, 0x00, 0x3f, // sample (1, 1): 0.5, 0x3f00_0000
    0x00, 0x00, 0x80, 0x46, // sample (2, 1): 16,384.0, 0x4680_0000
    0x00, 0x00, 0x80, 0xc6, // sample (0, 2): -16,384.0, 0xc680_0000
    0x00, 0x00, 0x80, 0x3e, // sample (1, 2): 0.25, 0x3e80_0000
    0x00, 0x00, 0xc0, 0x3f, // sample (2, 2): 1.5, 0x3fc0_0000
];

#[test]
fn the_cooked_tile_is_these_bytes() {
    let tile = golden_tile();
    assert_eq!(tile.encode(), GOLDEN, "the tile's bytes are the README's table");
    assert_eq!(HeightTile::cooked_len(2), GOLDEN.len() as u64);
    assert_eq!(HeightTile::decode(&GOLDEN).expect("the golden bytes decode"), tile);
    assert_eq!(tile.origin(), [-2, 6]);
    assert_eq!(tile.at(-2, 6), Some(0.0));
    assert_eq!(tile.at(0, 7), Some(HEIGHT_MAX));
    assert_eq!(tile.at(-1, 8), Some(0.25));
    assert_eq!(tile.at(1, 7), None);
    assert_eq!(tile.at(-2, 5), None);
    // The README's lengths.
    for (side, length) in [(32, 4_372), (128, 66_580), (256, 264_212), (SIDE_MAX, 4_202_516)] {
        assert_eq!(HeightTile::cooked_len(side), length, "side {side}");
    }
}

#[test]
fn every_tile_decodes_to_itself() {
    let subnormal = f32::from_bits(1);
    let tiles = [
        golden_tile(),
        HeightTile::new([0, 0], 1, vec![subnormal, -subnormal, f32::MIN_POSITIVE, 0.0])
            .expect("valid"),
        HeightTile::new([i32::MAX / 2048, -(i32::MAX / 2048)], 1024, vec![7.125; 1025 * 1025])
            .expect("valid"),
        HeightTile::new(
            [5, -7],
            32,
            (0..33 * 33).map(|index| (index as f32 - 500.0) / 64.0).collect(),
        )
        .expect("valid"),
    ];
    for tile in tiles {
        let bytes = tile.encode();
        assert_eq!(bytes.len() as u64, HeightTile::cooked_len(tile.side()));
        let back = HeightTile::decode(&bytes).expect("a tile's own bytes decode");
        let bits =
            |tile: &HeightTile| tile.samples().iter().map(|s| s.to_bits()).collect::<Vec<_>>();
        assert_eq!(bits(&back), bits(&tile), "bit for bit");
        assert_eq!((back.cell(), back.side()), (tile.cell(), tile.side()));
        assert_eq!(back.encode(), bytes);
        let loaded = HeightTileLoader.load(&bytes, &[]).expect("the loader is decode");
        assert_eq!(loaded, tile);
    }
}

/// The error a call answers: its kind and its message.
fn refusal<T: std::fmt::Debug>(result: lactose_core::Result<T>) -> (ErrorKind, String) {
    let error = result.expect_err("refused");
    (error.kind(), error.message().to_owned())
}

/// Asserts `result` is an `InvalidData` naming `rule`.
#[track_caller]
fn invalid<T: std::fmt::Debug>(result: lactose_core::Result<T>, rule: &str) {
    let (kind, message) = refusal(result);
    assert_eq!(kind, ErrorKind::InvalidData, "{message}");
    assert!(message.contains(rule), "`{message}` names `{rule}`");
}

/// The cooked bytes of a head and of samples, as `GOLDEN` is laid out.
fn cooked(version: u32, side: u32, cell: [i32; 2], samples: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for word in [version, side, cell[0] as u32, cell[1] as u32] {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    for sample in samples {
        bytes.extend_from_slice(&sample.to_bits().to_le_bytes());
    }
    bytes
}

#[test]
fn each_rule_is_refused_by_name() {
    let four = [0.0; 4];
    let ok = |cell: [i32; 2], side: u32, samples: Vec<f32>| HeightTile::new(cell, side, samples);

    // The side.
    invalid(ok([0, 0], 0, vec![0.0]), "side, 0, is not from one");
    invalid(ok([0, 0], SIDE_MAX + 1, vec![]), "side, 1025, is not from one");
    // The cell's reach: a tile of side 32 at cell 2^25 ends on 2^30 and is whole, one
    // cell further it is not; and so on z and the negative side.
    assert!(ok([(1 << 25) - 1, 0], 32, vec![0.0; 33 * 33]).is_ok());
    assert!(ok([0, -(1 << 25)], 32, vec![0.0; 33 * 33]).is_ok());
    invalid(ok([1 << 25, 0], 32, vec![0.0; 33 * 33]), "beyond `COORDINATE_MAX` on x");
    invalid(ok([(1 << 25) - 1, 1 << 25], 32, vec![0.0; 33 * 33]), "beyond `COORDINATE_MAX` on z");
    invalid(ok([-(1 << 25) - 1, 0], 32, vec![0.0; 33 * 33]), "beyond `COORDINATE_MAX` on x");
    invalid(ok([0, (1 << 25) + 1], 32, vec![]), "beyond `COORDINATE_MAX` on z");
    // The count.
    invalid(ok([0, 0], 1, vec![0.0; 3]), "holds 4 samples, not 3");
    invalid(ok([0, 0], 1, vec![0.0; 5]), "holds 4 samples, not 5");
    // Each sample's rules, naming the index, in sample order.
    invalid(ok([0, 0], 1, vec![0.0, f32::NAN, 0.0, 0.0]), "sample 1 is not finite");
    invalid(ok([0, 0], 1, vec![0.0, 0.0, f32::INFINITY, 0.0]), "sample 2 is not finite");
    invalid(ok([0, 0], 1, vec![0.0, 0.0, 0.0, f32::NEG_INFINITY]), "sample 3 is not finite");
    invalid(ok([0, 0], 1, vec![-0.0, 0.0, 0.0, 0.0]), "sample 0 is `-0.0`");
    invalid(ok([0, 0], 1, vec![0.0, 0.0, HEIGHT_MAX.next_up(), 0.0]), "sample 2 is over");
    invalid(ok([0, 0], 1, vec![0.0, -HEIGHT_MAX.next_up(), 0.0, 0.0]), "sample 1 is over");
    assert!(ok([0, 0], 1, vec![HEIGHT_MAX, -HEIGHT_MAX, 0.0, 1e-45]).is_ok());
    // The first in the stated order is the answer.
    invalid(ok([1 << 30, 0], 0, vec![]), "side, 0");
    invalid(ok([1 << 30, 0], 1, vec![]), "beyond `COORDINATE_MAX`");
    invalid(ok([0, 0], 1, vec![f32::NAN]), "holds 4 samples");
    invalid(ok([0, 0], 1, vec![0.0, -0.0, f32::NAN, 0.0]), "sample 1 is `-0.0`");
    invalid(ok([0, 0], 1, vec![0.0, 1e9, -0.0, 0.0]), "sample 1 is over");

    // `decode`: the head, then the version, then `new`'s rules with the length in the
    // count's place.
    invalid(HeightTile::decode(&GOLDEN[..15]), "15 bytes ends inside its head of 16");
    invalid(HeightTile::decode(&[]), "0 bytes ends inside its head");
    let (kind, message) = refusal(HeightTile::decode(&cooked(2, 1, [0, 0], &four)));
    assert_eq!(kind, ErrorKind::VersionMismatch, "{message}");
    assert!(message.contains("format version 2"), "{message}");
    let (kind, _) = refusal(HeightTile::decode(&cooked(0, 0, [0, 0], &[])));
    assert_eq!(kind, ErrorKind::VersionMismatch, "the version before the side");
    invalid(HeightTile::decode(&cooked(1, 0, [0, 0], &[])), "side, 0");
    // A side of `u32::MAX` is refused as a side, before a length is computed for it.
    invalid(HeightTile::decode(&cooked(1, u32::MAX, [0, 0], &[])), "is not from one");
    invalid(HeightTile::decode(&cooked(1, 32, [1 << 26, 0], &[])), "beyond `COORDINATE_MAX`");
    invalid(HeightTile::decode(&cooked(1, 1, [0, 0], &[0.0; 3])), "is 32 bytes, not 28");
    let mut long = cooked(1, 1, [0, 0], &four);
    long.push(0);
    invalid(HeightTile::decode(&long), "is 32 bytes, not 33");
    // A head that claims the longest side, with no samples, is refused by its length
    // before anything is allocated for 1025 * 1025 samples.
    invalid(HeightTile::decode(&cooked(1, SIDE_MAX, [0, 0], &[])), "is 4202516 bytes, not 16");
    invalid(
        HeightTile::decode(&cooked(1, 1, [0, 0], &[0.0, 0.0, -0.0, 0.0])),
        "sample 2 is `-0.0`",
    );
    invalid(
        HeightTile::decode(&cooked(1, 1, [0, 0], &[0.0, 0.0, 0.0, f32::NAN])),
        "sample 3 is not finite",
    );
    invalid(HeightTile::decode(&cooked(1, 1, [0, 0], &[0.0, 5e4, 0.0, 0.0])), "sample 1 is over");

    // The loader: `decode`'s refusals, then a dependency.
    invalid(HeightTileLoader.load(&GOLDEN[..3], &[]), "ends inside its head");
    invalid(
        HeightTileLoader.load(&GOLDEN, &[AssetId::from_name("textures/grass.texture")]),
        "names no other asset, and this one names 1",
    );
    // No value holds a `-0.0`: the only zero a tile holds is `0.0`.
    let tile = HeightTile::decode(&cooked(1, 1, [0, 0], &[0.0; 4])).expect("valid");
    assert!(tile.samples().iter().all(|sample| sample.to_bits() == 0));
}

#[test]
fn a_region_names_its_tile() {
    assert_eq!(tile_name(RegionId(42)), "regions/000000000000002a.heights");
    for id in [0, 42, 0xabcd_ef01_2345_6789, u64::MAX, 1 << 63] {
        let region = RegionId(id);
        let name = tile_name(region);
        // `collision_name`'s form, with the tile's ending.
        let collision = collision_name(region);
        let stem = collision.strip_suffix(".collision").expect("the collision's ending");
        assert_eq!(name, format!("{stem}.heights"), "region {id:#x}");
        assert_eq!(name.len(), 32);
        assert!(name[8..24].bytes().all(|byte| byte.is_ascii_digit() || byte.is_ascii_lowercase()));
        assert_eq!(tile_asset(region).id(), AssetId::from_name(&name), "region {id:#x}");
    }
    assert_ne!(tile_asset(RegionId(1)).id(), tile_asset(RegionId(2)).id());
    // In constant evaluation, as `collision_asset` is.
    const TILE: AssetId = tile_asset(RegionId(7)).id();
    assert_eq!(TILE, AssetId::from_name("regions/0000000000000007.heights"));
}
