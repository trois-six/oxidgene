//! JPEG XL pictures: told apart by their signature, measured from their
//! header, and decoded band by band (`docs/architecture.md` §4.4).
//!
//! `image` has no JPEG XL decoder, so these pictures take their own path to
//! the same [`DynamicImage`] every other format reaches, and from there the
//! same thumbnails, cards and crops. The decoder is `jxl-oxide`, in pure
//! Rust, single-threaded like the rest of the media work.
//!
//! **Why in bands.** Decoding a whole picture holds several floating-point
//! planes of it at once: a 6000 × 4000 scan peaks at about 625 MB for a
//! 72 MB result. A region costs in proportion to its own area, so a picture
//! is rendered a band of rows at a time into the result buffer (measured on
//! the same scan: 283 MB, in the same time). Each band can also be scaled
//! down as it arrives, so a thumbnail of a 100-megapixel scan never holds
//! the scan's pixels at all, and a crop decodes only its rectangle.
//!
//! **Bounds.** Before anything is decoded, the result's size, from the
//! header, must fit the caller's ceiling (the same ceilings every format
//! has); the decoder's own allocations are tracked and capped at
//! `WORKING_BYTES`, which a band of `BAND_PIXELS` stays well under and
//! a header claiming a giant picture cannot get past.

use std::io::Cursor;

use image::{DynamicImage, GrayAlphaImage, GrayImage, RgbImage, RgbaImage};
use jxl_oxide::{
    AllocTracker, CropInfo, EnumColourEncoding, InitializeResult, JxlImage, RenderingIntent,
};
use oxidgene_core::error::OxidGeneError;

/// The media type of a JPEG XL file.
pub const MIME: &str = "image/jxl";

/// A bare codestream starts with these two bytes.
const CODESTREAM_SIGNATURE: [u8; 2] = [0xFF, 0x0A];

/// A file in the ISO BMFF container starts with its 12-byte `JXL ` box.
const CONTAINER_SIGNATURE: [u8; 12] = [
    0x00, 0x00, 0x00, 0x0C, b'J', b'X', b'L', b' ', 0x0D, 0x0A, 0x87, 0x0A,
];

/// Ceiling on what the decoder itself allocates for one picture (512 MiB).
///
/// It counts the decoder's planes, not the result, which the caller's own
/// ceiling bounds. A band of [`BAND_PIXELS`] of a colour scan measured
/// about 210 MB; what a crafted header can claim — a frame of a billion
/// pixels, decoded whole as a reference for the next — fails here.
const WORKING_BYTES: usize = 512 * 1024 * 1024;

/// Pixels rendered at once, the band's width times its rows (8 Mi).
///
/// Wide enough that the borders a band re-renders for its filters cost
/// little (measured on a 6000-pixel-wide scan: bands of 1024 rows decode in
/// the time of the whole picture, bands of 512 a quarter slower), narrow
/// enough to keep the working memory at a fraction of the whole decode's.
const BAND_PIXELS: u64 = 8 * 1024 * 1024;

/// Whether `bytes` are a JPEG XL file: a bare codestream or one in its
/// container.
pub fn is_jxl(bytes: &[u8]) -> bool {
    bytes.starts_with(&CODESTREAM_SIGNATURE) || bytes.starts_with(&CONTAINER_SIGNATURE)
}

/// The picture's size as it is displayed, its orientation applied, read
/// from the header alone.
pub fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut uninit = JxlImage::builder()
        .alloc_tracker(AllocTracker::with_limit(WORKING_BYTES))
        .build_uninit();
    // The header is in the first few hundred bytes, but an ICC profile
    // before the first frame can push it further; feed until it is read.
    for chunk in bytes.chunks(64 * 1024) {
        uninit.feed_bytes(chunk).ok()?;
        match uninit.try_init().ok()? {
            InitializeResult::Initialized(image) => return Some((image.width(), image.height())),
            InitializeResult::NeedMoreData(more) => uninit = more,
        }
    }
    None
}

/// What a decode is asked for: a region of the displayed picture, at
/// `1 / divisor` of its size.
#[derive(Debug, Clone, Copy)]
pub struct Request {
    /// `(x, y, width, height)` in the displayed picture's pixels; `None` for
    /// the whole of it. Clamped to the picture.
    pub region: Option<(u32, u32, u32, u32)>,
    /// How the result's size is chosen.
    pub size: Size,
    /// Ceiling on the result's pixels, in bytes.
    pub max_bytes: u64,
}

/// How large a decoded region comes out.
#[derive(Debug, Clone, Copy)]
pub enum Size {
    /// As large as the ceiling allows, at most full size: the smallest
    /// whole divisor whose result fits.
    Largest,
    /// Large enough to cover `(longer, shorter)` edges, at most full size: the
    /// largest whole divisor still covering both, or full size when none
    /// does; then smaller still if the ceiling asks.
    Covering(u32, u32),
}

/// A decoded picture and the scale it was decoded at, its pixels over the
/// region's.
pub struct Decoded {
    pub image: DynamicImage,
    pub scale: f64,
}

/// Decode what `request` asks of `bytes`.
///
/// Fails with a validation error for a file that is not a JPEG XL picture
/// this decoder reads, one whose result could not fit `max_bytes` at any
/// scale, or one whose decoding outgrows `WORKING_BYTES`.
pub fn decode(bytes: &[u8], request: Request) -> Result<Decoded, OxidGeneError> {
    let mut image = JxlImage::builder()
        .alloc_tracker(AllocTracker::with_limit(WORKING_BYTES))
        .read(Cursor::new(bytes))
        .map_err(|error| unreadable(&*error))?;
    if image.num_loaded_keyframes() == 0 {
        return Err(OxidGeneError::Validation(
            "unreadable image: the JPEG XL file holds no complete frame".to_string(),
        ));
    }
    // A CMYK picture is drawn in sRGB, as a viewer shows it; every other
    // one in the colour space it was encoded in, as every other format is.
    if image.pixel_format().has_black() {
        image.request_color_encoding(EnumColourEncoding::srgb(RenderingIntent::Relative));
    }
    let (left, top, width, height) = clamped(request.region, image.width(), image.height())?;
    let channels = channels_of(&image);
    let divisor = divisor_for(width, height, channels, request)?;
    let (out_width, out_height) = ((width / divisor).max(1), (height / divisor).max(1));

    let mut out = Vec::with_capacity(pixel_bytes(out_width, out_height, channels));
    let band_rows = band_rows(width, divisor);
    let mut row = 0;
    while row < height {
        let rows = band_rows.min(height - row);
        // The last band takes whatever rows of the result are left.
        let out_rows = if row + rows >= height {
            out_height.saturating_sub(rows_written(&out, out_width, channels))
        } else {
            rows / divisor
        };
        if out_rows > 0 {
            let band = render_band(&mut image, (left, top + row, width, rows), channels)?;
            if divisor == 1 {
                out.extend_from_slice(band.as_bytes());
            } else {
                out.extend_from_slice(band.thumbnail_exact(out_width, out_rows).as_bytes());
            }
        }
        row += rows;
    }
    let image = assemble(out_width, out_height, channels, out)?;
    Ok(Decoded {
        scale: f64::from(out_width) / f64::from(width),
        image,
    })
}

/// Whether the picture's layout has an alpha channel. Its pixels decide
/// whether a thumbnail keeps it; this only says they may.
pub fn may_be_transparent(image: &DynamicImage) -> bool {
    image.color().has_alpha()
}

/// The rows of the result already written.
fn rows_written(out: &[u8], width: u32, channels: u8) -> u32 {
    let row = u64::from(width) * u64::from(channels);
    u32::try_from(out.len() as u64 / row.max(1)).unwrap_or(u32::MAX)
}

/// `region` inside a `width` × `height` picture, the whole of it for `None`.
fn clamped(
    region: Option<(u32, u32, u32, u32)>,
    width: u32,
    height: u32,
) -> Result<(u32, u32, u32, u32), OxidGeneError> {
    let (x, y, w, h) = region.unwrap_or((0, 0, width, height));
    let (x, y) = (x.min(width), y.min(height));
    let (w, h) = (w.min(width - x), h.min(height - y));
    if w == 0 || h == 0 {
        return Err(OxidGeneError::Validation(
            "the region is outside the image".to_string(),
        ));
    }
    Ok((x, y, w, h))
}

/// The channels a render streams: grey or colour, with or without alpha.
fn channels_of(image: &JxlImage) -> u8 {
    let format = image.pixel_format();
    let colour = if format.is_grayscale() { 1 } else { 3 };
    colour + u8::from(format.has_alpha())
}

fn pixel_bytes(width: u32, height: u32, channels: u8) -> usize {
    usize::try_from(u64::from(width) * u64::from(height) * u64::from(channels))
        .unwrap_or(usize::MAX)
}

/// The divisor `request` asks for a `width` × `height` region.
fn divisor_for(
    width: u32,
    height: u32,
    channels: u8,
    request: Request,
) -> Result<u32, OxidGeneError> {
    let wanted = match request.size {
        Size::Largest => 1,
        Size::Covering(longer, shorter) => {
            let (long, short) = (width.max(height), width.min(height));
            (long / longer.max(1)).min(short / shorter.max(1)).max(1)
        }
    };
    let fits = |divisor: u32| {
        let (w, h) = ((width / divisor).max(1), (height / divisor).max(1));
        u64::from(w) * u64::from(h) * u64::from(channels) <= request.max_bytes
    };
    (wanted..=width.max(height).max(1))
        .find(|divisor| fits(*divisor))
        .ok_or_else(|| OxidGeneError::Validation("image too large to decode".to_string()))
}

/// Rows per band for a region `width` wide decoded at `1 / divisor`: about
/// [`BAND_PIXELS`], a whole number of the divisor's rows so each band
/// scales on its own.
fn band_rows(width: u32, divisor: u32) -> u32 {
    let rows = u32::try_from(BAND_PIXELS / u64::from(width.max(1))).unwrap_or(u32::MAX);
    (rows / divisor * divisor).max(divisor)
}

/// Render `(left, top, width, height)` of the first frame.
fn render_band(
    image: &mut JxlImage,
    (left, top, width, height): (u32, u32, u32, u32),
    channels: u8,
) -> Result<DynamicImage, OxidGeneError> {
    image.set_image_region(CropInfo {
        width,
        height,
        left,
        top,
    });
    let render = image.render_frame(0).map_err(|error| unreadable(&*error))?;
    let mut stream = render.stream();
    if (stream.width(), stream.height(), stream.channels()) != (width, height, u32::from(channels))
    {
        return Err(OxidGeneError::Validation(
            "could not decode image: the JPEG XL frame does not cover the picture".to_string(),
        ));
    }
    let mut pixels = vec![0u8; pixel_bytes(width, height, channels)];
    stream.write_to_buffer(pixels.as_mut_slice());
    assemble(width, height, channels, pixels)
}

/// `pixels`, interleaved 8-bit samples of `channels` channels, as an image.
fn assemble(
    width: u32,
    height: u32,
    channels: u8,
    pixels: Vec<u8>,
) -> Result<DynamicImage, OxidGeneError> {
    let image = match channels {
        1 => GrayImage::from_raw(width, height, pixels).map(DynamicImage::ImageLuma8),
        2 => GrayAlphaImage::from_raw(width, height, pixels).map(DynamicImage::ImageLumaA8),
        3 => RgbImage::from_raw(width, height, pixels).map(DynamicImage::ImageRgb8),
        4 => RgbaImage::from_raw(width, height, pixels).map(DynamicImage::ImageRgba8),
        _ => None,
    };
    image.ok_or_else(|| {
        OxidGeneError::Validation("could not decode image: unexpected pixel layout".to_string())
    })
}

/// A decoder failure as the validation error every format answers. The
/// message says what failed, never what the file holds.
fn unreadable(error: &(dyn std::error::Error + Send + Sync)) -> OxidGeneError {
    OxidGeneError::Validation(format!("could not decode image: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::test_jxl as fixtures;

    fn whole(max_bytes: u64) -> Request {
        Request {
            region: None,
            size: Size::Largest,
            max_bytes,
        }
    }

    #[test]
    fn both_forms_of_the_file_are_recognised() {
        let codestream = fixtures::rgb(8, 8);
        assert!(is_jxl(&codestream));
        assert!(is_jxl(&fixtures::in_container(&codestream)));
        assert!(!is_jxl(b"\xFF\xD8\xFF\xE0"));
        assert!(!is_jxl(b"\x00\x00\x00\x0CJXL \x0D\x0A\x87"));
    }

    #[test]
    fn the_size_is_read_from_the_header_of_either_form() {
        let codestream = fixtures::rgb(300, 200);
        assert_eq!(dimensions(&codestream), Some((300, 200)));
        assert_eq!(
            dimensions(&fixtures::in_container(&codestream)),
            Some((300, 200))
        );
        assert_eq!(dimensions(b"\xFF\x0A"), None);
    }

    #[test]
    fn a_picture_decodes_whole_and_identical_in_bands() {
        // Taller than one band, so the rows come from several renders.
        let (width, height) = (2048, 4100 + 37);
        let decoded = decode(&fixtures::rgb(width, height), whole(u64::MAX)).unwrap();
        assert_eq!(decoded.scale, 1.0);
        let image = decoded.image.to_rgb8();
        assert_eq!(image.dimensions(), (width, height));
        for (x, y) in [(0, 0), (2047, 4136), (1000, 4096), (5, 4095)] {
            assert_eq!(
                image.get_pixel(x, y).0,
                fixtures::rgb_at(x, y),
                "pixel ({x}, {y})"
            );
        }
    }

    #[test]
    fn a_region_decodes_alone() {
        let request = Request {
            region: Some((100, 50, 40, 30)),
            ..whole(u64::MAX)
        };
        let decoded = decode(&fixtures::rgb(300, 200), request).unwrap();
        let image = decoded.image.to_rgb8();
        assert_eq!(image.dimensions(), (40, 30));
        assert_eq!(image.get_pixel(0, 0).0, [100, 50, 160]);
        assert_eq!(image.get_pixel(39, 29).0, [139, 79, 160]);
    }

    #[test]
    fn a_result_too_large_for_the_ceiling_is_scaled_down_to_fit() {
        let decoded = decode(&fixtures::rgb(400, 300), whole(200 * 150 * 3)).unwrap();
        assert_eq!((decoded.image.width(), decoded.image.height()), (200, 150));
        assert_eq!(decoded.scale, 0.5);
    }

    #[test]
    fn a_thumbnail_is_decoded_no_larger_than_it_needs() {
        let request = Request {
            size: Size::Covering(400, 132),
            ..whole(u64::MAX)
        };
        let decoded = decode(&fixtures::rgb(1700, 900), request).unwrap();
        // ÷4 keeps the longer edge past 400 and the shorter past 132.
        assert_eq!((decoded.image.width(), decoded.image.height()), (425, 225));
    }

    #[test]
    fn alpha_is_kept() {
        let decoded = decode(&fixtures::rgba(16, 16, 40), whole(u64::MAX)).unwrap();
        assert!(may_be_transparent(&decoded.image));
        assert_eq!(decoded.image.to_rgba8().get_pixel(3, 4).0[3], 40);
    }

    #[test]
    fn garbage_and_truncated_files_are_refused() {
        assert!(decode(b"\xFF\x0Anot really", whole(u64::MAX)).is_err());
        let file = fixtures::rgb(64, 64);
        assert!(decode(&file[..file.len() / 2], whole(u64::MAX)).is_err());
    }

    #[test]
    fn a_region_outside_the_picture_is_refused() {
        let request = Request {
            region: Some((64, 0, 10, 10)),
            ..whole(u64::MAX)
        };
        assert!(decode(&fixtures::rgb(64, 64), request).is_err());
    }
}
