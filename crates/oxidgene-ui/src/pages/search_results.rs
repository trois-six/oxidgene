//! Full-page search results powered by the server-side cache search index.
//!
//! Combines server-side accent-folded matching with genealogical filters,
//! sorting, and pagination.
//! Uses the shared tree sub-page layout and icon sidebar.

use oxidgene_contract::suggestion::SuggestionField;
use std::collections::HashMap;

use dioxus::prelude::*;
use oxidgene_core::projection::{SearchEntry, SearchResult};
use oxidgene_core::search::fold_words;
use oxidgene_core::types::TagRef;
use oxidgene_core::{EventType, Sex};
use uuid::Uuid;

use crate::api::{
    ApiClient, ApiError, CroppedSource, PersonSearchParams, SearchTargetBody, TagSummary, TagTarget,
};
use crate::components::empty_state::EmptyState;
use crate::components::event_icon::EventIcon;
use crate::components::pager::Pagination;
use crate::components::pedigree_chart::{PedigreeData, SharedPedigree};
use crate::components::person_form::FormSection;
use crate::components::print::{search_print_title, search_query};
use crate::components::resource_view::{ResourceView, SkeletonShape, retry_of};
use crate::components::search_person::{PersonSearchSummary, render_person_search_summary};
use crate::components::suggest_input::ValueInput;
use crate::components::tags::{BulkTagPicker, TagBadges, dot_style};
use crate::components::text_field::TextInput;
use crate::components::topbar_search::TopbarSearch;
use crate::components::tree_page::{ToolPageFrame, use_tree_page};
use crate::components::view_toggle::ViewToggle;
use crate::components::year_range::YearRange;
use crate::i18n::{I18n, use_i18n};
use crate::pages::search_query::{
    Criteria, FILTER_EVENT_TYPES, GenderFilter, SearchQuery, SortOrder, ViewMode, Years,
    parse_event_type,
};
use crate::permissions::{Permission, use_can, use_tree_permissions};
use crate::router::Route;
use crate::ui_observability::{
    UiLoadTrace, UiPage, use_traced_resource, use_ui_load_trace, use_ui_resource,
};
use crate::utils::event_type_label_key;
use crate::writes::use_write_generations;

/// Tags the Tags filter suggests at once.
const SUGGESTION_COUNT: usize = 8;
// ── Fields ───────────────────────────────────────────────────────────────

fn non_empty(value: String) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

fn parse_filter_year(value: &str) -> Option<i32> {
    value.trim().parse().ok()
}

fn has_search_criteria(search: &PersonSearchParams) -> bool {
    let texts = [
        &search.surname,
        &search.given_names,
        &search.occupation,
        &search.spouse_surname,
        &search.spouse_given_names,
        &search.father_surname,
        &search.father_given_names,
        &search.mother_surname,
        &search.mother_given_names,
        &search.place,
    ];
    let years = [
        search.birth_from,
        search.birth_to,
        search.death_from,
        search.death_to,
        search.event_from,
        search.event_to,
    ];
    !search.query.trim().is_empty()
        || search.sex.is_some()
        || search.event_type.is_some()
        || search.has_media
        || !search.tags.is_empty()
        || texts.iter().any(|text| text.is_some())
        || years.iter().any(Option::is_some)
}

/// How removing a filter's chip clears it.
type ClearFilter = fn(SearchFilters);

/// Whether any of `fields` holds more than blanks.
fn any_filled(fields: &[Signal<String>]) -> bool {
    fields.iter().any(|field| !field.read().trim().is_empty())
}

/// Every field of the search: the names typed in the topbar, the ones
/// searched for, the filters, the order and the view.
#[derive(Clone, Copy)]
struct SearchFilters {
    /// The view the search was launched from, which the address keeps.
    origin: Signal<String>,
    /// The next write of the address adds a history entry: the names
    /// searched are not the ones of the entry shown.
    new_search: Signal<bool>,
    last: Signal<String>,
    first: Signal<String>,
    committed_last: Signal<String>,
    committed_first: Signal<String>,
    gender: Signal<GenderFilter>,
    sort: Signal<SortOrder>,
    view: Signal<ViewMode>,
    page: Signal<usize>,
    born_from: Signal<String>,
    born_to: Signal<String>,
    died_from: Signal<String>,
    died_to: Signal<String>,
    occupation: Signal<String>,
    spouse_surname: Signal<String>,
    spouse_given_names: Signal<String>,
    father_surname: Signal<String>,
    father_given_names: Signal<String>,
    mother_surname: Signal<String>,
    mother_given_names: Signal<String>,
    place: Signal<String>,
    event_type: Signal<Option<EventType>>,
    event_from: Signal<String>,
    event_to: Signal<String>,
    has_media: Signal<bool>,
    tags: Signal<Vec<TagRef>>,
}

/// A year as its field holds it.
fn year_text(year: Option<i32>) -> String {
    year.map(|year| year.to_string()).unwrap_or_default()
}

fn use_search_filters(query: &SearchQuery) -> SearchFilters {
    SearchFilters {
        origin: use_signal(|| query.origin.clone()),
        new_search: use_signal(|| false),
        last: use_signal(|| query.last.trim().to_owned()),
        first: use_signal(|| query.first.trim().to_owned()),
        committed_last: use_signal(|| query.last.trim().to_owned()),
        committed_first: use_signal(|| query.first.trim().to_owned()),
        gender: use_signal(|| query.gender),
        sort: use_signal(|| query.sort),
        view: use_signal(|| query.view),
        page: use_signal(|| query.page),
        born_from: use_signal(|| year_text(query.born.from)),
        born_to: use_signal(|| year_text(query.born.to)),
        died_from: use_signal(|| year_text(query.died.from)),
        died_to: use_signal(|| year_text(query.died.to)),
        occupation: use_signal(|| query.occupation.clone()),
        spouse_surname: use_signal(|| query.spouse.last.clone()),
        spouse_given_names: use_signal(|| query.spouse.first.clone()),
        father_surname: use_signal(|| query.father.last.clone()),
        father_given_names: use_signal(|| query.father.first.clone()),
        mother_surname: use_signal(|| query.mother.last.clone()),
        mother_given_names: use_signal(|| query.mother.first.clone()),
        place: use_signal(|| query.place.clone()),
        event_type: use_signal(|| query.event),
        event_from: use_signal(|| year_text(query.event_years.from)),
        event_to: use_signal(|| year_text(query.event_years.to)),
        has_media: use_signal(|| query.has_media),
        tags: use_signal(|| tag_refs(&query.tags, &[])),
    }
}

/// The tags `ids` name, with the label and colour of the ones `known`
/// already holds: an address carries ids alone, and the Tags filter reads the
/// rest from the tree's tags once it shows them.
fn tag_refs(ids: &[Uuid], known: &[TagRef]) -> Vec<TagRef> {
    ids.iter()
        .map(|id| {
            known
                .iter()
                .find(|tag| tag.id == *id)
                .cloned()
                .unwrap_or_else(|| TagRef {
                    id: *id,
                    label: String::new(),
                    color: 0,
                })
        })
        .collect()
}

impl SearchFilters {
    /// The search these fields are, as its address says it.
    fn query(&self) -> SearchQuery {
        let text = |field: Signal<String>| field().trim().to_owned();
        let years = |from: Signal<String>, to: Signal<String>| Years {
            from: parse_filter_year(&from()),
            to: parse_filter_year(&to()),
        };
        let names =
            |last: Signal<String>, first: Signal<String>| crate::pages::search_query::Names {
                last: text(last),
                first: text(first),
            };
        Criteria {
            last: text(self.committed_last),
            first: text(self.committed_first),
            origin: (self.origin)(),
            gender: (self.gender)(),
            born: years(self.born_from, self.born_to),
            died: years(self.died_from, self.died_to),
            occupation: text(self.occupation),
            place: text(self.place),
            event: (self.event_type)(),
            event_years: years(self.event_from, self.event_to),
            spouse: names(self.spouse_surname, self.spouse_given_names),
            father: names(self.father_surname, self.father_given_names),
            mother: names(self.mother_surname, self.mother_given_names),
            has_media: (self.has_media)(),
            tags: (self.tags)().iter().map(|tag| tag.id).collect(),
            sort: (self.sort)(),
            view: (self.view)(),
            page: (self.page)(),
        }
        .into()
    }

    /// Sets every field to what `query` says: the address changed under the
    /// page, by the history or a link.
    fn apply(mut self, query: &SearchQuery) {
        let (last, first) = (query.last.trim().to_owned(), query.first.trim().to_owned());
        self.origin.set(query.origin.clone());
        self.last.set(last.clone());
        self.first.set(first.clone());
        self.committed_last.set(last);
        self.committed_first.set(first);
        self.gender.set(query.gender);
        self.sort.set(query.sort);
        self.view.set(query.view);
        self.page.set(query.page);
        self.born_from.set(year_text(query.born.from));
        self.born_to.set(year_text(query.born.to));
        self.died_from.set(year_text(query.died.from));
        self.died_to.set(year_text(query.died.to));
        self.occupation.set(query.occupation.clone());
        self.place.set(query.place.clone());
        self.event_type.set(query.event);
        self.event_from.set(year_text(query.event_years.from));
        self.event_to.set(year_text(query.event_years.to));
        self.spouse_surname.set(query.spouse.last.clone());
        self.spouse_given_names.set(query.spouse.first.clone());
        self.father_surname.set(query.father.last.clone());
        self.father_given_names.set(query.father.first.clone());
        self.mother_surname.set(query.mother.last.clone());
        self.mother_given_names.set(query.mother.first.clone());
        self.has_media.set(query.has_media);
        let known = self.tags.peek().clone();
        self.tags.set(tag_refs(&query.tags, &known));
    }

    /// The free-text filters, which re-run the search on every keystroke.
    fn typed(&self) -> [Signal<String>; 14] {
        [
            self.born_from,
            self.born_to,
            self.died_from,
            self.died_to,
            self.occupation,
            self.spouse_surname,
            self.spouse_given_names,
            self.father_surname,
            self.father_given_names,
            self.mother_surname,
            self.mother_given_names,
            self.place,
            self.event_from,
            self.event_to,
        ]
    }

    /// The server search these fields ask for.
    fn params(&self) -> PersonSearchParams {
        let per_page = (self.view)().per_page();
        let page = (self.page)();
        PersonSearchParams {
            query: String::new(),
            limit: per_page as u32,
            offset: ((page.saturating_sub(1)) * per_page) as u32,
            sex: (self.gender)().sex(),
            surname: non_empty((self.committed_last)()),
            given_names: non_empty((self.committed_first)()),
            occupation: non_empty((self.occupation)()),
            spouse_surname: non_empty((self.spouse_surname)()),
            spouse_given_names: non_empty((self.spouse_given_names)()),
            father_surname: non_empty((self.father_surname)()),
            father_given_names: non_empty((self.father_given_names)()),
            mother_surname: non_empty((self.mother_surname)()),
            mother_given_names: non_empty((self.mother_given_names)()),
            birth_from: parse_filter_year(&(self.born_from)()),
            birth_to: parse_filter_year(&(self.born_to)()),
            death_from: parse_filter_year(&(self.died_from)()),
            death_to: parse_filter_year(&(self.died_to)()),
            place: non_empty((self.place)()),
            event_type: (self.event_type)(),
            event_from: parse_filter_year(&(self.event_from)()),
            event_to: parse_filter_year(&(self.event_to)()),
            has_media: (self.has_media)(),
            tags: (self.tags)().iter().map(|tag| tag.id).collect(),
            sort: (self.sort)().server_sort(),
        }
    }

    /// Back to the first page, after the search changed.
    fn restart(mut self) {
        self.page.set(1);
    }

    /// Searches for the names given, typed or not.
    fn search_names(mut self, last: String, first: String) {
        let changed = last.trim() != self.committed_last.peek().trim()
            || first.trim() != self.committed_first.peek().trim();
        self.committed_last.set(last);
        self.committed_first.set(first);
        if changed {
            self.new_search.set(true);
        }
        self.restart();
    }

    /// Empties every text field in `fields`, then searches again.
    fn clear_fields(self, fields: &[Signal<String>]) {
        for mut field in fields.iter().copied() {
            field.set(String::new());
        }
        self.restart();
    }

    fn clear_events(mut self) {
        self.event_type.set(None);
        self.clear_fields(&[self.event_from, self.event_to]);
    }

    fn clear_gender(mut self) {
        self.gender.set(GenderFilter::All);
        self.restart();
    }

    fn clear_media(mut self) {
        self.has_media.set(false);
        self.restart();
    }

    fn clear_tags(mut self) {
        self.tags.set(Vec::new());
        self.restart();
    }

    /// Clears the names and every filter.
    fn clear_all(mut self) {
        self.last.set(String::new());
        self.first.set(String::new());
        self.gender.set(GenderFilter::All);
        self.event_type.set(None);
        self.has_media.set(false);
        self.tags.set(Vec::new());
        let mut fields = self.typed().to_vec();
        fields.extend([self.committed_last, self.committed_first]);
        self.clear_fields(&fields);
    }

    /// The filters set, each with its chip's label and what removing it
    /// clears.
    fn active_chips(&self, i18n: &I18n) -> Vec<(String, ClearFilter)> {
        let f = *self;
        let labelled = |key: &str, value: Signal<String>| format!("{}: {}", i18n.t(key), value());
        let chips: [(bool, String, ClearFilter); 11] = [
            (
                (f.gender)() != GenderFilter::All,
                i18n.t((f.gender)().label_key()),
                SearchFilters::clear_gender,
            ),
            (
                any_filled(&[f.occupation]),
                labelled("search.occupation", f.occupation),
                |f| f.clear_fields(&[f.occupation]),
            ),
            (
                any_filled(&[f.born_from, f.born_to]),
                i18n.t("search.born_between"),
                |f| f.clear_fields(&[f.born_from, f.born_to]),
            ),
            (
                any_filled(&[f.died_from, f.died_to]),
                i18n.t("search.died_between"),
                |f| f.clear_fields(&[f.died_from, f.died_to]),
            ),
            (
                any_filled(&[f.place]),
                labelled("search.place", f.place),
                |f| f.clear_fields(&[f.place]),
            ),
            (
                (f.event_type)().is_some() || any_filled(&[f.event_from, f.event_to]),
                i18n.t("search.event_criteria"),
                SearchFilters::clear_events,
            ),
            (
                any_filled(&[f.spouse_surname, f.spouse_given_names]),
                i18n.t("search.spouse"),
                |f| f.clear_fields(&[f.spouse_surname, f.spouse_given_names]),
            ),
            (
                any_filled(&[f.father_surname, f.father_given_names]),
                i18n.t("search.father"),
                |f| f.clear_fields(&[f.father_surname, f.father_given_names]),
            ),
            (
                any_filled(&[f.mother_surname, f.mother_given_names]),
                i18n.t("search.mother"),
                |f| f.clear_fields(&[f.mother_surname, f.mother_given_names]),
            ),
            (
                (f.has_media)(),
                i18n.t("search.has_media"),
                SearchFilters::clear_media,
            ),
            (
                !(f.tags)().is_empty(),
                i18n.t("search.tags"),
                SearchFilters::clear_tags,
            ),
        ];
        chips
            .into_iter()
            .filter(|(active, ..)| *active)
            .map(|(_, label, clear)| (label, clear))
            .collect()
    }
}

// ── Component Props ──────────────────────────────────────────────────────

#[derive(Props, Clone, PartialEq)]
pub struct SearchResultsProps {
    pub tree_id: String,
    /// The search the address holds ([`SearchQuery`]).
    pub query: SearchQuery,
}

/// How long the address waits for the typing in a filter to pause before it
/// follows.
const TYPING_PAUSE_MS: u32 = 300;

/// Keeps the page and its address one search (docs/ui-search-results.md
/// §1.1).
///
/// The address changing under the page — Back, Forward, a pasted link —
/// sets every field to it. The fields changing rewrite the address, replacing
/// the history entry, except searching for other names, which adds one; the
/// address of a text filter follows once the typing pauses. What the address
/// holds and the fields hold are compared as searches, so that the address a
/// field's change wrote is not read as a change of the address.
fn use_address_sync(tree_id: &str, incoming: &SearchQuery, filters: SearchFilters) {
    let nav = navigator();
    let mut tree = use_signal(|| tree_id.to_owned());
    if *tree.peek() != tree_id {
        tree.set(tree_id.to_owned());
    }
    // What the address said at the last render, which a change of it is
    // told from.
    let mut address = use_signal(|| incoming.clone());
    if *address.peek() != *incoming {
        address.set(incoming.clone());
        if filters.query() != *incoming {
            filters.apply(incoming);
        }
    }

    let typed_before = use_hook(|| std::rc::Rc::new(std::cell::RefCell::new(None)));
    let writes = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(0_u32)));
    use_effect(move || {
        let now = filters.query();
        let typed = filters.typed().map(|field| field());
        let typing = typed_before
            .replace(Some(typed.clone()))
            .is_some_and(|before| before != typed);
        // Whatever this change is, it ends a write that waited for the typing
        // to pause.
        let turn = writes.get().wrapping_add(1);
        writes.set(turn);
        if now == *address.peek() {
            return;
        }
        let write = move || {
            let mut new_search = filters.new_search;
            let adds = std::mem::take(&mut *new_search.write());
            let route = Route::SearchResults {
                tree_id: tree.peek().clone(),
                query: now,
            };
            if adds {
                nav.push(route);
            } else {
                nav.replace(route);
            }
        };
        if typing {
            let writes = writes.clone();
            spawn(async move {
                crate::utils::sleep_ms(TYPING_PAUSE_MS).await;
                // Typing went on, or the address moved meanwhile.
                if writes.get() == turn {
                    write();
                }
            });
        } else {
            write();
        }
    });
}

// ── SearchResults Component ──────────────────────────────────────────────

#[component]
pub fn SearchResults(props: SearchResultsProps) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let load_trace = use_ui_load_trace(UiPage::SearchResults);

    let tree_id = Uuid::parse_str(&props.tree_id).ok();
    let tree_page = use_tree_page(&props.tree_id);

    // ── Search state ──
    let filters = use_search_filters(&props.query);
    use_address_sync(&props.tree_id, &props.query, filters);
    let mut show_filters = use_signal(|| false);
    // "Tag the results…" is open.
    let mut tagging_results = use_signal(|| false);
    // Tagging the results in bulk is never a scoped Editor's (docs/authorization.md §3.3).
    let bulk_tags = use_tree_permissions().can_shared(Permission::Merge);
    // The results and their tags are searched again after each write to the
    // tree, a change of their tags among them.
    let writes = use_write_generations();
    let sections_open = [
        use_signal(|| true),
        use_signal(|| true),
        use_signal(|| true),
    ];

    // ── Server-side search ──
    //
    // The free-text filters re-run the search on every keystroke, so those
    // wait a moment for the typing to stop. Nothing else does: opening the
    // page, turning a page, sorting or ticking a box searches at once — a
    // blanket delay put 200 ms in front of every one of them.
    let typed_filters = use_hook(|| std::rc::Rc::new(std::cell::RefCell::new(None)));
    let api_search = api.clone();
    let search_resource = use_traced_resource(load_trace.clone(), "person_search", move || {
        let api = api_search.clone();
        let _written = writes.tree_of(tree_id);
        let typed = filters.typed().map(|field| field());
        let still_typing = typed_filters
            .replace(Some(typed.clone()))
            .is_some_and(|previous| previous != typed);
        let params = filters.params();
        async move {
            if !has_search_criteria(&params) {
                return Ok(None);
            }
            let Some(tid) = tree_id else {
                return Err(crate::api::ApiError::invalid_tree_id());
            };
            if still_typing {
                crate::utils::sleep_ms(200).await;
            }
            let result = api.search_persons_filtered(tid, &params).await?;
            Ok(Some(Searched {
                result,
                limit: params.limit,
            }))
        }
    });

    // Submitting from the topbar searches in place rather than navigating:
    // this *is* the results page. A bare SOSA number is searched like a name
    // here; the panel's SOSA preview, which `TopbarSearch` owns, still
    // reaches the person.
    let commit_search = use_callback(move |(last, first): (String, String)| {
        if !(last.trim().is_empty() && first.trim().is_empty()) {
            filters.search_names(last, first);
        }
    });

    // ── Server-filtered, sorted, and paginated result ──
    //
    // Memoised because the page re-renders on every keystroke in any of the
    // filter fields, and none of those change the results already on screen.
    let all_entries = use_memo(move || match &*search_resource.read() {
        Some(Ok(Some(sr))) => sr.entries.clone(),
        _ => Vec::<SearchEntry>::new(),
    });
    let api_portraits = api.clone();
    let portraits_resource = use_traced_resource(load_trace.clone(), "portraits", move || {
        let api = api_portraits.clone();
        // Only the list draws them; the cards draw small pedigrees.
        let entries = if (filters.view)() == ViewMode::List {
            all_entries()
        } else {
            Vec::new()
        };
        async move {
            match tree_id.filter(|_| !entries.is_empty()) {
                Some(tree_id) => api.entry_portraits(tree_id, &entries),
                None => Default::default(),
            }
        }
    });
    let (card_pedigrees, pedigrees_loaded) =
        use_card_pedigrees(load_trace, &api, tree_id, search_resource, filters.view);

    let per_page = (filters.view)().per_page();
    let total_filtered = match &*search_resource.read() {
        Some(Ok(Some(result))) => result.total_count,
        _ => 0,
    };
    let page = (filters.page)();
    let total_pages = total_filtered.div_ceil(per_page).max(1);
    let page_results = all_entries.read();
    let portraits = portraits_resource.read();
    let body = ResultsBody::of(
        &search_resource.read(),
        page_results.is_empty(),
        (filters.view)(),
        &i18n,
    );
    let results_view = ResourceView::section(SkeletonShape::Rows).labelled("search.loading");
    let results = ResultsView {
        tree_id: &props.tree_id,
        origin: &props.query.origin,
        entries: &page_results,
        i18n,
    };

    // ── Render ──
    rsx! {
        ToolPageFrame {
            tree_id: props.tree_id.clone(),
            tree_name: tree_page.name(),
            title: i18n.t("search.title"),
            print_title: search_print_title(&i18n, &(filters.committed_last)(), &(filters.committed_first)()),
            subject: search_query(&(filters.committed_last)(), &(filters.committed_first)()),
            topbar: rsx! {
                TopbarSearch {
                    tree_id: props.tree_id.clone(),
                    from_person: props.query.origin == "person",
                    last: filters.last,
                    first: filters.first,
                    on_submit: move |query| commit_search.call(query),
                }
            },
            selected_person_id: tree_page.selected_person_id,
            page_class: "search-results-page",

        // ── Filter panel ──
        div { class: "sr-filters-toggle",
            button {
                class: "btn btn-outline btn-sm",
                onclick: move |_| show_filters.toggle(),
                span { class: if show_filters() { "sr-chevron open" } else { "sr-chevron" }, "\u{25BC}" }
                " {i18n.t(\"search.filters\")}"
            }
        }
        if show_filters() {
            // A tree id that does not parse names no tree, and the
            // nil id's suggestions are empty.
            {filter_panel(&i18n, tree_id.unwrap_or_default(), filters, sections_open)}
        }

        div { class: "sr-active-filters",
            for (label, clear) in filters.active_chips(&i18n) {
                button {
                    class: "sr-filter-chip",
                    title: "{i18n.t(\"search.clear_filters\")}",
                    onclick: move |_| clear(filters),
                    "{label}"
                    span { " \u{00D7}" }
                }
            }
        }

        {toolbar(&i18n, total_filtered, filters, bulk_tags.then(|| EventHandler::new(move |()| tagging_results.set(true))))}
        {tag_results_picker(tree_id, filters, tagging_results)}

        // ── Results ──
        match body {
            ResultsBody::Loading => results_view.loading(),
            ResultsBody::Failed(message) => results_view.failed(message, retry_of(search_resource)),
            ResultsBody::Empty(key) => rsx! {
                EmptyState { p { {i18n.t(key)} } }
            },
            ResultsBody::Cards => results.cards(tree_id.unwrap_or_default(), &card_pedigrees.read(), pedigrees_loaded),
            ResultsBody::List => results.list(portraits.as_ref()),
        }

        Pagination { current_page: filters.page, page, pages: total_pages }
        }
    }
}

/// "Tag the results…": the bulk picker over the search's current criteria,
/// shown while it is open.
fn tag_results_picker(
    tree_id: Option<Uuid>,
    filters: SearchFilters,
    open: Signal<bool>,
) -> Element {
    let (Some(tid), true) = (tree_id, open()) else {
        return rsx! {};
    };
    let mut open = open;
    rsx! {
        BulkTagPicker {
            tree_id: tid,
            target: TagTarget::Search {
                search: Box::new(SearchTargetBody::from(&filters.params())),
            },
            on_close: move |()| open.set(false),
        }
    }
}

/// The people a search found.
/// A search's answer, and the page size it was asked at — which tells rows
/// fetched for the list from rows fetched for the cards.
#[derive(Debug, Clone)]
struct Searched {
    result: SearchResult,
    limit: u32,
}

impl std::ops::Deref for Searched {
    type Target = SearchResult;

    fn deref(&self) -> &SearchResult {
        &self.result
    }
}

fn result_ids(search: &Resource<Result<Option<Searched>, ApiError>>) -> Vec<Uuid> {
    search
        .read()
        .as_ref()
        .and_then(|result| result.as_ref().ok())
        .and_then(|result| result.as_ref())
        .map(|result| result.entries.iter().map(|entry| entry.person_id).collect())
        .unwrap_or_default()
}

/// The card view's small pedigrees, one `SharedPedigree` per result, and
/// whether they have been fetched.
///
/// Asked for one at a time, that was a request and a traced resource per
/// card; the page asks for the whole set at once, and only while the card
/// view is showing.
fn use_card_pedigrees(
    load_trace: UiLoadTrace,
    api: &ApiClient,
    tree_id: Option<Uuid>,
    search: Resource<Result<Option<Searched>, ApiError>>,
    view: Signal<ViewMode>,
) -> (Memo<HashMap<Uuid, SharedPedigree>>, bool) {
    let i18n = use_i18n();
    let api = api.clone();
    let pedigrees = use_traced_resource(load_trace, "result_pedigrees", move || {
        let api = api.clone();
        // Switching to the card view re-runs the search at the card view's
        // page size; the rows still on screen belong to the list. Asking
        // for their pedigrees fetched a batch nobody would see, so only rows
        // searched at the cards' size are asked for.
        let card_rows = matches!(
            &*search.read(),
            Some(Ok(Some(searched))) if searched.limit as usize == ViewMode::Card.per_page()
        );
        let wanted = view() == ViewMode::Card && card_rows;
        let person_ids = result_ids(&search);
        async move {
            match tree_id.filter(|_| wanted && !person_ids.is_empty()) {
                Some(tree_id) => api.get_pedigrees(tree_id, &person_ids, 2, 0).await,
                None => Default::default(),
            }
        }
    });
    // Assembled once per batch rather than once per render of the grid.
    let shared = use_memo(move || {
        let Some(pedigrees) = &*pedigrees.read() else {
            return HashMap::new();
        };
        crate::ui_observability::measure_ui("pedigree_data", || {
            pedigrees
                .iter()
                .map(|(root, pedigree)| {
                    (
                        *root,
                        SharedPedigree::new(PedigreeData::from_pedigree(pedigree, &i18n)),
                    )
                })
                .collect::<HashMap<_, _>>()
        })
    });
    (shared, pedigrees.read().is_some())
}

/// What the results area shows.
enum ResultsBody {
    Loading,
    /// The search failed, and why, in the reader's words.
    Failed(String),
    /// Nothing to list, and why, by its i18n key.
    Empty(&'static str),
    Cards,
    List,
}

impl ResultsBody {
    fn of(
        search: &Option<Result<Option<Searched>, ApiError>>,
        empty: bool,
        view: ViewMode,
        i18n: &I18n,
    ) -> Self {
        match (search, empty, view) {
            (Some(Ok(None)), ..) => Self::Empty("search.start_search"),
            (None, ..) => Self::Loading,
            (Some(Err(error)), ..) => Self::Failed(error.message(i18n)),
            (_, true, _) => Self::Empty("search.no_results"),
            (_, _, ViewMode::Card) => Self::Cards,
            (_, _, ViewMode::List) => Self::List,
        }
    }
}

/// One page of results.
struct ResultsView<'a> {
    tree_id: &'a str,
    origin: &'a str,
    entries: &'a [SearchEntry],
    i18n: I18n,
}

impl ResultsView<'_> {
    fn cards(
        &self,
        tree_id: Uuid,
        pedigrees: &HashMap<Uuid, SharedPedigree>,
        loaded: bool,
    ) -> Element {
        rsx! {
            div { class: "sr-grid",
                for entry in self.entries.iter() {
                    SearchPedigreeCard {
                        key: "{entry.person_id}",
                        tree_id,
                        tree_id_str: self.tree_id.to_string(),
                        person_id: entry.person_id,
                        given_names: entry.given_names.clone(),
                        surname: entry.surname.clone(),
                        sex: entry.sex,
                        birth_year: entry.birth_year.clone(),
                        death_year: entry.death_year.clone(),
                        origin: self.origin.to_string(),
                        pedigree: pedigrees.get(&entry.person_id).cloned(),
                        loaded,
                    }
                }
            }
        }
    }

    fn list(&self, portraits: Option<&HashMap<Uuid, CroppedSource>>) -> Element {
        rsx! {
            div {
                class: "search-person-results sr-results-page",
                for entry in self.entries.iter() {
                    {render_result_item(
                        entry,
                        self.tree_id,
                        self.origin,
                        portraits.and_then(|map| map.get(&entry.person_id)),
                        &self.i18n,
                    )}
                }
            }
        }
    }
}

/// The filters, in their three foldable sections.
fn filter_panel(
    i18n: &I18n,
    suggest_tree_id: Uuid,
    filters: SearchFilters,
    [person_open, event_open, relation_open]: [Signal<bool>; 3],
) -> Element {
    rsx! {
        div { class: "sr-filters pf-embedded",
            FormSection {
                title: i18n.t("search.person_criteria"),
                open: person_open,
                {person_criteria(i18n, suggest_tree_id, filters)}
            }
            FormSection {
                title: i18n.t("search.event_criteria"),
                open: event_open,
                {event_criteria(i18n, filters)}
            }
            FormSection {
                title: i18n.t("search.relation_criteria"),
                open: relation_open,
                div { class: "sr-relations-grid",
                    {relation_group(i18n, suggest_tree_id, "search.spouse", filters.spouse_surname, filters.spouse_given_names, filters)}
                    {relation_group(i18n, suggest_tree_id, "search.father", filters.father_surname, filters.father_given_names, filters)}
                    {relation_group(i18n, suggest_tree_id, "search.mother", filters.mother_surname, filters.mother_given_names, filters)}
                }
            }
            div { class: "sr-filter-actions",
                button {
                    class: "pf-row-btn",
                    onclick: move |_| filters.clear_all(),
                    {i18n.t("search.clear_filters")}
                }
            }
        }
    }
}

fn person_criteria(i18n: &I18n, suggest_tree_id: Uuid, filters: SearchFilters) -> Element {
    let SearchFilters {
        last,
        first,
        mut gender,
        occupation,
        mut has_media,
        ..
    } = filters;
    rsx! {
        div { class: "sr-filter-grid sr-filter-grid-person",
            div { class: "sr-filter-group",
                label { {i18n.t("search.surname")} }
                ValueInput {
                    value: last,
                    tree_id: suggest_tree_id,
                    field: SuggestionField::FamilyNames,
                    tree_only: true,
                    on_change: move |()| filters.search_names(last(), (filters.committed_first)()),
                }
            }
            div { class: "sr-filter-group",
                label { {i18n.t("search.given_names")} }
                ValueInput {
                    value: first,
                    tree_id: suggest_tree_id,
                    field: SuggestionField::GivenNames,
                    tree_only: true,
                    on_change: move |()| filters.search_names((filters.committed_last)(), first()),
                }
            }
            div { class: "sr-filter-group sr-filter-sex",
                label { {i18n.t("search.gender")} }
                div { class: "pf-gender-group",
                    for (choice, key) in GenderFilter::ALL {
                        button {
                            r#type: "button",
                            class: if gender() == choice { "pf-gender-btn active" } else { "pf-gender-btn" },
                            onclick: move |_| {
                                gender.set(choice);
                                filters.restart();
                            },
                            {i18n.t(key)}
                        }
                    }
                }
            }
            div { class: "sr-filter-group",
                label { {i18n.t("search.occupation")} }
                ValueInput {
                    value: occupation,
                    tree_id: suggest_tree_id,
                    field: SuggestionField::Occupations,
                    tree_only: true,
                    on_change: move |()| filters.restart(),
                }
            }
            {year_range(i18n, "search.born_between", filters.born_from, filters.born_to, filters)}
            {year_range(i18n, "search.died_between", filters.died_from, filters.died_to, filters)}
            label { class: "sr-media-filter",
                input {
                    r#type: "checkbox",
                    checked: has_media(),
                    onchange: move |e: Event<FormData>| {
                        has_media.set(e.checked());
                        filters.restart();
                    },
                }
                span { {i18n.t("search.has_media")} }
            }
            TagFilter { tree_id: suggest_tree_id, tags: filters.tags, on_change: move |()| filters.restart() }
        }
    }
}

/// The Tags filter: a field suggesting the tree's person tags, each choice
/// added as a chip that removes itself with its ×.
/// The Tags filter's group, for a viewer who knows the tags: a Visitor
/// knows none (docs/authorization.md §3.2).
#[component]
fn TagFilter(tree_id: Uuid, tags: Signal<Vec<TagRef>>, on_change: EventHandler<()>) -> Element {
    let i18n = use_i18n();
    if !use_can(Permission::ReadTags) {
        return rsx! {};
    }
    rsx! {
        div { class: "sr-filter-group sr-tag-group",
            label { {i18n.t("search.tags")} }
            TagFilterField { tree_id, tags, on_change }
        }
    }
}

/// The field of the Tags filter.
#[component]
fn TagFilterField(
    tree_id: Uuid,
    tags: Signal<Vec<TagRef>>,
    on_change: EventHandler<()>,
) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let vocabulary = use_ui_resource("search_tag_vocabulary", move || {
        let api = api.clone();
        async move { api.list_tags(tree_id).await }
    });
    // An address names the tags by id: they take their label and colour from
    // the tree's tags once those are known, and a tag the tree no longer has
    // leaves the filter.
    use_effect(move || {
        let vocabulary = vocabulary.read();
        let Some(Ok(known)) = vocabulary.as_ref() else {
            return;
        };
        let chosen = tags.peek().clone();
        if chosen.iter().all(|tag| !tag.label.is_empty()) {
            return;
        }
        let filled: Vec<TagRef> = chosen
            .iter()
            .filter_map(|tag| {
                if !tag.label.is_empty() {
                    return Some(tag.clone());
                }
                let found = known.iter().find(|candidate| candidate.id == tag.id)?;
                Some(TagRef {
                    id: found.id,
                    label: found.label.clone(),
                    color: found.color,
                })
            })
            .collect();
        let dropped = filled.len() != chosen.len();
        tags.set(filled);
        if dropped {
            on_change.call(());
        }
    });
    let mut query = use_signal(String::new);
    let typed = fold_words(query().trim());
    let chosen = tags();
    let suggestions: Vec<TagSummary> = match &*vocabulary.read() {
        Some(Ok(list)) if !typed.is_empty() => list
            .iter()
            .filter(|tag| {
                tag.counts.persons > 0
                    && !chosen.iter().any(|picked| picked.id == tag.id)
                    && fold_words(&tag.label).contains(&typed)
            })
            .take(SUGGESTION_COUNT)
            .cloned()
            .collect(),
        _ => Vec::new(),
    };
    rsx! {
        div { class: "sr-tag-filter",
            TextInput {
                r#type: "text",
                class: "sr-tag-filter-input",
                placeholder: i18n.t("search.tags_placeholder"),
                aria_label: i18n.t("search.tags"),
                autocomplete: "off",
                value: "{query}",
                on_input: move |text: String| query.set(text),
            }
            if !suggestions.is_empty() {
                div { class: "sr-tag-filter-list",
                    for tag in suggestions {
                        button {
                            key: "{tag.id}",
                            class: "sr-tag-filter-option",
                            r#type: "button",
                            onclick: move |_| {
                                tags.write().push(TagRef { id: tag.id, label: tag.label.clone(), color: tag.color });
                                query.set(String::new());
                                on_change.call(());
                            },
                            span { class: "tag-dot", style: dot_style(tag.color), aria_hidden: "true" }
                            "{tag.label}"
                        }
                    }
                }
            }
            if !chosen.is_empty() {
                div { class: "sr-tag-filter-chips",
                    for tag in chosen {
                        span { key: "{tag.id}", class: "tag-chip",
                            span { class: "tag-dot", style: dot_style(tag.color), aria_hidden: "true" }
                            span { class: "tag-badge-label", "{tag.label}" }
                            button {
                                class: "tag-chip-remove",
                                r#type: "button",
                                title: i18n.t("search.tags_remove"),
                                aria_label: i18n.t("search.tags_remove"),
                                onclick: move |_| {
                                    let id = tag.id;
                                    tags.write().retain(|picked| picked.id != id);
                                    on_change.call(());
                                },
                                "\u{00D7}"
                            }
                        }
                    }
                }
            }
        }
    }
}

fn event_criteria(i18n: &I18n, filters: SearchFilters) -> Element {
    let SearchFilters {
        mut event_type,
        mut place,
        ..
    } = filters;
    rsx! {
        div { class: "sr-filter-grid sr-filter-grid-event",
            div { class: "sr-filter-group",
                label { {i18n.t("search.event_type")} }
                select {
                    value: event_type().map(|event| event.to_string()).unwrap_or_default(),
                    onchange: move |e: Event<FormData>| {
                        event_type.set(parse_event_type(&e.value()));
                        filters.restart();
                    },
                    option { value: "", {i18n.t("search.all_events")} }
                    for (value, kind) in FILTER_EVENT_TYPES {
                        option { value, {i18n.t(event_type_label_key(kind))} }
                    }
                }
            }
            div { class: "sr-filter-group",
                label { {i18n.t("search.place")} }
                TextInput {
                    r#type: "text",
                    value: "{place}",
                    on_input: move |text: String| {
                        place.set(text);
                        filters.restart();
                    },
                }
            }
            {year_range(i18n, "search.event_between", filters.event_from, filters.event_to, filters)}
        }
    }
}

/// A "between two years" filter, searching again as a year is typed.
fn year_range(
    i18n: &I18n,
    label_key: &str,
    mut from: Signal<String>,
    mut to: Signal<String>,
    filters: SearchFilters,
) -> Element {
    rsx! {
        YearRange {
            label: i18n.t(label_key),
            from: from(),
            to: to(),
            on_from: move |value| {
                from.set(value);
                filters.restart();
            },
            on_to: move |value| {
                to.set(value);
                filters.restart();
            },
        }
    }
}

/// The names of a relative — spouse, father or mother — to search by.
fn relation_group(
    i18n: &I18n,
    suggest_tree_id: Uuid,
    label_key: &str,
    surname: Signal<String>,
    given_names: Signal<String>,
    filters: SearchFilters,
) -> Element {
    rsx! {
        div { class: "sr-relation-group pf-subform",
            div { class: "pf-block-label", {i18n.t(label_key)} }
            ValueInput {
                value: surname,
                tree_id: suggest_tree_id,
                field: SuggestionField::FamilyNames,
                placeholder: i18n.t("search.surname"),
                tree_only: true,
                on_change: move |()| filters.restart(),
            }
            ValueInput {
                value: given_names,
                tree_id: suggest_tree_id,
                field: SuggestionField::GivenNames,
                placeholder: i18n.t("search.given_names"),
                tree_only: true,
                on_change: move |()| filters.restart(),
            }
        }
    }
}

/// The result count, the sort menu and the view switch.
fn toolbar(
    i18n: &I18n,
    total: usize,
    filters: SearchFilters,
    // "Tag the results…", for a viewer who may tag in bulk.
    on_tag_results: Option<EventHandler<()>>,
) -> Element {
    let SearchFilters {
        mut sort, mut view, ..
    } = filters;
    rsx! {
        div { class: "sr-toolbar",
            span { class: "sr-count",
                {i18n.t_plural("search.results_count", total)}
            }
            div { class: "sr-sort",
                select {
                    aria_label: i18n.t("a11y.sort"),
                    value: "{sort():?}",
                    onchange: move |e: Event<FormData>| sort.set(SortOrder::parse(&e.value())),
                    for (order, key) in SortOrder::ALL {
                        option { value: "{order:?}", {i18n.t(key)} }
                    }
                }
            }
            if let Some(on_tag_results) = on_tag_results {
                button {
                    class: "btn btn-outline btn-sm",
                    r#type: "button",
                    disabled: total == 0,
                    onclick: move |_| on_tag_results.call(()),
                    {i18n.t("tag.results.open")}
                }
            }
            ViewToggle {
                list: view() == ViewMode::List,
                list_label: i18n.t("search.view_list"),
                grid_label: i18n.t("search.view_grid"),
                on_change: move |list: bool| {
                    view.set(if list { ViewMode::List } else { ViewMode::Card });
                    filters.restart();
                },
            }
        }
    }
}

// ── Result item rendering ────────────────────────────────────────────────
//
// Reuses the same `search-person-result` / `sp-*` CSS classes as the
// SearchPerson typeahead component (used in SOSA root selector, etc.)
// so that person rows look identical everywhere.

/// One result row.
///
/// The row body is [`render_person_search_summary`], the same one the typeahead
/// picker draws, so the two cannot drift; only the wrapper differs — a `Link`
/// here, a `button` there.
fn render_result_item(
    entry: &SearchEntry,
    tree_id: &str,
    origin: &str,
    portrait: Option<&CroppedSource>,
    i18n: &I18n,
) -> Element {
    let sex_class = match entry.sex {
        Sex::Male => "male",
        Sex::Female => "female",
        Sex::Unknown => "",
    };

    let summary = PersonSearchSummary::from(entry);
    let tree_id_str = tree_id.to_string();
    let person_id_str = entry.person_id.to_string();

    let target = if origin == "person" {
        Route::PersonDetail {
            tree_id: tree_id_str,
            person_id: person_id_str,
        }
    } else {
        Route::TreeDetail {
            tree_id: tree_id_str,
            person: Some(person_id_str),
        }
    };

    // The badges are links of their own, so they sit beside the row's link, not
    // inside it: a link cannot hold another.
    rsx! {
        div { class: "search-person-entry",
            Link {
                to: target,
                class: "search-person-result {sex_class}",
                {render_person_search_summary(&summary, portrait.cloned(), i18n)}
            }
            TagBadges { tree_id: tree_id.to_string(), tags: entry.tags.clone() }
        }
    }
}

// ── Grid (Card) view ─────────────────────────────────────────────────────

/// Maximum mini-pedigree scale inside a grid cell. The shared component
/// reduces it further when needed to keep all three generations visible.
const GRID_PEDIGREE_SCALE: f64 = 0.5;

/// One cell of the grid ("Card") view: a clickable header with the person's
/// name and dates above a mini-pedigree (self + parents + grandparents)
/// served by the pedigree cache.
#[component]
fn SearchPedigreeCard(
    tree_id: Uuid,
    tree_id_str: String,
    person_id: Uuid,
    given_names: String,
    surname: String,
    sex: Sex,
    birth_year: Option<String>,
    death_year: Option<String>,
    origin: String,
    /// This card's fragment, assembled by the page for the whole result set.
    /// `None` while the batch is still in flight.
    pedigree: Option<SharedPedigree>,
    /// Whether the batch has answered, so a card with no fragment can tell
    /// "still loading" from "this person has no pedigree".
    loaded: bool,
) -> Element {
    let i18n = use_i18n();
    let nav = navigator();

    // Same navigation target rule as the list view: search launched from a
    // person page opens profiles, otherwise the tree centered on the person.
    let route_for = {
        let origin = origin.clone();
        let tree_id_str = tree_id_str.clone();
        move |pid: Uuid| -> Route {
            if origin == "person" {
                Route::PersonDetail {
                    tree_id: tree_id_str.clone(),
                    person_id: pid.to_string(),
                }
            } else {
                Route::TreeDetail {
                    tree_id: tree_id_str.clone(),
                    person: Some(pid.to_string()),
                }
            }
        }
    };
    let header_target = route_for(person_id);
    let route_for_nav = route_for.clone();
    let on_navigate = move |pid: Uuid| {
        nav.push(route_for_nav(pid));
    };

    let sex_class = match sex {
        Sex::Male => "male",
        Sex::Female => "female",
        Sex::Unknown => "",
    };
    let body = match (pedigree, loaded) {
        (Some(data), _) => rsx! {
            crate::components::pedigree_chart::MiniPedigree {
                root_person_id: person_id,
                data: data,
                ancestor_levels: 2,
                descendant_levels: 0,
                on_person_navigate: on_navigate,
                scale: GRID_PEDIGREE_SCALE,
            }
        },
        (None, true) => rsx! {
            div { class: "sr-grid-ped-msg", {i18n.t("search.error")} }
        },
        (None, false) => rsx! {
            div { class: "sr-grid-ped-msg", {i18n.t("search.loading")} }
        },
    };

    rsx! {
        div { class: "sr-grid-card {sex_class}",
            Link { to: header_target, class: "sr-grid-card-hd",
                div { class: "sp-result-name",
                    if !surname.is_empty() {
                        span { class: "sp-surname", "{surname}" }
                    }
                    span { class: "sp-given", " {given_names}" }
                    if surname.is_empty() && given_names.is_empty() {
                        span { class: "sp-given", "?" }
                    }
                }
                div { class: "sp-result-dates",
                    if let Some(ref by) = birth_year {
                        span { class: "sp-birth",
                            EventIcon { event_type: EventType::Birth, bare: true }
                            " {by}"
                        }
                    }
                    if let Some(ref dy) = death_year {
                        span { class: "sp-death",
                            EventIcon { event_type: EventType::Death, bare: true }
                            " {dy}"
                        }
                    }
                }
            }
            div { class: "sr-grid-ped", {body} }
        }
    }
}

// ── Helpers ──────────────────────────────────────────────────────────────
