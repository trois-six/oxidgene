//! The events panel beside the pedigree: the selected person with the events
//! of their life and of their close family, grouped by year, and the handle
//! that resizes the panel.

use dioxus::prelude::*;
use oxidgene_core::EventType;
use oxidgene_core::types::Event as DomainEvent;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{SharedPedigree, VIEWPORT_DEFAULT_W, chart_portrait, format_lifespan};
use crate::api::CroppedSource;
use crate::browser::Module;
use crate::browser::storage::{self, Area};
use crate::components::cropped_image::CroppedImage;
use crate::components::date_input::format_event_date;
use crate::components::event_icon::EventIcon;
use crate::components::tags::TagBadges;
use crate::i18n::{I18n, use_i18n};

/// The width below which the panel starts collapsed, and collapses by itself.
pub(super) const EVENT_PANEL_AUTO_COLLAPSE_WIDTH: f64 = 600.0;
const EVENT_PANEL_MANUAL_STORAGE_KEY: &str = "oxidgene-ev-panel-manual";
const EVENT_PANEL_RATIO_STORAGE_KEY: &str = "oxidgene-ev-panel-ratio";
/// The panel's width until the reader resizes it (`--evw` in the stylesheet).
const EVENT_PANEL_DEFAULT_WIDTH: f64 = 275.0;
/// Bounds on the panel's rendered width. Kept in sync with the `clamp()` around
/// `--evw` in `styles/`, which enforces them again once a stored ratio is
/// re-applied to a window of a different size.
const EVENT_PANEL_MIN_WIDTH: f64 = 220.0;
const EVENT_PANEL_MAX_WIDTH: f64 = 640.0;
/// Never let the panel eat more than this share of the space left of it, so a
/// width chosen on a wide window stays usable on a narrow one.
const EVENT_PANEL_MAX_RATIO: f64 = 0.45;
const EVENT_PANEL_KEYBOARD_STEP: f64 = 16.0;

/// The events of a life that its family's panel shows too.
const LIFE_EVENTS: [EventType; 4] = [
    EventType::Birth,
    EventType::Death,
    EventType::Baptism,
    EventType::Burial,
];

/// Restores the panel as the reader left it, once: collapsed by hand, or on
/// a screen too narrow for it, and at the width they dragged it to. The
/// returned signal turns true once that is done, so the first fit measures
/// the panel at its restored width.
pub(super) fn use_restored_event_panel(
    mut collapsed: Signal<bool>,
    mut last_viewport_width: Signal<f64>,
) -> Signal<bool> {
    let mut ready = use_signal(|| false);
    use_hook(move || {
        spawn(async move {
            if let Ok(val) = PANEL.call("restore", &[panel_config()]).await {
                let manual_collapsed = val
                    .get(0)
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false);
                let width = val
                    .get(1)
                    .and_then(|value| value.as_f64())
                    .unwrap_or(VIEWPORT_DEFAULT_W);
                last_viewport_width.set(width);
                collapsed.set(manual_collapsed || width <= EVENT_PANEL_AUTO_COLLAPSE_WIDTH);
            }
            let _ = PANEL.call("settle", &[]).await;
            ready.set(true);
        });
    });
    ready
}

/// The events panel's width, restored, dragged and stepped by
/// `event_panel.js`.
const PANEL: Module = Module::new("oxidgeneEventPanel", include_str!("event_panel.js"));

/// The panel's limits and storage keys, which the script is handed with every
/// call.
fn panel_config() -> Value {
    json!({
        "min": EVENT_PANEL_MIN_WIDTH,
        "max": EVENT_PANEL_MAX_WIDTH,
        "ratio": EVENT_PANEL_MAX_RATIO,
        "collapseWidth": EVENT_PANEL_AUTO_COLLAPSE_WIDTH,
        "ratioKey": EVENT_PANEL_RATIO_STORAGE_KEY,
        "manualKey": EVENT_PANEL_MANUAL_STORAGE_KEY,
    })
}

/// Waits for the panel to finish moving, then a frame.
pub(super) async fn wait_for_transition() {
    let _ = PANEL.call("transition", &[]).await;
}

/// The panel, its resize handle when it is open, and its toggle. Toggling it
/// asks the chart for a fit once the panel has finished moving.
#[component]
pub(super) fn EventPanel(
    data: SharedPedigree,
    selected: Uuid,
    tree_id: String,
    collapsed: Signal<bool>,
    needs_fit: Signal<bool>,
) -> Element {
    let i18n = use_i18n();
    rsx! {
        if !collapsed() {
            EventPanelResizeHandle {}
        }
        div {
            class: if collapsed() { "ev-panel ev-panel-collapsed" } else { "ev-panel" },
            button {
                class: "evp-toggle",
                title: if collapsed() { i18n.t("pedigree.events") } else { i18n.t("pedigree.hide_events") },
                onclick: move |_| toggle_panel(collapsed, needs_fit),
                if collapsed() { "\u{203A}" } else { "\u{2039}" }
            }
            if !collapsed() {
                EventPanelBody { data, selected, tree_id }
            }
        }
    }
}

/// Opens or closes the panel, remembering the reader chose it, and refits
/// the chart once the panel has moved.
fn toggle_panel(mut collapsed: Signal<bool>, mut needs_fit: Signal<bool>) {
    let now_collapsed = !collapsed();
    collapsed.set(now_collapsed);
    let state = if now_collapsed { "collapsed" } else { "open" };
    storage::write(Area::Local, EVENT_PANEL_MANUAL_STORAGE_KEY, state);
    spawn(async move {
        wait_for_transition().await;
        needs_fit.set(true);
    });
}

/// The separator the reader drags, or moves with the arrow keys, to resize
/// the panel.
#[component]
fn EventPanelResizeHandle() -> Element {
    let i18n = use_i18n();
    rsx! {
        div {
            class: "evp-resize-handle",
            role: "separator",
            tabindex: "0",
            "aria-orientation": "vertical",
            // The panel's width in pixels; the scripts that resize it keep
            // it current.
            "aria-valuemin": "{EVENT_PANEL_MIN_WIDTH}",
            "aria-valuemax": "{EVENT_PANEL_MAX_WIDTH}",
            "aria-valuenow": "{EVENT_PANEL_DEFAULT_WIDTH}",
            "aria-label": i18n.t("pedigree.resize_events"),
            title: i18n.t("pedigree.resize_events"),
            onpointerdown: move |evt| {
                let _ = PANEL.call("drag", &[panel_config(), json!(evt.client_coordinates().x)]);
            },
            onkeydown: move |evt| {
                let delta = match evt.key() {
                    Key::ArrowLeft => EVENT_PANEL_KEYBOARD_STEP,
                    Key::ArrowRight => -EVENT_PANEL_KEYBOARD_STEP,
                    _ => return,
                };
                evt.prevent_default();
                let _ = PANEL.call("step", &[panel_config(), json!(delta)]);
            },
        }
    }
}

/// The open panel: who is selected, and their events by year.
#[component]
fn EventPanelBody(data: SharedPedigree, selected: Uuid, tree_id: String) -> Element {
    let i18n = use_i18n();
    // The same resolver every other surface uses, so the no-name fallback is
    // the translated one rather than a hardcoded "Unknown".
    let full_name = data.display_name(selected, &i18n);
    let silhouette = CroppedSource::silhouette(data.sex_of(selected));
    let portrait = chart_portrait(selected).unwrap_or_else(|| silhouette.clone());
    // The same lifespan the card draws, rather than the old "n. 1620" / "d.
    // 1691" abbreviations: the panel sits beside the card showing the very
    // same person, and two spellings of one life read as two different facts.
    // The events below keep their own full-text dates.
    // Always the wide form here: this is HTML that wraps, so unlike the card
    // it never has to give up a range's far end.
    let dates = format_lifespan(
        i18n.dates(),
        data.qualified_birth_year(selected),
        data.qualified_death_year(selected),
    );
    let groups = events_by_year(&selected_person_events(&data, selected), &i18n);
    let person_tags = data
        .persons
        .get(&selected)
        .map(|person| person.tags.clone())
        .unwrap_or_default();
    rsx! {
        div { class: "evp-hd", {i18n.t("pedigree.events")} }
        div { class: "evp-person",
            div { class: "evp-av",
                CroppedImage {
                    image: portrait,
                    alt: String::new(),
                    fallback: silhouette,
                }
            }
            div { class: "evp-name",
                strong { "{full_name}" }
                if !dates.is_empty() {
                    span { "{dates}" }
                }
                TagBadges { tree_id: tree_id.clone(), tags: person_tags }
            }
        }
        div { class: "evp-list",
            if groups.is_empty() {
                div { class: "evp-empty", {i18n.t("person_form.no_other_events")} }
            }
            for (gi, (year, events)) in groups.into_iter().enumerate() {
                div { key: "evg-{gi}", class: "ev-year-group",
                    div { class: "ev-year-header", "{year}" }
                    for (ei, event) in events.into_iter().enumerate() {
                        PedigreeEventRow {
                            key: "ev-{gi}-{ei}",
                            data: data.clone(),
                            event,
                            selected,
                            tree_id: tree_id.clone(),
                        }
                    }
                }
            }
        }
    }
}

/// One event of the panel: what, whose when it is a relative's, when and
/// where. Its person's own events and their couples' are marked direct;
/// the rest is family context.
#[component]
fn PedigreeEventRow(
    data: SharedPedigree,
    event: DomainEvent,
    selected: Uuid,
    tree_id: String,
) -> Element {
    let i18n = use_i18n();
    let nav = use_navigator();
    let label = i18n.t(row_label_key(event.event_type));
    let full_label = match event_context(&data, &event, selected, &i18n) {
        Some(context) => format!("{label} ({context})"),
        None => label,
    };
    let date = format_event_date(&i18n, &event);
    let place = event
        .place_id
        .and_then(|pid| data.place_name(pid).map(String::from))
        .or_else(|| event.description.clone())
        .unwrap_or_default();
    let is_direct = event.person_id == Some(selected)
        || event.family_id.is_some_and(|fid| {
            data.families_as_spouse
                .get(&selected)
                .is_some_and(|own| own.contains(&fid))
        });
    let item_class = if is_direct {
        "ev-item ev-item-clickable ev-item-direct"
    } else {
        "ev-item ev-item-clickable"
    };
    rsx! {
        div {
            class: "{item_class}",
            role: "link",
            tabindex: "0",
            onclick: {
                let tree_id = tree_id.clone();
                move |_| {
                    nav.push(crate::router::Route::PersonDetail {
                        tree_id: tree_id.clone(),
                        person_id: selected.to_string(),
                    });
                }
            },
            onkeydown: move |evt: Event<KeyboardData>| {
                crate::utils::on_activation_key(&evt, || {
                    nav.push(crate::router::Route::PersonDetail {
                        tree_id: tree_id.clone(),
                        person_id: selected.to_string(),
                    });
                });
            },
            EventIcon { event_type: event.event_type }
            div { class: "ev-info",
                div { class: "ev-type", "{full_label}" }
                if !date.is_empty() {
                    div { class: "ev-date", "{date}" }
                }
                if !place.is_empty() {
                    div { class: "ev-place", "{place}" }
                }
                if !event.tags.is_empty() {
                    TagBadges { tree_id: tree_id.clone(), tags: event.tags.clone() }
                }
            }
        }
    }
}

/// An event's name in the narrow panel: the marriage formalities by their
/// short names, every other type by its own.
fn row_label_key(event_type: EventType) -> &'static str {
    match event_type {
        EventType::MarriageBann => "event.short.banns",
        EventType::MarriageContract => "event.short.contract",
        EventType::MarriageLicense => "event.short.license",
        EventType::MarriageSettlement => "event.short.settlement",
        other => crate::utils::event_type_label_key(other),
    }
}

/// Whose event it is, when not the selected person's own: the relative's
/// name, or for a couple's event the partner's.
fn event_context(
    data: &SharedPedigree,
    event: &DomainEvent,
    selected: Uuid,
    i18n: &I18n,
) -> Option<String> {
    match (event.person_id, event.family_id) {
        (Some(pid), _) if pid != selected => Some(data.display_name(pid, i18n)),
        // Family event (marriage, divorce…) — show partner name.
        (None, Some(fid)) => data
            .spouses_by_family
            .get(&fid)?
            .iter()
            .find(|s| s.person_id != selected)
            .map(|s| data.display_name(s.person_id, i18n)),
        _ => None,
    }
}

/// The events the panel shows for `selected`, once each, by date: their
/// own; their couples' and the life events of their children; their
/// parents' family's, the deaths and burials of their parents, and the life
/// events of their siblings.
fn selected_person_events(data: &SharedPedigree, selected: Uuid) -> Vec<DomainEvent> {
    let own = |pid: Uuid| data.events_by_person.get(&pid).into_iter().flatten();
    let of_family = |fid: &Uuid| data.events_by_family.get(fid).into_iter().flatten();
    let children = |fid: &Uuid| data.children_by_family.get(fid).into_iter().flatten();
    let life = |e: &&DomainEvent| LIFE_EVENTS.contains(&e.event_type);
    let end = |e: &&DomainEvent| matches!(e.event_type, EventType::Death | EventType::Burial);

    let mut events: Vec<DomainEvent> = own(selected).cloned().collect();
    for fid in data.families_as_spouse.get(&selected).into_iter().flatten() {
        events.extend(of_family(fid).cloned());
        for child in children(fid) {
            events.extend(own(child.person_id).filter(life).cloned());
        }
    }
    for fid in data.families_as_child.get(&selected).into_iter().flatten() {
        events.extend(of_family(fid).cloned());
        for parent in data.spouses_by_family.get(fid).into_iter().flatten() {
            events.extend(own(parent.person_id).filter(end).cloned());
        }
        for sibling in children(fid).filter(|c| c.person_id != selected) {
            events.extend(own(sibling.person_id).filter(life).cloned());
        }
    }
    events.sort_by_key(|a| a.id);
    events.dedup_by_key(|e| e.id);
    events.sort_by_key(|a| a.date_sort);
    events
}

/// `events`, already in date order, in runs of one year each; the undated
/// under their own heading.
fn events_by_year(events: &[DomainEvent], i18n: &I18n) -> Vec<(String, Vec<DomainEvent>)> {
    let mut groups: Vec<(String, Vec<DomainEvent>)> = Vec::new();
    for event in events {
        let year = event
            .year()
            .map_or_else(|| i18n.t("pedigree.events_undated"), |y| y.to_string());
        match groups.last_mut() {
            Some((last, run)) if *last == year => run.push(event.clone()),
            _ => groups.push((year, vec![event.clone()])),
        }
    }
    groups
}
