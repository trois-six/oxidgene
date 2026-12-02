//! One tile of the grid: its picture, badges, menu and event picker.

use super::*;
use crate::api::MediaTile as _;

#[component]
pub(super) fn MediaTile(
    tree_id: Uuid,
    tile: MediaWithLink,
    show_profile: bool,
    /// Whose gallery this is, when it is a person's — the portrait is written
    /// on them, not on the link.
    person_id: Option<Uuid>,
    /// Whether this media is currently that person's portrait.
    is_portrait: bool,
    read_only: bool,
    thumbnail_source: Option<String>,
    document_previews: Vec<String>,
    /// The gallery bundle's word on whether it may be a portrait as far as
    /// its type goes; true until the bundle says otherwise.
    #[props(default = true)]
    portrayable: bool,
    /// The PDF page it draws itself when it has no other picture.
    #[props(default)]
    pdf_page: Option<GalleryPdfPage>,
    media_event_ids: Vec<Uuid>,
    profile_event_links: Vec<MediaEventLinkOption>,
    is_open: bool,
    on_edit: EventHandler<Uuid>,
    on_crop: EventHandler<MediaWithLink>,
    on_view: EventHandler<MediaWithLink>,
    /// Short lines under the caption, for a listing that says more about a
    /// file than a gallery does — what kind of record it is, how often used.
    #[props(default)]
    footnotes: Vec<String>,
) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    // Every entry of the tile's menu writes: a viewer who may change
    // nothing gets no menu (docs/authorization.md §11).
    let has_menu = use_can(Permission::Edit);
    let gate = use_remote_gate();

    let mut confirming = use_signal(|| false);
    let busy = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let mut delete_confirming = use_signal(|| false);
    let mut checking_delete = use_signal(|| false);
    let mut deleting = use_signal(|| false);
    let mut delete_error = use_signal(|| None::<String>);
    // Where the tile's menu sits, if it is open: beside its ⋮ trigger, or at the
    // pointer after a right click.
    let mut menu_at = use_signal(|| None::<(f64, f64)>);
    // The ⋮ trigger that opened the menu, which takes the focus back on close.
    let mut menu_trigger = use_signal(|| None::<Rc<MountedData>>);
    let mut event_menu = use_signal(|| None::<MediaEventMenu>);
    let mut event_menu_offset = use_signal(|| 0_usize);
    // Where the tag picker sits, if it is open.
    let mut tags_at = use_signal(|| None::<(f64, f64)>);

    let media_id = tile.media.id;
    let link_id = tile.link_id;
    let look = TileLook::of(&tile, &document_previews, portrayable, pdf_page);
    let caption = look.caption.clone();
    let linked_events: Vec<MediaEventLinkOption> = profile_event_links
        .iter()
        .filter(|event| media_event_ids.contains(&event.event_id))
        .cloned()
        .collect();

    // Called from two places — the hover button and the right-click menu —
    // so it takes no ownership of anything it cannot clone.
    let toggle_profile = use_callback({
        let api = api.clone();
        move |()| {
            let api = api.clone();
            let Some(person_id) = person_id else {
                return;
            };
            // Clearing is sending neither id, which is how "use the
            // silhouette again" is said.
            let body = SetPortraitBody {
                media_id: (!is_portrait).then_some(media_id),
                vignette_id: None,
            };
            spawn(tile_action(i18n, busy, error, async move {
                api.set_person_portrait(tree_id, person_id, body)
                    .await
                    .map(|_| ())
            }));
        }
    });

    let delete_if_unreferenced_elsewhere = {
        let api = api.clone();
        let retained_message = i18n.t("media.delete_kept_referenced");
        move |_| {
            let api = api.clone();
            let retained_message = retained_message.clone();
            spawn(async move {
                deleting.set(true);
                delete_error.set(None);
                let deleted = api
                    .delete_media_if_unreferenced_elsewhere(tree_id, media_id, link_id)
                    .await;
                match deleted {
                    Ok(deleted) => {
                        delete_confirming.set(false);
                        menu_at.set(None);
                        if !deleted {
                            error.set(Some(retained_message.clone()));
                        }
                    }
                    Err(err) => delete_error.set(Some(err.message(&i18n))),
                }
                deleting.set(false);
            });
        }
    };

    let request_delete_confirmation = {
        let api = api.clone();
        let retained_message = i18n.t("media.delete_kept_referenced");
        move |()| {
            let api = api.clone();
            let retained_message = retained_message.clone();
            spawn(async move {
                checking_delete.set(true);
                error.set(None);
                menu_at.set(None);
                let deletable = api
                    .can_delete_media_if_unreferenced_elsewhere(tree_id, media_id, link_id)
                    .await;
                match deletable {
                    Ok(true) => {
                        delete_error.set(None);
                        delete_confirming.set(true);
                    }
                    Ok(false) => error.set(Some(retained_message)),
                    Err(err) => error.set(Some(err.message(&i18n))),
                }
                checking_delete.set(false);
            });
        }
    };

    let toggle_event_link = use_callback({
        let api = api.clone();
        move |(event_id, attach): (Uuid, bool)| {
            let api = api.clone();
            spawn(tile_action(i18n, busy, error, async move {
                set_event_link(&api, tree_id, media_id, event_id, attach).await
            }));
        }
    });

    let menu = TileMenuOffer::of(
        show_profile,
        &look,
        is_portrait,
        !profile_event_links.is_empty(),
        media_event_ids.is_empty(),
    );
    let tags = tile.media.tags.clone();
    // The right click and a long press are shortcuts to the ⋮ menu of the
    // tile, which holds the thumbnail and its caption alike.
    let press = use_signal(|| 0_u32);
    // Opens nothing for a viewer who is offered no menu.
    let mut open_at = move |point: (f64, f64)| {
        event_menu.set(None);
        event_menu_offset.set(0);
        menu_trigger.set(None);
        menu_at.set(has_menu.then_some(point));
    };

    rsx! {
        div { class: if is_open { "media-tile is-open" } else { "media-tile" },
            oncontextmenu: move |e: Event<MouseData>| {
                e.prevent_default();
                let point = e.client_coordinates();
                open_at((point.x, point.y));
            },
            onpointerdown: move |e: Event<PointerData>| {
                if e.pointer_type() == "touch" {
                    let point = e.client_coordinates();
                    long_press_start(press, (point.x, point.y), open_at);
                }
            },
            onpointerup: move |_| long_press_end(press),
            onpointercancel: move |_| long_press_end(press),
            div {
                class: "media-thumb",
                role: "button",
                tabindex: "0",
                title: i18n.t("media.view"),
                onclick: {
                    let tile = tile.clone();
                    move |_| on_view.call(tile.clone())
                },
                onkeydown: {
                    let tile = tile.clone();
                    move |evt: Event<KeyboardData>| {
                        crate::utils::on_activation_key(&evt, || on_view.call(tile.clone()));
                    }
                },
                // The portrait is set from here even on a profile page, where
                // the gallery is otherwise read-only: choosing which
                // photograph represents somebody is the one edit a reader
                // makes while *looking* at their photographs, and sending
                // them to the edit modal to do it means leaving the page that
                // prompted it. Every other action stays behind the modal.
                {tile_picture(
                    &look,
                    &document_previews,
                    thumbnail_source.clone(),
                    tile.media.thumbnail_key.is_some(),
                    look.pdf_preview.clone().map(|file| (tree_id, file)),
                    gate,
                )}
                {tile_badges(&i18n, look.draws_remote, is_portrait, tile.media.page_count)}
                // The ⋮ lies on the picture, at its bottom right (ui-common.md
                // §4.8); its own click and press never reach the picture.
                IfCan { permission: Permission::Edit,
                    MenuButton {
                        name: caption.clone(),
                        expanded: menu_at().is_some(),
                        on_request: move |trigger: Rc<MountedData>| {
                            event_menu.set(None);
                            event_menu_offset.set(0);
                            menu_trigger.set(Some(trigger.clone()));
                            spawn(async move {
                                if let Some(point) = trigger_point(&trigger).await {
                                    menu_at.set(Some(point));
                                }
                            });
                        },
                    }
                }
            }
            div { class: "media-caption-row",
                div { class: "media-caption", title: "{caption}", "{caption}" }
                TagBadges { tree_id: tree_id.to_string(), tags: tags.clone() }
            }
            TileCaption {
                footnotes,
                linked_events: linked_events.clone(),
                error: error(),
            }

            if let Some((x, y)) = menu_at() {
                ContextMenuSurface {
                    x,
                    y,
                    menu_class: if event_menu().is_some() { "context-menu-events".to_string() } else { String::new() },
                    on_close: move |_| {
                        menu_at.set(None);
                        focus_trigger(menu_trigger.write().take());
                    },
                    if event_menu().is_some() {
                        TileEventPicker {
                            events: unlinked_events(&profile_event_links, &linked_events),
                            offset: event_menu_offset,
                            busy: busy(),
                            on_back: move |_| {
                                event_menu.set(None);
                                event_menu_offset.set(0);
                            },
                            on_pick: move |event_id| {
                                toggle_event_link.call((event_id, true));
                                event_menu.set(None);
                                menu_at.set(None);
                            },
                        }
                    } else {
                        TileMenu {
                            // Offered for anything that draws a picture, and
                            // for whatever is already the portrait so a bad
                            // choice can be taken back. A PDF cannot represent
                            // somebody: the card would draw the silhouette
                            // anyway.
                            profile: menu.profile,
                            is_portrait,
                            croppable: tile.is_croppable(),
                            editable: !read_only,
                            on_crop: {
                                let tile = tile.clone();
                                move |()| {
                                    menu_at.set(None);
                                    on_crop.call(tile.clone());
                                }
                            },
                            on_edit: move |()| {
                                menu_at.set(None);
                                on_edit.call(media_id);
                            },
                            on_detach: move |()| {
                                menu_at.set(None);
                                confirming.set(true);
                            },
                            can_link_event: menu.link_event,
                            linked_event: media_event_ids.first().copied(),
                            can_delete: read_only,
                            busy: busy(),
                            checking_delete: checking_delete(),
                            on_profile: move |_| {
                                menu_at.set(None);
                                toggle_profile.call(());
                            },
                            on_link_event: move |_| {
                                event_menu_offset.set(0);
                                event_menu.set(Some(MediaEventMenu::Link));
                            },
                            on_unlink_event: move |event_id| {
                                toggle_event_link.call((event_id, false));
                                menu_at.set(None);
                            },
                            on_tags: move |_| {
                                tags_at.set(menu_at());
                                menu_at.set(None);
                            },
                            on_delete: request_delete_confirmation,
                        }
                    }
                }
            }
            if let Some((x, y)) = tags_at() {
                TagPicker {
                    tree_id,
                    kind: RecordKind::Media,
                    record_id: media_id,
                    tags: tags.clone(),
                    x,
                    y,
                    on_close: move |_| tags_at.set(None),
                }
            }
            if confirming() {
                ConfirmDialog {
                    title: i18n.t("media.detach"),
                    message: i18n.t("media.detach_confirm"),
                    confirm_label: i18n.t("media.detach"),
                    confirm_class: "btn btn-danger",
                    error: error(),
                    busy: busy(),
                    on_confirm: {
                        let api = api.clone();
                        move |()| {
                            let api = api.clone();
                            let mut confirming = confirming;
                            spawn(tile_action(i18n, busy, error, async move {
                                api.delete_media_link(tree_id, link_id).await?;
                                confirming.set(false);
                                Ok(())
                            }));
                        }
                    },
                    on_cancel: move |()| {
                        confirming.set(false);
                        error.set(None);
                    },
                }
            }
            if delete_confirming() {
                ConfirmDialog {
                    title: i18n.t("media.delete_title"),
                    message: i18n.t("media.delete_message"),
                    confirm_label: i18n.t("media.delete"),
                    error: delete_error(),
                    busy: deleting(),
                    on_confirm: delete_if_unreferenced_elsewhere,
                    on_cancel: move |_| {
                        delete_confirming.set(false);
                        delete_error.set(None);
                    },
                }
            }
        }
    }
}

/// Which of a tile's portrait and event actions it offers.
#[derive(Clone, Copy)]
struct TileMenuOffer {
    /// The portrait in the menu: offered for anything that draws a picture,
    /// and for whatever is already the portrait so a bad choice can be taken
    /// back. A PDF cannot represent somebody: the card would draw the
    /// silhouette anyway.
    pub(super) profile: bool,
    /// Linking an event, when there are events and none is linked yet.
    link_event: bool,
}

impl TileMenuOffer {
    pub(super) fn of(
        show_profile: bool,
        look: &TileLook,
        is_portrait: bool,
        has_events: bool,
        unlinked: bool,
    ) -> Self {
        Self {
            profile: show_profile && (look.may_portray || is_portrait),
            link_event: has_events && unlinked,
        }
    }
}

/// What is written under a tile: its caption, its tags, the listing's notes,
/// its linked events, and the last error.
#[component]
fn TileCaption(
    footnotes: Vec<String>,
    linked_events: Vec<MediaEventLinkOption>,
    error: Option<String>,
) -> Element {
    rsx! {
        for (index, line) in footnotes.iter().enumerate() {
            div { key: "note-{index}", class: "media-footnote", title: "{line}", "{line}" }
        }
        for event in linked_events.iter() {
            div { key: "{event.event_id}", class: "media-event-link",
                if let Some(date) = &event.date {
                    div { class: "media-event-date", "{date}" }
                }
                div { class: "media-event-type", "{event.label}" }
            }
        }
        if let Some(err) = error {
            div { class: "error-msg", "{err}" }
        }
    }
}

/// Runs a tile's `action` with the tile marked busy, its error shown when
/// it fails.
async fn tile_action(
    i18n: I18n,
    mut busy: Signal<bool>,
    mut error: Signal<Option<String>>,
    action: impl Future<Output = Result<(), ApiError>>,
) {
    busy.set(true);
    if let Err(e) = action.await {
        error.set(Some(e.message(&i18n)));
    }
    busy.set(false);
}

/// What a tile draws and says of its file.
struct TileLook {
    pub(super) source: MediaSource,
    pub(super) kind: MediaKind,
    kind_label: String,
    pub(super) caption: String,
    /// A remote page's own address, when the browser can draw it.
    remote_preview: Option<String>,
    /// Whether it may be offered as somebody's portrait: it draws a picture
    /// that is not only a PDF's. A tile drawing the scan of a PDF draws a
    /// picture all the same, and is still never a portrait.
    may_portray: bool,
    /// Whether what it shows is somebody else's file.
    draws_remote: bool,
    /// The PDF page whose first page it draws with pdf.js, when it has no
    /// other picture: a display convenience, never a portrait either.
    pdf_preview: Option<PdfFile>,
}

/// The address a remote medium is drawn from, when its type says it is a
/// picture: the thumbnail's address when it has one, else its own.
pub(super) fn remote_picture_address(media: &oxidgene_core::types::Media) -> Option<String> {
    (crate::api::media_source(media) == MediaSource::Remote
        && oxidgene_core::types::may_draw_as_image(&media.mime_type))
    .then(|| media.remote_tile_address().map(str::to_string))
    .flatten()
}

/// Whether the gallery and the viewer draw this medium as a picture: a stored
/// one the server thumbnailed, or a remote one with an address to draw from.
/// Anything else is drawn as its file icon, so wherever a picture of it would
/// go, a portrait or a silhouette stands in instead.
pub(super) fn drawn_as_picture(media: &oxidgene_core::types::Media) -> bool {
    (crate::api::media_source(media) == MediaSource::Stored && media.thumbnail_key.is_some())
        || remote_picture_address(media).is_some()
}

impl TileLook {
    /// A document holds no bytes of its own, so what the tile draws — and
    /// what it may therefore say about where the file lives — is decided by
    /// its pages, which is what the `previews` are. Whether it may be a
    /// portrait is the gallery bundle's `portrayable`, which says whether its
    /// pages are all PDFs, and the medium's own type when it is a page.
    pub(super) fn of(
        tile: &MediaWithLink,
        previews: &[String],
        portrayable: bool,
        pdf_page: Option<GalleryPdfPage>,
    ) -> Self {
        let source = tile.source();
        let kind = tile.kind();
        // Its server's thumbnail when it serves one: a tile of a few
        // kilobytes rather than the full picture.
        let remote_preview = remote_picture_address(&tile.media);
        let draws_a_picture =
            !previews.is_empty() || remote_preview.is_some() || kind == MediaKind::Image;
        let portrayable = portrayable && !oxidgene_core::types::is_pdf_mime(&tile.media.mime_type);
        let draws_remote = source == MediaSource::Remote
            || previews
                .iter()
                .any(|preview| oxidgene_core::types::is_remote_url(preview));
        Self {
            source,
            kind,
            kind_label: tile.kind_label(),
            caption: tile.caption().to_string(),
            remote_preview,
            may_portray: draws_a_picture && portrayable,
            draws_remote,
            pdf_preview: previews
                .is_empty()
                .then(|| pdf_preview_page(&tile.media, pdf_page))
                .flatten(),
        }
    }
}

/// The tile's picture: its pages, its thumbnail, its remote address, page 1
/// of a PDF drawn here (`pdf_preview` names its tree and medium), or an icon
/// saying what the file is — rather than the broken image an `<img>` onto a
/// 404 would draw. A PDF shows the icon until its page is drawn, and keeps it
/// when it cannot be.
fn tile_picture(
    look: &TileLook,
    previews: &[String],
    thumbnail_source: Option<String>,
    has_thumbnail: bool,
    pdf_preview: Option<(Uuid, PdfFile)>,
    gate: RemoteGate,
) -> Element {
    // One placeholder for the tile, not one per page of its mosaic.
    if let Some(blocked) = gate.blocked(previews.iter().map(String::as_str)) {
        return rsx! { RemotePlaceholder { blocked, size: PlaceholderSize::Tile } };
    }
    if !previews.is_empty() {
        return rsx! { DocumentMosaic { sources: previews.to_vec() } };
    }
    if look.source == MediaSource::Stored && has_thumbnail {
        return rsx! { BundledThumbnail { source: thumbnail_source, alt: look.caption.clone() } };
    }
    if let Some(preview) = &look.remote_preview {
        return rsx! {
            GatedImage {
                src: preview.clone(),
                alt: look.caption.clone(),
                placeholder: PlaceholderSize::Tile,
            }
        };
    }
    let icon = rsx! {
        div { class: "media-thumb-icon",
            span { class: "media-glyph", {look.kind.icon()} }
            span { class: "media-kind", "{look.kind_label}" }
        }
    };
    match pdf_preview {
        Some((tree_id, file)) => rsx! {
            PdfPreview { tree_id, file, alt: look.caption.clone(), fallback: icon }
        },
        None => icon,
    }
}

/// The marks over a tile: a remote file, the portrait, the page count.
fn tile_badges(i18n: &I18n, remote: bool, portrait: bool, pages: i32) -> Element {
    rsx! {
        if remote {
            span { class: "media-remote", title: i18n.t("media.source_remote"), "\u{1F517}" }
        }
        if portrait {
            span { class: "media-star", title: i18n.t("media.profile_image"), "\u{2605}" }
        }
        if pages > 1 {
            span { class: "media-pages",
                {i18n.t_args("media.page_count", &[("count", &pages.to_string())])}
            }
        }
    }
}

/// The events a medium can still be linked to, dated ones first in their
/// natural chronology; incomplete facts remain available but cannot jump
/// ahead of a known date.
fn unlinked_events(
    options: &[MediaEventLinkOption],
    linked: &[MediaEventLinkOption],
) -> Vec<MediaEventLinkOption> {
    let mut events: Vec<MediaEventLinkOption> = options
        .iter()
        .filter(|event| !linked.iter().any(|l| l.event_id == event.event_id))
        .cloned()
        .collect();
    events.sort_by_key(|event| (event.date_sort.is_none(), event.date_sort));
    events
}

/// The editing buttons over a tile: portrait, crop, edit and detach, with the
/// detach asked again before it happens.
/// How many events the picker lists at once.
const EVENT_PICKER_ROWS: usize = 5;

/// The events a medium can be linked to, a few at a time, with a way back to
/// the menu.
#[component]
fn TileEventPicker(
    events: Vec<MediaEventLinkOption>,
    offset: Signal<usize>,
    busy: bool,
    on_back: EventHandler<()>,
    on_pick: EventHandler<Uuid>,
) -> Element {
    let i18n = use_i18n();
    let max_offset = events.len().saturating_sub(EVENT_PICKER_ROWS);
    let current = offset().min(max_offset);
    let visible = events
        .iter()
        .skip(current)
        .take(EVENT_PICKER_ROWS)
        .map(|event| {
            let label = match &event.date {
                Some(date) if !date.is_empty() => format!("{date} - {}", event.label),
                _ => event.label.clone(),
            };
            (event.event_id, label)
        })
        .collect::<Vec<_>>();
    rsx! {
        button {
            role: "menuitem",
            class: "context-menu-item context-menu-back",
            r#type: "button",
            onclick: move |_| on_back.call(()),
            "\u{2190} {i18n.t(\"common.back\")}"
        }
        hr { class: "context-menu-divider" }
        div { class: "context-menu-event-picker",
            if current > 0 {
                button {
                    class: "context-menu-event-scroll",
                    r#type: "button",
                    title: i18n.t("media.previous_events"),
                    aria_label: i18n.t("media.previous_events"),
                    onclick: move |_| offset.set(current - 1),
                    "\u{25B2}"
                }
            }
            div { class: "context-menu-event-list",
                for (event_id, label) in visible {
                    button {
                        key: "{event_id}",
                        role: "menuitem",
                        class: "context-menu-item context-menu-event-item",
                        r#type: "button",
                        disabled: busy,
                        title: "{label}",
                        onclick: move |_| on_pick.call(event_id),
                        "{label}"
                    }
                }
            }
            if current < max_offset {
                button {
                    class: "context-menu-event-scroll",
                    r#type: "button",
                    title: i18n.t("media.next_events"),
                    aria_label: i18n.t("media.next_events"),
                    onclick: move |_| offset.set(current + 1),
                    "\u{25BC}"
                }
            }
        }
    }
}

/// A tile's right-click menu: the portrait, the event link, and — in a
/// reader's gallery — deleting a medium nothing else references.
#[component]
fn TileMenu(
    profile: bool,
    is_portrait: bool,
    /// Whether the tile's picture can be cropped, and whether its record may
    /// be edited or detached: the actions a read-only gallery hides.
    croppable: bool,
    editable: bool,
    can_link_event: bool,
    linked_event: Option<Uuid>,
    can_delete: bool,
    busy: bool,
    checking_delete: bool,
    on_profile: EventHandler<()>,
    on_crop: EventHandler<()>,
    on_edit: EventHandler<()>,
    on_link_event: EventHandler<()>,
    on_unlink_event: EventHandler<Uuid>,
    on_tags: EventHandler<()>,
    on_detach: EventHandler<()>,
    on_delete: EventHandler<()>,
) -> Element {
    let i18n = use_i18n();
    // The hook first, on every render: `&&` would skip it when the prop is
    // false, and a hook's place in the order must not depend on a value.
    let may_delete = use_can(Permission::Delete);
    let can_delete = can_delete && may_delete;
    let profile_label = if is_portrait {
        "media.clear_profile_image"
    } else {
        "media.set_profile_image"
    };
    rsx! {
        if profile {
            button {
                role: "menuitem",
                class: "context-menu-item",
                r#type: "button",
                disabled: busy,
                onclick: move |_| on_profile.call(()),
                {i18n.t(profile_label)}
            }
        }
        if editable && croppable {
            button {
                role: "menuitem",
                class: "context-menu-item",
                r#type: "button",
                onclick: move |_| on_crop.call(()),
                {i18n.t("media.crop")}
            }
        }
        if editable {
            button {
                role: "menuitem",
                class: "context-menu-item",
                r#type: "button",
                onclick: move |_| on_edit.call(()),
                {i18n.t("common.edit")}
            }
        }
        if can_link_event {
            button {
                role: "menuitem",
                class: "context-menu-item",
                r#type: "button",
                onclick: move |_| on_link_event.call(()),
                {i18n.t("media.link_event")}
            }
        }
        if let Some(event_id) = linked_event {
            button {
                role: "menuitem",
                class: "context-menu-item context-menu-danger",
                r#type: "button",
                onclick: move |_| on_unlink_event.call(event_id),
                {i18n.t("media.unlink_event")}
            }
        }
        button {
            role: "menuitem",
            class: "context-menu-item",
            r#type: "button",
            onclick: move |_| on_tags.call(()),
            {i18n.t("tag.picker.open")}
        }
        if editable {
            button {
                role: "menuitem",
                class: "context-menu-item context-menu-danger",
                r#type: "button",
                onclick: move |_| on_detach.call(()),
                {i18n.t("media.detach")}
            }
        }
        if can_delete {
            button {
                role: "menuitem",
                class: "context-menu-item context-menu-danger",
                r#type: "button",
                disabled: checking_delete,
                onclick: move |_| on_delete.call(()),
                {i18n.t("media.delete")}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A gallery tile of `mime_type`, a document when `document`.
    fn tile_of(mime_type: &str, document: bool, thumbnail: bool) -> MediaWithLink {
        let media: oxidgene_core::types::Media = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(2),
            "tree_id": Uuid::from_u128(1),
            "parent_media_id": (!document).then_some(Uuid::from_u128(3)),
            "file_name": "sample",
            "file_path": "sample",
            "mime_type": mime_type,
            "storage_key": (!document).then_some("sample-key"),
            "sha256": (!document).then_some("0123456789abcdef".repeat(4)),
            "thumbnail_key": thumbnail.then_some("sample-thumbnail"),
            "page_count": 1,
            "file_size": 42,
            "created_at": "2000-01-01T00:00:00Z",
            "updated_at": "2000-01-01T00:00:00Z"
        }))
        .unwrap();
        MediaWithLink {
            link_id: Uuid::from_u128(4),
            sort_order: 0,
            media,
        }
    }

    #[test]
    fn a_tile_drawing_only_pdf_scans_is_never_a_portrait() {
        let document = tile_of(oxidgene_core::types::DOCUMENT_MIME, true, false);
        let scans = ["scan.jpg".to_string()];
        // A document of photographs, or of a photograph beside a PDF.
        assert!(TileLook::of(&document, &scans, true, None).may_portray);
        // A document whose pictures are all its PDFs' scans draws them, and
        // is not offered.
        let pdf_only = TileLook::of(&document, &scans, false, None);
        assert!(!pdf_only.may_portray);
        assert_eq!(pdf_only.pdf_preview, None);
        // Nothing drawn, nothing to offer.
        assert!(!TileLook::of(&document, &[], true, None).may_portray);
        // A page tile follows its own type, whatever its thumbnail.
        let photo = tile_of("image/jpeg", false, true);
        assert!(TileLook::of(&photo, &[], true, None).may_portray);
        let pdf = tile_of("application/pdf", false, true);
        assert!(!TileLook::of(&pdf, &[], true, None).may_portray);
    }

    #[test]
    fn a_pdf_of_text_draws_its_first_page_without_becoming_a_portrait() {
        let document = tile_of(oxidgene_core::types::DOCUMENT_MIME, true, false);
        let page = GalleryPdfPage {
            media_id: Uuid::from_u128(5),
            file_size: 42,
            version: "1".into(),
        };
        let look = TileLook::of(&document, &[], false, Some(page.clone()));
        assert_eq!(
            look.pdf_preview.map(|file| file.media_id),
            Some(page.media_id)
        );
        assert!(!look.may_portray);
        // A preview from the server wins over drawing one here.
        let scans = ["scan.jpg".to_string()];
        assert_eq!(
            TileLook::of(&document, &scans, false, Some(page)).pdf_preview,
            None
        );
        let text = tile_of("application/pdf", false, false);
        assert_eq!(
            TileLook::of(&text, &[], true, None)
                .pdf_preview
                .map(|file| file.media_id),
            Some(text.media.id)
        );
    }
}
