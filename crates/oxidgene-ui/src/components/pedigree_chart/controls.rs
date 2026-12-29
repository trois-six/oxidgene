//! How the reader moves about a pedigree: the depth, zoom and fit tools of
//! the sidebar, dragging and wheel-zooming the canvas, and the saved view
//! every move updates.

use dioxus::prelude::*;
use uuid::Uuid;

use super::event_panel::EVENT_PANEL_AUTO_COLLAPSE_WIDTH;
use super::{
    FitTarget, PedigreeView, PedigreeViewState, PedigreeZoomValue, ViewStateCache, ViewportRect,
    ViewportTransform, ZOOM_FACTOR, fit_transform, measured, zoom_about, zoom_bounds, zoom_step,
};
use crate::browser::Module;
use crate::components::context_menu::opens_menu;
use crate::gesture::{Contact, Gesture};
use crate::i18n::use_i18n;

/// Where the chart saves its view, and what it saves: the pan and zoom of a
/// root and the depths drawn around it.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct ViewSaver {
    pub cache: ViewStateCache,
    pub tree_id: Option<Uuid>,
    pub root: Uuid,
    pub transform: Signal<ViewportTransform>,
    pub ancestor_levels: Signal<usize>,
    pub descendant_levels: Signal<usize>,
}

impl ViewSaver {
    /// Persist a settled view without making the chart render subscribe to
    /// the rapidly changing pan and zoom signals.
    pub fn save(self) {
        let Some(tree_id) = self.tree_id else {
            return;
        };
        let transform = (self.transform)();
        self.cache.save(PedigreeViewState {
            tree_id,
            offset_x: transform.x,
            offset_y: transform.y,
            scale: transform.scale,
            ancestor_levels: (self.ancestor_levels)(),
            descendant_levels: (self.descendant_levels)(),
            selected_root: Some(self.root),
        });
    }

    /// Frames `target` in the canvas as last measured, at once: a chart that
    /// jumps is drawn where it goes from its first frame.
    pub fn jump(mut self, viewport_rect: Signal<ViewportRect>, target: FitTarget) {
        self.transform
            .set(fit_transform(*viewport_rect.peek(), target));
    }

    /// Frames `target` in the canvas as it is now, measured beside the
    /// events panel drawn collapsed or open as `panel_collapsed` says, and
    /// saves the view. A chart that has `jumped` moves again only if the
    /// canvas changed since it was last measured.
    pub async fn fit(
        mut self,
        mut viewport_rect: Signal<ViewportRect>,
        target: FitTarget,
        panel_collapsed: bool,
        jumped: bool,
    ) {
        if let Some(rect) = measured(panel_collapsed).await {
            let moved = *viewport_rect.peek() != rect;
            if moved {
                viewport_rect.set(rect);
            }
            if moved || !jumped {
                self.transform.set(fit_transform(rect, target));
            }
        }
        self.save();
    }
}

/// The sidebar's depth, zoom and fit tools.
#[component]
pub(super) fn PedigreeTools(
    view: PedigreeView,
    saver: ViewSaver,
    viewport_rect: Signal<ViewportRect>,
    /// Whether moves animate: a button's move does, after a drag or a wheel
    /// turned it off.
    mut animating: Signal<bool>,
    max_zoom: f64,
    fit_target: FitTarget,
    panel_collapsed: Signal<bool>,
) -> Element {
    let i18n = use_i18n();
    let mut zoom = move |factor: f64| {
        let transform = saver.transform;
        animating.set(true);
        // A button has no cursor to anchor to, so it holds the middle of the
        // viewport still.
        if let Some(new_scale) = zoom_step(transform().scale, factor, max_zoom) {
            zoom_about(transform, viewport_rect().center(), new_scale);
            saver.save();
        }
    };
    rsx! {
        DepthPopover {
            view,
            ancestor_levels: saver.ancestor_levels,
            descendant_levels: saver.descendant_levels,
        }
        div { class: "isb-hr" }
        button {
            class: "isb-btn",
            title: "{i18n.t(\"pedigree.zoom_in\")}",
            "aria-label": "{i18n.t(\"pedigree.zoom_in\")}",
            onclick: move |_| zoom(ZOOM_FACTOR),
            svg {
                width: "16",
                height: "16",
                fill: "none",
                "viewBox": "0 0 24 24",
                stroke: "currentColor",
                "strokeWidth": "2",
                circle { cx: "11", cy: "11", r: "8" }
                line { x1: "21", y1: "21", x2: "16.65", y2: "16.65" }
                line { x1: "11", y1: "8", x2: "11", y2: "14" }
                line { x1: "8", y1: "11", x2: "14", y2: "11" }
            }
        }
        button {
            class: "isb-btn",
            title: "{i18n.t(\"pedigree.zoom_out\")}",
            "aria-label": "{i18n.t(\"pedigree.zoom_out\")}",
            onclick: move |_| zoom(1.0 / ZOOM_FACTOR),
            svg {
                width: "16",
                height: "16",
                fill: "none",
                "viewBox": "0 0 24 24",
                stroke: "currentColor",
                "strokeWidth": "2",
                circle { cx: "11", cy: "11", r: "8" }
                line { x1: "21", y1: "21", x2: "16.65", y2: "16.65" }
                line { x1: "8", y1: "11", x2: "14", y2: "11" }
            }
        }
        PedigreeZoomValue { transform: saver.transform }
        button {
            class: "isb-btn",
            title: "{i18n.t(\"pedigree.fit_screen\")}",
            "aria-label": "{i18n.t(\"pedigree.fit_screen\")}",
            onclick: move |_| {
                animating.set(true);
                spawn(async move {
                    saver
                        .fit(viewport_rect, fit_target, *panel_collapsed.peek(), false)
                        .await;
                });
            },
            svg {
                width: "16",
                height: "16",
                fill: "none",
                "viewBox": "0 0 24 24",
                stroke: "currentColor",
                "strokeWidth": "2",
                // Maximize/fit-screen icon (four corners)
                path { d: "M3 8V5a2 2 0 0 1 2-2h3" }
                path { d: "M16 3h3a2 2 0 0 1 2 2v3" }
                path { d: "M21 16v3a2 2 0 0 1-2 2h-3" }
                path { d: "M8 21H5a2 2 0 0 1-2-2v-3" }
            }
        }
        div { class: "isb-hr" }
    }
}

/// The depth button and the popover it opens on hover, with a row per
/// direction the view draws.
#[component]
fn DepthPopover(
    view: PedigreeView,
    ancestor_levels: Signal<usize>,
    descendant_levels: Signal<usize>,
) -> Element {
    let i18n = use_i18n();
    let mut open = use_signal(|| false);
    let mut hover_generation = use_signal(|| 0u32);
    rsx! {
        div {
            class: "isb-depth-wrap",
            onmouseenter: move |_| {
                // Bump generation to cancel any pending close task.
                hover_generation += 1;
                open.set(true);
            },
            onmouseleave: move |_| {
                // Close after 200ms unless mouse re-enters (generation changes).
                let leave_generation = hover_generation();
                spawn(async move {
                    crate::utils::sleep_ms(200).await;
                    if hover_generation() == leave_generation {
                        open.set(false);
                    }
                });
            },
            button {
                class: "isb-btn",
                title: "{i18n.t(\"pedigree.depth\")}",
                "aria-label": "{i18n.t(\"pedigree.depth\")}",
                svg {
                    width: "16",
                    height: "16",
                    fill: "none",
                    "viewBox": "0 0 24 24",
                    stroke: "currentColor",
                    "strokeWidth": "2",
                    // Layers/depth icon
                    path { d: "M12 2 2 7l10 5 10-5-10-5z" }
                    path { d: "M2 17l10 5 10-5" }
                    path { d: "M2 12l10 5 10-5" }
                }
            }
            if open() {
                div { class: "pedigree-depth-popover",
                    // A view drawing descendants only has no ancestor depth to
                    // set, and one drawing ancestors only no descendant depth.
                    if view.shows_ancestors() {
                        DepthRow { arrow: "\u{2191}", levels: ancestor_levels }
                    }
                    if view.shows_descendants() {
                        DepthRow { arrow: "\u{2193}", levels: descendant_levels }
                    }
                }
            }
        }
    }
}

/// The deepest a pedigree draws, either way.
const MAX_LEVELS: usize = 10;

/// One direction's depth, between none and [`MAX_LEVELS`].
#[component]
fn DepthRow(arrow: &'static str, levels: Signal<usize>) -> Element {
    rsx! {
        div { class: "pedigree-depth-row",
            span { class: "pedigree-depth-arrow", "{arrow}" }
            button {
                class: "pedigree-depth-btn",
                onclick: move |_| {
                    if levels() > 0 {
                        levels -= 1;
                    }
                },
                "\u{2212}" // −
            }
            span { class: "pedigree-depth-val", "{levels()}" }
            button {
                class: "pedigree-depth-btn",
                onclick: move |_| {
                    if levels() < MAX_LEVELS {
                        levels += 1;
                    }
                },
                "+"
            }
        }
    }
}

/// After a window resize: collapses the events panel if the window just
/// became too narrow for it, waits for it to move, and asks for a fit.
pub(super) async fn refit_after_resize(
    mut last_viewport_width: Signal<f64>,
    mut panel_collapsed: Signal<bool>,
    mut needs_fit: Signal<bool>,
) {
    let width = crate::browser::page::window_width().await;
    if let Some(width) = width {
        let narrowed = last_viewport_width() > EVENT_PANEL_AUTO_COLLAPSE_WIDTH
            && width <= EVENT_PANEL_AUTO_COLLAPSE_WIDTH;
        let panel_changed = narrowed && !panel_collapsed();
        if panel_changed {
            panel_collapsed.set(true);
        }
        last_viewport_width.set(width);
        if panel_changed {
            super::event_panel::wait_for_transition().await;
        }
    }
    needs_fit.set(true);
}

/// Counts a step of the chart's touch, so that a long press under way ends.
fn bump_press(mut press: Signal<u32>) {
    let next = *press.peek() + 1;
    press.set(next);
}

/// The canvas the reader drags to pan, pinches to zoom and wheels to zoom
/// about the cursor.
///
/// One pointer pans the canvas and two pan and zoom it about their midpoint
/// ([`Gesture`]); the browser leaves every touch to the chart
/// (`touch-action: none`), and a touch it cancels anyway ends the gesture.
/// The move, release and cancel listeners exist only while a pointer is down,
/// and the wheel is read by the page's own listener, so the chart holds the
/// window up for no pointer move or wheel turn it does not use (see
/// [`crate::listeners`]).
#[component]
pub(super) fn PanZoomViewport(
    class: String,
    saver: ViewSaver,
    viewport_rect: Signal<ViewportRect>,
    animating: Signal<bool>,
    max_zoom: f64,
    /// The long-press counter of the chart's elements: a drag or a second
    /// finger cancels a long press that a touch on an element has started, so
    /// the pan wins.
    press: Signal<u32>,
    /// Asked by the context-menu key or Shift+F10 while the canvas has focus.
    menu_key: EventHandler<()>,
    children: Element,
) -> Element {
    // What the move listeners read: never rendered from, so a move re-renders
    // nothing but the chart's transform.
    let mut gesture = use_signal(|| None::<Gesture>);
    // Whether a pointer is down: what the listeners are mounted for.
    let mut active = use_signal(|| false);
    let mut transform = saver.transform;
    // A pointer is gone: lifted, cancelled, left the canvas or lost its
    // capture. The ones that remain carry on from the view as it is.
    let mut release = move |id: i32| {
        let view = *transform.peek();
        let over = match gesture.write().as_mut() {
            Some(held) => {
                held.leave(id, view);
                held.is_over()
            }
            None => return,
        };
        if over {
            gesture.set(None);
            active.set(false);
            saver.save();
        }
    };
    let id = crate::listeners::use_element_id("pan-zoom");
    let wheel_id = id.clone();
    let dragging = crate::listeners::while_active(active(), || {
        vec![
            dioxus::html::events::onpointermove(move |evt: Event<PointerData>| {
                let coords = evt.client_coordinates();
                let rect = *viewport_rect.peek();
                let view = {
                    let mut slot = gesture.write();
                    let Some(held) = slot.as_mut() else {
                        return;
                    };
                    if !held.moved(evt.pointer_id(), coords.x, coords.y) {
                        return;
                    }
                    if held.is_travelling() {
                        bump_press(press);
                    }
                    held.view((rect.page_x, rect.page_y), zoom_bounds(max_zoom))
                };
                transform.set(view);
            }),
            dioxus::html::events::onpointerup(move |evt: Event<PointerData>| {
                bump_press(press);
                release(evt.pointer_id());
            }),
            dioxus::html::events::onpointercancel(move |evt: Event<PointerData>| {
                bump_press(press);
                release(evt.pointer_id());
            }),
            dioxus::html::events::onlostpointercapture(move |evt: Event<PointerData>| {
                release(evt.pointer_id());
            }),
        ]
    });
    rsx! {
        div {
            class: "gesture-listeners",
            ..dragging,
            div {
                id,
                class,
                // Focusable, so that the keyboard reaches the chart's menu key.
                tabindex: "0",
                // menu-guard: delegates to the focus person's ⋮ trigger, which the menu key clicks.
                onkeydown: move |evt: Event<KeyboardData>| {
                    if opens_menu(&evt) {
                        evt.prevent_default();
                        evt.stop_propagation();
                        menu_key.call(());
                    }
                },
                onmounted: move |_| {
                    let id = wheel_id.clone();
                    async move {
                        attach_chart_keys(&id);
                        crate::listeners::forward_wheel(&id, false, |turn| {
                            wheel_zoom(turn, saver, viewport_rect, animating, max_zoom);
                        })
                        .await;
                    }
                },
                onpointerdown: move |evt: Event<PointerData>| {
                    // Direct manipulation tracks the pointer 1:1 — the CSS
                    // transition is only for programmatic jumps (fit/center).
                    animating.set(false);
                    let coords = evt.client_coordinates();
                    let contact = Contact {
                        id: evt.pointer_id(),
                        x: coords.x,
                        y: coords.y,
                    };
                    let view = *transform.peek();
                    let mut slot = gesture.write();
                    if let Some(held) = slot.as_mut() {
                        // A second finger: the touch is no press any more.
                        held.join(contact, view);
                        drop(slot);
                        bump_press(press);
                    } else {
                        *slot = Some(Gesture::begin(contact, view));
                        drop(slot);
                        active.set(true);
                    }
                },
                onpointerleave: move |evt: Event<PointerData>| {
                    bump_press(press);
                    release(evt.pointer_id());
                },
                {children}
            }
        }
    }
}

/// The arrow keys' travel between the chart's elements, read by the page's
/// own listener on the canvas `id` (docs/ui-common.md §5).
const CHART_KEYS: Module = Module::new("oxidgeneChartKeys", include_str!("chart_keys.js"));

fn attach_chart_keys(id: &str) {
    let _ = CHART_KEYS.call("attach", &[serde_json::json!(id)]);
}

/// Zooms a step about the cursor, in or out as the wheel turns.
fn wheel_zoom(
    turn: crate::listeners::WheelTurn,
    saver: ViewSaver,
    viewport_rect: Signal<ViewportRect>,
    mut animating: Signal<bool>,
    max_zoom: f64,
) {
    let delta_y = turn.delta_y;
    let factor = if delta_y > 0.0 { 0.9 } else { 1.0 / 0.9 };
    let Some(new_scale) = zoom_step((saver.transform)().scale, factor, max_zoom) else {
        return;
    };
    // Same reasoning as a drag: a wheel gesture is a stream of many small
    // updates, each of which must land instantly or they visibly fight the
    // CSS transition and the zoom feels laggy. Reading the cached viewport
    // rect (refreshed on each fit) instead of an async DOM query per tick
    // keeps this handler fully synchronous, so there is no round-trip
    // latency and no risk of updates applying out of order.
    animating.set(false);
    let rect = viewport_rect();
    // The wheel holds the point under the cursor still.
    let anchor = (turn.client_x - rect.page_x, turn.client_y - rect.page_y);
    zoom_about(saver.transform, anchor, new_scale);
    saver.save();
}
