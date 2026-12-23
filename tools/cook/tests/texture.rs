//! The texture kind (`README.md`, "The texture kind"): the committed PNG images of
//! `tests/images`, each of another colour type or bit depth, decoded by the cooker to the
//! golden bytes written here by hand, mips included; and each PNG the cooker refuses.
//!
//! The images, and what each holds:
//!
//! - `rgba8.png`: 2 by 2, RGBA, eight bits, rows `(255 0 0 255) (0 255 0 128)` and
//!   `(0 0 255 0) (255 255 0 40)`, with an `sRGB` and a `gAMA` chunk, which are not read;
//! - `palette.png`: 2 by 1, a palette of two bits a texel, `(255 0 0)` and `(0 0 255)`,
//!   the first half transparent by `tRNS` (128);
//! - `sixteen.png`: 1 by 2, RGB, sixteen bits, `(0 0x8000 0xffff)` then
//!   `(0x1234 0xff 0x80)`;
//! - `grey.png`: 2 by 1, grey, four bits, 3 and 15, which PNG scales to 51 and 255;
//! - `grey-alpha.png`: 1 by 1, grey and alpha, eight bits, `(100 50)`;
//! - `interlaced.png`: 1 by 1, RGBA, Adam7; `animated.png`: 1 by 1, RGBA, with `acTL`.
//!
//! The golden bytes are checked through the published version, the hash of the cooked
//! header and bytes, so a decode that differs on any host fails there.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use crate::common;

use common::{Env, Gltf, image, median_us, version_of};
use lactose_asset_api::{IoBudget, Loader as _};
use lactose_cook::{cook, cook_in_memory};
use lactose_core::{Error, ErrorKind};
use lactose_renderer::{Texture, TextureFormat, TextureLoader};
use serde_json::json;

/// A quad of two primitives: the first's material uses `rgba8` as base colour,
/// `palette` as normal, `sixteen` as surface and `grey` as emissive; the second's,
/// `grey-alpha` as base colour and `rgba8` as normal.
pub(crate) fn textured() -> Vec<(String, Vec<u8>)> {
    let mut gltf = Gltf::default();
    let positions = gltf.floats("VEC3", &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
    let normals = gltf.floats("VEC3", &[0.0, 1.0, 0.0].repeat(3));
    let primitive = |material: usize| json!({ "attributes": { "POSITION": positions, "NORMAL": normals }, "material": material });
    gltf.json["meshes"] = json!([{ "primitives": [primitive(0), primitive(1)] }]);
    gltf.json["nodes"] = json!([{ "mesh": 0 }]);
    let use_of = |index: usize| json!({ "index": index });
    gltf.json["materials"] = json!([
        {
            "pbrMetallicRoughness": {
                "baseColorTexture": use_of(0),
                "metallicRoughnessTexture": use_of(2),
            },
            "normalTexture": use_of(1),
            "emissiveTexture": use_of(3),
        },
        { "pbrMetallicRoughness": { "baseColorTexture": use_of(4) }, "normalTexture": use_of(0) },
    ]);
    let names = ["rgba8", "palette", "sixteen", "grey", "grey-alpha"];
    gltf.json["textures"] =
        json!((0..names.len()).map(|source| json!({ "source": source })).collect::<Vec<_>>());
    let images: Vec<_> = names.iter().map(|name| json!({ "uri": format!("{name}.png") })).collect();
    gltf.json["images"] = json!(images);
    let mut files = gltf.files("textured");
    for name in names {
        files.push((format!("{name}.png"), image(&format!("{name}.png"))));
    }
    files
}

/// A texture's golden bytes: the header's five words, then the texels of every mip.
fn golden(format: u32, width: u32, height: u32, mips: u32, texels: &[u8]) -> Vec<u8> {
    let mut bytes: Vec<u8> =
        [1, format, width, height, mips].iter().flat_map(|word: &u32| word.to_le_bytes()).collect();
    bytes.extend_from_slice(texels);
    bytes
}

const LINEAR: u32 = 0;
const SRGB: u32 = 1;

/// Each image decoded to its golden bytes in the format of its use: every colour type,
/// two bit depths below eight, sixteen bits, `tRNS` alpha, and the mips of a linear and of
/// an sRGB texture.
#[test]
fn each_image_cooks_to_its_golden_bytes() {
    let env = Env::new("texture-golden");
    let sources = env.dir.join("sources");
    env.write_owned(&sources, &textured());
    let pack = env.dir.join("textured.pack");
    let published = env.wait(cook(&env.io, &sources, &pack, None)).unwrap();
    #[rustfmt::skip]
    let cases = [
        // sRGB: each colour channel's mip is the mean in linear light, `(0 + 1) / 2` to 188
        // and `1 / 4` to 137; alpha is the mean, rounded half up, 425 / 4 to 106.
        ("rgba8.srgb.texture", golden(SRGB, 2, 2, 2, &[
            255, 0, 0, 255,   0, 255, 0, 128,
            0, 0, 255, 0,     255, 255, 0, 40,
            188, 188, 137, 106,
        ])),
        // Linear: every channel the integer mean, rounded half up.
        ("rgba8.linear.texture", golden(LINEAR, 2, 2, 2, &[
            255, 0, 0, 255,   0, 255, 0, 128,
            0, 0, 255, 0,     255, 255, 0, 40,
            128, 128, 64, 106,
        ])),
        // The palette expanded, `tRNS` giving the first entry's alpha and the second none,
        // so opaque; one row, so the mip's row is the row twice.
        ("palette.linear.texture", golden(LINEAR, 2, 1, 2, &[
            255, 0, 0, 128,   0, 0, 255, 255,
            128, 0, 128, 192,
        ])),
        // Sixteen bits to eight, `(255 v + 32767) / 65535`; no alpha, so opaque.
        ("sixteen.linear.texture", golden(LINEAR, 1, 2, 2, &[
            0, 128, 255, 255,
            18, 1, 0, 255,
            9, 65, 128, 255,
        ])),
        // Grey copied to the three colours; the mip of 51 and 255 in linear light is 190.
        ("grey.srgb.texture", golden(SRGB, 2, 1, 2, &[
            51, 51, 51, 255,  255, 255, 255, 255,
            190, 190, 190, 255,
        ])),
        ("grey-alpha.srgb.texture", golden(SRGB, 1, 1, 1, &[100, 100, 100, 50])),
    ];
    for (name, bytes) in cases {
        let asset = common::published(&published, name);
        assert_eq!(asset.version, version_of::<Texture>(&bytes, &[]), "{name}");
    }
    let textures = published.iter().filter(|asset| asset.name.ends_with(".texture")).count();
    assert_eq!(textures, 6);
}

/// The CRC-32 of PNG's chunks (ISO 3309), bit by bit.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// `rgba8.png` with its width made `width`, its header's CRC made again.
fn resized(width: u32, height: u32) -> Vec<u8> {
    let mut png = image("rgba8.png");
    // The signature (8), the header's length (4), then `IHDR` and its 13 bytes.
    png[16..20].copy_from_slice(&width.to_be_bytes());
    png[20..24].copy_from_slice(&height.to_be_bytes());
    let crc = crc32(&png[12..29]);
    png[29..33].copy_from_slice(&crc.to_be_bytes());
    png
}

/// A PNG of one colour, `side` texels a side: a few kilobytes, whatever it cooks to.
fn one_colour(side: u32) -> Vec<u8> {
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, side, side);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&vec![255; 4 * (side * side) as usize]).unwrap();
    writer.finish().unwrap();
    png
}

/// An asset whose cooked bytes pass the window a store has in flight is refused by both
/// entries, naming the source and both figures, whatever its source weighs: a square of 2,048
/// texels with its mips, from a file a hundredth of the window. The unit test in `src/assets.rs`
/// holds the figure to the byte.
#[test]
fn an_asset_over_the_stores_window_is_refused() {
    let window = IoBudget::STREAMED.in_flight_bytes;
    let image = one_colour(2048);
    assert!((image.len() as u64) < window / 100, "{} bytes", image.len());
    let texels: u64 = (0..12).map(|mip| (2048_u64 >> mip).pow(2)).sum();
    let env = Env::new("over-the-window");
    let error = refused_image(&env, "over", image.clone());
    assert_eq!(error.kind(), ErrorKind::InvalidData, "{error}");
    let says = format!(
        "rgba8.png: `rgba8.linear.texture` is {} cooked bytes, where a store has at most \
         {window} in flight",
        20 + 4 * texels
    );
    assert!(error.message().starts_with(&says), "{error}");

    let mut files: BTreeMap<String, Vec<u8>> = textured().into_iter().collect();
    files.insert("rgba8.png".to_owned(), image);
    let held = cook_in_memory(&files).unwrap_err();
    assert_eq!((held.kind(), held.message()), (error.kind(), error.message()));
}

/// `rgba8.png` with its zlib stream's Adler-32 changed and its `IDAT` chunk's CRC written
/// again: wrong in the Adler-32 alone, which `rgba8.png` itself, the control, is not.
fn adler_damaged() -> Vec<u8> {
    let mut png = image("rgba8.png");
    let chunk = png.windows(4).position(|kind| kind == b"IDAT").expect("an `IDAT` chunk");
    // The one `IDAT` chunk ends with its CRC, before the `IEND` chunk's 12 bytes; its data
    // ends with the Adler-32.
    let crc = png.len() - 12 - 4;
    png[crc - 1] ^= 1;
    let sum = crc32(&png[chunk..crc]);
    png[crc..crc + 4].copy_from_slice(&sum.to_be_bytes());
    png
}

/// `textured()` with `rgba8.png` made `bytes`: the cook's refusal, checking nothing is
/// written.
fn refused_image(env: &Env, name: &str, bytes: Vec<u8>) -> Error {
    let mut files = textured();
    let at = files.iter().position(|(path, _)| path == "rgba8.png").unwrap();
    files[at].1 = bytes;
    let sources = env.dir.join(name);
    env.write_owned(&sources, &files);
    let pack = env.dir.join(format!("{name}.pack"));
    let error = env.wait(cook(&env.io, &sources, &pack, None)).expect_err("the cook is refused");
    let read = env.wait(env.io.read_file(&pack)).expect_err("no pack is written");
    assert_eq!(read.kind(), ErrorKind::NotFound);
    error
}

/// Each PNG the cooker refuses, named by its path: interlaced, animated, a JPEG under a
/// PNG's name, a damaged file, and a side above `Texture::SIDE_MAX`.
#[test]
fn each_refused_image() {
    let mut damaged = image("rgba8.png");
    // The last byte of the `IDAT` chunk's CRC, eight bytes before the `IEND` chunk's 12.
    let crc = damaged.len() - 13;
    damaged[crc] ^= 1;
    let mut truncated = image("rgba8.png");
    truncated.truncate(truncated.len() - 20);
    let cases = [
        ("interlaced", image("interlaced.png"), ErrorKind::Unsupported, "an interlaced PNG"),
        ("animated", image("animated.png"), ErrorKind::Unsupported, "an animated PNG"),
        ("jpeg", b"\xFF\xD8\xFF\xE0\0\x10JFIF\0".to_vec(), ErrorKind::Unsupported, "a JPEG image"),
        ("damaged", damaged, ErrorKind::InvalidData, "not a PNG the cooker reads"),
        ("truncated", truncated, ErrorKind::InvalidData, "not a PNG the cooker reads"),
        ("not a png", b"hello".to_vec(), ErrorKind::InvalidData, "not a PNG the cooker reads"),
        ("adler", adler_damaged(), ErrorKind::InvalidData, "not a PNG the cooker reads"),
        ("too wide", resized(4097, 2), ErrorKind::InvalidData, "an image of 4097 by 2"),
        ("too tall", resized(2, 4097), ErrorKind::InvalidData, "an image of 2 by 4097"),
    ];
    let env = Env::new("texture-refusals");
    for (case, bytes, kind, words) in cases {
        let error = refused_image(&env, &case.replace(' ', "-"), bytes);
        assert_eq!(error.kind(), kind, "{case}: {error}");
        assert!(error.message().starts_with("rgba8.png: "), "{case}: {error}");
        assert!(error.message().contains(words), "{case}: {error}");
    }
}

/// Row 136: one call of `TextureLoader::load` on an sRGB texture with every mip, at sides
/// of 512, 1,024, 2,048 and `Texture::SIDE_MAX`, 4,096, texels, against section 5.1's
/// 0.5 ms slice. The median of 101 calls each. It is the store's one synchronous call: the
/// call `ErasedLoader::load_checked` makes after the kind's and the cooked format's checks.
/// The store hashes the bytes before it, through `VersionCheck` in pieces with a yield
/// between them (D173), never in one call, so no hash is timed here. The plan's scene names
/// no texture size, so the figure is given at three, and at the largest the kind holds.
#[test]
#[ignore = "a measurement: `--run-ignored only --release --no-capture`"]
fn the_texture_kind_loads_against_the_slice() {
    for side in [512_u32, 1024, 2048, Texture::SIDE_MAX] {
        let mips = side.ilog2() + 1;
        let texels = (0..mips).map(|mip| 4 * u64::from((side >> mip).max(1)).pow(2)).sum::<u64>();
        // Texels that do not compress: the loader's call is a copy and a check of the length.
        let mut state = 0x9E37_79B9_u32;
        let texels: Vec<u8> = (0..texels)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state as u8
            })
            .collect();
        let texture =
            Texture { format: TextureFormat::Rgba8Srgb, width: side, height: side, mips, texels };
        let bytes = texture.encode();
        assert_eq!(TextureLoader.load(&bytes, &[]).unwrap(), texture);
        let loader_us = median_us(|| {
            _ = TextureLoader.load(&bytes, &[]).unwrap();
        });
        println!("measure: texture_load_us.{side} {loader_us:.2} ({} bytes)", bytes.len());
    }
}
