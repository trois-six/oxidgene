//! The cropper opened over a media, feeding it the crops already on its page.

use super::*;

/// Opens the cropper over a media, feeding it the crops already on that page.
#[component]
pub(super) fn CropperHost(
    tree_id: Uuid,
    tile: MediaWithLink,
    owner: MediaOwner,
    events: Vec<(Uuid, String)>,
    on_close: EventHandler<()>,
) -> Element {
    let api = use_context::<ApiClient>();
    let media_id = tile.media.id;
    let writes = use_write_generations();

    let existing = use_ui_resource("existing_media_link", {
        let api = api.clone();
        move || {
            let api = api.clone();
            let _written = writes.tree(tree_id);
            async move { api.list_media_vignettes(tree_id, media_id).await }
        }
    });

    let crops: Vec<Vignette> = match &*existing.read_unchecked() {
        Some(Ok(list)) => list.clone(),
        _ => Vec::new(),
    };

    rsx! {
        ImageCropper {
            tree_id,
            media: tile.media.clone(),
            existing: crops,
            person_id: match owner {
                MediaOwner::Person(id) => Some(id),
                MediaOwner::Family(_) | MediaOwner::Event(_) => None,
            },
            events,
            on_close: move |_| on_close.call(()),
        }
    }
}

/// Creates an identification as one uninterrupted reader workflow: first the
/// region on the image, then the person it represents.
#[component]
pub(super) fn IdentificationCropperHost(
    tree_id: Uuid,
    media: oxidgene_core::types::Media,
    on_complete: EventHandler<()>,
) -> Element {
    let api = use_context::<ApiClient>();
    let i18n = use_i18n();
    let media_id = media.id;
    let mut pending = use_signal(|| None::<Vignette>);
    let mut error = use_signal(|| None::<String>);
    let existing = use_ui_resource("existing_vignette_link", {
        let api = api.clone();
        move || {
            let api = api.clone();
            async move { api.list_media_vignettes(tree_id, media_id).await.ok() }
        }
    });
    let existing: Vec<Vignette> = existing
        .read_unchecked()
        .as_ref()
        .and_then(|vignettes| vignettes.clone())
        .unwrap_or_default();

    if let Some(vignette) = pending() {
        let vignette_id = vignette.id;
        let api_for_select = api.clone();
        let api_for_cancel = api.clone();
        // The region was saved before its person was asked for: cancelling
        // removes it, and a failed removal is said rather than leaving an
        // anonymous region behind unseen. Escape cancels as the button does.
        let cancel = move || {
            let api = api_for_cancel.clone();
            spawn(async move {
                match api.delete_vignette(tree_id, vignette_id).await {
                    Ok(()) => on_complete.call(()),
                    Err(e) => error.set(Some(e.message(&i18n))),
                }
            });
        };
        let cancel_for_close = cancel.clone();
        return rsx! {
            Modal {
                class: "cropper-panel",
                backdrop_class: "cropper-backdrop",
                label: i18n.t("media.identify_person"),
                close_on_backdrop: false,
                on_close: move |_| cancel_for_close(),
                div { class: "cropper-head",
                    span { class: "cropper-title", {i18n.t("media.identify_person")} }
                }
                SearchPerson {
                    tree_id,
                    on_select: move |person_id| {
                        let api = api_for_select.clone();
                        spawn(async move {
                            let body = VignetteUpdate {
                                person_id: Patch::Set(Id::from(person_id)),
                                ..Default::default()
                            };
                            match api.update_vignette(tree_id, vignette_id, &body).await {
                                Ok(_) => on_complete.call(()),
                                Err(e) => error.set(Some(e.message(&i18n))),
                            }
                        });
                    },
                    on_cancel: move |_| cancel(),
                }
                if let Some(message) = error() {
                    div { class: "error-msg", role: "alert", "{message}" }
                }
            }
        };
    }

    rsx! {
        ImageCropper {
            tree_id,
            media,
            existing,
            on_saved: move |vignette| pending.set(Some(vignette)),
            on_close: move |_| on_complete.call(()),
        }
    }
}
