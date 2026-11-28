//! The page strip of a multi-page document.

use super::*;

/// The page strip of a multi-page document, with its own upload cell.
///
/// Pages are ordinary media rows — they have bytes, thumbnails and crops — so
/// this shows them, lets them be moved and deleted, and nothing
/// here duplicates the upload or thumbnail machinery.
#[component]
pub(super) fn DocumentPages(tree_id: Uuid, document_id: Uuid) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let writes = use_write_generations();
    let mut error = use_signal(|| None::<String>);
    let mut pending_delete = use_signal(|| None::<Uuid>);
    let mut deleting = use_signal(|| false);

    let pages = use_ui_resource("document_pages", {
        let api = api.clone();
        move || {
            let api = api.clone();
            let _written = writes.tree(tree_id);
            async move { api.list_media_pages(tree_id, document_id).await }
        }
    });

    let list: Vec<oxidgene_core::types::Media> = match &*pages.read_unchecked() {
        Some(Ok(list)) => list.clone(),
        _ => Vec::new(),
    };

    // Every page's thumbnail from the pages listed: their versioned
    // addresses, which the engine fetches as they scroll into view.
    let thumbnails = api.thumbnails(tree_id, &list);

    // Moving a page sends the whole order, not a "move up" operation: the
    // server applies it as one list, so a failure cannot leave the pages half
    // reordered.
    let move_page = use_callback({
        let api = api.clone();
        let ids: Vec<Uuid> = list.iter().map(|p| p.id).collect();
        move |(index, delta): (usize, isize)| {
            let api = api.clone();
            let mut ids = ids.clone();
            let target = index as isize + delta;
            if target < 0 || target as usize >= ids.len() {
                return;
            }
            ids.swap(index, target as usize);
            spawn(async move {
                if let Err(e) = api.reorder_media_pages(tree_id, document_id, &ids).await {
                    error.set(Some(e.message(&i18n)));
                }
            });
        }
    });

    let delete = use_callback({
        let api = api.clone();
        move |()| {
            let Some(page_id) = pending_delete() else {
                return;
            };
            let api = api.clone();
            spawn(async move {
                deleting.set(true);
                error.set(None);
                match api.delete_media_page(tree_id, document_id, page_id).await {
                    Ok(_) => pending_delete.set(None),
                    Err(e) => error.set(Some(e.message(&i18n))),
                }
                deleting.set(false);
            });
        }
    });

    let total = list.len();

    rsx! {
        div { class: "doc-pages",
            for (index, page) in list.iter().enumerate() {
                {
                    let page_id = page.id;
                    let has_thumbnail = page.thumbnail_key.is_some();
                    // A page we never received has its own address, and the
                    // browser draws it as readily as one of ours.
                    let remote = remote_picture_address(page);
                    let name = page.file_name.clone();
                    rsx! {
                        div { key: "{page_id}", class: "doc-page",
                            span { class: "doc-page-number", "{index + 1}" }
                            div { class: "doc-page-thumb",
                                if has_thumbnail {
                                    BundledThumbnail {
                                        source: thumbnails.get(&page_id).cloned(),
                                        alt: name,
                                    }
                                } else if let Some(src) = remote {
                                    GatedImage { src, alt: name, placeholder: PlaceholderSize::Thumb }
                                } else {
                                    span { class: "media-glyph", "\u{1F4C4}" }
                                }
                            }
                            div { class: "doc-page-actions",
                                button {
                                    class: "pf-row-btn",
                                    r#type: "button",
                                    disabled: index == 0,
                                    title: i18n.t("media.page_move_up"),
                                    onclick: move |_| move_page.call((index, -1)),
                                    "\u{2191}"
                                }
                                button {
                                    class: "pf-row-btn",
                                    r#type: "button",
                                    disabled: index + 1 >= total,
                                    title: i18n.t("media.page_move_down"),
                                    onclick: move |_| move_page.call((index, 1)),
                                    "\u{2193}"
                                }
                                button {
                                    class: "pf-row-btn is-danger",
                                    r#type: "button",
                                    title: i18n.t("media.page_delete"),
                                    onclick: move |_| pending_delete.set(Some(page_id)),
                                    "\u{2715}"
                                }
                            }
                        }
                    }
                }
            }

            MediaInput {
                tree_id,
                document_id,
                label: i18n.t("media.add_pages"),
            }
        }
        if let Some(err) = error() {
            div { class: "error-msg", "{err}" }
        }
        if pending_delete().is_some() {
            ConfirmDialog {
                title: i18n.t("media.page_delete_title"),
                message: i18n.t("media.page_delete_message"),
                confirm_label: i18n.t("media.page_delete"),
                busy: deleting(),
                error: error(),
                on_confirm: move |()| delete.call(()),
                on_cancel: move |()| {
                    error.set(None);
                    pending_delete.set(None);
                },
            }
        }
    }
}
