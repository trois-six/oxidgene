//! Zoomify tile pyramids: the numbering of their tiles.
//!
//! A view whose portal serves a Zoomify image gives
//! [`OriginalImage::Zoomify`](crate::OriginalImage::Zoomify), its base
//! address, and nothing else: the image is its tiles. `<base>/ImageProperties.xml`
//! gives its size and tile size, and `<base>/TileGroup<g>/<z>-<x>-<y>.jpg`
//! each tile. This module computes the grid of the largest level and the
//! address of each of its tiles from the properties, so that a caller
//! downloading a view need not re-implement the numbering. Fetching the tiles
//! and stitching them stay the caller's.
//!
//! Level `0` is the smallest, the first whose image fits one tile; each level
//! above doubles the one below, rounding up, until the whole image. The tiles
//! of the pyramid are numbered from level `0` up, each level in rows, and
//! grouped by 256: tile `n` is in `TileGroup<n / 256>`.

use std::fmt;

/// The tiles a `TileGroup` holds.
pub const TILES_PER_GROUP: u32 = 256;

/// The tile size a pyramid whose properties name none is cut in.
const DEFAULT_TILE_SIZE: u32 = 256;

/// The largest side, in pixels, a pyramid may declare: far past any scan.
const MAX_SIDE: u32 = 1 << 20;

/// The tile sizes accepted, which keep every tile count within a `u32`:
/// at most `2^20 / 32` tiles on a side.
const TILE_SIZES: std::ops::RangeInclusive<u32> = 32..=4096;

/// Why a pyramid's properties cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZoomifyError {
    /// `WIDTH` or `HEIGHT` is missing, zero, not a number or past what a
    /// scan is, or `TILESIZE` is not a tile size (32 to 4096 pixels).
    Properties,
    /// The pyramid has not the `NUMTILES` the properties declare, which
    /// would give tile addresses the server does not hold.
    TileCount { declared: u32, computed: u32 },
}

impl fmt::Display for ZoomifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Properties => f.write_str("the Zoomify properties have no usable size"),
            Self::TileCount { declared, computed } => write!(
                f,
                "the Zoomify properties declare {declared} tiles, its levels hold {computed}"
            ),
        }
    }
}

impl std::error::Error for ZoomifyError {}

/// A Zoomify pyramid, from its base address and `ImageProperties.xml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Zoomify {
    base: String,
    width: u32,
    height: u32,
    tile_size: u32,
}

impl Zoomify {
    /// The address of the properties of the pyramid at `base`
    /// (`OriginalImage::Zoomify { base }`).
    pub fn properties_url(base: &str) -> String {
        format!("{}/ImageProperties.xml", base.trim_end_matches('/'))
    }

    /// The pyramid at `base`, whose `ImageProperties.xml` is `properties`:
    /// `<IMAGE_PROPERTIES WIDTH="8000" HEIGHT="6000" NUMTILES="768"
    /// TILESIZE="256" … />`, in either case and either quotes.
    ///
    /// # Errors
    ///
    /// [`ZoomifyError::Properties`] when the size or the tile size is
    /// missing or absurd, [`ZoomifyError::TileCount`] when `NUMTILES` is
    /// present and is not the number of tiles of the levels.
    pub fn parse(base: &str, properties: &str) -> Result<Self, ZoomifyError> {
        let text = properties.to_ascii_lowercase().replace('\'', "\"");
        let number = |name: &str| {
            crate::platform::markup::attribute(&text, name)
                .and_then(|value| value.trim().parse::<u32>().ok())
        };
        let tile_size = match crate::platform::markup::attribute(&text, "tilesize") {
            None => DEFAULT_TILE_SIZE,
            Some(value) => value.trim().parse().map_err(|_| ZoomifyError::Properties)?,
        };
        let (Some(width), Some(height)) = (number("width"), number("height")) else {
            return Err(ZoomifyError::Properties);
        };
        let sane = |side: u32| (1..=MAX_SIDE).contains(&side);
        if !sane(width) || !sane(height) || !TILE_SIZES.contains(&tile_size) {
            return Err(ZoomifyError::Properties);
        }
        let pyramid = Self {
            base: base.trim_end_matches('/').to_owned(),
            width,
            height,
            tile_size,
        };
        if let Some(declared) = number("numtiles") {
            let computed = pyramid.tile_count();
            if declared != computed {
                return Err(ZoomifyError::TileCount { declared, computed });
            }
        }
        Ok(pyramid)
    }

    /// The width of the whole image, in pixels.
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// The height of the whole image, in pixels.
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// The side of a tile, in pixels.
    pub const fn tile_size(&self) -> u32 {
        self.tile_size
    }

    /// The pixel size of each level, the smallest first.
    fn sizes(&self) -> Vec<(u32, u32)> {
        let mut sizes = vec![(self.width, self.height)];
        while let Some(&(width, height)) = sizes.last() {
            if width <= self.tile_size && height <= self.tile_size {
                break;
            }
            sizes.push((width.div_ceil(2), height.div_ceil(2)));
        }
        sizes.reverse();
        sizes
    }

    fn grid(&self, (width, height): (u32, u32)) -> (u32, u32) {
        (
            width.div_ceil(self.tile_size),
            height.div_ceil(self.tile_size),
        )
    }

    /// The number of levels.
    pub fn level_count(&self) -> u32 {
        u32::try_from(self.sizes().len()).unwrap_or(u32::MAX)
    }

    /// The tiles of every level together, which is `NUMTILES`.
    pub fn tile_count(&self) -> u32 {
        self.sizes()
            .into_iter()
            .map(|size| {
                let (columns, rows) = self.grid(size);
                columns * rows
            })
            .sum()
    }

    /// The largest level, the whole image at its full resolution.
    pub fn largest_level(&self) -> ZoomifyLevel {
        let sizes = self.sizes();
        let below: u32 = sizes[..sizes.len() - 1]
            .iter()
            .map(|&size| {
                let (columns, rows) = self.grid(size);
                columns * rows
            })
            .sum();
        let (columns, rows) = self.grid((self.width, self.height));
        ZoomifyLevel {
            base: self.base.clone(),
            level: u32::try_from(sizes.len() - 1).unwrap_or(u32::MAX),
            width: self.width,
            height: self.height,
            tile_size: self.tile_size,
            columns,
            rows,
            first_index: below,
        }
    }
}

/// One level of a pyramid: its tile grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoomifyLevel {
    base: String,
    /// The level's number, `z` in a tile's address.
    pub level: u32,
    /// The level's size in pixels.
    pub width: u32,
    pub height: u32,
    pub tile_size: u32,
    /// The tiles per row, and the rows.
    pub columns: u32,
    pub rows: u32,
    /// The number of the level's first tile among the pyramid's.
    first_index: u32,
}

impl ZoomifyLevel {
    /// The level's tile count.
    pub const fn tile_count(&self) -> u32 {
        self.columns * self.rows
    }

    /// The address of the tile at column `x`, row `y`, `None` outside the
    /// grid.
    pub fn tile_url(&self, x: u32, y: u32) -> Option<String> {
        (x < self.columns && y < self.rows).then(|| {
            let index = self.first_index + y * self.columns + x;
            format!(
                "{}/TileGroup{}/{}-{x}-{y}.jpg",
                self.base,
                index / TILES_PER_GROUP,
                self.level
            )
        })
    }

    /// The tiles, row by row. The last column and row are cropped: their
    /// `width` and `height` are what the image leaves.
    pub fn tiles(&self) -> impl Iterator<Item = ZoomifyTile> + '_ {
        (0..self.rows).flat_map(move |y| {
            (0..self.columns).filter_map(move |x| {
                let left = x * self.tile_size;
                let top = y * self.tile_size;
                Some(ZoomifyTile {
                    x,
                    y,
                    url: self.tile_url(x, y)?,
                    left,
                    top,
                    width: self.tile_size.min(self.width - left),
                    height: self.tile_size.min(self.height - top),
                })
            })
        })
    }
}

/// One tile of a level, and where it goes in the stitched image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoomifyTile {
    /// The column and row in the level's grid.
    pub x: u32,
    pub y: u32,
    /// The tile's address.
    pub url: String,
    /// The pixel position of the tile's top left corner in the image.
    pub left: u32,
    pub top: u32,
    /// The tile's size in pixels, less than a tile's at the right and bottom
    /// edges.
    pub width: u32,
    pub height: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "https://archives.example.org/media/view_1";
    const PROPERTIES: &str = r#"<IMAGE_PROPERTIES WIDTH="8000" HEIGHT="6000" NUMTILES="1025" NUMIMAGES="1" VERSION="1.8" TILESIZE="256" />"#;

    #[test]
    fn names_the_properties_of_a_pyramid() {
        assert_eq!(
            Zoomify::properties_url("https://archives.example.org/media/view_1/"),
            "https://archives.example.org/media/view_1/ImageProperties.xml"
        );
    }

    #[test]
    fn computes_the_levels_and_the_grid_of_the_largest() {
        // 250x188, 500x375, 1000x750, 2000x1500, 4000x3000 and 8000x6000:
        // 1 + 4 + 12 + 48 + 192 + 768 tiles.
        let pyramid = Zoomify::parse(BASE, PROPERTIES).expect("a pyramid");
        assert_eq!((pyramid.width(), pyramid.height()), (8000, 6000));
        assert_eq!(pyramid.level_count(), 6);
        assert_eq!(pyramid.tile_count(), 1025);
        let level = pyramid.largest_level();
        assert_eq!((level.level, level.columns, level.rows), (5, 32, 24));
        assert_eq!(level.tile_count(), 768);
        assert_eq!(level.tiles().count(), 768);
    }

    #[test]
    fn numbers_the_tiles_from_the_smallest_level_in_groups_of_256() {
        let level = Zoomify::parse(BASE, PROPERTIES)
            .expect("a pyramid")
            .largest_level();
        // 257 tiles lie below the largest level: its first is tile 257,
        // in the second group.
        assert_eq!(
            level.tile_url(0, 0).as_deref(),
            Some("https://archives.example.org/media/view_1/TileGroup1/5-0-0.jpg")
        );
        // Tile 511 is the last of the second group, 512 the first of the
        // third: the largest level's tile 254 and 255.
        assert_eq!(
            level.tile_url(30, 7).as_deref(),
            Some("https://archives.example.org/media/view_1/TileGroup1/5-30-7.jpg")
        );
        assert_eq!(
            level.tile_url(31, 7).as_deref(),
            Some("https://archives.example.org/media/view_1/TileGroup2/5-31-7.jpg")
        );
        // The last of 1025 tiles is number 1024, in the fifth group.
        assert_eq!(
            level.tile_url(31, 23).as_deref(),
            Some("https://archives.example.org/media/view_1/TileGroup4/5-31-23.jpg")
        );
        assert_eq!(level.tile_url(32, 0), None);
        assert_eq!(level.tile_url(0, 24), None);
    }

    #[test]
    fn crops_the_tiles_of_the_last_column_and_row() {
        // 600x300 gives 150x75, 300x150 (2x1) and 600x300 (3x2): the
        // largest level's first tile is the third.
        let level = Zoomify::parse(BASE, "<IMAGE_PROPERTIES WIDTH=\"600\" HEIGHT=\"300\" />")
            .expect("a pyramid")
            .largest_level();
        assert_eq!((level.level, level.columns, level.rows), (2, 3, 2));
        let tiles: Vec<ZoomifyTile> = level.tiles().collect();
        assert_eq!(tiles.len(), 6);
        assert_eq!(
            tiles[0].url,
            "https://archives.example.org/media/view_1/TileGroup0/2-0-0.jpg"
        );
        let corner = &tiles[5];
        assert_eq!((corner.x, corner.y), (2, 1));
        assert_eq!((corner.left, corner.top), (512, 256));
        assert_eq!((corner.width, corner.height), (88, 44));
        // The tiles cover the image exactly.
        let area: u32 = tiles.iter().map(|tile| tile.width * tile.height).sum();
        assert_eq!(area, 600 * 300);
    }

    #[test]
    fn an_image_that_fits_one_tile_is_its_own_level() {
        let level = Zoomify::parse(
            BASE,
            "<IMAGE_PROPERTIES WIDTH='200' HEIGHT='100' TILESIZE='256'/>",
        )
        .expect("a pyramid")
        .largest_level();
        assert_eq!((level.level, level.tile_count()), (0, 1));
        assert_eq!(
            level.tile_url(0, 0).as_deref(),
            Some("https://archives.example.org/media/view_1/TileGroup0/0-0-0.jpg")
        );
    }

    #[test]
    fn refuses_properties_it_cannot_number() {
        for properties in [
            "",
            "<IMAGE_PROPERTIES HEIGHT=\"6000\" />",
            "<IMAGE_PROPERTIES WIDTH=\"0\" HEIGHT=\"6000\" />",
            "<IMAGE_PROPERTIES WIDTH=\"8000\" HEIGHT=\"6000\" TILESIZE=\"0\" />",
            "<IMAGE_PROPERTIES WIDTH=\"many\" HEIGHT=\"6000\" />",
            "<IMAGE_PROPERTIES WIDTH=\"4294967295\" HEIGHT=\"6000\" />",
        ] {
            assert_eq!(
                Zoomify::parse(BASE, properties),
                Err(ZoomifyError::Properties),
                "{properties}"
            );
        }
        // A tile count the levels do not give: the portal's addresses are
        // not the ones this numbering computes.
        assert_eq!(
            Zoomify::parse(
                BASE,
                "<IMAGE_PROPERTIES WIDTH=\"8000\" HEIGHT=\"6000\" NUMTILES=\"768\" />"
            ),
            Err(ZoomifyError::TileCount {
                declared: 768,
                computed: 1025
            })
        );
    }
}
