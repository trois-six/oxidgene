//! The pictures a gallery bundle supplies: thumbnails, document mosaics and vignette crops.

use super::*;

/// A picture a bundle names: a thumbnail of ours, or a remote page's
/// address, which the remote gate lets through or marks as not loaded.
#[component]
pub(super) fn BundledThumbnail(
    source: Option<String>,
    alt: String,
    class: Option<String>,
) -> Element {
    rsx! {
        if let Some(src) = source {
            GatedImage { src, alt, class }
        }
    }
}

/// The small square beside an attached person or couple.
///
/// A page we hold has a thumbnail we rasterised, which the viewer's bundle
/// draws. A page we only have a URL for has none and never will, so the
/// browser draws it from that URL — the same answer the tile, the mosaic and
/// the viewer give — once the remote gate lets it through, and a mark says
/// so until then. `thumbnail` is whichever of the two the page has.
#[component]
pub(super) fn AttachmentThumbnail(
    thumbnail: Option<String>,
    picture: AttachmentPicture,
) -> Element {
    const CLASS: &str = "media-vignette-thumbnail";
    match picture {
        AttachmentPicture::Portrait(image, sex) => rsx! {
            CroppedImage {
                image,
                alt: String::new(),
                class: CLASS.to_string(),
                fallback: CroppedSource::silhouette(sex),
            }
        },
        AttachmentPicture::Silhouette(sex) => rsx! {
            CroppedImage {
                image: CroppedSource::silhouette(sex),
                alt: String::new(),
                class: CLASS.to_string(),
            }
        },
        AttachmentPicture::Medium => rsx! {
            BundledThumbnail {
                source: thumbnail,
                alt: String::new(),
                class: CLASS.to_string(),
            }
        },
    }
}

fn document_mosaic_class(page_count: usize) -> &'static str {
    match page_count.min(4) {
        1 => "media-document-mosaic is-1",
        2 => "media-document-mosaic is-2",
        3 => "media-document-mosaic is-3",
        _ => "media-document-mosaic is-4",
    }
}

/// The pictures a document tile draws, one to four of them.
///
/// Never called with none: a document that can draw nothing falls back to the
/// labelled icon at the tile, alongside every other kind of file that has no
/// picture to show, rather than to a second icon of its own here.
#[component]
pub(super) fn DocumentMosaic(sources: Vec<String>) -> Element {
    let mosaic_class = document_mosaic_class(sources.len());
    rsx! {
        div { class: "{mosaic_class}",
            for (index, source) in sources.into_iter().enumerate() {
                div { key: "{index}", class: "media-document-mosaic-cell",
                    BundledThumbnail {
                        source: Some(source),
                        alt: String::new(),
                        class: Some("media-document-mosaic-page".to_string()),
                    }
                }
            }
        }
    }
}

/// One crop, drawn from wherever its pixels are: cut server-side when we hold
/// its file, else cut here from the picture's own address (see
/// [`CroppedSource`]), as a gallery bundle says.
#[component]
pub(super) fn BundledVignetteImage(
    image: Option<CroppedSource>,
    alt: String,
    class: Option<String>,
) -> Element {
    let gate = use_remote_gate();
    // A region of somebody else's picture: asked for like the picture.
    let blocked = image
        .as_ref()
        .and_then(|image| gate.blocked([image.source.as_str()]));
    rsx! {
        if let Some(blocked) = blocked {
            RemotePlaceholder { blocked, size: PlaceholderSize::Tile }
        } else if let Some(image) = image {
            CroppedImage { image, alt, class }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_mosaics_cover_one_to_four_pages() {
        assert_eq!(document_mosaic_class(1), "media-document-mosaic is-1");
        assert_eq!(document_mosaic_class(2), "media-document-mosaic is-2");
        assert_eq!(document_mosaic_class(3), "media-document-mosaic is-3");
        assert_eq!(document_mosaic_class(4), "media-document-mosaic is-4");
        assert_eq!(document_mosaic_class(38), "media-document-mosaic is-4");
    }
}
