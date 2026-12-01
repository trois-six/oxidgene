//! The stage of the shared media viewer: a picture fitted to the space,
//! zoomed and dragged.
//!
//! One stage serves every picture the viewer shows — a stored page, a page
//! held as somebody else's address, an archive's view not yet attached — so a
//! reader zooms and drags a register the same way wherever it came from.
//! What sits over the picture (the regions identified on it, the half of a
//! double page a citation names) and what the stage shows instead of a
//! picture (a video, a fallback panel) belong to its caller.

use dioxus::prelude::*;

use serde_json::json;

use crate::browser::Module;
use crate::gesture::{Contact, Gesture, ViewportTransform};
use crate::i18n::use_i18n;

/// Zoom bounds and step, as percentages of the fitted size.
///
/// The ceiling is high on purpose: the reason to zoom a parish register is to
/// read one word of secretary hand in a corner, and 200% does not get there.
pub(crate) const MIN_ZOOM: u32 = 25;
pub(crate) const MAX_ZOOM: u32 = 3200;

/// The fitted image is the zoom baseline.
const FIT_ZOOM: u32 = 100;

/// One step in, from the current level (`None` meaning "fit").
pub(crate) fn zoom_in(current: Option<u32>) -> u32 {
    match current {
        None => FIT_ZOOM * 6 / 5,
        Some(level) => (level.saturating_mul(6) / 5).min(MAX_ZOOM),
    }
}

/// One step out, from the current level (`None` meaning "fit").
pub(crate) fn zoom_out(current: Option<u32>) -> u32 {
    match current {
        None => FIT_ZOOM * 5 / 6,
        Some(level) => (level * 5 / 6).max(MIN_ZOOM),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum ZoomAnchor {
    Center,
    Pointer(f64, f64),
}

/// The picture a stage draws.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StagePicture {
    /// Its address: our own, or somebody else's once the remote gate let it
    /// through (`components/remote_media.rs`).
    pub url: String,
    pub alt: String,
}

/// The zoom of one stage: its level, the fitted size it is relative to, and
/// on which axes the zoomed picture overflows the stage.
#[derive(Clone, Copy)]
struct StageZoom {
    /// A percentage of the fitted size; `None` is exactly fitted. This
    /// mirrors the pedigree's multiplicative zoom without sacrificing the
    /// scrollbars a large scan needs.
    level: Signal<Option<u32>>,
    fitted: Signal<Option<(f64, f64)>>,
    overflow: Signal<(bool, bool)>,
    /// Whether a wheel step is being applied, so that steps do not pile up.
    wheeling: Signal<bool>,
}

/// The fit, zoom and drag of the picture on its stage (`media_stage.js`).
const STAGE: Module = Module::new("oxidgeneStage", include_str!("media_stage.js"));

/// The numbers at `index` of a script's answer.
fn number_at(value: &serde_json::Value, index: usize) -> Option<f64> {
    value.get(index).and_then(serde_json::Value::as_f64)
}

/// The fitted size of a picture of `natural` size in a stage of `space`.
fn fitted_in(
    (width, height): (f64, f64),
    (space_width, space_height): (f64, f64),
) -> Option<(f64, f64)> {
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let scale = (space_width / width).min(space_height / height);
    Some((width * scale, height * scale))
}

/// Whether two fitted sizes differ by more than half a pixel.
fn moved(old: Option<(f64, f64)>, new: (f64, f64)) -> bool {
    old.is_none_or(|(width, height)| (width - new.0).abs() > 0.5 || (height - new.1).abs() > 0.5)
}

/// The picture's inline size at a zoom level over a fitted size.
fn image_style(level: Option<u32>, fitted: Option<(f64, f64)>) -> String {
    let scaled = |(width, height): (f64, f64), level: u32| {
        let factor = f64::from(level) / f64::from(FIT_ZOOM);
        (width * factor, height * factor)
    };
    let size = match (level, fitted) {
        (Some(level), Some(fitted)) => Some(scaled(fitted, level)),
        (None, fitted) => fitted,
        (Some(_), None) => {
            return "width: auto; max-width: none; max-height: none;".to_string();
        }
    };
    size.map(|(width, height)| {
        format!("width: {width}px; height: {height}px; max-width: none; max-height: none;")
    })
    .unwrap_or_default()
}

/// The smallest and largest zoom a pinch asks for, as scales (1 is fitted).
const LEVEL_BOUNDS: (f64, f64) = (MIN_ZOOM as f64 / 100.0, MAX_ZOOM as f64 / 100.0);

/// The zoom `level` (`None` is fitted) as the transform a gesture starts
/// from: only its scale matters, since the stage pans by scrolling.
fn at_level(level: Option<u32>) -> ViewportTransform {
    ViewportTransform {
        x: 0.0,
        y: 0.0,
        scale: f64::from(level.unwrap_or(FIT_ZOOM)) / f64::from(FIT_ZOOM),
    }
}

/// The zoom level a gesture's scale asks for, a percentage of the fit.
fn level_of(view: ViewportTransform) -> u32 {
    ((view.scale * f64::from(FIT_ZOOM)).round() as u32).clamp(MIN_ZOOM, MAX_ZOOM)
}

/// The stage's classes: zoomed, overflowing on an axis, being dragged.
fn stage_class(
    level: Option<u32>,
    (overflow_x, overflow_y): (bool, bool),
    dragging: bool,
) -> String {
    let flags = [
        (level.is_some_and(|level| level > FIT_ZOOM), " is-zoomed"),
        (overflow_x, " is-overflow-x"),
        (overflow_y, " is-overflow-y"),
        (dragging, " is-dragging"),
    ];
    flags.iter().filter(|(on, _)| *on).fold(
        "media-viewer-stage is-image".to_string(),
        |class, (_, flag)| class + flag,
    )
}

/// Fits the picture to the stage, the zoom baseline.
fn use_fit(zoom: StageZoom, stage_id: String) -> Callback<()> {
    let StageZoom {
        mut level,
        mut fitted,
        mut overflow,
        ..
    } = zoom;
    use_callback(move |()| {
        let stage_id = stage_id.clone();
        spawn(async move {
            let Ok(value) = STAGE.call("fit", &[json!(stage_id)]).await else {
                return;
            };
            if let (Some(width), Some(height)) = (number_at(&value, 0), number_at(&value, 1)) {
                fitted.set(Some((width, height)));
                level.set(None);
                overflow.set((false, false));
            }
        });
    })
}

/// Zooms to a level around an anchor. Size and scroll move in one WebView
/// operation, then Rust adopts that already-visible state, which prevents an
/// intermediate displaced frame.
fn use_apply_zoom(zoom: StageZoom, stage_id: String) -> Callback<(u32, ZoomAnchor)> {
    let StageZoom {
        mut level,
        fitted,
        mut overflow,
        mut wheeling,
    } = zoom;
    use_callback(move |(target, anchor): (u32, ZoomAnchor)| {
        let by_wheel = matches!(anchor, ZoomAnchor::Pointer(_, _));
        if by_wheel && wheeling() {
            return;
        }
        let Some((fit_width, fit_height)) = fitted() else {
            return;
        };
        wheeling.set(by_wheel);
        let factor = f64::from(target) / f64::from(FIT_ZOOM);
        let (pointer_x, pointer_y, center) = match anchor {
            ZoomAnchor::Center => (None, None, true),
            ZoomAnchor::Pointer(x, y) => (Some(x), Some(y), false),
        };
        let request = json!({
            "pointerX": pointer_x,
            "pointerY": pointer_y,
            "width": fit_width * factor,
            "height": fit_height * factor,
            "zoomed": target > FIT_ZOOM,
            "center": center,
        });
        let stage_id = stage_id.clone();
        spawn(async move {
            if let Ok(value) = STAGE.call("zoom", &[json!(stage_id), request]).await {
                let axis = |index: usize| value.get(index).and_then(serde_json::Value::as_bool);
                overflow.set((axis(0).unwrap_or(false), axis(1).unwrap_or(false)));
            }
            level.set(Some(target));
            wheeling.set(false);
        });
    })
}

/// Measures the fitted size once the picture has decoded, and again whenever
/// the stage renders, so a resized window refits it.
fn use_measure(zoom: StageZoom, stage_id: String, image_id: String) {
    let mut fitted = zoom.fitted;
    use_effect(move || {
        let (stage_id, image_id) = (stage_id.clone(), image_id.clone());
        spawn(async move {
            let Ok(value) = STAGE
                .call("measure", &[json!(stage_id), json!(image_id)])
                .await
            else {
                return;
            };
            let natural = number_at(&value, 0).zip(number_at(&value, 1));
            let space = number_at(&value, 2).zip(number_at(&value, 3));
            let Some(new) = natural
                .zip(space)
                .and_then(|(natural, space)| fitted_in(natural, space))
            else {
                return;
            };
            if moved(fitted(), new) {
                fitted.set(Some(new));
            }
        });
    });
}

/// The viewer's stage: the zoom controls, then the picture fitted to the
/// space, zoomed by the wheel and the controls and dragged when it overflows.
///
/// `stage_key` distinguishes the stage's elements in the page; a caller
/// showing another picture gives the component another `key`, which starts
/// it fitted again. `children` sit between the controls and the stage,
/// `overlays` over the picture in its own frame — positioned in percentages
/// of it — and `controls` after the zoom buttons. Without a picture the
/// stage shows `fallback`, and no controls.
#[component]
pub(crate) fn MediaStage(
    stage_key: String,
    picture: Option<StagePicture>,
    #[props(default = VNode::empty())] overlays: Element,
    #[props(default = VNode::empty())] controls: Element,
    #[props(default = VNode::empty())] fallback: Element,
    #[props(default)] children: Element,
    on_picture_error: EventHandler<()>,
) -> Element {
    let zoom = StageZoom {
        level: use_signal(|| None),
        fitted: use_signal(|| None),
        overflow: use_signal(|| (false, false)),
        wheeling: use_signal(|| false),
    };
    // What the move listeners read: never rendered from, so a move
    // re-renders nothing but the stage's own class and size.
    let mut gesture = use_signal(|| None::<Gesture>);
    // Whether a pointer is down: what the listeners are mounted for.
    let mut dragging = use_signal(|| false);
    // Where the gesture's point was at its last move, in client coordinates.
    let mut held_at = use_signal(|| (0.0_f64, 0.0_f64));
    let stage_id = format!("media-viewer-stage-{stage_key}");
    let image_id = format!("media-viewer-image-{stage_key}");
    let fit = use_fit(zoom, stage_id.clone());
    let apply_zoom = use_apply_zoom(zoom, stage_id.clone());
    use_measure(zoom, stage_id.clone(), image_id.clone());
    let is_picture = picture.is_some();
    let wheel_id = stage_id.clone();
    let drag_id = stage_id.clone();
    // A pointer is gone: lifted, cancelled, left the stage or lost its
    // capture. The ones that remain carry on from the zoom as it is.
    let mut release = move |id: i32| {
        let view = at_level(*zoom.level.peek());
        let over = match gesture.write().as_mut() {
            Some(held) => {
                held.leave(id, view);
                if let Some(centre) = held.centre() {
                    held_at.set(centre);
                }
                held.is_over()
            }
            None => return,
        };
        if over {
            gesture.set(None);
            dragging.set(false);
        }
    };
    // Moves are listened to only while the picture is dragged, and the wheel
    // through the page's own listener: either, mounted for the viewer's
    // whole life, would hand every move and turn in the window to Rust
    // (docs/ui-common.md §6.5).
    let drag_moves = crate::listeners::while_active(dragging(), || {
        vec![
            dioxus::html::events::onpointermove(move |event: Event<PointerData>| {
                let point = event.client_coordinates();
                let (centre, level) = {
                    let mut slot = gesture.write();
                    let Some(held) = slot.as_mut() else {
                        return;
                    };
                    if !held.moved(event.pointer_id(), point.x, point.y) {
                        return;
                    }
                    let Some(centre) = held.centre() else {
                        return;
                    };
                    // Only two pointers zoom: a wheel step during a drag stands.
                    let level = held
                        .is_pinching()
                        .then(|| level_of(held.view((0.0, 0.0), LEVEL_BOUNDS)));
                    (centre, level)
                };
                // The picture follows the fingers' midpoint, then a pinch
                // zooms about it.
                let (from_x, from_y) = *held_at.peek();
                held_at.set(centre);
                if centre != (from_x, from_y) {
                    let _ = STAGE.call(
                        "drag",
                        &[
                            json!(drag_id),
                            json!(centre.0 - from_x),
                            json!(centre.1 - from_y),
                        ],
                    );
                }
                if let Some(level) =
                    level.filter(|level| *level != zoom.level.peek().unwrap_or(FIT_ZOOM))
                {
                    apply_zoom.call((level, ZoomAnchor::Pointer(centre.0, centre.1)));
                }
            }),
            dioxus::html::events::onpointerup(move |event: Event<PointerData>| {
                release(event.pointer_id());
            }),
            dioxus::html::events::onpointercancel(move |event: Event<PointerData>| {
                release(event.pointer_id());
            }),
            dioxus::html::events::onlostpointercapture(move |event: Event<PointerData>| {
                release(event.pointer_id());
            }),
        ]
    });

    rsx! {
        if is_picture {
            ZoomControls {
                can_zoom_in: (zoom.fitted)().is_some() && (zoom.level)().is_none_or(|z| z < MAX_ZOOM),
                can_zoom_out: (zoom.fitted)().is_some() && (zoom.level)().is_none_or(|z| z > MIN_ZOOM),
                on_zoom_in: move |()| apply_zoom.call((zoom_in((zoom.level)()), ZoomAnchor::Center)),
                on_fit: move |()| fit.call(()),
                on_zoom_out: move |()| apply_zoom.call((zoom_out((zoom.level)()), ZoomAnchor::Center)),
                {controls}
            }
        }
        {children}
        div {
            class: "gesture-listeners",
            ..drag_moves,
            div {
                id: "{stage_id}",
                class: stage_class((zoom.level)(), (zoom.overflow)(), dragging()),
                onmounted: move |_| {
                    let id = wheel_id.clone();
                    async move {
                        crate::listeners::forward_wheel(&id, true, |turn| {
                            let current = *zoom.level.peek();
                            let next = if turn.delta_y > 0.0 { zoom_out(current) } else { zoom_in(current) };
                            apply_zoom.call((next, ZoomAnchor::Pointer(turn.client_x, turn.client_y)));
                        })
                        .await;
                    }
                },
                onpointerdown: move |event: Event<PointerData>| {
                    if !is_picture {
                        return;
                    }
                    event.prevent_default();
                    let point = event.client_coordinates();
                    let contact = Contact {
                        id: event.pointer_id(),
                        x: point.x,
                        y: point.y,
                    };
                    let view = at_level(*zoom.level.peek());
                    let mut slot = gesture.write();
                    match slot.as_mut() {
                        // A second finger: the pinch starts from the zoom as it is.
                        Some(held) => {
                            held.join(contact, view);
                            if let Some(centre) = held.centre() {
                                held_at.set(centre);
                            }
                        }
                        None => {
                            *slot = Some(Gesture::begin(contact, view));
                            drop(slot);
                            held_at.set((point.x, point.y));
                            dragging.set(true);
                        }
                    }
                },
                ondragstart: move |event| event.prevent_default(),
                onpointerleave: move |event: Event<PointerData>| release(event.pointer_id()),
                match picture {
                    Some(picture) => rsx! {
                        div { class: "media-viewer-image-frame",
                            img {
                                id: "{image_id}",
                                class: "media-viewer-image media-viewer-static-image",
                                src: "{picture.url}",
                                alt: "{picture.alt}",
                                "referrerpolicy": "no-referrer",
                                draggable: "false",
                                style: image_style((zoom.level)(), (zoom.fitted)()),
                                onload: move |_| fit.call(()),
                                onerror: move |_| on_picture_error.call(()),
                            }
                            {overlays}
                        }
                    },
                    None => fallback,
                }
            }
        }
    }
}

/// The viewer's zoom buttons — in, fit, out — then `children`. One row for
/// every document the viewer draws: a picture on the stage and a PDF zoom
/// alike, each saying what a step means for it. They use the tree sidebar's
/// visual language so they remain compact beside a large scan.
#[component]
pub(crate) fn ZoomControls(
    can_zoom_in: bool,
    can_zoom_out: bool,
    on_zoom_in: EventHandler<()>,
    on_fit: EventHandler<()>,
    on_zoom_out: EventHandler<()>,
    children: Element,
) -> Element {
    let i18n = use_i18n();
    rsx! {
        div { class: "media-viewer-controls",
            button {
                class: "isb-btn",
                r#type: "button",
                title: i18n.t("media.zoom_in"),
                disabled: !can_zoom_in,
                onclick: move |_| on_zoom_in.call(()),
                svg {
                    width: "16", height: "16", fill: "none", "viewBox": "0 0 24 24",
                    stroke: "currentColor", "strokeWidth": "2",
                    circle { cx: "11", cy: "11", r: "8" }
                    line { x1: "21", y1: "21", x2: "16.65", y2: "16.65" }
                    line { x1: "11", y1: "8", x2: "11", y2: "14" }
                    line { x1: "8", y1: "11", x2: "14", y2: "11" }
                }
            }
            button {
                class: "isb-btn",
                r#type: "button",
                title: i18n.t("media.zoom_fit"),
                onclick: move |_| on_fit.call(()),
                svg {
                    width: "16", height: "16", fill: "none", "viewBox": "0 0 24 24",
                    stroke: "currentColor", "strokeWidth": "2",
                    path { d: "M3 8V5a2 2 0 0 1 2-2h3" }
                    path { d: "M16 3h3a2 2 0 0 1 2 2v3" }
                    path { d: "M21 16v3a2 2 0 0 1-2 2h-3" }
                    path { d: "M8 21H5a2 2 0 0 1-2-2v-3" }
                }
            }
            button {
                class: "isb-btn",
                r#type: "button",
                title: i18n.t("media.zoom_out"),
                disabled: !can_zoom_out,
                onclick: move |_| on_zoom_out.call(()),
                svg {
                    width: "16", height: "16", fill: "none", "viewBox": "0 0 24 24",
                    stroke: "currentColor", "strokeWidth": "2",
                    circle { cx: "11", cy: "11", r: "8" }
                    line { x1: "21", y1: "21", x2: "16.65", y2: "16.65" }
                    line { x1: "8", y1: "11", x2: "14", y2: "11" }
                }
            }
            {children}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_fits_its_stage_and_zooms_from_there() {
        assert_eq!(
            fitted_in((2000.0, 1000.0), (1000.0, 1000.0)),
            Some((1000.0, 500.0))
        );
        assert_eq!(fitted_in((0.0, 1000.0), (1000.0, 1000.0)), None);
        assert!(moved(None, (1.0, 1.0)));
        assert!(!moved(Some((1.0, 1.0)), (1.2, 1.0)));
        assert_eq!(
            image_style(Some(200), Some((100.0, 50.0))),
            "width: 200px; height: 100px; max-width: none; max-height: none;"
        );
        assert_eq!(image_style(None, None), "");
        assert_eq!(
            stage_class(Some(150), (true, false), true),
            "media-viewer-stage is-image is-zoomed is-overflow-x is-dragging"
        );
        assert_eq!(
            stage_class(None, (false, false), false),
            "media-viewer-stage is-image"
        );
    }

    #[test]
    fn a_pinch_asks_for_a_level_in_percent_of_the_fit() {
        assert_eq!(level_of(at_level(None)), 100);
        assert_eq!(level_of(at_level(Some(250))), 250);
        let scaled = |scale| {
            level_of(ViewportTransform {
                scale,
                ..at_level(None)
            })
        };
        assert_eq!(scaled(1.5), 150);
        assert_eq!(scaled(0.01), MIN_ZOOM);
        assert_eq!(scaled(1000.0), MAX_ZOOM);
    }

    #[test]
    fn zooming_in_and_out_stays_within_its_bounds() {
        // Match the pedigree's 1.2 factor around the fitted size.
        assert_eq!(zoom_in(None), 120);
        assert_eq!(zoom_out(None), 83);
        assert_eq!(zoom_in(Some(120)), 144);
        assert_eq!(zoom_out(Some(144)), 120);
        assert_eq!(zoom_in(Some(MAX_ZOOM)), MAX_ZOOM);
        assert_eq!(zoom_out(Some(MIN_ZOOM)), MIN_ZOOM);
        // No overflow at the ceiling, whatever it is set to.
        assert_eq!(zoom_in(Some(u32::MAX)), MAX_ZOOM);
    }

    #[test]
    fn zooming_reaches_far_enough_to_read_a_corner_of_a_scan() {
        // The reason to zoom a register is one word of secretary hand.
        let mut level = zoom_in(None);
        for _ in 0..40 {
            level = zoom_in(Some(level));
        }
        assert_eq!(level, MAX_ZOOM);
        const { assert!(MAX_ZOOM >= 400) };
    }
}
