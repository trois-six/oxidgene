//! The media grid that sits in a person's or a couple's edit modal.
//!
//! A tile per file, then the upload cell. Choosing Edit in a tile's ⋮ menu
//! opens an inline panel under the grid rather than a second modal: the
//! gallery already lives inside a modal, and stacking one on another leaves
//! the user with two Cancel buttons and no way to tell which closes what.
//!
//! # What the grid shows without one request per tile
//!
//! The media-link listing supplies tile metadata. One gallery bundle then
//! supplies thumbnails, document mosaics, vignette crops, and event links for
//! every visible tile in bounded batches.
//!
//! # Thumbnails are requested, never assumed
//!
//! `thumbnail_key` being absent is the server saying it could not rasterise
//! this file — a PDF, or an image whose decode failed at upload. The tile
//! draws a labelled file icon in that case instead of a broken image, which is
//! what an `<img>` onto a 404 gives you.
//!
//! # Modules
//!
//! - `tile`, `vignette_tile`, `thumbnails`: the grid's tiles and their pictures.
//! - `library`: the tree-wide grid and the route that opens the viewer.
//! - `edit_panel`, `pages`, `cropper_host`: editing a media, its pages and its
//!   identifications.
//! - `viewer`, `facts`, `relations`, `attachment`, `download`: the full-size
//!   viewer, its facts column, the relation list, the attachment picker and
//!   the downloads.

use crate::utils::{parse_privacy, use_synced};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use chrono::NaiveDate;
use dioxus::prelude::*;
use oxidgene_core::enums::{DocumentCategory, Privacy, Sex, SourceMediaType};
use oxidgene_core::types::{PersonName, RecordKind, Vignette};
use uuid::Uuid;

use crate::api::{
    ApiClient, ApiError, CroppedSource, GalleryPdfPage, MediaKind, MediaSource, MediaWithLink,
    SetPortraitBody,
};
use crate::components::confirm_dialog::ConfirmDialog;
use crate::components::context_menu::{
    ContextMenuSurface, MenuButton, focus_trigger, long_press_end, long_press_start, trigger_point,
};
use crate::components::cropped_image::CroppedImage;
use crate::components::date_input::{DateInput, DateParts, format_date};
use crate::components::document_form::DocumentForm;
use crate::components::image_cropper::ImageCropper;
use crate::components::media_input::MediaInput;
use crate::components::media_stage::{MediaStage, StagePicture};
use crate::components::modal::Modal;
use crate::components::pager::Pager;
use crate::components::pdf_viewer::{
    PdfFile, PdfPreview, PdfViewer, opens_in_pdf_viewer, pdf_preview_page,
};
use crate::components::place_input::{render_place_input, resolve_place};
use crate::components::remote_media::{
    GatedImage, Picture, PlaceholderSize, RemoteGate, RemotePlaceholder, use_remote_gate,
};
use crate::components::resource_view::{ResourceView, SkeletonShape, retry_of};
use crate::components::search_person::SearchPerson;
use crate::components::tags::{TagBadges, TagPicker};
use crate::components::text_field::{TextArea, TextInput};
use crate::i18n::{I18n, use_i18n};
use crate::permissions::{IfCan, Permission, use_can, use_tree_permissions};
use crate::router::Route;
use crate::ui_observability::{UiCommand, measure_ui, trace_ui_action, use_ui_resource};
use crate::writes::use_write_generations;
use oxidgene_contract::media::{MediaUpdate, NewMediaLink, VignetteUpdate};
use oxidgene_contract::patch::Patch;
use oxidgene_core::id::Id;

mod attachment;
mod cropper_host;
mod download;
mod edit_panel;
mod facts;
mod library;
mod pages;
mod relations;
mod thumbnails;
mod tile;
mod viewer;
mod vignette_tile;

use attachment::{
    MediaAttachmentMode, MediaAttachmentPicker, MediaAttachmentScope, MediaFamilyChoice,
    attachment_media_id, set_event_link,
};
use cropper_host::{CropperHost, IdentificationCropperHost};
use download::{DownloadMediaButton, MediaDownloadSource, media_size};
pub(crate) use download::{archive_stem, download_name};
use edit_panel::MediaEditPanel;
pub(crate) use edit_panel::{MediaClassification, MediaEventsChecklist};
use facts::{MediaFacts, ViewerFacts};
pub use library::{MediaLibraryGrid, MediaLibraryTile, MediaRouteViewer};
use pages::DocumentPages;
use relations::{
    AttachmentPicture, AttachmentStandIns, MediaEventLinks, MediaRelation, MediaRelations,
    attachment_choices, attachments, has_person_identification, identifications,
};
use thumbnails::{AttachmentThumbnail, BundledThumbnail, BundledVignetteImage, DocumentMosaic};
use tile::{MediaTile, drawn_as_picture, remote_picture_address};
use viewer::{MediaViewer, primary_person_name};
use vignette_tile::VignetteTile;

/// What the gallery's media are attached to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MediaOwner {
    Person(Uuid),
    Family(Uuid),
    /// An event's evidence: the certificate, the register page, the photograph
    /// of the ceremony. Distinct from a person's media even when it is the
    /// same file — "the act that proves this marriage" and "a picture of this
    /// person" are two claims, and only the first belongs in a citation.
    Event(Uuid),
}

/// An event available from a person's read-only media gallery.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaEventLinkOption {
    pub event_id: Uuid,
    pub label: String,
    pub date: Option<String>,
    pub date_sort: Option<NaiveDate>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MediaEventMenu {
    Link,
}

impl MediaOwner {
    fn entity_type(&self) -> &'static str {
        match self {
            Self::Person(_) => "person",
            Self::Family(_) => "family",
            Self::Event(_) => "event",
        }
    }

    pub(crate) fn id(&self) -> Uuid {
        match self {
            Self::Person(id) | Self::Family(id) | Self::Event(id) => *id,
        }
    }

    /// The person owning the gallery, when a person does.
    fn person(&self) -> Option<Uuid> {
        match self {
            Self::Person(id) => Some(*id),
            Self::Family(_) | Self::Event(_) => None,
        }
    }

    /// Only a person has a profile photo — a family's card shows its spouses',
    /// and an event has no portrait to be.
    fn supports_profile(&self) -> bool {
        matches!(self, Self::Person(_))
    }
}

#[derive(Props, Clone, PartialEq)]
pub struct MediaGalleryProps {
    pub tree_id: Uuid,
    pub owner: MediaOwner,
    /// Family-owned media to include in a person's read-only profile gallery.
    /// The manager leaves this empty so edits remain scoped to its explicit
    /// owner rather than silently changing a couple from a person's modal.
    #[props(default)]
    pub related_family_ids: Vec<Uuid>,
    /// Events a media or a crop may be attached to, as (id, label) pairs.
    #[props(default)]
    pub events: Vec<(Uuid, String)>,
    /// Events the reader may link from a person's media gallery.
    #[props(default)]
    pub profile_event_links: Vec<MediaEventLinkOption>,
    /// Show the files without offering to change them.
    ///
    /// The person profile page is a reader's view: it shows what is attached
    /// and lets a file be opened, but uploading, cropping, retitling and
    /// detaching all belong to the edit modal. Rendering the same grid with
    /// its controls withheld keeps the two views looking like one gallery,
    /// which is what a reader who then clicks Edit expects to find.
    #[props(default = false)]
    pub read_only: bool,
    /// Render only the linked media as a compact row of tiles.
    #[props(default = false)]
    pub compact: bool,
    /// Page-level batch data for read-only compact galleries.
    #[props(default)]
    pub preloaded_tiles: Option<Vec<MediaWithLink>>,
    /// Display-ready sources matching `preloaded_tiles`.
    ///
    /// Shared rather than owned: the sources are base64 data URIs of every
    /// thumbnail, and a profile hands the same bundle to the gallery of every
    /// event it documents. Cloning it per gallery copied megabytes of strings
    /// on each render, and comparing it byte by byte cost as much again;
    /// `Arc` reduces both to a pointer check.
    #[props(default)]
    pub preloaded_bundle: Option<std::sync::Arc<crate::api::GalleryBundle>>,
    /// Portrait assignment matching a preloaded person gallery.
    #[props(default)]
    pub preloaded_portrait: Option<(Option<Uuid>, Option<Uuid>)>,
    /// The crops a preloaded gallery shows: a person's identifications, or
    /// the regions cut for an event.
    #[props(default)]
    pub preloaded_vignettes: Option<Vec<Vignette>>,
}

/// Whether a reader's full gallery, loaded, holds neither a medium nor a
/// crop.
fn reads_empty(
    compact: bool,
    read_only: bool,
    loaded: bool,
    items: &[MediaWithLink],
    vignettes: &[Vignette],
) -> bool {
    !compact && read_only && loaded && items.is_empty() && vignettes.is_empty()
}

/// `preloaded` when there is, else what `load` finds — only then run.
async fn or_load<T>(preloaded: Option<T>, load: impl Future<Output = Option<T>>) -> Option<T> {
    match preloaded {
        Some(value) => Some(value),
        None => load.await,
    }
}

/// The portrait `person`, if any, has chosen: a whole medium, or a crop.
async fn load_portrait(
    api: &ApiClient,
    tree_id: Uuid,
    person: Option<Uuid>,
) -> Option<(Option<Uuid>, Option<Uuid>)> {
    let person = api.get_person(tree_id, person?).await.ok()?;
    Some((person.portrait_media_id, person.portrait_vignette_id))
}

/// The regions of media where `person`, if any, has been identified.
async fn load_person_vignettes(
    api: &ApiClient,
    tree_id: Uuid,
    person: Option<Uuid>,
) -> Option<Vec<Vignette>> {
    api.list_person_vignettes(tree_id, person?).await.ok()
}

/// The media of `owner`, then those of the related families it does not
/// already show.
async fn load_tiles(
    api: &ApiClient,
    tree_id: Uuid,
    owner: MediaOwner,
    related_family_ids: Vec<Uuid>,
) -> Result<Vec<MediaWithLink>, ApiError> {
    let mut items = api
        .list_entity_media(tree_id, owner.entity_type(), owner.id())
        .await?;
    let family_results = futures_util::future::join_all(
        related_family_ids
            .into_iter()
            .map(|family_id| api.list_entity_media(tree_id, "family", family_id)),
    )
    .await;
    let mut shown: HashSet<Uuid> = items.iter().map(|item| item.media.id).collect();
    for family_items in family_results {
        items.extend(
            family_items?
                .into_iter()
                .filter(|item| shown.insert(item.media.id)),
        );
    }
    Ok(items)
}

/// What opens the viewer: a media — a document, or one of its pages, which
/// opens its document on that page — and the link it was reached through,
/// which the viewer's delete names.
#[derive(Debug, Clone, Copy, PartialEq)]
struct MediaOpening {
    media_id: Uuid,
    link_id: Uuid,
}

impl MediaOpening {
    fn of(tile: &MediaWithLink) -> Self {
        Self {
            media_id: tile.media.id,
            link_id: tile.link_id,
        }
    }
}

/// Thumbnail grid + upload cell + inline edit panel.
#[component]
pub fn MediaGallery(props: MediaGalleryProps) -> Element {
    let api = use_context::<ApiClient>();
    let i18n = use_i18n();

    let tree_id = props.tree_id;
    let owner = props.owner;
    let events = props.events.clone();
    let profile_event_links = props.profile_event_links.clone();
    let read_only = props.read_only;
    let compact = props.compact;
    let related_family_ids = props.related_family_ids.clone();
    let preloaded_tiles = use_synced(props.preloaded_tiles.clone());
    let preloaded_bundle = use_synced(props.preloaded_bundle.clone());
    let preloaded_portrait = use_synced(props.preloaded_portrait);
    let preloaded_vignettes = use_synced(props.preloaded_vignettes.clone());

    // Read again after every write to the tree, from here or elsewhere
    // (docs/architecture.md §5.1). Cheaper and less error-prone than
    // mutating a local list in eight handlers and hoping they all agree with
    // the server; a preloaded gallery follows its host's props instead.
    let writes = use_write_generations();
    // Which media (or crop) represents this person, if the gallery belongs to
    // one. Portrait assignment is stored on the person.
    let portrait_owner = owner.person();
    let portrait = use_ui_resource("portrait", {
        let api = api.clone();
        move || {
            let api = api.clone();
            let _written = writes.tree(tree_id);
            let preloaded = preloaded_portrait();
            async move { or_load(preloaded, load_portrait(&api, tree_id, portrait_owner)).await }
        }
    });
    let portrait_read = portrait.read_unchecked();
    let portrait_pair = portrait_read.as_ref().and_then(|p| p.as_ref()).copied();
    drop(portrait_read);
    let portrait_media_id = portrait_pair.and_then(|(media, _)| media);
    let portrait_vignette_id = portrait_pair.and_then(|(_, vignette)| vignette);

    // Include the person's identified regions alongside whole-file attachments.
    let vignettes = use_ui_resource("media_vignettes", {
        let api = api.clone();
        move || {
            let api = api.clone();
            let _written = writes.tree(tree_id);
            let preloaded = preloaded_vignettes();
            async move {
                or_load(
                    preloaded,
                    load_person_vignettes(&api, tree_id, portrait_owner),
                )
                .await
            }
        }
    });
    let person_vignettes: Vec<Vignette> = vignettes
        .read_unchecked()
        .as_ref()
        .and_then(|v| v.clone())
        .unwrap_or_default();

    let mut editing = use_signal(|| None::<Uuid>);
    let mut creating = use_signal(|| false);
    let mut cropping = use_signal(|| None::<MediaWithLink>);
    let mut viewing = use_signal(|| None::<MediaOpening>);

    // Props are not reactive: a `use_resource` closure captures them once, so
    // navigating straight from one person to another re-renders the gallery
    // with a new `owner` and keeps showing the previous person's media. That
    // is not only stale, it is somebody else's photographs. Mirroring the prop
    // into a signal makes the read inside the resource reactive, which is what
    // re-runs it — the same shape `person_detail` uses for its person id.
    let showing = use_synced((tree_id, owner, related_family_ids));

    let tiles = use_ui_resource("media_tiles", {
        let api = api.clone();
        move || {
            let api = api.clone();
            let (tree_id, owner, related_family_ids) = showing();
            let _written = writes.tree(tree_id);
            let preloaded = preloaded_tiles();
            async move {
                match preloaded {
                    Some(items) => Ok(items),
                    None => load_tiles(&api, tree_id, owner, related_family_ids).await,
                }
            }
        }
    });

    let gallery_bundle = use_ui_resource("gallery_bundle", {
        let api = api.clone();
        move || {
            let api = api.clone();
            let media_ids = match &*tiles.read_unchecked() {
                Some(Ok(items)) => items.iter().map(|item| item.media.id).collect::<Vec<_>>(),
                _ => Vec::new(),
            };
            let vignette_ids = vignettes
                .read_unchecked()
                .as_ref()
                .and_then(|items| items.as_ref())
                .map(|items| items.iter().map(|item| item.id).collect::<Vec<_>>())
                .unwrap_or_default();
            let preloaded = preloaded_bundle();
            async move {
                let Some(bundle) = preloaded else {
                    let bundle = api.gallery_bundle(tree_id, &media_ids, &vignette_ids).await;
                    return std::sync::Arc::new(bundle);
                };
                bundle
            }
        }
    });

    let items: Vec<MediaWithLink> = match &*tiles.read_unchecked() {
        Some(Ok(items)) => items.clone(),
        Some(Err(e)) => {
            return ResourceView::section(SkeletonShape::Lines)
                .failed(e.message(&i18n), retry_of(tiles));
        }
        None => Vec::new(),
    };
    // Indexed by reference: the sources are base64 data URIs, so copying them
    // out of the bundle on every render is what made a profile with many
    // documents scroll badly.
    let bundle: std::sync::Arc<crate::api::GalleryBundle> = gallery_bundle
        .read_unchecked()
        .as_ref()
        .cloned()
        .unwrap_or_default();
    let (gallery_vignettes, rendered_items) = measure_ui("gallery_assembly", || {
        let gallery_media = bundle
            .media
            .iter()
            .map(|item| (item.media_id, item))
            .collect::<std::collections::HashMap<_, _>>();
        let gallery_vignettes = bundle
            .vignettes
            .iter()
            .map(|item| (item.vignette_id, &item.image))
            .collect::<std::collections::HashMap<_, _>>();
        let rendered_items = items
            .iter()
            .cloned()
            .map(|tile| {
                let bundle = gallery_media.get(&tile.media.id).copied();
                (tile, bundle)
            })
            .collect::<Vec<_>>();
        (gallery_vignettes, rendered_items)
    });

    let open_tile = editing().and_then(|id| items.iter().find(|t| t.media.id == id).cloned());
    // A reader looking at a person with no photographs should be told so,
    // not left with an empty rectangle that could equally mean "loading".
    let loaded = tiles.read_unchecked().is_some();
    let nothing_to_read = reads_empty(compact, read_only, loaded, &items, &person_vignettes);

    rsx! {
        div { class: if compact { "media-grid media-grid-compact" } else { "media-grid" },
            for (tile, bundle) in rendered_items {
                MediaTile {
                    key: "{tile.media.id}",
                    tree_id,
                    tile: tile.clone(),
                    show_profile: owner.supports_profile(),
                    person_id: portrait_owner,
                    is_portrait: portrait_media_id == Some(tile.media.id),
                    read_only,
                    thumbnail_source: bundle.and_then(|item| item.source.clone()),
                    document_previews: bundle.map(|item| item.document_previews.clone()).unwrap_or_default(),
                    portrayable: bundle.is_none_or(|item| item.portrayable),
                    pdf_page: bundle.and_then(|item| item.pdf_page.clone()),
                    media_event_ids: bundle.map(|item| item.event_ids.clone()).unwrap_or_default(),
                    profile_event_links: profile_event_links.clone(),
                    is_open: editing() == Some(tile.media.id),
                    on_edit: move |id| {
                        editing.set(if editing() == Some(id) { None } else { Some(id) });
                    },
                    on_crop: move |tile: MediaWithLink| cropping.set(Some(tile)),
                    on_view: move |tile: MediaWithLink| viewing.set(Some(MediaOpening::of(&tile))),
                }
            }
            for vignette in person_vignettes.iter().cloned() {
                VignetteTile {
                    key: "v{vignette.id}",
                    tree_id,
                    vignette: vignette.clone(),
                    image: gallery_vignettes.get(&vignette.id).copied().cloned(),
                    person_id: portrait_owner,
                    is_portrait: portrait_vignette_id == Some(vignette.id),
                    on_view: move |opening| viewing.set(Some(opening)),
                }
            }
            if !compact && !read_only {
                // One way in, because there is one kind of thing to add. A
                // single scan and a forty-page act are the same record — a
                // document with pages — so a second "just upload a file" cell
                // would only be this one with its fields hidden.
                div { class: "media-drop",
                    button {
                        class: "media-drop-btn",
                        r#type: "button",
                        onclick: move |_| creating.set(true),
                        span { class: "media-drop-icon", "+" }
                        span { class: "media-drop-label", {use_i18n().t("media.new_document")} }
                        span { class: "media-drop-hint", {use_i18n().t("media.new_document_hint")} }
                    }
                }
            }
        }

        if nothing_to_read {
            div { class: "media-empty", {use_i18n().t("media.none")} }
        }

        GalleryDialogs {
            tree_id,
            owner,
            events: events.clone(),
            read_only,
            creating,
            open_tile,
            editing,
            viewing,
            cropping,
        }
    }
}

/// The gallery's dialogs: a new document, the edit panel of the open tile,
/// the viewer, and the cropper.
#[component]
fn GalleryDialogs(
    tree_id: Uuid,
    owner: MediaOwner,
    events: Vec<(Uuid, String)>,
    read_only: bool,
    creating: Signal<bool>,
    open_tile: Option<MediaWithLink>,
    editing: Signal<Option<Uuid>>,
    viewing: Signal<Option<MediaOpening>>,
    cropping: Signal<Option<MediaWithLink>>,
) -> Element {
    rsx! {
        if creating() {
            DocumentForm {
                tree_id,
                owner,
                events: events.clone(),
                on_close: move |()| creating.set(false),
            }
        }

        if let Some(tile) = open_tile {
            MediaEditPanel {
                tree_id,
                tile,
                events: events.clone(),
                on_close: move |_| editing.set(None),
            }
        }

        if let Some(opening) = viewing() {
            MediaViewer {
                tree_id,
                opening,
                events: events.clone(),
                read_only,
                on_close: move |_| viewing.set(None),
            }
        }

        if let Some(tile) = cropping() {
            CropperHost {
                tree_id,
                tile,
                owner,
                events: events.clone(),
                on_close: move |_| cropping.set(None),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_owner_knows_its_own_wire_spelling() {
        let person = MediaOwner::Person(Uuid::nil());
        let family = MediaOwner::Family(Uuid::nil());
        let event = MediaOwner::Event(Uuid::nil());
        assert_eq!(person.entity_type(), "person");
        assert_eq!(family.entity_type(), "family");
        assert_eq!(event.entity_type(), "event");
        assert!(person.supports_profile());
        assert!(
            !family.supports_profile(),
            "a couple's card shows its spouses' portraits, not its own"
        );
        assert!(!event.supports_profile(), "an event has no portrait to be");
    }
}
