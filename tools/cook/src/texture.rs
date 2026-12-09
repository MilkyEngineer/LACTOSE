//! The texture kind (`README.md`, "The texture kind"): a PNG image decoded by the `png`
//! crate to eight-bit RGBA, and its full chain of mips, uncompressed (decision 5.8, D176).
//!
//! The decoder is integer arithmetic alone and the mips are made with integer arithmetic
//! and `libm`'s `pow`, IEEE operations in software, so an image gives the same texels on
//! every host.

use std::io::Cursor;

use lactose_core::{Error, ErrorKind, Result};
use lactose_renderer::{Texture, TextureFormat};
use png::{BitDepth, ColorType, DecodeOptions, Decoder, Transformations};

use crate::gltf::invalid;

/// The texture of the PNG `bytes`, with every mip, its texels in `format`: refused for
/// bytes that are not a PNG the reader accepts, and for an image `Texture::validate`
/// refuses, a side above `Texture::SIDE_MAX` among them.
pub(crate) fn texture(bytes: &[u8], format: TextureFormat) -> Result<Texture> {
    let (width, height, texels) = decode(bytes)?;
    let mut texture = Texture { format, width, height, mips: 1, texels };
    texture.validate()?;
    texture.mips = width.max(height).ilog2() + 1;
    let mut side = (width, height);
    let mut first = 0;
    for _ in 1..texture.mips {
        let next = ((side.0 / 2).max(1), (side.1 / 2).max(1));
        let mip = halve(&texture.texels[first..], side, next, format);
        first = texture.texels.len();
        texture.texels.extend_from_slice(&mip);
        side = next;
    }
    texture.validate()?;
    Ok(texture)
}

/// The PNG `bytes` as eight-bit RGBA: its width, its height and its texels, rows from the
/// first. Every colour type and bit depth is read: a palette and a grey image of fewer
/// bits are expanded as PNG defines, a `tRNS` chunk is alpha, an image with no alpha is
/// opaque, grey is copied to the three colours, and a sixteen-bit sample `v` is
/// `(255 v + 32767) / 65535`, the nearest eight-bit value. Refused: bytes that are a JPEG
/// (`Unsupported`), an interlaced or animated PNG (`Unsupported`), and anything the
/// decoder refuses, a checksum that does not match among it (`InvalidData`). The colour
/// space chunks (`gAMA`, `sRGB`, `iCCP`, `cHRM`) are not read: the use decides it.
pub(crate) fn decode(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>)> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Err(Error::new(
            ErrorKind::Unsupported,
            "a JPEG image, which the cooker does not read: its decoders differ by host; export \
             it as a PNG",
        ));
    }
    let mut options = DecodeOptions::default();
    // The default skips the zlib stream's Adler-32; a damaged file is refused, not read.
    options.set_ignore_checksums(false);
    options.set_ignore_text_chunk(true);
    options.set_ignore_iccp_chunk(true);
    let mut decoder = Decoder::new_with_options(Cursor::new(bytes), options);
    decoder.set_transformations(Transformations::EXPAND | Transformations::ALPHA);
    let mut reader = decoder.read_info().map_err(png_error)?;
    let info = reader.info();
    let (width, height) = (info.width, info.height);
    if info.interlaced {
        return Err(Error::new(
            ErrorKind::Unsupported,
            "an interlaced PNG, which the cooker does not read: export it without interlacing",
        ));
    }
    if info.animation_control.is_some() {
        return Err(Error::new(
            ErrorKind::Unsupported,
            "an animated PNG, which the cooker does not read: a texture is one image",
        ));
    }
    // Refused before the decoder allocates for it.
    for side in [width, height] {
        if side > Texture::SIDE_MAX {
            return Err(invalid(format!(
                "an image of {width} by {height}, where a side is at most {}",
                Texture::SIDE_MAX
            )));
        }
    }
    let (colour, depth) = reader.output_color_type();
    let size = reader.output_buffer_size().ok_or_else(|| invalid("an image too large to hold"))?;
    let mut samples = vec![0; size];
    let frame = reader.next_frame(&mut samples).map_err(png_error)?;
    samples.truncate(frame.buffer_size());
    let channels = match colour {
        ColorType::Rgba => 4,
        ColorType::GrayscaleAlpha => 2,
        other => unreachable!("`EXPAND | ALPHA` writes RGBA or grey and alpha, not {other:?}"),
    };
    let eight: Vec<u8> = match depth {
        BitDepth::Eight => samples,
        BitDepth::Sixteen => samples
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&sample| {
                let value = u32::from(u16::from_be_bytes(sample));
                // At most 255, so the cast keeps every bit.
                ((255 * value + 32_767) / 65_535) as u8
            })
            .collect(),
        other => unreachable!("`EXPAND` writes eight or sixteen bits a sample, not {other:?}"),
    };
    let texels = if channels == 4 {
        eight
    } else {
        eight
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[grey, alpha]| [grey, grey, grey, alpha])
            .collect()
    };
    Ok((width, height, texels))
}

/// The mip below `texels`, a mip of `side`, at `next`: each texel the mean of the two by
/// two at twice its coordinates, the one row or column counted twice where a side is one;
/// where a side is odd and above one, its last row or column enters no texel below. A colour
/// channel of an sRGB texture is averaged in linear light and encoded again, rounded to
/// the nearest; alpha, and every channel of a linear texture, is the integer mean rounded
/// half up.
fn halve(texels: &[u8], side: (u32, u32), next: (u32, u32), format: TextureFormat) -> Vec<u8> {
    let linear = matches!(format, TextureFormat::Rgba8Srgb).then(srgb_to_linear);
    let (width, height) = (side.0 as usize, side.1 as usize);
    let mut out = Vec::with_capacity(4 * next.0 as usize * next.1 as usize);
    for y in 0..next.1 as usize {
        let rows = [2 * y, (2 * y + 1).min(height - 1)];
        for x in 0..next.0 as usize {
            let columns = [2 * x, (2 * x + 1).min(width - 1)];
            let firsts = [(0, 0), (0, 1), (1, 0), (1, 1)]
                .map(|(row, column)| 4 * (rows[row] * width + columns[column]));
            for channel in 0..4 {
                let samples = firsts.map(|first| texels[first + channel]);
                out.push(match &linear {
                    Some(table) if channel < 3 => {
                        // Summed in one order, so the bits are the same on every host.
                        let sum: f64 = samples.iter().map(|&s| table[usize::from(s)]).sum();
                        linear_to_srgb(sum / 4.0)
                    }
                    _ => {
                        let sum: u32 = samples.iter().copied().map(u32::from).sum();
                        // At most 255.
                        ((sum + 2) / 4) as u8
                    }
                });
            }
        }
    }
    out
}

/// Each eight-bit sRGB value's linear light, by the sRGB curve (IEC 61966-2-1).
fn srgb_to_linear() -> [f64; 256] {
    core::array::from_fn(|value| {
        let encoded = value as f64 / 255.0;
        if encoded <= 0.040_45 {
            encoded / 12.92
        } else {
            libm::pow((encoded + 0.055) / 1.055, 2.4)
        }
    })
}

/// The eight-bit sRGB value nearest `linear`, from zero to one.
fn linear_to_srgb(linear: f64) -> u8 {
    let encoded = if linear <= 0.003_130_8 {
        12.92 * linear
    } else {
        1.055 * libm::pow(linear, 1.0 / 2.4) - 0.055
    };
    // Within zero to 255 after the clamp, so the cast keeps the value.
    (encoded * 255.0).round().clamp(0.0, 255.0) as u8
}

fn png_error(error: png::DecodingError) -> Error {
    invalid(format!("not a PNG the cooker reads: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The curve and its inverse agree at every eight-bit value, so a mip of one colour is
    /// that colour.
    #[test]
    fn each_srgb_value_survives_the_round_trip_through_linear_light() {
        let table = srgb_to_linear();
        for value in 0..=255u8 {
            assert_eq!(linear_to_srgb(table[usize::from(value)]), value);
        }
    }

    #[test]
    fn a_mip_is_the_mean_of_the_texels_it_covers() {
        // Two by one: the mean of the two, rounded half up, in a linear texture.
        let texels = [0, 10, 255, 1, 3, 11, 255, 2];
        assert_eq!(halve(&texels, (2, 1), (1, 1), TextureFormat::Rgba8Unorm), [2, 11, 255, 2]);
        // Black and white average to the sRGB value of half the light, 188; alpha linearly.
        let texels = [0, 0, 0, 0, 255, 255, 255, 255];
        assert_eq!(halve(&texels, (2, 1), (1, 1), TextureFormat::Rgba8Srgb), [188, 188, 188, 128]);
        // Three by three to one: the last row and column are left out where the next mip
        // has a texel for each two.
        let mut texels = vec![0; 4 * 9];
        texels[4 * 8] = 200;
        assert_eq!(halve(&texels, (3, 3), (1, 1), TextureFormat::Rgba8Unorm), [0, 0, 0, 0]);
    }
}
