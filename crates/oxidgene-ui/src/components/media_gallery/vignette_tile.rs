//! The tile of a person's identification on a scan, drawn as a crop.

use super::*;

/// A crop of a larger image, shown as one of the person's pictures.
///
/// A face in a group photograph is one of somebody's pictures as surely as a
/// photograph of them alone is, and it used to appear in no gallery at all —
/// it existed only inside the scan it was drawn on. The image is cropped by
/// the server on read, so this is one `<img>` and no second copy of anything.
///
/// It carries the portrait action and nothing else. Editing the rectangle
/// belongs to the cropper, over the scan, where the coordinates mean
/// something; a tile is too small to move a rectangle on.
#[component]
pub(super) fn VignetteTile(
    tree_id: Uuid,
    vignette: Vignette,
    image: Option<CroppedSource>,
    person_id: Option<Uuid>,
    is_portrait: bool,
    on_view: EventHandler<MediaOpening>,
) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let mut busy = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    // Where the menu sits, beside its ⋮ trigger or at the pointer.
    let mut menu_at = use_signal(|| None::<(f64, f64)>);
    // The ⋮ trigger that opened the menu, which takes the focus back on close.
    let mut menu_trigger = use_signal(|| None::<Rc<MountedData>>);

    let vignette_id = vignette.id;
    let caption = i18n.t("media.vignette");
    // The right click and a long press are shortcuts to the ⋮ menu, which
    // exists only for a vignette that identifies a person, and only for a
    // viewer who may change it (docs/authorization.md §11).
    let may_edit = use_can(Permission::Edit);
    let has_menu = person_id.is_some() && may_edit;
    let press = use_signal(|| 0_u32);
    let mut open_at = move |point: (f64, f64)| {
        menu_trigger.set(None);
        menu_at.set(Some(point));
    };

    let toggle_portrait = use_callback({
        let api = api.clone();
        move |()| {
            let api = api.clone();
            let Some(person_id) = person_id else {
                return;
            };
            spawn(async move {
                busy.set(true);
                let body = if is_portrait {
                    SetPortraitBody::default()
                } else {
                    SetPortraitBody {
                        media_id: None,
                        vignette_id: Some(vignette_id),
                    }
                };
                if let Err(e) = api.set_person_portrait(tree_id, person_id, body).await {
                    error.set(Some(e.message(&i18n)));
                }
                busy.set(false);
            });
        }
    });

    let delete_identification = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            spawn(async move {
                busy.set(true);
                error.set(None);
                match api.delete_vignette(tree_id, vignette_id).await {
                    Ok(()) => menu_at.set(None),
                    Err(err) => error.set(Some(err.message(&i18n))),
                }
                busy.set(false);
            });
        }
    };

    rsx! {
        div {
            class: "media-tile",
            oncontextmenu: move |e: Event<MouseData>| {
                if !has_menu {
                    return;
                }
                e.prevent_default();
                let point = e.client_coordinates();
                open_at((point.x, point.y));
            },
            onpointerdown: move |e: Event<PointerData>| {
                if has_menu && e.pointer_type() == "touch" {
                    let point = e.client_coordinates();
                    long_press_start(press, (point.x, point.y), open_at);
                }
            },
            onpointerup: move |_| long_press_end(press),
            onpointercancel: move |_| long_press_end(press),
            div {
                class: "media-thumb is-vignette",
                role: "button",
                title: i18n.t("media.view"),
                // Opening it opens the scan it is a region of: the point of a
                // crop is the document behind it, and a viewer showing the
                // crop alone would hide what it is evidence from.
                tabindex: "0",
                onclick: move |_| {
                    on_view.call(MediaOpening {
                        media_id: vignette.media_id,
                        link_id: vignette_id,
                    });
                },
                onkeydown: move |evt: Event<KeyboardData>| {
                    crate::utils::on_activation_key(&evt, || {
                        on_view.call(MediaOpening {
                            media_id: vignette.media_id,
                            link_id: vignette_id,
                        });
                    });
                },
                BundledVignetteImage {
                    image: image.clone(),
                    alt: caption.clone(),
                }
                if is_portrait {
                    span { class: "media-star", title: i18n.t("media.profile_image"), "\u{2605}" }
                }
                // Says what it is: without it a crop and the whole scan look
                // like two photographs of the same thing.
                span { class: "media-vignette-badge", title: i18n.t("media.vignette"), "\u{2702}" }
                if has_menu {
                    MenuButton {
                        name: caption.clone(),
                        expanded: menu_at().is_some(),
                        on_request: move |trigger: Rc<MountedData>| {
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
            }
            if let Some(err) = error() {
                div { class: "error-msg", "{err}" }
            }

            if let Some((x, y)) = menu_at() {
                ContextMenuSurface {
                    x,
                    y,
                    on_close: move |_| {
                        menu_at.set(None);
                        focus_trigger(menu_trigger.write().take());
                    },
                    button {
                        role: "menuitem",
                        class: "context-menu-item",
                        r#type: "button",
                        disabled: busy(),
                        onclick: move |_| {
                            menu_at.set(None);
                            toggle_portrait.call(());
                        },
                        if is_portrait {
                            {i18n.t("media.clear_profile_image")}
                        } else {
                            {i18n.t("media.set_profile_image")}
                        }
                    }
                    button {
                        role: "menuitem",
                        class: "context-menu-item context-menu-danger",
                        r#type: "button",
                        disabled: busy(),
                        onclick: move |_| {
                            error.set(None);
                            menu_at.set(None);
                            delete_identification(());
                        },
                        {i18n.t("media.delete_identification")}
                    }
                }
            }
        }
    }
}
