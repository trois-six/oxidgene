//! Tools page: one tab per tool a tree's author checks or works it with.
//! See `docs/ui-tools.md`.
//!
//! Each tab is its own component, mounted only while it is shown, so a tab
//! asks the server for its data when it is opened and never for another's.

use dioxus::prelude::*;
use oxidgene_contract::place::PlacePatch;
use oxidgene_core::calendar::to_jdn;
use oxidgene_core::enums::{Calendar, DateQualifier, EventType};
use oxidgene_core::types::AnomalyThresholds;
use uuid::Uuid;

use crate::api::{
    AncestorFacts, AncestryGeneration, Anomaly, AnomalyPlace, AnomalyRule, ApiClient,
    DuplicatePair, PersonRef, PlaceUsage,
};
use crate::components::copy_field::CopyField;
use crate::components::date_input::{DateInput, DateParts};
use crate::components::empty_state::EmptyState;
use crate::components::event_icon::EventIcon;
use crate::components::merge_dialog::MergeDialog;
use crate::components::pedigree_chart::format_lifespan;
use crate::components::place_input::PlaceInput;
use crate::components::resource_view::{ResourceView, SkeletonShape, retry_of};
use crate::components::search_person::{PersonSearchSummary, render_person_search_summary};
use crate::components::tabs::{Tab, Tabs, use_address_tab};
use crate::components::tags::{TagSelect, Vocabulary, use_tag_filter};
use crate::components::text_field::TextInput;
use crate::components::tree_page::{ToolPageFrame, use_tree_page};
use crate::date_words::{self, Form, Style, YearStart, Ymd};
use crate::i18n::{I18n, Language, use_i18n};
use crate::pages::statistics::{date_text, event_type_label, percent};
use crate::prefs::{store, stored};
use crate::router::Route;
use crate::ui_observability::{
    UiCommand, UiPage, trace_ui_action, use_ui_load_trace, use_ui_resource,
};
use crate::writes::use_write_generations;

/// How a tool shows the load of what it lists.
const TOOL: ResourceView = ResourceView::section(SkeletonShape::Rows);

const TAB_STORAGE_KEY: &str = "oxidgene-tools-tab";
const GENERATIONS_STORAGE_KEY: &str = "oxidgene-tools-generations";
/// The ancestry depths offered, the root's generation included.
const GENERATION_CHOICES: std::ops::RangeInclusive<u32> = 4..=15;
const DEFAULT_GENERATIONS: u32 = 8;

/// The page's tabs, one per tool.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ToolsTab {
    Anomalies,
    Places,
    Ancestry,
    Duplicates,
    Converter,
    Words,
}

impl Tab for ToolsTab {
    const ALL: &'static [Self] = &[
        Self::Anomalies,
        Self::Places,
        Self::Ancestry,
        Self::Duplicates,
        Self::Converter,
        Self::Words,
    ];

    /// The tab's name in storage and in its label's i18n key.
    fn key(self) -> &'static str {
        match self {
            Self::Anomalies => "anomalies",
            Self::Places => "places",
            Self::Ancestry => "ancestry",
            Self::Duplicates => "duplicates",
            Self::Converter => "converter",
            Self::Words => "words",
        }
    }
}

/// Page rendered at `/trees/:tree_id/tools/:tab`: for whom may use the tools
/// (`tools`), the forbidden page for the others (docs/authorization.md §11).
/// `tab` is the segments after `tools`: the tab's name, none for the one the
/// viewer left the page on.
#[component]
pub fn Tools(tree_id: String, tab: Vec<String>) -> Element {
    use_ui_load_trace(UiPage::Tools);
    let named = tab.first().and_then(|key| ToolsTab::parse(key));
    rsx! {
        crate::permissions::RequirePermission { permission: crate::permissions::Permission::Tools,
            ToolsPage { tree_id, named }
        }
    }
}

/// The route of a tab of the page.
fn tab_route(tree_id: String, tab: ToolsTab) -> Route {
    Route::Tools {
        tree_id,
        tab: vec![tab.key().to_owned()],
    }
}

#[component]
fn ToolsPage(tree_id: String, named: Option<ToolsTab>) -> Element {
    let i18n = use_i18n();
    let tid = tree_id.parse::<Uuid>().ok();

    let (tab, choose_tab) =
        use_address_tab::<ToolsTab>(&tree_id, named, tab_route, TAB_STORAGE_KEY);

    let page = use_tree_page(&tree_id);

    rsx! {
        ToolPageFrame {
            tree_id: tree_id.clone(),
            tree_name: page.name(),
            title: i18n.t("tools.breadcrumb"),
            selected_person_id: page.selected_person_id,
            page_class: "tools-page",
            content_class: "tools-content",
            Tabs {
                tabs: ToolsTab::ALL
                    .iter()
                    .map(|choice| (*choice, i18n.t(&format!("tools.tab.{}", choice.key()))))
                    .collect::<Vec<_>>(),
                current: tab(),
                on_select: choose_tab,
                class: "stats-tabs",
            }
            match (tab(), tid) {
                (Some(ToolsTab::Anomalies), Some(tid)) => rsx! {
                    Anomalies { tree_id: tid, tree_route: tree_id.clone() }
                },
                (Some(ToolsTab::Places), Some(tid)) => rsx! {
                    UnlocatedPlaces { tree_id: tid, tree_route: tree_id.clone() }
                },
                (Some(ToolsTab::Ancestry), Some(tid)) => rsx! {
                    Ancestry { tree_id: tid, tree_route: tree_id.clone() }
                },
                (Some(ToolsTab::Duplicates), Some(tid)) => rsx! {
                    Duplicates { tree_id: tid, tree_route: tree_id.clone() }
                },
                (Some(ToolsTab::Converter), _) => rsx! { DateConverter {} },
                (Some(ToolsTab::Words), _) => rsx! { DateWords {} },
                _ => rsx! {},
            }
        }
    }
}

/// A tab's title, with its explanation under it.
fn heading(i18n: &I18n, key: &str) -> Element {
    rsx! {
        h2 { class: "stats-section-title", {i18n.t(&format!("tools.{key}.title"))} }
        p { class: "tools-intro", {i18n.t(&format!("tools.{key}.intro"))} }
    }
}

// ── Anomalies ───────────────────────────────────────────────────────────

/// The anomaly categories, in the order the catalogue gives them.
const CATEGORIES: [&str; 6] = [
    "dates",
    "filiation",
    "unions",
    "witnesses",
    "data_quality",
    "places",
];

/// How a threshold reads in a rule's title and sentence.
#[derive(Clone, Copy)]
enum ThresholdUnit {
    /// An age or a gap in years, in words ("105 years").
    Years,
    /// A gap in days, in words ("300 days").
    Days,
    /// A bare number: a year, kilometres.
    Number,
}

/// A threshold a rule's title and sentence name: the placeholder, the
/// threshold of `AnomalyThresholds` it reads and how it is written.
type NamedThreshold = (&'static str, &'static str, ThresholdUnit);

/// The thresholds each rule's title and sentence name.
const RULE_THRESHOLDS: &[(&str, &[NamedThreshold])] = {
    use ThresholdUnit::{Days, Number, Years};
    &[
        ("lived_over_105", &[("age", "max_lifespan_years", Years)]),
        (
            "centenarian_before_1900",
            &[
                ("age", "old_centenarian_years", Years),
                ("year", "centenarian_before_year", Number),
            ],
        ),
        (
            "parent_too_young",
            &[("age", "min_parent_age_years", Years)],
        ),
        ("father_too_old", &[("age", "max_father_age_years", Years)]),
        ("mother_too_old", &[("age", "max_mother_age_years", Years)]),
        (
            "born_long_after_father_death",
            &[("days", "max_posthumous_birth_days", Days)],
        ),
        (
            "siblings_too_close",
            &[
                ("twins", "twin_days", Days),
                ("gap", "min_sibling_gap_days", Days),
            ],
        ),
        (
            "siblings_far_apart",
            &[("age", "max_sibling_gap_years", Years)],
        ),
        ("union_too_young", &[("age", "min_union_age_years", Years)]),
        ("union_over_100", &[("age", "max_union_age_years", Years)]),
        ("spouses_age_gap", &[("age", "max_spouse_gap_years", Years)]),
        (
            "recorded_age_mismatch",
            &[("age", "recorded_age_tolerance_years", Years)],
        ),
        ("alive_too_old", &[("age", "max_age_alive_years", Years)]),
        (
            "distant_places_same_day",
            &[("distance", "max_same_day_distance_km", Number)],
        ),
    ]
};

/// The values of the thresholds `rule`'s title and sentence name, as the
/// tree sets them, each under its placeholder.
fn threshold_args(
    i18n: &I18n,
    rule: &str,
    thresholds: &AnomalyThresholds,
) -> Vec<(&'static str, String)> {
    let Some((_, named)) = RULE_THRESHOLDS.iter().find(|(id, _)| *id == rule) else {
        return Vec::new();
    };
    named
        .iter()
        .filter_map(|(placeholder, field, unit)| {
            let value = thresholds.get(field)?;
            let count = usize::try_from(value).unwrap_or_default();
            let text = match unit {
                ThresholdUnit::Years => i18n.t_plural("stats.age", count),
                ThresholdUnit::Days => i18n.t_plural("stats.days", count),
                ThresholdUnit::Number => value.to_string(),
            };
            Some((*placeholder, text))
        })
        .collect()
}

/// A place of an anomaly: its name linked to its row in the Dictionary,
/// where it is renamed or merged.
fn anomaly_place(tree_route: &str, place: &AnomalyPlace) -> Element {
    rsx! {
        span { class: "tools-person",
            Link {
                to: crate::router::dictionary_route(
                    tree_route.to_string(),
                    &["places", &place.place_id.to_string()],
                ),
                onclick: move |e: MouseEvent| e.stop_propagation(),
                "{place.name}"
            }
        }
    }
}

/// A person of an anomaly: their name linked to their profile, and a link
/// centring the pedigree on them.
fn anomaly_person(i18n: &I18n, tree_route: &str, person: &PersonRef) -> Element {
    let name = if person.name.trim().is_empty() {
        i18n.t("tools.anomalies.unnamed")
    } else {
        person.name.clone()
    };
    let pedigree = i18n.t("tools.anomalies.open_pedigree");
    rsx! {
        span { class: "tools-person",
            // Each link is its own target, not a click on the row.
            Link {
                to: Route::PersonDetail {
                    tree_id: tree_route.to_string(),
                    person_id: person.person_id.to_string(),
                },
                onclick: move |e: MouseEvent| e.stop_propagation(),
                "{name}"
            }
            Link {
                to: Route::TreeDetail {
                    tree_id: tree_route.to_string(),
                    person: Some(person.person_id.to_string()),
                },
                onclick: move |e: MouseEvent| e.stop_propagation(),
                class: "tools-person-pedigree",
                title: "{pedigree}",
                "aria-label": "{pedigree}",
                "\u{2197}"
            }
        }
    }
}

/// What an anomaly measured, in words: an age, a gap, the event concerned,
/// the text recorded.
fn anomaly_detail(i18n: &I18n, rule: &str, anomaly: &Anomaly) -> String {
    let mut parts = Vec::new();
    if let Some(n) = anomaly.value {
        let n = n.max(0) as usize;
        let years = || i18n.t_plural("stats.age", n);
        let days = || i18n.t_plural("stats.days", n);
        let part = match rule {
            "lived_over_105" | "centenarian_before_1900" => {
                i18n.t_args("tools.anomalies.detail.died_aged", &[("age", &years())])
            }
            "parent_too_young" | "father_too_old" | "mother_too_old" => {
                i18n.t_args("tools.anomalies.detail.parent_aged", &[("age", &years())])
            }
            "union_too_young" | "union_over_100" => {
                i18n.t_args("tools.anomalies.detail.union_aged", &[("age", &years())])
            }
            "spouses_age_gap" | "siblings_far_apart" => {
                i18n.t_args("tools.anomalies.detail.born_apart", &[("gap", &years())])
            }
            "siblings_too_close" => {
                i18n.t_args("tools.anomalies.detail.born_apart", &[("gap", &days())])
            }
            "born_long_after_father_death" => i18n.t_args(
                "tools.anomalies.detail.after_father_death",
                &[("gap", &days())],
            ),
            "recorded_age_mismatch" => {
                i18n.t_args("tools.anomalies.detail.dates_give", &[("age", &years())])
            }
            "repeated_union" => i18n.t_plural("stats.count.unions", n),
            "unique_event_twice" => i18n.t_plural("tools.anomalies.detail.recorded_times", n),
            "child_of_several_families" => i18n.t_plural("tools.anomalies.detail.families", n),
            "alive_too_old" => {
                i18n.t_args("tools.anomalies.detail.would_be_aged", &[("age", &years())])
            }
            "distant_places_same_day" => i18n.t_args(
                "tools.anomalies.detail.km_apart",
                &[("distance", &n.to_string())],
            ),
            _ => n.to_string(),
        };
        parts.push(part);
    }
    if let (Some(first), Some(second), Some(date), Some(other_date)) = (
        &anomaly.event_type,
        &anomaly.other_event_type,
        &anomaly.date,
        &anomaly.other_date,
    ) {
        // The two dates a filiation rule compared, the child's then the
        // parent's, each named by the event it is: a baptism standing in
        // for a birth reads as one.
        for (key, event, date) in [
            ("tools.anomalies.detail.child_event", first, date),
            ("tools.anomalies.detail.parent_event", second, other_date),
        ] {
            parts.push(i18n.t_args(
                key,
                &[
                    ("event", &event_type_label(i18n, event)),
                    ("date", &date_text(i18n, Some(date))),
                ],
            ));
        }
        return finish_detail(i18n, rule, anomaly, parts);
    }
    match (&anomaly.event_type, &anomaly.other_event_type) {
        (Some(first), Some(second)) => parts.push(format!(
            "{} \u{2194} {}",
            event_type_label(i18n, first),
            event_type_label(i18n, second)
        )),
        (Some(event_type), None) => parts.push(event_type_label(i18n, event_type)),
        _ => {}
    }
    finish_detail(i18n, rule, anomaly, parts)
}

/// [`anomaly_detail`]'s last part, the text recorded, and the parts joined.
fn finish_detail(i18n: &I18n, rule: &str, anomaly: &Anomaly, mut parts: Vec<String>) -> String {
    if let Some(text) = &anomaly.text {
        // A recorded age reads in words; any other text as recorded.
        match crate::utils::age_label(i18n, text).filter(|_| rule == "recorded_age_mismatch") {
            Some(age) => {
                parts.push(i18n.t_args("tools.anomalies.detail.recorded", &[("age", &age)]))
            }
            None => parts.push(format!("\u{201C}{text}\u{201D}")),
        }
    }
    parts.join(" · ")
}

/// Where a click on an anomaly's row leads: the profile of its subject, the
/// first person it names; the Dictionary row of the first place of an
/// anomaly naming places alone; or the couple of a union's anomaly naming
/// nobody.
fn anomaly_target(tree_route: &str, anomaly: &Anomaly) -> Option<Route> {
    let tree_id = tree_route.to_string();
    match (
        anomaly.persons.first(),
        anomaly.places.first(),
        anomaly.family_id,
    ) {
        (Some(subject), _, _) => Some(Route::PersonDetail {
            tree_id,
            person_id: subject.person_id.to_string(),
        }),
        (None, Some(place), _) => Some(crate::router::dictionary_route(
            tree_id,
            &["places", &place.place_id.to_string()],
        )),
        (None, None, Some(family_id)) => Some(Route::CoupleDetail {
            tree_id,
            family_id: family_id.to_string(),
        }),
        (None, None, None) => None,
    }
}

/// One rule and what it found, folded under its title. A row opens its
/// subject's profile when clicked, or on Enter.
fn render_rule(
    i18n: &I18n,
    nav: dioxus::router::Navigator,
    tree_route: &str,
    rule: &AnomalyRule,
    thresholds: &AnomalyThresholds,
) -> Element {
    let severity = i18n.t(&format!("tools.anomalies.severity.{}", rule.severity));
    let more = rule.count - rule.items.len() as i64;
    let args = threshold_args(i18n, &rule.rule, thresholds);
    let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let title = i18n.t_args(&format!("tools.anomalies.rule.{}", rule.rule), &args);
    let hint = i18n.t_args(&format!("tools.anomalies.hint.{}", rule.rule), &args);
    rsx! {
        details { key: "{rule.rule}", class: "tools-generation tools-rule",
            summary {
                span { class: "tools-severity tools-severity-{rule.severity}", "{severity}" }
                span { class: "tools-rule-title", "{title}" }
                span { class: "stats-legend-count", "{rule.count}" }
            }
            p { class: "tools-intro tools-rule-hint", "{hint}" }
            table { class: "stats-table",
                tbody {
                    for (k, anomaly) in rule.items.iter().enumerate() {
                        tr {
                            key: "{k}",
                            class: "tools-anomaly-row",
                            tabindex: "0",
                            onclick: {
                                let target = anomaly_target(tree_route, anomaly);
                                move |_| {
                                    if let Some(route) = target.clone() {
                                        nav.push(route);
                                    }
                                }
                            },
                            onkeydown: {
                                let target = anomaly_target(tree_route, anomaly);
                                move |e: KeyboardEvent| {
                                    if e.key() == Key::Enter
                                        && let Some(route) = target.clone()
                                    {
                                        nav.push(route);
                                    }
                                }
                            },
                            td { class: "tools-persons",
                                for (j, person) in anomaly.persons.iter().enumerate() {
                                    if j > 0 {
                                        span { class: "text-muted", " · " }
                                    }
                                    {anomaly_person(i18n, tree_route, person)}
                                }
                                for (j, place) in anomaly.places.iter().enumerate() {
                                    if j > 0 || !anomaly.persons.is_empty() {
                                        span { class: "text-muted", " · " }
                                    }
                                    {anomaly_place(tree_route, place)}
                                }
                                if let Some(family_id) = anomaly.family_id {
                                    Link {
                                        to: Route::CoupleDetail {
                                            tree_id: tree_route.to_string(),
                                            family_id: family_id.to_string(),
                                        },
                                        onclick: move |e: MouseEvent| e.stop_propagation(),
                                        class: "tools-couple-link",
                                        {i18n.t("tools.anomalies.open_couple")}
                                    }
                                }
                            }
                            td { class: "text-muted tools-detail", "{anomaly_detail(i18n, &rule.rule, anomaly)}" }
                        }
                    }
                }
            }
            if more > 0 {
                p { class: "stats-note", {i18n.t_plural("tools.anomalies.more", more as usize)} }
            }
        }
    }
}

/// The tree's anomalies by category, each rule folded with its count
/// (`docs/ui-tools.md` §3).
#[component]
fn Anomalies(tree_id: Uuid, tree_route: String) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let nav = use_navigator();
    let mut category = use_signal(|| None::<&'static str>);
    // The tag whose persons the anomalies name, all persons when none is chosen.
    let mut tag = use_tag_filter(Some(tree_id));
    let writes = use_write_generations();
    let anomalies = use_ui_resource("tools_anomalies", move || {
        let api = api.clone();
        let _written = writes.tree(tree_id);
        let chosen = tag.chosen();
        async move { api.tree_anomalies(tree_id, chosen).await }
    });

    let body = match &*anomalies.read() {
        None => TOOL.loading(),
        Some(Err(error)) => TOOL.failed(error.message(&i18n), retry_of(anomalies)),
        Some(Ok(result)) if result.rules.is_empty() => rsx! {
            p { class: "stats-empty", {i18n.t_plural("tools.anomalies.none", result.persons as usize)} }
        },
        Some(Ok(result)) => {
            let total = |cat: &str| -> i64 {
                result
                    .rules
                    .iter()
                    .filter(|r| r.category == cat)
                    .map(|r| r.count)
                    .sum()
            };
            rsx! {
                div { class: "stats-tiles tools-categories",
                    for cat in CATEGORIES {
                        button {
                            key: "{cat}",
                            class: if category() == Some(cat) { "stats-tile tools-category active" } else { "stats-tile tools-category" },
                            "aria-pressed": category() == Some(cat),
                            onclick: move |_| {
                                category.set(if category() == Some(cat) { None } else { Some(cat) });
                            },
                            span { class: "stats-tile-value", "{total(cat)}" }
                            span { class: "stats-tile-label", {i18n.t(&format!("tools.anomalies.category.{cat}"))} }
                        }
                    }
                }
                for cat in CATEGORIES.into_iter().filter(|c| category().is_none_or(|chosen| chosen == *c)) {
                    if total(cat) > 0 {
                        section { key: "{cat}", class: "tools-category-section",
                            h3 { class: "stats-card-title", {i18n.t(&format!("tools.anomalies.category.{cat}"))} }
                            for rule in result.rules.iter().filter(|r| r.category == cat) {
                                {render_rule(&i18n, nav, &tree_route, rule, &result.thresholds)}
                            }
                        }
                    }
                }
            }
        }
    };

    rsx! {
        section { class: "stats-section",
            {heading(&i18n, "anomalies")}
            div { class: "tools-tag-filter",
                label { class: "stats-option", r#for: "tools-anomalies-tag", {i18n.t("tools.anomalies.tag")} }
                TagSelect {
                    id: "tools-anomalies-tag",
                    tags: tag.carried(),
                    selected: tag.chosen(),
                    placeholder: i18n.t("tools.anomalies.tag_all"),
                    loading: matches!(tag.vocabulary(), Vocabulary::Loading),
                    failure: tag.failure(),
                    on_open: move |_| tag.open(),
                    on_change: move |value| tag.choose(value),
                }
            }
            {body}
        }
    }
}

// ── Places not located ──────────────────────────────────────────────────

/// Shortest place text worth looking up in the dictionary for coordinates.
const MIN_LOOKUP_CHARS: usize = 3;

/// The places the statistics cannot locate, each with its uses and a way to
/// correct its name (`docs/ui-tools.md` §4).
#[component]
fn UnlocatedPlaces(tree_id: Uuid, tree_route: String) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let api_places = api.clone();
    let writes = use_write_generations();
    let places = use_ui_resource("tools_unlocated_places", move || {
        let api = api_places.clone();
        let _written = writes.tree(tree_id);
        async move { api.unlocated_places(tree_id).await }
    });
    let mut opened = use_signal(|| None::<Uuid>);
    let mut editing = use_signal(|| None::<Uuid>);
    // A place is the whole tree's: a scoped Editor corrects none
    // (docs/authorization.md §3.3).
    let corrects = crate::permissions::use_tree_permissions().can_edit_shared();
    let edited = use_signal(String::new);
    let mut saving = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);

    let api_usage = api.clone();
    let usage = use_ui_resource("tools_place_usage", move || {
        let api = api_usage.clone();
        let place = opened();
        async move {
            match place {
                Some(place) => Some((
                    place,
                    api.dictionary_place_usage(tree_id, place)
                        .await
                        .unwrap_or_default(),
                )),
                None => None,
            }
        }
    });

    let save = move |place: PlaceUsage| {
        let api = api.clone();
        let name = edited().trim().to_string();
        spawn(async move {
            if name.is_empty() {
                return;
            }
            saving.set(true);
            error.set(None);
            // A dictionary label brings its coordinates, so the place is
            // located from now on; any other name is saved as typed.
            let known = if name.chars().count() >= MIN_LOOKUP_CHARS {
                api.place_suggestions(i18n.0.reference_code(), &name, 8)
                    .await
                    .unwrap_or_default()
                    .into_iter()
                    .find(|s| s.label == name)
            } else {
                None
            };
            let body = PlacePatch {
                name: Some(name),
                latitude: known.as_ref().map(|s| s.latitude).into(),
                longitude: known.as_ref().map(|s| s.longitude).into(),
            };
            match api.update_place(tree_id, place.place_id, &body).await {
                Ok(_) => editing.set(None),
                Err(_) => error.set(Some(i18n.t("tools.places.save_failed"))),
            }
            saving.set(false);
        });
    };

    let body = match &*places.read() {
        None => TOOL.loading(),
        Some(Err(error)) => TOOL.failed(error.message(&i18n), retry_of(places)),
        Some(Ok(list)) if list.is_empty() => rsx! {
            p { class: "stats-empty", {i18n.t("tools.places.none")} }
        },
        Some(Ok(list)) => rsx! {
            p { class: "stats-note", {i18n.t_plural("stats.unlocated", list.len())} }
            table { class: "stats-table tools-places",
                thead {
                    tr {
                        th { {i18n.t("tools.places.place")} }
                        th { class: "tools-col-fact", {i18n.t("tools.places.uses")} }
                        th {}
                    }
                }
                tbody {
                    for place in list.iter().cloned() {
                        Fragment { key: "{place.place_id}",
                        tr {
                            td {
                                if editing() == Some(place.place_id) {
                                    div { class: "tools-place-edit",
                                        PlaceInput { tree_id, value: edited, known: Vec::new(), tree_places: false }
                                        button {
                                            class: "btn btn-primary btn-sm",
                                            disabled: saving() || edited().trim().is_empty(),
                                            onclick: {
                                                let place = place.clone();
                                                let save = save.clone();
                                                move |_| save(place.clone())
                                            },
                                            {i18n.t("common.save")}
                                        }
                                        button {
                                            class: "btn btn-outline btn-sm",
                                            disabled: saving(),
                                            onclick: move |_| editing.set(None),
                                            {i18n.t("common.cancel")}
                                        }
                                    }
                                    if let Some(message) = error() {
                                        div { class: "error-msg", "{message}" }
                                    }
                                } else {
                                    span { class: "tools-place-name", "{place.name}" }
                                }
                            }
                            td { class: "tools-col-fact", "{place.count}" }
                            td { class: "tools-place-actions",
                                button {
                                    class: "btn btn-outline btn-sm",
                                    "aria-expanded": opened() == Some(place.place_id),
                                    onclick: move |_| {
                                        opened.set(if opened() == Some(place.place_id) { None } else { Some(place.place_id) });
                                    },
                                    {i18n.t("tools.places.show_uses")}
                                }
                                if corrects && editing() != Some(place.place_id) {
                                    button {
                                        class: "btn btn-outline btn-sm",
                                        onclick: {
                                            let name = place.name.clone();
                                            let mut edited = edited;
                                            move |_| {
                                                edited.set(name.clone());
                                                error.set(None);
                                                editing.set(Some(place.place_id));
                                            }
                                        },
                                        {i18n.t("tools.places.correct")}
                                    }
                                }
                            }
                        }
                        // Who uses the place opens on a row of its own, the
                        // table's full width, rather than inside the name's
                        // cell, where it pushed the count and buttons apart.
                        if opened() == Some(place.place_id) {
                            tr { class: "tools-place-usage",
                                td { colspan: 3,
                                    {render_place_usage(&i18n, &tree_route, place.place_id, &usage.read())}
                                }
                            }
                        }
                        }
                    }
                }
            }
        },
    };

    rsx! {
        section { class: "stats-section",
            {heading(&i18n, "places")}
            {body}
        }
    }
}

/// The persons whose events or media name a place, each opening the
/// pedigree on them, as the dictionary lists them.
fn render_place_usage(
    i18n: &I18n,
    tree_route: &str,
    place: Uuid,
    usage: &Option<Option<(Uuid, Vec<crate::api::PersonUsageEntry>)>>,
) -> Element {
    match usage {
        Some(Some((shown, list))) if *shown == place => rsx! {
            div { class: "dict-accordion",
                for entry in list.iter() {
                    Link {
                        key: "{entry.person_id}",
                        to: Route::TreeDetail { tree_id: tree_route.to_string(), person: Some(entry.person_id.to_string()) },
                        class: "dict-accordion-item",
                        span { class: "dict-accordion-name",
                            {format!(
                                "{} {}",
                                entry.surname.clone().unwrap_or_default(),
                                entry.given_names.clone().unwrap_or_default()
                            ).trim().to_string()}
                        }
                        {
                            let (birth, death) = entry.lifespan_years();
                            let lifespan = format_lifespan(i18n.dates(), birth, death);
                            rsx! { span { class: "dict-accordion-dates", "{lifespan}" } }
                        }
                    }
                }
                if list.is_empty() {
                    div { class: "dict-accordion-empty", {i18n.t("dictionary.usage_empty")} }
                }
            }
        },
        _ => rsx! {
            div { class: "dict-accordion",
                div { class: "dict-accordion-empty", {i18n.t("common.loading")} }
            }
        },
    }
}

// ── Ancestry completeness ───────────────────────────────────────────────

/// How complete a share is, for its bar: green above 70%, orange from 40%,
/// red below.
fn completeness_class(part: i64, whole: i64) -> &'static str {
    let share = if whole > 0 { part * 100 / whole } else { 0 };
    match share {
        s if s > 70 => "tools-bar tools-bar-good",
        s if s >= 40 => "tools-bar tools-bar-fair",
        _ => "tools-bar tools-bar-poor",
    }
}

/// A fact of an ancestor: recorded or missing. A living person's death is
/// not drawn at all: nothing is expected there.
fn fact(i18n: &I18n, key: &str, recorded: bool) -> Element {
    let (class, state) = if recorded {
        ("tools-fact tools-fact-yes", "tools.ancestry.recorded")
    } else {
        ("tools-fact tools-fact-no", "tools.ancestry.missing")
    };
    let label = i18n.t(&format!("tools.ancestry.fact.{key}"));
    let state = i18n.t(state);
    rsx! {
        span { class: "{class}", title: "{label}: {state}", "aria-label": "{label}: {state}",
            "{label}"
        }
    }
}

/// Generation by generation from the SOSA root, who is known and which
/// key facts are recorded (`docs/ui-tools.md` §3).
#[component]
fn Ancestry(tree_id: Uuid, tree_route: String) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    // Unknown until the browser answers, so the ancestry is asked once,
    // at the viewer's own depth.
    let mut generations = use_signal(|| None::<u32>);
    use_effect(move || {
        spawn(async move {
            let depth = stored(GENERATIONS_STORAGE_KEY)
                .await
                .and_then(|s| s.parse::<u32>().ok())
                .filter(|n| GENERATION_CHOICES.contains(n));
            generations.set(Some(depth.unwrap_or(DEFAULT_GENERATIONS)));
        });
    });
    let mut only_missing = use_signal(|| false);
    let writes = use_write_generations();
    let ancestry = use_ui_resource("tools_ancestry", move || {
        let api = api.clone();
        let _written = writes.tree(tree_id);
        let depth = generations();
        async move { Some(api.ancestry_completeness(tree_id, depth?).await) }
    });

    let body = match &*ancestry.read() {
        None | Some(None) => TOOL.loading(),
        Some(Some(Err(error))) => TOOL.failed(error.message(&i18n), retry_of(ancestry)),
        Some(Some(Ok(result))) if result.root.is_none() => rsx! {
            EmptyState {
                class: "tools-empty",
                action: rsx! {
                    Link {
                        to: Route::Settings { tree_id: tree_route.clone() },
                        class: "btn btn-outline btn-sm",
                        {i18n.t("tools.ancestry.choose_root")}
                    }
                },
                p { {i18n.t("tools.ancestry.no_root")} }
            }
        },
        Some(Some(Ok(result))) => rsx! {
            table { class: "stats-table tools-generations",
                thead {
                    tr {
                        th { {i18n.t("tools.ancestry.generation")} }
                        th { {i18n.t("tools.ancestry.found")} }
                        th { class: "tools-col-fact", {i18n.t("tools.ancestry.fact.birth")} }
                        th { class: "tools-col-fact", {i18n.t("tools.ancestry.fact.death")} }
                        th { class: "tools-col-fact", {i18n.t("tools.ancestry.fact.union")} }
                    }
                }
                tbody {
                    for row in result.generations.iter() {
                        tr { key: "{row.generation}",
                            td { {i18n.t_args("tools.ancestry.generation_n", &[("n", &row.generation.to_string())])} }
                            td {
                                div { class: "tools-completeness",
                                    span { "{row.found} / {row.expected}" }
                                    span { class: "tools-bar-track",
                                        span {
                                            class: completeness_class(row.found, row.expected),
                                            style: "width: {row.found * 100 / row.expected.max(1)}%",
                                        }
                                    }
                                    span { class: "text-muted", "{percent(&i18n, row.found, row.expected)}" }
                                }
                            }
                            td { class: "tools-col-fact", "{row.with_birth}" }
                            td { class: "tools-col-fact", "{row.with_death + row.living}" }
                            td { class: "tools-col-fact",
                                if row.generation > 1 { "{row.with_union}" } else { "–" }
                            }
                        }
                    }
                }
            }
            label { class: "stats-option tools-filter",
                input {
                    r#type: "checkbox",
                    checked: only_missing(),
                    onchange: move |e: Event<FormData>| only_missing.set(e.checked()),
                }
                {i18n.t("tools.ancestry.only_missing")}
            }
            for row in result.generations.iter() {
                {render_generation(&i18n, &tree_route, row, only_missing())}
            }
        },
    };

    rsx! {
        section { class: "stats-section",
            {heading(&i18n, "ancestry")}
            div { class: "tools-controls",
                label { class: "stats-interval",
                    {i18n.t("tools.ancestry.depth")}
                    select {
                        value: "{generations().unwrap_or(DEFAULT_GENERATIONS)}",
                        disabled: generations().is_none(),
                        onchange: move |e| {
                            if let Ok(value) = e.value().parse::<u32>() {
                                generations.set(Some(value));
                                store(GENERATIONS_STORAGE_KEY, &value.to_string());
                            }
                        },
                        for n in GENERATION_CHOICES {
                            option { key: "{n}", value: "{n}", "{n}" }
                        }
                    }
                }
            }
            {body}
        }
    }
}

/// Whether an ancestor of `generation` has every fact asked of them: a
/// birth, a death unless living, and a union above the root.
fn complete(person: &AncestorFacts, generation: i32) -> bool {
    person.has_birth && (person.has_death || person.living) && (generation == 1 || person.has_union)
}

/// A known ancestor's cells: their name and dates, and the facts they have.
fn ancestor_cells(
    i18n: &I18n,
    tree_route: &str,
    person: &AncestorFacts,
    generation: i32,
) -> Element {
    rsx! {
        td {
            Link {
                to: Route::PersonDetail {
                    tree_id: tree_route.to_string(),
                    person_id: person.person_id.to_string(),
                },
                "{person.name}"
            }
            div { class: "tools-dates text-muted",
                if person.birth.is_some() {
                    span {
                        EventIcon { event_type: EventType::Birth, bare: true }
                        " {date_text(i18n, person.birth.as_ref())}"
                    }
                }
                if person.death.is_some() {
                    span {
                        EventIcon { event_type: EventType::Death, bare: true }
                        " {date_text(i18n, person.death.as_ref())}"
                    }
                }
            }
        }
        // The pills lay out in a box inside the cell: a flex `td` stops being
        // a table cell and its border leaves the row's.
        td {
            div { class: "tools-facts",
                {fact(i18n, "birth", person.has_birth)}
                if person.has_death || !person.living {
                    {fact(i18n, "death", person.has_death)}
                }
                if generation > 1 {
                    {fact(i18n, if person.unmarried { "relation" } else { "union" }, person.has_union)}
                }
            }
        }
    }
}

/// One generation's ancestors, in SOSA order; with `only_missing`, only the
/// missing ones and those missing a fact.
fn render_generation(
    i18n: &I18n,
    tree_route: &str,
    row: &AncestryGeneration,
    only_missing: bool,
) -> Element {
    let lacking = |entry: &&crate::api::AncestryEntry| {
        entry
            .person
            .as_ref()
            .is_none_or(|p| !complete(p, row.generation))
    };
    // Only a generation with something to fill opens by itself: a missing
    // ancestor, listed or only counted, or an ancestor lacking a fact.
    let open = row.implied_missing > 0 || row.entries.iter().any(|entry| lacking(&entry));
    let entries: Vec<_> = row
        .entries
        .iter()
        .filter(|entry| !only_missing || lacking(entry))
        .collect();
    if entries.is_empty() && row.implied_missing == 0 {
        return rsx! {};
    }
    rsx! {
        details { key: "{row.generation}", class: "tools-generation", open,
            summary {
                {i18n.t_args("tools.ancestry.generation_n", &[("n", &row.generation.to_string())])}
                span { class: "text-muted", " · {row.found} / {row.expected}" }
            }
            table { class: "stats-table",
                tbody {
                    for entry in entries {
                        tr { key: "{entry.sosa}",
                            td { class: "tools-sosa", "{entry.sosa}" }
                            match &entry.person {
                                Some(person) => ancestor_cells(i18n, tree_route, person, row.generation),
                                None => rsx! {
                                    td { class: "tools-missing", colspan: "2",
                                        {i18n.t("tools.ancestry.missing_ancestor")}
                                    }
                                },
                            }
                        }
                    }
                }
            }
            if row.implied_missing > 0 {
                p { class: "stats-note",
                    {i18n.t_plural("tools.ancestry.implied", row.implied_missing as usize)}
                }
            }
        }
    }
}

// ── Potential duplicates ────────────────────────────────────────────────

/// The score from which a pair reads as *very likely* one person.
const VERY_LIKELY_SCORE: i64 = 70;
/// The score from which a pair reads as *likely* one person.
const LIKELY_SCORE: i64 = 55;

/// How sure a pair's score makes it (`docs/ui-tools.md` §6).
fn confidence(score: i64) -> &'static str {
    match score {
        s if s >= VERY_LIKELY_SCORE => "very_likely",
        s if s >= LIKELY_SCORE => "likely",
        _ => "possible",
    }
}

/// The pairs of records of the tree that may be one person, each compared
/// and settled through the homonym picker: merged, or recorded as two
/// people (`docs/ui-tools.md` §6).
#[component]
fn Duplicates(tree_id: Uuid, tree_route: String) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let writes = use_write_generations();
    let api_pairs = api.clone();
    let duplicates = use_ui_resource("tools_duplicates", move || {
        let api = api_pairs.clone();
        let _written = writes.tree(tree_id);
        async move { api.potential_duplicates(tree_id).await }
    });
    let mut comparing = use_signal(|| None::<DuplicatePair>);
    let mut busy = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);

    // A settled pair leaves the list, which the write reads again.
    let mut settled = move || comparing.set(None);
    let keep_apart = move |pair: DuplicatePair| {
        let api = api.clone();
        spawn(async move {
            busy.set(true);
            error.set(None);
            let apart = [pair.second.person_id];
            let marked = api.mark_persons_distinct(tree_id, pair.first.person_id, &apart);
            match trace_ui_action(UiCommand::MarkDistinct, marked).await {
                Ok(()) => settled(),
                Err(_) => error.set(Some(i18n.t("homonym.distinct_failed"))),
            }
            busy.set(false);
        });
    };

    let body = match &*duplicates.read() {
        None => TOOL.loading(),
        Some(Err(error)) => TOOL.failed(error.message(&i18n), retry_of(duplicates)),
        Some(Ok(result)) if result.pairs.is_empty() => rsx! {
            p { class: "stats-empty", {i18n.t("tools.duplicates.none")} }
        },
        Some(Ok(result)) => rsx! {
            p { class: "stats-note", {i18n.t_plural("tools.duplicates.count", result.count as usize)} }
            if let Some(message) = error() {
                div { class: "error-msg", "{message}" }
            }
            div { class: "tools-pairs",
                for pair in result.pairs.iter().cloned() {
                    div { key: "{pair.first.person_id}-{pair.second.person_id}", class: "stats-card tools-pair",
                        div { class: "tools-pair-head",
                            span { class: "tools-confidence tools-confidence-{confidence(pair.score)}",
                                {i18n.t(&format!("tools.duplicates.confidence.{}", confidence(pair.score)))}
                            }
                            span { class: "text-muted", "{pair.score}" }
                            span { class: "tools-reasons",
                                for reason in pair.reasons.iter() {
                                    span { key: "{reason}", class: "tools-reason",
                                        {i18n.t(&format!("tools.duplicates.reason.{reason}"))}
                                    }
                                }
                            }
                        }
                        div { class: "tools-pair-persons",
                            for entry in [&pair.first, &pair.second] {
                                Link {
                                    key: "{entry.person_id}",
                                    to: Route::PersonDetail {
                                        tree_id: tree_route.clone(),
                                        person_id: entry.person_id.to_string(),
                                    },
                                    class: "search-person-result tools-pair-person",
                                    {render_person_search_summary(&PersonSearchSummary::from(entry), None, &i18n)}
                                }
                            }
                        }
                        div { class: "tools-pair-actions",
                            button {
                                class: "btn btn-outline btn-sm",
                                disabled: busy(),
                                onclick: {
                                    let pair = pair.clone();
                                    let keep_apart = keep_apart.clone();
                                    move |_| keep_apart(pair.clone())
                                },
                                {i18n.t("tools.duplicates.not_duplicates")}
                            }
                            button {
                                class: "btn btn-primary btn-sm",
                                disabled: busy(),
                                onclick: {
                                    let pair = pair.clone();
                                    move |_| comparing.set(Some(pair.clone()))
                                },
                                {i18n.t("tools.duplicates.compare")}
                            }
                        }
                    }
                }
            }
        },
    };

    rsx! {
        section { class: "stats-section",
            {heading(&i18n, "duplicates")}
            {body}
        }
        if let Some(pair) = comparing() {
            // Comparing is the merge wizard opened on its comparison, with
            // "two different people" as its other answer.
            MergeDialog {
                tree_id,
                person_id: pair.first.person_id,
                other_id: Some(pair.second.person_id),
                on_close: move |_| comparing.set(None),
                on_merged: move |_| settled(),
                on_distinct: move |_| settled(),
            }
        }
    }
}

// ── Date converter ──────────────────────────────────────────────────────

/// The calendars a date can be entered in, in the order the date input
/// offers them.
const CALENDARS: [(Calendar, &str); 4] = [
    (Calendar::Gregorian, "calendar.gregorian"),
    (Calendar::Julian, "calendar.julian"),
    (Calendar::Hebrew, "calendar.hebrew"),
    (Calendar::FrenchRepublican, "calendar.french_republican"),
];

/// The weekday of a single, complete date, Monday being 1: the same in every
/// calendar, since they all count the same days.
fn weekday(parts: &DateParts) -> Option<u8> {
    let resolved = parts.resolved();
    if resolved.needs_second_date() || resolved.qualifier != DateQualifier::Exact {
        return None;
    }
    let jdn = to_jdn(
        resolved.calendar,
        resolved.year?,
        resolved.month?,
        resolved.day?,
    )?;
    // Julian Day 0 fell on a Monday.
    Some(jdn.rem_euclid(7) as u8 + 1)
}

/// A date entered in one calendar, shown in every calendar the application
/// records dates in (`docs/ui-tools.md` §7).
#[component]
fn DateConverter() -> Element {
    let i18n = use_i18n();
    let parts = use_signal(DateParts::default);
    let entered = parts();
    let usable = !entered.is_empty() && entered.validate().is_none();
    let day_of_week = usable.then(|| weekday(&entered)).flatten();

    rsx! {
        section { class: "stats-section",
            {heading(&i18n, "converter")}
            div { class: "stats-card tools-converter-input",
                DateInput { parts, i18n, on_change: move |_| {} }
            }
            div { class: "stats-tiles tools-converter-results",
                for (calendar, key) in CALENDARS {
                    {
                        let converted = usable.then(|| entered.expressed_in(calendar)).flatten();
                        let text = match (usable, converted) {
                            (false, _) => "–".to_string(),
                            (true, Some(date)) => date.literal(&i18n),
                            (true, None) => i18n.t("tools.converter.unexpressible"),
                        };
                        rsx! {
                            div {
                                key: "{key}",
                                class: if calendar == entered.calendar { "stats-tile tools-converter-result active" } else { "stats-tile tools-converter-result" },
                                span { class: "stats-tile-label", {i18n.t(key)} }
                                span { class: "tools-converter-date", "{text}" }
                                if calendar == entered.calendar && usable {
                                    span { class: "stats-tile-detail", {i18n.t("tools.converter.entered")} }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(day) = day_of_week {
                p { class: "tools-converter-weekday",
                    {i18n.t_args("tools.converter.weekday", &[("day", &i18n.t(&format!("stats.weekday.{day}")))])}
                }
            }
        }
    }
}

// ── Date in words ───────────────────────────────────────────────────────

/// The date a text is written from: the first date entered, in the
/// Gregorian or Julian calendar it was entered in, any other calendar's
/// date read in the Gregorian one. `None` while the entry is not a date.
fn words_date(parts: &DateParts) -> Option<(Ymd, Calendar)> {
    if parts.is_empty() || parts.validate().is_some() {
        return None;
    }
    let parts = parts.resolved();
    let parts = match parts.calendar {
        Calendar::Gregorian | Calendar::Julian => parts,
        _ => parts.expressed_in(Calendar::Gregorian)?,
    };
    Some((
        Ymd {
            year: parts.year?,
            month: parts.month,
            day: parts.day.filter(|_| parts.month.is_some()),
        },
        parts.calendar,
    ))
}

/// A Hebrew or Republican date as entered, in its own calendar, which the
/// languages write it in; `None` for another calendar or while the entry is
/// not a date.
fn native_date(parts: &DateParts) -> Option<(Ymd, Calendar)> {
    if parts.is_empty() || parts.validate().is_some() {
        return None;
    }
    let parts = parts.resolved();
    matches!(
        parts.calendar,
        Calendar::Hebrew | Calendar::FrenchRepublican
    )
    .then_some((
        Ymd {
            year: parts.year?,
            month: parts.month,
            day: parts.day.filter(|_| parts.month.is_some()),
        },
        parts.calendar,
    ))
}

/// How the dates are written beyond what is entered: the page's options.
#[derive(Debug, Clone, Copy, PartialEq)]
struct WordsOptions {
    form: Form,
    start: YearStart,
    /// The year in both styles when they differ.
    double: bool,
    /// Latin's classical subtractive forms.
    classical: bool,
}

/// The i18n key naming a year style.
fn style_key(start: YearStart) -> &'static str {
    match start {
        YearStart::January => "tools.words.style.january",
        YearStart::Annunciation => "tools.words.style.annunciation",
        YearStart::Christmas => "tools.words.style.christmas",
        YearStart::Easter => "tools.words.style.easter",
    }
}

/// The year styles the page offers, by their value in its select.
const YEAR_STYLES: [(&str, YearStart); 4] = [
    ("january", YearStart::January),
    ("annunciation", YearStart::Annunciation),
    ("christmas", YearStart::Christmas),
    ("easter", YearStart::Easter),
];

/// The date written out in every language and in Latin, with the feast of
/// the day and the Latin's parts; or why it cannot be. `date` is the
/// Gregorian or Julian date, `native` the Hebrew or Republican one entered.
fn written_dates(
    i18n: &I18n,
    entered: &DateParts,
    date: Option<(Ymd, Calendar)>,
    native: Option<(Ymd, Calendar)>,
    options: WordsOptions,
) -> Element {
    let empty = |key: &str| rsx! { p { class: "stats-empty", {i18n.t(key)} } };
    let Some((ymd, calendar)) = date else {
        return empty(if entered.is_empty() {
            "tools.words.enter"
        } else {
            "tools.words.out_of_range"
        });
    };
    let styled = ymd.in_style(options.start, calendar);
    let double = (options.double && styled.year != ymd.year)
        .then(|| date_words::double_year(styled.year, ymd.year));
    let style = Style {
        double: double.as_deref(),
        classical: options.classical,
    };
    let Some(latin) = date_words::latin_parts(styled, options.classical) else {
        return empty("tools.words.out_of_range");
    };
    let in_language = |language: Language| {
        native
            .and_then(|(day, cal)| date_words::written_in(language, cal, day, options.form))
            .or_else(|| date_words::written(language, styled, options.form, style))
            .unwrap_or_default()
    };
    let feast = date_words::feast(calendar, ymd);
    rsx! {
        div { class: "stats-card copy-card tools-words",
            for language in Language::available() {
                CopyField {
                    key: "{language.code()}",
                    label: language.native_name().to_string(),
                    value: in_language(language),
                    multiline: false,
                }
            }
            CopyField {
                label: i18n.t("tools.words.latin"),
                value: date_words::latin(styled, options.form, style).unwrap_or_default(),
                multiline: false,
            }
            if let Some(reckoning) = date_words::latin_roman_reckoning(calendar, styled) {
                CopyField {
                    label: i18n.t("tools.words.roman_reckoning"),
                    value: reckoning,
                    multiline: false,
                }
            }
            if let Some(feast) = feast {
                CopyField {
                    label: i18n.t("tools.words.feast"),
                    value: feast.to_string(),
                    multiline: false,
                }
            }
        }
        {latin_parts_table(i18n, styled, calendar, &latin, options.start, double.as_deref())}
    }
}

/// How the Latin date is made: each part's figure, word and numeral, and the
/// calendar and style it is read in.
fn latin_parts_table(
    i18n: &I18n,
    ymd: Ymd,
    calendar: Calendar,
    latin: &date_words::LatinParts,
    start: YearStart,
    double: Option<&str>,
) -> Element {
    let calendar_key = if calendar == Calendar::Julian {
        "calendar.julian"
    } else {
        "calendar.gregorian"
    };
    let year = double.map_or_else(|| ymd.year.to_string(), str::to_string);
    rsx! {
        table { class: "stats-table tools-words-parts",
            caption { {i18n.t("tools.words.parts")} }
            tbody {
                if let Some((day, word, numeral)) = &latin.day {
                    tr {
                        th { {i18n.t("tools.words.part.day")} }
                        td { "{day} = {word} = {numeral}" }
                    }
                }
                if let (Some((word, numeral)), Some(month)) = (&latin.month, ymd.month) {
                    tr {
                        th { {i18n.t("tools.words.part.month")} }
                        td { "{month} = {word} = {numeral}" }
                    }
                }
                tr {
                    th { {i18n.t("tools.words.part.year")} }
                    td { "{year} = {latin.year.0} = {latin.year.1}" }
                }
                tr {
                    th { {i18n.t("tools.words.part.calendar")} }
                    td {
                        {i18n.t(calendar_key)}
                        if start != YearStart::January {
                            " · "
                            {i18n.t(style_key(start))}
                        }
                    }
                }
            }
        }
    }
}

/// The date tool of the Tools page once the words it writes and reads are
/// at hand: the web build fetches the year words of every language and the
/// reading words only here (`docs/architecture.md` §7.1).
#[component]
fn DateWords() -> Element {
    let i18n = use_i18n();
    let words = use_ui_resource("date_words", move || async move {
        crate::i18n::load_date_words()
            .await
            .map_err(|_| i18n.t("tools.words.load_failed"))
    });
    TOOL.show(&i18n, words, |()| rsx! { DateWordsTool {} })
}

/// A date written out in every interface language and in Latin, and a
/// written date read back into the date input (`docs/ui-tools.md` §8).
#[component]
fn DateWordsTool() -> Element {
    let i18n = use_i18n();
    let mut parts = use_signal(DateParts::default);
    let mut form = use_signal(|| Form::Long);
    let mut start = use_signal(|| YearStart::January);
    let mut double = use_signal(|| false);
    let mut classical = use_signal(|| false);
    let mut text = use_signal(String::new);
    let mut read_error = use_signal(|| None::<&'static str>);

    let entered = parts();
    let date = words_date(&entered);
    let options = WordsOptions {
        form: form(),
        start: start(),
        double: double(),
        classical: classical(),
    };
    let calendar_note = match (entered.calendar, date) {
        (Calendar::Hebrew | Calendar::FrenchRepublican, Some(_)) => {
            Some(i18n.t("tools.words.read_as_gregorian"))
        }
        _ => None,
    };

    let mut read = move || match date_words::read(&text()) {
        Ok(found) => {
            parts.set(DateParts {
                year: Some(found.year),
                month: found.month,
                day: found.day,
                ..DateParts::default()
            });
            read_error.set(None);
        }
        Err(error) => read_error.set(Some(error.key())),
    };

    let outputs = written_dates(&i18n, &entered, date, native_date(&entered), options);

    rsx! {
        section { class: "stats-section",
            {heading(&i18n, "words")}
            div { class: "stats-card tools-converter-input",
                DateInput { parts, i18n, on_change: move |_| read_error.set(None) }
            }
            div { class: "tools-controls",
                label { class: "stats-interval",
                    {i18n.t("tools.words.form")}
                    select {
                        value: if form() == Form::Long { "long" } else { "short" },
                        onchange: move |e| form.set(if e.value() == "short" { Form::Short } else { Form::Long }),
                        option { value: "long", {i18n.t("tools.words.form.long")} }
                        option { value: "short", {i18n.t("tools.words.form.short")} }
                    }
                }
                label { class: "stats-interval",
                    {i18n.t("tools.words.style")}
                    select {
                        value: YEAR_STYLES.iter().find(|(_, s)| *s == start()).map_or("january", |(v, _)| *v),
                        onchange: move |e| {
                            let chosen = YEAR_STYLES.iter().find(|(v, _)| *v == e.value());
                            start.set(chosen.map_or(YearStart::January, |(_, s)| *s));
                        },
                        for (value, style) in YEAR_STYLES {
                            option { key: "{value}", value, {i18n.t(style_key(style))} }
                        }
                    }
                }
                label { class: "stats-option tools-filter",
                    input {
                        r#type: "checkbox",
                        checked: double(),
                        disabled: start() == YearStart::January,
                        onchange: move |e: Event<FormData>| double.set(e.checked()),
                    }
                    {i18n.t("tools.words.double")}
                }
                label { class: "stats-option tools-filter",
                    input {
                        r#type: "checkbox",
                        checked: classical(),
                        onchange: move |e: Event<FormData>| classical.set(e.checked()),
                    }
                    {i18n.t("tools.words.classical")}
                }
            }
            if let Some(note) = calendar_note {
                p { class: "stats-note", "{note}" }
            }
            {outputs}
            h3 { class: "stats-card-title tools-words-read-title", {i18n.t("tools.words.read_title")} }
            p { class: "tools-intro", {i18n.t("tools.words.read_intro")} }
            div { class: "tools-words-read",
                TextInput {
                    r#type: "text",
                    value: "{text}",
                    placeholder: i18n.t("tools.words.read_placeholder"),
                    aria_label: i18n.t("tools.words.read_title"),
                    on_input: move |typed: String| {
                        text.set(typed);
                        read_error.set(None);
                    },
                    on_keydown: move |e: Event<KeyboardData>| {
                        if e.key() == Key::Enter {
                            read();
                        }
                    },
                }
                button {
                    class: "btn btn-primary btn-sm",
                    disabled: text().trim().is_empty(),
                    onclick: move |_| read(),
                    {i18n.t("tools.words.read")}
                }
            }
            if let Some(key) = read_error() {
                div { class: "error-msg", {i18n.t(key)} }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A filiation anomaly names the two events it compared with their
    /// dates, a baptism standing in for the parent's birth reading as one.
    #[test]
    fn a_filiation_anomaly_names_the_events_and_dates_compared() {
        let i18n = I18n::new(crate::i18n::Language::try_from_code("fr").unwrap());
        let recorded = |value: &str| -> crate::api::RecordDate {
            serde_json::from_value(serde_json::json!({
                "value": value, "value2": null, "qualifier": "exact",
                "calendar": "gregorian", "sort": null
            }))
            .expect("a date")
        };
        let anomaly: Anomaly = serde_json::from_value(serde_json::json!({
            "persons": [], "family_id": null, "places": [], "value": null,
            "event_type": "birth", "other_event_type": "baptism",
            "date": recorded("22 OCT 1669"), "other_date": recorded("9 FEB 1674"),
            "text": null
        }))
        .expect("an anomaly");
        let detail = anomaly_detail(&i18n, "parent_born_after_child", &anomaly);
        assert!(detail.contains("(enfant) : 22 oct. 1669"), "{detail}");
        assert!(detail.contains("(parent) : 9 févr. 1674"), "{detail}");
        assert!(detail.to_lowercase().contains("baptême"), "{detail}");
        assert!(!detail.contains('\u{2194}'), "{detail}");
    }

    #[test]
    fn a_complete_date_has_a_weekday_in_every_calendar() {
        // 14 July 1789 was a Tuesday; 25 messidor an II a Sunday
        // (13 July 1794).
        let gregorian = DateParts {
            year: Some(1789),
            month: Some(7),
            day: Some(14),
            ..Default::default()
        };
        assert_eq!(weekday(&gregorian), Some(2));
        let republican = DateParts {
            calendar: Calendar::FrenchRepublican,
            year: Some(2),
            month: Some(10),
            day: Some(25),
            ..Default::default()
        };
        assert_eq!(weekday(&republican), Some(7));
    }

    #[test]
    fn a_date_is_written_from_its_gregorian_or_julian_form() {
        let republican = DateParts {
            calendar: Calendar::FrenchRepublican,
            year: Some(2),
            month: Some(10),
            day: Some(25),
            ..Default::default()
        };
        assert_eq!(
            words_date(&republican),
            Some((
                Ymd {
                    year: 1794,
                    month: Some(7),
                    day: Some(13)
                },
                Calendar::Gregorian
            ))
        );
        let julian = DateParts {
            calendar: Calendar::Julian,
            year: Some(1650),
            month: Some(2),
            day: Some(2),
            ..Default::default()
        };
        assert_eq!(words_date(&julian).map(|(_, c)| c), Some(Calendar::Julian));
        assert_eq!(words_date(&DateParts::default()), None);
    }

    #[test]
    fn a_partial_or_uncertain_date_has_no_weekday() {
        let year_only = DateParts {
            year: Some(1789),
            ..Default::default()
        };
        assert_eq!(weekday(&year_only), None);
        let about = DateParts {
            qualifier: DateQualifier::About,
            year: Some(1789),
            month: Some(7),
            day: Some(14),
            ..Default::default()
        };
        assert_eq!(weekday(&about), None);
    }
}
