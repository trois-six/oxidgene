//! The viewer's companion column: everything known about a media, as prose.

use super::*;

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
/// Everything known about a media, as prose rather than as a form.
///
/// The viewer's companion column. A scan is worth opening precisely because
/// of what is written about it — when it was taken, where, which events it
/// documents, who is identified on it — and until now that lived only inside
/// an edit form, which a reader on a profile page never sees because the
/// gallery there is read-only.
///
/// Fields with nothing in them are omitted rather than shown empty: a column
/// of eight labels reading "—" tells the reader less than four that say
/// something, and makes the ones that do harder to find.
#[component]
pub(super) fn MediaFacts(
    tree_id: Uuid,
    media: oxidgene_core::types::Media,
    /// The page on screen, when the media above it is a document. Its own
    /// transcript, and the technical facts of the file being read.
    page: Option<oxidgene_core::types::Media>,
    page_number: Option<usize>,
    /// What the viewer's bundle says about the page on screen.
    facts: ViewerFacts,
    events: Vec<(Uuid, String)>,
    on_vignette_hover: EventHandler<Option<Uuid>>,
) -> Element {
    let i18n = use_i18n();
    let file_media = page.clone().unwrap_or_else(|| media.clone());
    let displayed_media_id = file_media.id;
    let document_media_id = page.as_ref().map(|_| media.id);
    let date = format_date(
        &i18n,
        media.calendar,
        media.date_qualifier,
        media.date_value.as_deref(),
        media.date_value2.as_deref(),
    );
    // Every field is listed, set or not. Omitting the empty ones was tidier
    // and told the reader nothing: a scan with no date looked identical to a
    // viewer that could not record one, so the feature read as missing rather
    // than as unfilled. An em-dash is an invitation; an absent row is not.
    //
    // There is deliberately no `source` row. A media *is* a source document —
    // asking which source backs a scan of a parish register asks it to cite
    // itself — so the field does not exist to be shown.
    rsx! {
        div { class: "media-facts",
            MediaFact { label: i18n.t("media.title"), value: media.title.clone() }
            MediaFact {
                label: i18n.t("media.created_at"),
                value: Some(media.created_at.format("%Y-%m-%d %H:%M UTC").to_string()),
            }
            MediaFact { label: i18n.t("media.date"), value: (!date.is_empty()).then_some(date) }
            MediaFact { label: i18n.t("media.place"), value: facts.place.clone() }
            MediaFact {
                label: i18n.t("media.document_category"),
                value: media
                    .document_category
                    .map(|c| i18n.t(&format!("media.category.{}", c.as_str()))),
            }
            MediaFact {
                label: i18n.t("media.source_media_type"),
                value: Some(i18n.t(&format!("media.medium.{}", media.source_media_type.as_str()))),
            }
            MediaFact {
                label: i18n.t("media.privacy"),
                value: Some(i18n.t(match media.privacy {
                    Privacy::Default => "privacy.default",
                    Privacy::Public => "privacy.public",
                    Privacy::Private => "privacy.private",
                })),
            }
            MediaFact {
                label: i18n.t("media.description"),
                value: media.description.clone(),
                prose: true,
            }
            MediaFact { label: i18n.t("media.note"), value: facts.note.clone(), prose: true }
            if page.is_some() {
                MediaFact {
                    label: i18n.t_args(
                        "media.page_transcript",
                        &[("page", &page_number.unwrap_or(1).to_string())],
                    ),
                    value: facts.page_note.clone(),
                    prose: true,
                }
            }

            MediaRelations {
                key: "{displayed_media_id}",
                tree_id,
                document_media_id,
                page_number,
                // Every crop listed is on this page, so it is what says
                // whether they can be cut for us or have to be cut here.
                source_media: file_media.clone(),
                facts: facts.clone(),
                on_identification_hover: on_vignette_hover,
            }

            if !events.is_empty() {
                MediaEventLinks {
                    tree_id,
                    media_id: media.id,
                    events,
                    attached: facts.linked_events.clone(),
                }
            }

            // The technical facts last, and quietly: they answer "is this the
            // good scan or the phone snapshot", which is a real question, but
            // not the one the reader came with.
            //
            // Read from the page, never from the document above it: a document
            // holds no bytes, so its own columns would answer this question
            // with no format, no size and no dimensions.
            div { class: "media-fact-tech",
                span { {crate::api::media_kind_label(&file_media.mime_type)} }
                if let (Some(w), Some(h)) = (file_media.width, file_media.height) {
                    span { "{w} \u{00D7} {h}" }
                }
                if file_media.file_size > 0 {
                    span { {media_size(file_media.file_size)} }
                }
                if crate::api::media_source(&file_media) == MediaSource::Remote {
                    span { title: "{file_media.file_path}", {i18n.t("media.source_remote")} }
                }
            }
        }
    }
}

/// What the facts column shows of the page on screen, read from the viewer's
/// bundle.
///
/// A bundle describes one page. Turned to another, the viewer shows the
/// document's facts at once and the page's own once its bundle arrives:
/// everything here that belongs to a page is kept only when it is the page
/// on screen's, so the previous page's never shows under the next one.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct ViewerFacts {
    /// The note about the whole document.
    pub(super) note: Option<String>,
    /// The transcript of the page on screen.
    pub(super) page_note: Option<String>,
    /// The name of the place the document is filed under.
    pub(super) place: Option<String>,
    /// The persons and couples attached to the document, then to the page
    /// on screen, then those identified on it.
    pub(super) relations: Vec<MediaRelation>,
    /// The names of everybody the relations and the regions name.
    pub(super) names: Vec<PersonName>,
    /// The regions identified on the page on screen.
    pub(super) vignettes: Vec<Vignette>,
    /// Their pictures, by vignette.
    pub(super) crops: HashMap<Uuid, CroppedSource>,
    /// The page's own picture, drawn beside each attachment: its thumbnail,
    /// or the address of a remote page.
    pub(super) thumbnail: Option<String>,
    pub(super) stand_ins: AttachmentStandIns,
    /// The events the document is linked to.
    pub(super) linked_events: Vec<Uuid>,
}

impl ViewerFacts {
    /// The facts of `displayed`, the page on screen (or the document, while
    /// it has none), from the viewer's `bundle` and its `pictures`.
    pub(super) fn of(
        bundle: &crate::api::MediaViewerBundle,
        pictures: &crate::api::ResolvedPictures,
        displayed: &oxidgene_core::types::Media,
        i18n: &I18n,
    ) -> Self {
        let document_id = bundle.media.id;
        let shown = displayed.id;
        let scope = |link: &oxidgene_core::types::MediaLink| {
            if link.media_id == shown {
                Some(MediaAttachmentScope::Page)
            } else if link.media_id == document_id {
                Some(MediaAttachmentScope::Document)
            } else {
                None
            }
        };
        let mut links: Vec<_> = bundle
            .links
            .iter()
            .filter_map(|link| Some((scope(link)?, link.clone())))
            .collect();
        // The document's first: they hold for every page.
        links.sort_by_key(|(scope, _)| *scope == MediaAttachmentScope::Page);
        let vignettes: Vec<Vignette> = bundle
            .vignettes
            .iter()
            .filter(|vignette| vignette.media_id == shown)
            .cloned()
            .collect();
        let mut relations = attachments(&links, &bundle.labels, &vignettes, i18n);
        relations.extend(identifications(&vignettes, &bundle.labels.names));
        let gallery = &pictures.gallery;
        let crops = gallery
            .vignettes
            .iter()
            .filter(|item| {
                vignettes
                    .iter()
                    .any(|vignette| vignette.id == item.vignette_id)
            })
            .map(|item| (item.vignette_id, item.image.clone()))
            .collect();
        let thumbnail = remote_picture_address(displayed).or_else(|| {
            gallery
                .media
                .iter()
                .find(|item| item.media_id == shown)
                .and_then(|item| item.source.clone())
        });
        let stand_ins = AttachmentStandIns {
            portraits: pictures.portraits.clone(),
            sexes: bundle
                .persons
                .iter()
                .map(|person| (person.person_id, person.sex))
                .collect(),
        };
        Self {
            note: bundle.note.as_ref().map(|note| note.text.clone()),
            page_note: bundle
                .page_note
                .as_ref()
                .filter(|note| note.media_id == Some(shown) && shown != document_id)
                .map(|note| note.text.clone()),
            place: bundle.place.as_ref().map(|place| place.name.clone()),
            relations,
            names: bundle.labels.names.clone(),
            vignettes,
            crops,
            thumbnail,
            stand_ins,
            linked_events: bundle
                .links
                .iter()
                .filter(|link| link.media_id == document_id)
                .filter_map(|link| link.event_id)
                .collect(),
        }
    }
}

/// One read-only field, using the same label/value structure as the forms.
#[component]
pub(crate) fn MediaFact(
    label: String,
    value: Option<String>,
    #[props(default)] prose: bool,
) -> Element {
    let filled = value.as_ref().is_some_and(|v| !v.trim().is_empty());
    rsx! {
        div { class: if prose { "form-group media-fact is-prose" } else { "form-group media-fact" },
            label { "{label}" }
            div {
                class: if filled { "media-fact-value" } else { "media-fact-value is-empty" },
                match value.filter(|v| !v.trim().is_empty()) {
                    Some(value) => value,
                    None => "\u{2014}".to_string(),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A media row with id `id`: a page of `document` when given, held and
    /// thumbnailed, else a document.
    fn media_json(id: u128, document: Option<u128>) -> serde_json::Value {
        serde_json::json!({
            "id": Uuid::from_u128(id),
            "tree_id": Uuid::from_u128(1),
            "parent_media_id": document.map(Uuid::from_u128),
            "file_name": "sample",
            "file_path": "sample",
            "mime_type": "image/png",
            "storage_key": document.map(|_| "sample-key"),
            "thumbnail_key": document.map(|_| "sample-thumbnail"),
            "page_count": 1,
            "file_size": 42,
            "created_at": "2000-01-01T00:00:00Z",
            "updated_at": "2000-01-01T00:00:00Z"
        })
    }

    #[test]
    fn a_page_turned_to_keeps_the_documents_facts_and_none_of_the_previous_pages() {
        let (document, first, second) = (10, 11, 12);
        let couple = |id: u128, media: u128| {
            serde_json::json!({
                "id": Uuid::from_u128(id),
                "media_id": Uuid::from_u128(media),
                "person_id": null,
                "event_id": null,
                "source_id": null,
                "family_id": Uuid::from_u128(id + 100),
                "sort_order": 0
            })
        };
        let note = |media: u128, text: &str| {
            serde_json::json!({
                "id": Uuid::from_u128(media + 200),
                "tree_id": Uuid::from_u128(1),
                "text": text,
                "person_id": null,
                "event_id": null,
                "family_id": null,
                "source_id": null,
                "media_id": Uuid::from_u128(media),
                "created_at": "2000-01-01T00:00:00Z",
                "updated_at": "2000-01-01T00:00:00Z"
            })
        };
        // The bundle describes the first page.
        let bundle: crate::api::MediaViewerBundle = serde_json::from_value(serde_json::json!({
            "media": media_json(document, None),
            "pages": [media_json(first, Some(document)), media_json(second, Some(document))],
            "page": 0,
            "note": note(document, "About the register"),
            "page_note": note(first, "Folio one"),
            "place": null,
            "links": [couple(20, document), couple(21, first)],
            "vignettes": [{
                "id": Uuid::from_u128(30),
                "media_id": Uuid::from_u128(first),
                "x": 1, "y": 1, "width": 5, "height": 5,
                "person_id": null,
                "event_id": null,
                "created_at": "2000-01-01T00:00:00Z",
                "updated_at": "2000-01-01T00:00:00Z"
            }],
            "labels": { "names": [], "spouses": [] },
            "persons": [],
            "gallery": { "media": [], "vignettes": [] }
        }))
        .unwrap();
        let pictures = crate::api::ResolvedPictures::default();
        let i18n = I18n::new(crate::i18n::Language::english());
        let page = |id: u128| {
            serde_json::from_value::<oxidgene_core::types::Media>(media_json(id, Some(document)))
                .unwrap()
        };
        let scopes = |facts: &ViewerFacts| {
            facts
                .relations
                .iter()
                .filter_map(|relation| match relation {
                    MediaRelation::CoupleAttachment { scope, .. } => Some(*scope),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };

        let described = ViewerFacts::of(&bundle, &pictures, &page(first), &i18n);
        assert_eq!(described.note.as_deref(), Some("About the register"));
        assert_eq!(described.page_note.as_deref(), Some("Folio one"));
        assert_eq!(described.vignettes.len(), 1);
        assert_eq!(
            scopes(&described),
            [MediaAttachmentScope::Document, MediaAttachmentScope::Page]
        );

        // Turned to the second page before its bundle arrives: the document's
        // note and attachment stay, the first page's own facts go.
        let turned = ViewerFacts::of(&bundle, &pictures, &page(second), &i18n);
        assert_eq!(turned.note.as_deref(), Some("About the register"));
        assert_eq!(turned.page_note, None);
        assert!(turned.vignettes.is_empty());
        assert_eq!(scopes(&turned), [MediaAttachmentScope::Document]);
    }
}
