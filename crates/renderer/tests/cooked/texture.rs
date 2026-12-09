//! The texture's golden bytes (`README.md`, "Cooked kinds"; D150), written out by hand
//! from the README, independent of the encoder: the test fails where a byte changes while
//! `FORMAT_VERSION` stays one. What a cook writes from a PNG is `tools/cook`'s golden.

use lactose_asset_api::{Asset, AssetId, Loader};
use lactose_core::ErrorKind;
use lactose_renderer::{Texture, TextureFormat, TextureLoader};

use super::{assert_refused, word};

/// An sRGB texture of three by two with its two mips: six texels, then one.
fn texture() -> Texture {
    Texture {
        format: TextureFormat::Rgba8Srgb,
        width: 3,
        height: 2,
        mips: 2,
        texels: (0..28).collect(),
    }
}

fn golden() -> Vec<u8> {
    [
        &word(1)[..], // the format version
        &word(1),     // format, `Rgba8Srgb`
        &word(3),     // width
        &word(2),     // height
        &word(2),     // mips
        &(0..28).collect::<Vec<u8>>(),
    ]
    .concat()
}

#[test]
fn the_texture_is_its_golden_bytes_at_version_one() {
    assert_eq!(Texture::FORMAT_VERSION, 1, "a new version rewrites this module's bytes");
    let texture = texture();
    texture.validate().unwrap();
    assert_eq!(texture.encode(), golden());
    assert_eq!(Texture::decode(&golden()).unwrap(), texture);

    let unorm = Texture {
        format: TextureFormat::Rgba8Unorm,
        width: 1,
        height: 1,
        mips: 1,
        texels: vec![9, 8, 7, 6],
    };
    let bytes = [&word(1)[..], &word(0), &word(1), &word(1), &word(1), &[9, 8, 7, 6]].concat();
    assert_eq!(unorm.encode(), bytes);
    assert_eq!(Texture::decode(&bytes).unwrap(), unorm);
}

#[test]
fn decode_inverts_encode_and_encode_inverts_decode() {
    let texture = texture();
    assert_eq!(Texture::decode(&texture.encode()).unwrap(), texture);
    let golden = golden();
    assert_eq!(Texture::decode(&golden).unwrap().encode(), golden);
}

#[test]
fn bytes_of_another_version_are_a_version_mismatch() {
    for version in [0, 2, u32::MAX] {
        let mut bytes = golden();
        bytes[..4].copy_from_slice(&word(version));
        assert_refused(Texture::decode(&bytes), ErrorKind::VersionMismatch, "format version");
    }
    assert_refused(Texture::decode(&word(2)), ErrorKind::VersionMismatch, "format version");
}

#[test]
fn bytes_shorter_or_longer_than_their_header_says_are_refused() {
    let golden = golden();
    for length in [0, 3, 4, 19, 20, golden.len() - 1] {
        assert_refused(Texture::decode(&golden[..length]), ErrorKind::InvalidData, "bytes");
    }
    let mut longer = golden.clone();
    longer.push(0);
    assert_refused(Texture::decode(&longer), ErrorKind::InvalidData, "bytes");
    // Sides and mips no texture has are refused by their length first, with no loop of the
    // mip count's length and nothing allocated for them.
    for (at, value) in [(8, u32::MAX), (12, u32::MAX), (16, u32::MAX)] {
        let mut bytes = golden.clone();
        bytes[at..at + 4].copy_from_slice(&word(value));
        assert_refused(Texture::decode(&bytes), ErrorKind::InvalidData, "bytes");
    }
}

#[test]
fn bytes_of_a_texture_validate_refuses_are_refused() {
    let mut bytes = golden();
    bytes[4..8].copy_from_slice(&word(2));
    assert_refused(Texture::decode(&bytes), ErrorKind::InvalidData, "format");
    // Three mips of a texture of three by two, whose full chain is two, with the bytes
    // `Texture::bytes` gives them.
    let mut bytes = golden();
    bytes[16..20].copy_from_slice(&word(3));
    bytes.extend_from_slice(&[0; 4]);
    assert_refused(Texture::decode(&bytes), ErrorKind::InvalidData, "mips");
    // A side above `SIDE_MAX`, the bytes the header asks for given.
    let side = Texture::SIDE_MAX + 1;
    let bytes =
        [&word(1)[..], &word(0), &word(side), &word(1), &word(1), &vec![0; 4 * side as usize]]
            .concat();
    assert_refused(Texture::decode(&bytes), ErrorKind::InvalidData, "width");
}

/// Headers whose texels would number past `u64::MAX` bytes, or near it: `Texture::bytes`
/// saturates, so `decode` and the loader refuse each by its length, with no overflow in a
/// build of either profile.
#[test]
fn a_header_of_any_sides_is_refused_without_a_panic() {
    let huge = [
        (u32::MAX, u32::MAX, 1),
        (0x8000_0000, 0x8000_0000, 32),
        (0x8000_0000, 0x8000_0000, 1),
        (0x4000_0000, 0x4000_0000, 1),
        (u32::MAX, 1, u32::MAX),
        (4097, 4097, 13),
    ];
    for (width, height, mips) in huge {
        let bytes = [word(1), word(1), word(width), word(height), word(mips)].concat();
        assert_refused(Texture::decode(&bytes), ErrorKind::InvalidData, "bytes");
        assert_refused(TextureLoader.load(&bytes, &[]), ErrorKind::InvalidData, "bytes");
    }
    let texture = |width, height, mips| Texture {
        format: TextureFormat::Rgba8Unorm,
        width,
        height,
        mips,
        texels: Vec::new(),
    };
    assert_eq!(texture(u32::MAX, u32::MAX, 1).bytes(), u64::MAX);
    // `4 * 2^62`, `u64::MAX + 1`: saturated; and below it, counts that are not.
    assert_eq!(texture(0x8000_0000, 0x8000_0000, 1).bytes(), u64::MAX);
    assert_eq!(texture(0x8000_0000, 0x4000_0000, 1).bytes(), 1 << 63);
    assert_eq!(texture(0x4000_0000, 0x4000_0000, 1).bytes(), 1 << 62);
    // Every mip one texel: four bytes for each.
    assert_eq!(texture(1, 1, u32::MAX).bytes(), 4 * u64::from(u32::MAX));
}

#[test]
fn the_loader_takes_no_dependency() {
    let golden = golden();
    assert_eq!(TextureLoader.load(&golden, &[]).unwrap(), texture());
    let loaded = TextureLoader.load(&golden, &[AssetId::from_bits(1)]);
    assert_refused(loaded, ErrorKind::InvalidData, "dependencies");
}
