//! The static block's golden bytes (`README.md`, "Cooked kinds"; D150), written out by hand
//! from the README, independent of the encoder: the test fails where a byte changes while
//! `FORMAT_VERSION` stays one. What a cook writes from a scene source is `tools/cook`'s,
//! held to this encoder byte for byte.

use lactose_asset_api::{Asset, AssetId, AssetRef, Loader};
use lactose_core::ErrorKind;
use lactose_math::render::RenderPosition;
use lactose_present_api::RenderTransform;
use lactose_renderer::{StaticBlock, StaticBlockLoader, StaticInstance};

use super::{assert_refused, word};

const FIRST: u64 = 0x0A0B_0C0D_0E0F_1011;
const SECOND: u64 = 0x2122_2324_2526_2728;

fn instance(
    cell: [i32; 3],
    offset: [f32; 3],
    rotation: [f32; 4],
    mesh: u32,
    scale: f32,
) -> StaticInstance {
    let transform = RenderTransform { position: RenderPosition { cell, offset }, rotation };
    StaticInstance { transform, mesh, scale }
}

/// Two meshes and three instances, the second mesh named first and one cell negative, so
/// that no two of a field's values are equal and a swap of two fields shows.
fn block() -> StaticBlock {
    StaticBlock {
        meshes: vec![
            AssetRef::new(AssetId::from_bits(FIRST)),
            AssetRef::new(AssetId::from_bits(SECOND)),
        ],
        instances: vec![
            instance([1, 2, 3], [0.5, -1.5, 32.0], [0.0, 0.0, 0.0, 1.0], 1, 2.0),
            instance([-4, 0, 7], [-32.0, 0.25, 8.0], [0.6, 0.0, 0.0, 0.8], 0, 0.75),
            instance([0, -1, 0], [0.0, -0.0, 1.0], [0.0, 1.0, 0.0, 0.0], 1, 1024.0),
        ],
    }
}

fn float(value: f32) -> [u8; 4] {
    value.to_le_bytes()
}

fn golden() -> Vec<u8> {
    [
        &word(1)[..], // the format version
        &word(2),     // the mesh count
        &word(3),     // the instance count
        &FIRST.to_le_bytes(),
        &SECOND.to_le_bytes(),
        // The first instance: the cell, the offset, the rotation, the mesh and the scale.
        &word(1),
        &word(2),
        &word(3),
        &float(0.5),
        &float(-1.5),
        &float(32.0),
        &float(0.0),
        &float(0.0),
        &float(0.0),
        &float(1.0),
        &word(1),
        &float(2.0),
        // The second.
        &word(0xFFFF_FFFC),
        &word(0),
        &word(7),
        &float(-32.0),
        &float(0.25),
        &float(8.0),
        &float(0.6),
        &float(0.0),
        &float(0.0),
        &float(0.8),
        &word(0),
        &float(0.75),
        // The third, its offset's `-0.0` kept bit for bit.
        &word(0),
        &word(0xFFFF_FFFF),
        &word(0),
        &float(0.0),
        &[0, 0, 0, 0x80],
        &float(1.0),
        &float(0.0),
        &float(1.0),
        &float(0.0),
        &float(0.0),
        &word(1),
        &float(1024.0),
    ]
    .concat()
}

#[test]
fn the_static_block_is_its_golden_bytes_at_version_one() {
    assert_eq!(StaticBlock::FORMAT_VERSION, 1, "a new version rewrites this module's bytes");
    let block = block();
    block.validate().unwrap();
    let golden = golden();
    assert_eq!(golden.len(), 12 + 2 * 8 + 3 * 48);
    assert_eq!(block.encode(), golden);
    let decoded = StaticBlock::decode(&golden).unwrap();
    assert_eq!(decoded, block);
    let offset = decoded.instances[2].transform.position.offset[1];
    assert_eq!(offset.to_bits(), (-0.0f32).to_bits());

    // No mesh and no instance: the header alone.
    let empty = StaticBlock { meshes: Vec::new(), instances: Vec::new() };
    let bytes = [word(1), word(0), word(0)].concat();
    assert_eq!(empty.encode(), bytes);
    assert_eq!(StaticBlock::decode(&bytes).unwrap(), empty);
}

#[test]
fn decode_inverts_encode_and_encode_inverts_decode() {
    let block = block();
    assert_eq!(StaticBlock::decode(&block.encode()).unwrap(), block);
    let golden = golden();
    assert_eq!(StaticBlock::decode(&golden).unwrap().encode(), golden);
}

#[test]
fn bytes_of_another_version_are_a_version_mismatch() {
    for version in [0, 2, u32::MAX] {
        let mut bytes = golden();
        bytes[..4].copy_from_slice(&word(version));
        assert_refused(StaticBlock::decode(&bytes), ErrorKind::VersionMismatch, "format version");
    }
    assert_refused(StaticBlock::decode(&word(2)), ErrorKind::VersionMismatch, "format version");
}

#[test]
fn bytes_shorter_or_longer_than_their_header_says_are_refused() {
    let golden = golden();
    for length in [0, 3, 4, 11, 12, 27, 28, golden.len() - 1] {
        assert_refused(StaticBlock::decode(&golden[..length]), ErrorKind::InvalidData, "bytes");
    }
    let mut longer = golden.clone();
    longer.push(0);
    assert_refused(StaticBlock::decode(&longer), ErrorKind::InvalidData, "bytes");
    // Counts no block holds are refused by their length, with nothing allocated for them.
    for at in [4, 8] {
        let mut bytes = golden.clone();
        bytes[at..at + 4].copy_from_slice(&word(u32::MAX));
        assert_refused(StaticBlock::decode(&bytes), ErrorKind::InvalidData, "bytes");
    }
}

#[test]
fn bytes_of_a_block_validate_refuses_are_refused() {
    let at = |instance: usize, field: usize| 28 + 48 * instance + field;
    let cases: [(usize, [u8; 4], &str); 5] = [
        // A mesh index past the list.
        (at(0, 40), word(2), "instances"),
        // A scale of zero, and one above `SCALE_MAX`.
        (at(1, 44), float(0.0), "scale"),
        (at(2, 44), float(2048.0), "scale"),
        // An offset outside half a cell, and a rotation far from unit length.
        (at(0, 12), float(32.5), "offset"),
        (at(1, 24), float(0.9), "rotation"),
    ];
    for (offset, value, field) in cases {
        let mut bytes = golden();
        bytes[offset..offset + 4].copy_from_slice(&value);
        assert_refused(StaticBlock::decode(&bytes), ErrorKind::InvalidData, field);
    }
    // The meshes out of order.
    let mut bytes = golden();
    bytes[12..20].copy_from_slice(&SECOND.to_le_bytes());
    bytes[20..28].copy_from_slice(&FIRST.to_le_bytes());
    assert_refused(StaticBlock::decode(&bytes), ErrorKind::InvalidData, "meshes");
}

#[test]
fn the_loader_holds_its_dependencies_to_the_meshes() {
    let golden = golden();
    let meshes = [AssetId::from_bits(FIRST), AssetId::from_bits(SECOND)];
    assert_eq!(StaticBlockLoader.load(&golden, &meshes).unwrap(), block());
    let more = [meshes[0], meshes[1], AssetId::from_bits(7)];
    let others: [&[AssetId]; 3] = [&meshes[..1], &[], &more];
    for other in others {
        let loaded = StaticBlockLoader.load(&golden, other);
        assert_refused(loaded, ErrorKind::InvalidData, "dependencies");
    }
}
