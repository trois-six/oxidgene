//! IIIF Image API services: what OxidGene reads of an `info.json`, the
//! [`ArchiveImage`] of a view built on an image-service base, and, for a
//! caller downloading a view at full resolution, the largest image the
//! service serves and the grid of its tiles.
//!
//! The base is the address the adapter knows the service by on the portal's
//! own origin. It is never the `id`/`@id` the `info.json` declares, which on
//! some portals names an internal host. Image API 2 and 3 differ in the
//! keyword for the whole image (`full`, `max`), in how they state their
//! compliance level, and in where they declare their bounds (`maxWidth`,
//! `maxHeight`, `maxArea`: in a profile object for API 2, at the top for
//! API 3); all are read.
//!
//! A service may serve the whole image (`full`, `max`) even with bounds
//! below the image's size, or scale it down to them; and some portals
//! refuse the whole image while their viewer is served its tiles at full
//! resolution (`403`, observed on a Pleade portal in 2026-12). As with
//! [Zoomify](crate::zoomify), this module computes the addresses; fetching
//! them, and stitching the tiles, stay the caller's.

use serde::Deserialize;

use crate::platform::markup;
use crate::{ArchiveImage, ResolveError};

/// The longest side the viewer asks for where the service scales freely.
pub(crate) const PICTURE_BOUND: u32 = 2048;

/// The narrowest listed size a gallery tile is built from.
pub(crate) const THUMBNAIL_MIN_WIDTH: u32 = 150;

/// A size the service lists; one without a `height` reads `0`, asked by
/// width alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
struct Size {
    width: u32,
    #[serde(default)]
    height: u32,
}

/// A tile size the service declares, with the scale factors it serves it
/// at; a tile without a `height` is square.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct TileSpec {
    width: u32,
    #[serde(default)]
    height: Option<u32>,
    #[serde(default, rename = "scaleFactors")]
    scale_factors: Vec<u32>,
}

/// One tile of the whole image at full resolution: its address, and its
/// place and size in the picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IiifTile {
    pub url: String,
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

/// What OxidGene reads of an image service's `info.json`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ImageInfo {
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    sizes: Vec<Size>,
    #[serde(default)]
    tiles: Vec<TileSpec>,
    /// Image API 3 declares its bounds at the top of the document.
    #[serde(default, rename = "maxWidth")]
    max_width: Option<u32>,
    #[serde(default, rename = "maxHeight")]
    max_height: Option<u32>,
    #[serde(default, rename = "maxArea")]
    max_area: Option<u64>,
    /// Image API 2: a list whose first entry is the level's URL. Image API
    /// 3: the level itself, `level0` to `level2`.
    #[serde(default)]
    profile: serde_json::Value,
    #[serde(default, rename = "@context")]
    context: serde_json::Value,
    #[serde(default, rename = "type")]
    kind: Option<String>,
}

/// Reads an `info.json`; one without a pixel size is a changed answer.
/// An answer that is no `info.json` at all goes through
/// [`markup::unreadable`]: an anti-bot or maintenance page served as a
/// success is told apart from drift.
pub(crate) fn image_info(answer: &str) -> Result<ImageInfo, ResolveError> {
    let info: ImageInfo = serde_json::from_str(answer).map_err(|_| {
        markup::unreadable(answer, "iiif: info.json lacks the image size".to_owned())
    })?;
    if info.width == 0 || info.height == 0 {
        return Err(unexpected());
    }
    Ok(info)
}

fn unexpected() -> ResolveError {
    ResolveError::UnexpectedResponse("iiif: info.json lacks the image size".to_owned())
}

impl ImageInfo {
    /// Reads an `info.json`.
    ///
    /// # Errors
    ///
    /// An answer that is no `info.json`, or one without a pixel size.
    pub fn parse(answer: &str) -> Result<Self, ResolveError> {
        image_info(answer)
    }

    /// The address of the service's `info.json` under `base` (no trailing
    /// slash).
    pub fn info_url(base: &str) -> String {
        format!("{base}/info.json")
    }

    /// The address of the whole image under `base` at the size segment
    /// given: [`Self::whole`], or [`Self::bounded_segment`].
    pub fn size_url(base: &str, segment: &str) -> String {
        format!("{base}/full/{segment}/0/default.jpg")
    }

    /// Whether the service follows Image API 3.
    pub fn is_version_3(&self) -> bool {
        self.kind.as_deref() == Some("ImageService3")
            || match &self.context {
                serde_json::Value::String(context) => context.contains("/image/3/"),
                serde_json::Value::Array(contexts) => contexts
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .any(|context| context.contains("/image/3/")),
                _ => false,
            }
    }

    /// Whether the service scales to any size: level 2.
    fn scales_freely(&self) -> bool {
        let level = match &self.profile {
            serde_json::Value::Array(entries) => entries.first(),
            other => Some(other),
        };
        level
            .and_then(serde_json::Value::as_str)
            .is_some_and(|level| level == "level2" || level.ends_with("level2.json"))
    }

    /// The size keyword of the whole image: `full` (Image API 2) or `max`
    /// (API 3).
    pub fn whole(&self) -> &'static str {
        if self.is_version_3() { "max" } else { "full" }
    }

    /// A bound of the service: at the top of the document (API 3), else in
    /// a profile object (API 2).
    fn bound<T: Copy>(
        &self,
        top: Option<T>,
        name: &str,
        read: fn(&serde_json::Value) -> Option<T>,
    ) -> Option<T> {
        top.or_else(|| {
            self.profile
                .as_array()?
                .iter()
                .filter(|entry| entry.is_object())
                .find_map(|entry| read(&entry[name]))
        })
    }

    /// Whether the service declares any bound (`maxWidth`, `maxHeight`,
    /// `maxArea`), even one above the image's own size.
    pub fn declares_bounds(&self) -> bool {
        let any = |name: &str| {
            self.bound(None::<u64>, name, serde_json::Value::as_u64)
                .is_some()
        };
        self.max_width.is_some()
            || self.max_height.is_some()
            || self.max_area.is_some()
            || ["maxWidth", "maxHeight", "maxArea"].into_iter().any(any)
    }

    /// The largest `(width, height)` the service serves of the image: the
    /// image's own size scaled down to its declared bounds, `maxHeight`
    /// defaulting to `maxWidth`.
    pub fn largest(&self) -> (u32, u32) {
        let as_u32 = |value: &serde_json::Value| value.as_u64().and_then(|v| u32::try_from(v).ok());
        let max_width = self.bound(self.max_width, "maxWidth", as_u32);
        let max_height = self
            .bound(self.max_height, "maxHeight", as_u32)
            .or(max_width);
        let max_area = self.bound(self.max_area, "maxArea", serde_json::Value::as_u64);
        let (width, height) = (f64::from(self.width), f64::from(self.height));
        let mut shrink = 1.0_f64;
        if let Some(limit) = max_width {
            shrink = shrink.min(f64::from(limit) / width);
        }
        if let Some(limit) = max_height {
            shrink = shrink.min(f64::from(limit) / height);
        }
        if let Some(limit) = max_area {
            #[expect(
                clippy::cast_precision_loss,
                reason = "an area of pixels, far below 2^52"
            )]
            let area = limit as f64;
            shrink = shrink.min((area / (width * height)).sqrt());
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a side scaled down from a u32, floored, never negative"
        )]
        let scaled = |side: f64| (side * shrink).floor() as u32;
        (scaled(width), scaled(height))
    }

    /// The size segment asking for the largest image within the service's
    /// bounds (`<width>,`), when they are below the image's own size: what
    /// to ask for when the whole image comes back smaller than the image.
    pub fn bounded_segment(&self) -> Option<String> {
        let largest = self.largest();
        (largest != (self.width, self.height)).then(|| format!("{},", largest.0))
    }

    /// The width of the largest size the service lists, when it lists any.
    pub fn largest_listed(&self) -> Option<u32> {
        self.sizes.iter().map(|size| size.width).max()
    }

    /// The tiles of the whole image at full resolution under `base` (no
    /// trailing slash), row by row: what a viewer asks for at its deepest
    /// zoom, for a portal that refuses the whole image. `None` when the
    /// service declares no tiles at scale factor 1.
    pub fn tiles(&self, base: &str) -> Option<Vec<IiifTile>> {
        let (tile_width, tile_height) = self.tiles.iter().find_map(|spec| {
            let height = spec.height.unwrap_or(spec.width);
            (spec.scale_factors.contains(&1) && spec.width > 0 && height > 0)
                .then_some((spec.width, height))
        })?;
        let version_3 = self.is_version_3();
        let mut tiles = Vec::new();
        for top in (0..self.height).step_by(tile_height as usize) {
            for left in (0..self.width).step_by(tile_width as usize) {
                let width = tile_width.min(self.width - left);
                let height = tile_height.min(self.height - top);
                let size = if version_3 {
                    format!("{width},{height}")
                } else {
                    format!("{width},")
                };
                tiles.push(IiifTile {
                    url: format!("{base}/{left},{top},{width},{height}/{size}/0/default.jpg"),
                    left,
                    top,
                    width,
                    height,
                });
            }
        }
        Some(tiles)
    }

    /// The size parameter of the picture: bounded to the screen where the
    /// service scales freely, the whole image otherwise.
    pub(crate) fn picture_size(&self) -> String {
        if self.scales_freely() && self.width.max(self.height) > PICTURE_BOUND {
            format!("!{PICTURE_BOUND},{PICTURE_BOUND}")
        } else {
            self.whole().to_owned()
        }
    }

    /// The size parameter of the thumbnail: the smallest listed size wide
    /// enough for a tile, which every level serves, or the whole image.
    pub(crate) fn thumbnail_size(&self) -> String {
        self.sizes
            .iter()
            .filter(|size| size.width >= THUMBNAIL_MIN_WIDTH)
            .min_by_key(|size| size.width)
            .or_else(|| self.sizes.iter().max_by_key(|size| size.width))
            .map_or_else(
                || self.whole().to_owned(),
                |size| match size.height {
                    0 => format!("{},", size.width),
                    height => format!("{},{height}", size.width),
                },
            )
    }

    /// The view's image on the service at `base` (no trailing slash), such as
    /// `https://archives.example.org/iiif/register/12`.
    pub(crate) fn image(&self, base: &str) -> ArchiveImage {
        ArchiveImage {
            picture: format!("{base}/full/{}/0/default.jpg", self.picture_size()),
            thumbnail: format!("{base}/full/{}/0/default.jpg", self.thumbnail_size()),
            width: self.width,
            height: self.height,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An anti-bot or maintenance page served as a success is told apart
    /// from an info.json that changed shape.
    #[test]
    fn tells_a_challenge_or_an_outage_from_a_changed_info() {
        let challenge = "<title>Making sure you&#39;re not a bot!</title> Anubis";
        assert_eq!(image_info(challenge).err(), Some(ResolveError::Challenged));
        let maintenance = "<TITLE>Site under MAINTENANCE</TITLE>";
        assert_eq!(
            image_info(maintenance).err(),
            Some(ResolveError::Unreachable)
        );
        assert!(matches!(
            image_info("{}").err(),
            Some(ResolveError::UnexpectedResponse(_))
        ));
    }

    #[test]
    fn builds_a_view_on_a_level_2_service() {
        let info = image_info(
            r#"{"@context": "http://iiif.io/api/image/2/context.json",
                "@id": "http://internal-host.example.invalid/iiif/2/x",
                "width": 3352, "height": 2248,
                "sizes": [{"width": 105, "height": 70}, {"width": 210, "height": 141}, {"width": 419, "height": 281}],
                "profile": ["http://iiif.io/api/image/2/level2.json", {}]}"#,
        )
        .unwrap();
        assert_eq!(
            info.image("https://archives.example.org/iiif/12"),
            ArchiveImage {
                picture: "https://archives.example.org/iiif/12/full/!2048,2048/0/default.jpg"
                    .to_owned(),
                thumbnail: "https://archives.example.org/iiif/12/full/210,141/0/default.jpg"
                    .to_owned(),
                width: 3352,
                height: 2248,
            }
        );
    }

    #[test]
    fn falls_back_to_the_whole_image_below_level_2() {
        let level0 = image_info(
            r#"{"width": 1000, "height": 800, "profile": "http://iiif.io/api/image/2/level0.json"}"#,
        )
        .unwrap();
        assert_eq!(level0.picture_size(), "full");
        assert_eq!(level0.thumbnail_size(), "full");

        let version3 = image_info(
            r#"{"@context": "http://iiif.io/api/image/3/context.json", "type": "ImageService3",
                "id": "https://api.example.org/iiif/3/x", "width": 3000, "height": 2000,
                "profile": "level1", "sizes": [{"width": 100, "height": 66}]}"#,
        )
        .unwrap();
        assert_eq!(version3.picture_size(), "max");
        assert_eq!(version3.thumbnail_size(), "100,66");
        let level2 = image_info(
            r#"{"type": "ImageService3", "width": 3000, "height": 2000, "profile": "level2"}"#,
        )
        .unwrap();
        assert_eq!(level2.picture_size(), "!2048,2048");
        assert_eq!(level2.thumbnail_size(), "max");

        assert!(image_info(r#"{"width": 0, "height": 10}"#).is_err());
        assert!(image_info("not json").is_err());
    }

    /// A service is asked for its whole image; one bounded below the
    /// image's size has an explicit largest size, by width, height or area.
    #[test]
    fn a_bounded_service_has_an_explicit_largest_size() {
        let open = image_info(
            r#"{"@context":"http://iiif.io/api/image/2/context.json","width":6000,"height":3350,
                "profile":["http://iiif.io/api/image/2/level1.json"]}"#,
        )
        .unwrap();
        assert_eq!(open.whole(), "full");
        assert_eq!(open.largest(), (6000, 3350));
        assert_eq!(open.bounded_segment(), None);

        let by_width = image_info(
            r#"{"@context":"http://iiif.io/api/image/2/context.json","width":6000,"height":4000,
                "profile":["http://iiif.io/api/image/2/level1.json",{"maxWidth":3000}]}"#,
        )
        .unwrap();
        assert_eq!(by_width.largest(), (3000, 2000));
        assert_eq!(by_width.bounded_segment().as_deref(), Some("3000,"));

        let by_area = image_info(
            r#"{"@context":"http://iiif.io/api/image/3/context.json","type":"ImageService3",
                "width":4000,"height":4000,"maxArea":1000000,
                "sizes":[{"width":250,"height":250},{"width":1000,"height":1000}]}"#,
        )
        .unwrap();
        assert_eq!(by_area.whole(), "max");
        assert_eq!(by_area.largest(), (1000, 1000));
        assert_eq!(by_area.largest_listed(), Some(1000));
        assert!(by_area.is_version_3());
        assert!(by_width.declares_bounds() && by_area.declares_bounds());
        assert!(!open.declares_bounds());
        assert_eq!(
            ImageInfo::info_url("https://a.example.org/s"),
            "https://a.example.org/s/info.json"
        );
        assert_eq!(
            ImageInfo::size_url("https://a.example.org/s", "3000,"),
            "https://a.example.org/s/full/3000,/0/default.jpg"
        );
        // A listed size without its height is asked by width alone.
        let width_only =
            image_info(r#"{"width":4000,"height":3000,"sizes":[{"width":400}]}"#).unwrap();
        assert_eq!(width_only.thumbnail_size(), "400,");
    }

    /// The tiles at full resolution cover the image row by row, the last
    /// of each row and column cut to what remains, with API 2's and API 3's
    /// size segments; a service without tiles at scale factor 1 has none.
    #[test]
    fn the_tiles_at_full_resolution_cover_the_image() {
        let version2 = ImageInfo::parse(
            r#"{"@context":"http://iiif.io/api/image/2/context.json","width":1100,"height":600,
                "tiles":[{"width":512,"height":512,"scaleFactors":[1,2,4]}],
                "profile":["http://iiif.io/api/image/2/level1.json",{"maxWidth":5000}]}"#,
        )
        .unwrap();
        let tiles = version2
            .tiles("https://archives.example.org/iiif/v1")
            .unwrap();
        assert_eq!(tiles.len(), 6);
        assert_eq!(
            tiles[0].url,
            "https://archives.example.org/iiif/v1/0,0,512,512/512,/0/default.jpg"
        );
        assert_eq!(
            tiles[5],
            IiifTile {
                url: "https://archives.example.org/iiif/v1/1024,512,76,88/76,/0/default.jpg"
                    .to_owned(),
                left: 1024,
                top: 512,
                width: 76,
                height: 88,
            }
        );
        let covered: u32 = tiles.iter().map(|tile| tile.width * tile.height).sum();
        assert_eq!(covered, 1100 * 600);

        let version3 = ImageInfo::parse(
            r#"{"type":"ImageService3","width":600,"height":300,
                "tiles":[{"width":512,"scaleFactors":[1]}]}"#,
        )
        .unwrap();
        assert_eq!(
            version3.tiles("https://a.example.org/s").unwrap()[1].url,
            "https://a.example.org/s/512,0,88,300/88,300/0/default.jpg"
        );

        // A spec whose height is zero is passed over for the next.
        let skipped = ImageInfo::parse(
            r#"{"width":600,"height":300,"tiles":[{"width":512,"height":0,"scaleFactors":[1]},
                {"width":256,"scaleFactors":[1,2]}]}"#,
        )
        .unwrap();
        assert_eq!(skipped.tiles("b").unwrap().len(), 6);

        let coarse = ImageInfo::parse(
            r#"{"width":100,"height":100,"tiles":[{"width":256,"scaleFactors":[2,4]}]}"#,
        )
        .unwrap();
        assert_eq!(coarse.tiles("x"), None);
    }
}
