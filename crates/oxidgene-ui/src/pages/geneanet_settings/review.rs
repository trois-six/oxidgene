//! The review of a sync (docs/ui-settings.md §10b): what differs between
//! the tree and Geneanet's, and what the reader takes of it. Nothing is
//! taken until chosen: each record in one direction, each medium ticked.

use std::collections::{BTreeMap, HashMap, HashSet};

use dioxus::prelude::*;
use oxidgene_core::search::fold_words;

use super::{BusyButton, Tools, View, apply_review, key_label, replacement, spawn_in};
use crate::api::{
    ApiClient, GeneanetApply, GeneanetChangeKind, GeneanetEventLabel, GeneanetEventOf,
    GeneanetFieldChoice, GeneanetMediaChangeKind, GeneanetMediaRecord, GeneanetRead,
    GeneanetRecordChange, GeneanetResolution, GeneanetReview, GeneanetReviewLine,
    GeneanetReviewRecord, GeneanetSide,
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

/// The direction every one of `records` takes among those it can take, for
/// the choice of the whole list to show: `None` when they differ, or when a
/// conflict is settled line by line.
fn shared_direction<'r>(
    records: impl Iterator<Item = &'r GeneanetReviewRecord>,
    choices: &Choices,
) -> Option<Option<GeneanetSide>> {
    let sides = [GeneanetSide::Geneanet, GeneanetSide::Oxidgene];
    let (mut nothing, mut taken) = (true, [true; 2]);
    for record in records {
        let choice = choices.get(&record.id);
        let side = choice.and_then(|choice| choice.side);
        nothing &= choice.is_none_or(Choice::is_nothing);
        for (all, of) in taken.iter_mut().zip(sides) {
            *all &= side == Some(of) || (side.is_none() && !can_keep(record, of));
        }
    }
    if nothing {
        return Some(None);
    }
    let shared = sides.into_iter().zip(taken).find(|(_, all)| *all);
    shared.map(|(side, _)| Some(side))
}

/// What the choice of the whole list shows of the records and media listed.
#[derive(Clone, Copy, PartialEq)]
struct Whole {
    /// The direction every record takes; nothing means no medium either.
    direction: Option<Option<GeneanetSide>>,
    /// Whether every medium is ticked; `None` without a medium.
    media: Option<bool>,
    /// Whether a record or a medium was chosen apart from the others.
    custom: bool,
}

impl Whole {
    fn of(direction: Option<Option<GeneanetSide>>, ticked: impl Iterator<Item = bool>) -> Self {
        let (mut all, mut some, mut listed) = (true, false, false);
        for ticked in ticked {
            (all, some, listed) = (all && ticked, some || ticked, true);
        }
        Self {
            direction: direction.filter(|side| side.is_some() || !some),
            media: listed.then_some(all),
            custom: direction.is_none() || (some && !all),
        }
    }
}

/// Which persons and families the review lists.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Conflicts,
    ToOxidgene,
    ToGeneanet,
    WithMedia,
}

impl Filter {
    const ALL: [Self; 5] = [
        Self::All,
        Self::Conflicts,
        Self::ToOxidgene,
        Self::ToGeneanet,
        Self::WithMedia,
    ];

    /// The filter a review opens on: the conflicts, when there are some.
    fn opening(records: &[GeneanetReviewRecord]) -> Self {
        if records.iter().any(|record| record.conflict) {
            Self::Conflicts
        } else {
            Self::All
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::All => "geneanet_sync.filter_all",
            Self::Conflicts => "geneanet_sync.filter_conflicts",
            Self::ToOxidgene => "geneanet_sync.filter_to_oxidgene",
            Self::ToGeneanet => "geneanet_sync.filter_to_geneanet",
            Self::WithMedia => "geneanet_sync.filter_media",
        }
    }

    /// What its tab says: how many records it lists and, for the media, how
    /// many media they have, one of several records counted once.
    fn label<'c>(self, i18n: &I18n, cards: impl Iterator<Item = &'c Card> + Clone) -> String {
        let mut what = i18n.t_plural("geneanet_sync.records", cards.clone().count());
        if self == Self::WithMedia {
            let media: HashSet<(Way, &str)> = cards
                .flat_map(|card| &card.media)
                .map(|medium| (medium.way, medium.pick.id.as_str()))
                .collect();
            what = format!(
                "{what}, {}",
                i18n.t_plural("geneanet_sync.media", media.len())
            );
        }
        i18n.t_args(self.key(), &[("what", &what)])
    }

    fn shows(self, card: &Card, records: &[GeneanetReviewRecord]) -> bool {
        let record = card.at.map(|at| &records[at]);
        match self {
            Self::All => true,
            Self::Conflicts => record.is_some_and(|record| record.conflict),
            Self::ToOxidgene => record.is_some_and(|r| has(r, GeneanetChangeKind::ToOxidgene)),
            Self::ToGeneanet => record.is_some_and(|r| has(r, GeneanetChangeKind::ToGeneanet)),
            Self::WithMedia => !card.media.is_empty(),
        }
    }
}

fn has(record: &GeneanetReviewRecord, kind: GeneanetChangeKind) -> bool {
    record.lines.iter().any(|line| line.kind == kind)
}

/// A person or a family of the review: its record, when it changed, and the
/// media about it.
#[derive(Clone, PartialEq)]
struct Card {
    /// The record's id in the review.
    id: String,
    label: String,
    /// Its place among the review's records.
    at: Option<usize>,
    media: Vec<CardMedium>,
    /// Its name and its media's titles, folded, which the search reads.
    words: String,
}

/// A medium of a card: one a list of [`Media`] holds, which each card
/// showing it ticks alike.
#[derive(Clone, PartialEq)]
struct CardMedium {
    way: Way,
    pick: Pick,
    /// The events of the card's record it is linked to.
    events: Vec<GeneanetEventOf>,
}

/// What ticking a medium does.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Way {
    /// Takes Geneanet's change of it.
    Take,
    /// Sends the medium.
    Send,
    /// Sends its changes.
    Update,
}

impl Way {
    const ALL: [Self; 3] = [Self::Take, Self::Update, Self::Send];

    const fn key(self) -> &'static str {
        match self {
            Self::Take => "geneanet_sync.medium_to_take",
            Self::Send => "geneanet_sync.medium_to_send",
            Self::Update => "geneanet_sync.medium_to_update",
        }
    }
}

/// The cards of a review: its records in their order, each with its media,
/// then by name the persons and families of whom the media alone differ.
fn cards(records: &[GeneanetReviewRecord], media: Media) -> Vec<Card> {
    let mut cards: Vec<Card> = records
        .iter()
        .enumerate()
        .map(|(at, record)| Card {
            id: record.id.clone(),
            label: record.label.clone(),
            at: Some(at),
            media: Vec::new(),
            words: String::new(),
        })
        .collect();
    let mut places: HashMap<String, usize> = cards
        .iter()
        .enumerate()
        .map(|(at, card)| (card.id.clone(), at))
        .collect();
    for way in Way::ALL {
        for pick in media.of(way).picks.read().iter() {
            for about in &pick.records {
                let place = *places.entry(about.record.clone()).or_insert_with(|| {
                    cards.push(Card {
                        id: about.record.clone(),
                        label: about.label.clone(),
                        at: None,
                        media: Vec::new(),
                        words: String::new(),
                    });
                    cards.len() - 1
                });
                cards[place].media.push(CardMedium {
                    way,
                    pick: pick.clone(),
                    events: about.events.clone(),
                });
            }
        }
    }
    for card in &mut cards {
        let titles = card.media.iter().map(|medium| medium.pick.words.as_str());
        let titles = titles.collect::<Vec<_>>().join(" ");
        card.words = format!("{} {titles}", fold_words(&card.label));
    }
    cards[records.len()..].sort_by(|a, b| (&a.words, &a.id).cmp(&(&b.words, &b.id)));
    cards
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
    /// How much of it there is.
    detail: Vec<String>,
    /// The persons and families it is about, whose cards list it; those of
    /// none are listed apart.
    records: Vec<GeneanetMediaRecord>,
    /// `title` and `detail` folded, which the search reads.
    words: String,
}

impl Pick {
    fn new(
        id: String,
        title: String,
        detail: Vec<String>,
        records: Vec<GeneanetMediaRecord>,
    ) -> Self {
        let words = fold_words(&format!("{title} {}", detail.join(" ")));
        Self {
            id,
            title,
            detail,
            records,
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

    fn tick(mut self, id: &str, on: bool) {
        let mut ticked = self.ticked.write();
        if on {
            ticked.insert(id.to_owned());
        } else {
            ticked.remove(id);
        }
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
    const fn of(self, way: Way) -> Ticks {
        match way {
            Way::Take => self.take,
            Way::Send => self.send,
            Way::Update => self.update,
        }
    }

    /// Ticks, or unticks, all of `media`.
    fn tick<'m>(self, media: impl IntoIterator<Item = &'m CardMedium>, on: bool) {
        for medium in media {
            self.of(medium.way).tick(&medium.pick.id, on);
        }
    }

    fn is_ticked(self, medium: &CardMedium) -> bool {
        self.of(medium.way).ticked.read().contains(&medium.pick.id)
    }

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
                        // A change of nobody of the tree says whom it names.
                        let person = change.person.iter().filter(|_| change.records.is_empty());
                        Pick::new(
                            change.id.clone(),
                            change.title.clone().unwrap_or_else(untitled),
                            [i18n.t(media_key(change.kind))]
                                .into_iter()
                                .chain(person.cloned())
                                .collect(),
                            change.records.clone(),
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
                        let mut detail = Vec::new();
                        if medium.pages > 1 {
                            let count = medium.pages.to_string();
                            detail.push(
                                i18n.t_args("geneanet_sync.unsent_pages", &[("count", &count)]),
                            );
                        }
                        Pick::new(
                            medium.media_id.to_string(),
                            medium.title.clone(),
                            detail,
                            medium.records.clone(),
                        )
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
                        let changes = usize::try_from(medium.changes).unwrap_or(usize::MAX);
                        Pick::new(
                            medium.media_id.to_string(),
                            medium.title.clone(),
                            vec![i18n.t_plural("geneanet_sync.medium_changes", changes)],
                            medium.records.clone(),
                        )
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
                        Pick::new(deposit.id.clone(), title, Vec::new(), Vec::new())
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

/// What changed on Geneanet that applying the choices would leave there, and
/// that replacing the Geneanet tree would lose (docs/geneanet-sync.md §9.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Left {
    /// The records in conflict without a choice.
    conflicts: usize,
    /// The other records.
    records: usize,
    media: usize,
    /// The persons Geneanet did not find, who were not read.
    not_found: usize,
}

impl Left {
    /// Of `review`, with `untaken` media changes of Geneanet left.
    fn of(review: &GeneanetReview, choices: &Choices, untaken: usize) -> Self {
        let unchosen =
            |record: &&GeneanetReviewRecord| choices.get(&record.id).is_none_or(Choice::is_nothing);
        let (conflicts, others): (Vec<_>, Vec<_>) = review
            .records
            .iter()
            .filter(|record| from_geneanet(record))
            .filter(unchosen)
            .partition(|record| record.conflict);
        Self {
            conflicts: conflicts.len(),
            records: others.len(),
            media: untaken,
            not_found: review.read.not_found.len(),
        }
    }

    fn is_nothing(self) -> bool {
        self == Self::default()
    }
}

/// Whether `record` holds something that changed on Geneanet.
fn from_geneanet(record: &GeneanetReviewRecord) -> bool {
    record.conflict || has(record, GeneanetChangeKind::ToOxidgene)
}

/// Whether something changed in OxidGene, without which replacing the
/// Geneanet tree would serve nothing.
fn changed_here(review: &GeneanetReview) -> bool {
    let changed = |record: &GeneanetReviewRecord| {
        record.conflict || has(record, GeneanetChangeKind::ToGeneanet)
    };
    review.records.iter().any(changed)
}

/// Takes from Geneanet every record of `review` that has no choice yet, those
/// in conflict aside, which are the reader's to settle.
fn take_left(review: &GeneanetReview, choices: &mut Choices) {
    for record in &review.records {
        let takes =
            !record.conflict && from_geneanet(record) && can_keep(record, GeneanetSide::Geneanet);
        if takes && choices.get(&record.id).is_none_or(Choice::is_nothing) {
            let side = Choice::from_side(GeneanetSide::Geneanet);
            choices.insert(record.id.clone(), side);
        }
    }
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
    let untaken = listed.media.len() - media.take.ids().len();
    let left = Left::of(&listed, &choices.read(), untaken);
    let replaces = writes_off && changed_here(&listed);
    let take_all_left = move |()| {
        take_left(&review.peek(), &mut choices.write());
        for pick in media.take.picks.peek().iter() {
            media.take.tick(&pick.id, true);
        }
    };
    let tools_replace = tools.clone();
    let api_replace = use_context::<ApiClient>();
    let apply_and_replace = move |()| {
        let body = apply_body(
            &review.peek(),
            &choices.peek(),
            media.lists().map(Ticks::ids),
        );
        let task = replacement::replace(
            api_replace.clone(),
            tools_replace.clone(),
            i18n,
            Some(body),
            on_changed,
        );
        spawn_in(tools_replace.section, task);
    };
    let busy = working() || (tools.running)();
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
            if !media.send.picks.read().is_empty() {
                p { class: "settings-card-desc", {i18n.t("geneanet_sync.unsent_desc")} }
            }
            Records { review, choices, media, query: folded }
            PickList { title: "geneanet_sync.media_title", ticks: media.take, query: folded }
            PickList {
                title: "geneanet_sync.orphans_title",
                desc: "geneanet_sync.orphans_desc",
                ticks: media.delete,
                query: folded,
            }
            PickList {
                title: "geneanet_sync.changed_title",
                ticks: media.update,
                query: folded,
            }
            if listed.indexed_records > 0 {
                p { class: "settings-card-desc",
                    {i18n.t_args("geneanet_sync.indexed_records", &[("count", &listed.indexed_records.to_string())])}
                }
            }
            if replaces {
                ReplaceNote { left, on_take: take_all_left }
            } else if sends && writes_off {
                p { class: "settings-card-desc", {i18n.t("geneanet_sync.writes_off")} }
            }
            if !complete() {
                p { class: "settings-card-desc", {i18n.t("geneanet_sync.choose_each_conflict")} }
            }
            div { class: "geneanet-sync-actions",
                ApplyButtons { replaces, left, busy, complete: complete(), on_apply: apply, on_replace: apply_and_replace }
                button {
                    class: "btn btn-outline",
                    r#type: "button",
                    onclick: move |_| { let mut view = tools.view; view.set(View::Status); },
                    {i18n.t("geneanet_sync.later")}
                }
            }
        }
    }
}

/// What replacing the Geneanet tree sends or, while something of Geneanet's
/// is `left`, what has to be taken from it first.
#[component]
fn ReplaceNote(left: Left, on_take: EventHandler<()>) -> Element {
    let i18n = use_i18n();
    if left.is_nothing() {
        return rsx! {
            p { class: "settings-card-desc", {i18n.t("geneanet_sync.replaces_whole")} }
        };
    }
    let mut what = Vec::new();
    for (key, count) in [
        ("geneanet_sync.records", left.records + left.conflicts),
        ("geneanet_sync.media", left.media),
    ] {
        if count > 0 {
            what.push(i18n.t_plural(key, count));
        }
    }
    rsx! {
        if !what.is_empty() {
            p { class: "settings-card-desc",
                {i18n.t_args("geneanet_sync.replace_left", &[("what", &what.join(", "))])}
            }
        }
        if left.not_found > 0 {
            p { class: "settings-card-desc",
                {i18n.t_args("geneanet_sync.replace_not_found", &[("count", &left.not_found.to_string())])}
            }
        }
        if left.records + left.media > 0 {
            div { class: "geneanet-sync-actions",
                button {
                    class: "btn btn-sm btn-outline",
                    r#type: "button",
                    onclick: move |_| on_take.call(()),
                    {i18n.t("geneanet_sync.take_left")}
                }
            }
        }
    }
}

/// Apply, alone or, when `replaces`, with the replacement of the Geneanet
/// tree, which waits while something of Geneanet's is `left`, beside what
/// applies in OxidGene only.
#[component]
fn ApplyButtons(
    replaces: bool,
    left: Left,
    busy: bool,
    complete: bool,
    on_apply: EventHandler<()>,
    on_replace: EventHandler<()>,
) -> Element {
    let i18n = use_i18n();
    if !replaces {
        return rsx! {
            BusyButton {
                label: i18n.t("geneanet_sync.apply"),
                busy,
                disabled: !complete,
                onclick: on_apply,
            }
        };
    }
    rsx! {
        BusyButton {
            label: i18n.t("geneanet_sync.apply_and_replace"),
            busy,
            disabled: !complete || !left.is_nothing(),
            onclick: on_replace,
        }
        button {
            class: "btn btn-outline",
            r#type: "button",
            disabled: busy || !complete,
            onclick: move |_| on_apply.call(()),
            {i18n.t("geneanet_sync.apply_only")}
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

/// The persons and families under the filters, those the search finds, a page
/// at a time, each with its media; and the direction taken by all of them at
/// once.
#[component]
fn Records(
    review: ReadSignal<GeneanetReview>,
    choices: Signal<Choices>,
    media: Media,
    query: Memo<String>,
) -> Element {
    let i18n = use_i18n();
    let mut choices = choices;
    let mut filter = use_signal(move || Filter::opening(&review.peek().records));
    let mut paging = use_paging(query);
    let cards = use_memo(move || cards(&review.read().records, media));
    let found = use_memo(move || {
        let (review, cards, query) = (review.read(), cards.read(), query.read());
        let mut found = Filter::ALL.map(|_| Vec::new());
        for (at, card) in cards.iter().enumerate() {
            if !matches(&card.words, &query) {
                continue;
            }
            for (list, filter) in found.iter_mut().zip(Filter::ALL) {
                if filter.shows(card, &review.records) {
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
    let listed_cards = cards.read();
    let allowed = |side| {
        let mut records = shown.iter().filter_map(|at| listed_cards[*at].at);
        records.any(|at| can_keep(&listed.records[at], side))
    };
    let whole = use_memo(move || {
        let (review, cards) = (review.read(), cards.read());
        let shown = of(filter());
        let records = shown.iter().filter_map(|at| cards[*at].at);
        let direction = shared_direction(records.map(|at| &review.records[at]), &choices.read());
        let listed = shown.iter().flat_map(|at| &cards[*at].media);
        Whole::of(direction, listed.map(|medium| media.is_ticked(medium)))
    });
    let tick_all = move |on: bool| {
        let cards = cards.peek();
        media.tick(of(filter()).iter().flat_map(|at| &cards[*at].media), on);
    };
    let take_all = move |side: Option<GeneanetSide>| {
        let (review, cards) = (review.peek(), cards.peek());
        let mut all = choices.write();
        let shown = of(filter());
        let records = shown.iter().filter_map(|at| cards[*at].at);
        for record in records.map(|at| &review.records[at]) {
            match side {
                Some(side) if can_keep(record, side) => {
                    all.insert(record.id.clone(), Choice::from_side(side));
                }
                Some(_) => {}
                None => {
                    all.remove(&record.id);
                }
            }
        }
        if side.is_none() {
            tick_all(false);
        }
    };
    if listed_cards.is_empty() {
        return rsx! {};
    }
    rsx! {
        div {
            class: "geneanet-sync-filters",
            role: "tablist",
            aria_label: i18n.t("geneanet_sync.show"),
            span { class: "geneanet-sync-choice-label", {i18n.t("geneanet_sync.show")} }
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
                    {tab.label(&i18n, of(tab).iter().map(|at| &listed_cards[*at]))}
                }
            }
        }
        if !shown.is_empty() {
            WholeList {
                whole: whole(),
                to_oxidgene: allowed(GeneanetSide::Geneanet),
                to_geneanet: allowed(GeneanetSide::Oxidgene),
                on_pick: take_all,
                on_media: tick_all,
            }
            div { class: "geneanet-sync-actions",
                {paging.size_select(shown.len())}
            }
        } else {
            p { class: "settings-card-desc", {i18n.t("geneanet_sync.search_none")} }
        }
        for card in shown[range].iter().map(|at| listed_cards[*at].clone()) {
            CardReview {
                key: "{card.id}",
                record: card.at.map(|at| listed.records[at].clone()),
                card,
                choices,
                media,
            }
        }
        Pagination { current_page: paging.current, page, pages }
    }
}

/// A list of the media to tick that no card lists, being about nobody of the
/// tree: those the search finds, a page at a time; `title` says how many are
/// ticked of how many. Nothing when it is empty.
#[component]
fn PickList(
    title: &'static str,
    #[props(default)] desc: Option<&'static str>,
    ticks: Ticks,
    query: Memo<String>,
) -> Element {
    let i18n = use_i18n();
    let picks = use_memo(move || {
        let picks = ticks.picks.read();
        let apart = picks.iter().filter(|pick| pick.records.is_empty());
        apart.cloned().collect::<Vec<Pick>>()
    });
    let paging = use_paging(query);
    let found = use_memo(move || {
        let (picks, query) = (picks.read(), query.read());
        let found = picks.iter().enumerate();
        found
            .filter(|(_, pick)| matches(&pick.words, &query))
            .map(|(at, _)| at)
            .collect::<Vec<usize>>()
    });
    let tick_found = move |on: bool| {
        let picks = picks.peek();
        for at in found.peek().iter() {
            ticks.tick(&picks[*at].id, on);
        }
    };
    let picks = picks.read();
    if picks.is_empty() {
        return rsx! {};
    }
    let found = found.read();
    let (page, pages, range) = paging.page(found.len());
    let ticked = {
        let all = ticks.ticked.read();
        picks.iter().filter(|pick| all.contains(&pick.id)).count()
    };
    let counts = [
        ("picked", ticked.to_string()),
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
                    PickBox { detail: pick.detail.join(", "), pick, ticks }
                }
            }
        }
        Pagination { current_page: paging.current, page, pages }
    }
}

/// A medium to tick, with what is said of it.
#[component]
fn PickBox(pick: Pick, detail: String, ticks: Ticks) -> Element {
    let ticked = ticks.ticked.read().contains(&pick.id);
    rsx! {
        label {
            input {
                r#type: "checkbox",
                checked: ticked,
                onchange: move |event: FormEvent| ticks.tick(&pick.id, event.checked()),
            }
            span { "{pick.title}" }
            span { class: "text-muted", "{detail}" }
        }
    }
}

/// One person or family of the review: its record, when it changed, then
/// its media.
#[component]
fn CardReview(
    card: Card,
    record: Option<GeneanetReviewRecord>,
    choices: Signal<Choices>,
    media: Media,
) -> Element {
    let conflict = record.as_ref().is_some_and(|record| record.conflict);
    let class = if conflict {
        "geneanet-sync-record geneanet-sync-record-choice"
    } else {
        "geneanet-sync-record"
    };
    rsx! {
        div { class,
            if let Some(record) = record {
                RecordReview { record, choices }
            } else {
                div { class: "geneanet-sync-record-head", strong { "{card.label}" } }
            }
            if !card.media.is_empty() {
                CardMedia { listed: card.media, media }
            }
        }
    }
}

/// The media of a card, each ticked apart from the record's direction, and
/// wherever else it is listed.
#[component]
fn CardMedia(listed: Vec<CardMedium>, media: Media) -> Element {
    let i18n = use_i18n();
    let all = listed.iter().all(|medium| media.is_ticked(medium));
    let count = listed.len().to_string();
    let detail = |medium: &CardMedium| {
        let events = medium.events.iter().map(|of| dated_event(&i18n, of));
        let detail = events.chain(medium.pick.detail.iter().cloned());
        detail
            .chain([i18n.t(medium.way.key())])
            .collect::<Vec<_>>()
            .join(", ")
    };
    rsx! {
        div { class: "geneanet-sync-card-media",
            div { class: "geneanet-sync-record-head",
                strong { {i18n.t("geneanet_sync.card_media")} }
                button {
                    class: "btn btn-sm btn-outline",
                    r#type: "button",
                    onclick: {
                        let listed = listed.clone();
                        move |_| media.tick(&listed, !all)
                    },
                    if all {
                        {i18n.t("geneanet_sync.pick_none")}
                    } else {
                        {i18n.t_args("geneanet_sync.pick_all", &[("count", &count)])}
                    }
                }
            }
            ul { class: "geneanet-sync-picks",
                for medium in listed.iter() {
                    li { key: "{medium.pick.id}",
                        PickBox {
                            pick: medium.pick.clone(),
                            detail: detail(medium),
                            ticks: media.of(medium.way),
                        }
                    }
                }
            }
        }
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
    let held = if choice.side.is_some() || choice.is_nothing() {
        Some(choice.side)
    } else {
        None
    };
    let picked = id.clone();
    let on_pick = move |side: Option<GeneanetSide>| {
        let mut all = choices.write();
        match side {
            Some(side) => all.entry(picked.clone()).or_default().side = Some(side),
            None => {
                all.remove(&picked);
            }
        }
    };
    rsx! {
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
        Directions {
            label: i18n.t("geneanet_sync.direction"),
            to_oxidgene: record.to_oxidgene,
            to_geneanet: record.to_geneanet,
            held,
            on_pick,
        }
    }
}

/// The choice given to every record listed at once: a direction, and their
/// media.
#[component]
fn WholeList(
    whole: Whole,
    to_oxidgene: bool,
    to_geneanet: bool,
    on_pick: EventHandler<Option<GeneanetSide>>,
    on_media: EventHandler<bool>,
) -> Element {
    let i18n = use_i18n();
    rsx! {
        div { class: "geneanet-sync-whole",
            Directions {
                label: i18n.t("geneanet_sync.direction_all"),
                titled: true,
                to_oxidgene,
                to_geneanet,
                held: whole.direction,
                on_pick,
            }
            if let Some(ticked) = whole.media {
                label {
                    input {
                        r#type: "checkbox",
                        checked: ticked,
                        onchange: move |event: FormEvent| on_media.call(event.checked()),
                    }
                    {i18n.t("geneanet_sync.with_media")}
                }
            }
            if whole.custom {
                span { class: "geneanet-sync-badge", role: "status", {i18n.t("geneanet_sync.custom")} }
            }
        }
    }
}

/// The choice of a direction, or of none, of one record or of the whole
/// list: `held` is the one taken, if there is one.
#[component]
fn Directions(
    label: String,
    #[props(default)] titled: bool,
    to_oxidgene: bool,
    to_geneanet: bool,
    held: Option<Option<GeneanetSide>>,
    on_pick: EventHandler<Option<GeneanetSide>>,
) -> Element {
    let i18n = use_i18n();
    let directions = [
        (true, None, "geneanet_sync.direction_none"),
        (
            to_oxidgene,
            Some(GeneanetSide::Geneanet),
            "geneanet_sync.direction_oxidgene",
        ),
        (
            to_geneanet,
            Some(GeneanetSide::Oxidgene),
            "geneanet_sync.direction_geneanet",
        ),
    ];
    let offered = directions.into_iter().filter(|(offered, ..)| *offered);
    rsx! {
        div {
            class: "geneanet-sync-actions",
            role: "radiogroup",
            aria_label: "{label}",
            if titled {
                span { class: "geneanet-sync-choice-label", "{label}" }
            }
            for (_ , side , key) in offered {
                button {
                    key: "{key}",
                    class: if held == Some(side) { "btn btn-sm btn-primary" } else { "btn btn-sm btn-outline" },
                    r#type: "button",
                    role: "radio",
                    aria_checked: held == Some(side),
                    onclick: move |_| on_pick.call(side),
                    {i18n.t(key)}
                }
            }
        }
    }
}

/// One changed field or element: its three values, and for a conflict
/// the side it keeps, its own or the record's.
#[component]
fn LineReview(record: String, line: GeneanetReviewLine, choices: Signal<Choices>) -> Element {
    let i18n = use_i18n();
    let mut choices = choices;
    let kept = choices
        .read()
        .get(&record)
        .and_then(|c| c.fields.get(&line.path).copied().or(c.side));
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
    format!("{} — {field}", dated_event(i18n, of))
}

/// An event's type and its date: « Birth (14 July 1810) ».
fn dated_event(i18n: &I18n, of: &GeneanetEventOf) -> String {
    let name = event_name(i18n, &of.event);
    let date = format_date(
        i18n,
        of.calendar,
        of.date_qualifier,
        of.date_value.as_deref(),
        of.date_value2.as_deref(),
    );
    if date.is_empty() {
        name
    } else {
        format!("{name} ({date})")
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

    #[test]
    fn a_replacement_waits_for_every_change_of_geneanet() {
        let mut review = GeneanetReview {
            records: vec![
                record(&[GeneanetChangeKind::ToGeneanet]),
                record(&[GeneanetChangeKind::ToOxidgene]),
                record(&[GeneanetChangeKind::Conflict]),
            ],
            ..GeneanetReview::default()
        };
        for (record, id) in review.records.iter_mut().zip(["p:a", "p:b", "p:c"]) {
            record.id = id.to_owned();
            record.to_oxidgene = true;
        }
        review.read.not_found.push("person_c|branch_a|0".to_owned());
        let mut choices = Choices::new();
        let left = Left {
            conflicts: 1,
            records: 1,
            media: 2,
            not_found: 1,
        };
        assert_eq!(Left::of(&review, &choices, 2), left);
        // Taking what is left settles neither a conflict nor a record that
        // changed in OxidGene alone: it is in the file, chosen or not.
        take_left(&review, &mut choices);
        assert_eq!(choices.keys().collect::<Vec<_>>(), ["p:b"]);
        review.read.not_found.clear();
        choices.insert("p:c".to_owned(), Choice::from_side(GeneanetSide::Oxidgene));
        assert!(Left::of(&review, &choices, 0).is_nothing());
    }

    #[test]
    fn a_replacement_needs_a_change_made_in_oxidgene() {
        let review = |kind| GeneanetReview {
            records: vec![record(&[kind])],
            ..GeneanetReview::default()
        };
        assert!(changed_here(&review(GeneanetChangeKind::ToGeneanet)));
        assert!(changed_here(&review(GeneanetChangeKind::Conflict)));
        assert!(!changed_here(&review(GeneanetChangeKind::ToOxidgene)));
    }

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
        let conflict = record(&[GeneanetChangeKind::Conflict]);
        assert!(Filter::opening(&[both.clone(), conflict.clone()]) == Filter::Conflicts);
        let records = [both, conflict];
        let card = |at: Option<usize>| Card {
            id: "p:a".to_owned(),
            label: "Person A".to_owned(),
            at,
            media: Vec::new(),
            words: String::new(),
        };
        let listed = |at| Filter::ALL.map(|filter| filter.shows(&card(at), &records));
        assert_eq!(listed(Some(0)), [true, false, true, true, false]);
        assert_eq!(listed(Some(1)), [true, true, false, false, false]);
        assert_eq!(listed(None), [true, false, false, false, false]);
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

    /// The choice of the whole list shows what every record listed takes, one
    /// that cannot take it left aside, and nothing once they differ.
    #[test]
    fn the_whole_list_shows_the_direction_its_records_share() {
        let mut only_local = record(&[GeneanetChangeKind::ToOxidgene]);
        only_local.id = "p:b".to_owned();
        let records = [record(&[GeneanetChangeKind::Conflict]), only_local];
        let shared = |choices: &Choices| shared_direction(records.iter(), choices);
        let mut choices = Choices::new();
        assert!(shared(&choices) == Some(None));
        choices.insert("p:a".to_owned(), Choice::from_side(GeneanetSide::Oxidgene));
        assert!(shared(&choices) == Some(Some(GeneanetSide::Oxidgene)));
        choices.insert("p:b".to_owned(), Choice::from_side(GeneanetSide::Geneanet));
        assert!(shared(&choices).is_none());
        choices.insert("p:a".to_owned(), Choice::from_side(GeneanetSide::Geneanet));
        assert!(shared(&choices) == Some(Some(GeneanetSide::Geneanet)));
    }

    /// The whole list is no longer of one piece once a medium or a record is
    /// chosen apart; nothing is held only while no medium is ticked.
    #[test]
    fn a_medium_or_a_record_apart_makes_the_whole_list_custom() {
        let whole = |direction, ticked: &[bool]| Whole::of(direction, ticked.iter().copied());
        let to_geneanet = Some(Some(GeneanetSide::Oxidgene));
        let state = |w: Whole| (w.media, w.custom);
        assert!(whole(Some(None), &[false, false]).direction == Some(None));
        assert_eq!(state(whole(to_geneanet, &[])), (None, false));
        assert_eq!(
            state(whole(to_geneanet, &[true, true])),
            (Some(true), false)
        );
        assert_eq!(
            state(whole(to_geneanet, &[true, false])),
            (Some(false), true)
        );
        assert_eq!(state(whole(None, &[true, true])), (Some(true), true));
        assert!(whole(Some(None), &[true, true]).direction.is_none());
    }

    /// What a review holds each time it is drawn: how many media of each
    /// list are ticked.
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
            Records { review, choices, media, query }
            PickList { title: "geneanet_sync.media_title", ticks: media.take, query }
        }
    }

    /// The lists draw over several pages, and open with nothing ticked but
    /// the medium an earlier review chose.
    #[test]
    fn the_review_opens_on_the_media_chosen_earlier() {
        let mut review = review(vec![record(&[GeneanetChangeKind::ToGeneanet]); 1]);
        review.unsent_media = (1..=60_u128)
            .map(|at| crate::api::GeneanetUnsentMedium {
                media_id: uuid::Uuid::from_u128(at).into(),
                title: format!("Medium {at}"),
                records: vec![about(at % 20)],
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

    fn about(person: u128) -> GeneanetMediaRecord {
        let id = uuid::Uuid::from_u128(person);
        GeneanetMediaRecord {
            record: format!("p:{id}"),
            kind: GeneanetRecordKind::Person,
            entity_id: id.into(),
            label: format!("Person {person}, Branch A"),
            events: Vec::new(),
        }
    }

    /// A medium is under each person it shows, whose record changed or not,
    /// and ticked under one is ticked under all.
    #[test]
    fn a_medium_shared_by_two_persons_is_ticked_once() {
        let mut dom = VirtualDom::new(|| {
            let language = use_signal(crate::i18n::Language::english);
            use_context_provider(|| language);
            let review = use_signal(|| {
                let mut changed = record(&[GeneanetChangeKind::ToGeneanet]);
                changed.id = about(2).record;
                let mut review = review(vec![changed]);
                review.unsent_media = vec![crate::api::GeneanetUnsentMedium {
                    media_id: uuid::Uuid::from_u128(9).into(),
                    title: "Group picture".to_owned(),
                    records: vec![about(1), about(2)],
                    pages: 1,
                    chosen: false,
                }];
                review
            });
            let media = use_media(I18n::new(language()), review.into());
            let cards = cards(&review.read().records, media);
            assert_eq!(cards.len(), 2);
            assert_eq!((cards[0].at, cards[1].at), (Some(0), None));
            let i18n = I18n::new(language());
            let label = |filter: Filter| filter.label(&i18n, cards.iter());
            assert_eq!(label(Filter::All), "All (2 records)");
            assert_eq!(label(Filter::WithMedia), "With media (2 records, 1 medium)");
            assert!(matches(&cards[1].words, &fold_words("group branch")));
            use_hook(|| {
                media.tick(&cards[1].media, true);
                assert!(media.is_ticked(&cards[0].media[0]));
                assert_eq!(media.send.ids().len(), 1, "sent once");
            });
            rsx! {}
        });
        dom.rebuild_in_place();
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
