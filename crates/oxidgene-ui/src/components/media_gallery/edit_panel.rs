//! The inline panel under the grid that edits one media.

use super::*;
use oxidgene_contract::note::{NewNote, NotePatch};

async fn save_media_note(
    api: &ApiClient,
    tree_id: Uuid,
    media_id: Uuid,
    note_id: Option<Uuid>,
    text: String,
) -> Result<Option<Uuid>, ApiError> {
    match (note_id, text.is_empty()) {
        (None, true) => Ok(None),
        (None, false) => api
            .create_note(
                tree_id,
                &NewNote {
                    text,
                    person_id: None,
                    event_id: None,
                    family_id: None,
                    source_id: None,
                    media_id: Some(media_id.into()),
                    repository_id: None,
                    confidential: false,
                },
            )
            .await
            .map(|note| Some(note.id)),
        (Some(id), true) => {
            api.delete_note(tree_id, id).await?;
            Ok(None)
        }
        (Some(id), false) => api
            .update_note(
                tree_id,
                id,
                &NotePatch {
                    text: Some(text),
                    ..NotePatch::default()
                },
            )
            .await
            .map(|_| Some(id)),
    }
}

/// The address a page is repointed at: the one `typed`, unless it is the
/// one the page `had`, and then none.
pub(super) fn repointed(typed: &str, had: &str) -> String {
    if typed == had {
        String::new()
    } else {
        typed.to_string()
    }
}

#[component]
pub(super) fn MediaEditPanel(
    tree_id: Uuid,
    tile: MediaWithLink,
    events: Vec<(Uuid, String)>,
    /// The page on screen, when the panel is opened from the viewer.
    ///
    /// The document row carries the description; the page carries the file —
    /// its bytes, or the URL somebody else serves. Editing the address of a
    /// remote medium therefore writes the page, not the document, which holds
    /// no address to correct.
    #[props(default)]
    page: Option<oxidgene_core::types::Media>,
    #[props(default)] page_number: Option<usize>,
    /// Rendered inside the viewer's own frame, which already names the file
    /// and offers a way out — so the panel's head would be a second title and
    /// a second close button for the same thing.
    #[props(default)]
    embedded: bool,
    on_close: EventHandler<()>,
) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let gate = use_remote_gate();

    let media_id = tile.media.id;
    // The row whose file this panel describes: the page on screen, or the
    // media itself when there is no document underneath it.
    let file_media = page.clone().unwrap_or_else(|| tile.media.clone());
    let page_note_media_id = page.as_ref().map(|page| page.id);
    let file_media_id = file_media.id;
    let source = crate::api::media_source(&file_media);
    let stored_url = file_media.file_path.clone();
    let mut title = use_signal(|| tile.media.title.clone().unwrap_or_default());
    let mut description = use_signal(|| tile.media.description.clone().unwrap_or_default());
    let mut url = use_signal(|| stored_url.clone());
    let place_id = use_signal(|| {
        tile.media
            .place_id
            .map(|id| id.to_string())
            .unwrap_or_default()
    });
    let date_parts = use_signal(|| {
        DateParts::from_fields(
            tile.media.calendar,
            tile.media.date_qualifier,
            tile.media.date_value.as_deref(),
            tile.media.date_value2.as_deref(),
        )
    });
    let privacy = use_signal(|| tile.media.privacy);
    let source_media_type = use_signal(|| tile.media.source_media_type);
    let document_category = use_signal(|| tile.media.document_category);
    let mut note_text = use_signal(String::new);
    let note_id = use_signal(|| None::<Uuid>);
    let mut loaded_note = use_signal(|| false);
    let mut page_note_text = use_signal(String::new);
    let page_note_id = use_signal(|| None::<Uuid>);
    let mut loaded_page_note = use_signal(|| false);
    let mut saving = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let writes = use_write_generations();

    // The name of the place the medium is filed under, the only place the
    // panel shows without being asked; suggestions come from the server.
    let filed_under: Vec<Uuid> = tile.media.place_id.into_iter().collect();
    let places = use_ui_resource("media_places", {
        let api = api.clone();
        move || {
            let api = api.clone();
            let ids = filed_under.clone();
            async move { api.places_by_ids(tree_id, &ids).await }
        }
    });

    // A note *about the document* — "the left-hand column is water-damaged" —
    // which is not the same thing as the caption under its tile.
    let notes = use_ui_resource("media_notes", {
        let api = api.clone();
        move || {
            let api = api.clone();
            async move {
                api.list_notes(tree_id, None, None, None, None, Some(media_id))
                    .await
            }
        }
    });
    let page_notes = use_ui_resource("media_page_notes", {
        let api = api.clone();
        move || {
            let api = api.clone();
            async move {
                let Some(page_id) = page_note_media_id else {
                    return Ok(None);
                };
                api.list_notes(tree_id, None, None, None, None, Some(page_id))
                    .await
                    .map(Some)
            }
        }
    });

    // Which events this file documents. The other direction from the event's
    // own evidence section: the same link row, read from the media end.
    let links = use_ui_resource("media_links", {
        let api = api.clone();
        move || {
            let api = api.clone();
            let _written = writes.tree(tree_id);
            async move { api.list_media_links_of(tree_id, media_id).await }
        }
    });

    // Seed the note field once, and only once: re-seeding on every render
    // would overwrite what the user is typing.
    if let (false, Some(Ok(list))) = (loaded_note(), &*notes.read_unchecked()) {
        seed_note(list, note_text, note_id);
        loaded_note.set(true);
    }
    if let (false, Some(Ok(Some(list)))) = (loaded_page_note(), &*page_notes.read_unchecked()) {
        seed_note(list, page_note_text, page_note_id);
        loaded_page_note.set(true);
    }

    let place_options: Vec<(String, String)> = match &*places.read_unchecked() {
        Some(Ok(places)) => places
            .iter()
            .map(|p| (p.id.to_string(), p.name.clone()))
            .collect(),
        _ => Vec::new(),
    };

    let attached_events: Vec<Uuid> = match &*links.read_unchecked() {
        Some(Ok(list)) => list.iter().filter_map(|l| l.event_id).collect(),
        _ => Vec::new(),
    };

    let save = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let title_value = title().trim().to_string();
            let description_value = description().trim().to_string();
            let url_value = url().trim().to_string();
            let place_text = place_id();
            let note_value = note_text().trim().to_string();
            let page_note_value = page_note_text().trim().to_string();
            let privacy_value = privacy();
            let medium_value = source_media_type();
            let category_value = document_category();
            let existing_note = note_id();
            let existing_page_note = page_note_id();
            let resolved = date_parts().resolved();
            let previous_url = stored_url.clone();
            let given_url = repointed(&url_value, &previous_url);
            let target = EditTarget {
                media_id,
                file_media_id,
                page_note_media_id,
                source,
                previous_url,
            };
            let edit = MediaEditValues {
                title: title_value,
                description: description_value,
                url: url_value,
                place: place_text,
                note: note_value,
                page_note: page_note_value,
                note_id: existing_note,
                page_note_id: existing_page_note,
                privacy: privacy_value,
                medium: medium_value,
                category: category_value,
                date: resolved,
            };
            spawn(async move {
                saving.set(true);
                error.set(None);
                let saved = save_media_edit(
                    &api,
                    tree_id,
                    i18n.0.reference_code(),
                    target,
                    edit,
                    (note_id, page_note_id),
                )
                .await;
                match saved {
                    Ok(()) => {
                        // An address the reader gave themselves: its host
                        // is trusted from now on, as the server recorded.
                        gate.added(&given_url);
                        on_close.call(());
                    }
                    Err(e) => error.set(Some(e.message(&i18n))),
                }
                saving.set(false);
            });
        }
    };

    // Copy-able so each checkbox row can take its own handle; `ApiClient` is
    // behind an `Rc`, and the closure only reads signals.
    let toggle_event = use_callback({
        let api = api.clone();
        move |(event_id, attach): (Uuid, bool)| {
            let api = api.clone();
            spawn(async move {
                let result = set_event_link(&api, tree_id, media_id, event_id, attach).await;
                if let Err(e) = result {
                    error.set(Some(e.message(&i18n)));
                }
            });
        }
    });

    // Only a page names a file, and only a file has an address to correct.
    let editable_url = source != MediaSource::Stored && !file_media.is_document();

    rsx! {
        div { class: if embedded { "media-panel is-embedded" } else { "media-panel" },
            if !embedded {
                div { class: "media-panel-head",
                    span { class: "media-panel-title", "{tile.media.file_name}" }
                    button {
                        class: "cropper-close",
                        r#type: "button",
                        aria_label: i18n.t("common.close"),
                        onclick: move |_| on_close.call(()),
                        "\u{00D7}"
                    }
                }
            }

            MediaFileMeta { file_media: file_media.clone(), page_count: tile.media.page_count }

            // Only a media we do not store owns its path. For a stored one the
            // path is the GEDCOM value an export writes back, and repointing it
            // would make the export describe a file we are not serving.
            if editable_url {
                div { class: "form-group",
                    label { {i18n.t("media.url")} }
                    TextInput {
                        r#type: "text",
                        value: "{url}",
                        placeholder: "https://\u{2026}",
                        on_input: move |text: String| url.set(text),
                    }
                    p { class: "pf-ns-hint", {i18n.t("media.url_hint")} }
                }
            }

            div { class: "form-group",
                label { {i18n.t("media.title")} }
                TextInput {
                    r#type: "text",
                    value: "{title}",
                    on_input: move |text: String| title.set(text),
                }
            }
            div { class: "form-group",
                label { {i18n.t("media.description")} }
                TextArea {
                    rows: 3,
                    value: "{description}",
                    on_input: move |text: String| description.set(text),
                }
            }
            // Two fields for what looks like one question, because it is two.
            //
            // The category is what a user can actually answer about a scan —
            // "this is a census return" — and is the one they will reach for.
            // The medium is GEDCOM's own vocabulary, which has no word for a
            // census return and calls it a manuscript; it is what an export
            // writes, and other genealogy software reads. Leaving the medium
            // alone lets the category decide it, which is why the placeholder
            // says so rather than reading as an empty required field.
            MediaClassification { document_category, source_media_type, privacy }

            // The same date widget every fact uses, so a photograph taken
            // "around 1890" is written the way a birth around 1890 is.
            div { class: "form-group",
                label { {i18n.t("media.date")} }
                DateInput { parts: date_parts, i18n, on_change: move |()| {} }
            }

            // The shared picker, not a hand-rolled select: it sets `selected`
            // on each option rather than `value` on the element, which is what
            // makes a stored place actually show as chosen when the list is
            // built by a loop.
            {render_place_input(&i18n, tree_id, place_id, &place_options, || {})}

            div { class: "form-group",
                label { {i18n.t("media.note")} }
                TextArea {
                    rows: 3,
                    value: "{note_text}",
                    placeholder: i18n.t("media.note_placeholder"),
                    on_input: move |text: String| note_text.set(text),
                }
            }
            if page_note_media_id.is_some() {
                div { class: "form-group",
                    label {
                        {i18n.t_args(
                            "media.page_transcript",
                            &[("page", &page_number.unwrap_or(1).to_string())],
                        )}
                    }
                    TextArea {
                        rows: 6,
                        value: "{page_note_text}",
                        placeholder: i18n.t("media.page_transcript_placeholder"),
                        on_input: move |text: String| page_note_text.set(text),
                    }
                }
            }

            // No source field, and that is deliberate: a media *is* a source
            // document. Asking which source backs a scan of a parish register
            // asks it to cite itself.

            if !events.is_empty() {
                MediaEventsChecklist {
                    events: events.clone(),
                    attached: attached_events.clone(),
                    on_toggle: toggle_event,
                }
            }

            if let Some(err) = error() {
                div { class: "error-msg", "{err}" }
            }
            div { class: "media-panel-actions",
                button {
                    class: "btn btn-outline",
                    r#type: "button",
                    disabled: saving(),
                    onclick: move |_| on_close.call(()),
                    {i18n.t("common.cancel")}
                }
                button {
                    class: "pf-confirm-btn",
                    r#type: "button",
                    disabled: saving(),
                    onclick: save,
                    if saving() { {i18n.t("common.saving")} } else { {i18n.t("common.save")} }
                }
            }
        }
    }
}

/// The first note of a list into the note field and its id.
fn seed_note(
    notes: &[oxidgene_core::types::Note],
    mut text: Signal<String>,
    mut id: Signal<Option<Uuid>>,
) {
    if let Some(first) = notes.first() {
        text.set(first.text.clone());
        id.set(Some(first.id));
    }
}

/// Which rows an edit writes: the medium, the page holding its file, and the
/// page whose transcript is edited too.
struct EditTarget {
    pub(super) media_id: Uuid,
    file_media_id: Uuid,
    page_note_media_id: Option<Uuid>,
    pub(super) source: MediaSource,
    previous_url: String,
}

/// The edit panel's fields, as typed.
struct MediaEditValues {
    pub(super) title: String,
    pub(super) description: String,
    pub(super) url: String,
    pub(super) place: String,
    pub(super) note: String,
    pub(super) page_note: String,
    note_id: Option<Uuid>,
    page_note_id: Option<Uuid>,
    pub(super) privacy: Privacy,
    pub(super) medium: SourceMediaType,
    pub(super) category: Option<DocumentCategory>,
    pub(super) date: DateParts,
}

/// Saves an edit: the medium, its file's address when it changed, its note
/// and its page's transcript, each note's id kept in `note_ids` once it is
/// saved. The notes are saved even when the medium could not be, so a note
/// just created is not created again by the next attempt.
async fn save_media_edit(
    api: &ApiClient,
    tree_id: Uuid,
    lang: &str,
    target: EditTarget,
    edit: MediaEditValues,
    (mut note_id, mut page_note_id): (Signal<Option<Uuid>>, Signal<Option<Uuid>>),
) -> Result<(), ApiError> {
    let place = resolve_place(api, tree_id, &edit.place, lang).await?;
    let medium = save_media_row(api, tree_id, &target, &edit, place).await;
    let note = save_media_note(api, tree_id, target.media_id, edit.note_id, edit.note)
        .await
        .map(|saved| note_id.set(saved));
    let page_note = match target.page_note_media_id {
        Some(page_id) => save_media_note(api, tree_id, page_id, edit.page_note_id, edit.page_note)
            .await
            .map(|saved| page_note_id.set(saved)),
        None => Ok(()),
    };
    medium.and(note).and(page_note)
}

/// Writes the medium's own fields, and its file's address on the page that
/// holds it when that changed.
async fn save_media_row(
    api: &ApiClient,
    tree_id: Uuid,
    target: &EditTarget,
    edit: &MediaEditValues,
    place: Option<Uuid>,
) -> Result<(), ApiError> {
    // Only a media whose bytes we do not hold owns its path, and only the
    // row that names a file has one at all. Sent when it actually changed,
    // so re-saving a description does not repoint anything.
    let repoint = (target.source != MediaSource::Stored
        && !edit.url.is_empty()
        && edit.url != target.previous_url)
        .then(|| edit.url.clone());
    let own_file = target.file_media_id == target.media_id;
    // An emptied field clears the column rather than storing "", so "no
    // title" is one state in the database, not two.
    let text = |value: &str| Patch::write(Some(value.to_string()).filter(|v| !v.is_empty()));
    let body = MediaUpdate {
        title: text(&edit.title),
        description: text(&edit.description),
        date_value: Patch::write(edit.date.date_value()),
        date_value2: Patch::write(edit.date.date_value2()),
        date_qualifier: Some(edit.date.qualifier),
        calendar: Some(edit.date.calendar),
        place_id: Patch::write(place.map(Id::from)),
        file_path: repoint.clone().filter(|_| own_file),
        mime_type: None,
        // Measured by whoever draws the picture, never typed here.
        width: None,
        height: None,
        privacy: Some(edit.privacy),
        source_media_type: Some(edit.medium),
        document_category: Patch::write(edit.category),
        thumbnail_url: Patch::Keep,
    };
    api.update_media(tree_id, target.media_id, &body).await?;
    // The URL lives on the page, which is a different row from the document
    // this panel otherwise describes.
    if let Some(url) = repoint.filter(|_| !own_file) {
        let body = MediaUpdate {
            file_path: Some(url),
            ..MediaUpdate::default()
        };
        api.update_media(tree_id, target.file_media_id, &body)
            .await?;
    }
    Ok(())
}

/// The file's technical facts, read from the row that holds it: a document
/// is a description, not a file, and reading its own columns reports no
/// format, no size and no dimensions for a scan that has all three.
#[component]
fn MediaFileMeta(file_media: oxidgene_core::types::Media, page_count: i32) -> Element {
    let i18n = use_i18n();
    let source_key = match crate::api::media_source(&file_media) {
        MediaSource::Stored => "media.source_stored",
        MediaSource::Remote => "media.source_remote",
        MediaSource::Unheld => "media.source_unheld",
    };
    rsx! {
        div { class: "media-panel-meta",
            span { {crate::api::media_kind_label(&file_media.mime_type)} }
            span { {i18n.t(source_key)} }
            if let (Some(w), Some(h)) = (file_media.width, file_media.height) {
                span { "{w} × {h}" }
            }
            if file_media.file_size > 0 {
                span { {media_size(file_media.file_size)} }
            }
            if page_count > 1 {
                span {
                    {i18n.t_args("media.page_count", &[("count", &page_count.to_string())])}
                }
            }
        }
    }
}

/// What kind of document a medium is, in the two vocabularies, and its
/// privacy.
#[component]
pub(crate) fn MediaClassification(
    document_category: Signal<Option<DocumentCategory>>,
    source_media_type: Signal<SourceMediaType>,
    privacy: Signal<Privacy>,
    #[props(default)] disabled: bool,
) -> Element {
    let i18n = use_i18n();
    rsx! {
        // Two fields for what looks like one question, because it is two.
        //
        // The category is what a user can actually answer about a scan —
        // "this is a census return" — and is the one they will reach for.
        // The medium is GEDCOM's own vocabulary, which has no word for a
        // census return and calls it a manuscript; it is what an export
        // writes, and other genealogy software reads. Leaving the medium
        // alone lets the category decide it, which is why the placeholder
        // says so rather than reading as an empty required field.
        div { class: "form-group",
            label { {i18n.t("media.document_category")} }
            select {
                class: "td-select",
                disabled,
                onchange: move |e: Event<FormData>| {
                    document_category.set(DocumentCategory::parse(&e.value()));
                },
                option {
                    value: "",
                    selected: document_category().is_none(),
                    {i18n.t("media.category_none")}
                }
                for category in DocumentCategory::all() {
                    option {
                        key: "{category.as_str()}",
                        value: "{category.as_str()}",
                        selected: document_category() == Some(*category),
                        {i18n.t(&format!("media.category.{}", category.as_str()))}
                    }
                }
            }
            p { class: "pf-ns-hint", {i18n.t("media.document_category_hint")} }
        }
        div { class: "form-group",
            label { {i18n.t("media.source_media_type")} }
            select {
                class: "td-select",
                disabled,
                onchange: move |e: Event<FormData>| {
                    source_media_type
                        .set(SourceMediaType::parse(&e.value()).unwrap_or_default());
                },
                for medium in SourceMediaType::all() {
                    option {
                        key: "{medium.as_str()}",
                        value: "{medium.as_str()}",
                        selected: source_media_type() == *medium,
                        {i18n.t(&format!("media.medium.{}", medium.as_str()))}
                    }
                }
            }
            p { class: "pf-ns-hint", {i18n.t("media.source_media_type_hint")} }
        }

        // Enforced for the tree's other viewers (docs/privacy.md §3.2).
        div { class: "form-group",
            label { {i18n.t("media.privacy")} }
            select {
                class: "td-select",
                disabled,
                onchange: move |e: Event<FormData>| {
                    privacy.set(parse_privacy(&e.value()));
                },
                for (value , label) in [
                    ("Default", i18n.t("privacy.default")),
                    ("Public", i18n.t("privacy.public")),
                    ("Private", i18n.t("privacy.private")),
                ] {
                    option {
                        key: "{value}",
                        value: "{value}",
                        selected: format!("{:?}", privacy()) == value,
                        "{label}"
                    }
                }
            }
        }
    }
}

/// The events a medium documents, each a checkbox linking or unlinking it.
#[component]
pub(crate) fn MediaEventsChecklist(
    events: Vec<(Uuid, String)>,
    attached: Vec<Uuid>,
    on_toggle: Callback<(Uuid, bool)>,
    #[props(default)] disabled: bool,
) -> Element {
    let i18n = use_i18n();
    rsx! {
        div { class: "media-panel-section",
            label { {i18n.t("media.documents_events")} }
            div { class: "media-events",
                for (event_id, label) in events.iter().cloned() {
                    label { key: "{event_id}", class: "media-event-row",
                        input {
                            r#type: "checkbox",
                            checked: attached.contains(&event_id),
                            disabled,
                            onchange: move |e: Event<FormData>| {
                                on_toggle.call((event_id, e.checked()));
                            },
                        }
                        span { "{label}" }
                    }
                }
            }
        }
    }
}
