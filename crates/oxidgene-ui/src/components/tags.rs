//! Tags on records (docs/ui-common.md §4.18): the picker that puts a tag
//! on a record or takes it off, and the chips and dots that show a record's
//! tags. The picker is one component for every kind of record.

use std::collections::HashMap;
use std::rc::Rc;

use dioxus::prelude::*;
use oxidgene_core::search::fold_words;
use oxidgene_core::types::{RecordKind, TAG_COLOR_SLOTS, TagRef};
use uuid::Uuid;

use crate::api::{ApiClient, ApiError, TagView};
use crate::browser::page;
use crate::components::context_menu::{
    ContextMenuSurface, LONG_PRESS_MS, MenuButton, focus_trigger, trigger_point,
};
use crate::components::modal::Modal;
use crate::components::text_field::TextInput;
use crate::i18n::{I18n, use_i18n};
use crate::nav_history::{use_restored_view, use_saved_view};
use crate::permissions::{Permission, use_tree_permissions};
use crate::router::Route;
use crate::ui_observability::use_ui_resource;
use crate::writes::use_write_generations;
use oxidgene_contract::tag::BulkTagAction;
use oxidgene_contract::tag::TagTarget;
use oxidgene_core::id::Id;

/// Badges a list row shows before the `+n` that counts the rest.
pub(crate) const ROW_BADGE_BUDGET: usize = 3;
/// Badges a profile header shows before its toggle expands the rest (the count
/// rule of docs/ui-common.md §4.18).
const HEADER_BADGE_BUDGET: usize = 2;

/// The colour of each palette slot, as a `var()` reference to its theme
/// token. The references are spelled out here so the stylesheet guard
/// finds each one and checks that the themes define it.
const TAG_VARS: [&str; 12] = [
    "var(--tag-0)",
    "var(--tag-1)",
    "var(--tag-2)",
    "var(--tag-3)",
    "var(--tag-4)",
    "var(--tag-5)",
    "var(--tag-6)",
    "var(--tag-7)",
    "var(--tag-8)",
    "var(--tag-9)",
    "var(--tag-10)",
    "var(--tag-11)",
];

const _: () = assert!(TAG_VARS.len() == TAG_COLOR_SLOTS as usize);

/// The colour a new tag takes: the slot the fewest of the tree's tags use,
/// the lowest index on a tie, so the first twelve tags all differ
/// (docs/data-model.md, Tag).
pub(crate) fn next_color(tags: &[TagView]) -> i16 {
    (0..TAG_COLOR_SLOTS)
        .min_by_key(|slot| tags.iter().filter(|tag| tag.color == *slot).count())
        .unwrap_or(0)
}

/// The palette slot a tag draws with, kept inside the twelve declared.
fn tag_slot(color: i16) -> usize {
    color.clamp(0, TAG_COLOR_SLOTS - 1) as usize
}

/// The inline style that paints a dot in a tag's colour.
pub(crate) fn dot_style(color: i16) -> String {
    format!("background: {};", tag_colour(color))
}

/// The `var()` reference to the theme token of a tag's colour, for SVG
/// fills and strokes.
pub(crate) fn tag_colour(color: i16) -> &'static str {
    TAG_VARS[tag_slot(color)]
}

/// Scrolls the option with this DOM id into its listbox, so the keyboard
/// position stays visible.
fn scroll_option_into_view(id: &str) {
    page::scroll_into_view(id);
}

/// The DOM id of the option at `index` in the picker of a record.
fn option_dom_id(record_id: Uuid, index: usize) -> String {
    format!("tag-picker-{record_id}-{index}")
}

/// The label of a tag as the picker matches it.
fn folded(label: &str) -> String {
    fold_words(label)
}

/// Whether the filter `typed` leaves the tag `label`: the folded label
/// contains the folded filter, so case and accents do not matter.
pub(crate) fn filter_matches(label: &str, typed: &str) -> bool {
    folded(label).contains(&folded(typed))
}

/// Keeps a record's tags in the order the vocabulary lists them.
fn sort_tags(tags: &mut [TagRef]) {
    tags.sort_by_key(|tag| folded(&tag.label));
}

/// The vocabulary tags the filter `typed` leaves, the tags the record carries
/// first, and whether the typed label is new, so the picker offers to
/// create it.
fn picker_options(vocabulary: &[TagView], carried: &[TagRef], typed: &str) -> (Vec<TagView>, bool) {
    let typed = typed.trim();
    let needle = folded(typed);
    let mut options: Vec<TagView> = vocabulary
        .iter()
        .filter(|tag| filter_matches(&tag.label, typed))
        .cloned()
        .collect();
    // The tags the record carries come first; the stable sort keeps the
    // vocabulary's order within each group.
    options.sort_by_key(|tag| !carried.iter().any(|carried| carried.id == tag.id));
    let create = !typed.is_empty() && !vocabulary.iter().any(|tag| folded(&tag.label) == needle);
    (options, create)
}

/// A tag and the record it is put on or taken off.
type TagOnRecord = (Uuid, Uuid);

/// The write of one tag on one record that is unanswered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TagWrite {
    /// Whether the write asks for the tag carried.
    sent: bool,
    /// The reader's latest choice, sent once the write is answered when it
    /// differs from what the server then holds.
    wanted: bool,
}

/// The writes of each tag on each record, one at a time in the order the
/// reader made them (docs/ui-common.md §4.18): while one is unanswered, only
/// the reader's latest choice is kept. Without it a PUT and a DELETE of the
/// same tag could reach the server in either order, and leave it holding
/// the opposite of what the picker shows.
#[derive(Debug, Default)]
struct TagWrites {
    unanswered: HashMap<TagOnRecord, TagWrite>,
}

impl TagWrites {
    /// The reader wants the tag carried (`on`) or not. Returns the write to
    /// send now, or `None` when one of that tag on that record is in flight:
    /// the choice then waits for its answer.
    fn want(&mut self, key: TagOnRecord, on: bool) -> Option<bool> {
        if let Some(write) = self.unanswered.get_mut(&key) {
            write.wanted = on;
            return None;
        }
        self.unanswered.insert(
            key,
            TagWrite {
                sent: on,
                wanted: on,
            },
        );
        Some(on)
    }

    /// The server accepted the write in flight: it holds what was sent.
    /// Returns the reader's later choice to send next, or `None` when the
    /// server holds the latest one.
    fn accepted(&mut self, key: TagOnRecord) -> Option<bool> {
        let write = self.unanswered.get_mut(&key)?;
        if write.wanted == write.sent {
            self.unanswered.remove(&key);
            return None;
        }
        write.sent = write.wanted;
        Some(write.sent)
    }

    /// The server refused the write in flight: it holds what it held before.
    /// A choice kept behind it is dropped, never sent again.
    fn refused(&mut self, key: TagOnRecord) {
        self.unanswered.remove(&key);
    }
}

thread_local! {
    /// The application's unanswered tag writes. They outlive the picker that
    /// started them, and a picker opened again on the record finds them.
    static TAG_WRITES: std::cell::RefCell<TagWrites> = std::cell::RefCell::default();
}

/// What a picker's writes of a record's tags act on: the record, the list
/// the picker shows and the line saying why a write failed. Each is read
/// through `try_write`, the writes outliving the picker.
#[derive(Clone)]
struct RecordTagWriter {
    api: ApiClient,
    i18n: I18n,
    tree_id: Uuid,
    kind: RecordKind,
    record_id: Uuid,
    carried: Signal<Vec<TagRef>>,
    error: Signal<Option<String>>,
    /// Where a refusal is said once the picker is closed.
    toasts: Option<crate::components::toast::Toasts>,
}

impl RecordTagWriter {
    /// Puts `tag` on the record or takes it off: the picker shows the choice
    /// at once, and it is written after the tag's write in flight, if any.
    fn toggle(&self, tag: TagRef) {
        let on = !self
            .carried
            .peek()
            .iter()
            .any(|carried| carried.id == tag.id);
        self.show(&tag, on);
        if let Some(first) =
            TAG_WRITES.with_borrow_mut(|writes| writes.want((tag.id, self.record_id), on))
        {
            // Not tied to the picker: a choice made as it closes is still
            // written.
            dioxus::core::spawn_forever(self.clone().send(tag, first));
        }
    }

    /// Sends the writes of `tag`, starting with `first`, one after the other
    /// until the server holds the reader's latest choice or refuses one; a
    /// refusal puts the tag back as the server holds it.
    async fn send(self, tag: TagRef, first: bool) {
        let key = (tag.id, self.record_id);
        let mut on = first;
        loop {
            let written = if on {
                self.api
                    .tag_record(self.tree_id, tag.id, self.kind, self.record_id)
                    .await
            } else {
                self.api
                    .untag_record(self.tree_id, tag.id, self.kind, self.record_id)
                    .await
            };
            if let Err(err) = written {
                TAG_WRITES.with_borrow_mut(|writes| writes.refused(key));
                self.show(&tag, !on);
                self.say(Some(error_message(&self.i18n, &err)));
                return;
            }
            self.say(None);
            match TAG_WRITES.with_borrow_mut(|writes| writes.accepted(key)) {
                Some(next) => on = next,
                None => return,
            }
        }
    }

    /// Shows `tag` carried or not in the picker's list, while it is open.
    fn show(&self, tag: &TagRef, on: bool) {
        let mut carried = self.carried;
        let Ok(mut list) = carried.try_write() else {
            return;
        };
        list.retain(|carried| carried.id != tag.id);
        if on {
            list.push(tag.clone());
            sort_tags(&mut list);
        }
    }

    /// Says why a write failed under the picker's field, or in a toast once
    /// the picker is closed; `None` clears the line.
    fn say(&self, message: Option<String>) {
        let mut error = self.error;
        match error.try_write() {
            Ok(mut line) => *line = message,
            Err(_) => {
                if let (Some(message), Some(toasts)) = (message, self.toasts) {
                    toasts.error(message);
                }
            }
        }
    }
}

/// What a failed tag write says, translated from the server's error code.
pub(crate) fn error_message(i18n: &I18n, error: &ApiError) -> String {
    let key = match error.code().as_deref() {
        Some("conflict") => "tag.error.conflict",
        Some("validation_error") => "tag.error.validation",
        Some("not_found") => "tag.error.not_found",
        _ => "tag.error.generic",
    };
    i18n.t(key)
}

/// The keys the picker answers to, reduced to what it does with each.
enum Step {
    Move(usize),
    Activate,
    Close,
}

/// The step a key asks for. Space toggles only where the list has focus:
/// in the filter field it is a letter of the search.
fn key_step(key: &Key, in_list: bool, active: usize, count: usize) -> Option<Step> {
    match key {
        Key::ArrowDown => Some(Step::Move((active + 1).min(count.saturating_sub(1)))),
        Key::ArrowUp => Some(Step::Move(active.saturating_sub(1))),
        Key::Enter => Some(Step::Activate),
        Key::Character(typed) if in_list && typed == " " => Some(Step::Activate),
        Key::Escape => Some(Step::Close),
        _ => None,
    }
}

/// Props of [`TagPicker`].
#[derive(Props, Clone, PartialEq)]
pub struct TagPickerProps {
    pub tree_id: Uuid,
    pub kind: RecordKind,
    pub record_id: Uuid,
    /// The tags the record carries now.
    pub tags: Vec<TagRef>,
    /// Where the menu opens, in client coordinates.
    pub x: f64,
    pub y: f64,
    /// Called when the picker closes. The views showing the record read its
    /// tags again by themselves after each write (docs/architecture.md §5.1).
    pub on_close: EventHandler<()>,
}

/// The tag picker: a filter over the tree's vocabulary, a checkbox per tag
/// and a line that creates the typed label. Checking a tag writes at once.
#[component]
pub fn TagPicker(props: TagPickerProps) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let tree_id = props.tree_id;
    let kind = props.kind;
    let record_id = props.record_id;

    // Read again after each write to the tree: a tag created here among them.
    let writes = use_write_generations();
    let vocabulary = {
        let api = api.clone();
        use_ui_resource("tag_vocabulary", move || {
            let api = api.clone();
            let _written = writes.tree(tree_id);
            async move { api.list_tags(tree_id).await }
        })
    };

    let carried = use_signal(|| {
        let mut tags = props.tags.clone();
        sort_tags(&mut tags);
        tags
    });
    let mut query = use_signal(String::new);
    let mut active = use_signal(|| 0_usize);
    let mut error = use_signal(|| None::<String>);

    let (tags, load_failure) = vocabulary_of(&i18n, &vocabulary.read_unchecked());
    let loading = vocabulary.read_unchecked().is_none();

    let carried_now = carried();
    let typed = query().trim().to_string();
    let (options, create) = picker_options(&tags, &carried_now, &typed);
    let count = options.len() + usize::from(create);
    let list_id = format!("tag-picker-{record_id}");
    let option_id = |index: usize| option_dom_id(record_id, index);
    let active_index = active().min(count.saturating_sub(1));
    let active_id = (count > 0).then(|| option_id(active_index));

    // Checks or unchecks a tag: the line follows at once, the writes of one
    // tag go one after the other, and a refused one takes the line back and
    // says why.
    let writer = RecordTagWriter {
        api: api.clone(),
        i18n,
        tree_id,
        kind,
        record_id,
        carried,
        error,
        toasts: try_use_context::<crate::components::toast::Toasts>(),
    };
    let toggle_writer = writer.clone();
    let toggle = use_callback(move |tag: TagRef| toggle_writer.toggle(tag));

    // Creates the typed label and checks it on the record, as a click on
    // its line would.
    let create_tag = use_callback(move |label: String| {
        let api = api.clone();
        let writer = writer.clone();
        spawn(async move {
            let summary = match api.create_tag(tree_id, &label, None).await {
                Ok(summary) => summary,
                Err(err) => {
                    error.set(Some(error_message(&i18n, &err)));
                    return;
                }
            };
            query.set(String::new());
            active.set(0);
            writer.toggle(TagRef {
                id: summary.id,
                label: summary.label,
                color: summary.color,
            });
        });
    });

    // Enter or Space on option `index`: the tag, or the create line.
    let create_index = options.len();
    let activate_options = options.clone();
    let activate_typed = typed.clone();
    let activate = use_callback(move |index: usize| {
        if let Some(tag) = activate_options.get(index) {
            toggle.call(TagRef {
                id: tag.id,
                label: tag.label.clone(),
                color: tag.color,
            });
        } else if create && index == create_index {
            create_tag.call(activate_typed.clone());
        }
    });

    let mut on_key = move |event: Event<KeyboardData>, in_list: bool| {
        let Some(step) = key_step(&event.key(), in_list, active(), count) else {
            return;
        };
        event.prevent_default();
        match step {
            Step::Move(index) => {
                active.set(index);
                scroll_option_into_view(&option_dom_id(record_id, index));
            }
            Step::Activate => activate.call(active_index),
            Step::Close => {
                page::restore_opener();
                props.on_close.call(());
            }
        }
    };

    let filter_label = i18n.t("tag.picker.filter");
    let list_label = i18n.t("tag.picker.title");
    let empty_text = picker_empty_text(&i18n, loading, load_failure);
    let create_text = i18n.t_args("tag.picker.create", &[("label", &typed)]);

    rsx! {
        ContextMenuSurface {
            x: props.x,
            y: props.y,
            menu_class: "tag-picker",
            on_close: props.on_close,
            div { class: "tag-picker-title", {i18n.t("tag.picker.title")} }
            TextInput {
                r#type: "text",
                class: "tag-picker-input",
                placeholder: "{filter_label}",
                aria_label: "{filter_label}",
                aria_controls: "{list_id}",
                aria_activedescendant: active_id.clone(),
                autocomplete: "off",
                spellcheck: false,
                value: "{query}",
                on_mounted: move |event: Event<MountedData>| {
                    // So Escape can give the focus back to what had it.
                    page::remember_opener();
                    spawn(async move {
                        let _ = event.set_focus(true).await;
                    });
                },
                on_input: move |text: String| {
                    query.set(text);
                    active.set(0);
                },
                on_keydown: move |event: Event<KeyboardData>| on_key(event, false),
            }
            if let Some(message) = error() {
                p { class: "tag-picker-error", role: "alert", "{message}" }
            }
            div {
                id: "{list_id}",
                class: "tag-picker-list",
                role: "listbox",
                tabindex: "0",
                aria_label: "{list_label}",
                aria_multiselectable: "true",
                aria_activedescendant: active_id,
                onkeydown: move |event: Event<KeyboardData>| on_key(event, true),
                TagPickerRows {
                    record_id,
                    options: options.clone(),
                    carried: carried_now.clone(),
                    active,
                    active_index,
                    create,
                    create_index,
                    create_text: create_text.clone(),
                    toggle,
                    activate,
                }
                if count == 0 {
                    div { class: "tag-picker-empty", "{empty_text}" }
                }
            }
        }
    }
}

/// The vocabulary the picker shows, and why it shows none when it failed.
fn vocabulary_of(
    i18n: &I18n,
    read: &Option<Result<Vec<TagView>, ApiError>>,
) -> (Vec<TagView>, Option<String>) {
    match read {
        Some(Ok(tags)) => (tags.clone(), None),
        Some(Err(err)) => (Vec::new(), Some(error_message(i18n, err))),
        None => (Vec::new(), None),
    }
}

/// What the empty list says: that the vocabulary is loading, why it failed,
/// or that there is no tag yet.
fn picker_empty_text(i18n: &I18n, loading: bool, failure: Option<String>) -> String {
    if loading {
        i18n.t("tag.picker.loading")
    } else if let Some(message) = failure {
        message
    } else {
        i18n.t("tag.picker.empty")
    }
}

/// The rows of the picker's list: one checkable line per tag, then the line
/// creating the typed label when no tag folds to it.
#[component]
fn TagPickerRows(
    record_id: Uuid,
    options: Vec<TagView>,
    carried: Vec<TagRef>,
    mut active: Signal<usize>,
    active_index: usize,
    create: bool,
    create_index: usize,
    create_text: String,
    toggle: Callback<TagRef>,
    activate: Callback<usize>,
) -> Element {
    let option_id = |index: usize| option_dom_id(record_id, index);
    rsx! {
        for (index, tag) in options.iter().enumerate() {
            {
                let checked = carried.iter().any(|carried| carried.id == tag.id);
                let row = TagRef { id: tag.id, label: tag.label.clone(), color: tag.color };
                rsx! {
                    div {
                        key: "{tag.id}",
                        id: "{option_id(index)}",
                        class: if index == active_index { "tag-picker-option is-active" } else { "tag-picker-option" },
                        role: "option",
                        aria_checked: if checked { "true" } else { "false" },
                        onclick: move |_| {
                            active.set(index);
                            toggle.call(row.clone());
                        },
                        span { class: "tag-picker-check", aria_hidden: "true",
                            if checked { "\u{2713}" }
                        }
                        span { class: "tag-dot", style: dot_style(tag.color), aria_hidden: "true" }
                        span { class: "tag-picker-label", "{tag.label}" }
                    }
                }
            }
        }
        if create {
            div {
                id: "{option_id(create_index)}",
                class: if active_index == create_index { "tag-picker-option is-active is-create" } else { "tag-picker-option is-create" },
                role: "option",
                aria_checked: "false",
                onclick: move |_| {
                    active.set(create_index);
                    activate.call(create_index);
                },
                span { class: "tag-picker-check", aria_hidden: "true", "+" }
                span { class: "tag-picker-label", "{create_text}" }
            }
        }
    }
}

/// A bulk change over more persons than this asks for confirmation first
/// (docs/ui-common.md §4.18).
const CONFIRM_ABOVE: i64 = 100;

/// The deepest generation a branch reaches (docs/ui-common.md §4.18).
const MAX_DEPTH: u8 = 30;

/// How many of a target's persons carry each tag.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct BulkCounts {
    total: i64,
    per_tag: HashMap<Uuid, i64>,
}

impl BulkCounts {
    /// How many of the persons carry `tag`.
    fn carried(&self, tag: Uuid) -> i64 {
        self.per_tag.get(&tag).copied().unwrap_or(0)
    }
}

/// Reads the counts of the target. The server counts each person of the
/// target once, whatever the target spans.
async fn read_counts(
    api: &ApiClient,
    tree_id: Uuid,
    target: &TagTarget,
) -> Result<BulkCounts, ApiError> {
    let part = api.tag_target(tree_id, target).await?;
    Ok(BulkCounts {
        total: part.total,
        per_tag: part
            .tags
            .into_iter()
            .map(|tag| (tag.tag_id, tag.count))
            .collect(),
    })
}

/// The counts a read gave, or the message that says why there are none.
fn counts_of(
    i18n: &I18n,
    read: &Option<Result<BulkCounts, ApiError>>,
) -> (Option<BulkCounts>, Option<String>) {
    match read {
        Some(Ok(counts)) => (Some(counts.clone()), None),
        Some(Err(err)) => (None, Some(error_message(i18n, err))),
        None => (None, None),
    }
}

/// The change waiting for confirmation, its action, and the number of persons
/// it writes.
type PendingChange = Option<(TagRef, BulkTagAction, i64)>;

/// The number of persons an action writes: those without the tag for Add,
/// those carrying it for Remove.
fn changed_persons(action: BulkTagAction, total: i64, carried: i64) -> i64 {
    match action {
        BulkTagAction::Add => (total - carried).max(0),
        BulkTagAction::Remove => carried.max(0),
    }
}

/// Whether a change writing `changed` persons asks for confirmation first.
fn needs_confirmation(changed: i64) -> bool {
    changed > CONFIRM_ABOVE
}

/// Starts a change: at once, or once confirmed when it writes many persons.
fn ask(
    changed: i64,
    mut pending: Signal<PendingChange>,
    apply: Callback<(TagRef, BulkTagAction)>,
    tag: TagRef,
    action: BulkTagAction,
) {
    if needs_confirmation(changed) {
        pending.set(Some((tag, action, changed)));
    } else {
        apply.call((tag, action));
    }
}

/// Props of [`BulkTagPicker`].
#[derive(Props, Clone, PartialEq)]
pub struct BulkTagPickerProps {
    pub tree_id: Uuid,
    /// The persons the picker acts on. Fixed when the picker opens.
    pub target: TagTarget,
    /// Called when the picker closes. The views showing the tags read them
    /// again by themselves after each change (docs/architecture.md §5.1).
    pub on_close: EventHandler<()>,
}

/// The picker in bulk mode (docs/ui-common.md §4.18). For each tag of the tree it
/// shows how many of the target's persons carry it, and two actions: Add to
/// all, Remove from all. A change over more than a hundred persons asks
/// first. Each change is one request, so it is written at once.
#[component]
pub fn BulkTagPicker(props: BulkTagPickerProps) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let tree_id = props.tree_id;
    let target = use_hook(|| props.target.clone());

    // Read again after each write to the tree, so the counts follow a change.
    let writes = use_write_generations();
    let vocabulary = {
        let api = api.clone();
        use_ui_resource("tag_vocabulary", move || {
            let api = api.clone();
            async move { api.list_tags(tree_id).await }
        })
    };
    let counts = {
        let api = api.clone();
        let target = target.clone();
        use_ui_resource("tag_bulk_counts", move || {
            let api = api.clone();
            let target = target.clone();
            let _written = writes.tree(tree_id);
            async move { read_counts(&api, tree_id, &target).await }
        })
    };

    let mut query = use_signal(String::new);
    let mut error = use_signal(|| None::<String>);
    let mut pending = use_signal(|| None::<(TagRef, BulkTagAction, i64)>);
    let mut busy = use_signal(|| false);

    let (tags, load_failure) = vocabulary_of(&i18n, &vocabulary.read_unchecked());
    let (counts_now, count_failure) = counts_of(&i18n, &counts.read_unchecked());
    let loading = vocabulary.read_unchecked().is_none() || counts.read_unchecked().is_none();
    let total = counts_now.as_ref().map_or(0, |counts| counts.total);

    // The tags the target carries sort first, as the single picker does.
    let carried: Vec<TagRef> = tags
        .iter()
        .filter(|tag| {
            counts_now
                .as_ref()
                .is_some_and(|counts| counts.carried(tag.id) > 0)
        })
        .map(as_tag_ref)
        .collect();
    let typed = query().trim().to_string();
    let (options, _) = picker_options(&tags, &carried, &typed);

    // Writes the change in one request, then reads the counts again.
    let api_for_apply = api.clone();
    let apply_target = target.clone();
    let apply = use_callback(move |(tag, action): (TagRef, BulkTagAction)| {
        let api = api_for_apply.clone();
        let target = apply_target.clone();
        pending.set(None);
        busy.set(true);
        spawn(async move {
            let result = api.bulk_tag(tree_id, tag.id, action, &target).await;
            busy.set(false);
            match result {
                Ok(_) => error.set(None),
                Err(err) => error.set(Some(error_message(&i18n, &err))),
            }
        });
    });

    let title = i18n.t("tag.bulk.title");
    // The list says why it is empty; a failed count is shown on its own
    // line, and no row is drawn over counts that are unknown.
    let empty_text = if loading {
        i18n.t("tag.picker.loading")
    } else if let Some(message) = load_failure {
        message
    } else {
        i18n.t("tag.bulk.empty")
    };
    let total_text = i18n.t_plural("tag.bulk.total", total.max(0) as usize);
    let filter_label = i18n.t("tag.picker.filter");

    rsx! {
        Modal {
            class: "modal-card tag-bulk-card".to_string(),
            label: title.clone(),
            on_close: props.on_close,
            busy: busy(),
            h3 { "{title}" }
            p { class: "tag-bulk-total", "{total_text}" }
            TextInput {
                r#type: "text",
                class: "tag-picker-input",
                placeholder: "{filter_label}",
                aria_label: "{filter_label}",
                autocomplete: "off",
                spellcheck: false,
                value: "{query}",
                on_input: move |text: String| query.set(text),
            }
            if let Some(message) = error() {
                p { class: "tag-picker-error", role: "alert", "{message}" }
            }
            if let Some(message) = count_failure.clone() {
                p { class: "tag-picker-error", role: "alert", "{message}" }
            }
            if let Some((tag, action, changed)) = pending() {
                {
                    let confirmed = tag.clone();
                    let confirm_text = i18n.t_plural("tag.bulk.confirm_message", changed.max(0) as usize);
                    rsx! {
                        div { class: "tag-bulk-confirm", role: "group",
                            p { "{confirm_text}" }
                            div { class: "tag-bulk-confirm-actions",
                                button {
                                    class: "btn btn-outline btn-sm",
                                    r#type: "button",
                                    onclick: move |_| pending.set(None),
                                    {i18n.t("common.cancel")}
                                }
                                button {
                                    class: "btn btn-primary btn-sm",
                                    r#type: "button",
                                    onclick: move |_| apply.call((confirmed.clone(), action)),
                                    {i18n.t("tag.bulk.confirm")}
                                }
                            }
                        }
                    }
                }
            }
            div {
                class: "tag-bulk-list",
                if let Some(counts) = counts_now.clone() {
                    BulkTagRows {
                        options: options.clone(),
                        counts,
                        busy: busy(),
                        pending,
                        apply,
                    }
                    if options.is_empty() {
                        div { class: "tag-picker-empty", "{empty_text}" }
                    }
                } else if count_failure.is_none() {
                    div { class: "tag-picker-empty", "{empty_text}" }
                }
            }
        }
    }
}

/// The tag as the picker's rows carry it.
fn as_tag_ref(tag: &TagView) -> TagRef {
    TagRef {
        id: tag.id,
        label: tag.label.clone(),
        color: tag.color,
    }
}

/// The rows of the bulk picker: one line per tag with its count and the two
/// actions. Each action is a button, so Tab and Enter reach it.
#[component]
fn BulkTagRows(
    options: Vec<TagView>,
    counts: BulkCounts,
    busy: bool,
    pending: Signal<PendingChange>,
    apply: Callback<(TagRef, BulkTagAction)>,
) -> Element {
    let i18n = use_i18n();
    let total = counts.total;
    rsx! {
        for tag in options.iter() {
            {
                let row = as_tag_ref(tag);
                let carried = counts.carried(tag.id);
                let add_row = row.clone();
                let remove_row = row.clone();
                let add_disabled = busy || carried >= total;
                let remove_disabled = busy || carried == 0;
                let add_changed = changed_persons(BulkTagAction::Add, total, carried);
                let remove_changed = changed_persons(BulkTagAction::Remove, total, carried);
                let carried_text = i18n.t_args(
                    "tag.bulk.carried",
                    &[("count", &carried.to_string()), ("total", &total.to_string())],
                );
                let add_label = i18n.t_args("tag.bulk.add_label", &[("label", &tag.label)]);
                let remove_label = i18n.t_args("tag.bulk.remove_label", &[("label", &tag.label)]);
                rsx! {
                    div {
                        key: "{tag.id}",
                        class: "tag-bulk-row",
                        role: "group",
                        aria_label: "{tag.label}",
                        span { class: "tag-dot", style: dot_style(tag.color), aria_hidden: "true" }
                        span { class: "tag-picker-label", "{tag.label}" }
                        span { class: "tag-bulk-count", "{carried_text}" }
                        button {
                            class: "btn btn-outline btn-sm",
                            r#type: "button",
                            disabled: add_disabled,
                            aria_label: "{add_label}",
                            onclick: move |_| ask(add_changed, pending, apply, add_row.clone(), BulkTagAction::Add),
                            {i18n.t("tag.bulk.add")}
                        }
                        button {
                            class: "btn btn-outline btn-sm",
                            r#type: "button",
                            disabled: remove_disabled,
                            aria_label: "{remove_label}",
                            onclick: move |_| ask(remove_changed, pending, apply, remove_row.clone(), BulkTagAction::Remove),
                            {i18n.t("tag.bulk.remove")}
                        }
                    }
                }
            }
        }
    }
}

/// Which persons of a branch are named (docs/ui-common.md §4.18).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BranchScope {
    Ancestors,
    Descendants,
    Both,
}

/// The target a branch names. "Both" is one target on the server, which
/// counts a person on both sides once.
fn branch_target(
    person: Uuid,
    scope: BranchScope,
    depth: Option<u8>,
    include_self: bool,
    include_spouses: bool,
) -> TagTarget {
    let root = Id::from(person);
    match scope {
        BranchScope::Ancestors => TagTarget::ancestors(root, depth, include_self),
        BranchScope::Descendants => {
            TagTarget::descendants(root, depth, include_self, include_spouses)
        }
        BranchScope::Both => {
            TagTarget::ancestors_and_descendants(root, depth, include_self, include_spouses)
        }
    }
}

/// The generations field: empty means all of them, up to 30; otherwise a
/// number from 1 to 30. `None` when the text is neither.
fn parse_depth(text: &str) -> Option<Option<u8>> {
    let text = text.trim();
    if text.is_empty() {
        return Some(None);
    }
    match text.parse::<u8>() {
        Ok(depth) if (1..=MAX_DEPTH).contains(&depth) => Some(Some(depth)),
        _ => None,
    }
}

/// The dialog that tags a branch from a person's menu (docs/ui-common.md §4.18):
/// the scope, the depth and the two inclusions, then the bulk picker on the
/// persons they name.
#[component]
pub fn TagBranchDialog(tree_id: Uuid, person_id: Uuid, on_close: EventHandler<()>) -> Element {
    let i18n = use_i18n();
    let mut scope = use_signal(|| BranchScope::Ancestors);
    let mut depth = use_signal(String::new);
    let mut include_self = use_signal(|| true);
    let mut include_spouses = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let mut chosen = use_signal(|| None::<TagTarget>);

    if let Some(target) = chosen() {
        return rsx! {
            BulkTagPicker { tree_id, target, on_close }
        };
    }

    let title = i18n.t("tag.branch.title");
    let spouses_enabled = scope() != BranchScope::Ancestors;
    let submit = move |event: Event<FormData>| {
        event.prevent_default();
        match parse_depth(&depth()) {
            Some(depth) => {
                error.set(None);
                chosen.set(Some(branch_target(
                    person_id,
                    scope(),
                    depth,
                    include_self(),
                    include_spouses(),
                )));
            }
            None => error.set(Some(i18n.t("tag.branch.depth_invalid"))),
        }
    };

    rsx! {
        Modal {
            class: "modal-card".to_string(),
            label: title.clone(),
            on_close,
            h3 { "{title}" }
            form { class: "tag-branch-form", onsubmit: submit,
                fieldset { class: "tag-branch-scope",
                    legend { {i18n.t("tag.branch.scope")} }
                    label {
                        input {
                            r#type: "radio",
                            name: "tag-branch-scope",
                            checked: scope() == BranchScope::Ancestors,
                            onchange: move |_| scope.set(BranchScope::Ancestors),
                        }
                        span { {i18n.t("tag.branch.ancestors")} }
                    }
                    label {
                        input {
                            r#type: "radio",
                            name: "tag-branch-scope",
                            checked: scope() == BranchScope::Descendants,
                            onchange: move |_| scope.set(BranchScope::Descendants),
                        }
                        span { {i18n.t("tag.branch.descendants")} }
                    }
                    label {
                        input {
                            r#type: "radio",
                            name: "tag-branch-scope",
                            checked: scope() == BranchScope::Both,
                            onchange: move |_| scope.set(BranchScope::Both),
                        }
                        span { {i18n.t("tag.branch.both")} }
                    }
                }
                label { class: "tag-branch-field",
                    span { {i18n.t("tag.branch.depth")} }
                    TextInput {
                        r#type: "number",
                        inputmode: "numeric",
                        min: "1",
                        max: "30",
                        placeholder: i18n.t("tag.branch.depth_all"),
                        value: "{depth}",
                        on_input: move |text: String| depth.set(text),
                    }
                    span { class: "tag-branch-hint", {i18n.t("tag.branch.depth_hint")} }
                }
                label {
                    input {
                        r#type: "checkbox",
                        checked: include_self(),
                        onchange: move |event: Event<FormData>| include_self.set(event.checked()),
                    }
                    span { {i18n.t("tag.branch.include_self")} }
                }
                label {
                    input {
                        r#type: "checkbox",
                        disabled: !spouses_enabled,
                        checked: include_spouses(),
                        onchange: move |event: Event<FormData>| include_spouses.set(event.checked()),
                    }
                    span { {i18n.t("tag.branch.include_spouses")} }
                }
                if let Some(message) = error() {
                    p { class: "tag-picker-error", role: "alert", "{message}" }
                }
                div { class: "tag-branch-actions",
                    button {
                        class: "btn btn-outline",
                        r#type: "button",
                        onclick: move |_| on_close.call(()),
                        {i18n.t("common.cancel")}
                    }
                    button { class: "btn btn-primary", r#type: "submit", {i18n.t("tag.branch.next")} }
                }
            }
        }
    }
}

/// The icon button that opens the picker on a record, drawn among the
/// record's header actions. The picker opens beside the button.
#[component]
pub fn TagsButton(tree_id: Uuid, kind: RecordKind, record_id: Uuid, tags: Vec<TagRef>) -> Element {
    let i18n = use_i18n();
    let mut picker_at = use_signal(|| None::<(f64, f64)>);
    // Only to whom may tag the record (docs/authorization.md §11).
    if !use_tree_permissions().tags_records() {
        return rsx! {};
    }
    rsx! {
        button {
            class: "btn btn-outline pd-header-action-btn",
            r#type: "button",
            title: i18n.t("tag.picker.open"),
            aria_label: i18n.t("tag.picker.open"),
            onclick: move |event: Event<MouseData>| {
                let at = event.client_coordinates();
                picker_at.set(Some((at.x, at.y)));
            },
            svg {
                class: "pd-header-action-icon",
                width: "16", height: "16", fill: "none", "viewBox": "0 0 24 24",
                stroke: "currentColor", "strokeWidth": "2",
                path { d: "M20.6 13.4 13.4 20.6a2 2 0 0 1-2.8 0L3 13V3h10l7.6 7.6a2 2 0 0 1 0 2.8z" }
                circle { cx: "7.5", cy: "7.5", r: "1.5" }
            }
        }
        if let Some((x, y)) = picker_at() {
            TagPicker {
                tree_id,
                kind,
                record_id,
                tags: tags.clone(),
                x,
                y,
                on_close: move |_| picker_at.set(None),
            }
        }
    }
}

/// The route that opens the Dictionary's Tags tab on a tag: what a badge
/// follows (docs/ui-common.md §4.18).
fn tag_route(tree_id: &str, tag: &TagRef) -> Route {
    crate::router::dictionary_route(tree_id.to_string(), &["tags", &tag.id.to_string()])
}

/// The tags of a record as badges: a colour dot and the label, truncated, each
/// a link to the tag in the Dictionary (docs/ui-common.md §4.18). A list row
/// shows [`ROW_BADGE_BUDGET`] of them and a `+n` whose tooltip names the rest.
/// A profile header (`header`) shows its first [`HEADER_BADGE_BUDGET`] badges,
/// wrapping onto a second line when the header is narrow, and a toggle below
/// the row that expands the rest, whatever the width.
/// Nothing is drawn for a record without tags.
#[component]
pub fn TagBadges(tree_id: String, tags: Vec<TagRef>, #[props(default)] header: bool) -> Element {
    let i18n = use_i18n();
    let mut expanded = use_signal(|| false);
    // A viewer who knows no tags — a Visitor — sees none.
    let reads_tags = use_tree_permissions().can(Permission::ReadTags);
    if tags.is_empty() || !reads_tags {
        return rsx! {};
    }
    let budget = if header {
        HEADER_BADGE_BUDGET
    } else {
        ROW_BADGE_BUDGET
    };
    let is_open = header && expanded();
    let shown = if is_open {
        tags.len()
    } else {
        budget.min(tags.len())
    };
    let rest = tags.len() - shown;
    let row_class = if header {
        "tag-badges is-wrap"
    } else {
        "tag-badges"
    };
    let row = rsx! {
        // The badges may sit in a clickable or long-press row: a click or a
        // press on them opens the tag (or nothing, for the +n) and must not
        // also toggle or open that row. One handler on the group covers all.
        div {
            class: "{row_class}",
            onclick: move |e: Event<MouseData>| e.stop_propagation(),
            onpointerdown: stop_row_press,
            for tag in tags.iter().take(shown) {
                Link {
                    key: "{tag.id}",
                    to: tag_route(&tree_id, tag),
                    class: "tag-badge",
                    title: "{tag.label}",
                    aria_label: i18n.t_args("tag.open", &[("label", &tag.label)]),
                    span { class: "tag-dot", style: dot_style(tag.color), aria_hidden: "true" }
                    span { class: "tag-badge-label", "{tag.label}" }
                }
            }
            if !header && rest > 0 {
                {more_badge(&tags[shown..], rest, &i18n)}
            }
        }
    };
    if !header {
        return row;
    }
    // The toggle sits outside the badge row, so the row never clips it.
    let (label, aria_expanded) = if is_open {
        (i18n.t("tag.less"), "true")
    } else {
        (
            i18n.t_args("tag.more", &[("count", &rest.to_string())]),
            "false",
        )
    };
    rsx! {
        div { class: "tag-badges-header",
            {row}
            if rest > 0 || is_open {
                button {
                    class: "tag-badges-toggle",
                    r#type: "button",
                    aria_expanded,
                    onclick: move |_| expanded.set(!is_open),
                    "{label}"
                }
            }
        }
    }
}

/// The `+n` of a list row: a non-link badge whose tooltip and accessible
/// name list the labels it hides.
fn more_badge(hidden: &[TagRef], rest: usize, i18n: &I18n) -> Element {
    let labels = hidden
        .iter()
        .map(|tag| tag.label.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let overflow = i18n.t_args(
        "tag.overflow",
        &[("count", &rest.to_string()), ("labels", &labels)],
    );
    rsx! {
        span {
            class: "tag-badge-more",
            role: "img",
            title: "{overflow}",
            aria_label: "{overflow}",
            "+{rest}"
        }
    }
}

/// A select of the tree's tags: a first option `placeholder` with no value,
/// then one option per tag, its label in the tag's colour. Choosing the
/// placeholder reports `None`. Shared by the Statistics and Tools pages and
/// the export scope (docs/tags.md §2). While the vocabulary is being read the
/// placeholder says so; a failed read is named beside the select, and the
/// first focus of the select (`on_open`) is what asks for the vocabulary.
#[component]
pub fn TagSelect(
    id: String,
    tags: Vec<TagView>,
    selected: Option<Uuid>,
    placeholder: String,
    on_change: EventHandler<Option<Uuid>>,
    /// Added to the select's own class, for the page it sits on.
    #[props(default)]
    class: String,
    /// Whether the vocabulary is being read.
    #[props(default)]
    loading: bool,
    /// The message of a failed read of the vocabulary.
    #[props(default)]
    failure: Option<String>,
    /// Called when the select takes the focus, which opens it.
    #[props(default)]
    on_open: EventHandler<()>,
) -> Element {
    let i18n = use_i18n();
    let first = if loading {
        i18n.t("tag.picker.loading")
    } else {
        placeholder
    };
    rsx! {
        select {
            id: "{id}",
            class: "tag-select {class}",
            onfocus: move |_| on_open.call(()),
            onchange: move |e: Event<FormData>| on_change.call(e.value().parse::<Uuid>().ok()),
            option { value: "", selected: selected.is_none(), "{first}" }
            for tag in tags.iter() {
                option {
                    key: "{tag.id}",
                    value: "{tag.id}",
                    selected: selected == Some(tag.id),
                    style: "color: {tag_colour(tag.color)};",
                    "\u{25CF} {tag.label}"
                }
            }
        }
        if let Some(message) = failure {
            span { class: "error-msg", role: "alert", "{message}" }
        }
    }
}

/// What a page knows of the tree's tag vocabulary, read only when the reader
/// opens a list that needs it (docs/tags.md §2).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Vocabulary {
    /// Not read: no list that needs it has been opened.
    Unread,
    /// Being read.
    Loading,
    /// Read: the tree's tags, by label.
    Ready(Vec<TagView>),
    /// The read failed, with the message to show.
    Failed(String),
}

/// The answer of a read of the vocabulary: the ask it answers, and the state.
pub(crate) type Answer = (u32, Vocabulary);

/// Reads the tree's vocabulary once a list that needs it has been asked for.
/// `requests` counts the asks: zero until a list opens, then one per read.
/// The read is kept for the page, so a list opened again reads nothing, and a
/// failed read is read again by the next opening (see [`ask_vocabulary`]).
/// Read it with [`lazy_vocabulary_of`].
pub(crate) fn use_lazy_vocabulary(
    tree_id: Option<Uuid>,
    requests: Signal<u32>,
) -> Resource<Answer> {
    let api = use_context::<ApiClient>();
    let i18n = use_i18n();
    use_ui_resource("tag_vocabulary_lazy", move || {
        let api = api.clone();
        let requested = requests();
        async move {
            if requested == 0 {
                return (0, Vocabulary::Unread);
            }
            let state = match tree_id {
                Some(tid) => match api.list_tags(tid).await {
                    Ok(tags) => Vocabulary::Ready(tags),
                    Err(err) => Vocabulary::Failed(error_message(&i18n, &err)),
                },
                None => Vocabulary::Ready(Vec::new()),
            };
            (requested, state)
        }
    })
}

/// The vocabulary a lazily read list shows now. It is `Loading` from the ask
/// until the read of that ask has an answer, so a retry never shows the
/// failure it replaces.
pub(crate) fn lazy_vocabulary_of(requests: u32, read: &Resource<Answer>) -> Vocabulary {
    if requests == 0 {
        return Vocabulary::Unread;
    }
    match read.read().clone() {
        Some((answered, state)) if answered == requests => state,
        _ => Vocabulary::Loading,
    }
}

/// Asks for the vocabulary when a list that needs it opens. A list is asked
/// for once; a read that failed is asked for again, so the next opening
/// retries. A read in progress or done is kept.
pub(crate) fn ask_vocabulary(mut requests: Signal<u32>, read: &Resource<Answer>) {
    if matches!(
        lazy_vocabulary_of(requests(), read),
        Vocabulary::Unread | Vocabulary::Failed(_)
    ) {
        requests.with_mut(|count| *count += 1);
    }
}

/// The tag a page limits its figures to (docs/tags.md §2.1, §2.2): kept with
/// the page's history entry, and forgotten once the tree no longer carries
/// it. `None` is every person.
#[derive(Clone, Copy)]
pub(crate) struct TagFilter {
    chosen: Signal<Option<Uuid>>,
    requests: Signal<u32>,
    tags: Resource<Answer>,
}

impl TagFilter {
    /// The tag chosen, if any.
    pub(crate) fn chosen(&self) -> Option<Uuid> {
        (self.chosen)()
    }

    /// Chooses a tag, or every person with `None`; the history entry keeps it.
    pub(crate) fn choose(&mut self, value: Option<Uuid>) {
        self.chosen.set(value);
    }

    /// Reads the tree's vocabulary when the reader opens its select: the first
    /// time, and again after a failed read. Opening it again reads nothing.
    pub(crate) fn open(&mut self) {
        ask_vocabulary(self.requests, &self.tags);
    }

    /// The vocabulary as the page sees it now.
    pub(crate) fn vocabulary(&self) -> Vocabulary {
        lazy_vocabulary_of((self.requests)(), &self.tags)
    }

    /// The tags carried by at least one person, by label as the tree lists them.
    pub(crate) fn carried(&self) -> Vec<TagView> {
        match self.vocabulary() {
            Vocabulary::Ready(tags) => carried_tags(&tags),
            _ => Vec::new(),
        }
    }

    /// The message of a failed read, if the last read failed.
    pub(crate) fn failure(&self) -> Option<String> {
        match self.vocabulary() {
            Vocabulary::Failed(message) => Some(message),
            _ => None,
        }
    }
}

/// The tags of a vocabulary that at least one person carries, in the order
/// given. Every person-tag select offers only these (docs/tags.md §2).
pub(crate) fn carried_tags(tags: &[TagView]) -> Vec<TagView> {
    tags.iter()
        .filter(|tag| tag.counts.persons > 0)
        .cloned()
        .collect()
}

/// The tag filter of a tree page. Going back to the page's history entry
/// takes up the tag the reader left; a page opened anew starts on every person.
pub(crate) fn use_tag_filter(tree_id: Option<Uuid>) -> TagFilter {
    let restored = use_restored_view::<Option<Uuid>>().flatten();
    let mut chosen = use_signal(move || restored);
    use_saved_view(move || *chosen.read());
    // A restored tag needs the vocabulary at once for its label; otherwise it
    // is read when the reader opens the select.
    let requests = use_signal(move || u32::from(restored.is_some()));
    let tags = use_lazy_vocabulary(tree_id, requests);
    // A tag the tree no longer carries would empty every figure: it is
    // forgotten once the tags are known. A failed read forgets nothing: the
    // reader keeps the tag, and the select says why the list is missing.
    use_effect(move || {
        let known = match lazy_vocabulary_of(requests(), &tags) {
            Vocabulary::Ready(list) => Some(list),
            _ => None,
        };
        if let (Some(id), Some(list)) = (chosen(), known)
            && !list
                .iter()
                .any(|tag| tag.id == id && tag.counts.persons > 0)
        {
            chosen.set(None);
        }
    });
    TagFilter {
        chosen,
        requests,
        tags,
    }
}

/// Gives the focus to the row with this DOM id, when a menu or picker that
/// the row opened closes without a choice that moves the focus elsewhere.
fn focus_row(row_id: &str) {
    page::focus_id(row_id);
}

/// The record a menu is open for: its kind and id, the tags it carries now,
/// and the DOM id of the row that holds the focus while the menu is open.
#[derive(Clone, PartialEq)]
pub struct MenuTarget {
    pub kind: RecordKind,
    pub record_id: Uuid,
    pub tags: Vec<TagRef>,
    pub row_id: String,
}

/// The menu state of one list of records (docs/ui-common.md §4.18). The rows
/// of a list are not components, so the page holds one [`RecordMenu`] (see
/// [`use_record_menu`]), wires each row to it, and renders one
/// [`RecordTagMenu`] for the list.
#[derive(Clone, Copy, PartialEq)]
pub struct RecordMenu {
    /// Where the menu opens, in client coordinates; `None` while closed.
    at: Signal<Option<(f64, f64)>>,
    target: Signal<Option<MenuTarget>>,
    /// The ⋮ trigger that opened the menu, which takes the focus back when the
    /// menu closes; `None` when a pointer or the keyboard opened it.
    trigger: Signal<Option<Rc<MountedData>>>,
    /// Counts the touches that began and ended, so a long press that was
    /// lifted before its time out does not open the menu.
    press: Signal<u32>,
    /// Whether the viewer may change the records: else the menu, all of
    /// whose entries write, is not offered (docs/authorization.md §11).
    offered: bool,
}

/// The menu state of a list, created by the page component.
pub fn use_record_menu() -> RecordMenu {
    RecordMenu {
        at: use_signal(|| None),
        target: use_signal(|| None),
        trigger: use_signal(|| None),
        press: use_signal(|| 0),
        offered: use_tree_permissions().tags_records(),
    }
}

impl RecordMenu {
    /// Whether the rows offer the menu: their ⋮ trigger is drawn only then.
    pub fn offered(self) -> bool {
        self.offered
    }

    /// Whether the menu is open for the row with this DOM id. The page calls
    /// it while rendering the row, so the row's ⋮ trigger reads as expanded.
    pub fn is_open_for(self, row_id: &str) -> bool {
        self.at.read().is_some()
            && self
                .target
                .read()
                .as_ref()
                .is_some_and(|target| target.row_id == row_id)
    }

    fn open(mut self, target: MenuTarget, point: (f64, f64)) {
        self.target.set(Some(target));
        self.at.set(Some(point));
        self.trigger.set(None);
    }

    /// Opens the menu of `target` beside the ⋮ trigger that was activated. The
    /// focus returns to the trigger when the menu closes.
    pub fn open_from_trigger(mut self, trigger: Rc<MountedData>, target: MenuTarget) {
        if !self.offered {
            return;
        }
        spawn(async move {
            if let Some(point) = trigger_point(&trigger).await {
                self.open(target, point);
                self.trigger.set(Some(trigger));
            }
        });
    }

    /// Opens the menu of `target` where a right click landed.
    pub fn open_at_pointer(self, event: &Event<MouseData>, target: MenuTarget) {
        if !self.offered {
            return;
        }
        event.prevent_default();
        event.stop_propagation();
        let point = event.client_coordinates();
        self.open(target, (point.x, point.y));
    }

    /// Opens the menu of `target` beside its row for the context-menu key and
    /// Shift+F10, when the row or one of its controls holds the focus.
    pub fn open_from_keyboard(self, event: &Event<KeyboardData>, target: MenuTarget) {
        let opens = match event.key() {
            Key::ContextMenu => true,
            Key::F10 => event.modifiers().shift(),
            _ => false,
        };
        if !opens || !self.offered {
            return;
        }
        event.prevent_default();
        event.stop_propagation();
        spawn(async move {
            // Beside the row, and only while the focus is in it, so a key
            // pressed outside the row does not open its menu.
            if let Some(point) = page::row_anchor(&target.row_id).await {
                self.open(target, point);
            }
        });
    }

    /// Starts a long press when a touch begins on a row: the menu opens where
    /// the touch landed once the long-press delay passes, unless the touch ends first.
    pub fn press_start(mut self, event: &Event<PointerData>, target: MenuTarget) {
        if event.pointer_type() != "touch" || !self.offered {
            return;
        }
        event.stop_propagation();
        let point = event.client_coordinates();
        let started = *self.press.peek() + 1;
        self.press.set(started);
        spawn(async move {
            crate::utils::sleep_ms(LONG_PRESS_MS).await;
            if *self.press.peek() == started {
                self.open(target, (point.x, point.y));
            }
        });
    }

    /// Ends a touch: a long press not yet due no longer opens the menu.
    pub fn press_end(mut self) {
        self.press += 1;
    }
}

/// The ⋮ trigger of a row whose menu is `menu`'s, opening it on `target`;
/// nothing when the menu is not offered to the viewer.
#[component]
pub fn RecordMenuButton(name: String, menu: RecordMenu, target: MenuTarget) -> Element {
    if !menu.offered() {
        return rsx! {};
    }
    rsx! {
        MenuButton {
            name,
            expanded: menu.is_open_for(&target.row_id),
            on_request: move |trigger: Rc<MountedData>| menu.open_from_trigger(trigger, target.clone()),
        }
    }
}

/// Whether a key press is Enter or Space, the keys that activate a row.
pub(crate) fn is_enter_or_space(event: &Event<KeyboardData>) -> bool {
    match event.key() {
        Key::Enter => true,
        Key::Character(typed) => typed == " ",
        _ => false,
    }
}

/// Enter and Space on a button or tag link inside a row act on that control
/// alone: the row's own activation does not also fire.
pub(crate) fn stop_row_activation(event: Event<KeyboardData>) {
    if is_enter_or_space(&event) {
        event.stop_propagation();
    }
}

/// A touch on a button inside a row does not also start the row's long press,
/// which would open its record menu.
pub(crate) fn stop_row_press(event: Event<PointerData>) {
    event.stop_propagation();
}

/// The menu of the record a [`RecordMenu`] is open for: Edit, when the page
/// edits its records (`on_edit`), then Tags…, which closes it and opens the
/// shared [`TagPicker`] beside it. Rendered once per list, beside the rows it
/// serves.
#[component]
pub fn RecordTagMenu(
    tree_id: Uuid,
    menu: RecordMenu,
    /// Opens the editor of the record the menu is open for, for the kinds in
    /// `edits`: a kind the page does not edit gets no Edit entry.
    #[props(default)]
    on_edit: Option<EventHandler<MenuTarget>>,
    #[props(default)] edits: Vec<RecordKind>,
) -> Element {
    let i18n = use_i18n();
    let mut at = menu.at;
    let mut target = menu.target;
    let mut trigger = menu.trigger;
    let mut picker_at = use_signal(|| None::<(f64, f64)>);
    let open = at();
    let picked = picker_at();
    let current = target();
    // A place, a source or a repository is the whole tree's: a scoped
    // Editor tags it, but does not edit it (docs/authorization.md §3.3).
    let permissions = use_tree_permissions();
    let edit_target = current.clone().filter(|target| {
        edits.contains(&target.kind)
            && match target.kind {
                RecordKind::Place | RecordKind::Source | RecordKind::Repository => {
                    permissions.can_edit_shared()
                }
                _ => permissions.can(Permission::Edit),
            }
    });
    let has_edit = on_edit.is_some() && edit_target.is_some();
    let menu_row_id = current
        .as_ref()
        .map(|t| t.row_id.clone())
        .unwrap_or_default();

    rsx! {
        if let (Some((x, y)), Some(_)) = (open, current.as_ref()) {
            ContextMenuSurface {
                x,
                y,
                menu_class: "record-tag-menu",
                on_close: move |()| {
                    // Dismissed without a choice: the ⋮ trigger that opened the
                    // menu, or else the row, takes the focus back. Tags… hands
                    // it to the picker.
                    let opened_from = trigger.write().take();
                    if opened_from.is_some() {
                        focus_trigger(opened_from);
                    } else {
                        focus_row(&menu_row_id);
                    }
                    at.set(None);
                    target.set(None);
                },
                if let (Some(on_edit), Some(edited)) = (on_edit, edit_target) {
                    button {
                        role: "menuitem",
                        class: "context-menu-item",
                        r#type: "button",
                        onmounted: move |event: Event<MountedData>| {
                            spawn(async move {
                                let _ = event.set_focus(true).await;
                            });
                        },
                        onclick: move |_| {
                            // The editor it opens takes the focus itself.
                            trigger.write().take();
                            at.set(None);
                            target.set(None);
                            on_edit.call(edited.clone());
                        },
                        {i18n.t("common.edit")}
                    }
                }
                button {
                    role: "menuitem",
                    class: "context-menu-item",
                    r#type: "button",
                    onmounted: move |event: Event<MountedData>| {
                        // The first entry takes the focus: Edit, when there is one.
                        if has_edit {
                            return;
                        }
                        spawn(async move {
                            let _ = event.set_focus(true).await;
                        });
                    },
                    onclick: move |_| {
                        picker_at.set(open);
                        at.set(None);
                    },
                    {i18n.t("tag.picker.open")}
                }
            }
        }
        if let (Some((x, y)), Some(current)) = (picked, current) {
            TagPicker {
                tree_id,
                kind: current.kind,
                record_id: current.record_id,
                tags: current.tags,
                x,
                y,
                on_close: move |()| {
                    // The row that opened the menu takes the focus back.
                    focus_row(&current.row_id);
                    picker_at.set(None);
                    target.set(None);
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::TagCounts;
    use crate::i18n::Language;

    fn en() -> I18n {
        I18n::new(Language::english())
    }

    fn summary(label: &str, color: i16) -> TagView {
        TagView {
            id: Uuid::now_v7(),
            label: label.to_string(),
            color,
            counts: TagCounts {
                persons: 0,
                families: 0,
                events: 0,
                places: 0,
                sources: 0,
                citations: 0,
                repositories: 0,
                media: 0,
                notes: 0,
            },
        }
    }

    fn as_ref(tag: &TagView) -> TagRef {
        TagRef {
            id: tag.id,
            label: tag.label.clone(),
            color: tag.color,
        }
    }

    fn labels(options: &[TagView]) -> Vec<&str> {
        options.iter().map(|tag| tag.label.as_str()).collect()
    }

    #[test]
    fn space_toggles_only_where_the_list_has_focus() {
        let space = Key::Character(" ".to_string());
        assert!(matches!(key_step(&space, true, 0, 2), Some(Step::Activate)));
        assert!(key_step(&space, false, 0, 2).is_none());
    }

    #[test]
    fn arrows_move_within_the_options() {
        assert!(matches!(
            key_step(&Key::ArrowDown, true, 0, 3),
            Some(Step::Move(1))
        ));
        assert!(matches!(
            key_step(&Key::ArrowDown, true, 2, 3),
            Some(Step::Move(2))
        ));
        assert!(matches!(
            key_step(&Key::ArrowDown, false, 0, 0),
            Some(Step::Move(0))
        ));
        assert!(matches!(
            key_step(&Key::ArrowUp, true, 0, 3),
            Some(Step::Move(0))
        ));
        assert!(matches!(
            key_step(&Key::ArrowUp, true, 2, 3),
            Some(Step::Move(1))
        ));
    }

    #[test]
    fn enter_activates_escape_closes_and_letters_pass_through() {
        assert!(matches!(
            key_step(&Key::Enter, false, 0, 1),
            Some(Step::Activate)
        ));
        assert!(matches!(
            key_step(&Key::Escape, true, 0, 1),
            Some(Step::Close)
        ));
        assert!(key_step(&Key::Character("a".to_string()), true, 0, 1).is_none());
    }

    #[test]
    fn the_carried_tags_come_first_in_vocabulary_order() {
        let alpha = summary("Sample Alpha", 0);
        let beta = summary("Sample Beta", 1);
        let gamma = summary("Sample Gamma", 2);
        let vocabulary = [alpha.clone(), beta.clone(), gamma.clone()];
        let (options, create) = picker_options(&vocabulary, &[as_ref(&gamma)], "");
        assert_eq!(
            labels(&options),
            ["Sample Gamma", "Sample Alpha", "Sample Beta"]
        );
        assert!(!create);
    }

    #[test]
    fn the_filter_ignores_case_and_accents() {
        let verify = summary("À vérifier", 0);
        let vocabulary = [summary("Sample Alpha", 1), verify];
        let (options, _) = picker_options(&vocabulary, &[], "VERIFIER");
        assert_eq!(labels(&options), ["À vérifier"]);
    }

    #[test]
    fn a_typed_label_that_folds_to_a_tag_offers_no_new_one() {
        let vocabulary = [summary("À vérifier", 0)];
        let (_, create) = picker_options(&vocabulary, &[], "a verifier");
        assert!(!create);
        let (_, create) = picker_options(&vocabulary, &[], "Sample Beta");
        assert!(create);
        let (_, create) = picker_options(&vocabulary, &[], "   ");
        assert!(!create);
    }

    #[test]
    fn a_failed_write_names_the_reason_it_was_given() {
        let i18n = en();
        let api_error = |code: &str| ApiError::Api {
            status: 400,
            body: format!(r#"{{"error":"{code}"}}"#),
        };
        assert_eq!(
            error_message(&i18n, &api_error("conflict")),
            i18n.t("tag.error.conflict")
        );
        assert_eq!(
            error_message(&i18n, &api_error("validation_error")),
            i18n.t("tag.error.validation")
        );
        assert_eq!(
            error_message(&i18n, &api_error("not_found")),
            i18n.t("tag.error.not_found")
        );
        assert_eq!(
            error_message(&i18n, &api_error("something_else")),
            i18n.t("tag.error.generic")
        );
    }

    #[test]
    fn a_dot_takes_the_colour_of_its_slot_and_clamps_outside_the_palette() {
        assert_eq!(dot_style(3), "background: var(--tag-3);");
        assert_eq!(dot_style(-5), "background: var(--tag-0);");
        assert_eq!(dot_style(TAG_COLOR_SLOTS), "background: var(--tag-11);");
        assert_eq!(dot_style(99), "background: var(--tag-11);");
    }

    #[test]
    fn the_generations_field_is_empty_for_all_or_one_to_thirty() {
        assert_eq!(parse_depth("  "), Some(None));
        assert_eq!(parse_depth("1"), Some(Some(1)));
        assert_eq!(parse_depth(" 30 "), Some(Some(30)));
        assert_eq!(parse_depth("0"), None);
        assert_eq!(parse_depth("31"), None);
        assert_eq!(parse_depth("many"), None);
    }

    #[test]
    fn both_sides_of_a_branch_are_one_target() {
        let person = Uuid::now_v7();
        assert_eq!(
            branch_target(person, BranchScope::Both, Some(4), true, true),
            TagTarget {
                ancestors_and_descendants_of: Some(person.into()),
                depth: Some(4),
                include_self: true,
                include_spouses: true,
                ..TagTarget::default()
            }
        );
        // The spouses are the descendants' alone: an ancestors target
        // carries none.
        assert_eq!(
            branch_target(person, BranchScope::Ancestors, None, false, true),
            TagTarget {
                ancestors_of: Some(person.into()),
                ..TagTarget::default()
            }
        );
    }

    #[test]
    fn a_branch_target_serializes_as_the_server_reads_it() {
        let person = Uuid::nil();
        let json = serde_json::to_value(TagTarget::descendants(person.into(), None, true, false))
            .expect("a target serializes");
        assert_eq!(json["descendants_of"], person.to_string());
        assert!(json.get("depth").is_none(), "an absent depth is left out");
        assert_eq!(json["include_self"], true);
    }

    #[test]
    fn the_carried_count_of_an_unlisted_tag_is_zero() {
        let tag = Uuid::now_v7();
        let counts = BulkCounts {
            total: 5,
            per_tag: HashMap::from([(tag, 2)]),
        };
        assert_eq!(counts.carried(tag), 2);
        assert_eq!(counts.carried(Uuid::now_v7()), 0);
    }

    #[test]
    fn a_change_is_gated_on_the_persons_it_writes_not_the_target() {
        // Add to all on 150 persons, 60 carrying the tag: 90 are written.
        let added = changed_persons(BulkTagAction::Add, 150, 60);
        assert_eq!(added, 90);
        assert!(!needs_confirmation(added));
        // Remove from all on the same 150, 3 carrying it: 3 are written.
        let removed = changed_persons(BulkTagAction::Remove, 150, 3);
        assert_eq!(removed, 3);
        assert!(!needs_confirmation(removed));
        // Add to all on 250 persons, 60 carrying the tag: 190 are written.
        let large = changed_persons(BulkTagAction::Add, 250, 60);
        assert_eq!(large, 190);
        assert!(needs_confirmation(large));
    }

    #[test]
    fn the_confirmation_threshold_is_more_than_one_hundred_persons() {
        assert!(!needs_confirmation(CONFIRM_ABOVE));
        assert!(needs_confirmation(CONFIRM_ABOVE + 1));
    }

    fn tag_on_record() -> TagOnRecord {
        (Uuid::now_v7(), Uuid::now_v7())
    }

    #[test]
    fn a_tag_choice_made_while_its_write_is_unanswered_is_sent_after_it() {
        let mut writes = TagWrites::default();
        let key = tag_on_record();
        assert_eq!(writes.want(key, true), Some(true));
        // Taken off before the PUT is answered: nothing is sent yet.
        assert_eq!(writes.want(key, false), None);
        // The PUT answered, the DELETE follows, and once it is answered
        // nothing is left to send.
        assert_eq!(writes.accepted(key), Some(false));
        assert_eq!(writes.accepted(key), None);
        assert!(writes.unanswered.is_empty());
        // The next choice is sent at once.
        assert_eq!(writes.want(key, true), Some(true));
    }

    #[test]
    fn only_the_latest_choice_waits_and_none_is_sent_when_the_server_holds_it() {
        let mut writes = TagWrites::default();
        let key = tag_on_record();
        assert_eq!(writes.want(key, true), Some(true));
        assert_eq!(writes.want(key, false), None);
        assert_eq!(writes.want(key, true), None);
        // On, off, on: the server holds the latest choice once the PUT is
        // answered.
        assert_eq!(writes.accepted(key), None);

        assert_eq!(writes.want(key, false), Some(false));
        for on in [true, false, true, false, true] {
            assert_eq!(writes.want(key, on), None);
        }
        assert_eq!(writes.accepted(key), Some(true));
        assert_eq!(writes.accepted(key), None);
    }

    #[test]
    fn a_refused_tag_write_drops_the_choice_kept_behind_it() {
        let mut writes = TagWrites::default();
        let key = tag_on_record();
        assert_eq!(writes.want(key, true), Some(true));
        assert_eq!(writes.want(key, false), None);
        assert_eq!(writes.want(key, true), None);
        writes.refused(key);
        assert!(writes.unanswered.is_empty());
        // Nothing is resent: the reader's next choice is the next write.
        assert_eq!(writes.accepted(key), None);
        assert_eq!(writes.want(key, true), Some(true));
    }

    #[test]
    fn the_writes_of_other_tags_and_records_are_independent() {
        let mut writes = TagWrites::default();
        let (tag, record) = tag_on_record();
        let other_tag = (Uuid::now_v7(), record);
        let other_record = (tag, Uuid::now_v7());
        assert_eq!(writes.want((tag, record), true), Some(true));
        assert_eq!(writes.want(other_tag, true), Some(true));
        assert_eq!(writes.want(other_record, false), Some(false));
        writes.refused(other_tag);
        assert_eq!(writes.want((tag, record), false), None);
        assert_eq!(writes.accepted(other_record), None);
        assert_eq!(writes.accepted((tag, record)), Some(false));
    }
}
