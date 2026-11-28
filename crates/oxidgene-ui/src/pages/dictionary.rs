//! Dictionary page: index of family names, sources, places, and
//! occupations across a tree, each paired with a usage count, plus the
//! family-name editor (rename, merge, particle re-cut). See
//! `docs/ui-dictionary.md`.

use std::collections::HashSet;

use dioxus::prelude::*;
use oxidgene_core::types::{RecordKind, split_surname_at_head, split_surname_particle};
use uuid::Uuid;

use crate::api::SuggestionField;
use crate::api::{
    ApiClient, ApiError, DictionaryEntry, PersonUsageEntry, PlaceDictionaryEntry,
    SourceDictionaryEntry, SourceGroupEntry,
};
use crate::components::context_menu::{MenuButton, MenuClose, use_menu_shortcut};
use crate::components::empty_state::EmptyState;
use crate::components::modal::Modal;
use crate::components::pager::{DEFAULT_PER_PAGE, PageSize, PageSizeSelect, Pagination};
use crate::components::pedigree_chart::format_lifespan;
use crate::components::resource_view::{ResourceView, Skeleton, SkeletonShape, retry_of};
use crate::components::source_forms::SourceEditor;
use crate::components::suggest_input::ValueInput;
use crate::components::tabs::Tabs;
use crate::components::tags::{
    MenuTarget, RecordMenu, RecordMenuButton, RecordTagMenu, TagBadges, is_enter_or_space,
    stop_row_activation, stop_row_press, use_record_menu,
};
use crate::components::text_field::TextInput;
use crate::components::tree_page::{ToolPageFrame, use_tree_page};
use crate::i18n::{I18n, use_i18n};
use crate::nav_history::{use_restored_view, use_saved_view};
use crate::pages::dictionary_descent::FamilyNameUnfolded;
use crate::pages::dictionary_editors::{OccupationEditor, PlaceEditor};
use crate::pages::dictionary_media::DictionaryMedia;
use crate::pages::dictionary_tags::DictionaryTags;
use crate::permissions::{IfCan, Permission, use_tree_permissions};
use crate::prefs::{SortParticles, use_sort_particles};
use crate::router::Route;
use crate::ui_observability::{
    UiLoadTrace, UiPage, use_traced_resource, use_ui_load_trace, use_ui_trace,
};
use crate::writes::use_write_generations;

/// Above this many filtered entries, selecting the "All" page size shows a
/// perf warning instead of silently rendering everything.
const LARGE_LIST_THRESHOLD: usize = 500;

/// One step of the Sources tab's smart drill-down (ui-dictionary.md §8.10):
/// the group a reader clicked, which is either a branch label (the titles
/// starting with it) or the exact-title group of a level (the titles equal to
/// its prefix, a final list).
#[derive(Debug, Clone, PartialEq, Eq)]
enum DrillStep {
    Prefix(String),
    Exact(String),
}

impl DrillStep {
    /// The label of the group clicked.
    fn label(&self) -> &str {
        match self {
            Self::Prefix(label) | Self::Exact(label) => label,
        }
    }
}

/// The Sources tab's smart drill-down is either showing the next level of
/// prefix groups, or — once a prefix's count is small enough — the final
/// flat list of matching sources. Both variants carry the *resolved*
/// prefix (the backend auto-skips forced single-choice levels, so this may
/// be longer than the last prefix the user actually clicked — see
/// ui-dictionary.md §8.10). Whichever mode is active is decided by the
/// backend (`groups` empty means "fetch the list"), or by the step clicked
/// when it is an exact-title group.
#[derive(Debug, Clone)]
enum SourcesView {
    Groups {
        prefix: String,
        total: i64,
        groups: Vec<SourceGroupEntry>,
    },
    List {
        prefix: String,
        sources: Vec<SourceDictionaryEntry>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DictTab {
    FamilyNames,
    Sources,
    Repositories,
    Places,
    Occupations,
    Media,
    Tags,
}

impl DictTab {
    /// The tabs in their order, each with its label's key.
    const ALL: [(Self, &'static str); 7] = [
        (Self::FamilyNames, "dictionary.tab.family_names"),
        (Self::Sources, "dictionary.tab.sources"),
        (Self::Repositories, "dictionary.tab.repositories"),
        (Self::Places, "dictionary.tab.places"),
        (Self::Occupations, "dictionary.tab.occupations"),
        (Self::Media, "dictionary.tab.media"),
        (Self::Tags, "dictionary.tab.tags"),
    ];

    /// The tab's name in the address (docs/ui-dictionary.md §14).
    const fn key(self) -> &'static str {
        match self {
            Self::FamilyNames => "names",
            Self::Sources => "sources",
            Self::Repositories => "repositories",
            Self::Places => "places",
            Self::Occupations => "occupations",
            Self::Media => "media",
            Self::Tags => "tags",
        }
    }

    /// The tab an address names.
    fn named(key: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .map(|(tab, _)| *tab)
            .find(|tab| tab.key() == key)
    }

    /// The tabs offered to a viewer, who knows the tags or not: a Visitor
    /// has no Tags tab (docs/authorization.md §3.2).
    fn offered(reads_tags: bool) -> impl Iterator<Item = (Self, &'static str)> {
        Self::ALL
            .into_iter()
            .filter(move |(tab, _)| reads_tags || *tab != Self::Tags)
    }
}

/// The family name the editor is open on (see [`FamilyNameEditor`]).
///
/// `value` is the surname as listed, particle included — the only stable
/// identity of a dictionary entry, and what the API matches rows on.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FamilyNameEdit {
    value: String,
    /// Persons carrying the name on any of their names, so the dialog can say
    /// what a re-cut is about to touch before it touches it.
    count: i64,
    /// Those carrying it as their primary name: the ones a rename reaches.
    primary_count: i64,
    /// Where the name is cut today; empty when it has no particle.
    current_particle: String,
}

impl FamilyNameEdit {
    fn new(entry: &DictionaryEntry) -> Self {
        Self {
            value: entry.value.clone(),
            count: entry.count,
            primary_count: entry.primary_count.unwrap_or(entry.count),
            current_particle: entry_particle_split(entry)
                .map(|(particle, _)| particle)
                .unwrap_or_default(),
        }
    }
}

/// Identifies which row's usage accordion is currently expanded.
#[derive(Debug, Clone, PartialEq, Eq)]
enum UsageKey {
    FamilyName(String),
    Source(Uuid),
    Place(Uuid),
    Occupation(String),
}

/// The sources level under the last step clicked (none: the root): its
/// groups, or its sources when it has no group left. The backend resolves the
/// drill-down itself, auto-skipping any forced single-choice levels — the
/// prefix returned may be longer than the step's label. An exact-title group
/// is a final list, asked for by its title. See ui-dictionary.md §8.10.
async fn load_sources_view(
    api: &ApiClient,
    tid: Uuid,
    step: Option<&DrillStep>,
) -> Result<SourcesView, ApiError> {
    if let Some(DrillStep::Exact(title)) = step {
        let sources = api.dictionary_sources_exact(tid, title).await?;
        return Ok(SourcesView::List {
            prefix: title.clone(),
            sources,
        });
    }
    let query_prefix = step.map_or("", DrillStep::label);
    let resolved = api.dictionary_source_groups(tid, query_prefix).await?;
    if !resolved.groups.is_empty() {
        return Ok(SourcesView::Groups {
            prefix: resolved.prefix,
            total: resolved.total,
            groups: resolved.groups,
        });
    }
    // The last level comes with its sources.
    let sources = resolved.sources.unwrap_or_default();
    Ok(SourcesView::List {
        prefix: resolved.prefix,
        sources,
    })
}

/// Whether the row `key` shows its list of persons: a family name shows its
/// descent instead (§7.2), loaded apart, unless its alphabetical list is
/// chosen.
fn lists_usage(key: Option<&UsageKey>, alphabetical: bool) -> bool {
    alphabetical || !matches!(key, Some(UsageKey::FamilyName(_)))
}

/// The persons behind a dictionary row; none when they cannot be read.
async fn load_usage(api: &ApiClient, tid: Uuid, key: &UsageKey) -> Vec<PersonUsageEntry> {
    match key {
        UsageKey::FamilyName(value) => api.dictionary_family_name_usage(tid, value).await,
        UsageKey::Source(id) => api.dictionary_source_usage(tid, *id).await,
        UsageKey::Place(id) => api.dictionary_place_usage(tid, *id).await,
        UsageKey::Occupation(value) => api.dictionary_occupation_usage(tid, value).await,
    }
    .unwrap_or_default()
}

/// The value tabs opened so far: each one's data is asked for the first
/// time it shows, then kept.
#[derive(Clone, Copy)]
struct OpenedTabs {
    family_names: Signal<bool>,
    sources: Signal<bool>,
    places: Signal<bool>,
    occupations: Signal<bool>,
}

impl OpenedTabs {
    fn family_names(&self) -> bool {
        (self.family_names)()
    }
    fn sources(&self) -> bool {
        (self.sources)()
    }
    fn places(&self) -> bool {
        (self.places)()
    }
    fn occupations(&self) -> bool {
        (self.occupations)()
    }

    /// Marks `tab` opened, once: reopening it changes nothing, so its data
    /// is not asked again.
    fn open(&self, tab: DictTab) {
        let mut opened = match tab {
            DictTab::FamilyNames => self.family_names,
            DictTab::Sources => self.sources,
            DictTab::Places => self.places,
            DictTab::Occupations => self.occupations,
            DictTab::Repositories | DictTab::Media | DictTab::Tags => return,
        };
        if !*opened.peek() {
            opened.set(true);
        }
    }
}

/// The tabs opened so far, the page opening on `first`.
fn use_opened_tabs(first: DictTab) -> OpenedTabs {
    OpenedTabs {
        family_names: use_signal(|| first == DictTab::FamilyNames),
        sources: use_signal(|| first == DictTab::Sources),
        places: use_signal(|| first == DictTab::Places),
        occupations: use_signal(|| first == DictTab::Occupations),
    }
}

/// What the reader was looking at, kept with the page's history entry so
/// that coming back to it — from the pedigree a usage list led to, say —
/// finds the tab, filters, page and open entry as they were left.
#[derive(Debug, Clone, PartialEq)]
struct DictionaryView {
    tab: DictTab,
    quick: String,
    letter: Option<char>,
    page_size: PageSize,
    page: usize,
    expanded: Option<UsageKey>,
    /// An unfolded family name shows its alphabetical list rather than its
    /// descent.
    alphabetical: bool,
    source_history: Vec<DrillStep>,
}

impl Default for DictionaryView {
    fn default() -> Self {
        Self {
            tab: DictTab::FamilyNames,
            quick: String::new(),
            letter: None,
            page_size: PageSize::Fixed(DEFAULT_PER_PAGE),
            page: 1,
            expanded: None,
            alphabetical: false,
            source_history: Vec::new(),
        }
    }
}

/// How the history names the dictionary: the tab, then the entry whose
/// usage is open, as the loaded lists name it.
fn history_subject(
    i18n: &I18n,
    tab: DictTab,
    expanded: Option<&UsageKey>,
    places: &FiledEntries<PlaceDictionaryEntry>,
    sources: Option<&SourcesView>,
) -> String {
    let tab_label = DictTab::ALL
        .iter()
        .find(|(t, _)| *t == tab)
        .map(|(_, key)| i18n.t(key))
        .unwrap_or_default();
    let entry = match expanded {
        Some(UsageKey::FamilyName(value) | UsageKey::Occupation(value)) => Some(value.clone()),
        Some(UsageKey::Place(id)) => places
            .entries
            .iter()
            .find(|entry| entry.place.id == *id)
            .map(|entry| entry.place.name.clone()),
        Some(UsageKey::Source(id)) => match sources {
            Some(SourcesView::List { sources, .. }) => sources
                .iter()
                .find(|entry| entry.source.id == *id)
                .map(|entry| entry.source.title.clone()),
            _ => None,
        },
        None => None,
    };
    match entry {
        Some(entry) => i18n.t_args(
            "nav_history.entry",
            &[("page", tab_label.as_str()), ("subject", entry.as_str())],
        ),
        None => tab_label,
    }
}

/// A row the Dictionary opens on: the record's id, on its tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecordTarget {
    Source(Uuid),
    Place(Uuid),
    Repository(Uuid),
}

impl RecordTarget {
    fn tab(self) -> DictTab {
        match self {
            RecordTarget::Source(_) => DictTab::Sources,
            RecordTarget::Place(_) => DictTab::Places,
            RecordTarget::Repository(_) => DictTab::Repositories,
        }
    }
}

/// Scrolls the row `dom_id` into view and moves the focus to it. The row may
/// render a moment after the data it waits for, so the script retries for a
/// few seconds before it gives up. The row may also be rendered again by the
/// change that revealed it, which takes the focus with the old element: a few
/// passes after the first one focus it again, but only when the focus has been
/// lost to the document, so a focus the reader moved stays where it is.
pub(crate) fn reveal_row(dom_id: &str) {
    document::eval(&format!(
        "(function reveal(left, passes) {{ const row = document.getElementById('{dom_id}'); if (!row) {{ if (left > 0) {{ setTimeout(() => reveal(left - 1, passes), 50); }} return; }} const lost = !document.activeElement || document.activeElement === document.body; if (passes === undefined || lost) {{ row.scrollIntoView({{ block: 'center' }}); row.focus(); }} if (passes === undefined) {{ setTimeout(() => reveal(0, 3), 250); }} else if (passes > 0) {{ setTimeout(() => reveal(0, passes - 1), 250); }} }})(100);"
    ));
}

/// The most levels a walk down the Sources tab takes: the tab's own levels are
/// few (each one a real branch), so this only guards against a loop.
const MAX_DRILL_LEVELS: usize = 256;

/// The step of a drill-down level that holds `title`, the group a reader
/// clicking it would push. A title equal to the level's `prefix` is held by
/// the exact-title group, labelled with the prefix; any other is held by the
/// group reaching past it. The backend groups titles uppercased, and so does
/// the comparison. `None` when no group holds the title.
fn drill_step(title: &str, prefix: &str, groups: &[SourceGroupEntry]) -> Option<DrillStep> {
    let title = title.to_uppercase();
    if title == prefix.to_uppercase() {
        return groups
            .iter()
            .find(|group| group.label == prefix)
            .map(|group| DrillStep::Exact(group.label.clone()));
    }
    let prefix_len = prefix.chars().count();
    groups
        .iter()
        .find(|group| title.starts_with(&group.label) && group.label.chars().count() > prefix_len)
        .map(|group| DrillStep::Prefix(group.label.clone()))
}

/// The labels a reader clicking down the Sources tab would push to reach the
/// row of source `id`: each level asks the tab's own question
/// (`dictionary_source_groups`) and takes the group holding the title, until
/// the level is the final list. `None` when the tree holds no such source, or
/// when the final list does not hold it (a source deleted since). The source is
/// looked up through the sources list filtered by its id, so an unknown id
/// finds none rather than failing a request, and nothing else of the tree's
/// sources is read. See ui-dictionary.md §8 and §17.
async fn locate_source(
    api: &ApiClient,
    tid: Uuid,
    id: Uuid,
) -> Result<Option<Vec<DrillStep>>, ApiError> {
    let Some(source) = api.find_source_by_id(tid, id).await? else {
        return Ok(None);
    };
    let title = source.title;
    let mut path: Vec<DrillStep> = Vec::new();
    let mut query = String::new();
    for _ in 0..MAX_DRILL_LEVELS {
        let level = api.dictionary_source_groups(tid, &query).await?;
        if level.groups.is_empty() {
            let listed = level.sources.unwrap_or_default();
            return Ok(listed
                .iter()
                .any(|entry| entry.source.id == id)
                .then_some(path));
        }
        let Some(step) = drill_step(&title, &level.prefix, &level.groups) else {
            return Ok(None);
        };
        match step {
            DrillStep::Exact(label) => {
                // The exact-title group is a final list: the source is in it
                // when its title is asked for.
                let exact = api.dictionary_sources_exact(tid, &label).await?;
                path.push(DrillStep::Exact(label));
                return Ok(exact
                    .iter()
                    .any(|entry| entry.source.id == id)
                    .then_some(path));
            }
            DrillStep::Prefix(label) => {
                query.clone_from(&label);
                path.push(DrillStep::Prefix(label));
            }
        }
    }
    Ok(None)
}

/// Where place `id` shows on the Places tab: the letter it files under (none
/// when its first character is not an ASCII letter, the tab then showing all
/// places), and its index among the places shown under that letter, in the
/// tab's order.
fn place_position<'a>(
    names: impl Iterator<Item = (Uuid, &'a str)>,
    id: Uuid,
) -> Option<(Option<char>, usize)> {
    let names: Vec<(Uuid, &str)> = names.collect();
    let name = names.iter().find(|(entry, _)| *entry == id)?.1;
    let letter = name
        .chars()
        .next()
        .map(|c| c.to_ascii_uppercase())
        .filter(char::is_ascii_uppercase);
    let index = names
        .iter()
        .filter(|(_, name)| matches_filters(name, name, "", letter))
        .position(|(entry, _)| *entry == id)?;
    Some((letter, index))
}

/// A value tab's data: `None` until the tab is first opened, then the
/// aggregation's answer.
type TabResource<T> = Resource<Option<Result<T, ApiError>>>;

/// How a tab of the Dictionary shows its own load.
pub(crate) const TAB: ResourceView =
    ResourceView::section(SkeletonShape::Rows).labelled("dictionary.loading");

/// Why a tab's load failed, once it did.
fn tab_failure<T>(resource: TabResource<T>, i18n: &I18n) -> Option<String> {
    match &*resource.read() {
        Some(Some(Err(error))) => Some(error.message(i18n)),
        _ => None,
    }
}

/// What a source's link found: the source asked for, and the clicks that
/// reach its row (see `locate_source`).
type SourceWalk = Resource<Option<(Uuid, Result<Option<Vec<DrillStep>>, ApiError>)>>;

/// The view the page opens on: a record's route opens its tab's root, any
/// other route the view the reader left, when coming back to it.
fn opening_view(record_route: bool, restored: Option<DictionaryView>) -> DictionaryView {
    if record_route {
        DictionaryView::default()
    } else {
        restored.unwrap_or_default()
    }
}

/// The source a link asks for, if it asks for one.
fn source_of(target: Option<RecordTarget>) -> Option<Uuid> {
    match target {
        Some(RecordTarget::Source(id)) => Some(id),
        _ => None,
    }
}

/// The repository a link asks for, if it asks for one.
fn repository_of(target: Option<RecordTarget>) -> Option<Uuid> {
    match target {
        Some(RecordTarget::Repository(id)) => Some(id),
        _ => None,
    }
}

/// The same page asked for another tab by its address while it is open: a
/// tab chosen (which has already shown it), the history's Back and Forward,
/// a link. A bare address is the family names; a tag asks for the Tags tab
/// itself.
fn use_landing(
    landing: Option<DictTab>,
    tag_requested: bool,
    mut active_tab: Signal<DictTab>,
    opened: OpenedTabs,
) {
    let mut applied = use_signal(|| landing);
    if applied() == landing {
        return;
    }
    applied.set(landing);
    if tag_requested {
        return;
    }
    let wanted = landing.unwrap_or(DictTab::FamilyNames);
    opened.open(wanted);
    if *active_tab.peek() != wanted {
        active_tab.set(wanted);
    }
}

/// The row a link asked for, until the page has shown it. The same page asked
/// for another row while it is open shows that row's tab.
fn use_record_request(
    record: Option<RecordTarget>,
    landing_tab: DictTab,
    mut active_tab: Signal<DictTab>,
) -> Signal<Option<RecordTarget>> {
    let mut applied = use_signal(|| record);
    let mut pending = use_signal(|| record);
    if record != applied() {
        applied.set(record);
        pending.set(record);
        active_tab.set(record.map_or(landing_tab, RecordTarget::tab));
    }
    pending
}

/// Resets the filters, paging and expansion when the reader switches tabs.
fn switch_tab(
    mut prev_tab: Signal<DictTab>,
    active: DictTab,
    mut pending: Signal<Option<RecordTarget>>,
    view: TabView,
    mut source_history: Signal<Vec<DrillStep>>,
) {
    if prev_tab() == active {
        return;
    }
    // A repository's link is taken by the Repositories tab, which keeps it
    // while shown. Leaving the tab takes the request back, so returning to
    // the tab later shows the row as the reader left it.
    if prev_tab() == DictTab::Repositories && repository_of(pending()).is_some() {
        pending.set(None);
    }
    prev_tab.set(active);
    let TabView {
        letter: mut letter_filter,
        quick: mut quick_filter,
        mut page,
        mut expanded,
        ..
    } = view;
    quick_filter.set(String::new());
    letter_filter.set(None);
    page.set(1);
    expanded.set(None);
    // Only when there is something to clear: setting it marks it changed,
    // which re-ran the Sources request the tab switch had just sent.
    if !source_history.peek().is_empty() {
        source_history.set(Vec::new());
    }
}

/// A source's link: the clicks that reach its row, found before the tab
/// replays them (see `locate_source`).
fn use_source_walk(
    trace: UiLoadTrace,
    api: ApiClient,
    tree_id: Signal<Option<Uuid>>,
    pending: Signal<Option<RecordTarget>>,
) -> SourceWalk {
    use_traced_resource(trace, "source_path", move || {
        let api = api.clone();
        let tid = tree_id();
        let asked = source_of(pending());
        async move {
            let (Some(id), Some(tid)) = (asked, tid) else {
                return None;
            };
            Some((id, locate_source(&api, tid, id).await))
        }
    })
}

/// A source's link: the tab replays the clicks that reach the source, then
/// shows its row unfolded and focused. A source that is not in the tree
/// leaves the tab on its root.
fn use_source_landing(
    mut pending: Signal<Option<RecordTarget>>,
    source_walk: SourceWalk,
    mut source_history: Signal<Vec<DrillStep>>,
    mut expanded: Signal<Option<UsageKey>>,
) {
    use_effect(move || {
        let Some(RecordTarget::Source(asked)) = pending() else {
            return;
        };
        let walk = source_walk.read();
        let Some(Some((id, found))) = &*walk else {
            return;
        };
        if *id != asked {
            return;
        }
        match found {
            Ok(Some(path)) => {
                source_history.set(path.clone());
                expanded.set(Some(UsageKey::Source(asked)));
                reveal_row(&format!("dict-source-{asked}"));
            }
            _ => source_history.set(Vec::new()),
        }
        pending.set(None);
    });
}

/// The filters and paging of the tab shown, which a tab switch resets and a
/// place's link sets.
#[derive(Clone, Copy)]
struct TabView {
    letter: Signal<Option<char>>,
    quick: Signal<String>,
    page_size: Signal<PageSize>,
    page: Signal<usize>,
    expanded: Signal<Option<UsageKey>>,
}

/// A place's link: once the places are in, the tab shows the place's letter
/// and page, its row unfolded and focused. A place that is not in the tree
/// leaves the tab on its root.
fn use_place_landing(
    mut pending: Signal<Option<RecordTarget>>,
    places: TabResource<Vec<PlaceDictionaryEntry>>,
    view: TabView,
) {
    use_effect(move || {
        let Some(RecordTarget::Place(id)) = pending() else {
            return;
        };
        let read = places.read();
        let Some(Some(Ok(entries))) = &*read else {
            return;
        };
        pending.set(None);
        let Some((letter, index)) = place_position(
            entries
                .iter()
                .map(|entry| (entry.place.id, entry.place.name.as_str())),
            id,
        ) else {
            return;
        };
        let TabView {
            letter: mut letter_filter,
            quick: mut quick_filter,
            mut page_size,
            mut page,
            mut expanded,
        } = view;
        letter_filter.set(letter);
        quick_filter.set(String::new());
        page_size.set(PageSize::Fixed(DEFAULT_PER_PAGE));
        page.set(index / DEFAULT_PER_PAGE + 1);
        expanded.set(Some(UsageKey::Place(id)));
        reveal_row(&format!("dict-place-{id}"));
    });
}

/// What the segments after `dictionary` ask the page to open on
/// (docs/ui-dictionary.md §14).
#[derive(Debug, Default, PartialEq)]
struct Opening {
    /// A tag to unfold in the Tags tab.
    tag: Option<String>,
    /// The tab, when the address names one: none opens the tab the reader
    /// left, or the family names.
    landing: Option<DictTab>,
    /// A row to open on, in its tab.
    record: Option<RecordTarget>,
    /// Whether the address is a record's: it opens the tab's root, not the
    /// view the reader left, when the record is not there.
    record_route: bool,
}

impl Opening {
    /// The opening an address asks for. A segment the page does not know is
    /// left aside: an address is never an error page.
    fn of(path: &[String]) -> Self {
        let segment = |index: usize| path.get(index).map(String::as_str);
        let Some(tab) = segment(0).and_then(DictTab::named) else {
            return Self::default();
        };
        let id = segment(1);
        match (tab, id) {
            (DictTab::Tags, Some(tag)) => Self {
                tag: Some(tag.to_owned()),
                ..Self::default()
            },
            (DictTab::Sources | DictTab::Places | DictTab::Repositories, Some(id)) => {
                let id = id.parse::<Uuid>().ok();
                Self {
                    landing: Some(tab),
                    record: id.map(|id| match tab {
                        DictTab::Sources => RecordTarget::Source(id),
                        DictTab::Places => RecordTarget::Place(id),
                        _ => RecordTarget::Repository(id),
                    }),
                    record_route: true,
                    ..Self::default()
                }
            }
            _ => Self {
                landing: Some(tab),
                ..Self::default()
            },
        }
    }
}

/// The Dictionary page of a tree, open on what the segments of its address
/// name: a tab, and a tag or a record's row in it.
#[component]
pub fn Dictionary(tree_id: String, path: Vec<String>) -> Element {
    use_ui_load_trace(UiPage::Dictionary);
    let Opening {
        tag,
        landing,
        record,
        record_route,
    } = Opening::of(&path);
    rsx! { DictionaryPage { tree_id, tag, landing, record, record_route } }
}

#[component]
fn DictionaryPage(
    tree_id: String,
    tag: Option<String>,
    landing: Option<DictTab>,
    record: Option<RecordTarget>,
    record_route: bool,
) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let nav = navigator();
    // The trace the route component opened is provided above this page.
    let load_trace = use_ui_trace();

    let mut tree_id_parsed = use_signal(|| tree_id.parse::<Uuid>().ok());
    let new_parsed = tree_id.parse::<Uuid>().ok();
    let tree_changed = new_parsed != *tree_id_parsed.peek();
    if tree_changed {
        *tree_id_parsed.write() = new_parsed;
    }

    // A tag the page was opened on (a chip or a dot elsewhere) shows the Tags
    // tab with that tag unfolded, even when the history holds another view.
    let requested_tag = tag.as_deref().and_then(|raw| raw.parse::<Uuid>().ok());
    let mut applied_tag = use_signal(|| requested_tag);

    // The view the reader left here, when coming back through the history. A
    // row's link opens its tab on that row's own view, not on the one left.
    let restored_view = use_restored_view::<DictionaryView>();
    // A record's route opens on the tab's root, as does a record that is not
    // there (its id does not parse, or it is unknown); only the other routes
    // reopen the view the reader left.
    let restored = opening_view(record_route, restored_view);
    // The tab the page opens on, unless a tag asks for the Tags tab: the tab
    // the route asks for, else the tab the reader left.
    let landing_tab = landing.unwrap_or(restored.tab);
    let mut active_tab = use_signal(|| requested_tag.map_or(landing_tab, |_| DictTab::Tags));
    // The same page asked for another tag while it is open.
    if requested_tag.is_some_and(|tag| applied_tag() != Some(tag)) {
        applied_tag.set(requested_tag);
        active_tab.set(DictTab::Tags);
    }
    let pending = use_record_request(record, landing_tab, active_tab);
    let quick_filter = use_signal(|| restored.quick.clone());
    let letter_filter = use_signal(|| restored.letter);
    let page_size = use_signal(|| restored.page_size);
    let current_page = use_signal(|| restored.page);
    let expanded = use_signal(|| restored.expanded.clone());
    let alphabetical = use_signal(|| restored.alphabetical);
    // Sources tab drill-down history: each entry is a branch label the user
    // clicked (see ui-dictionary.md §8.10). Empty = "All sources" root.
    let mut source_history = use_signal(|| restored.source_history.clone());
    use_saved_view(move || DictionaryView {
        tab: active_tab(),
        quick: quick_filter(),
        letter: letter_filter(),
        page_size: page_size(),
        page: current_page(),
        expanded: expanded(),
        alphabetical: alphabetical(),
        source_history: source_history(),
    });

    // Reset filters/pagination/expansion when switching tabs.
    let prev_tab = use_signal(|| landing_tab);
    let view = TabView {
        letter: letter_filter,
        quick: quick_filter,
        page_size,
        page: current_page,
        expanded,
    };
    switch_tab(prev_tab, active_tab(), pending, view, source_history);

    // Scroll back to the top of the scrollable content area whenever the
    // page changes (pagination, or a filter/tab switch resetting to page
    // 1). Without this, a scroll position picked up while browsing a long
    // list (e.g. to reach the pagination controls at the bottom) persists
    // onto the next, possibly much shorter, result set — leaving the tabs
    // and filter toolbar scrolled out of view above the visible area.
    use_effect(move || {
        current_page();
        document::eval(
            "document.querySelector('.sub-page-content')?.scrollTo({ top: 0, behavior: 'instant' });",
        );
    });

    // ── Data fetching (one aggregation call per tab) ──
    let page = use_tree_page(&tree_id);

    let writes = use_write_generations();
    let api_fn = api.clone();
    let sort_particles = use_sort_particles();
    let mut family_name_edit = use_signal(|| None::<FamilyNameEdit>);
    let mut occupation_edit = use_signal(|| None::<DictionaryEntry>);
    let mut place_edit = use_signal(|| None::<Uuid>);
    let mut source_edit = use_signal(|| None::<Uuid>);

    // Each tab asks for its data the first time it is opened, not when the
    // page opens: a tree's dictionary is four aggregations over all of it.
    let opened = use_opened_tabs(landing_tab);

    use_landing(landing, requested_tag.is_some(), active_tab, opened);

    let mut family_names_resource =
        use_traced_resource(load_trace.clone(), "family_names", move || {
            let api = api_fn.clone();
            let tid = tree_id_parsed();
            let _written = writes.tree_of(tid);
            let wanted = opened.family_names();
            async move {
                if !wanted {
                    return None;
                }
                let Some(tid) = tid else {
                    return Some(Err(ApiError::invalid_tree_id()));
                };
                Some(api.dictionary_family_names(tid).await)
            }
        });

    let api_occ = api.clone();
    let mut occupations_resource =
        use_traced_resource(load_trace.clone(), "occupations", move || {
            let api = api_occ.clone();
            let tid = tree_id_parsed();
            let _written = writes.tree_of(tid);
            let wanted = opened.occupations();
            async move {
                if !wanted {
                    return None;
                }
                let Some(tid) = tid else {
                    return Some(Err(ApiError::invalid_tree_id()));
                };
                Some(api.dictionary_occupations(tid).await)
            }
        });

    let api_src = api.clone();
    let mut sources_view_resource = use_traced_resource(load_trace.clone(), "sources", move || {
        let api = api_src.clone();
        let tid = tree_id_parsed();
        let _written = writes.tree_of(tid);
        let step = source_history().last().cloned();
        let wanted = opened.sources() && source_of(pending()).is_none();
        async move {
            if !wanted {
                return None;
            }
            let Some(tid) = tid else {
                return Some(Err(ApiError::invalid_tree_id()));
            };
            Some(load_sources_view(&api, tid, step.as_ref()).await)
        }
    });

    // A source's link: the clicks that reach its row, found before the tab
    // replays them (see `locate_source`).
    let source_walk = use_source_walk(load_trace.clone(), api.clone(), tree_id_parsed, pending);

    let api_place = api.clone();
    let mut places_resource = use_traced_resource(load_trace.clone(), "places", move || {
        let api = api_place.clone();
        let tid = tree_id_parsed();
        let _written = writes.tree_of(tid);
        let wanted = opened.places();
        async move {
            if !wanted {
                return None;
            }
            let Some(tid) = tid else {
                return Some(Err(ApiError::invalid_tree_id()));
            };
            Some(api.dictionary_places(tid).await)
        }
    });

    if tree_changed {
        family_names_resource.restart();
        occupations_resource.restart();
        source_history.set(Vec::new());
        sources_view_resource.restart();
        places_resource.restart();
    }

    // ── Usage drill-down for the currently expanded row ──
    //
    // Tagged with the `UsageKey` it was fetched for: `use_resource` keeps
    // returning the last *completed* value while a new fetch (for a
    // different key) is in flight, so an untagged `Vec<PersonUsageEntry>`
    // briefly — and, if the two fetches race, sometimes persistently —
    // rendered the previous row's people under the newly expanded row.
    // `render_usage_accordion` only trusts a value whose tag matches the
    // row it's rendering, and shows a loading state otherwise.
    let api_usage = api.clone();
    let usage_resource = use_traced_resource(load_trace.clone(), "usage", move || {
        let api = api_usage.clone();
        let key = expanded();
        let tid = tree_id_parsed();
        let _written = writes.tree_of(tid);
        let listed = lists_usage(key.as_ref(), alphabetical());
        async move {
            let (Some(key), Some(tid), true) = (key.clone(), tid, listed) else {
                return (None, Vec::new());
            };
            let people = load_usage(&api, tid, &key).await;
            (Some(key), people)
        }
    });

    // Filed once per fetch, so a keystroke in the quick filter re-filters an
    // already-sorted list instead of re-cloning and re-sorting the dictionary.
    let filed_family_names = use_filed_values(family_names_resource, sort_particles);
    let filed_occupations = use_filed_values(occupations_resource, sort_particles);
    let filed_places = use_filed_places(places_resource);

    use_source_landing(pending, source_walk, source_history, expanded);
    use_place_landing(pending, places_resource, view);

    let record_menu = use_record_menu();
    // A Visitor knows no tags: the Tags tab is not theirs.
    let reads_tags = use_tree_permissions().can(Permission::ReadTags);
    let ctx = TabContext {
        i18n,
        tree_id: &tree_id,
        filters: ListFilters {
            quick: quick_filter,
            letter: letter_filter,
            page_size,
            page: current_page,
        },
        expanded,
        alphabetical,
        usage_people: usage_resource,
        record_menu,
    };

    // The repository the Repositories tab opens on, until the reader leaves it.
    let open_repository = repository_of(pending());

    // ── Render ──
    let tabs_tree = tree_id.clone();
    rsx! {
        ToolPageFrame {
            tree_id: tree_id.clone(),
            tree_name: page.name(),
            title: i18n.t("dictionary.breadcrumb"),
            subject: history_subject(
                &i18n,
                active_tab(),
                expanded().as_ref(),
                &filed_places.read(),
                sources_view_resource.read().as_ref().and_then(Option::as_ref).and_then(|view| view.as_ref().ok()),
            ),
            selected_person_id: page.selected_person_id,
            Tabs {
                tabs: DictTab::offered(reads_tags)
                    .map(|(tab, label)| (tab, i18n.t(label)))
                    .collect::<Vec<_>>(),
                current: Some(active_tab()),
                on_select: move |tab: DictTab| {
                    opened.open(tab);
                    active_tab.set(tab);
                    nav.push(crate::router::dictionary_route(tabs_tree.clone(), &[tab.key()]));
                },
            }

            match active_tab() {
                DictTab::FamilyNames => render_value_tab(
                    ctx,
                    ValueTab {
                        resource: family_names_resource,
                        empty_key: "dictionary.no_entries_family_names",
                        navigable: true,
                        sort_particles,
                        on_edit: EventHandler::new(move |entry: DictionaryEntry| {
                            family_name_edit.set(Some(FamilyNameEdit::new(&entry)));
                        }),
                        filed: filed_family_names,
                    },
                ),
                DictTab::Occupations => render_value_tab(
                    ctx,
                    ValueTab {
                        resource: occupations_resource,
                        empty_key: "dictionary.no_entries_occupations",
                        navigable: false,
                        sort_particles,
                        on_edit: EventHandler::new(move |entry: DictionaryEntry| {
                            occupation_edit.set(Some(entry));
                        }),
                        filed: filed_occupations,
                    },
                ),
                DictTab::Sources => {
                    render_sources_tab(ctx, source_history, sources_view_resource)
                }
                // Its own module: a list of its own, edited in place.
                DictTab::Repositories => tree_module(tree_id_parsed(), |tree_id| {
                    rsx! {
                        crate::pages::dictionary_repositories::DictionaryRepositories {
                            tree_id,
                            open: open_repository,
                        }
                    }
                }),
                DictTab::Places => render_places_tab(ctx, places_resource, filed_places),
                // Its own module: server-paginated, with filters of its own.
                DictTab::Media => tree_module(tree_id_parsed(), |tree_id| {
                    rsx! { DictionaryMedia { tree_id } }
                }),
                // Its own module: the vocabulary, with its records unfolded.
                // Keyed by the requested tag, so another tag opens unfolded.
                DictTab::Tags => tree_module(tree_id_parsed(), |tree_id| {
                    rsx! {
                        IfCan { permission: Permission::ReadTags,
                            DictionaryTags {
                                key: "{requested_tag.map(|id| id.to_string()).unwrap_or_default()}",
                                tree_id,
                                open_tag: requested_tag,
                            }
                        }
                    }
                }),
            }

            if let Some(tid) = tree_id_parsed() {
                RecordTagMenu {
                    tree_id: tid,
                    menu: record_menu,
                    edits: vec![RecordKind::Source, RecordKind::Place],
                    on_edit: move |target: MenuTarget| match target.kind {
                        RecordKind::Place => place_edit.set(Some(target.record_id)),
                        _ => source_edit.set(Some(target.record_id)),
                    },
                }
            }

            if let (Some(source_id), Some(tid)) = (source_edit(), tree_id_parsed()) {
                SourceEditor {
                    key: "{source_id}",
                    tree_id: tid,
                    source_id,
                    on_close: move |()| source_edit.set(None),
                    on_saved: move |()| source_edit.set(None),
                }
            }

            if let Some(tid) = tree_id_parsed() {
                {render_bulk_editors(tid, BulkEditors {
                    occupation: occupation_edit,
                    place: place_edit,
                    occupations: filed_occupations,
                    places: filed_places,
                })}
            }

            if let (Some(edit), Some(tid)) = (family_name_edit(), tree_id_parsed()) {
                FamilyNameEditor {
                    key: "{edit.value}",
                    tree_id: tid,
                    edit,
                    known: filed_family_names,
                    on_close: move |()| family_name_edit.set(None),
                    on_saved: move |()| family_name_edit.set(None),
                }
            }
        }
    }
}

/// The occupation and place editors of the page, and what they edit.
struct BulkEditors {
    occupation: Signal<Option<DictionaryEntry>>,
    place: Signal<Option<Uuid>>,
    occupations: Memo<FiledEntries<DictionaryEntry>>,
    places: Memo<FiledEntries<PlaceDictionaryEntry>>,
}

/// The occupation editor (§10.1) or the place editor (§9.1), when one is
/// open; its tab reads again by itself once it saved.
fn render_bulk_editors(tree_id: Uuid, editors: BulkEditors) -> Element {
    let BulkEditors {
        occupation: mut occupation_edit,
        place: mut place_edit,
        occupations,
        places,
    } = editors;
    let place = place_edit().and_then(|id| {
        places
            .read()
            .entries
            .iter()
            .find(|e| e.place.id == id)
            .map(|e| e.place.clone())
    });
    rsx! {
        if let Some(entry) = occupation_edit() {
            OccupationEditor {
                key: "{entry.value}",
                tree_id,
                entry,
                known: occupations.read().entries.clone(),
                on_close: move |()| occupation_edit.set(None),
                on_saved: move |()| occupation_edit.set(None),
            }
        }
        if let Some(place) = place {
            PlaceEditor {
                key: "{place.id}",
                tree_id,
                place,
                known: places.read().entries.clone(),
                on_close: move |()| place_edit.set(None),
                on_saved: move |()| place_edit.set(None),
            }
        }
    }
}

/// A tab that is its own module, shown once the tree id has parsed.
fn tree_module(tree_id: Option<Uuid>, module: impl FnOnce(Uuid) -> Element) -> Element {
    match tree_id {
        Some(tree_id) => module(tree_id),
        None => rsx! {},
    }
}

/// The particle the editor shows: the merged name's cut, else what was
/// typed, else the particle detected in a new name (`renamed_to`), else the
/// entry's own.
fn shown_particle(
    target: Option<&DictionaryEntry>,
    typed: Option<String>,
    renamed_to: Option<&str>,
    edit: &FamilyNameEdit,
) -> String {
    match (target, typed, renamed_to) {
        (Some(target), _, _) => entry_particle_split(target)
            .map(|(particle, _)| particle)
            .unwrap_or_default(),
        (None, Some(typed), _) => typed,
        (None, None, Some(name)) => split_surname_particle(name).0.unwrap_or_default(),
        (None, None, None) => edit.current_particle.clone(),
    }
}

/// Renames `value` to `new_value`, cut after `particle` when one was typed.
async fn rename(
    api: &ApiClient,
    tree_id: Uuid,
    value: &str,
    new_value: &str,
    particle: Option<&str>,
) -> Result<(), ApiError> {
    api.rename_family_name(tree_id, value, new_value, particle)
        .await
        .map(|_| ())
}

/// Cuts `value` after `particle`.
async fn recut(
    api: &ApiClient,
    tree_id: Uuid,
    value: &str,
    particle: &str,
) -> Result<(), ApiError> {
    api.set_family_name_particle(tree_id, value, particle)
        .await
        .map(|_| ())
}

/// How the name will be cut and filed, or why it cannot be cut so.
fn cut_preview(i18n: I18n, preview: Option<&(Option<String>, String)>, new_value: &str) -> Element {
    match preview {
        Some((particle, root)) => rsx! {
            div { class: "dict-particle-preview",
                div { class: "dict-particle-preview-row",
                    span { class: "dict-particle-preview-key", {i18n.t("dictionary.particle.preview_particle")} }
                    span { class: "dict-particle-preview-val",
                        {particle.clone().unwrap_or_else(|| i18n.t("dictionary.particle.none"))}
                    }
                }
                div { class: "dict-particle-preview-row",
                    span { class: "dict-particle-preview-key", {i18n.t("dictionary.particle.preview_root")} }
                    span { class: "dict-particle-preview-val", "{root}" }
                }
                div { class: "dict-particle-preview-row",
                    span { class: "dict-particle-preview-key", {i18n.t("dictionary.particle.preview_files_under")} }
                    span { class: "dict-particle-preview-val",
                        {root.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default()}
                    }
                }
            }
        },
        None if new_value.is_empty() => rsx! {},
        None => rsx! {
            div { class: "error-msg",
                {i18n.t_args("dictionary.particle.not_at_head", &[("name", new_value)])}
            }
        },
    }
}

/// The family-name editor: renames a surname across the persons whose main
/// name carries it, or re-cuts it between particle and root when the name is
/// left as it is. See ui-dictionary.md §7.1.
///
/// Shows what the edit will produce before applying it, because it touches
/// every person carrying the name at once.
#[component]
fn FamilyNameEditor(
    tree_id: Uuid,
    edit: FamilyNameEdit,
    /// Every listed family name, to tell a rename from a merge.
    known: Memo<FiledEntries<DictionaryEntry>>,
    on_close: EventHandler<()>,
    on_saved: EventHandler<()>,
) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let name = use_signal(|| edit.value.clone());
    // What the user typed in the particle field; `None` while it follows the
    // name. Changing the name drops it, since a particle only fits the name it
    // was typed for.
    let mut typed_particle = use_signal(|| None::<String>);
    let mut error = use_signal(|| None::<String>);
    let mut saving = use_signal(|| false);

    let new_value = name().trim().to_string();
    let renaming = new_value != edit.value;
    // Renaming into a listed name merges into it, with the cut it already has.
    let target: Option<DictionaryEntry> = renaming
        .then(|| {
            known
                .read()
                .entries
                .iter()
                .find(|e| e.value == new_value)
                .cloned()
        })
        .flatten();
    let particle = shown_particle(
        target.as_ref(),
        typed_particle(),
        renaming.then_some(new_value.as_str()),
        &edit,
    );
    // The particle must already sit at the head of the name: the edit only
    // chooses where to cut, so anything else is rejected before it is sent.
    let preview = split_surname_at_head(&new_value, &particle).filter(|_| !new_value.is_empty());
    let others = (edit.count - edit.primary_count).max(0) as usize;
    let can_apply = preview.is_some() && !saving() && (!renaming || edit.primary_count > 0);

    let apply = {
        let edit = edit.clone();
        let new_value = new_value.clone();
        let particle = particle.clone();
        // Sent only when typed: otherwise the server picks the very cut the
        // preview shows — the merged name's, or the detected one.
        let sent_particle = if target.is_some() {
            None
        } else {
            typed_particle()
        };
        move |_| {
            let api = api.clone();
            let (value, new_value, particle, sent_particle) = (
                edit.value.clone(),
                new_value.clone(),
                particle.clone(),
                sent_particle.clone(),
            );
            saving.set(true);
            error.set(None);
            spawn(async move {
                let result = if renaming {
                    rename(&api, tree_id, &value, &new_value, sent_particle.as_deref()).await
                } else {
                    recut(&api, tree_id, &value, &particle).await
                };
                match result {
                    Ok(()) => {
                        crate::components::toast::success(i18n.t("toast.saved"));
                        on_saved.call(());
                    }
                    Err(e) => {
                        saving.set(false);
                        error.set(Some(e.message(&i18n)));
                    }
                }
            });
        }
    };

    rsx! {
        Modal {
            class: "dict-edit-modal",
            label: i18n.t("dictionary.family_name.title"),
            on_close,

            div { class: "dict-edit-header",
                h2 { {i18n.t("dictionary.family_name.title")} }
                button {
                    class: "person-form-close",
                    onclick: move |_| on_close.call(()),
                    "✕"
                }
            }

            div { class: "dict-particle-body",
                p { class: "dict-particle-intro",
                    {i18n.t_args("dictionary.family_name.intro", &[("name", &edit.value)])}
                }

                div { class: "form-group",
                    label { {i18n.t("dictionary.family_name.name_label")} }
                    ValueInput {
                        value: name,
                        tree_id,
                        field: SuggestionField::FamilyNames,
                        surname: true,
                        on_change: move |()| {
                            typed_particle.set(None);
                            error.set(None);
                        },
                    }
                }

                if renaming {
                    p { class: "dict-particle-scope",
                        {i18n.t_plural("dictionary.family_name.rename_scope", edit.primary_count as usize)}
                    }
                    if others > 0 {
                        p { class: "dict-particle-hint",
                            {i18n.t_plural("dictionary.family_name.others_keep", others)}
                        }
                    }
                    if let Some(target) = &target {
                        p { class: "field-hint field-hint-warn",
                            {i18n.t_args(
                                &i18n.plural_key("dictionary.family_name.merge", target.count as usize),
                                &[("name", &target.value), ("count", &target.count.to_string())],
                            )}
                        }
                    }
                } else {
                    p { class: "dict-particle-scope",
                        {i18n.t_plural("dictionary.particle.scope", edit.count as usize)}
                    }
                }

                div { class: "form-group",
                    label { {i18n.t("dictionary.particle.label")} }
                    TextInput {
                        r#type: "text",
                        value: "{particle}",
                        disabled: target.is_some(),
                        placeholder: "{i18n.t(\"dictionary.particle.placeholder\")}",
                        on_input: move |text: String| {
                            typed_particle.set(Some(text));
                            error.set(None);
                        },
                    }
                    if target.is_some() {
                        p { class: "dict-particle-hint",
                            {i18n.t_args("dictionary.family_name.merge_particle", &[("name", &new_value)])}
                        }
                    } else if !renaming {
                        p { class: "dict-particle-hint", {i18n.t("dictionary.particle.hint")} }
                    }
                }

                {cut_preview(i18n, preview.as_ref(), &new_value)}

                if let Some(err) = error() {
                    div { class: "error-msg", "{err}" }
                }
            }

            div { class: "modal-actions",
                button {
                    class: "td-btn",
                    onclick: move |_| on_close.call(()),
                    {i18n.t("common.cancel")}
                }
                button {
                    class: "td-btn td-btn-primary",
                    disabled: !can_apply,
                    onclick: apply,
                    if saving() {
                        {i18n.t("common.saving")}
                    } else if renaming {
                        {i18n.t("dictionary.family_name.rename")}
                    } else {
                        {i18n.t("dictionary.particle.apply")}
                    }
                }
            }
        }
    }
}

// ── Shared filter/pagination helpers ─────────────────────────────────────

/// The label an entry files under, given the viewer's particle preference.
///
/// A named function rather than a closure: the returned `&str` borrows from
/// the entry, which a closure in this position cannot express.
fn filing_label(entry: &DictionaryEntry, file_by_root: bool) -> &str {
    if file_by_root {
        entry.sort_key.as_str()
    } else {
        entry.value.as_str()
    }
}

/// Recovers where an entry is currently cut, as `(particle, root)`.
///
/// The boundary comes from `sort_key` — the root the backend filed the entry
/// under — rather than from re-detecting a particle here, so a name whose
/// particle was corrected by hand still splits where the user put it.
///
/// Returns `None` when there is no particle to separate, which is every
/// occupation and most surnames.
fn entry_particle_split(entry: &DictionaryEntry) -> Option<(String, String)> {
    let value = entry.value.trim();
    let root_chars = entry.sort_key.chars().count();
    let value_chars = value.chars().count();
    if root_chars == 0 || root_chars >= value_chars {
        return None;
    }

    // Cut from the end: the particle is the head, and only the root's length
    // is known. Lowercasing can change a string's length (ß → ss), so the
    // candidate is verified rather than trusted — a mismatch just means the
    // entry is left as written.
    let split_at = value_chars - root_chars;
    let particle: String = value.chars().take(split_at).collect();
    let root: String = value.chars().skip(split_at).collect();
    if root.to_lowercase() != entry.sort_key {
        return None;
    }

    let particle = particle.trim();
    if particle.is_empty() {
        return None;
    }
    Some((particle.to_string(), root))
}

/// How an entry reads when it files under its root: root first, particle
/// parenthesised behind it — "d'Aubigné" listed under A reads "Aubigné (d')".
fn row_label(entry: &DictionaryEntry, file_by_root: bool) -> String {
    if !file_by_root {
        return entry.value.clone();
    }
    match entry_particle_split(entry) {
        Some((particle, root)) => format!("{root} ({particle})"),
        None => entry.value.clone(),
    }
}

/// `filing` decides which letter group the entry belongs to, `display` is what
/// the free-text box searches. They differ only for surnames filed under their
/// root: "de la Cruz" files under C but is still found by typing "de la".
pub(crate) fn matches_filters(
    filing: &str,
    display: &str,
    quick: &str,
    letter: Option<char>,
) -> bool {
    if let Some(l) = letter {
        let first = filing.chars().next().map(|c| c.to_ascii_uppercase());
        if first != Some(l) {
            return false;
        }
    }
    quick.is_empty() || display.to_lowercase().contains(&quick.to_lowercase())
}

/// One tab's entries, filed and indexed once per fetch.
///
/// Filing and the letter index depend on the fetched data and the filing
/// preference — never on the quick filter, which is read on every keystroke.
/// Computed inline in the render body they were redone on every render, so
/// typing four characters re-cloned, re-sorted and re-scanned the whole
/// dictionary four times. The dictionary endpoints paginate nothing: they
/// return every distinct value in the tree.
#[derive(Clone, PartialEq)]
struct FiledEntries<T> {
    entries: Vec<T>,
    letters: HashSet<char>,
}

impl<T> Default for FiledEntries<T> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            letters: HashSet::new(),
        }
    }
}

/// File a value tab's entries under the viewer's preferred key.
///
/// Entries arrive sorted by `value` (particles included). Re-file them on
/// `sort_key` when the viewer prefers surnames under their root — for
/// occupations the two are the same string, so this changes nothing.
fn use_filed_values(
    resource: TabResource<Vec<DictionaryEntry>>,
    sort_particles: SortParticles,
) -> Memo<FiledEntries<DictionaryEntry>> {
    use_memo(move || {
        let Some(Some(Ok(entries))) = &*resource.read() else {
            return FiledEntries::default();
        };
        let file_by_root = !sort_particles.0;
        let mut entries = entries.clone();
        if file_by_root {
            entries.sort_by(|a, b| a.sort_key.cmp(&b.sort_key));
        }
        let letters = available_letters(entries.iter().map(|e| filing_label(e, file_by_root)));
        FiledEntries { entries, letters }
    })
}

fn use_filed_places(
    resource: TabResource<Vec<PlaceDictionaryEntry>>,
) -> Memo<FiledEntries<PlaceDictionaryEntry>> {
    use_memo(move || {
        let Some(Some(Ok(entries))) = &*resource.read() else {
            return FiledEntries::default();
        };
        let letters = available_letters(entries.iter().map(|e| e.place.name.as_str()));
        FiledEntries {
            entries: entries.clone(),
            letters,
        }
    })
}

pub(crate) fn available_letters<'a>(labels: impl Iterator<Item = &'a str>) -> HashSet<char> {
    labels
        .filter_map(|l| l.chars().next().map(|c| c.to_ascii_uppercase()))
        .collect()
}

/// Splits a sorted, already-filtered slice into `(header_letter, item)` pairs
/// — `header_letter` is `Some` only on the first row of each letter group
/// within the page, so consecutive rows sharing a letter don't repeat it.
pub(crate) fn with_headers<'a, T>(
    items: &[&'a T],
    label_of: impl Fn(&T) -> &str,
) -> Vec<(Option<char>, &'a T)> {
    let mut out = Vec::with_capacity(items.len());
    let mut prev: Option<char> = None;
    for &item in items {
        let letter = label_of(item)
            .chars()
            .next()
            .map(|c| c.to_ascii_uppercase());
        let header = if letter != prev { letter } else { None };
        prev = letter;
        out.push((header, item));
    }
    out
}

pub(crate) fn paginate<T>(items: Vec<T>, page: usize, per_page: Option<usize>) -> Vec<T> {
    match per_page {
        None => items,
        Some(pp) => {
            let start = page.saturating_sub(1) * pp;
            items.into_iter().skip(start).take(pp).collect()
        }
    }
}

pub(crate) fn total_pages(total: usize, per_page: Option<usize>) -> usize {
    match per_page {
        None => 1,
        Some(pp) => (total + pp - 1).max(1) / pp,
    }
}

/// The filters the alphabetical tabs share: the quick filter, the letter,
/// the page size and the page shown.
#[derive(Clone, Copy)]
pub(crate) struct ListFilters {
    pub(crate) quick: Signal<String>,
    pub(crate) letter: Signal<Option<char>>,
    pub(crate) page_size: Signal<PageSize>,
    pub(crate) page: Signal<usize>,
}

/// What every tab renders with: the language, the tree, the shared filters
/// and the usage list a row expands.
#[derive(Clone, Copy)]
struct TabContext<'a> {
    i18n: I18n,
    tree_id: &'a str,
    filters: ListFilters,
    expanded: Signal<Option<UsageKey>>,
    /// An unfolded family name shows its alphabetical list, not its descent.
    alphabetical: Signal<bool>,
    usage_people: Resource<(Option<UsageKey>, Vec<PersonUsageEntry>)>,
    /// The menu of the sources' and places' rows, rendered once by the page.
    record_menu: RecordMenu,
}

/// A tab of plain values with their counts: family names or occupations.
struct ValueTab {
    resource: TabResource<Vec<DictionaryEntry>>,
    empty_key: &'static str,
    /// Family names (rather than occupations) key their usage list.
    navigable: bool,
    sort_particles: SortParticles,
    /// Opens the tab's editor on a value.
    on_edit: EventHandler<DictionaryEntry>,
    filed: Memo<FiledEntries<DictionaryEntry>>,
}

// ── Shared toolbar (alphabet index + quick filter + page size + count) ──

pub(crate) fn render_toolbar(
    i18n: I18n,
    letters: &HashSet<char>,
    filters: ListFilters,
    total_filtered: usize,
) -> Element {
    render_toolbar_with(i18n, letters, filters, total_filtered, None)
}

/// The shared toolbar, with `action` (a tab's add button) in the filter row
/// beside the quick filter.
pub(crate) fn render_toolbar_with(
    i18n: I18n,
    letters: &HashSet<char>,
    filters: ListFilters,
    total_filtered: usize,
    action: Option<Element>,
) -> Element {
    let ListFilters {
        quick: mut quick_filter,
        letter: mut letter_filter,
        mut page_size,
        page: mut current_page,
    } = filters;
    rsx! {
        div { class: "dict-alphabet",
            div { class: "dict-letter-strip",
                button {
                    class: if letter_filter().is_none() { "dict-letter-btn active" } else { "dict-letter-btn" },
                    onclick: move |_| {
                        letter_filter.set(None);
                        current_page.set(1);
                    },
                    {i18n.t("dictionary.letter_all")}
                }
                for c in ('A'..='Z') {
                    button {
                        key: "{c}",
                        class: if letter_filter() == Some(c) { "dict-letter-btn active" } else { "dict-letter-btn" },
                        disabled: !letters.contains(&c),
                        onclick: move |_| {
                            letter_filter.set(Some(c));
                            current_page.set(1);
                        },
                        "{c}"
                    }
                }
            }
            span { class: "sr-count dict-total-count", {i18n.t_plural("dictionary.count", total_filtered)} }
        }
        div { class: "dict-filter-row",
            TextInput {
                r#type: "text",
                class: "dict-filter-input",
                placeholder: "{i18n.t(\"dictionary.filter_placeholder\")}",
                value: "{quick_filter}",
                on_input: move |text: String| {
                    quick_filter.set(text);
                    current_page.set(1);
                },
            }
            {action}
            PageSizeSelect {
                value: page_size(),
                on_change: move |size: PageSize| {
                    page_size.set(size);
                    current_page.set(1);
                },
            }
        }
        if page_size() == PageSize::All && total_filtered > LARGE_LIST_THRESHOLD {
            div { class: "dict-warning",
                {i18n.t_args("dictionary.large_list_warning", &[("count", &total_filtered.to_string())])}
            }
        }
    }
}

pub(crate) fn render_clear_filters(i18n: I18n, filters: ListFilters) -> Element {
    let ListFilters {
        quick: mut quick_filter,
        letter: mut letter_filter,
        page: mut current_page,
        ..
    } = filters;
    rsx! {
        EmptyState {
            action: rsx! {
                button {
                    class: "sr-clear-filters",
                    onclick: move |_| {
                        quick_filter.set(String::new());
                        letter_filter.set(None);
                        current_page.set(1);
                    },
                    {i18n.t("dictionary.clear_filter")}
                }
            },
            p { {i18n.t("dictionary.no_matches")} }
        }
    }
}

/// Renders a usage-list entry as "SURNAME Given" — surname uppercased and
/// first, matching genealogical convention — falling back to a localized
/// placeholder when both name parts are missing.
pub(crate) fn surname_first(entry: &PersonUsageEntry, i18n: &I18n) -> String {
    let surname = entry.surname.as_deref().map(str::to_uppercase);
    let given = entry.given_names.as_deref();
    match (surname, given) {
        (Some(s), Some(g)) => format!("{s} {g}"),
        (Some(s), None) => s,
        (None, Some(g)) => g.to_string(),
        (None, None) => i18n.t("common.unnamed"),
    }
}

/// A person of a usage list: "SURNAME Given names" and the muted lifespan,
/// linking to the person on the tree page.
pub(crate) fn person_usage_link(i18n: I18n, tree_id: &str, entry: &PersonUsageEntry) -> Element {
    rsx! {
        Link {
            key: "{entry.person_id}",
            to: Route::TreeDetail { tree_id: tree_id.to_string(), person: Some(entry.person_id.to_string()) },
            class: "dict-accordion-item",
            {person_usage_parts(i18n, entry)}
        }
    }
}

/// The name and the muted lifespan of a person, as a usage list line shows
/// them. Shared by the links to a person and the persons a line names.
pub(crate) fn person_usage_parts(i18n: I18n, entry: &PersonUsageEntry) -> Element {
    let (birth, death) = entry.lifespan_years();
    let lifespan = format_lifespan(i18n.dates(), birth, death);
    rsx! {
        span { class: "dict-accordion-name", {surname_first(entry, &i18n)} }
        if !lifespan.is_empty() {
            span { class: "dict-accordion-dates", "{lifespan}" }
        }
    }
}

fn render_usage_accordion(
    i18n: I18n,
    tree_id: &str,
    expected_key: &UsageKey,
    people: Resource<(Option<UsageKey>, Vec<PersonUsageEntry>)>,
) -> Element {
    rsx! {
        div { class: "dict-accordion",
            {render_usage_list(i18n, tree_id, expected_key, people)}
        }
    }
}

/// The persons of an unfolded row, as they arrive.
fn render_usage_list(
    i18n: I18n,
    tree_id: &str,
    expected_key: &UsageKey,
    people: Resource<(Option<UsageKey>, Vec<PersonUsageEntry>)>,
) -> Element {
    let snapshot = people.read();
    // Ignore a resolved value fetched for a different (typically the
    // previously expanded) row — see the comment on `usage_resource`.
    let current = match &*snapshot {
        Some((Some(key), list)) if key == expected_key => Some(list),
        _ => None,
    };
    match current {
        Some(list) if !list.is_empty() => rsx! {
            for entry in list.iter() {
                {person_usage_link(i18n, tree_id, entry)}
            }
        },
        Some(_) => rsx! {
            div { class: "dict-accordion-empty", {i18n.t("dictionary.usage_empty")} }
        },
        None => rsx! {
            Skeleton {}
        },
    }
}

// ── Family Names / Occupations tab (plain value + count) ────────────────

/// One value of the Family Names or Occupations tab: its label and count, its
/// Edit menu, and its fold state. A click or Enter folds it; a right click,
/// the menu key, Shift+F10 and a long press open the same Edit menu as its
/// trigger.
#[component]
fn ValueRow(
    entry: DictionaryEntry,
    label: String,
    count: String,
    is_open: bool,
    on_edit: EventHandler<DictionaryEntry>,
    on_toggle: EventHandler<()>,
) -> Element {
    let i18n = use_i18n();
    let shortcut = use_menu_shortcut();
    let edit_label = i18n.t("common.edit");
    // Its one entry renames the value across the tree: a merge, never a
    // scoped Editor's (docs/authorization.md §3.3).
    let renames = use_tree_permissions().can_shared(Permission::Merge);
    rsx! {
        div {
            class: "dict-row",
            tabindex: "0",
            onclick: move |_| on_toggle.call(()),
            onkeydown: move |event: Event<KeyboardData>| {
                if is_enter_or_space(&event) {
                    event.prevent_default();
                    on_toggle.call(());
                } else if renames {
                    shortcut.key(&event);
                }
            },
            oncontextmenu: move |event: Event<MouseData>| {
                if renames {
                    shortcut.right_click(&event);
                }
            },
            onpointerdown: move |event: Event<PointerData>| {
                if renames {
                    shortcut.press_start(&event);
                }
            },
            onpointerup: move |_| shortcut.press_end(),
            onpointercancel: move |_| shortcut.press_end(),
            div { class: "dict-row-main",
                span { class: "dict-row-value", "{label}" }
            }
            span { class: "dict-row-count", "{count}" }
            if renames {
                MenuButton {
                    name: label.clone(),
                    shortcut: Some(shortcut),
                    items: {
                        let entry = entry.clone();
                        let edit_label = edit_label.clone();
                        move |menu: MenuClose| rsx! {
                            button {
                                role: "menuitem",
                                class: "context-menu-item",
                                onclick: {
                                    let entry = entry.clone();
                                    move |_| {
                                        // The editor it opens takes the focus itself.
                                        menu.hand_off.call(());
                                        on_edit.call(entry.clone());
                                    }
                                },
                                "{edit_label}"
                            }
                        }
                    },
                }
            }
            span {
                class: "dict-row-chevron",
                title: "{i18n.t(\"dictionary.view_usage\")}",
                if is_open { "\u{25B2}" } else { "\u{25BC}" }
            }
        }
    }
}

fn render_value_tab(ctx: TabContext, tab: ValueTab) -> Element {
    let TabContext {
        i18n,
        tree_id,
        filters,
        mut expanded,
        alphabetical,
        usage_people,
        ..
    } = ctx;
    let ListFilters {
        quick: quick_filter,
        letter: letter_filter,
        page_size,
        page: current_page,
    } = filters;
    let tree_uuid = tree_id.parse::<Uuid>().ok();
    let ValueTab {
        resource,
        empty_key,
        navigable,
        sort_particles,
        on_edit,
        filed,
    } = tab;
    let file_by_root = !sort_particles.0;
    let filed = filed.read();
    let all_entries = &filed.entries;
    let letters = &filed.letters;

    let is_loading = !matches!(&*resource.read(), Some(Some(_)));
    let failure = tab_failure(resource, &i18n);

    let quick = quick_filter();
    let letter = letter_filter();
    let filtered: Vec<&DictionaryEntry> = all_entries
        .iter()
        .filter(|e| matches_filters(filing_label(e, file_by_root), &e.value, &quick, letter))
        .collect();
    let total_filtered = filtered.len();
    let per_page = page_size().as_option();
    let page = current_page();
    let pages = total_pages(total_filtered, per_page);
    let page_items = paginate(filtered, page, per_page);
    let rows = with_headers(&page_items, |e| filing_label(e, file_by_root));

    rsx! {
        {render_toolbar(i18n, letters, filters, total_filtered)}

        if is_loading {
            {TAB.loading()}
        } else if let Some(message) = failure {
            {TAB.failed(message, retry_of(resource))}
        } else if all_entries.is_empty() {
            EmptyState { p { {i18n.t(empty_key)} } }
        } else if rows.is_empty() {
            {render_clear_filters(i18n, filters)}
        } else {
            div { class: "dict-list",
                for (header , entry) in rows.iter() {
                    if let Some(c) = header {
                        div { key: "hdr-{c}", class: "dict-group-header", "{c}" }
                    }
                    {
                        let key = if navigable {
                            UsageKey::FamilyName(entry.value.clone())
                        } else {
                            UsageKey::Occupation(entry.value.clone())
                        };
                        let is_open = expanded() == Some(key.clone());
                        let label = row_label(entry, file_by_root);
                        rsx! {
                            div { key: "{entry.value}",
                                ValueRow {
                                    entry: (*entry).clone(),
                                    label,
                                    count: i18n.t_plural("dictionary.person_count", entry.count as usize),
                                    is_open,
                                    on_edit,
                                    on_toggle: {
                                        let key = key.clone();
                                        move |()| {
                                            if expanded() == Some(key.clone()) {
                                                expanded.set(None);
                                            } else {
                                                expanded.set(Some(key.clone()));
                                            }
                                        }
                                    },
                                }
                                if is_open {
                                    if let (true, Some(tree_uuid)) = (navigable, tree_uuid) {
                                        FamilyNameUnfolded {
                                            key: "{entry.value}",
                                            tree_id: tree_uuid,
                                            value: entry.value.clone(),
                                            alphabetical,
                                            usage: render_usage_list(i18n, tree_id, &key, usage_people),
                                        }
                                    } else {
                                        {render_usage_accordion(i18n, tree_id, &key, usage_people)}
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        Pagination { current_page, page, pages }
    }
}

// ── Sources tab — intelligent letter/prefix drill-down ──────────────────
//
// Unlike Family Names / Places / Occupations, most sources in a genealogy
// tree share long common prefixes (e.g. French "AD44 - ..." for Archives
// Départementales), making a flat A-Z index nearly useless. Instead, the
// Sources tab drills down one character at a time — only letters/prefixes
// that actually occur are ever shown — until the current prefix matches
// <= `SOURCES_DRILL_THRESHOLD` sources, at which point the full matching
// list is displayed at once (no pagination). See ui-dictionary.md §8.

fn sources_total_label(i18n: &I18n, count: usize, prefix: &str) -> String {
    let suffix = i18n.0.plural_suffix(count);
    if prefix.is_empty() {
        i18n.t_args(
            &format!("dictionary.sources_total{suffix}"),
            &[("count", &count.to_string())],
        )
    } else {
        i18n.t_args(
            &format!("dictionary.sources_total_prefix{suffix}"),
            &[("count", &count.to_string()), ("prefix", prefix)],
        )
    }
}

/// Breadcrumb above the Sources tab content: "All sources > AD44 > AD44 -
/// HOTEL - (". Each history entry is a branch the user actually chose
/// (real, multi-way choices only — see `Dictionary`'s `source_history`);
/// clicking one truncates history back to that point. If the backend
/// auto-skipped ahead of the last click (forced single-choice levels — see
/// ui-dictionary.md §8.10), the resolved `active_prefix` is appended as one
/// extra, non-clickable crumb representing where that skip landed.
fn render_sources_breadcrumb(
    i18n: I18n,
    mut history: Signal<Vec<DrillStep>>,
    mut quick_filter: Signal<String>,
    active_prefix: &str,
) -> Element {
    let hist = history();
    let last_is_active = hist.last().map(DrillStep::label) == Some(active_prefix);
    rsx! {
        div { class: "dict-src-breadcrumb",
            button {
                class: if hist.is_empty() && active_prefix.is_empty() { "dict-src-crumb active" } else { "dict-src-crumb" },
                onclick: move |_| {
                    history.set(Vec::new());
                    quick_filter.set(String::new());
                },
                {i18n.t("dictionary.sources_breadcrumb_root")}
            }
            for (i , step) in hist.iter().enumerate() {
                {
                    let idx = i;
                    let is_last_history_entry = i == hist.len() - 1;
                    let is_active = is_last_history_entry && last_is_active;
                    let label = match step {
                        DrillStep::Prefix(label) => label.clone(),
                        DrillStep::Exact(title) => {
                            i18n.t_args("dictionary.sources_exact_title", &[("title", title)])
                        }
                    };
                    rsx! {
                        span { key: "sep-{i}", class: "dict-src-crumb-sep", "\u{203A}" }
                        button {
                            class: if is_active { "dict-src-crumb active" } else { "dict-src-crumb" },
                            onclick: move |_| {
                                let mut h = history();
                                h.truncate(idx + 1);
                                history.set(h);
                                quick_filter.set(String::new());
                            },
                            "{label}"
                        }
                    }
                }
            }
            if !active_prefix.is_empty() && !last_is_active {
                span { class: "dict-src-crumb-sep", "\u{203A}" }
                span { class: "dict-src-crumb active", "{active_prefix}" }
            }
        }
    }
}

/// Renders the prefix-group buttons for the current drill-down level: only
/// groups that actually occur in this tree are ever passed in, so every
/// button is clickable (contrast with the disabled-letter A-Z index used by
/// the other tabs). Clicking a group pushes it onto `history` — the next
/// resolve request may auto-skip further forced single-choice levels beyond
/// it (see ui-dictionary.md §8.10). The group labelled with `prefix` itself
/// holds the sources titled exactly `prefix`: it pushes an exact-title step,
/// whose list is final.
fn render_sources_groups(
    i18n: I18n,
    mut history: Signal<Vec<DrillStep>>,
    prefix: &str,
    total: i64,
    groups: &[SourceGroupEntry],
    mut quick_filter: Signal<String>,
) -> Element {
    let quick = quick_filter();
    let filtered: Vec<&SourceGroupEntry> = groups
        .iter()
        .filter(|g| quick.is_empty() || g.label.to_lowercase().contains(&quick.to_lowercase()))
        .collect();

    rsx! {
        div { class: "dict-src-summary", {sources_total_label(&i18n, total.max(0) as usize, prefix)} }
        div { class: "dict-filter-row",
            TextInput {
                r#type: "text",
                class: "dict-filter-input",
                placeholder: "{i18n.t(\"dictionary.filter_placeholder\")}",
                value: "{quick_filter}",
                on_input: move |text: String| quick_filter.set(text),
            }
        }
        div { class: "dict-src-groups-label", {i18n.t("dictionary.sources_choose_letter")} }
        if filtered.is_empty() {
            EmptyState {
                action: rsx! {
                    button {
                    class: "sr-clear-filters",
                    onclick: move |_| quick_filter.set(String::new()),
                    {i18n.t("dictionary.clear_filter")}
                }
                },
                p { {i18n.t("dictionary.no_matches")} }
            }
        } else {
            div { class: "dict-letter-strip",
                for g in filtered.iter() {
                    button {
                        key: "{g.label}",
                        class: "dict-letter-btn",
                        title: if g.label == prefix { i18n.t_args("dictionary.sources_exact_title", &[("title", prefix)]) } else { String::new() },
                        onclick: {
                            let step = if g.label == prefix {
                                DrillStep::Exact(g.label.clone())
                            } else {
                                DrillStep::Prefix(g.label.clone())
                            };
                            move |_| {
                                let mut h = history();
                                h.push(step.clone());
                                history.set(h);
                                quick_filter.set(String::new());
                            }
                        },
                        "{g.label}"
                    }
                }
            }
        }
    }
}

/// Renders the final flat list once the current prefix matches
/// <= `SOURCES_DRILL_THRESHOLD` sources — no pagination, everything shown.
fn render_sources_list(ctx: TabContext, sources: &[SourceDictionaryEntry]) -> Element {
    let TabContext {
        i18n,
        tree_id,
        filters,
        mut expanded,
        usage_people,
        record_menu,
        ..
    } = ctx;
    let mut quick_filter = filters.quick;
    let quick = quick_filter();
    let filtered: Vec<&SourceDictionaryEntry> = sources
        .iter()
        .filter(|e| {
            quick.is_empty()
                || e.source
                    .title
                    .to_lowercase()
                    .contains(&quick.to_lowercase())
        })
        .collect();

    rsx! {
        div { class: "dict-src-summary", {i18n.t_plural("dictionary.count", filtered.len())} }
        div { class: "dict-filter-row",
            TextInput {
                r#type: "text",
                class: "dict-filter-input",
                placeholder: "{i18n.t(\"dictionary.filter_placeholder\")}",
                value: "{quick_filter}",
                on_input: move |text: String| quick_filter.set(text),
            }
        }

        if filtered.is_empty() {
            EmptyState {
                action: rsx! {
                    button {
                    class: "sr-clear-filters",
                    onclick: move |_| quick_filter.set(String::new()),
                    {i18n.t("dictionary.clear_filter")}
                }
                },
                p { {i18n.t("dictionary.no_matches")} }
            }
        } else {
            div { class: "dict-list",
                for entry in filtered.iter() {
                    {
                        let key = UsageKey::Source(entry.source.id);
                        let is_open = expanded() == Some(key.clone());
                        // The author, then the repositories holding the source.
                        let meta = entry
                            .source
                            .author
                            .iter()
                            .chain(entry.repositories.iter())
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(" \u{00B7} ");
                        let source_id = entry.source.id;
                        let row_id = format!("dict-source-{source_id}");
                        let source_target = MenuTarget {
                            kind: RecordKind::Source,
                            record_id: source_id,
                            tags: entry.source.tags.clone(),
                            row_id: row_id.clone(),
                        };
                        let tree_text = tree_id.to_string();
                        // A click, or Enter or Space on the row, expands it or folds it.
                        let toggle = {
                            let key = key.clone();
                            move || {
                                if expanded() == Some(key.clone()) {
                                    expanded.set(None);
                                } else {
                                    expanded.set(Some(key.clone()));
                                }
                            }
                        };
                        rsx! {
                            div { key: "{entry.source.id}",
                                div {
                                    class: "dict-row",
                                    id: "{row_id}",
                                    tabindex: "0",
                                    oncontextmenu: {
                                        let target = source_target.clone();
                                        move |event: Event<MouseData>| record_menu.open_at_pointer(&event, target.clone())
                                    },
                                    onkeydown: {
                                        let target = source_target.clone();
                                        let mut toggle = toggle.clone();
                                        move |event: Event<KeyboardData>| {
                                            if is_enter_or_space(&event) {
                                                event.prevent_default();
                                                toggle();
                                            } else {
                                                record_menu.open_from_keyboard(&event, target.clone());
                                            }
                                        }
                                    },
                                    onpointerdown: {
                                        let target = source_target.clone();
                                        move |event: Event<PointerData>| record_menu.press_start(&event, target.clone())
                                    },
                                    onpointerup: move |_| record_menu.press_end(),
                                    onpointercancel: move |_| record_menu.press_end(),
                                    onclick: {
                                        let mut toggle = toggle.clone();
                                        move |_| toggle()
                                    },
                                    div { class: "dict-row-main", onkeydown: stop_row_activation,
                                        div { class: "dict-row-line",
                                            span { class: "dict-row-value", "{entry.source.title}" }
                                            TagBadges { tree_id: tree_text, tags: entry.source.tags.clone() }
                                        }
                                        if !meta.is_empty() {
                                            span { class: "dict-row-meta", "{meta}" }
                                        }
                                    }
                                    span { class: "dict-row-count", {i18n.t_plural("dictionary.citation_count", entry.count as usize)} }
                                    RecordMenuButton {
                                        name: entry.source.title.clone(),
                                        menu: record_menu,
                                        target: source_target.clone(),
                                    }
                                    span {
                                        class: "dict-row-chevron",
                                        title: "{i18n.t(\"dictionary.view_usage\")}",
                                        onkeydown: stop_row_activation,
                                        onpointerdown: stop_row_press,
                                        if is_open { "\u{25B2}" } else { "\u{25BC}" }
                                    }
                                }
                                if is_open {
                                    {render_usage_accordion(i18n, tree_id, &key, usage_people)}
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn render_sources_tab(
    ctx: TabContext,
    history: Signal<Vec<DrillStep>>,
    resource: TabResource<SourcesView>,
) -> Element {
    let TabContext { i18n, filters, .. } = ctx;
    let quick_filter = filters.quick;
    let is_loading = !matches!(&*resource.read(), Some(Some(_)));
    let failure = tab_failure(resource, &i18n);
    let view: Option<SourcesView> = match &*resource.read() {
        Some(Some(Ok(v))) => Some(v.clone()),
        _ => None,
    };
    // Falls back to the last clicked branch while the resolve request for
    // it is still in flight, so the breadcrumb doesn't flash back to root.
    let active_prefix = match &view {
        Some(SourcesView::Groups { prefix, .. }) | Some(SourcesView::List { prefix, .. }) => {
            prefix.clone()
        }
        None => history()
            .last()
            .map(|step| step.label().to_owned())
            .unwrap_or_default(),
    };

    rsx! {
        {render_sources_breadcrumb(i18n, history, quick_filter, &active_prefix)}

        if is_loading {
            {TAB.loading()}
        } else if let Some(message) = failure {
            {TAB.failed(message, retry_of(resource))}
        } else {
            match view {
                Some(SourcesView::Groups { prefix, total, groups }) if !groups.is_empty() => {
                    render_sources_groups(i18n, history, &prefix, total, &groups, quick_filter)
                }
                Some(SourcesView::List { sources, .. }) => {
                    render_sources_list(ctx, &sources)
                }
                _ => rsx! {
                    EmptyState { p { {i18n.t("dictionary.no_entries_sources")} } }
                },
            }
        }
    }
}

// ── Places tab ────────────────────────────────────────────────────────────

fn render_places_tab(
    ctx: TabContext,
    resource: TabResource<Vec<PlaceDictionaryEntry>>,
    filed: Memo<FiledEntries<PlaceDictionaryEntry>>,
) -> Element {
    let TabContext {
        i18n,
        tree_id,
        filters,
        mut expanded,
        usage_people,
        record_menu,
        ..
    } = ctx;
    let ListFilters {
        quick: quick_filter,
        letter: letter_filter,
        page_size,
        page: current_page,
    } = filters;
    let filed = filed.read();
    let all_entries = &filed.entries;
    let letters = &filed.letters;

    let is_loading = !matches!(&*resource.read(), Some(Some(_)));
    let failure = tab_failure(resource, &i18n);

    let quick = quick_filter();
    let letter = letter_filter();
    let filtered: Vec<&PlaceDictionaryEntry> = all_entries
        .iter()
        .filter(|e| matches_filters(&e.place.name, &e.place.name, &quick, letter))
        .collect();
    let total_filtered = filtered.len();
    let per_page = page_size().as_option();
    let page = current_page();
    let pages = total_pages(total_filtered, per_page);
    let page_items = paginate(filtered, page, per_page);
    let rows = with_headers(&page_items, |e| e.place.name.as_str());

    rsx! {
        {render_toolbar(i18n, letters, filters, total_filtered)}

        if is_loading {
            {TAB.loading()}
        } else if let Some(message) = failure {
            {TAB.failed(message, retry_of(resource))}
        } else if all_entries.is_empty() {
            EmptyState { p { {i18n.t("dictionary.no_entries_places")} } }
        } else if rows.is_empty() {
            {render_clear_filters(i18n, filters)}
        } else {
            div { class: "dict-list",
                for (header , entry) in rows.iter() {
                    if let Some(c) = header {
                        div { key: "hdr-{c}", class: "dict-group-header", "{c}" }
                    }
                    {
                        let place_id = entry.place.id;
                        let key = UsageKey::Place(place_id);
                        let is_open = expanded() == Some(key.clone());
                        let has_coords = entry.place.latitude.is_some() && entry.place.longitude.is_some();
                        let row_id = format!("dict-place-{place_id}");
                        let place_target = MenuTarget {
                            kind: RecordKind::Place,
                            record_id: place_id,
                            tags: entry.place.tags.clone(),
                            row_id: row_id.clone(),
                        };
                        let tree_text = tree_id.to_string();
                        // A click, or Enter or Space on the row, unfolds its usage or folds it.
                        let toggle = {
                            let key = key.clone();
                            move || {
                                if expanded() == Some(key.clone()) {
                                    expanded.set(None);
                                } else {
                                    expanded.set(Some(key.clone()));
                                }
                            }
                        };
                        rsx! {
                            div { key: "{place_id}",
                                div {
                                    class: "dict-row",
                                    id: "{row_id}",
                                    tabindex: "0",
                                    oncontextmenu: {
                                        let target = place_target.clone();
                                        move |event: Event<MouseData>| record_menu.open_at_pointer(&event, target.clone())
                                    },
                                    onkeydown: {
                                        let target = place_target.clone();
                                        let mut toggle = toggle.clone();
                                        move |event: Event<KeyboardData>| {
                                            if is_enter_or_space(&event) {
                                                event.prevent_default();
                                                toggle();
                                            } else {
                                                record_menu.open_from_keyboard(&event, target.clone());
                                            }
                                        }
                                    },
                                    onpointerdown: {
                                        let target = place_target.clone();
                                        move |event: Event<PointerData>| record_menu.press_start(&event, target.clone())
                                    },
                                    onpointerup: move |_| record_menu.press_end(),
                                    onpointercancel: move |_| record_menu.press_end(),
                                    onclick: {
                                        let mut toggle = toggle.clone();
                                        move |_| toggle()
                                    },
                                    div { class: "dict-row-main", onkeydown: stop_row_activation,
                                        div { class: "dict-row-line",
                                            span { class: if has_coords { "dict-row-value dict-pin" } else { "dict-row-value" },
                                                if has_coords { "\u{1F4CD} " } else { "" }
                                                "{entry.place.name}"
                                            }
                                            TagBadges { tree_id: tree_text, tags: entry.place.tags.clone() }
                                        }
                                    }
                                    span { class: "dict-row-count", {i18n.t_plural("dictionary.reference_count", entry.count as usize)} }
                                    RecordMenuButton {
                                        name: entry.place.name.clone(),
                                        menu: record_menu,
                                        target: place_target.clone(),
                                    }
                                    span {
                                        class: "dict-row-chevron",
                                        title: "{i18n.t(\"dictionary.view_usage\")}",
                                        onkeydown: stop_row_activation,
                                        onpointerdown: stop_row_press,
                                        if is_open { "\u{25B2}" } else { "\u{25BC}" }
                                    }
                                }
                                if is_open {
                                    {render_usage_accordion(i18n, tree_id, &key, usage_people)}
                                }
                            }
                        }
                    }
                }
            }
        }

        Pagination { current_page, page, pages }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(label: &str) -> SourceGroupEntry {
        SourceGroupEntry {
            label: label.to_string(),
            count: 1,
        }
    }

    /// A walk takes the group its title starts with, past the level's prefix.
    #[test]
    fn drill_step_takes_the_group_holding_the_title() {
        let groups = [group("AD44 - A"), group("AD44 - H")];
        assert_eq!(
            drill_step("AD44 - Hotel - (records", "AD44 - ", &groups),
            Some(DrillStep::Prefix("AD44 - H".to_string()))
        );
        assert_eq!(drill_step("zz", "AD44 - ", &groups), None);
    }

    /// A group that does not reach past the prefix, and holds no title equal to
    /// it, is no step: the walk stops.
    #[test]
    fn drill_step_stops_on_a_group_that_makes_no_progress() {
        let groups = [group("ALPHA")];
        assert_eq!(drill_step("ALPHA BETA", "ALPHA", &groups), None);
    }

    /// A title equal to the level's prefix is held by the exact-title group
    /// beside its siblings, and the step is that group's exact-title step.
    #[test]
    fn drill_step_takes_the_exact_title_group_beside_its_siblings() {
        let groups = [group("CIVIL REGISTER"), group("CIVIL REGISTER ")];
        assert_eq!(
            drill_step("Civil register", "CIVIL REGISTER", &groups),
            Some(DrillStep::Exact("CIVIL REGISTER".to_string()))
        );
        assert_eq!(
            drill_step("Civil register - Book 2", "CIVIL REGISTER", &groups),
            Some(DrillStep::Prefix("CIVIL REGISTER ".to_string()))
        );
    }

    /// A title equal to the level's prefix finds no step when the level holds
    /// no group labelled with the prefix: the walk stops.
    #[test]
    fn drill_step_finds_no_exact_group_for_an_absent_title() {
        let groups = [group("CIVIL REGISTER ")];
        assert_eq!(
            drill_step("CIVIL REGISTER", "CIVIL REGISTER", &groups),
            None
        );
    }

    /// A place opens on its letter, at its index among that letter's places.
    #[test]
    fn place_position_files_a_place_under_its_letter() {
        let names = [
            (Uuid::from_u128(1), "Ashfield"),
            (Uuid::from_u128(2), "Brookmere"),
            (Uuid::from_u128(3), "ashford"),
            (Uuid::from_u128(4), "Ælfheim"),
        ];
        let at = |id: u128| place_position(names.iter().copied(), Uuid::from_u128(id));
        assert_eq!(at(3), Some((Some('A'), 1)));
        assert_eq!(at(2), Some((Some('B'), 0)));
        // A first letter outside A to Z files under no letter: all places show.
        assert_eq!(at(4), Some((None, 3)));
        assert_eq!(at(9), None);
    }

    fn entry(value: &str, sort_key: &str) -> DictionaryEntry {
        DictionaryEntry {
            value: value.to_string(),
            sort_key: sort_key.to_string(),
            count: 1,
            primary_count: None,
        }
    }

    #[test]
    fn the_editor_opens_on_the_names_current_cut_and_primary_carriers() {
        let mut e = entry("de la Cruz", "la cruz");
        e.count = 3;
        e.primary_count = Some(2);
        let edit = FamilyNameEdit::new(&e);
        assert_eq!(edit.current_particle, "de");
        assert_eq!((edit.count, edit.primary_count), (3, 2));
        // A server that does not report primary carriers: assume all are.
        let edit = FamilyNameEdit::new(&entry("Thornby", "thornby"));
        assert_eq!(edit.current_particle, "");
        assert_eq!(edit.primary_count, 1);
    }

    #[test]
    fn a_particle_moves_behind_the_root_when_filing_by_root() {
        // Listed under A, so the A-group reads "Aubigné (d')" rather than
        // burying the root behind a particle the sort just ignored.
        let e = entry("d'Aubigné", "aubigné");
        assert_eq!(row_label(&e, true), "Aubigné (d')");
        // Filing with particles included leaves the name as written.
        assert_eq!(row_label(&e, false), "d'Aubigné");

        let e = entry("de la Cruz", "cruz");
        assert_eq!(row_label(&e, true), "Cruz (de la)");
    }

    #[test]
    fn a_name_without_a_particle_is_left_alone() {
        let e = entry("Dupont", "dupont");
        assert_eq!(row_label(&e, true), "Dupont");
        // A surname whose leading article is part of the name files whole, so
        // there is nothing to move behind anything.
        let e = entry("Le Branch", "le branch");
        assert_eq!(row_label(&e, true), "Le Branch");
    }

    #[test]
    fn the_boundary_comes_from_the_sort_key_not_from_detection() {
        // A particle narrowed by hand: detection would say "de la", but the
        // backend filed this under "la cruz" and that is what must be shown.
        let e = entry("de la Cruz", "la cruz");
        assert_eq!(
            entry_particle_split(&e),
            Some(("de".into(), "la Cruz".into()))
        );
        assert_eq!(row_label(&e, true), "la Cruz (de)");
    }

    #[test]
    fn a_sort_key_that_does_not_match_the_value_is_ignored() {
        // Occupations file under the whole value, so nothing splits.
        assert_eq!(entry_particle_split(&entry("Baker", "baker")), None);
        // A key that is not the tail of the value (stale or unrelated) must
        // not produce a bogus split.
        assert_eq!(entry_particle_split(&entry("de la Cruz", "smith")), None);
        assert_eq!(entry_particle_split(&entry("Cruz", "de la cruz")), None);
    }
}
