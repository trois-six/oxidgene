//! What a media is attached to, and who is identified on it: the rows of the viewer's relation list.

use super::*;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum MediaRelation {
    PersonAttachment {
        link_id: Uuid,
        person_id: Uuid,
        name: String,
        scope: MediaAttachmentScope,
    },
    CoupleAttachment {
        link_id: Uuid,
        label: String,
        scope: MediaAttachmentScope,
    },
    Identification {
        vignette: Vignette,
        name: Option<String>,
    },
}

pub(super) fn has_person_identification(vignettes: &[Vignette], person_id: Uuid) -> bool {
    vignettes
        .iter()
        .any(|vignette| vignette.person_id == Some(person_id))
}

/// The ways the viewer's menu attaches what it shows, each with its label
/// key: a document's whole or the page shown, else the image, to a person
/// or to a couple.
pub(super) fn attachment_choices(
    is_document: bool,
) -> &'static [(MediaAttachmentScope, MediaAttachmentMode, &'static str)] {
    use MediaAttachmentMode::{CouplePerson, Person};
    use MediaAttachmentScope::{Document, Page};
    if is_document {
        &[
            (Document, Person, "media.attach_document_person"),
            (Document, CouplePerson, "media.attach_document_couple"),
            (Page, Person, "media.attach_page_person"),
            (Page, CouplePerson, "media.attach_page_couple"),
        ]
    } else {
        &[
            (Page, Person, "media.attach_person"),
            (Page, CouplePerson, "media.attach_couple"),
        ]
    }
}

/// Five-item pages remain aligned after removing the final item of a page.
fn relation_page_range(page: usize, total: usize) -> std::ops::Range<usize> {
    let start = page.min(total.saturating_sub(1) / 5) * 5;
    start..start.saturating_add(5).min(total)
}

#[component]
pub(super) fn MediaRelations(
    tree_id: Uuid,
    document_media_id: Option<Uuid>,
    page_number: Option<usize>,
    /// The page every listed crop is a region of.
    source_media: oxidgene_core::types::Media,
    facts: ViewerFacts,
    on_identification_hover: EventHandler<Option<Uuid>>,
) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let mut relation_page = use_signal(|| 0_usize);
    let mut busy = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let relations = facts.relations.clone();
    let relation_count = relations.len();
    let range = relation_page_range(relation_page(), relation_count);
    let current_relation_page = range.start / 5;
    let relation_pages = relation_count.div_ceil(5);
    let visible_relations = relations
        .into_iter()
        .skip(range.start)
        .take(range.len())
        .collect::<Vec<_>>();

    // Only a medium that cannot be drawn has its persons' portraits, or for
    // those without one their sexes' silhouettes, stand in for it.
    let can_draw = drawn_as_picture(&source_media);
    let stand_ins = &facts.stand_ins;

    let delete_attachment = use_callback({
        let api = api.clone();
        move |link_id: Uuid| {
            let api = api.clone();
            spawn(async move {
                busy.set(true);
                error.set(None);
                if let Err(err) = api.delete_media_link(tree_id, link_id).await {
                    error.set(Some(err.message(&i18n)));
                }
                busy.set(false);
            });
        }
    });

    let delete_identification = use_callback({
        let api = api.clone();
        move |vignette_id: Uuid| {
            let api = api.clone();
            spawn(async move {
                busy.set(true);
                error.set(None);
                if let Err(err) = api.delete_vignette(tree_id, vignette_id).await {
                    error.set(Some(err.message(&i18n)));
                }
                busy.set(false);
            });
        }
    });

    if relation_count == 0 {
        return rsx! {};
    }
    // Where each relation sits, said only for a document's page.
    let page_label = i18n.t_args(
        "media.scope_page",
        &[("page", &page_number.unwrap_or(1).to_string())],
    );
    let scope_label = move |scope: MediaAttachmentScope| {
        document_media_id.map(|_| match scope {
            MediaAttachmentScope::Document => i18n.t("media.scope_document"),
            MediaAttachmentScope::Page => page_label.clone(),
        })
    };

    rsx! {
        div { class: "form-group media-fact is-relations",
            label { {i18n.t("media.relations")} }
            div { class: if relation_count > 5 { "media-relations is-paged" } else { "media-relations" },
                div { class: "media-relation-list",
                    for relation in visible_relations {
                        match relation {
                            MediaRelation::PersonAttachment {
                                link_id,
                                person_id,
                                name,
                                scope,
                            } => rsx! {
                                AttachmentRow {
                                    key: "person-{link_id}",
                                    thumbnail: facts.thumbnail.clone(),
                                    picture: person_picture(can_draw, stand_ins, person_id),
                                    scope: scope_label(scope),
                                    busy: busy(),
                                    on_delete: move |_| delete_attachment.call(link_id),
                                    Link {
                                        to: Route::PersonDetail {
                                            tree_id: tree_id.to_string(),
                                            person_id: person_id.to_string(),
                                        },
                                        class: "media-identification-person",
                                        title: "{name}",
                                        "{name}"
                                    }
                                }
                            },
                            MediaRelation::CoupleAttachment {
                                link_id,
                                label,
                                scope,
                            } => rsx! {
                                AttachmentRow {
                                    key: "family-{link_id}",
                                    thumbnail: facts.thumbnail.clone(),
                                    // A couple has no portrait, so it is the unknown silhouette.
                                    picture: attachment_picture(can_draw, None, Sex::Unknown),
                                    scope: scope_label(scope),
                                    busy: busy(),
                                    on_delete: move |_| delete_attachment.call(link_id),
                                    span { class: "media-attachment-couple", title: "{label}", "{label}" }
                                }
                            },
                            MediaRelation::Identification { vignette, name } => rsx! {
                                IdentificationRow {
                                    key: "vignette-{vignette.id}",
                                    image: facts.crops.get(&vignette.id).cloned(),
                                    vignette,
                                    name,
                                    scope: scope_label(MediaAttachmentScope::Page),
                                    busy: busy(),
                                    on_hover: on_identification_hover,
                                    on_delete: move |id| delete_identification.call(id),
                                }
                            },
                        }
                    }
                }
                Pager {
                    current: current_relation_page,
                    total: relation_pages,
                    class: "media-relation-pager",
                    on_select: move |index| relation_page.set(index),
                }
            }
            if let Some(message) = error() {
                div { class: "error-msg", "{message}" }
            }
        }
    }
}

/// The persons and couples attached to the page or its document, once per
/// scope each; a person identified on the page is listed by the
/// identification instead.
pub(super) fn attachments(
    links: &[(MediaAttachmentScope, oxidgene_core::types::MediaLink)],
    labels: &crate::api::RelationLabels,
    vignettes: &[Vignette],
    i18n: &I18n,
) -> Vec<MediaRelation> {
    let mut relations = Vec::new();
    let mut listed: HashSet<(Uuid, MediaAttachmentScope)> = HashSet::new();
    for (scope, link) in links {
        let Some(person_id) = link.person_id else {
            continue;
        };
        let identified = has_person_identification(vignettes, person_id);
        if identified || !listed.insert((person_id, *scope)) {
            continue;
        }
        if let Some(name) = primary_person_name(&labels.names, person_id) {
            relations.push(MediaRelation::PersonAttachment {
                link_id: link.id,
                person_id,
                name,
                scope: *scope,
            });
        }
    }
    for (scope, link) in links {
        let Some(family_id) = link.family_id.filter(|id| listed.insert((*id, *scope))) else {
            continue;
        };
        let spouse_names = labels
            .spouses
            .iter()
            .filter(|spouse| spouse.family_id == family_id)
            .filter_map(|spouse| primary_person_name(&labels.names, spouse.person_id))
            .collect::<Vec<_>>();
        let people = if spouse_names.is_empty() {
            i18n.t("media.attach_unknown_spouse")
        } else {
            spouse_names.join(" & ")
        };
        relations.push(MediaRelation::CoupleAttachment {
            link_id: link.id,
            label: i18n.t_args("media.attached_couple", &[("people", &people)]),
            scope: *scope,
        });
    }
    relations
}

/// The persons identified on the page, each by their box.
pub(super) fn identifications(
    vignettes: &[Vignette],
    person_names: &[PersonName],
) -> Vec<MediaRelation> {
    vignettes
        .iter()
        .filter(|vignette| vignette.person_id.is_some())
        .map(|vignette| MediaRelation::Identification {
            vignette: vignette.clone(),
            name: vignette
                .person_id
                .and_then(|person_id| primary_person_name(person_names, person_id)),
        })
        .collect()
}

/// What an attachment row draws beside its name.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum AttachmentPicture {
    /// The medium itself, which can be drawn as a picture.
    Medium,
    /// A person's portrait, standing in for a medium that cannot be drawn,
    /// and the sex whose silhouette stands in for the portrait when that
    /// is refused or is somebody else's and not loaded.
    Portrait(CroppedSource, Sex),
    /// The silhouette of a sex, for a medium that cannot be drawn and a
    /// person with no portrait, or a couple, which has none of its own.
    Silhouette(Sex),
}

/// The thumbnail of an attachment row: the medium when it can be drawn, else
/// the person's portrait, else the silhouette of their sex.
fn attachment_picture(
    can_draw: bool,
    portrait: Option<CroppedSource>,
    sex: Sex,
) -> AttachmentPicture {
    match (can_draw, portrait) {
        (true, _) => AttachmentPicture::Medium,
        (false, Some(portrait)) => AttachmentPicture::Portrait(portrait, sex),
        (false, None) => AttachmentPicture::Silhouette(sex),
    }
}

/// The portraits and sexes that stand in for a person's medium on their row.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct AttachmentStandIns {
    pub(super) portraits: HashMap<Uuid, CroppedSource>,
    pub(super) sexes: HashMap<Uuid, Sex>,
}

/// The picture of a person's attachment row, from what was loaded for them.
fn person_picture(
    can_draw: bool,
    stand_ins: &AttachmentStandIns,
    person_id: Uuid,
) -> AttachmentPicture {
    attachment_picture(
        can_draw,
        stand_ins.portraits.get(&person_id).cloned(),
        stand_ins
            .sexes
            .get(&person_id)
            .copied()
            .unwrap_or(Sex::Unknown),
    )
}

/// A person or couple attached to the page or its document: its thumbnail,
/// `children` naming it, where it is attached, and its delete button.
#[component]
fn AttachmentRow(
    /// The medium's own picture, when it is drawn.
    thumbnail: Option<String>,
    picture: AttachmentPicture,
    scope: Option<String>,
    busy: bool,
    on_delete: EventHandler<()>,
    children: Element,
) -> Element {
    let i18n = use_i18n();
    let deletes = use_can(Permission::Delete);
    rsx! {
        div { class: "media-vignette-item",
            AttachmentThumbnail { thumbnail, picture }
            {children}
            if let Some(scope) = scope {
                span { class: "media-relation-scope", "{scope}" }
            }
            if deletes {
                button {
                    class: "media-identification-delete",
                    r#type: "button",
                    disabled: busy,
                    title: i18n.t("media.delete_attachment"),
                    aria_label: i18n.t("media.delete_attachment"),
                    onclick: move |_| on_delete.call(()),
                    "\u{00D7}"
                }
            }
        }
    }
}

/// A person identified by a box on the page, highlighted on the page while
/// hovered; an unnamed box cannot be deleted from here.
#[component]
fn IdentificationRow(
    vignette: Vignette,
    /// The region's picture.
    image: Option<CroppedSource>,
    name: Option<String>,
    scope: Option<String>,
    busy: bool,
    on_hover: EventHandler<Option<Uuid>>,
    on_delete: EventHandler<Uuid>,
) -> Element {
    let i18n = use_i18n();
    let deletes = use_can(Permission::Delete);
    let vignette_id = vignette.id;
    rsx! {
        div {
            class: "media-identification",
            onpointerenter: move |_| on_hover.call(Some(vignette_id)),
            onpointerleave: move |_| on_hover.call(None),
            onfocusin: move |_| on_hover.call(Some(vignette_id)),
            onfocusout: move |_| on_hover.call(None),
            div { class: "media-vignette-item",
                div { class: "media-identification-target",
                    BundledVignetteImage {
                        image,
                        alt: String::new(),
                        class: "media-vignette-thumbnail",
                    }
                    if let Some(name) = name.as_ref() {
                        span { class: "media-identification-person", title: "{name}", "{name}" }
                    }
                    if let Some(scope) = scope {
                        span { class: "media-relation-scope", "{scope}" }
                    }
                }
                if deletes && name.is_some() {
                    button {
                        class: "media-identification-delete",
                        r#type: "button",
                        disabled: busy,
                        title: i18n.t("media.delete_identification"),
                        aria_label: i18n.t("media.delete_identification"),
                        onclick: move |_| on_delete.call(vignette_id),
                        "\u{00D7}"
                    }
                }
            }
        }
    }
}

/// The media-to-event links shown in the reader. The `media_id` is always
/// that of the opened media, so a document's pages are never linked alone.
#[component]
pub(super) fn MediaEventLinks(
    tree_id: Uuid,
    media_id: Uuid,
    events: Vec<(Uuid, String)>,
    /// The events the media is linked to.
    attached: Vec<Uuid>,
) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let mut error = use_signal(|| None::<String>);
    // Shown to every reader, changed only by whom may edit.
    let edits = use_can(Permission::Edit);
    let toggle = use_callback({
        let api = api.clone();
        move |(event_id, attach): (Uuid, bool)| {
            let api = api.clone();
            spawn(async move {
                let result = set_event_link(&api, tree_id, media_id, event_id, attach).await;
                if let Err(err) = result {
                    error.set(Some(err.message(&i18n)));
                }
            });
        }
    });

    rsx! {
        div { class: "form-group media-fact",
            label { {i18n.t("media.documents_events")} }
            div { class: "media-events",
                for (event_id, label) in events.iter() {
                    {
                        let event_id = *event_id;
                        let attached = attached.contains(&event_id);
                        rsx! {
                            label { key: "{event_id}", class: "media-event-row",
                                input {
                                    r#type: "checkbox",
                                    checked: attached,
                                    disabled: !edits,
                                    onchange: move |event: Event<FormData>| toggle.call((event_id, event.checked())),
                                }
                                span { "{label}" }
                            }
                        }
                    }
                }
            }
            if let Some(message) = error() {
                div { class: "error-msg", "{message}" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_medium_that_can_be_drawn_is_shown_whatever_could_stand_in_for_it() {
        let portrait = CroppedSource::whole("portrait.png".into());
        assert_eq!(
            attachment_picture(true, Some(portrait), Sex::Female),
            AttachmentPicture::Medium
        );
        assert_eq!(
            attachment_picture(true, None, Sex::Male),
            AttachmentPicture::Medium
        );
    }

    #[test]
    fn an_undrawable_medium_gives_way_to_the_portrait_then_the_silhouette() {
        let portrait = CroppedSource::whole("portrait.png".into());
        assert_eq!(
            attachment_picture(false, Some(portrait.clone()), Sex::Male),
            AttachmentPicture::Portrait(portrait, Sex::Male)
        );
        for sex in [Sex::Male, Sex::Female, Sex::Unknown] {
            assert_eq!(
                attachment_picture(false, None, sex),
                AttachmentPicture::Silhouette(sex)
            );
        }
    }

    #[test]
    fn a_couple_with_an_undrawable_medium_is_the_unknown_silhouette() {
        // A couple has no portrait and no sex of its own.
        assert_eq!(
            attachment_picture(false, None, Sex::Unknown),
            AttachmentPicture::Silhouette(Sex::Unknown)
        );
    }

    #[test]
    fn relation_pages_are_bounded_complete_and_never_repeat_rows() {
        for total in 0_usize..100 {
            let mut visited = Vec::new();
            for page in 0..total.div_ceil(5) {
                let range = relation_page_range(page, total);
                assert!(range.len() <= 5);
                visited.extend(range);
            }
            assert_eq!(visited, (0..total).collect::<Vec<_>>());
        }
        assert_eq!(relation_page_range(0, 0), 0..0);
        assert_eq!(relation_page_range(1, 6), 5..6);
        assert_eq!(relation_page_range(1, 5), 0..5);
        assert_eq!(relation_page_range(usize::MAX, 12), 10..12);
    }

    #[test]
    fn an_identification_replaces_the_whole_photo_attachment_in_the_relation_list() {
        let person_id = Uuid::now_v7();
        let vignette = Vignette {
            id: Uuid::now_v7(),
            media_id: Uuid::now_v7(),
            x: 10,
            y: 20,
            width: 30,
            height: 40,
            person_id: Some(person_id),
            event_id: None,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
        };

        assert!(has_person_identification(&[vignette], person_id));
        assert!(!has_person_identification(&[], person_id));
    }
}
