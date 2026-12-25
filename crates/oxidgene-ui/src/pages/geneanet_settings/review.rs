//! The review of a sync (docs/ui-settings.md §10b): what differs between
//! the tree and Geneanet's, and what the reader takes of it. Nothing is
//! taken until chosen: each record in one direction, each medium ticked.

use std::collections::{BTreeMap, HashMap, HashSet};

use dioxus::prelude::*;
use oxidgene_core::search::fold_words;

use super::{BusyButton, ReplaceButton, Tools, View, apply_review, key_label, spawn_in};
use crate::api::{
    ApiClient, GeneanetApply, GeneanetChangeKind, GeneanetEventLabel, GeneanetFieldChoice,
    GeneanetMediaChangeKind, GeneanetRead, GeneanetRecordChange, GeneanetResolution,
    GeneanetReview, GeneanetReviewLine, GeneanetReviewRecord, GeneanetSide,
};
use crate::components::date_input::format_date;
use crate::components::pager::{DEFAULT_PER_PAGE, PageSize, PageSizeSelect, Pagination};
use crate::components::text_field::TextInput;
use crate::i18n::{I18n, use_i18n};
use crate::utils::note_html_for_display;

/// The reader's choice on one record; the default takes nothing of it.
#[derive(Clone, Default, PartialEq)]
struct Choice {
    /// The side kept, whose state goes to the other.
    side: Option<GeneanetSide>,
    /// The side kept for a line in conflict, by path.
    fields: BTreeMap<String, GeneanetSide>,
}

impl Choice {
    fn from_side(side: GeneanetSide) -> Self {
        Self {
            side: Some(side),
            ..Self::default()
        }
    }

    fn is_nothing(&self) -> bool {
        *self == Self::default()
    }

    /// Whether it says all Apply needs for `record`: no choice, a side, or
    /// one for every line in conflict.
    fn is_complete(&self, record: &GeneanetReviewRecord) -> bool {
        self.is_nothing()
            || self.side.is_some()
            || record
                .lines
                .iter()
                .filter(|line| line.kind == GeneanetChangeKind::Conflict)
                .all(|line| self.fields.contains_key(&line.path))
    }
}

/// The choices of a review, by record.
type Choices = HashMap<String, Choice>;

/// Whether the state of `side` can go to the other for `record`.
fn can_keep(record: &GeneanetReviewRecord, side: GeneanetSide) -> bool {
    match side {
        GeneanetSide::Oxidgene => record.to_geneanet,
        GeneanetSide::Geneanet => record.to_oxidgene,
    }
}

/// Which records the review lists.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    Conflicts,
    ToOxidgene,
    ToGeneanet,
}

impl Filter {
    const ALL: [Self; 3] = [Self::Conflicts, Self::ToOxidgene, Self::ToGeneanet];

    /// The filter a review opens on: the first that lists a record.
    fn first_listing(records: &[GeneanetReviewRecord]) -> Self {
        Self::ALL
            .into_iter()
            .find(|filter| records.iter().any(|record| filter.shows(record)))
            .unwrap_or(Self::Conflicts)
    }

    const fn key(self) -> &'static str {
        match self {
            Self::Conflicts => "geneanet_sync.filter_conflicts",
            Self::ToOxidgene => "geneanet_sync.filter_to_oxidgene",
            Self::ToGeneanet => "geneanet_sync.filter_to_geneanet",
        }
    }

    fn shows(self, record: &GeneanetReviewRecord) -> bool {
        let has = |kind| record.lines.iter().any(|line| line.kind == kind);
        match self {
            Self::Conflicts => record.conflict,
            Self::ToOxidgene => has(GeneanetChangeKind::ToOxidgene),
            Self::ToGeneanet => has(GeneanetChangeKind::ToGeneanet),
        }
    }
}

/// Whether `text`, folded, holds every word of the folded `query`.
fn matches(text: &str, query: &str) -> bool {
    query.split(' ').all(|word| text.contains(word))
}

/// A line to tick: a medium to send, a deposit to delete, a change of
/// Geneanet's to take.
#[derive(Clone, PartialEq)]
struct Pick {
    id: String,
    title: String,
    /// Whom it shows, and how much of it there is.
    detail: Vec<String>,
    /// `title` and `detail` folded, which the search reads.
    words: String,
}

impl Pick {
    fn new(id: String, title: String, detail: Vec<String>) -> Self {
        let words = fold_words(&format!("{title} {}", detail.join(" ")));
        Self {
            id,
            title,
            detail,
            words,
        }
    }
}

/// The lists of the review's media, each with what the reader ticked.
#[derive(Clone, Copy, PartialEq)]
struct Media {
    /// Geneanet's changes, to take to OxidGene.
    take: Ticks,
    /// The media Geneanet does not hold, to send.
    send: Ticks,
    /// The changes of those it holds, to send.
    update: Ticks,
    /// The deposits to delete on Geneanet.
    delete: Ticks,
}

/// A list to tick, and what is ticked.
#[derive(Clone, Copy, PartialEq)]
struct Ticks {
    picks: Memo<Vec<Pick>>,
    ticked: Signal<HashSet<String>>,
}

impl Ticks {
    /// What is ticked of the list as it is now, in its order.
    fn ids(self) -> Vec<String> {
        let ticked = self.ticked.read();
        let picks = self.picks.read();
        let ids = picks.iter().map(|pick| &pick.id);
        ids.filter(|id| ticked.contains(*id)).cloned().collect()
    }

    fn clear(mut self) {
        self.ticked.set(HashSet::new());
    }
}

fn use_ticks(
    picks: impl FnMut() -> Vec<Pick> + 'static,
    ticked: impl FnOnce() -> HashSet<String>,
) -> Ticks {
    Ticks {
        picks: use_memo(picks),
        ticked: use_signal(ticked),
    }
}

impl Media {
    fn lists(self) -> [Ticks; 4] {
        [self.take, self.send, self.update, self.delete]
    }

    /// Whether something ticked is written on Geneanet.
    fn writes(self) -> bool {
        [self.send, self.update, self.delete]
            .into_iter()
            .any(|ticks| !ticks.ids().is_empty())
    }
}

/// The media lists of `review`, those chosen at an earlier review ticked.
fn use_media(i18n: I18n, review: ReadSignal<GeneanetReview>) -> Media {
    let untitled = move || i18n.t("geneanet_sync.untitled");
    Media {
        take: use_ticks(
            move || {
                let review = review.read();
                let changes = review.media.iter();
                changes
                    .map(|change| {
                        let detail = change.title.iter().chain(&change.person).cloned();
                        Pick::new(
                            change.id.clone(),
                            i18n.t(media_key(change.kind)),
                            detail.collect(),
                        )
                    })
                    .collect()
            },
            HashSet::new,
        ),
        send: use_ticks(
            move || {
                let review = review.read();
                let media = review.unsent_media.iter();
                media
                    .map(|medium| {
                        let mut detail = medium.persons.clone();
                        if medium.pages > 1 {
                            let count = medium.pages.to_string();
                            detail.push(
                                i18n.t_args("geneanet_sync.unsent_pages", &[("count", &count)]),
                            );
                        }
                        Pick::new(medium.media_id.to_string(), medium.title.clone(), detail)
                    })
                    .collect()
            },
            move || {
                let review = review.peek();
                let chosen = review.unsent_media.iter().filter(|medium| medium.chosen);
                chosen.map(|medium| medium.media_id.to_string()).collect()
            },
        ),
        update: use_ticks(
            move || {
                let review = review.read();
                let media = review.changed_media.iter();
                media
                    .map(|medium| {
                        let mut detail = medium.persons.clone();
                        let changes = usize::try_from(medium.changes).unwrap_or(usize::MAX);
                        detail.push(i18n.t_plural("geneanet_sync.medium_changes", changes));
                        Pick::new(medium.media_id.to_string(), medium.title.clone(), detail)
                    })
                    .collect()
            },
            move || {
                let review = review.peek();
                let chosen = review.changed_media.iter().filter(|medium| medium.chosen);
                chosen.map(|medium| medium.media_id.to_string()).collect()
            },
        ),
        delete: use_ticks(
            move || {
                let review = review.read();
                let deposits = review.orphan_deposits.iter();
                deposits
                    .map(|deposit| {
                        let title = deposit.title.clone().unwrap_or_else(untitled);
                        Pick::new(deposit.id.clone(), title, Vec::new())
                    })
                    .collect()
            },
            HashSet::new,
        ),
    }
}

/// The choices a review opens on: what an earlier one chose to send and
/// that is not sent yet.
fn earlier_choices(review: &GeneanetReview) -> Choices {
    let chosen = review.records.iter().filter(|record| record.chosen);
    chosen
        .map(|record| (record.id.clone(), Choice::from_side(GeneanetSide::Oxidgene)))
        .collect()
}

/// What Apply sends: the choices on the records `review` lists, in a
/// direction each can still take, and what is ticked of the media.
fn apply_body(
    review: &GeneanetReview,
    choices: &Choices,
    [take, send, update, delete]: [Vec<String>; 4],
) -> GeneanetApply {
    let listed = review.records.iter();
    GeneanetApply {
        resolutions: listed
            .filter_map(|record| {
                let choice = choices.get(&record.id)?;
                if choice.is_nothing() || choice.side.is_some_and(|side| !can_keep(record, side)) {
                    return None;
                }
                let fields = choice.fields.iter();
                Some(GeneanetResolution {
                    record: record.id.clone(),
                    side: choice.side,
                    fields: fields
                        .map(|(path, side)| GeneanetFieldChoice {
                            path: path.clone(),
                            side: *side,
                        })
                        .collect(),
                })
            })
            .collect(),
        take_media: take,
        send_media: send
            .iter()
            .chain(&update)
            .filter_map(|id| id.parse().ok())
            .collect(),
        delete_deposits: delete,
    }
}

/// Whether `review` lists nothing for OxidGene: the Geneanet tree can then
/// be replaced without losing a change of Geneanet's (docs/geneanet-sync.md
/// §9.2).
fn replaceable(review: &GeneanetReview) -> bool {
    let for_oxidgene = |record| Filter::Conflicts.shows(record) || Filter::ToOxidgene.shows(record);
    review.media.is_empty()
        && review.read.not_found.is_empty()
        && !review.records.iter().any(for_oxidgene)
}

/// The review: a search over all it lists, the records under three filters,
/// the media, and Apply (docs/ui-settings.md §10b). It opens on nothing
/// chosen but what an earlier review chose to send.
#[component]
pub(super) fn ReviewCard(
    tools: Tools,
    review: ReadSignal<GeneanetReview>,
    on_changed: EventHandler<()>,
) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let mut choices = use_signal(move || earlier_choices(&review.peek()));
    let media = use_media(i18n, review);
    let mut query = use_signal(String::new);
    let folded = use_memo(move || fold_words(&query.read()));
    let working = tools.applying;
    // A choice of an earlier state of the review says nothing any more.
    let picked = use_memo(move || {
        let (review, choices) = (review.read(), choices.read());
        let chosen = |r: &&GeneanetReviewRecord| {
            choices
                .get(&r.id)
                .is_some_and(|choice| !choice.is_nothing())
        };
        review.records.iter().filter(chosen).count()
    });
    let complete = use_memo(move || {
        let (review, choices) = (review.read(), choices.read());
        let of = |r: &GeneanetReviewRecord| choices.get(&r.id).is_none_or(|c| c.is_complete(r));
        review.records.iter().all(of)
    });
    let ticked: usize = media.lists().iter().map(|ticks| ticks.ids().len()).sum();
    let sends = media.writes()
        || choices
            .read()
            .values()
            .any(|choice| !choice.is_nothing() && choice.side != Some(GeneanetSide::Geneanet));
    let writes_off = (tools.status)().is_some_and(|status| !status.record_writes);
    let tools_apply = tools.clone();
    let apply = move |()| {
        let body = apply_body(
            &review.peek(),
            &choices.peek(),
            media.lists().map(Ticks::ids),
        );
        let task = apply_review(api.clone(), tools_apply.clone(), i18n, body, on_changed);
        // The receipt takes the review's place while the task goes on.
        spawn_in(tools_apply.section, task);
    };
    let listed = review.read();
    let empty = listed.records.is_empty()
        && media
            .lists()
            .iter()
            .all(|ticks| ticks.picks.read().is_empty());
    let replaceable = replaceable(&listed);
    let tools_replace = tools.clone();
    let (records, ticks) = (picked().to_string(), ticked.to_string());
    let chosen = [("records", records.as_str()), ("media", ticks.as_str())];
    rsx! {
        div { class: "settings-card geneanet-sync-review",
            h3 { class: "settings-card-title", {i18n.t("geneanet_sync.review_title")} }
            ReadSummary { read: listed.read.clone() }
            if empty {
                p { class: "settings-card-desc", {i18n.t("geneanet_sync.review_empty")} }
            } else {
                p { class: "settings-card-desc", {i18n.t("geneanet_sync.review_desc")} }
                div { class: "geneanet-sync-search",
                    TextInput {
                        r#type: "search",
                        class: "geneanet-sync-search-input",
                        placeholder: i18n.t("geneanet_sync.search"),
                        aria_label: i18n.t("geneanet_sync.search"),
                        value: query.peek().clone(),
                        on_input: move |text: String| query.set(text),
                    }
                    span { role: "status", {i18n.t_args("geneanet_sync.chosen", &chosen)} }
                    button {
                        class: "btn btn-sm btn-outline",
                        r#type: "button",
                        disabled: picked() + ticked == 0,
                        onclick: move |_| {
                            choices.set(Choices::new());
                            media.lists().into_iter().for_each(Ticks::clear);
                        },
                        {i18n.t("geneanet_sync.choose_nothing")}
                    }
                }
            }
            if !listed.records.is_empty() {
                Records { review, choices, query: folded }
            }
            PickList { title: "geneanet_sync.media_title", ticks: media.take, query: folded }
            PickList {
                title: "geneanet_sync.orphans_title",
                desc: "geneanet_sync.orphans_desc",
                ticks: media.delete,
                query: folded,
            }
            PickList {
                title: "geneanet_sync.changed_title",
                desc: "geneanet_sync.changed_desc",
                ticks: media.update,
                query: folded,
            }
            PickList {
                title: "geneanet_sync.unsent_title",
                desc: "geneanet_sync.unsent_desc",
                ticks: media.send,
                query: folded,
            }
            if listed.indexed_records > 0 {
                p { class: "settings-card-desc",
                    {i18n.t_args("geneanet_sync.indexed_records", &[("count", &listed.indexed_records.to_string())])}
                }
            }
            if sends && writes_off {
                p { class: "settings-card-desc", {i18n.t("geneanet_sync.writes_off")} }
            }
            if !complete() {
                p { class: "settings-card-desc", {i18n.t("geneanet_sync.choose_each_conflict")} }
            }
            div { class: "geneanet-sync-actions",
                BusyButton {
                    label: i18n.t("geneanet_sync.apply"),
                    busy: working(),
                    disabled: !complete(),
                    onclick: apply,
                }
                button {
                    class: "btn btn-outline",
                    r#type: "button",
                    onclick: move |_| { let mut view = tools.view; view.set(View::Status); },
                    {i18n.t("geneanet_sync.later")}
                }
                if replaceable {
                    ReplaceButton { tools: tools_replace, disabled: working() }
                }
            }
        }
    }
}

/// The page of a filtered list: which one is shown and how many entries it
/// holds. A new `query` starts again from the first.
#[derive(Clone, Copy)]
struct Paging {
    current: Signal<usize>,
    size: Signal<PageSize>,
}

fn use_paging(query: Memo<String>) -> Paging {
    let mut current = use_signal(|| 1);
    use_effect(move || {
        let _ = query.read();
        current.set(1);
    });
    Paging {
        current,
        size: use_signal(|| PageSize::Fixed(DEFAULT_PER_PAGE)),
    }
}

impl Paging {
    /// The page shown of `total` entries, from 1, how many pages there are,
    /// and the entries it holds.
    fn page(self, total: usize) -> (usize, usize, std::ops::Range<usize>) {
        let per_page = (self.size)().as_option().unwrap_or(total).max(1);
        let pages = total.div_ceil(per_page).max(1);
        let page = (self.current)().clamp(1, pages);
        let start = (page - 1) * per_page;
        (page, pages, start..(start + per_page).min(total))
    }

    /// The choice of the page size, for a list longer than the shortest page.
    fn size_select(self, total: usize) -> Element {
        let Self {
            mut current,
            mut size,
        } = self;
        if total <= DEFAULT_PER_PAGE {
            return rsx! {};
        }
        rsx! {
            PageSizeSelect {
                value: size(),
                with_all: false,
                on_change: move |chosen: PageSize| {
                    size.set(chosen);
                    current.set(1);
                },
            }
        }
    }
}

/// The records under the three filters, those the search finds, a page at a
/// time; and the direction taken by all of them at once.
#[component]
fn Records(
    review: ReadSignal<GeneanetReview>,
    choices: Signal<Choices>,
    query: Memo<String>,
) -> Element {
    let i18n = use_i18n();
    let mut choices = choices;
    let mut filter = use_signal(move || Filter::first_listing(&review.peek().records));
    let mut paging = use_paging(query);
    let words = use_memo(move || {
        let review = review.read();
        let records = review.records.iter();
        records
            .map(|record| fold_words(&record.label))
            .collect::<Vec<_>>()
    });
    let found = use_memo(move || {
        let (review, words, query) = (review.read(), words.read(), query.read());
        let mut found = Filter::ALL.map(|_| Vec::new());
        for (at, record) in review.records.iter().enumerate() {
            if !matches(&words[at], &query) {
                continue;
            }
            for (list, filter) in found.iter_mut().zip(Filter::ALL) {
                if filter.shows(record) {
                    list.push(at);
                }
            }
        }
        found
    });
    let of = move |filter: Filter| {
        let at = Filter::ALL.iter().position(|f| *f == filter);
        found.read()[at.unwrap_or_default()].clone()
    };
    let shown = of(filter());
    let (page, pages, range) = paging.page(shown.len());
    let listed = review.read();
    let allowed = |side| shown.iter().any(|at| can_keep(&listed.records[*at], side));
    let mut take_all = move |side: GeneanetSide| {
        let review = review.peek();
        let mut all = choices.write();
        for record in of(filter()).iter().map(|at| &review.records[*at]) {
            if can_keep(record, side) {
                all.insert(record.id.clone(), Choice::from_side(side));
            }
        }
    };
    rsx! {
        div { class: "geneanet-sync-filters", role: "tablist",
            for tab in Filter::ALL {
                button {
                    class: if filter() == tab { "btn btn-sm btn-primary" } else { "btn btn-sm btn-outline" },
                    r#type: "button",
                    role: "tab",
                    aria_selected: filter() == tab,
                    onclick: move |_| {
                        filter.set(tab);
                        paging.current.set(1);
                    },
                    {i18n.t_args(tab.key(), &[("count", &of(tab).len().to_string())])}
                }
            }
        }
        if !shown.is_empty() {
            div { class: "geneanet-sync-actions",
                if allowed(GeneanetSide::Geneanet) {
                    button {
                        class: "btn btn-sm btn-outline",
                        r#type: "button",
                        onclick: move |_| take_all(GeneanetSide::Geneanet),
                        {i18n.t("geneanet_sync.all_to_oxidgene")}
                    }
                }
                if allowed(GeneanetSide::Oxidgene) {
                    button {
                        class: "btn btn-sm btn-outline",
                        r#type: "button",
                        onclick: move |_| take_all(GeneanetSide::Oxidgene),
                        {i18n.t("geneanet_sync.all_to_geneanet")}
                    }
                }
                {paging.size_select(shown.len())}
            }
        }
        for record in shown[range].iter().map(|at| listed.records[*at].clone()) {
            RecordReview { key: "{record.id}", record, choices }
        }
        Pagination { current_page: paging.current, page, pages }
    }
}

/// A list of the media to tick, those the search finds, a page at a time;
/// `title` says how many are ticked of how many. Nothing when it is empty.
#[component]
fn PickList(
    title: &'static str,
    #[props(default)] desc: Option<&'static str>,
    ticks: Ticks,
    query: Memo<String>,
) -> Element {
    let i18n = use_i18n();
    let Ticks { picks, mut ticked } = ticks;
    let paging = use_paging(query);
    let found = use_memo(move || {
        let (picks, query) = (picks.read(), query.read());
        let found = picks.iter().enumerate();
        found
            .filter(|(_, pick)| matches(&pick.words, &query))
            .map(|(at, _)| at)
            .collect::<Vec<usize>>()
    });
    let mut tick_found = move |on: bool| {
        let picks = picks.peek();
        let mut all = ticked.write();
        for id in found.peek().iter().map(|at| &picks[*at].id) {
            if on {
                all.insert(id.clone());
            } else {
                all.remove(id);
            }
        }
    };
    let picks = picks.read();
    if picks.is_empty() {
        return rsx! {};
    }
    let found = found.read();
    let (page, pages, range) = paging.page(found.len());
    let counts = [
        ("picked", ticks.ids().len().to_string()),
        ("count", picks.len().to_string()),
    ];
    let counts = counts
        .each_ref()
        .map(|(name, count)| (*name, count.as_str()));
    rsx! {
        h4 { class: "geneanet-sync-subtitle", {i18n.t_args(title, &counts)} }
        if let Some(desc) = desc {
            p { class: "settings-card-desc", {i18n.t(desc)} }
        }
        if found.is_empty() {
            p { class: "settings-card-desc", {i18n.t("geneanet_sync.search_none")} }
        } else {
            div { class: "geneanet-sync-actions",
                button {
                    class: "btn btn-sm btn-outline",
                    r#type: "button",
                    onclick: move |_| tick_found(true),
                    {i18n.t_args("geneanet_sync.pick_all", &[("count", &found.len().to_string())])}
                }
                button {
                    class: "btn btn-sm btn-outline",
                    r#type: "button",
                    onclick: move |_| tick_found(false),
                    {i18n.t("geneanet_sync.pick_none")}
                }
                {paging.size_select(found.len())}
            }
        }
        ul { class: "geneanet-sync-picks",
            for pick in found[range].iter().map(|at| picks[*at].clone()) {
                li { key: "{pick.id}",
                    label {
                        input {
                            r#type: "checkbox",
                            checked: ticked.read().contains(&pick.id),
                            onchange: {
                                let id = pick.id.clone();
                                move |event: FormEvent| {
                                    let mut all = ticked.write();
                                    if event.checked() { all.insert(id.clone()); } else { all.remove(&id); }
                                }
                            },
                        }
                        span { "{pick.title}" }
                        span { class: "text-muted", {pick.detail.join(", ")} }
                    }
                }
            }
        }
        Pagination { current_page: paging.current, page, pages }
    }
}

/// One record of the review: its name, what became of it, its lines, and
/// the direction it takes, none at first.
#[component]
fn RecordReview(record: GeneanetReviewRecord, choices: Signal<Choices>) -> Element {
    let i18n = use_i18n();
    let mut choices = choices;
    let id = record.id.clone();
    let choice = choices.read().get(&id).cloned().unwrap_or_default();
    let edited = match (&record.editor, record.edited_at) {
        (Some(editor), Some(at)) => Some(i18n.t_args(
            "geneanet_sync.edited_by",
            &[
                ("editor", editor),
                (
                    "date",
                    &crate::components::history_diff::format_timestamp(&i18n, at),
                ),
            ],
        )),
        _ => None,
    };
    let class = if record.conflict {
        "geneanet-sync-record geneanet-sync-record-choice"
    } else {
        "geneanet-sync-record"
    };
    let directions = [
        (None, "geneanet_sync.direction_none"),
        (
            Some(GeneanetSide::Geneanet),
            "geneanet_sync.direction_oxidgene",
        ),
        (
            Some(GeneanetSide::Oxidgene),
            "geneanet_sync.direction_geneanet",
        ),
    ];
    let offered = directions
        .into_iter()
        .filter(|(side, _)| side.is_none_or(|side| can_keep(&record, side)));
    rsx! {
        div { class,
            div { class: "geneanet-sync-record-head",
                strong { "{record.label}" }
                span { class: "geneanet-sync-badge", {i18n.t(change_key(record.change))} }
                if record.marked {
                    span { class: "geneanet-sync-badge geneanet-sync-badge-marked", {i18n.t("geneanet_sync.marked")} }
                }
            }
            if let Some(edited) = edited {
                p { class: "text-muted geneanet-sync-edited", "{edited}" }
            }
            table { class: "geneanet-sync-lines",
                thead {
                    tr {
                        th { {i18n.t("geneanet_sync.column_field")} }
                        th { {i18n.t("geneanet_sync.column_base")} }
                        th { {i18n.t("geneanet_sync.column_oxidgene")} }
                        th { {i18n.t("geneanet_sync.column_geneanet")} }
                        th {}
                    }
                }
                tbody {
                    for line in record.lines.clone() {
                        LineReview { key: "{line.path}", record: id.clone(), line, choices }
                    }
                }
            }
            div {
                class: "geneanet-sync-actions",
                role: "radiogroup",
                aria_label: i18n.t("geneanet_sync.direction"),
                for (side , key) in offered {
                    {
                        let on = choice.side == side && (side.is_some() || choice.is_nothing());
                        let id = id.clone();
                        rsx! {
                            button {
                                key: "{key}",
                                class: if on { "btn btn-sm btn-primary" } else { "btn btn-sm btn-outline" },
                                r#type: "button",
                                role: "radio",
                                aria_checked: on,
                                onclick: move |_| {
                                    let mut all = choices.write();
                                    match side {
                                        Some(side) => all.entry(id.clone()).or_default().side = Some(side),
                                        None => { all.remove(&id); }
                                    }
                                },
                                {i18n.t(key)}
                            }
                        }
                    }
                }
            }
        }
    }
}

/// One changed field or element: its three values, and for a conflict
/// the side it keeps.
#[component]
fn LineReview(record: String, line: GeneanetReviewLine, choices: Signal<Choices>) -> Element {
    let i18n = use_i18n();
    let mut choices = choices;
    let kept = choices
        .read()
        .get(&record)
        .and_then(|c| c.fields.get(&line.path).copied());
    let conflict = line.kind == GeneanetChangeKind::Conflict;
    let path = line.path.clone();
    let mut keep = move |side: GeneanetSide| {
        let mut all = choices.write();
        all.entry(record.clone())
            .or_default()
            .fields
            .insert(path.clone(), side);
    };
    let mut keep_geneanet = keep.clone();
    let note = matches!(line.field.as_str(), "notes" | "note");
    let base = with_event(&i18n, line.base.clone(), line.base_event.as_ref());
    // A side without the value the base had deleted it: said, not dashed.
    let existed = base.is_some();
    rsx! {
        tr { class: if conflict { "geneanet-sync-line-conflict" } else { "" },
            td { "{line_label(&i18n, &line)}" }
            ValueCell { value: base, note, changed: false, deleted: false }
            ValueCell {
                value: with_event(&i18n, line.oxidgene.clone(), line.oxidgene_event.as_ref()),
                note,
                changed: line.kind == GeneanetChangeKind::ToGeneanet,
                deleted: existed,
            }
            ValueCell {
                value: with_event(&i18n, line.geneanet.clone(), line.geneanet_event.as_ref()),
                note,
                changed: line.kind == GeneanetChangeKind::ToOxidgene,
                deleted: existed,
            }
            td {
                if conflict {
                    button {
                        class: if kept == Some(GeneanetSide::Oxidgene) { "btn btn-sm btn-primary" } else { "btn btn-sm btn-outline" },
                        r#type: "button",
                        onclick: move |_| keep(GeneanetSide::Oxidgene),
                        {i18n.t("geneanet_sync.keep_oxidgene")}
                    }
                    button {
                        class: if kept == Some(GeneanetSide::Geneanet) { "btn btn-sm btn-primary" } else { "btn btn-sm btn-outline" },
                        r#type: "button",
                        onclick: move |_| keep_geneanet(GeneanetSide::Geneanet),
                        {i18n.t("geneanet_sync.keep_geneanet")}
                    }
                }
            }
        }
    }
}

/// What a line changes: its field, after the event the field belongs to and
/// that event's date (« Birth (14 July 1810) — Notes »).
fn line_label(i18n: &I18n, line: &GeneanetReviewLine) -> String {
    let field = field_label(i18n, &line.field);
    let Some(of) = &line.of_event else {
        return field;
    };
    let name = event_name(i18n, &of.event);
    let date = format_date(
        i18n,
        of.calendar,
        of.date_qualifier,
        of.date_value.as_deref(),
        of.date_value2.as_deref(),
    );
    if date.is_empty() {
        format!("{name} — {field}")
    } else {
        format!("{name} ({date}) — {field}")
    }
}

/// An event's type in the reader's language, with its description.
fn event_name(i18n: &I18n, event: &GeneanetEventLabel) -> String {
    let name = i18n.t(crate::utils::event_type_label_key(event.event_type));
    match &event.description {
        Some(description) => format!("{name} ({description})"),
        None => name,
    }
}

/// A side's value, its event type named first in the reader's language
/// when it is an event.
fn with_event(
    i18n: &I18n,
    value: Option<String>,
    event: Option<&GeneanetEventLabel>,
) -> Option<String> {
    let Some(event) = event else {
        return value;
    };
    let name = event_name(i18n, event);
    Some(match value {
        Some(value) => format!("{name} — {value}"),
        None => name,
    })
}

/// One side's value of a review line, `changed` on the side that changed;
/// a note rendered as the person page renders it; `—` where the value never
/// was, and the word for it where the side deleted the value the base had
/// (`deleted`).
///
/// Every note value of a review is in the form OxidGene stores, sanitized
/// on the way in (docs/geneanet-sync.md §7.5), whichever side it comes from.
#[component]
fn ValueCell(value: Option<String>, note: bool, changed: bool, deleted: bool) -> Element {
    let i18n = use_i18n();
    let class = if changed { "geneanet-sync-changed" } else { "" };
    match value {
        Some(value) if note => rsx! {
            td {
                class,
                dangerous_inner_html: note_html_for_display(&value),
            }
        },
        Some(value) => rsx! {
            td { class, {value} }
        },
        None if deleted => rsx! {
            td { class, {i18n.t("geneanet_sync.value_deleted")} }
        },
        None => rsx! {
            td { class, "—" }
        },
    }
}

/// What the sync read from Geneanet: since when, how many entries and
/// records, and the persons Geneanet did not find by their key, which the
/// next sync reads again (docs/geneanet-sync.md §6.2).
#[component]
fn ReadSummary(read: GeneanetRead) -> Element {
    let i18n = use_i18n();
    let counts = [
        ("entries", read.edit_entries.to_string()),
        ("persons", read.persons.to_string()),
        ("families", read.families.to_string()),
    ];
    let args: Vec<(&str, &str)> = counts.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let summary = match read.since {
        Some(at) => {
            let since = crate::components::history_diff::format_timestamp(&i18n, at);
            let mut with_since = args.clone();
            with_since.push(("since", &since));
            i18n.t_args("geneanet_sync.read_since", &with_since)
        }
        None => i18n.t_args("geneanet_sync.read_whole", &args),
    };
    rsx! {
        p { class: "settings-card-desc", {summary} }
        if !read.not_found.is_empty() {
            div { class: "geneanet-sync-warnings",
                p {
                    {i18n.t_plural("geneanet_sync.not_found", read.not_found.len())}
                }
                ul {
                    for key in read.not_found.iter() {
                        li { key: "{key}", {key_label(key)} }
                    }
                }
            }
        }
    }
}

fn change_key(change: GeneanetRecordChange) -> &'static str {
    match change {
        GeneanetRecordChange::Changed => "geneanet_sync.change_changed",
        GeneanetRecordChange::CreatedOnGeneanet => "geneanet_sync.change_created_on_geneanet",
        GeneanetRecordChange::CreatedInOxidgene => "geneanet_sync.change_created_in_oxidgene",
        GeneanetRecordChange::DeletedOnGeneanet => "geneanet_sync.change_deleted_on_geneanet",
        GeneanetRecordChange::DeletedInOxidgene => "geneanet_sync.change_deleted_in_oxidgene",
        GeneanetRecordChange::MergedOnGeneanet => "geneanet_sync.change_merged_on_geneanet",
    }
}

fn media_key(kind: GeneanetMediaChangeKind) -> &'static str {
    match kind {
        GeneanetMediaChangeKind::NewMedium => "geneanet_sync.media_new_medium",
        GeneanetMediaChangeKind::NewLink => "geneanet_sync.media_new_link",
        GeneanetMediaChangeKind::RemovedLink => "geneanet_sync.media_removed_link",
        GeneanetMediaChangeKind::MovedBox => "geneanet_sync.media_moved_box",
        GeneanetMediaChangeKind::Transcript => "geneanet_sync.media_transcript",
    }
}

/// A field of the canonical form, in the user's language; a field without
/// a label of its own as the canonical form names it.
fn field_label(i18n: &I18n, field: &str) -> String {
    let key = match field {
        "" => "geneanet_sync.field_record",
        "surname" => "geneanet_sync.field_surname",
        "first_name" => "geneanet_sync.field_first_name",
        "other_names" => "geneanet_sync.field_other_names",
        "qualifiers" => "geneanet_sync.field_qualifiers",
        "sex" => "geneanet_sync.field_sex",
        "occupation" => "geneanet_sync.field_occupation",
        "titles" => "geneanet_sync.field_titles",
        "private" => "geneanet_sync.field_private",
        "dead" => "geneanet_sync.field_dead",
        "notes" | "note" => "geneanet_sync.field_notes",
        "sources" | "source" => "geneanet_sync.field_sources",
        "events" => "geneanet_sync.field_events",
        "related_parents" => "geneanet_sync.field_related_parents",
        "father" => "geneanet_sync.field_father",
        "mother" => "geneanet_sync.field_mother",
        "children" => "geneanet_sync.field_children",
        "date" => "geneanet_sync.field_date",
        "place" => "geneanet_sync.field_place",
        "witnesses" => "geneanet_sync.field_witnesses",
        other => return other.to_owned(),
    };
    i18n.t(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::GeneanetRecordKind;

    fn record(kinds: &[GeneanetChangeKind]) -> GeneanetReviewRecord {
        let conflict = kinds.contains(&GeneanetChangeKind::Conflict);
        GeneanetReviewRecord {
            id: "p:a".to_owned(),
            kind: GeneanetRecordKind::Person,
            change: GeneanetRecordChange::Changed,
            label: "Person A".to_owned(),
            entity_id: None,
            conflict,
            to_oxidgene: conflict || kinds.contains(&GeneanetChangeKind::ToOxidgene),
            to_geneanet: conflict || kinds.contains(&GeneanetChangeKind::ToGeneanet),
            chosen: false,
            marked: false,
            editor: None,
            edited_at: None,
            lines: kinds
                .iter()
                .enumerate()
                .map(|(at, kind)| GeneanetReviewLine {
                    path: format!("field{at}"),
                    field: format!("field{at}"),
                    kind: *kind,
                    base: None,
                    oxidgene: None,
                    geneanet: None,
                    base_event: None,
                    oxidgene_event: None,
                    geneanet_event: None,
                    of_event: None,
                })
                .collect(),
        }
    }

    fn review(records: Vec<GeneanetReviewRecord>) -> GeneanetReview {
        GeneanetReview {
            records,
            ..GeneanetReview::default()
        }
    }

    #[test]
    fn a_conflict_is_settled_by_nothing_a_side_or_every_line() {
        let record = record(&[GeneanetChangeKind::Conflict, GeneanetChangeKind::Conflict]);
        let mut choice = Choice::default();
        assert!(choice.is_complete(&record), "left alone");
        choice
            .fields
            .insert("field0".to_owned(), GeneanetSide::Geneanet);
        assert!(!choice.is_complete(&record));
        choice
            .fields
            .insert("field1".to_owned(), GeneanetSide::Oxidgene);
        assert!(choice.is_complete(&record));
        assert!(Choice::from_side(GeneanetSide::Oxidgene).is_complete(&record));
    }

    #[test]
    fn the_filters_list_conflicts_and_each_direction() {
        let both = record(&[
            GeneanetChangeKind::ToOxidgene,
            GeneanetChangeKind::ToGeneanet,
        ]);
        assert!(!Filter::Conflicts.shows(&both));
        assert!(Filter::ToOxidgene.shows(&both) && Filter::ToGeneanet.shows(&both));
        assert!(Filter::Conflicts.shows(&record(&[GeneanetChangeKind::Conflict])));
    }

    #[test]
    fn the_search_finds_every_word_without_accents_or_case() {
        let text = fold_words("Person É, Branch A");
        assert!(matches(&text, &fold_words("branch e")));
        assert!(matches(&text, &fold_words("")));
        assert!(!matches(&text, &fold_words("branch z")));
    }

    /// Only what is chosen is sent, and nothing in a direction the record
    /// cannot take or of a record no longer listed.
    #[test]
    fn apply_sends_the_choices_the_review_still_offers() {
        let mut fields = record(&[GeneanetChangeKind::Conflict]);
        fields.id = "p:fields".to_owned();
        let to_geneanet = record(&[GeneanetChangeKind::ToGeneanet]);
        let listed = review(vec![to_geneanet, fields]);
        let ids = Vec::new;
        assert_eq!(
            apply_body(&listed, &Choices::new(), [ids(), ids(), ids(), ids()]),
            GeneanetApply::default()
        );
        let by_line = Choice {
            side: None,
            fields: BTreeMap::from([("field0".to_owned(), GeneanetSide::Geneanet)]),
        };
        let choices = Choices::from([
            ("p:a".to_owned(), Choice::from_side(GeneanetSide::Geneanet)),
            ("p:fields".to_owned(), by_line),
            (
                "p:gone".to_owned(),
                Choice::from_side(GeneanetSide::Oxidgene),
            ),
        ]);
        let medium = uuid::Uuid::from_u128(1).to_string();
        let body = apply_body(
            &listed,
            &choices,
            [
                vec!["m:d1".to_owned()],
                vec![medium],
                ids(),
                vec!["m:o5".to_owned()],
            ],
        );
        assert_eq!(body.resolutions.len(), 1);
        assert_eq!(body.resolutions[0].fields[0].path, "field0");
        assert_eq!(body.take_media, ["m:d1"]);
        assert_eq!(body.send_media.len(), 1);
        assert_eq!(body.delete_deposits, ["m:o5"]);
    }

    /// What an earlier review chose to send opens chosen, nothing else.
    #[test]
    fn a_review_opens_on_the_earlier_choices_only() {
        let mut chosen = record(&[GeneanetChangeKind::ToGeneanet]);
        chosen.chosen = true;
        chosen.id = "p:chosen".to_owned();
        let choices = earlier_choices(&review(vec![
            record(&[GeneanetChangeKind::ToOxidgene]),
            chosen,
        ]));
        assert_eq!(choices.len(), 1);
        assert!(choices["p:chosen"] == Choice::from_side(GeneanetSide::Oxidgene));
    }

    /// What a review's lists hold once drawn: how many of each list are
    /// ticked, and how many the search finds among the media to send.
    type Seen = std::rc::Rc<std::cell::RefCell<Vec<[usize; 4]>>>;

    #[derive(Clone, Props)]
    struct Probe {
        review: GeneanetReview,
        seen: Seen,
    }

    impl PartialEq for Probe {
        fn eq(&self, other: &Self) -> bool {
            std::rc::Rc::ptr_eq(&self.seen, &other.seen)
        }
    }

    fn lists_host(probe: Probe) -> Element {
        let language = use_signal(crate::i18n::Language::english);
        use_context_provider(|| language);
        let review = use_signal(|| probe.review.clone());
        let choices = use_signal(|| earlier_choices(&review.peek()));
        let query = use_memo(|| fold_words("branch a"));
        let media = use_media(I18n::new(language()), review.into());
        let counts = media.lists().map(|ticks| ticks.ids().len());
        probe.seen.borrow_mut().push(counts);
        rsx! {
            Records { review, choices, query }
            PickList { title: "geneanet_sync.unsent_title", ticks: media.send, query }
            PickList { title: "geneanet_sync.media_title", ticks: media.take, query }
        }
    }

    /// The lists draw over several pages, and open with nothing ticked but
    /// the medium an earlier review chose.
    #[test]
    fn the_lists_open_on_the_media_chosen_earlier() {
        let mut review = review(vec![record(&[GeneanetChangeKind::ToGeneanet]); 1]);
        review.unsent_media = (1..=60_u128)
            .map(|at| crate::api::GeneanetUnsentMedium {
                media_id: uuid::Uuid::from_u128(at).into(),
                title: format!("Medium {at}"),
                persons: vec!["Person A Branch A".to_owned()],
                pages: 2,
                chosen: at == 7,
            })
            .collect();
        let seen = Seen::default();
        let probe = Probe {
            review,
            seen: seen.clone(),
        };
        let mut dom = VirtualDom::new_with_props(lists_host, probe);
        dom.rebuild_in_place();
        dom.render_immediate(&mut dioxus::core::NoOpMutations);
        assert_eq!(seen.borrow().last(), Some(&[0, 1, 0, 0]));
    }

    #[test]
    fn a_page_past_the_end_of_a_search_is_its_last() {
        let mut dom = VirtualDom::new(|| {
            let paging = use_paging(use_memo(String::new));
            let mut current = paging.current;
            use_hook(move || current.set(9));
            assert_eq!(paging.page(60), (3, 3, 50..60));
            assert_eq!(paging.page(0), (1, 1, 0..0));
            rsx! {}
        });
        dom.rebuild_in_place();
    }
}
