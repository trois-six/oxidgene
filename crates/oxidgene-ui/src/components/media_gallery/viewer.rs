//! The full-size viewer of one media.

use super::*;
use crate::api::{GalleryAddresses as _, MediaTile as _};

fn vignette_overlay_style(vignette: &Vignette, width: Option<i32>, height: Option<i32>) -> String {
    let width = width.unwrap_or(1).max(1) as f64;
    let height = height.unwrap_or(1).max(1) as f64;
    format!(
        "left:{}%;top:{}%;width:{}%;height:{}%",
        vignette.x as f64 * 100.0 / width,
        vignette.y as f64 * 100.0 / height,
        vignette.width as f64 * 100.0 / width,
        vignette.height as f64 * 100.0 / height,
    )
}

fn primary_person_name_record(names: &[PersonName], person_id: Uuid) -> Option<&PersonName> {
    PersonName::primary(names.iter().filter(|name| name.person_id == person_id))
}

pub(super) fn primary_person_name(names: &[PersonName], person_id: Uuid) -> Option<String> {
    primary_person_name_record(names, person_id)
        .map(PersonName::display_name)
        .filter(|name| !name.is_empty())
}

/// The pictures of the viewer's `bundle`: the regions' crops, the page's
/// thumbnail when an attachment row draws it, and the attached persons'
/// portraits when the page cannot be drawn and they stand in for it, each
/// at its versioned address.
fn viewer_pictures(
    api: &ApiClient,
    tree_id: Uuid,
    bundle: &crate::api::MediaViewerBundle,
) -> crate::api::ResolvedPictures {
    let described = bundle.pages.get(bundle.page).unwrap_or(&bundle.media);
    let portraits: Vec<_> = if drawn_as_picture(described) {
        Vec::new()
    } else {
        bundle
            .persons
            .iter()
            .filter_map(|person| Some((person.person_id, person.portrait.clone()?)))
            .collect()
    };
    let gallery = if draws_page_thumbnail(bundle, described) {
        bundle.gallery.clone()
    } else {
        bundle.gallery.vignettes_only()
    };
    api.resolve_pictures(tree_id, &[&gallery], &portraits)
}

/// Whether an attachment row of the viewer draws the thumbnail we hold of
/// `described`, the page its `bundle` describes: a page drawn as a picture
/// from a thumbnail of ours, attached to a couple or to a person not
/// identified on it, whose row the identification would replace.
fn draws_page_thumbnail(
    bundle: &crate::api::MediaViewerBundle,
    described: &oxidgene_core::types::Media,
) -> bool {
    drawn_as_picture(described)
        && remote_picture_address(described).is_none()
        && bundle.links.iter().any(|link| {
            link.family_id.is_some()
                || link
                    .person_id
                    .is_some_and(|person| !has_person_identification(&bundle.vignettes, person))
        })
}

/// The viewer's frame while it has nothing else to show: its loading, or why
/// it could not load.
fn viewer_placeholder(i18n: &I18n, message: Element, on_close: EventHandler<()>) -> Element {
    rsx! {
        Modal {
            class: "media-viewer",
            backdrop_class: "cropper-backdrop",
            label: i18n.t("media.section"),
            on_close: move |_| on_close.call(()),
            div { class: "cropper-head",
                span { class: "cropper-title" }
                button {
                    class: "cropper-close",
                    r#type: "button",
                    aria_label: i18n.t("common.close"),
                    onclick: move |_| on_close.call(()),
                    "\u{00D7}"
                }
            }
            {message}
        }
    }
}

/// Full-size view of one media.
///
/// What "view" means depends on the file. An image, a video and an audio track
/// each have an element that takes a URL and plays it, so those are shown
/// where the reader is. Everything else — a PDF, a document, an archive — is
/// offered as a download instead of embedded, because an `<img>` or an
/// `<object>` onto one gives the reader a blank rectangle and no way to tell
/// whether that is the file or a failure.
///
/// This is the same overlay for a stored file and a remote URL; the only
/// difference is which URL goes into the element, which the tile has already
/// decided.
#[component]
pub(super) fn MediaViewer(
    tree_id: Uuid,
    opening: MediaOpening,
    events: Vec<(Uuid, String)>,
    read_only: bool,
    on_close: EventHandler<()>,
) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let gate = use_remote_gate();
    // The companion column starts as prose. A reader opened this to look at
    // the document, not to fill in a form, so the form is a step they take.
    let mut editing = use_signal(|| false);
    let mut managing_pages = use_signal(|| false);
    let mut identifying = use_signal(|| false);
    let mut relation_menu_at = use_signal(|| None::<(f64, f64)>);
    // Where the tag picker of the document sits, if it is open.
    let mut tags_menu_at = use_signal(|| None::<(f64, f64)>);
    let mut highlighted_vignette = use_signal(|| None::<Uuid>);
    let mut attachment_mode = use_signal(|| None::<MediaAttachmentMode>);
    let mut attachment_scope = use_signal(|| MediaAttachmentScope::Page);
    let mut attachment_busy = use_signal(|| false);
    let mut attachment_error = use_signal(|| None::<String>);
    let mut attachment_notice = use_signal(|| None::<String>);
    let mut family_choices = use_signal(Vec::<MediaFamilyChoice>::new);
    // Read again after every write to the tree, a change made from the
    // viewer among them.
    let writes = use_write_generations();
    // The page turned to, from 0; until the reader turns one, the page the
    // opened media names, which the bundle says.
    let page = use_signal(|| None::<usize>);
    // The page the browser refused to draw, if it refused one. Held by id so
    // turning the page tries afresh rather than inheriting a failure.
    let mut failed_preview = use_signal(|| None::<Uuid>);
    // The page pdf.js could not open, held by id like `failed_preview`.
    let mut failed_pdf = use_signal(|| None::<Uuid>);
    let pdf_position = use_signal(|| (1_u32, 0_u32));
    let pdf_goto = use_signal(|| None::<u32>);
    // The viewer's writes, offered to whom may make them
    // (docs/authorization.md §11).
    let permissions = use_tree_permissions();

    // `opening` names what opened the overlay, so it does not change when the
    // gallery refreshes underneath it; the bundle, reloaded after an edit,
    // keeps the facts (tags especially) current. The page draws as soon as it
    // arrives: its pictures and the page's file follow side by side.
    let viewer = use_ui_resource("media_viewer", {
        let api = api.clone();
        move || {
            let api = api.clone();
            let requested = page();
            let _written = writes.tree(tree_id);
            async move {
                api.media_viewer_bundle(tree_id, opening.media_id, requested)
                    .await
                    .map(Rc::new)
                    .map_err(|error| error.message(&i18n))
            }
        }
    });
    let pictures = use_ui_resource("media_viewer_pictures", {
        let api = api.clone();
        move || {
            let api = api.clone();
            let bundle = viewer
                .read()
                .as_ref()
                .and_then(|loaded| loaded.clone().ok());
            async move {
                match bundle {
                    Some(bundle) => viewer_pictures(&api, tree_id, &bundle),
                    None => crate::api::ResolvedPictures::default(),
                }
            }
        }
    });
    let close_attachment = use_callback(move |()| {
        attachment_mode.set(None);
        attachment_busy.set(false);
        attachment_error.set(None);
        family_choices.set(Vec::new());
    });

    let loaded = viewer.read_unchecked().as_ref().cloned();
    let bundle = match loaded {
        Some(Ok(bundle)) => bundle,
        Some(Err(message)) => {
            return viewer_placeholder(
                &i18n,
                ResourceView::section(SkeletonShape::Lines).failed(message, retry_of(viewer)),
                on_close,
            );
        }
        None => {
            return viewer_placeholder(
                &i18n,
                ResourceView::section(SkeletonShape::Lines).loading(),
                on_close,
            );
        }
    };
    let current_media = bundle.media.clone();
    let current_tile = MediaWithLink {
        link_id: opening.link_id,
        sort_order: 0,
        media: current_media.clone(),
    };
    let caption = current_tile.caption().to_string();
    let is_document = current_tile.media.is_document();

    // A document has no bytes of its own: what is shown is its current page,
    // which is a media in its own right. Everything below therefore reads the
    // page when there is one and the media itself when there is not.
    let page_list = &bundle.pages;
    let total_pages = page_list.len();
    // Clamp rather than trust the signal: deleting a page while the viewer is
    // open would otherwise leave it pointing past the end.
    let current = page()
        .unwrap_or(bundle.page)
        .min(total_pages.saturating_sub(1));
    let shown = page_list.get(current);

    let content_media = shown.cloned().unwrap_or_else(|| current_media.clone());
    let content_media_id = content_media.id;
    let attachment_target_media_id =
        attachment_media_id(attachment_scope(), current_tile.media.id, content_media_id);
    let (content_width, content_height) = (content_media.width, content_media.height);
    // Where the bytes on screen actually are. A document is always "unheld" —
    // it holds nothing — so asking the tile would answer about the shell and
    // say "file absent" over a photograph the reader is looking at.
    let content_source = crate::api::media_source(&content_media);
    let preview_failed = failed_preview() == Some(content_media_id);
    let kind = displayed_kind(&current_tile, shown, content_source, preview_failed);
    let pdf_failed = failed_pdf() == Some(content_media_id);
    let shows_pdf = opens_in_pdf_viewer(kind, content_source, pdf_failed);
    // A PDF's own pages, `(page, pages)` from 1, which the pager and the
    // count beside the title show and turn as they do a document's — unless
    // the PDF is one page of a document of several, whose pages they keep.
    let pdf_paged = pdf_drives_pager(shows_pdf, total_pages);
    let (pager_current, pager_total) =
        pager_position(pdf_paged.then(&*pdf_position), current, total_pages);
    // Only a media we hold has a file of ours to draw. A remote one is
    // drawn straight from its URL, and asking the server for bytes it never
    // stored is a request that can only 404.
    let url = displayed_address(
        &content_media,
        asset_to_fetch(content_source, kind, content_media_id)
            .and_then(|_| api.media_file_url(tree_id, &content_media)),
    );
    // Somebody else's address reaches the stage or a player once the
    // remote gate lets it through; its placeholder stands there until then.
    let gated = url.as_deref().map(|address| gate.picture(address));
    let held_back = gated.as_ref().and_then(Picture::blocked);
    let url = gated.and_then(Picture::drawn);
    let facts = ViewerFacts::of(
        &bundle,
        &pictures.read_unchecked().clone().unwrap_or_default(),
        &content_media,
        &i18n,
    );

    let _aside_mode = aside_mode(editing(), managing_pages());

    // The relation menu — attach the page or the document to a person or a
    // couple, and identify somebody on a picture — over an image and a PDF
    // alike; a PDF has no identification, its pages being no picture to cut.
    let relation_button = rsx! {
        if permissions.tags_records() {
            button {
                class: "isb-btn media-relation-menu-button",
                r#type: "button",
                title: i18n.t("media.relations"),
                aria_label: i18n.t("media.relations"),
                onclick: move |event: Event<MouseData>| {
                    let point = event.client_coordinates();
                    relation_menu_at.set(Some((point.x, point.y)));
                },
                svg {
                    width: "16", height: "16", fill: "none", "viewBox": "0 0 24 24",
                    stroke: "currentColor", "strokeWidth": "2",
                    circle { cx: "12", cy: "12", r: "9" }
                    circle { cx: "12", cy: "12", r: "5" }
                    circle { cx: "12", cy: "12", r: "1" }
                }
            }
        }
    };
    let relation_tools = rsx! {
                    if let Some(at) = relation_menu_at() {
                        RelationMenu {
                            at,
                            is_document,
                            on_close: move |()| relation_menu_at.set(None),
                            on_identify: (!shows_pdf).then(|| EventHandler::new(move |()| {
                                relation_menu_at.set(None);
                                identifying.set(true);
                            })),
                            on_attach: move |(scope, mode): (MediaAttachmentScope, MediaAttachmentMode)| {
                                relation_menu_at.set(None);
                                close_attachment.call(());
                                attachment_notice.set(None);
                                attachment_scope.set(scope);
                                attachment_mode.set(Some(mode));
                            },
                            on_tags: move |at: (f64, f64)| {
                                relation_menu_at.set(None);
                                tags_menu_at.set(Some(at));
                            },
                        }
                    }
                    DocumentTagPicker {
                        tree_id,
                        media: current_media.clone(),
                        at: tags_menu_at,
                    }
                    MediaAttachmentPicker {
                        tree_id,
                        target_media_id: attachment_target_media_id,
                        mode: attachment_mode,
                        busy: attachment_busy,
                        error: attachment_error,
                        notice: attachment_notice,
                        family_choices,
                        on_close: close_attachment,
                    }
                    if let Some(message) = attachment_notice() {
                        div { class: "media-attachment-notice", "{message}" }
                    }
    };

    rsx! {
        Modal {
            class: "media-viewer",
            backdrop_class: "cropper-backdrop",
            label: caption.clone(),
            on_close: move |_| on_close.call(()),
            div { class: "cropper-head",
                span { class: "cropper-title", "{caption}" }
                {page_count(&i18n, pager_current, pager_total)}
                button {
                    class: "cropper-close",
                    r#type: "button",
                    aria_label: i18n.t("common.close"),
                    onclick: move |_| on_close.call(()),
                    "\u{00D7}"
                }
            }


            div { class: "media-viewer-body",
            aside {
                key: "media-viewer-aside-{content_media_id}-{_aside_mode}",
                class: "media-viewer-aside",
                if editing() {
                    MediaEditPanel {
                        key: "edit-{content_media_id}",
                        tree_id,
                        tile: current_tile.clone(),
                        events: events.clone(),
                        page: shown.cloned(),
                        page_number: shown.map(|_| current + 1),
                        embedded: true,
                        // The panel may have repointed the page at
                        // another URL, and the page list is what the
                        // image on screen is read from.
                        on_close: move |()| editing.set(false),
                    }
                } else if managing_pages() {
                    div { class: "media-panel is-embedded",
                        div { class: "media-panel-section",
                            label { {i18n.t("media.pages")} }
                            p { class: "pf-ns-hint", {i18n.t("media.pages_hint")} }
                            DocumentPages {
                                tree_id,
                                document_id: current_media.id,
                            }
                        }
                        div { class: "media-panel-actions",
                            button {
                                class: "btn btn-outline",
                                r#type: "button",
                                onclick: move |_| managing_pages.set(false),
                                {i18n.t("common.close")}
                            }
                        }
                    }
                } else {
                    MediaFacts {
                        key: "facts-{content_media_id}",
                        tree_id,
                        media: current_media.clone(),
                        page: shown.cloned(),
                        page_number: shown.map(|_| current + 1),
                        facts: facts.clone(),
                        events: events.clone(),
                        on_vignette_hover: move |vignette_id| highlighted_vignette.set(vignette_id),
                    }
                    // Not gated on `read_only`. That flag governs the
                    // *gallery* — uploading, cropping, detaching — which
                    // is restructuring what a person has. Recording when a
                    // scan was taken is describing the scan itself, and
                    // the moment a reader knows that is while looking at
                    // it. Sending them to the edit modal to type a date
                    // means leaving the page that prompted them.
                    div { class: "media-facts-actions",
                        TagBadges { tree_id: tree_id.to_string(), tags: current_media.tags.clone(), header: true }
                        if is_document && permissions.can(Permission::Edit) {
                            button {
                                class: "btn btn-outline media-facts-pages",
                                r#type: "button",
                                onclick: move |_| managing_pages.set(true),
                                {i18n.t("media.manage_pages")}
                            }
                        }
                        IfCan { permission: Permission::Edit,
                            button {
                                class: "pf-confirm-btn media-facts-edit",
                                r#type: "button",
                                onclick: move |_| editing.set(true),
                                {i18n.t("media.viewer_edit")}
                            }
                        }
                        IfCan { permission: Permission::Delete,
                            MediaDeleteButton {
                                tree_id,
                                media_id: current_media.id,
                                link_id: opening.link_id,
                                on_deleted: move |()| on_close.call(()),
                            }
                        }
                    }
                }
            }

            div { class: "media-viewer-main",
            if shows_pdf {
                PdfViewer {
                    key: "pdf-{content_media_id}",
                    tree_id,
                    file: PdfFile::of(&content_media).unwrap_or(PdfFile {
                        media_id: content_media_id,
                        version: String::new(),
                    }),
                    position: pdf_position,
                    goto: pdf_goto,
                    on_failed: move |()| failed_pdf.set(Some(content_media_id)),
                    controls: relation_button,
                    {relation_tools}
                }
            } else {
            MediaStage {
                key: "{content_media_id}",
                stage_key: content_media_id.to_string(),
                picture: match (url.clone(), kind) {
                    (Some(url), MediaKind::Image) => Some(StagePicture { url, alt: caption.clone() }),
                    _ => None,
                },
                on_picture_error: move |()| failed_preview.set(Some(content_media_id)),
                controls: relation_button,
                overlays: rsx! {
                    VignetteOverlays {
                        vignettes: facts.vignettes.clone(),
                        person_names: facts.names.clone(),
                        highlighted: highlighted_vignette(),
                        size: (content_width, content_height),
                    }
                },
                fallback: match held_back {
                    Some(blocked) => rsx! {
                        RemotePlaceholder { blocked, size: PlaceholderSize::Stage }
                    },
                    None => stage_fallback(&i18n, tree_id, kind, url.clone(), preview_failed, pdf_failed, &content_media),
                },
                {relation_tools}
            }
            }

            // The pager, the same as every list's: "the entry is on page
            // 27" is how a register is actually referenced.
            Pager {
                current: pager_current,
                total: pager_total,
                disabled: editing(),
                class: "media-pager",
                // The stage is keyed by the page, so the next one opens
                // fitted; a PDF scrolls to its page.
                on_select: move |index: usize| turn_page(pdf_paged, index, page, pdf_goto),
            }
            }
            }

            div { class: "cropper-foot",
                div { class: "cropper-actions",
                    ViewerDownloads {
                        tree_id,
                        document_id: current_media.id,
                        page: content_media.clone(),
                        current,
                        total_pages,
                        caption: caption.clone(),
                    }
                    button {
                        class: "btn btn-primary",
                        r#type: "button",
                        onclick: move |_| on_close.call(()),
                        {i18n.t("common.close")}
                    }
                }
            }
        }
        if identifying() {
            IdentificationCropperHost {
                tree_id,
                media: content_media,
                // Identifying somebody on a picture we do not hold
                // records its pixel size, and every crop drawn on it is
                // placed against that size: the reload brings both.
                on_complete: move |_| {
                    identifying.set(false);
                },
            }
        }
    }
}

/// The page whose file the viewer fetches to draw: one we hold, and not a
/// PDF, which the PDF viewer reads its own way and the fallback after a
/// failure offers as a download — a remote page is drawn from its address.
fn asset_to_fetch(source: MediaSource, kind: MediaKind, media_id: Uuid) -> Option<Uuid> {
    (source == MediaSource::Stored && kind != MediaKind::Pdf).then_some(media_id)
}

/// Where the viewer draws `page` from: its own address when it is somebody
/// else's, else the file `fetched` for it.
fn displayed_address(
    page: &oxidgene_core::types::Media,
    fetched: Option<String>,
) -> Option<String> {
    match crate::api::media_source(page) {
        MediaSource::Remote => Some(page.file_path.trim().to_string()),
        _ => fetched,
    }
}

/// Whether the viewer's pager turns a PDF's own pages: a PDF shown alone,
/// not one page of a document of several.
fn pdf_drives_pager(shows_pdf: bool, total_pages: usize) -> bool {
    shows_pdf && total_pages <= 1
}

/// Turns to page `index` (from 0): the document's page, or the PDF's, which
/// its viewer scrolls to.
fn turn_page(
    pdf_paged: bool,
    index: usize,
    mut page: Signal<Option<usize>>,
    mut goto: Signal<Option<u32>>,
) {
    if pdf_paged {
        goto.set(Some(u32::try_from(index + 1).unwrap_or(u32::MAX)));
    } else {
        page.set(Some(index));
    }
}

/// What the viewer's pager and page count show, `(index from 0, count)`: a
/// PDF's own pages when `pdf` gives them, `(page from 1, pages)`, else the
/// document's.
fn pager_position(pdf: Option<(u32, u32)>, current: usize, total_pages: usize) -> (usize, usize) {
    match pdf {
        Some((page, pages)) => (page.saturating_sub(1) as usize, pages as usize),
        None => (current, total_pages),
    }
}

/// Which panel the viewer's side column shows, as a key that remounts it.
fn aside_mode(editing: bool, managing_pages: bool) -> &'static str {
    if editing {
        "editing"
    } else if managing_pages {
        "pages"
    } else {
        "facts"
    }
}

/// « Page n of m » beside the title of a document of several pages.
pub(super) fn page_count(i18n: &I18n, current: usize, total_pages: usize) -> Element {
    if total_pages <= 1 {
        return rsx! {};
    }
    rsx! {
        span { class: "media-pager-count",
            {i18n.t_args(
                "pager.page_of",
                &[
                    ("page", &(current + 1).to_string()),
                    ("total", &total_pages.to_string()),
                ],
            )}
        }
    }
}

/// The viewer's relation menu: identify somebody on the picture, or attach
/// the page or the document to a person or a couple.
#[component]
fn RelationMenu(
    at: (f64, f64),
    is_document: bool,
    on_close: EventHandler<()>,
    /// Absent where nothing can be identified: on a PDF.
    on_identify: Option<EventHandler<()>>,
    on_attach: EventHandler<(MediaAttachmentScope, MediaAttachmentMode)>,
    on_tags: EventHandler<(f64, f64)>,
) -> Element {
    let i18n = use_i18n();
    let (x, y) = at;
    rsx! {
        ContextMenuSurface {
            x,
            y,
            menu_class: "context-menu-media-relations".to_string(),
            on_close: move |_| on_close.call(()),
            if let Some(on_identify) = on_identify {
                button {
                    role: "menuitem",
                    class: "context-menu-item",
                    r#type: "button",
                    onclick: move |_| on_identify.call(()),
                    {i18n.t("media.identify_person")}
                }
            }
            for (scope, mode, label) in attachment_choices(is_document).iter().copied() {
                button {
                    key: "{label}",
                    role: "menuitem",
                    class: "context-menu-item",
                    r#type: "button",
                    onclick: move |_| on_attach.call((scope, mode)),
                    {i18n.t(label)}
                }
            }
            button {
                role: "menuitem",
                class: "context-menu-item",
                r#type: "button",
                onclick: move |_| on_tags.call(at),
                {i18n.t("tag.picker.open")}
            }
        }
    }
}

/// The tag picker of a document, opened from the viewer's relation menu at
/// `at`: the tags are the document's, never its pages'.
#[component]
fn DocumentTagPicker(
    tree_id: Uuid,
    media: oxidgene_core::types::Media,
    at: Signal<Option<(f64, f64)>>,
) -> Element {
    let Some((x, y)) = at() else {
        return rsx! {};
    };
    rsx! {
        TagPicker {
            tree_id,
            kind: RecordKind::Media,
            record_id: media.id,
            tags: media.tags.clone(),
            x,
            y,
            on_close: move |()| at.set(None),
        }
    }
}

/// The regions identified on the page on screen, over its picture; the one
/// hovered in the facts column stands out.
#[component]
fn VignetteOverlays(
    vignettes: Vec<Vignette>,
    person_names: Vec<PersonName>,
    highlighted: Option<Uuid>,
    size: (Option<i32>, Option<i32>),
) -> Element {
    let (content_width, content_height) = size;
    rsx! {
        for vignette in vignettes.iter() {
            div {
                key: "{vignette.id}",
                class: if highlighted == Some(vignette.id) {
                    "media-viewer-vignette is-active"
                } else {
                    "media-viewer-vignette"
                },
                style: "{vignette_overlay_style(vignette, content_width, content_height)}",
                onpointerdown: move |event| event.stop_propagation(),
                if let Some(person_id) = vignette.person_id
                    && let Some(person) = primary_person_name_record(&person_names, person_id)
                {
                    span { class: "media-viewer-vignette-label",
                        if let Some(surname) = person.full_surname() {
                            span { class: "media-viewer-vignette-surname", "{surname.to_uppercase()}" }
                        }
                        if let Some(given_names) = person.given_names.as_ref() {
                            span { class: "media-viewer-vignette-given", "{given_names}" }
                        }
                    }
                }
            }
        }
    }
}

/// What the viewer draws a page as: its file's kind, the document's when
/// there is no page, and a picture for a remote page nothing declared until
/// the browser refuses it — the browser fetching it is the only reader able
/// to tell.
fn displayed_kind(
    tile: &MediaWithLink,
    shown: Option<&oxidgene_core::types::Media>,
    source: MediaSource,
    preview_failed: bool,
) -> MediaKind {
    let kind = match shown {
        Some(page) => crate::api::media_kind(&page.mime_type),
        None if tile.media.is_document() => MediaKind::Document,
        None => tile.kind(),
    };
    let declared = shown.map_or(&tile.media.mime_type, |page| &page.mime_type);
    let undeclared_picture = kind == MediaKind::Other
        && source == MediaSource::Remote
        && oxidgene_core::types::may_draw_as_image(declared)
        && !preview_failed;
    if undeclared_picture {
        MediaKind::Image
    } else {
        kind
    }
}

/// What the stage shows in place of a picture: a player, or a panel saying
/// why there is nothing to draw.
fn stage_fallback(
    i18n: &I18n,
    tree_id: Uuid,
    kind: MediaKind,
    url: Option<String>,
    preview_failed: bool,
    pdf_failed: bool,
    content_media: &oxidgene_core::types::Media,
) -> Element {
    let message = if preview_failed {
        "media.preview_failed"
    } else {
        "media.not_embeddable"
    };
    match (url.clone(), kind) {
        // `url` is the address the remote gate let through, or our own.
        (Some(url), MediaKind::Video) => rsx! {
            video {
                class: "media-viewer-image",
                src: "{url}",
                controls: true,
                preload: "metadata",
            }
        },
        (Some(url), MediaKind::Audio) => rsx! {
            audio { class: "media-viewer-audio", src: "{url}", controls: true }
        },
        (Some(_), _) => refusal_panel(tree_id, kind, &i18n.t(message), content_media),
        // A PDF hands its file to the PDF viewer rather than to the stage:
        // there is no address here, only a file pdf.js could not open.
        (None, _) if pdf_failed => {
            refusal_panel(tree_id, kind, &i18n.t("media.pdf_failed"), content_media)
        }
        (None, _) => rsx! {
            div { class: "media-viewer-fallback",
                span { class: "media-glyph-large", {kind.icon()} }
                p { {i18n.t("media.no_file")} }
                // The path a record names without holding —
                // the page's, since that is the row that names
                // a file at all.
                if !content_media.file_path.is_empty() {
                    code { class: "media-viewer-path", "{content_media.file_path}" }
                }
            }
        },
    }
}

/// The panel of a file the viewer holds but cannot show: why, and the file to
/// download instead.
fn refusal_panel(
    tree_id: Uuid,
    kind: MediaKind,
    message: &str,
    content_media: &oxidgene_core::types::Media,
) -> Element {
    let content_media_id = content_media.id;
    rsx! {
        div { class: "media-viewer-fallback",
            span { class: "media-glyph-large", {kind.icon()} }
            p { "{message}" }
            if let Some(download_source) = MediaDownloadSource::for_media(tree_id, content_media) {
                DownloadMediaButton {
                    key: "fallback-{content_media_id}",
                    source: download_source,
                    file_name: download_name(&content_media.file_name, &content_media.mime_type),
                }
            }
        }
    }
}

/// The viewer's download actions: the page on screen, and every page of a
/// document of several as one archive.
#[component]
fn ViewerDownloads(
    tree_id: Uuid,
    document_id: Uuid,
    page: oxidgene_core::types::Media,
    current: usize,
    total_pages: usize,
    caption: String,
) -> Element {
    let i18n = use_i18n();
    let content_media = page;
    let content_media_id = content_media.id;
    rsx! {
        if let Some(download_source) = MediaDownloadSource::for_media(tree_id, &content_media) {
            DownloadMediaButton {
                key: "download-{content_media_id}",
                source: download_source,
                file_name: download_name(&content_media.file_name, &content_media.mime_type),
                label: if total_pages > 1 {
                    i18n.t_args("media.download_page", &[("page", &(current + 1).to_string())])
                } else {
                    i18n.t("media.download_file")
                },
            }
        }
        // Forty scans are one document to the reader and forty
        // save dialogs one at a time. The archive numbers them
        // so unzipping restores the reading order.
        if total_pages > 1 {
            DownloadMediaButton {
                source: MediaDownloadSource::Archive {
                    tree_id,
                    media_id: document_id,
                },
                file_name: format!("{}.zip", archive_stem(&caption)),
                label: i18n.t("media.download_all_pages"),
            }
        }
    }
}

/// The definitive delete of the viewer's media, offered only when its link is
/// the media's sole external reference, so the confirmation never promises a
/// deletion the backend would in fact just retain. Mirrors the gallery tile's
/// context-menu delete.
#[component]
fn MediaDeleteButton(
    tree_id: Uuid,
    media_id: Uuid,
    link_id: Uuid,
    on_deleted: EventHandler<()>,
) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let mut delete_confirming = use_signal(|| false);
    let mut checking_delete = use_signal(|| false);
    let mut deleting = use_signal(|| false);
    let mut delete_error = use_signal(|| None::<String>);
    let retained_message = i18n.t("media.delete_kept_referenced");

    // Mirrors the gallery tile's context-menu delete: only offer a
    // definitive-delete confirmation when this link is the media's sole
    // external reference, so the dialog never promises a deletion the
    // backend would in fact just retain.
    let request_delete_confirmation = {
        let api = api.clone();
        let retained_message = retained_message.clone();
        move |_| {
            let api = api.clone();
            let retained_message = retained_message.clone();
            spawn(async move {
                checking_delete.set(true);
                delete_error.set(None);
                match api
                    .can_delete_media_if_unreferenced_elsewhere(tree_id, media_id, link_id)
                    .await
                {
                    Ok(true) => delete_confirming.set(true),
                    Ok(false) => delete_error.set(Some(retained_message)),
                    Err(err) => delete_error.set(Some(err.message(&i18n))),
                }
                checking_delete.set(false);
            });
        }
    };

    let delete_media = {
        let api = api.clone();
        let retained_message = retained_message.clone();
        move |_| {
            let api = api.clone();
            let retained_message = retained_message.clone();
            spawn(async move {
                deleting.set(true);
                delete_error.set(None);
                match api
                    .delete_media_if_unreferenced_elsewhere(tree_id, media_id, link_id)
                    .await
                {
                    Ok(true) => {
                        delete_confirming.set(false);
                        on_deleted.call(());
                    }
                    Ok(false) => {
                        delete_confirming.set(false);
                        delete_error.set(Some(retained_message));
                    }
                    Err(err) => delete_error.set(Some(err.message(&i18n))),
                }
                deleting.set(false);
            });
        }
    };

    rsx! {
        button {
            class: "pf-delete-person-btn media-facts-delete",
            r#type: "button",
            disabled: deleting() || checking_delete(),
            onclick: request_delete_confirmation,
            {i18n.t("media.viewer_delete")}
        }
        if !delete_confirming()
            && let Some(err) = delete_error()
        {
            div { class: "error-msg", "{err}" }
        }
        if delete_confirming() {
            ConfirmDialog {
                title: i18n.t("media.delete_title"),
                message: i18n.t("media.delete_message"),
                confirm_label: i18n.t("media.delete"),
                error: delete_error(),
                busy: deleting(),
                on_confirm: delete_media,
                on_cancel: move |_| {
                    delete_confirming.set(false);
                    delete_error.set(None);
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_viewer_fetches_no_pdf_to_draw_it_on_the_stage() {
        let id = Uuid::from_u128(9);
        assert_eq!(
            asset_to_fetch(MediaSource::Stored, MediaKind::Image, id),
            Some(id)
        );
        assert_eq!(
            asset_to_fetch(MediaSource::Stored, MediaKind::Pdf, id),
            None
        );
        assert_eq!(
            asset_to_fetch(MediaSource::Remote, MediaKind::Image, id),
            None
        );
    }

    /// A JPEG XL may reach an engine that cannot decode it as a re-encoding
    /// of another size (`docs/architecture.md` §4.4): an identification box
    /// is placed in the picture's stored size, as a share of it, so it
    /// lands on the same spot whatever the engine was sent.
    #[test]
    fn an_identification_box_is_placed_in_the_stored_size_whatever_was_sent() {
        let vignette = Vignette {
            id: Uuid::now_v7(),
            media_id: Uuid::now_v7(),
            x: 1500,
            y: 1000,
            width: 600,
            height: 400,
            person_id: None,
            event_id: None,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
        };
        assert_eq!(
            vignette_overlay_style(&vignette, Some(6000), Some(4000)),
            "left:25%;top:25%;width:10%;height:10%"
        );
        // A JPEG XL saved under its name has the extension it is.
        assert_eq!(
            download_name("Register 1793", "image/jxl"),
            "Register 1793.jxl"
        );
    }
}
