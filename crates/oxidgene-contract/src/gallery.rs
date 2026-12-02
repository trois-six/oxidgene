//! The pictures a screen draws: gallery bundles and portraits, as addresses
//! the client resolves (docs/api.md, Galleries).

use oxidgene_core::types::{ImageCrop, ImageSource};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGalleryBundle")
)]
pub struct GalleryBundle {
    pub media: Vec<GalleryMedia>,
    pub vignettes: Vec<GalleryVignette>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGalleryMedia")
)]
pub struct GalleryMedia {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "media_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub media_id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "source",
                into = "Option<oxidgene_core::graphql::ImageSourceView>",
                with = "oxidgene_core::graphql::option_image_source",
                owned = true
            )
        )
    )]
    pub source: Option<ImageSource>,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "event_ids",
                into = "Vec<oxidgene_core::id::Id>",
                with = "oxidgene_core::graphql::ids",
                owned = true
            )
        )
    )]
    pub event_ids: Vec<Uuid>,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "document_previews",
                into = "Vec<oxidgene_core::graphql::ImageSourceView>",
                with = "oxidgene_core::graphql::image_sources",
                owned = true
            )
        )
    )]
    pub document_previews: Vec<ImageSource>,
    /// Whether the medium may be chosen as a portrait as far as its type
    /// goes: false for a PDF page and for a document all of whose pages are
    /// PDFs (`Media::is_pdf_only`), which `PUT …/portrait` refuses. A tile
    /// may draw a PDF's thumbnail and still not be offered as a portrait.
    pub portrayable: bool,
    /// A document's page the client may draw itself: when no page of the
    /// document has a preview, its first page that is a PDF we hold without
    /// a thumbnail — a PDF of text, with no scan to take one from.
    pub pdf_page: Option<GalleryPdfPage>,
}

/// A PDF page a client draws a tile's picture from itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGalleryPdfPage")
)]
pub struct GalleryPdfPage {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "media_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub media_id: Uuid,
    /// Its size in bytes: drawing it means reading the whole file.
    pub file_size: i64,
    /// Its version, which the file's address carries.
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlGalleryVignette")
)]
pub struct GalleryVignette {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "vignette_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub vignette_id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "source",
                into = "oxidgene_core::graphql::ImageSourceView",
                with = "oxidgene_core::graphql::image_source",
                owned = true
            )
        )
    )]
    pub source: ImageSource,
    /// Set when `source` is a whole picture the client must crop itself — a
    /// region of a file we do not hold, which we never fetch to cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<ImageCrop>,
}

/// Where one person's portrait comes from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "graphql",
    derive(async_graphql::SimpleObject),
    graphql(name = "GqlPortraitImage")
)]
pub struct PortraitImage {
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(name = "person_id", into = "oxidgene_core::id::Id", owned = true)
        )
    )]
    pub person_id: Uuid,
    #[cfg_attr(
        feature = "graphql",
        graphql(
            skip,
            derived(
                name = "source",
                into = "oxidgene_core::graphql::ImageSourceView",
                with = "oxidgene_core::graphql::image_source",
                owned = true
            )
        )
    )]
    pub source: ImageSource,
    /// Set when `source` is a whole picture the client must crop itself — a
    /// face identified on a photograph we do not hold, which we never fetch to
    /// cut. Absent for every portrait the backend cuts for itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<ImageCrop>,
}
