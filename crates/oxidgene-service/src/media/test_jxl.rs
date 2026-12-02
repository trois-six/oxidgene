//! Small, fictitious JPEG XL pictures, encoded by the tests themselves.
//!
//! Shared by the unit tests of `media` and by `oxidgene-api`'s integration
//! tests (`common::jxl`), which include this file by path. The encoder is a
//! pure-Rust, lossless one (`zune-jpegxl`), so no picture is committed and
//! none is anything but a gradient.

use zune_core::bit_depth::BitDepth;
use zune_core::colorspace::ColorSpace;
use zune_core::options::EncoderOptions;
use zune_jpegxl::JxlSimpleEncoder;

/// The 12-byte signature box a file in the container starts with.
const CONTAINER_SIGNATURE: [u8; 12] = [
    0x00, 0x00, 0x00, 0x0C, b'J', b'X', b'L', b' ', 0x0D, 0x0A, 0x87, 0x0A,
];

/// The colour of pixel `(x, y)` of [`rgb`].
pub fn rgb_at(x: u32, y: u32) -> [u8; 3] {
    [(x % 256) as u8, (y % 256) as u8, 160]
}

/// A `width` × `height` gradient, opaque, as a bare codestream.
pub fn rgb(width: u32, height: u32) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        for x in 0..width {
            pixels.extend_from_slice(&rgb_at(x, y));
        }
    }
    encode(&pixels, width, height, ColorSpace::RGB)
}

/// A `width` × `height` gradient whose alpha is `alpha` everywhere.
pub fn rgba(width: u32, height: u32, alpha: u8) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            pixels.extend_from_slice(&[(x % 256) as u8, (y % 256) as u8, 90, alpha]);
        }
    }
    encode(&pixels, width, height, ColorSpace::RGBA)
}

/// `codestream` wrapped in the ISO BMFF container: its signature box, a
/// file type box and the codestream's own box.
pub fn in_container(codestream: &[u8]) -> Vec<u8> {
    let mut file = CONTAINER_SIGNATURE.to_vec();
    file.extend_from_slice(&20u32.to_be_bytes());
    file.extend_from_slice(b"ftypjxl \0\0\0\0jxl ");
    let size = u32::try_from(codestream.len() + 8).expect("a small fixture");
    file.extend_from_slice(&size.to_be_bytes());
    file.extend_from_slice(b"jxlc");
    file.extend_from_slice(codestream);
    file
}

fn encode(pixels: &[u8], width: u32, height: u32, colour: ColorSpace) -> Vec<u8> {
    let options = EncoderOptions::new(width as usize, height as usize, colour, BitDepth::Eight);
    let mut out = Vec::new();
    JxlSimpleEncoder::new(pixels, options)
        .encode(&mut out)
        .expect("the fixture encodes");
    out
}
