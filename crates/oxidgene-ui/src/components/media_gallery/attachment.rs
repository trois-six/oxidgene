//! Attaching the viewer's page or document to a person or a couple.

use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum MediaAttachmentMode {
    Person,
    CouplePerson,
    CoupleFamily,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum MediaAttachmentScope {
    Document,
    Page,
}

#[derive(Clone, PartialEq)]
pub(super) struct MediaFamilyChoice {
    pub(super) family_id: Uuid,
    pub(super) label: String,
}

#[derive(Clone, Copy)]
enum MediaAttachmentTarget {
    Person(Uuid),
    Family(Uuid),
}

pub(super) fn attachment_media_id(
    scope: MediaAttachmentScope,
    document_media_id: Uuid,
    displayed_media_id: Uuid,
) -> Uuid {
    match scope {
        MediaAttachmentScope::Document => document_media_id,
        MediaAttachmentScope::Page => displayed_media_id,
    }
}

async fn attach_media_to(
    api: &ApiClient,
    tree_id: Uuid,
    media_id: Uuid,
    target: MediaAttachmentTarget,
) -> Result<bool, ApiError> {
    trace_ui_action(UiCommand::MediaLink, async {
        let links = api.list_media_links_of(tree_id, media_id).await?;
        let already_linked = links.iter().any(|link| match target {
            MediaAttachmentTarget::Person(person_id) => link.person_id == Some(person_id),
            MediaAttachmentTarget::Family(family_id) => link.family_id == Some(family_id),
        });
        if already_linked {
            return Ok(false);
        }
        api.create_media_link(tree_id, &link_body(media_id, target))
            .await?;
        Ok(true)
    })
    .await
}

/// The link attaching `media_id` to `target`.
fn link_body(media_id: Uuid, target: MediaAttachmentTarget) -> NewMediaLink {
    NewMediaLink {
        media_id: media_id.into(),
        person_id: match target {
            MediaAttachmentTarget::Person(person_id) => Some(person_id.into()),
            MediaAttachmentTarget::Family(_) => None,
        },
        family_id: match target {
            MediaAttachmentTarget::Family(family_id) => Some(family_id.into()),
            MediaAttachmentTarget::Person(_) => None,
        },
        event_id: None,
        source_id: None,
        sort_order: 0,
    }
}

/// Attach a media to an event, or detach it.
///
/// Detaching looks the link up first: an event may be documented by several
/// files, so the media id alone is not enough. A link already gone is not an
/// error.
pub(super) async fn set_event_link(
    api: &ApiClient,
    tree_id: Uuid,
    media_id: Uuid,
    event_id: Uuid,
    attach: bool,
) -> Result<(), ApiError> {
    trace_ui_action(UiCommand::MediaLink, async {
        if attach {
            return api
                .create_media_link(
                    tree_id,
                    &NewMediaLink::to_event(media_id.into(), event_id.into()),
                )
                .await
                .map(|_| ());
        }
        let links = api.list_media_links_of(tree_id, media_id).await?;
        match links.iter().find(|link| link.event_id == Some(event_id)) {
            Some(link) => api.delete_media_link(tree_id, link.id).await,
            None => Ok(()),
        }
    })
    .await
}

/// Attaching the viewer's page or document to a person or a couple: the
/// picker the relation menu opens in `mode`.
#[component]
pub(super) fn MediaAttachmentPicker(
    tree_id: Uuid,
    target_media_id: Uuid,
    mode: Signal<Option<MediaAttachmentMode>>,
    busy: Signal<bool>,
    error: Signal<Option<String>>,
    notice: Signal<Option<String>>,
    family_choices: Signal<Vec<MediaFamilyChoice>>,
    on_close: Callback<()>,
) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let (mut attachment_mode, mut attachment_busy, mut attachment_error) = (mode, busy, error);
    let mut attachment_notice = notice;
    let attachment_target_media_id = target_media_id;
    let close_attachment = on_close;

    let attach_person = {
        let api = api.clone();
        let success = i18n.t("media.attach_success");
        let duplicate = i18n.t("media.attach_duplicate");
        move |person_id: Uuid| {
            let api = api.clone();
            let success = success.clone();
            let duplicate = duplicate.clone();
            spawn(async move {
                attachment_busy.set(true);
                attachment_error.set(None);
                attachment_notice.set(None);
                match attach_media_to(
                    &api,
                    tree_id,
                    attachment_target_media_id,
                    MediaAttachmentTarget::Person(person_id),
                )
                .await
                {
                    Ok(created) => {
                        attachment_notice.set(Some(if created { success } else { duplicate }));
                        attachment_mode.set(None);
                    }
                    Err(error) => attachment_error.set(Some(error.message(&i18n))),
                }
                attachment_busy.set(false);
            });
        }
    };

    let select_couple_person = {
        let api = api.clone();
        move |person_id: Uuid| {
            let api = api.clone();
            spawn(async move {
                attachment_busy.set(true);
                attachment_error.set(None);
                family_choices.set(Vec::new());
                match api.get_person_profile(tree_id, person_id).await {
                    Ok(profile) => {
                        let choices: Vec<MediaFamilyChoice> = profile
                            .families_as_spouse
                            .into_iter()
                            .map(|family| {
                                let spouse = family
                                    .spouse_display_name
                                    .unwrap_or_else(|| i18n.t("media.attach_unknown_spouse"));
                                MediaFamilyChoice {
                                    family_id: family.family_id,
                                    label: i18n
                                        .t_args("media.attach_couple_with", &[("person", &spouse)]),
                                }
                            })
                            .collect();
                        if choices.is_empty() {
                            attachment_error.set(Some(i18n.t("media.attach_no_couple")));
                            attachment_mode.set(Some(MediaAttachmentMode::CouplePerson));
                        } else {
                            family_choices.set(choices);
                            attachment_mode.set(Some(MediaAttachmentMode::CoupleFamily));
                        }
                    }
                    Err(error) => attachment_error.set(Some(error.message(&i18n))),
                }
                attachment_busy.set(false);
            });
        }
    };

    let attach_family = use_callback({
        let api = api.clone();
        let success = i18n.t("media.attach_success");
        let duplicate = i18n.t("media.attach_duplicate");
        move |family_id: Uuid| {
            let api = api.clone();
            let success = success.clone();
            let duplicate = duplicate.clone();
            spawn(async move {
                attachment_busy.set(true);
                attachment_error.set(None);
                attachment_notice.set(None);
                match attach_media_to(
                    &api,
                    tree_id,
                    attachment_target_media_id,
                    MediaAttachmentTarget::Family(family_id),
                )
                .await
                {
                    Ok(created) => {
                        attachment_notice.set(Some(if created { success } else { duplicate }));
                        attachment_mode.set(None);
                    }
                    Err(error) => attachment_error.set(Some(error.message(&i18n))),
                }
                attachment_busy.set(false);
            });
        }
    });

    rsx! {
    if let Some(mode) = attachment_mode() {
        div { class: "media-attachment-picker",
            div { class: "media-attachment-picker-head",
                strong {
                    if mode == MediaAttachmentMode::Person {
                        {i18n.t("media.attach_person")}
                    } else if mode == MediaAttachmentMode::CouplePerson {
                        {i18n.t("media.attach_find_couple")}
                    } else {
                        {i18n.t("media.attach_choose_couple")}
                    }
                }
                button {
                    class: "person-form-close",
                    r#type: "button",
                    onclick: move |_| close_attachment.call(()),
                    "\u{00D7}"
                }
            }
            if attachment_busy() {
                div { class: "loading", {i18n.t("common.loading")} }
            } else if mode == MediaAttachmentMode::Person {
                SearchPerson {
                    tree_id,
                    placeholder: i18n.t("media.attach_person_placeholder"),
                    on_select: attach_person,
                    on_cancel: move |()| close_attachment.call(()),
                }
            } else if mode == MediaAttachmentMode::CouplePerson {
                SearchPerson {
                    tree_id,
                    placeholder: i18n.t("media.attach_couple_placeholder"),
                    on_select: select_couple_person,
                    on_cancel: move |()| close_attachment.call(()),
                }
            } else {
                div { class: "media-family-choices",
                    for family in family_choices() {
                        button {
                            key: "{family.family_id}",
                            class: "btn btn-outline",
                            r#type: "button",
                            onclick: move |_| attach_family.call(family.family_id),
                            "{family.label}"
                        }
                    }
                }
            }
            if let Some(message) = attachment_error() {
                div { class: "error-msg", "{message}" }
            }
        }
    }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachment_scope_selects_the_document_or_the_displayed_page() {
        let document_id = Uuid::from_u128(1);
        let page_id = Uuid::from_u128(2);

        assert_eq!(
            attachment_media_id(MediaAttachmentScope::Document, document_id, page_id),
            document_id
        );
        assert_eq!(
            attachment_media_id(MediaAttachmentScope::Page, document_id, page_id),
            page_id
        );
    }
}
