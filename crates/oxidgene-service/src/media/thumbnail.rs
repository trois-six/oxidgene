//! Thumbnails and intrinsic dimensions for raster uploads, and the thumbnail
//! of a scanned PDF.
//!
//! Every function here is CPU-bound and synchronous. Handlers call them from
//! `tokio::task::spawn_blocking`, so decoding a 40-megapixel scan does not
//! stall the request that is being served on the same worker thread.

use std::borrow::Cow;
use std::io::Cursor;

use hayro_syntax::content::ops::{TypedInstruction, XObject};
use hayro_syntax::object::dict::keys::{
    COLUMNS, DECODE_PARMS, DP, HEIGHT, IMAGE, IMAGE_MASK, ROWS, SUBTYPE, WIDTH,
};
use hayro_syntax::object::stream::{ImageColorSpace, ImageData, ImageDecodeParams};
use hayro_syntax::object::{Array, Dict, Name, Stream};
use hayro_syntax::page::{Page, Rotation};
use hayro_syntax::{Filter, LoadPdfError, Pdf};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use oxidgene_core::error::OxidGeneError;

use super::jxl;

/// Longest edge of a generated thumbnail, in pixels.
///
/// Sized for the gallery grid at 2× density: a 200 px card stays sharp on a
/// retina display without shipping the full scan to draw a contact sheet.
pub const THUMBNAIL_MAX_EDGE: u32 = 400;

/// Shorter edge of a card rendition, in pixels.
///
/// The largest portrait a pedigree card draws is the medieval theme's
/// 66-pixel medallion (the classic theme's is 50, a result row's 44, the
/// events panel's 36), and every one is drawn to cover its square box. At
/// device pixel ratio 2 that is 132 pixels on the shorter edge; the 400-pixel
/// thumbnail sent for it weighed about nine times as much.
pub const CARD_EDGE: u32 = 132;

/// Longest edge of a card rendition: a square box drawn from a picture more
/// elongated than 4:1 shows a narrow slice of it anyway.
const CARD_MAX_EDGE: u32 = 4 * CARD_EDGE;

/// Which derived picture a request wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rendition {
    /// Fitted inside [`THUMBNAIL_MAX_EDGE`]: a gallery tile, a page preview.
    Thumbnail,
    /// Covering a [`CARD_EDGE`] square: a portrait on a card.
    Card,
}

/// Ceiling on the decoded pixel buffer, in bytes (1 GiB).
///
/// A few kilobytes of crafted PNG can claim 60000×60000 pixels, and a decoder
/// that believes it allocates 13 GiB before failing. The limit turns that into
/// a thumbnail that is not generated — [`super::ingest`] logs the failure and
/// stores the file anyway, so the guard costs a gallery icon rather than an
/// upload.
///
/// It has to clear what the upload ceiling now admits, or every large scan
/// would land in exactly that iconless state: a 1200 dpi colour spread decodes
/// to something under a gigabyte, a crafted bomb to many times one.
const MAX_DECODED_BYTES: u64 = 1024 * 1024 * 1024;

/// Ceiling on the pixels one vignette request decodes, in bytes (128 MiB).
///
/// A thumbnail is made once, when the file arrives, so it may afford
/// [`MAX_DECODED_BYTES`]. A vignette is cut on every request that misses the
/// client's cache, so a gigabyte per request would let a handful of requests
/// exhaust the server's memory. 128 MiB is a 6000 × 7000 colour scan at full
/// resolution; a larger JPEG is decoded at a half, a quarter or an eighth of
/// its size — its decoder can skip the detail it would only throw away — and
/// anything else that large is cut from its stored thumbnail.
const MAX_CROP_DECODED_BYTES: u64 = 128 * 1024 * 1024;

/// The pictures derived from an upload: its thumbnail, and for a raster image
/// its card rendition.
#[derive(Debug, Clone)]
pub struct Renditions {
    pub thumbnail: Thumbnail,
    pub card: Option<Thumbnail>,
}

/// A generated thumbnail, ready to store.
#[derive(Debug, Clone)]
pub struct Thumbnail {
    pub bytes: Vec<u8>,
    /// MIME type of `bytes` — `image/png` when the source had transparency to
    /// preserve, `image/jpeg` otherwise.
    pub mime_type: &'static str,
    /// Extension matching `mime_type`, for the store key.
    pub extension: &'static str,
    pub width: u32,
    pub height: u32,
}

/// Intrinsic pixel dimensions of an uploaded image, if it is one we can read.
///
/// Reads headers only — a 200 MB TIFF costs a few hundred bytes of IO here.
/// Returns `None` for anything that is not a raster image we can decode,
/// which includes PDFs and every unrecognised format.
pub fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if jxl::is_jxl(bytes) {
        return jxl::dimensions(bytes);
    }
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    // Orientation is metadata, not pixels: a portrait photo written by a
    // camera that rotated it in EXIF reports landscape dimensions. Report what
    // a viewer will see, matching what `generate` produces.
    if swaps_axes(&mut decoder) {
        Some((height, width))
    } else {
        Some((width, height))
    }
}

/// Whether the decoder's EXIF orientation transposes width and height.
fn swaps_axes(decoder: &mut impl ImageDecoder) -> bool {
    use image::metadata::Orientation;
    matches!(
        decoder.orientation().unwrap_or(Orientation::NoTransforms),
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    )
}

/// Whether a file of this MIME type may have a raster preview: a thumbnail
/// the gallery draws instead of an icon.
///
/// Every raster format we decode, and PDFs: a scanned PDF gets a thumbnail of
/// the image its first page paints ([`generate_pdf`]). Whether one was made is
/// `thumbnail_key`; this only says whether it is worth trying.
pub fn may_preview(mime_type: &str) -> bool {
    can_crop(mime_type) || oxidgene_core::types::is_pdf_mime(mime_type)
}

/// Whether the original itself is a raster image a region can be cut from.
///
/// Crops are raster-only. A PDF's thumbnail is a picture of one image of its
/// first page, not of the page, so a rectangle drawn on the document has
/// nothing it can be cut from.
pub fn can_crop(mime_type: &str) -> bool {
    matches!(
        mime_type,
        "image/jpeg"
            | "image/png"
            | "image/gif"
            | "image/bmp"
            | "image/tiff"
            | "image/webp"
            | "image/jxl"
            | "image/x-icon"
            | "image/vnd.microsoft.icon"
    )
}

/// Decode `bytes` and scale them down to fit inside [`THUMBNAIL_MAX_EDGE`],
/// and to cover a [`CARD_EDGE`] square for the card rendition.
///
/// An image already smaller than the box is re-encoded rather than scaled up:
/// the thumbnail endpoint should always be able to answer with one format the
/// gallery understands, even when the source is a 64×64 GIF.
pub fn generate(bytes: &[u8]) -> Result<Renditions, OxidGeneError> {
    let (image, may_be_transparent) = if jxl::is_jxl(bytes) {
        // Decoded no larger than the two renditions need: a scan's own
        // pixels are never held, only a few hundred of them a side.
        let request = jxl::Request {
            region: None,
            size: jxl::Size::Covering(THUMBNAIL_MAX_EDGE, CARD_EDGE),
            max_bytes: MAX_DECODED_BYTES,
        };
        let image = jxl::decode(bytes, request)?.image;
        let transparent = jxl::may_be_transparent(&image);
        (image, transparent)
    } else {
        decode(bytes, MAX_DECODED_BYTES)?
    };
    let thumb = shrink(&image);
    // The thumbnail holds enough pixels for the card unless the picture is
    // more elongated than 3:1, and is far cheaper to scale than the original.
    let card_source = if thumb.width().min(thumb.height()) >= CARD_EDGE {
        &thumb
    } else {
        &image
    };
    let card = encode_thumbnail(card_sized(card_source), may_be_transparent)?;
    drop(image);
    Ok(Renditions {
        thumbnail: encode_thumbnail(thumb, may_be_transparent)?,
        card: Some(card),
    })
}

/// `image` fitted inside [`THUMBNAIL_MAX_EDGE`], never enlarged.
fn shrink(image: &DynamicImage) -> DynamicImage {
    // `thumbnail` fits to the box in both directions, so a small source would
    // come back enlarged and blurry. Only shrink.
    if image.width() > THUMBNAIL_MAX_EDGE || image.height() > THUMBNAIL_MAX_EDGE {
        image.thumbnail(THUMBNAIL_MAX_EDGE, THUMBNAIL_MAX_EDGE)
    } else {
        image.clone()
    }
}

/// `image` scaled so its shorter edge is [`CARD_EDGE`] and its longer at
/// most [`CARD_MAX_EDGE`], never enlarged: what a card's square portrait
/// box, drawn to cover, needs at device pixel ratio 2.
fn card_sized(image: &DynamicImage) -> DynamicImage {
    let (width, height) = (image.width(), image.height());
    let shorter = width.min(height).max(1);
    let scale = (f64::from(CARD_EDGE) / f64::from(shorter)).min(1.0);
    let scaled = |side: u32| ((f64::from(side) * scale).round() as u32).clamp(1, CARD_MAX_EDGE);
    let (box_width, box_height) = (scaled(width), scaled(height));
    if box_width >= width && box_height >= height {
        image.clone()
    } else {
        image.thumbnail(box_width, box_height)
    }
}

/// `image` sized for `rendition`, never enlarged.
fn sized_for(image: &DynamicImage, rendition: Rendition) -> DynamicImage {
    match rendition {
        Rendition::Thumbnail => shrink(image),
        Rendition::Card => card_sized(image),
    }
}

/// Whether a pixel of `image` is not fully opaque. A layout this does not
/// know is taken as transparent when it has an alpha channel, the safe side.
fn is_transparent(image: &DynamicImage) -> bool {
    match image {
        DynamicImage::ImageLumaA8(pixels) => pixels.pixels().any(|p| p.0[1] < u8::MAX),
        DynamicImage::ImageRgba8(pixels) => pixels.pixels().any(|p| p.0[3] < u8::MAX),
        DynamicImage::ImageLumaA16(pixels) => pixels.pixels().any(|p| p.0[1] < u16::MAX),
        DynamicImage::ImageRgba16(pixels) => pixels.pixels().any(|p| p.0[3] < u16::MAX),
        DynamicImage::ImageRgba32F(pixels) => pixels.pixels().any(|p| p.0[3] < 1.0),
        other => other.color().has_alpha(),
    }
}

/// Whether a source of `format` can carry transparency: PNG, GIF and WebP,
/// the formats `image` reads with an alpha worth keeping.
fn carries_alpha(format: Option<ImageFormat>) -> bool {
    matches!(
        format,
        Some(ImageFormat::Png) | Some(ImageFormat::Gif) | Some(ImageFormat::WebP)
    )
}

/// `thumb` encoded for storage: PNG when a source that can carry
/// transparency (`may_be_transparent`) had some to keep, JPEG otherwise.
fn encode_thumbnail(
    thumb: DynamicImage,
    may_be_transparent: bool,
) -> Result<Thumbnail, OxidGeneError> {
    let (width, height) = (thumb.width(), thumb.height());

    // Only formats that can actually carry transparency get PNG. Flattening a
    // logo with a transparent background onto JPEG's implicit black is the
    // kind of thing nobody notices until it is in a printed family book.
    //
    // An alpha channel is not transparency, though: photographs and scans
    // saved as PNG by many tools carry one that is opaque everywhere, and a
    // 400 px photograph as PNG weighs ten times its JPEG — measured on a real
    // tree, a pedigree's portraits went from 0.3 MB apiece to 25 kB. So the
    // pixels decide, not the channel layout.
    let keep_alpha = may_be_transparent && is_transparent(&thumb);

    let mut out = Cursor::new(Vec::new());
    let (mime_type, extension) = if keep_alpha {
        thumb
            .into_rgba8()
            .write_to(&mut out, ImageFormat::Png)
            .map_err(|e| OxidGeneError::Internal(format!("thumbnail encode failed: {e}")))?;
        ("image/png", "png")
    } else {
        thumb
            .into_rgb8()
            .write_to(&mut out, ImageFormat::Jpeg)
            .map_err(|e| OxidGeneError::Internal(format!("thumbnail encode failed: {e}")))?;
        ("image/jpeg", "jpg")
    };

    Ok(Thumbnail {
        bytes: out.into_inner(),
        mime_type,
        extension,
        width,
        height,
    })
}

/// Why a PDF has no thumbnail. Each names a case, never anything the file
/// holds, so it can go into a log as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoPdfThumbnail {
    /// It opens only with a password.
    Encrypted,
    /// Not a PDF the parser can read, or one without a page.
    Unreadable,
    /// Its first page paints no image: a text or vector page.
    NoImage,
    /// The image declares more pixels than the decoding ceiling holds.
    TooLarge,
    /// The image is compressed some way not decoded here: Flate, LZW, or a
    /// chain of filters.
    UnsupportedEncoding,
    /// The image could not be decoded, or its pixels have no plain grey or
    /// RGB reading.
    Undecodable,
}

impl NoPdfThumbnail {
    /// A short, stable name for the log.
    pub fn reason(self) -> &'static str {
        match self {
            Self::Encrypted => "encrypted",
            Self::Unreadable => "unreadable",
            Self::NoImage => "no_image",
            Self::TooLarge => "too_large",
            Self::UnsupportedEncoding => "unsupported_encoding",
            Self::Undecodable => "undecodable",
        }
    }
}

impl From<&LoadPdfError> for NoPdfThumbnail {
    fn from(error: &LoadPdfError) -> Self {
        match error {
            LoadPdfError::Decryption(_) => Self::Encrypted,
            LoadPdfError::Invalid => Self::Unreadable,
        }
    }
}

/// The thumbnail of a scanned PDF: the largest image its first page paints,
/// turned as the page's `/Rotate` turns it.
///
/// OxidGene ships no PDF renderer, so a page is not drawn: the thumbnail is
/// the scan the page is made of. That is what a register, an act or a
/// census return uploaded as PDF almost always is, and a text or vector page
/// has none, so it keeps its icon. The image's placement on the page, its
/// clipping and masks are ignored.
///
/// A JPEG goes to [`generate`] as it is stored. CCITT fax, JBIG2 and JPEG 2000
/// images are decoded by `hayro-syntax`. Nothing is decoded before the
/// image's declared size is checked against the decoding ceiling.
pub fn generate_pdf(pdf: &Pdf) -> Result<Thumbnail, NoPdfThumbnail> {
    let page = pdf.pages().first().ok_or(NoPdfThumbnail::Unreadable)?;
    let image = PdfImage::largest_painted(page).ok_or(NoPdfThumbnail::NoImage)?;
    if image.decoded_bytes() > MAX_DECODED_BYTES {
        return Err(NoPdfThumbnail::TooLarge);
    }
    let picture = match image.stream.filters().as_slice() {
        [Filter::DctDecode] => {
            decode(&image.stream.raw_data(), MAX_DECODED_BYTES)
                .map_err(|_| NoPdfThumbnail::Undecodable)?
                .0
        }
        [Filter::CcittFaxDecode | Filter::Jbig2Decode | Filter::JpxDecode] => image.decoded()?,
        _ => return Err(NoPdfThumbnail::UnsupportedEncoding),
    };
    encode_thumbnail(turned(shrink(&picture), page.rotation()), false)
        .map_err(|_| NoPdfThumbnail::Undecodable)
}

/// `image` turned clockwise as a page's `/Rotate` says it is displayed.
fn turned(image: DynamicImage, rotation: Rotation) -> DynamicImage {
    match rotation {
        Rotation::None => image,
        Rotation::Horizontal => image.rotate90(),
        Rotation::Flipped => image.rotate180(),
        Rotation::FlippedHorizontal => image.rotate270(),
    }
}

/// An image XObject of a page, and the size its dictionary declares.
struct PdfImage<'a> {
    stream: Stream<'a>,
    width: u32,
    height: u32,
}

impl<'a> PdfImage<'a> {
    /// The image `stream` is, unless it is something else, a stencil mask,
    /// or declares no size.
    fn of(stream: Stream<'a>) -> Option<Self> {
        let dict = stream.dict();
        let is_image = dict
            .get::<Name<'_>>(SUBTYPE)
            .is_some_and(|subtype| &*subtype == IMAGE);
        let is_mask = dict.get::<bool>(IMAGE_MASK).unwrap_or(false);
        let width = dict.get::<u32>(WIDTH).filter(|side| *side > 0)?;
        let height = dict.get::<u32>(HEIGHT).filter(|side| *side > 0)?;
        (is_image && !is_mask).then_some(Self {
            stream,
            width,
            height,
        })
    }

    /// The largest image, by declared area, that `page`'s content paints.
    ///
    /// Only what the page draws counts: resources are often inherited from
    /// the page tree, where one dictionary lists the scans of every page.
    fn largest_painted(page: &Page<'a>) -> Option<Self> {
        let mut operations = page.typed_operations();
        let mut largest: Option<Self> = None;
        while let Some(operation) = operations.next() {
            let TypedInstruction::XObject(XObject(name)) = operation else {
                continue;
            };
            let Some(image) = page.resources().get_x_object(name).and_then(Self::of) else {
                continue;
            };
            if largest
                .as_ref()
                .is_none_or(|kept| image.area() > kept.area())
            {
                largest = Some(image);
            }
        }
        largest
    }

    fn area(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }

    /// The most bytes its decoder could allocate, from what it declares.
    ///
    /// Four bytes a pixel, the widest any decoder here produces (CMYK or RGB
    /// with alpha, eight bits each). A fax image is decoded onto the grid its
    /// own parameters declare, which can be wider than `/Width`, so the larger
    /// of the two counts.
    fn decoded_bytes(&self) -> u64 {
        let params = self.decode_parms();
        let fax_grid = params.as_ref().map_or(0, |params| {
            let columns = params.get::<u32>(COLUMNS).unwrap_or(1728);
            let rows = params.get::<u32>(ROWS).unwrap_or(0).max(self.height);
            u64::from(columns) * u64::from(rows)
        });
        self.area().max(fax_grid).saturating_mul(4)
    }

    /// The image's decode parameters, for its one filter.
    fn decode_parms(&self) -> Option<Dict<'a>> {
        let dict = self.stream.dict();
        dict.get::<Dict<'a>>(DECODE_PARMS)
            .or_else(|| dict.get::<Dict<'a>>(DP))
            .or_else(|| {
                dict.get::<Array<'a>>(DECODE_PARMS)
                    .and_then(|parms| parms.iter::<Dict<'a>>().next())
            })
    }

    /// The image decoded by `hayro-syntax`, as a grey or RGB picture.
    ///
    /// A JPEG 2000 image is asked for at the resolution level nearest a
    /// thumbnail above it, which skips decoding detail that would only be
    /// thrown away.
    fn decoded(&self) -> Result<DynamicImage, NoPdfThumbnail> {
        let params = ImageDecodeParams {
            bpc: Some(8),
            target_dimension: Some((THUMBNAIL_MAX_EDGE, THUMBNAIL_MAX_EDGE)),
            width: self.width,
            height: self.height,
            ..ImageDecodeParams::default()
        };
        let result = self
            .stream
            .decoded_image(&params)
            .map_err(|_| NoPdfThumbnail::Undecodable)?;
        let data = result.image_data.ok_or(NoPdfThumbnail::Undecodable)?;
        picture(result.data, &data).ok_or(NoPdfThumbnail::Undecodable)
    }
}

/// Eight-bit grey or RGB `pixels` as described by `data`, or `None` for any
/// other layout.
fn picture(pixels: Cow<'_, [u8]>, data: &ImageData) -> Option<DynamicImage> {
    if data.bits_per_component != 8 {
        return None;
    }
    let (width, height) = (data.width, data.height);
    let channels: usize = match data.color_space? {
        ImageColorSpace::Gray => 1,
        ImageColorSpace::Rgb => 3,
        _ => return None,
    };
    let needed = usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?
        .checked_mul(channels)?;
    let mut pixels = pixels.into_owned();
    if pixels.len() < needed {
        return None;
    }
    pixels.truncate(needed);
    if channels == 1 {
        image::GrayImage::from_raw(width, height, pixels).map(DynamicImage::ImageLuma8)
    } else {
        image::RgbImage::from_raw(width, height, pixels).map(DynamicImage::ImageRgb8)
    }
}

/// A source too large to decode whole for a crop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooLargeToCrop;

/// Decode and crop one image region, returning standalone JPEG bytes.
///
/// The rectangle is in the image's own pixels, as it is displayed (EXIF
/// orientation applied). At most `MAX_CROP_DECODED_BYTES` are decoded: a
/// larger JPEG is decoded at a reduced scale and the rectangle scaled with
/// it, so the vignette is smaller but sharp. A larger image of any other
/// kind answers `Ok(Err(TooLargeToCrop))`, for the caller to cut the
/// rectangle out of the stored thumbnail instead ([`crop_scaled`]).
///
/// Decoding and encoding are each spanned (`media.decode`, `media.encode`):
/// they are the CPU cost of a crop, and which one dominates depends on the
/// source format and size.
pub fn crop(
    bytes: &[u8],
    rect: (i32, i32, i32, i32),
    rendition: Rendition,
) -> Result<Result<Vec<u8>, TooLargeToCrop>, OxidGeneError> {
    crop_within(bytes, rect, MAX_CROP_DECODED_BYTES, rendition)
}

/// [`crop`], decoding at most `max_decoded` bytes.
fn crop_within(
    bytes: &[u8],
    rect: (i32, i32, i32, i32),
    max_decoded: u64,
    rendition: Rendition,
) -> Result<Result<Vec<u8>, TooLargeToCrop>, OxidGeneError> {
    if jxl::is_jxl(bytes) {
        return crop_jxl(bytes, rect, max_decoded, rendition).map(Ok);
    }
    let decoded = tracing::info_span!("media.decode", media.input_bytes = bytes.len())
        .in_scope(|| decode_for_crop(bytes, max_decoded))?;
    Ok(match decoded {
        Some((image, scale)) => encode_crop(&image, scaled_rect(rect, scale), rendition).map(Ok)?,
        None => Err(TooLargeToCrop),
    })
}

/// [`crop_within`] for a JPEG XL picture: only the rectangle is decoded, at
/// full size when it fits `max_decoded`, smaller otherwise, so a JPEG XL is
/// never too large to crop.
fn crop_jxl(
    bytes: &[u8],
    (x, y, width, height): (i32, i32, i32, i32),
    max_decoded: u64,
    rendition: Rendition,
) -> Result<Vec<u8>, OxidGeneError> {
    let side = |value: i32| u32::try_from(value.max(0)).unwrap_or(0);
    let request = jxl::Request {
        region: Some((side(x), side(y), side(width).max(1), side(height).max(1))),
        size: jxl::Size::Largest,
        max_bytes: max_decoded,
    };
    let image = tracing::info_span!("media.decode", media.input_bytes = bytes.len())
        .in_scope(|| jxl::decode(bytes, request))?
        .image;
    let whole = (0, 0, image.width(), image.height());
    encode_crop(&image, whole, rendition)
}

/// Crop `rect`, given in the pixels of a `full_width`-wide original, out of
/// `bytes`, a smaller rendition of it such as its thumbnail.
pub fn crop_scaled(
    bytes: &[u8],
    rect: (i32, i32, i32, i32),
    full_width: u32,
    rendition: Rendition,
) -> Result<Vec<u8>, OxidGeneError> {
    let (image, _) = tracing::info_span!("media.decode", media.input_bytes = bytes.len())
        .in_scope(|| decode(bytes, MAX_CROP_DECODED_BYTES))?;
    let scale = f64::from(image.width()) / f64::from(full_width.max(1));
    encode_crop(&image, scaled_rect(rect, scale), rendition)
}

/// `rect` scaled by `scale`, at least one pixel wide and high.
fn scaled_rect((x, y, width, height): (i32, i32, i32, i32), scale: f64) -> (u32, u32, u32, u32) {
    let at = |value: i32| (f64::from(value.max(0)) * scale).floor() as u32;
    let size = |value: i32| ((f64::from(value.max(1)) * scale).round() as u32).max(1);
    (at(x), at(y), size(width), size(height))
}

/// The image to crop and the scale it was decoded at, or `None` when it is
/// too large and no reduced decode applies.
fn decode_for_crop(
    bytes: &[u8],
    max_decoded: u64,
) -> Result<Option<(DynamicImage, f64)>, OxidGeneError> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| OxidGeneError::Validation(format!("unreadable image: {e}")))?;
    let format = reader.format();
    let mut decoder = reader
        .into_decoder()
        .map_err(|e| OxidGeneError::Validation(format!("unsupported image: {e}")))?;
    let total = decoder.total_bytes();
    if total <= max_decoded {
        return decode(bytes, max_decoded).map(|(image, _)| Some((image, 1.0)));
    }
    if format != Some(ImageFormat::Jpeg) {
        return Ok(None);
    }
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    Ok(
        decode_jpeg_reduced(bytes, total, max_decoded)?.map(|(mut image, scale)| {
            image.apply_orientation(orientation);
            (image, scale)
        }),
    )
}

/// A JPEG of `total` decoded bytes, decoded at the largest of ½, ¼ and ⅛ of
/// its size that fits `max_decoded`, and that scale; `None` when none fits or
/// its pixel format has no plain RGB or grey rendering.
fn decode_jpeg_reduced(
    bytes: &[u8],
    total: u64,
    max_decoded: u64,
) -> Result<Option<(DynamicImage, f64)>, OxidGeneError> {
    let Some(divisor) = [2u64, 4, 8]
        .into_iter()
        .find(|divisor| total / (divisor * divisor) <= max_decoded)
    else {
        return Ok(None);
    };
    let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(bytes));
    // Progressive files hold every coefficient whatever the output scale:
    // bound that too, and fall back to the thumbnail past it.
    decoder.set_max_decoding_buffer_size(usize::try_from(max_decoded).unwrap_or(usize::MAX));
    decoder
        .read_info()
        .map_err(|e| OxidGeneError::Validation(format!("unreadable image: {e}")))?;
    let Some(info) = decoder.info() else {
        return Ok(None);
    };
    let wanted = |side: u16| (u64::from(side) / divisor).max(1) as u16;
    let Ok((width, height)) = decoder.scale(wanted(info.width), wanted(info.height)) else {
        return Ok(None);
    };
    let Ok(pixels) = decoder.decode() else {
        return Ok(None);
    };
    let (width32, height32) = (u32::from(width), u32::from(height));
    let image = match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => {
            image::RgbImage::from_raw(width32, height32, pixels).map(DynamicImage::ImageRgb8)
        }
        jpeg_decoder::PixelFormat::L8 => {
            image::GrayImage::from_raw(width32, height32, pixels).map(DynamicImage::ImageLuma8)
        }
        _ => None,
    };
    Ok(image.map(|image| (image, f64::from(width) / f64::from(info.width))))
}

/// `image` cut to `(x, y, width, height)` and sized for `rendition`, as JPEG.
fn encode_crop(
    image: &DynamicImage,
    (x, y, width, height): (u32, u32, u32, u32),
    rendition: Rendition,
) -> Result<Vec<u8>, OxidGeneError> {
    let cropped = DynamicImage::crop_imm(image, x, y, width, height);
    // A crop is only ever drawn as a thumbnail — a tile in a gallery — or as
    // a portrait on a card, so it is sent at one of those sizes. A face
    // marked on a high-resolution scan can be two thousand pixels wide, and
    // shipping that for a sixty-pixel card cost the bytes and the client's
    // decoding.
    let cropped = sized_for(&cropped, rendition);

    let encode = tracing::info_span!("media.encode", media.output_bytes = tracing::field::Empty);
    let _entered = encode.enter();
    let mut out = Cursor::new(Vec::new());
    cropped
        .into_rgb8()
        .write_to(&mut out, ImageFormat::Jpeg)
        .map_err(|e| OxidGeneError::Internal(format!("could not encode: {e}")))?;
    let out = out.into_inner();
    encode.record("media.output_bytes", out.len());
    Ok(out)
}

/// Quality of the JPEG a picture is sent as to a client that cannot decode
/// its original: high enough that the secretary hand of a zoomed register
/// stays as legible as in the original.
const DISPLAY_JPEG_QUALITY: u8 = 90;

/// A JPEG XL picture re-encoded for a client that cannot decode one
/// (`docs/architecture.md` §4.4): JPEG, or PNG when it has transparent
/// pixels, at full size when its pixels fit `MAX_CROP_DECODED_BYTES` —
/// the viewer zooms to the pixel — and at the largest whole fraction of it
/// that fits otherwise.
///
/// Made on every request that misses the client's cache, as a vignette is
/// cut, under the same per-request ceiling.
pub fn jxl_for_display(bytes: &[u8]) -> Result<Thumbnail, OxidGeneError> {
    let request = jxl::Request {
        region: None,
        size: jxl::Size::Largest,
        max_bytes: MAX_CROP_DECODED_BYTES,
    };
    let image = tracing::info_span!("media.decode", media.input_bytes = bytes.len())
        .in_scope(|| jxl::decode(bytes, request))?
        .image;
    let transparent = jxl::may_be_transparent(&image);
    encode_whole(image, transparent)
}

/// Any picture OxidGene stores re-encoded as [`jxl_for_display`] does, for
/// a service that takes only the common formats.
pub fn common_format(bytes: &[u8]) -> Result<Thumbnail, OxidGeneError> {
    if jxl::is_jxl(bytes) {
        return jxl_for_display(bytes);
    }
    let (image, transparent) = decode(bytes, MAX_CROP_DECODED_BYTES)?;
    encode_whole(image, transparent)
}

/// `image` as a JPEG, or as a PNG when `may_be_transparent` and it is.
fn encode_whole(image: DynamicImage, may_be_transparent: bool) -> Result<Thumbnail, OxidGeneError> {
    let (width, height) = (image.width(), image.height());
    let encode = tracing::info_span!("media.encode", media.output_bytes = tracing::field::Empty);
    let _entered = encode.enter();
    let mut out = Cursor::new(Vec::new());
    let failed = |e: image::ImageError| OxidGeneError::Internal(format!("could not encode: {e}"));
    let (mime_type, extension) = if may_be_transparent && is_transparent(&image) {
        image
            .into_rgba8()
            .write_to(&mut out, ImageFormat::Png)
            .map_err(failed)?;
        ("image/png", "png")
    } else {
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, DISPLAY_JPEG_QUALITY)
            .encode_image(&image.into_rgb8())
            .map_err(failed)?;
        ("image/jpeg", "jpg")
    };
    let bytes = out.into_inner();
    encode.record("media.output_bytes", bytes.len());
    Ok(Thumbnail {
        bytes,
        mime_type,
        extension,
        width,
        height,
    })
}

/// [`crop`] on the blocking pool, under a `media.crop` span of the caller's.
pub async fn crop_off_thread(
    bytes: Vec<u8>,
    rect: (i32, i32, i32, i32),
    rendition: Rendition,
) -> Result<Result<Vec<u8>, TooLargeToCrop>, OxidGeneError> {
    let span = tracing::info_span!("media.crop", media.input_bytes = bytes.len());
    crate::service::blocking::run(span, move || crop(&bytes, rect, rendition)).await?
}

/// [`crop_scaled`] on the blocking pool, under a `media.crop` span.
pub async fn crop_scaled_off_thread(
    bytes: Vec<u8>,
    rect: (i32, i32, i32, i32),
    full_width: u32,
    rendition: Rendition,
) -> Result<Vec<u8>, OxidGeneError> {
    let span = tracing::info_span!("media.crop", media.input_bytes = bytes.len());
    crate::service::blocking::run(span, move || {
        crop_scaled(&bytes, rect, full_width, rendition)
    })
    .await?
}

/// Decode `bytes` whole, with their EXIF orientation applied, and say
/// whether their format can carry transparency ([`carries_alpha`]).
pub(crate) fn decode(
    bytes: &[u8],
    max_decoded_bytes: u64,
) -> Result<(DynamicImage, bool), OxidGeneError> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| OxidGeneError::Validation(format!("unreadable image: {e}")))?;

    let source_format = reader.format();
    let mut decoder = reader
        .into_decoder()
        .map_err(|e| OxidGeneError::Validation(format!("unsupported image: {e}")))?;
    if decoder.total_bytes() > max_decoded_bytes {
        return Err(OxidGeneError::Validation(
            "image too large to decode".to_string(),
        ));
    }

    let mut limits = image::Limits::default();
    limits.max_alloc = Some(max_decoded_bytes);
    decoder
        .set_limits(limits)
        .map_err(|e| OxidGeneError::Validation(format!("image too large to decode: {e}")))?;

    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder)
        .map_err(|e| OxidGeneError::Validation(format!("could not decode image: {e}")))?;
    image.apply_orientation(orientation);
    Ok((image, carries_alpha(source_format)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::{test_jxl, test_pdf};
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    fn png_with_alpha(width: u32, height: u32) -> Vec<u8> {
        let mut img = RgbaImage::new(width, height);
        for (x, y, pixel) in img.enumerate_pixels_mut() {
            *pixel = Rgba([(x % 256) as u8, (y % 256) as u8, 128, 64]);
        }
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn any_stored_picture_is_made_a_common_format() {
        let mut tiff = Cursor::new(Vec::new());
        RgbImage::new(30, 20)
            .write_to(&mut tiff, ImageFormat::Tiff)
            .unwrap();
        for picture in [tiff.into_inner(), test_jxl::rgb(30, 20)] {
            let made = common_format(&picture).unwrap();
            assert_eq!((made.mime_type, made.extension), ("image/jpeg", "jpg"));
            assert_eq!((made.width, made.height), (30, 20));
        }
        let clear = common_format(&png_with_alpha(30, 20)).unwrap();
        assert_eq!(clear.mime_type, "image/png");
        assert!(common_format(b"nothing").is_err());
    }

    fn jpeg(width: u32, height: u32) -> Vec<u8> {
        let mut img = RgbImage::new(width, height);
        for (x, y, pixel) in img.enumerate_pixels_mut() {
            *pixel = Rgb([(x % 256) as u8, (y % 256) as u8, 200]);
        }
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, ImageFormat::Jpeg).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_wide_image_is_scaled_to_fit_the_box_and_keeps_its_ratio() {
        let thumb = generate(&jpeg(1600, 800)).unwrap().thumbnail;
        assert_eq!(thumb.width, THUMBNAIL_MAX_EDGE);
        assert_eq!(thumb.height, THUMBNAIL_MAX_EDGE / 2);
        assert_eq!(thumb.mime_type, "image/jpeg");
    }

    #[test]
    fn a_tall_image_is_bounded_by_its_height() {
        let thumb = generate(&jpeg(300, 1200)).unwrap().thumbnail;
        assert_eq!(thumb.height, THUMBNAIL_MAX_EDGE);
        assert_eq!(thumb.width, 100);
    }

    #[test]
    fn an_image_smaller_than_the_box_is_not_scaled_up() {
        let thumb = generate(&jpeg(64, 48)).unwrap().thumbnail;
        assert_eq!((thumb.width, thumb.height), (64, 48));
    }

    #[test]
    fn a_transparent_source_stays_png() {
        let thumb = generate(&png_with_alpha(500, 500)).unwrap().thumbnail;
        assert_eq!(thumb.mime_type, "image/png");
        assert_eq!(thumb.extension, "png");
    }

    #[test]
    fn a_png_whose_alpha_channel_is_opaque_everywhere_becomes_jpeg() {
        let mut img = RgbaImage::new(500, 500);
        for (x, y, pixel) in img.enumerate_pixels_mut() {
            *pixel = Rgba([(x % 256) as u8, (y % 256) as u8, 90, u8::MAX]);
        }
        let mut png = Cursor::new(Vec::new());
        img.write_to(&mut png, ImageFormat::Png).unwrap();
        let thumb = generate(&png.into_inner()).unwrap().thumbnail;
        assert_eq!(thumb.mime_type, "image/jpeg");
        assert_eq!(thumb.extension, "jpg");
    }

    #[test]
    fn a_png_with_a_single_transparent_pixel_stays_png() {
        let mut img = RgbaImage::from_pixel(40, 40, Rgba([10, 20, 30, u8::MAX]));
        img.put_pixel(39, 39, Rgba([10, 20, 30, 0]));
        let mut png = Cursor::new(Vec::new());
        img.write_to(&mut png, ImageFormat::Png).unwrap();
        assert_eq!(
            generate(&png.into_inner()).unwrap().thumbnail.mime_type,
            "image/png"
        );
    }

    #[test]
    fn an_opaque_source_becomes_jpeg() {
        let thumb = generate(&jpeg(500, 500)).unwrap().thumbnail;
        assert_eq!(thumb.mime_type, "image/jpeg");
        assert_eq!(thumb.extension, "jpg");
    }

    #[test]
    fn a_generated_thumbnail_is_itself_decodable() {
        let thumb = generate(&jpeg(900, 600)).unwrap().thumbnail;
        assert_eq!(
            dimensions(&thumb.bytes),
            Some((thumb.width, thumb.height)),
            "the gallery has to be able to read what we stored"
        );
    }

    #[test]
    fn dimensions_come_from_the_header_not_a_full_decode() {
        assert_eq!(dimensions(&jpeg(1234, 567)), Some((1234, 567)));
    }

    #[test]
    fn decoded_pixels_must_fit_the_memory_budget() {
        let error = decode(&jpeg(64, 48), 1).expect_err("exceeds one byte");
        assert!(matches!(error, OxidGeneError::Validation(_)));
    }

    fn pdf_thumbnail(pdf: Vec<u8>) -> Result<Thumbnail, NoPdfThumbnail> {
        let pdf = Pdf::new(pdf);
        pdf.as_ref()
            .map_err(NoPdfThumbnail::from)
            .and_then(generate_pdf)
    }

    fn one_page(images: Vec<test_pdf::Image<'_>>, rotate: i32) -> Vec<u8> {
        test_pdf::build(
            &[test_pdf::Page {
                images,
                rotate,
                ..test_pdf::Page::default()
            }],
            "",
        )
    }

    #[test]
    fn a_pdf_has_no_pixel_size_and_is_not_decoded_as_a_picture() {
        let pdf = test_pdf::scan(&jpeg(64, 48), 64, 48);
        assert_eq!(dimensions(&pdf), None);
        assert!(generate(&pdf).is_err());
    }

    #[test]
    fn a_pdf_may_have_a_preview_but_is_never_cropped() {
        assert!(may_preview("application/pdf"));
        assert!(!can_crop("application/pdf"));
        assert!(may_preview("image/jpeg") && can_crop("image/jpeg"));
        assert!(!may_preview("video/mp4"));
    }

    #[test]
    fn a_scanned_pdf_is_thumbnailed_from_the_scan_its_first_page_paints() {
        let thumb = pdf_thumbnail(test_pdf::scan(&jpeg(800, 600), 800, 600)).unwrap();
        assert_eq!((thumb.width, thumb.height), (400, 300));
        assert_eq!(thumb.mime_type, "image/jpeg");
        assert_eq!(dimensions(&thumb.bytes), Some((400, 300)));
    }

    #[test]
    fn the_largest_image_the_page_paints_is_the_one_drawn() {
        let (logo, scan, unpainted) = (jpeg(32, 32), jpeg(600, 800), jpeg(1000, 1000));
        let pdf = one_page(
            vec![
                test_pdf::Image::jpeg(&logo, 32, 32),
                test_pdf::Image::jpeg(&scan, 600, 800),
                // Listed in the resources, never drawn: another page's scan.
                test_pdf::Image {
                    painted: false,
                    ..test_pdf::Image::jpeg(&unpainted, 1000, 1000)
                },
            ],
            0,
        );
        let thumb = pdf_thumbnail(pdf).unwrap();
        assert_eq!((thumb.width, thumb.height), (300, 400));
    }

    #[test]
    fn a_page_turned_by_its_rotate_entry_turns_its_thumbnail() {
        let scan = jpeg(64, 32);
        for (rotate, size) in [
            (0, (64, 32)),
            (90, (32, 64)),
            (180, (64, 32)),
            (-90, (32, 64)),
        ] {
            let pdf = one_page(vec![test_pdf::Image::jpeg(&scan, 64, 32)], rotate);
            let thumb = pdf_thumbnail(pdf).unwrap();
            assert_eq!((thumb.width, thumb.height), size, "/Rotate {rotate}");
        }
    }

    #[test]
    fn a_fax_encoded_scan_is_decoded_into_a_thumbnail() {
        // CCITT group 4, sixteen white rows of 16 pixels: against an all-white
        // reference line each row is one vertical-mode code, a single 1 bit.
        let pdf = one_page(
            vec![test_pdf::Image {
                filter: "CCITTFaxDecode",
                width: 16,
                height: 16,
                extra: "/ColorSpace /DeviceGray /BitsPerComponent 1 \
                        /DecodeParms << /K -1 /Columns 16 /Rows 16 >>",
                data: &[0xFF, 0xFF],
                painted: true,
            }],
            0,
        );
        let thumb = pdf_thumbnail(pdf).unwrap();
        assert_eq!((thumb.width, thumb.height), (16, 16));
    }

    #[test]
    fn a_text_or_vector_pdf_has_no_thumbnail() {
        assert_eq!(
            pdf_thumbnail(test_pdf::text(2)).unwrap_err(),
            NoPdfThumbnail::NoImage
        );
    }

    #[test]
    fn a_locked_or_broken_pdf_has_no_thumbnail() {
        assert_eq!(
            pdf_thumbnail(test_pdf::locked()).unwrap_err(),
            NoPdfThumbnail::Encrypted
        );
        assert_eq!(
            pdf_thumbnail(b"%PDF-1.4\ntruncated".to_vec()).unwrap_err(),
            NoPdfThumbnail::Unreadable
        );
    }

    #[test]
    fn an_image_declaring_too_many_pixels_is_refused_before_any_decoding() {
        // Not a JPEG at all: decoding it would fail as undecodable, so only a
        // refusal made from the declared size answers `TooLarge`.
        let pdf = one_page(
            vec![test_pdf::Image::jpeg(b"not a jpeg", 100_000, 100_000)],
            0,
        );
        assert_eq!(pdf_thumbnail(pdf).unwrap_err(), NoPdfThumbnail::TooLarge);
    }

    #[test]
    fn a_fax_grid_wider_than_the_image_declares_counts_against_the_limit() {
        let pdf = one_page(
            vec![test_pdf::Image {
                filter: "CCITTFaxDecode",
                width: 16,
                height: 16,
                extra: "/DecodeParms << /K -1 /Columns 100000 /Rows 100000 >>",
                data: &[0xFF],
                painted: true,
            }],
            0,
        );
        assert_eq!(pdf_thumbnail(pdf).unwrap_err(), NoPdfThumbnail::TooLarge);
    }

    #[test]
    fn an_image_compressed_some_other_way_is_not_decoded() {
        let pdf = one_page(
            vec![test_pdf::Image {
                filter: "FlateDecode",
                ..test_pdf::Image::jpeg(b"x", 16, 16)
            }],
            0,
        );
        assert_eq!(
            pdf_thumbnail(pdf).unwrap_err(),
            NoPdfThumbnail::UnsupportedEncoding
        );
    }

    #[test]
    fn garbage_is_rejected_rather_than_stored_as_a_broken_thumbnail() {
        let err = generate(b"this is not an image at all").unwrap_err();
        assert!(matches!(err, OxidGeneError::Validation(_)), "got {err:?}");
    }

    #[test]
    fn every_croppable_mime_type_can_actually_be_decoded() {
        // Guards against `can_crop` promising a format the build's `image`
        // features do not include — the failure mode would be an upload
        // accepted, then a thumbnail that never appears and a crop refused.
        for (mime, format) in [
            ("image/jpeg", ImageFormat::Jpeg),
            ("image/png", ImageFormat::Png),
            ("image/gif", ImageFormat::Gif),
            ("image/bmp", ImageFormat::Bmp),
            ("image/tiff", ImageFormat::Tiff),
            ("image/webp", ImageFormat::WebP),
            ("image/x-icon", ImageFormat::Ico),
        ] {
            assert!(can_crop(mime) && may_preview(mime));
            assert!(
                format.reading_enabled(),
                "{mime} is advertised but {format:?} decoding is not compiled in"
            );
        }
        // JPEG XL has its own decoder (`media::jxl`), not `image`'s.
        assert!(can_crop("image/jxl") && may_preview("image/jxl"));
        assert!(generate(&test_jxl::rgb(8, 8)).is_ok());
    }

    #[test]
    fn a_jpeg_xl_has_its_size_and_its_two_renditions() {
        let scan = test_jxl::rgb(1600, 1000);
        assert_eq!(dimensions(&scan), Some((1600, 1000)));
        let renditions = generate(&scan).unwrap();
        let thumb = renditions.thumbnail;
        assert_eq!((thumb.width, thumb.height), (400, 250));
        assert_eq!(thumb.mime_type, "image/jpeg");
        assert_eq!(dimensions(&thumb.bytes), Some((400, 250)));
        let card = renditions.card.expect("a raster image has a card");
        assert_eq!(card.height, CARD_EDGE);
    }

    #[test]
    fn a_transparent_jpeg_xl_keeps_its_transparency_and_an_opaque_one_does_not() {
        let thumb = generate(&test_jxl::rgba(500, 500, 64)).unwrap().thumbnail;
        assert_eq!(thumb.mime_type, "image/png");
        let thumb = generate(&test_jxl::rgba(500, 500, u8::MAX))
            .unwrap()
            .thumbnail;
        assert_eq!(thumb.mime_type, "image/jpeg");
    }

    #[test]
    fn a_jpeg_xl_is_cropped_from_its_rectangle_alone() {
        let scan = test_jxl::in_container(&test_jxl::rgb(800, 600));
        let cut = crop(&scan, (100, 50, 320, 240), Rendition::Thumbnail)
            .unwrap()
            .expect("a JPEG XL is never too large to crop");
        let cut = image::load_from_memory(&cut).unwrap();
        assert_eq!((cut.width(), cut.height()), (320, 240));
        let [r, g, b] = cut.to_rgb8().get_pixel(0, 0).0;
        let [er, eg, eb] = test_jxl::rgb_at(100, 50);
        // JPEG is lossy: near the source, not equal to it.
        for (got, expected) in [(r, er), (g, eg), (b, eb)] {
            assert!(got.abs_diff(expected) < 12, "{got} against {expected}");
        }
        // Past the per-request ceiling, a JPEG XL rectangle is decoded smaller.
        let cut = crop_within(&scan, (0, 0, 800, 600), 400 * 300 * 3, Rendition::Card)
            .unwrap()
            .unwrap();
        let cut = image::load_from_memory(&cut).unwrap();
        assert_eq!(cut.height(), CARD_EDGE);
    }

    #[test]
    fn a_jpeg_xl_for_display_is_a_full_size_jpeg_or_a_png_when_transparent() {
        let shown = jxl_for_display(&test_jxl::rgb(900, 700)).unwrap();
        assert_eq!(shown.mime_type, "image/jpeg");
        assert_eq!(dimensions(&shown.bytes), Some((900, 700)));
        let shown = jxl_for_display(&test_jxl::rgba(64, 48, 10)).unwrap();
        assert_eq!((shown.mime_type, shown.extension), ("image/png", "png"));
        assert_eq!(dimensions(&shown.bytes), Some((64, 48)));
    }

    /// A span's name and its parent's name.
    type Opened = (String, Option<String>);

    /// Each span opened.
    #[derive(Clone, Default)]
    struct Spans(std::sync::Arc<std::sync::Mutex<Vec<Opened>>>);

    impl<S> tracing_subscriber::Layer<S> for Spans
    where
        S: tracing::Subscriber + for<'lookup> tracing_subscriber::registry::LookupSpan<'lookup>,
    {
        fn on_new_span(
            &self,
            attributes: &tracing::span::Attributes<'_>,
            _id: &tracing::span::Id,
            context: tracing_subscriber::layer::Context<'_, S>,
        ) {
            let parent = attributes
                .parent()
                .and_then(|parent| context.span(parent))
                .or_else(|| context.lookup_current())
                .map(|span| span.name().to_string());
            self.0
                .lock()
                .expect("capture lock")
                .push((attributes.metadata().name().to_string(), parent));
        }
    }

    fn size_of(jpeg_bytes: &[u8]) -> (u32, u32) {
        dimensions(jpeg_bytes).expect("a readable JPEG")
    }

    #[test]
    fn a_crop_of_a_small_image_is_cut_at_full_resolution() {
        let cropped = crop(&jpeg(64, 48), (8, 8, 16, 12), Rendition::Thumbnail)
            .unwrap()
            .unwrap();
        assert_eq!(size_of(&cropped), (16, 12));
    }

    #[test]
    fn a_jpeg_over_the_ceiling_is_cropped_from_a_reduced_decode() {
        // 64 x 48 x 3 = 9216 bytes decoded; 4000 admits the half scale only.
        let cropped = crop_within(&jpeg(64, 48), (8, 8, 16, 12), 4_000, Rendition::Thumbnail)
            .unwrap()
            .unwrap();
        assert_eq!(size_of(&cropped), (8, 6));
    }

    #[test]
    fn any_other_image_over_the_ceiling_is_left_to_its_thumbnail() {
        let png = png_with_alpha(64, 48);
        assert_eq!(
            crop_within(&png, (8, 8, 16, 12), 4_000, Rendition::Thumbnail).unwrap(),
            Err(TooLargeToCrop)
        );
        // The thumbnail of a 64-pixel-wide original, at half its size.
        let thumbnail = generate(&jpeg(32, 24)).unwrap().thumbnail.bytes;
        let cropped = crop_scaled(&thumbnail, (8, 8, 16, 12), 64, Rendition::Thumbnail).unwrap();
        assert_eq!(size_of(&cropped), (8, 6));
    }

    #[tokio::test]
    async fn an_off_thread_crop_spans_its_decode_and_encode_under_the_callers_span() {
        use tracing_subscriber::layer::SubscriberExt as _;

        let spans = Spans::default();
        let _guard =
            tracing::subscriber::set_default(tracing_subscriber::registry().with(spans.clone()));

        let cropped = crop_off_thread(jpeg(64, 48), (8, 8, 16, 16), Rendition::Thumbnail)
            .await
            .expect("crop")
            .expect("small enough to crop whole");

        assert!(!cropped.is_empty());
        let spans = spans.0.lock().expect("capture lock").clone();
        for (name, parent) in [
            ("media.decode", "media.crop"),
            ("media.encode", "media.crop"),
        ] {
            assert!(
                spans
                    .iter()
                    .any(|(span, of)| span == name && of.as_deref() == Some(parent)),
                "{name} under {parent}: {spans:?}"
            );
        }
    }

    #[test]
    fn a_crop_is_sent_at_thumbnail_size_and_a_small_one_as_it_is() {
        let large = crop(&jpeg(1200, 900), (100, 50, 1000, 800), Rendition::Thumbnail)
            .expect("crop")
            .expect("small enough to crop whole");
        assert_eq!(
            dimensions(&large),
            Some((THUMBNAIL_MAX_EDGE, THUMBNAIL_MAX_EDGE * 800 / 1000))
        );
        let small = crop(&jpeg(64, 48), (8, 8, 16, 12), Rendition::Thumbnail)
            .expect("crop")
            .expect("small enough to crop whole");
        assert_eq!(dimensions(&small), Some((16, 12)));
    }

    /// The card rendition covers a 132-pixel square: its shorter edge is
    /// 132, whether it comes from the thumbnail or, for a picture too
    /// elongated for the thumbnail to cover it, from the original.
    #[test]
    fn the_card_rendition_covers_a_card_square() {
        let photo = generate(&jpeg(1600, 1200)).unwrap();
        let card = photo.card.expect("a photo gets a card");
        assert_eq!((card.width, card.height), (176, CARD_EDGE));
        assert_eq!(card.mime_type, "image/jpeg");
        assert!(card.bytes.len() < photo.thumbnail.bytes.len());

        // 4:1: the 400-pixel thumbnail is only 100 high, so the card is
        // scaled from the original.
        let strip = generate(&jpeg(1600, 400)).unwrap();
        assert_eq!((strip.thumbnail.width, strip.thumbnail.height), (400, 100));
        let card = strip.card.unwrap();
        assert_eq!((card.width, card.height), (528, CARD_EDGE));

        // Longer than 4:1, the longer edge stops at 528.
        let card = generate(&jpeg(3000, 500)).unwrap().card.unwrap();
        assert_eq!((card.width, card.height), (528, 88));

        // A picture already smaller is never enlarged.
        let card = generate(&jpeg(100, 80)).unwrap().card.unwrap();
        assert_eq!((card.width, card.height), (100, 80));
    }

    #[test]
    fn a_transparent_picture_keeps_its_transparency_on_its_card() {
        let card = generate(&png_with_alpha(500, 500)).unwrap().card.unwrap();
        assert_eq!(card.mime_type, "image/png");
        assert_eq!((card.width, card.height), (CARD_EDGE, CARD_EDGE));
    }

    #[test]
    fn a_crop_at_card_size_covers_a_card_square() {
        let card = crop(&jpeg(1200, 900), (100, 50, 1000, 800), Rendition::Card)
            .expect("crop")
            .expect("small enough to crop whole");
        assert_eq!(dimensions(&card), Some((165, CARD_EDGE)));
        let small = crop(&jpeg(64, 48), (8, 8, 16, 12), Rendition::Card)
            .expect("crop")
            .expect("small enough to crop whole");
        assert_eq!(dimensions(&small), Some((16, 12)));
    }
}
