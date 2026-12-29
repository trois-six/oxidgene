//! Vertical bidirectional pedigree chart with pan/zoom, icon sidebar, and event panel.
//!
//! Layout: `.pedigree-outer` (flex row)
//!   -> `.isb` (icon sidebar: depth/zoom controls)
//!   -> `.pedigree-viewport` (pannable/zoomable canvas)
//!   -> `.ev-panel` (selected-person event list)
//!
//! Cards are positioned using the Reingold-Tilford (Buchheim variant) algorithm,
//! connectors are drawn via SVG overlay with Bézier curves.
//!
//! # Modules
//!
//! - `data`: what a chart draws, assembled from a pedigree projection.
//! - `layout`: the pure placement algorithm; `scene`: its flat result and the
//!   cached scene a chart draws from.
//! - `canvas`: the chart's frame while its data loads, and its measure.
//! - `viewport`: pan, zoom and fit; `culling`: drawing only what is in view;
//!   `gesture`: touch gestures.
//! - `cards`, `portrait`, `lifespan`: what one card draws.
//! - `mini`: the miniature pedigree and the view swatches.
//! - `controls`, `event_panel`, `highlight`, `ancestors`, `descent`: the
//!   chart's chrome and what its views share.
//! - `lineage`, `circular`: the horizontal and the circular views.
//! - `geometry_golden_tests`: the whole-chart golden suite.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use chrono::NaiveDate;
use dioxus::prelude::*;
use uuid::Uuid;

use crate::api::CroppedSource;
use crate::browser::Module;
use crate::components::context_menu::{
    ChartMenuButton, LONG_PRESS_MS, click_element, trigger_point,
};
use crate::components::cropped_image::CroppedSvgImage;
use crate::components::pedigree_theme::{
    CardFrame, FrameStroke, LinkSpec, PedigreeMetrics, PedigreeTheme, Point, frame_path, link_path,
};
use crate::components::person_profile::{sort_unions_chronologically, union_sort_date};
use crate::components::tags::{
    Vocabulary, ask_vocabulary, lazy_vocabulary_of, use_lazy_vocabulary,
};
use crate::components::tree_cache::{
    PedigreeViewState, ViewStateCache, use_track_current_person, use_view_state_cache,
};
use crate::components::tree_icon_sidebar::{TreeIconSidebar, TreeSidebarView};
use crate::nav_history::{use_restored_view, use_saved_view};
use crate::permissions::{IfCan, Permission};
use crate::placeholder::Placeholders as _;
use highlight::{
    CardMark, HighlightTool, TagHighlight, card_mark, dim_class, highlight_marks, mark_dot,
    mark_stroke, use_carriers, use_chart_highlight,
};

use oxidgene_core::projection::{Pedigree, PedigreeMemberEvent, ProfileEvent};
use oxidgene_core::types::{
    Event as DomainEvent, FamilyChild, FamilySpouse, Person, PersonName, Place, QualifiedYear,
    TagRef,
};
use oxidgene_core::{ChildType, DateQualifier, EventType, Privacy, Sex, SpouseRole};

use crate::components::pedigree_view::PedigreeView;
use crate::i18n::{DateStyle, I18n, use_i18n};
use crate::prefs::use_pedigree_defaults;
use crate::shared::Shared;

use crate::utils::{escape_xml, truncate_text_to_fit};

mod ancestors;
mod canvas;
mod cards;
mod circular;
mod controls;
mod culling;
mod data;
mod descent;
mod event_panel;
mod highlight;
mod layout;
mod lifespan;
mod lineage;
mod mini;
mod portrait;
mod scene;
mod viewport;

pub use canvas::{ChartCanvas, EmptyChart};
use cards::{CardContext, ChartActions, card_tooltip, gender_stroke, render_pedigree_card};
use culling::{
    Area, CARD_OVERHANG, SceneExtents, ViewportSignals, in_region, path_extent, use_culled_region,
};
pub use data::{AncestorSet, PedigreeData, SharedPedigree};
use layout::{
    CardSource, PersonNode, SosaBadge, TreeNode, build_ascending_tree, build_descending_tree,
    collect_all_nodes, collect_links, get_siblings, layout_tree,
};
use lifespan::fit_lifespan;
pub(crate) use lifespan::{format_lifespan, lifespan_tooltip};
pub use mini::{MiniPedigree, MiniPedigreeProps, PedigreeViewSwatch};
use mini::{MiniPedigreeTooltipValue, MiniTooltip, connector_paths, tooltip_pointer, use_sealed};
pub(crate) use portrait::default_portrait;
use portrait::{CardPortrait, chart_portrait, use_chart_portraits};
pub use portrait::{Portraits, silhouette_png};
use scene::{
    ChartScene, LayoutKey, LayoutNode, PedigreeLayout, PedigreeLayoutOptions, SceneShape,
    SharedLayout, cached_scene, compute_layout,
};
use viewport::{
    FitTarget, PedigreeScene, PedigreeTransform, PedigreeZoomValue, VIEWPORT, VIEWPORT_DEFAULT_W,
    ViewportRect, ViewportTransform, ZOOM_FACTOR, ZOOM_MAX, fit_transform, measured, zoom_about,
    zoom_bounds, zoom_step,
};

#[derive(Props, Clone, PartialEq)]
pub struct PedigreeChartProps {
    pub root_person_id: Uuid,
    pub data: SharedPedigree,
    pub tree_id: String,
    /// The canvas the chart is drawn on, which [`EmptyChart`] measured
    /// while the data loaded.
    pub canvas: ChartCanvas,
    /// SOSA root person ID from tree settings. When set, ancestors of this
    /// person get a small badge indicator on their card.
    #[props(default)]
    pub sosa_root_person_id: Option<Uuid>,
    /// Pre-computed set of ancestor IDs for the SOSA root (from the closure
    /// table). When provided, used instead of traversing the limited pedigree
    /// graph — ensures badges appear even when jumping to distant ancestors.
    #[props(default)]
    pub sosa_ancestor_ids: Option<AncestorSet>,
    /// The portraits the cards and the events panel draw, kept out of `data`
    /// so that their arrival redraws only the pictures (see [`Portraits`]).
    #[props(default)]
    pub portraits: Option<Portraits>,
    /// Incremented by the parent to force re-centering on the root person,
    /// even when `root_person_id` hasn't changed (e.g. navigating back from
    /// the person profile page).
    #[props(default)]
    pub center_gen: u32,
    /// The person whose action menu the page is showing, if any: their trigger
    /// reads as expanded while it is open.
    #[props(default)]
    pub menu_person_id: Option<Uuid>,
    pub on_person_click: EventHandler<(Uuid, f64, f64)>,
    pub on_person_navigate: EventHandler<Uuid>,
    pub on_empty_slot: EventHandler<(Uuid, bool)>,
    /// Called when the user clicks the empty "+" placeholder for a missing
    /// spouse on the descending side (the person needing a spouse).
    pub on_add_spouse_slot: EventHandler<Uuid>,
    #[props(default)]
    pub on_add_person: EventHandler<()>,
    #[props(default)]
    pub on_profile_view: EventHandler<Uuid>,
    /// Opens the couple view on a family.
    #[props(default)]
    pub on_couple_view: EventHandler<Uuid>,
    /// Which theme to draw with, when the caller wants to decide rather than
    /// follow the viewer's preference — a settings preview showing each
    /// option as itself, for instance. `None` means the default theme.
    #[props(default)]
    pub theme: Option<&'static PedigreeTheme>,
}

/// Side of the "⋮" trigger that a selected chart element shows, in its own
/// SVG units.
const CHART_MENU_SIZE: f64 = 28.0;

/// Which half of a layout a card belongs to.
#[derive(Clone, Copy, PartialEq)]
enum CardSide {
    Ascending,
    Descending,
}

/// One card of a [`PedigreeCanvas`].
///
/// A component so that a card that stays in view is skipped, not rebuilt,
/// when the canvas redraws for the cards a pan brings in: its props are the
/// layout handle and a position in it, equal for as long as the layout is.
#[component]
fn PedigreeCard(
    layout: SharedLayout,
    side: CardSide,
    index: usize,
    root_person_id: Uuid,
    actions: ChartActions,
    theme: &'static PedigreeTheme,
) -> Element {
    let i18n = use_i18n();
    let (nodes, prefix) = match side {
        CardSide::Ascending => (&layout.asc_nodes, "an"),
        CardSide::Descending => (&layout.desc_nodes, "dn"),
    };
    // The descending layer draws the root again; the ascending layer owns the
    // root's trigger, so the root has exactly one.
    let actions = match side {
        CardSide::Descending if nodes[index].id == Some(root_person_id) => ChartActions {
            menu: false,
            ..actions
        },
        _ => actions,
    };
    let card = CardContext {
        root_person_id,
        actions,
        empty_slots_open: actions.adds,
        mini_tooltip: None,
        theme,
        i18n,
        second_root: side == CardSide::Descending,
    };
    render_pedigree_card(&nodes[index], prefix, index, &card)
}

/// The cards and connectors of a laid-out pedigree.
///
/// A component of its own so that it redraws only when the layout does. The
/// chart around it re-renders for its toolbar, depth popover, event panel and
/// selection; with the cards drawn inline, each of those rebuilt and diffed
/// every card — around a hundred milliseconds at a thousand of them.
#[component]
fn PedigreeCanvas(
    layout: SharedLayout,
    root_person_id: Uuid,
    actions: ChartActions,
    on_add_spouse_slot: EventHandler<Uuid>,
    theme: &'static PedigreeTheme,
    viewport: ViewportSignals,
) -> Element {
    // A ruled line is drawn as a band with a lighter core, the way an
    // engraver lays one down; a Bézier one stays a single hairline.
    let double_ruled = theme.link_style == crate::components::pedigree_theme::LinkStyle::Ruled;
    // Adapt the descending side's empty "+" slot (missing spouse) onto the
    // dedicated add-spouse callback — the `bool` (father/mother) from
    // `on_empty_slot` doesn't apply here, only the person needing a spouse.
    let desc_empty_slot_adapter =
        use_callback(move |(pid, _): (Uuid, bool)| on_add_spouse_slot.call(pid));
    let desc_actions = ChartActions {
        on_empty_slot: desc_empty_slot_adapter,
        ..actions
    };

    let region = use_culled_region(viewport);
    let extents_cache =
        use_hook(|| Rc::new(RefCell::new(None::<(SharedLayout, Rc<SceneExtents>)>)));
    let extents = {
        let mut cache = extents_cache.borrow_mut();
        match &*cache {
            Some((cached, extents)) if *cached == layout => extents.clone(),
            _ => {
                let extents = Rc::new(SceneExtents::of(&layout, theme));
                *cache = Some((layout.clone(), extents.clone()));
                extents
            }
        }
    };

    rsx! {
        div {
            class: "pedigree-tree",
            style: "position: relative; width: {layout.total_w}px; height: {layout.total_h}px;",

            svg {
                "viewBox": "0 0 {layout.total_w} {layout.total_h}",
                width: "{layout.total_w}",
                height: "{layout.total_h}",
                style: "display: block; overflow: visible;",

                g { transform: "translate({layout.main_tx},{layout.main_ty})",

                // ── Ascending tree ──
                g {
                    {connector_paths(
                        layout.asc_links.iter().enumerate().filter(|(si, _)| in_region(&region, extents.asc_links[*si].as_ref())),
                        "a",
                        double_ruled,
                    )}
                    for ni in (0..layout.asc_nodes.len()).filter(|ni| region.intersects(&extents.asc_cards[*ni])) {
                        PedigreeCard {
                            key: "an-{ni}",
                            layout: layout.clone(),
                            side: CardSide::Ascending,
                            index: ni,
                            root_person_id,
                            actions,
                            theme,
                        }
                    }
                }

                // ── Descending tree ──
                g {
                    transform: "translate({layout.desc_tx},{layout.desc_ty})",
                    {connector_paths(
                        layout.desc_links.iter().enumerate().filter(|(si, _)| in_region(&region, extents.desc_links[*si].as_ref())),
                        "d",
                        double_ruled,
                    )}
                    for ni in (0..layout.desc_nodes.len()).filter(|ni| region.intersects(&extents.desc_cards[*ni])) {
                        PedigreeCard {
                            key: "dn-{ni}",
                            layout: layout.clone(),
                            side: CardSide::Descending,
                            index: ni,
                            root_person_id,
                            actions: desc_actions,
                            theme,
                        }
                    }
                }
                }
            }
        }
    }
}

/// Whether `now` differs from what `previous` holds, recording it if so.
fn changed<T: PartialEq + 'static>(mut previous: Signal<T>, now: T) -> bool {
    if *previous.peek() == now {
        return false;
    }
    previous.set(now);
    true
}

/// The levels actually drawn.
///
/// The requested depth runs ahead of the data: raising it fetches a deeper
/// pedigree, and until that arrives there is nothing more to draw. Laying the
/// old data out at the new depth drew placeholder slots for a generation
/// about to load, redrew every card to do it, and held the request back
/// behind that render.
fn drawn_levels(data: &PedigreeData, ancestors: usize, descendants: usize) -> (usize, usize) {
    (
        data.ancestor_depth_loaded
            .map_or(ancestors, |loaded| ancestors.min(loaded)),
        data.descendant_depth_loaded
            .map_or(descendants, |loaded| descendants.min(loaded)),
    )
}

/// The earliest couple of `person` with a known spouse, which the couple view
/// opens on; none for a person without one.
fn earliest_couple(data: &PedigreeData, person: Uuid) -> Option<Uuid> {
    let mut couples: Vec<(Uuid, Option<NaiveDate>)> = data
        .families_as_spouse
        .get(&person)
        .into_iter()
        .flatten()
        .filter(|fid| {
            data.spouses_by_family
                .get(fid)
                .is_some_and(|spouses| spouses.iter().any(|s| s.person_id != person))
        })
        .map(|fid| {
            let events = data.events_by_family.get(fid).into_iter().flatten();
            (*fid, union_sort_date(events))
        })
        .collect();
    sort_unions_chronologically(&mut couples, |couple| couple.1);
    couples.first().map(|couple| couple.0)
}

#[component]
pub fn PedigreeChart(props: PedigreeChartProps) -> Element {
    let view_cache = use_view_state_cache();
    // The wheels and fans lay their lifespans out with the rest.
    let dates = use_i18n().dates();
    let tid_parsed = props.tree_id.parse::<Uuid>().ok();
    let saved = tid_parsed.and_then(|t| view_cache.get_untracked(t));
    let defaults = use_pedigree_defaults().unwrap_or_default();
    // The saved view of this tree, else the default depths at scale 1.
    let (init_anc, init_desc, init_transform) = saved.as_ref().map_or(
        (
            defaults.ancestor_levels,
            defaults.descendant_levels,
            ViewportTransform {
                x: 0.0,
                y: 0.0,
                scale: 1.0,
            },
        ),
        |s| {
            (
                s.ancestor_levels,
                s.descendant_levels,
                ViewportTransform {
                    x: s.offset_x,
                    y: s.offset_y,
                    scale: s.scale,
                },
            )
        },
    );
    let ancestor_levels = use_signal(move || init_anc);
    let descendant_levels = use_signal(move || init_desc);
    let viewport_transform = use_signal(move || init_transform);
    // Viewport's own page position, cached from each fit measurement so
    // wheel-zoom can convert mouse coordinates without an async round trip
    // on every tick (see `controls::wheel_zoom`).
    let canvas = props.canvas;
    let viewport_rect = use_signal(move || canvas.rect);

    // ── Selected person (drives event panel) ──
    let mut selected_person_id = use_signal(|| props.root_person_id);
    use_track_current_person(tid_parsed, Some(selected_person_id()));
    use_chart_portraits(props.portraits.as_ref());

    // ── Highlighted tag (docs/ui-genealogy-tree.md), kept in the tree page's history entry ──
    let restored_highlight = use_restored_view::<Option<TagHighlight>>().flatten();
    let highlight = use_signal(move || restored_highlight);
    use_saved_view(move || *highlight.read());
    let carriers = use_carriers(tid_parsed, highlight);
    // The tag vocabulary is read when the highlight list opens, or at once
    // when a highlight is restored: its tag's colour and label are needed.
    let vocabulary_requests = use_signal(move || u32::from(restored_highlight.is_some()));
    let vocabulary = use_lazy_vocabulary(tid_parsed, vocabulary_requests);
    let vocabulary_now = lazy_vocabulary_of(vocabulary_requests(), &vocabulary);
    // The marks wait for the vocabulary: until it is read, the tag's colour is
    // unknown, and a fallback colour would show as a flash before the recolour.
    let marks = match &vocabulary_now {
        Vocabulary::Ready(tags) => highlight_marks(highlight(), tags, &carriers.read_unchecked()),
        _ => None,
    };
    let carriers_failed = matches!(&*carriers.read_unchecked(), Some(Err(_)));
    use_chart_highlight(marks);

    // ── Event panel collapse (persisted via localStorage) ──
    let last_viewport_width = use_signal(move || canvas.window_width);
    let panel_collapsed = use_signal(move || canvas.panel_collapsed);

    use_effect(|| {
        let _ = VIEWPORT.call("dragIsNotAClick", &[]);
        let _ = VIEWPORT.call("resizeFit", &[]);
    });

    // ── Disable transition when root changes (avoid flying animation) ──
    let mut animating = use_signal(|| false);
    // Where the lineage view's list of the root's children is open, if it is.
    let mut family_menu = use_signal(|| None::<(f64, f64)>);
    // ── Fit the graph in the viewport on first load and root/depth changes ──
    // Also fit when explicitly requested via center_gen > 0 (e.g. navigation
    // from search results), even when there is saved pan/zoom state.
    let mut needs_fit = use_signal(|| true);
    // Whether that fit jumps (the opening one, or the one after a new root
    // or shape) rather than moves the chart the reader is looking at.
    let mut jumps = use_signal(|| true);
    let saver = controls::ViewSaver {
        cache: view_cache,
        tree_id: tid_parsed,
        root: props.root_person_id,
        transform: viewport_transform,
        ancestor_levels,
        descendant_levels,
    };

    // ── Reset pan/zoom/selection when the root person changes, or when the
    // parent increments center_gen to force re-centering ──
    let prev_root = use_signal(|| props.root_person_id);
    let root_changed = changed(prev_root, props.root_person_id);
    if root_changed {
        selected_person_id.set(props.root_person_id);
    }
    let prev_center_gen = use_signal(|| props.center_gen);
    if changed(prev_center_gen, props.center_gen) || root_changed {
        animating.set(false);
        needs_fit.set(true);
        jumps.set(true);
    }

    // ── Fetch as soon as the requested depth changes ──
    //
    // Recording the new depth is what makes the page ask for the deeper (or
    // shallower) pedigree; it no longer waits for a re-fit, which only runs
    // once there is something new to fit.
    let requested = (ancestor_levels(), descendant_levels());
    let prev_requested = use_signal(|| requested);
    if changed(prev_requested, requested) {
        spawn(async move { saver.save() });
    }

    // ── Force re-centering when the drawn depth, the theme or the view
    // changes ──
    let (anc_now, desc_now) = drawn_levels(&props.data, requested.0, requested.1);
    let preferred = crate::prefs::use_pedigree_theme();
    let theme = props.theme.unwrap_or_else(|| preferred.theme());
    let view = crate::prefs::use_pedigree_view();
    let shape_now = ((anc_now, desc_now), *theme, view);
    let prev_shape = use_signal(|| shape_now);
    if changed(prev_shape, shape_now) {
        animating.set(false);
        needs_fit.set(true);
        jumps.set(true);
    }

    // ── Compute layout, only when something it depends on changes ──
    let layout_cache = use_hook(|| Rc::new(RefCell::new(None::<(LayoutKey, ChartScene)>)));
    let scene = cached_scene(
        &layout_cache,
        &props,
        SceneShape {
            view,
            ancestor_levels: anc_now,
            descendant_levels: desc_now,
            theme,
            dates,
        },
    );
    let max_zoom = scene.max_zoom();
    let fit_target = scene.fit_target(&theme.metrics);

    let press = use_signal(|| 0);
    let actions = ChartActions {
        selected_person_id,
        on_person_navigate: props.on_person_navigate,
        on_person_click: props.on_person_click,
        on_empty_slot: props.on_empty_slot,
        menu: true,
        sealed: use_sealed(&props.data),
        adds: crate::permissions::use_can(Permission::Create),
        menu_open: props.menu_person_id,
        press,
    };
    let viewport = ViewportSignals {
        transform: viewport_transform,
        rect: viewport_rect,
        animating,
    };

    // ── Fit graph in viewport when needed ──
    if needs_fit() {
        needs_fit.set(false);
        let jumped = *jumps.peek();
        if jumped {
            jumps.set(false);
            saver.jump(viewport_rect, fit_target);
        }
        spawn(async move {
            saver
                .fit(viewport_rect, fit_target, *panel_collapsed.peek(), jumped)
                .await;
            // Transitions come back once the fitted transform has been drawn,
            // so that a jump never animates.
            crate::browser::page::frames(2).await;
            animating.set(true);
        });
    }

    rsx! {
        div { class: "pedigree-outer",
            TreeIconSidebar {
                active_view: TreeSidebarView::Pedigree,
                selected_person_id: Some(selected_person_id()),
                couple_family_id: earliest_couple(&props.data, selected_person_id()),
                on_couple_view: props.on_couple_view,
                on_profile_view: move |pid: Option<Uuid>| {
                    if let Some(pid) = pid {
                        props.on_profile_view.call(pid);
                    }
                },
                on_pedigree_view: move |_| {},
                on_add_person: props.on_add_person,
                controls::PedigreeTools {
                    view,
                    saver,
                    viewport_rect,
                    animating,
                    max_zoom,
                    fit_target,
                    panel_collapsed,
                }
                // A Visitor knows no tags: there is nothing to highlight by.
                IfCan { permission: Permission::ReadTags,
                    HighlightTool {
                        highlight,
                        vocabulary: vocabulary_now.clone(),
                        carriers_failed,
                        on_open: move |()| ask_vocabulary(vocabulary_requests, &vocabulary),
                    }
                }
            }

            button {
                class: "pedigree-resize-fit-trigger",
                tabindex: "-1",
                onclick: move |_| {
                    spawn(controls::refit_after_resize(last_viewport_width, panel_collapsed, needs_fit));
                },
            }

            controls::PanZoomViewport {
                class: "pedigree-viewport {theme.viewport_class}",
                saver,
                viewport_rect,
                animating,
                max_zoom,
                press,
                menu_key: move |_| click_element(".chart-menu-button"),
                PedigreeTransform {
                    transform: viewport_transform,
                    animating,
                    PedigreeScene {
                        match scene {
                            ChartScene::Tree(layout) => rsx! {
                                PedigreeCanvas {
                                    layout,
                                    root_person_id: props.root_person_id,
                                    actions,
                                    on_add_spouse_slot: props.on_add_spouse_slot,
                                    theme,
                                    viewport,
                                }
                            },
                            ChartScene::Circular(layout) => rsx! {
                                circular::CircularCanvas { layout, actions, theme, viewport }
                            },
                            ChartScene::Lineage(layout) => rsx! {
                                lineage::LineageCanvas {
                                    layout,
                                    root_person_id: props.root_person_id,
                                    actions,
                                    on_family_menu: move |at| family_menu.set(Some(at)),
                                    theme,
                                    viewport,
                                }
                            },
                        }
                    }
                }
            }

            // The lineage view's list of the root's spouses and children,
            // outside the transformed canvas so it stays where it was opened.
            if let Some((x, y)) = family_menu() {
                lineage::LineageFamilyMenu {
                    data: props.data.clone(),
                    root_person_id: props.root_person_id,
                    x,
                    y,
                    on_pick: move |person: Uuid| {
                        family_menu.set(None);
                        selected_person_id.set(person);
                        props.on_person_navigate.call(person);
                    },
                    on_close: move |_| family_menu.set(None),
                }
            }

            event_panel::EventPanel {
                data: props.data.clone(),
                selected: selected_person_id(),
                tree_id: props.tree_id.clone(),
                collapsed: panel_collapsed,
                needs_fit,
            }
        }
    }
}

#[cfg(test)]
mod geometry_golden_tests;
