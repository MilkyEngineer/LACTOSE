//! The material's golden bytes (`README.md`, "Cooked kinds"; D150), written out by hand
//! from the README, independent of the encoder: the test fails where a byte changes while
//! `FORMAT_VERSION` stays one.

use lactose_asset_api::{Asset, AssetId, AssetRef, Loader};
use lactose_core::ErrorKind;
use lactose_renderer::{Material, MaterialLoader, MaterialTexture, TextureUse};
use lactose_rhi_api::{AddressMode, Filter, SamplerDesc};

use super::{assert_refused, word};

/// `f32` bits, written out.
const ZERO: [u8; 4] = [0, 0, 0, 0];
const QUARTER: [u8; 4] = [0, 0, 0x80, 0x3E];
const HALF: [u8; 4] = [0, 0, 0, 0x3F];
const THREE_QUARTERS: [u8; 4] = [0, 0, 0x40, 0x3F];
const ONE: [u8; 4] = [0, 0, 0x80, 0x3F];
const TWO: [u8; 4] = [0, 0, 0, 0x40];

const COLOUR: u64 = 0x0102_0304_0506_0708;
const SURFACE: u64 = 0x21;

/// A surface other than zero, each byte distinct: valid bytes, which `admit` refuses.
const SURFACE_NUMBER: u32 = 0x0403_0201;

/// The offset of the first texture word: the version, the surface and twelve factors.
const TEXTURES: usize = 4 + 4 + 12 * 4;

/// A material with three of its four uses textured, two of them by one texture, through
/// samplers whose five settings each differ from their neighbours somewhere.
fn material() -> Material {
    let colour = AssetRef::new(AssetId::from_bits(COLOUR));
    let surface = AssetRef::new(AssetId::from_bits(SURFACE));
    let sampler = |magnify, minify, mip, address_u, address_v| SamplerDesc {
        magnify,
        minify,
        mip,
        address_u,
        address_v,
    };
    let (linear, nearest) = (Filter::Linear, Filter::Nearest);
    let (repeat, clamp) = (AddressMode::Repeat, AddressMode::ClampToEdge);
    let mut textures = [None; 4];
    textures[TextureUse::BaseColour.index()] = Some(MaterialTexture {
        texture: colour,
        sampler: sampler(linear, nearest, linear, clamp, repeat),
    });
    textures[TextureUse::Surface.index()] = Some(MaterialTexture {
        texture: surface,
        sampler: sampler(nearest, linear, nearest, repeat, clamp),
    });
    textures[TextureUse::Emissive.index()] = Some(MaterialTexture {
        texture: colour,
        sampler: sampler(linear, linear, linear, repeat, repeat),
    });
    Material {
        surface: SURFACE_NUMBER,
        base_colour: [1.0, 0.5, 0.25, 0.75],
        emissive: [2.0, 0.0, 0.5],
        alpha_cutoff: 0.25,
        metallic: 0.0,
        roughness: 1.0,
        normal_scale: 0.5,
        occlusion: 0.75,
        textures,
    }
}

/// [`material`]'s bytes, field by field.
fn golden() -> Vec<u8> {
    [
        &word(1)[..],                                   // the format version
        &word(SURFACE_NUMBER),                          // surface
        &[ONE, HALF, QUARTER, THREE_QUARTERS].concat(), // base colour
        &[TWO, ZERO, HALF].concat(),                    // emissive
        &QUARTER,                                       // alpha cut-off
        &ZERO,                                          // metallic
        &ONE,                                           // roughness
        &HALF,                                          // normal scale
        &THREE_QUARTERS,                                // occlusion
        &COLOUR.to_le_bytes(), // base colour: linear, nearest, linear, clamp, repeat
        &[1, 0, 1, 1, 0],
        &[0; 8], // normal: none
        &[0; 5],
        &SURFACE.to_le_bytes(), // surface: nearest, linear, nearest, repeat, clamp
        &[0, 1, 0, 0, 1],
        &COLOUR.to_le_bytes(), // emissive: linear thrice, repeat twice
        &[1, 1, 1, 0, 0],
    ]
    .concat()
}

#[test]
fn the_material_is_its_golden_bytes_at_version_one() {
    assert_eq!(Material::FORMAT_VERSION, 1, "a new version rewrites this module's bytes");
    let material = material();
    material.validate().unwrap();
    let golden = golden();
    assert_eq!(golden.len(), 108);
    assert_eq!(material.encode(), golden);
    assert_eq!(Material::decode(&golden).unwrap(), material);
}

#[test]
fn decode_inverts_encode_and_encode_inverts_decode() {
    let material = material();
    assert_eq!(Material::decode(&material.encode()).unwrap(), material);
    let golden = golden();
    assert_eq!(Material::decode(&golden).unwrap().encode(), golden);
    let untextured = Material { textures: [None; 4], ..material };
    assert_eq!(Material::decode(&untextured.encode()).unwrap(), untextured);
}

#[test]
fn bytes_of_another_version_are_a_version_mismatch() {
    for version in [0, 2, u32::MAX] {
        let mut bytes = golden();
        bytes[..4].copy_from_slice(&word(version));
        assert_refused(Material::decode(&bytes), ErrorKind::VersionMismatch, "format version");
    }
    assert_refused(Material::decode(&word(2)), ErrorKind::VersionMismatch, "format version");
}

#[test]
fn bytes_shorter_or_longer_than_108_are_refused() {
    let golden = golden();
    for length in [0, 3, 4, 107] {
        assert_refused(Material::decode(&golden[..length]), ErrorKind::InvalidData, "bytes");
    }
    let mut longer = golden;
    longer.push(0);
    assert_refused(Material::decode(&longer), ErrorKind::InvalidData, "bytes");
}

/// The one byte string: a sampler byte that names no setting, and a sampler written for no
/// texture, are refused, as is a material `validate` refuses.
#[test]
fn bytes_that_are_not_a_materials_one_string_are_refused() {
    for at in 0..5 {
        let mut bytes = golden();
        bytes[TEXTURES + 8 + at] = 2;
        assert_refused(Material::decode(&bytes), ErrorKind::InvalidData, "textures");
        let mut bytes = golden();
        bytes[TEXTURES + 13 + 8 + at] = 1;
        assert_refused(Material::decode(&bytes), ErrorKind::InvalidData, "textures");
    }
    let mut bytes = golden();
    bytes[36..40].copy_from_slice(&TWO); // the alpha cut-off, above one
    assert_refused(Material::decode(&bytes), ErrorKind::InvalidData, "alpha_cutoff");
}

/// The loader holds the declared dependencies to the textures present, as a set: the two
/// uses of one texture declare it once.
#[test]
fn the_loader_holds_its_dependencies_to_the_textures() {
    let golden = golden();
    let ascending = [SURFACE, COLOUR].map(AssetId::from_bits);
    assert!(ascending[0] < ascending[1]);
    assert_eq!(MaterialLoader.load(&golden, &ascending).unwrap(), material());
    let other = AssetId::from_bits(0x99);
    let others: [&[AssetId]; 5] = [
        &[],
        &ascending[1..],
        &[ascending[1], ascending[0]],
        &[ascending[0], ascending[1], ascending[1]],
        &[ascending[0], ascending[1], other],
    ];
    for declared in others {
        let loaded = MaterialLoader.load(&golden, declared);
        assert_refused(loaded, ErrorKind::InvalidData, "dependencies");
    }
    let untextured = Material { textures: [None; 4], ..material() };
    assert!(MaterialLoader.load(&untextured.encode(), &[]).is_ok());
    let loaded = MaterialLoader.load(&untextured.encode(), &[other]);
    assert_refused(loaded, ErrorKind::InvalidData, "dependencies");
}
