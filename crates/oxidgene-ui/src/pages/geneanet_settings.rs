//! Tree Settings → Geneanet (docs/ui-settings.md §10b): linking the tree to
//! the user's own Geneanet tree, synchronising it, and the review of a
//! sync. Desktop only: the section needs the Geneanet window the desktop
//! injects ([`crate::geneanet`]), and the web build offers neither the item
//! nor the section.
//!
//! A link and a sync are conversations with the server: each step's
//! requests run in the window, and their answers go back to the server,
//! which says what to send next ([`converse`]).

use std::collections::{BTreeMap, HashMap, HashSet};

use dioxus::prelude::*;
use futures_channel::mpsc::{UnboundedReceiver, unbounded};
use oxidgene_core::id::Id;
use uuid::Uuid;

use crate::api::{
    ApiClient, GeneanetAnswer, GeneanetAnswers, GeneanetApply, GeneanetChangeKind,
    GeneanetEventLabel, GeneanetFieldChoice, GeneanetLinkChoices, GeneanetLinkProposal,
    GeneanetLinkStart, GeneanetManualMatch, GeneanetMediaChange, GeneanetMediaChangeKind,
    GeneanetOrphanDeposit, GeneanetRead, GeneanetReceipt, GeneanetRecordChange, GeneanetRefusal,
    GeneanetRefusalReason, GeneanetRequest, GeneanetRequestKind, GeneanetResolution,
    GeneanetReview, GeneanetReviewRecord, GeneanetSide, GeneanetStatus, GeneanetStep,
    GeneanetSyncFailure, GeneanetSyncPhase, GeneanetUnmatched, GeneanetUnsentMedium,
};
use crate::components::clamp;
use crate::components::confirm_dialog::ConfirmDialog;
use crate::components::person_picker::PersonPicker;
use crate::geneanet::{
    GeneanetBridge, GeneanetFailure, SyncWindowEvent, WindowStrings, use_geneanet_bridge,
};
use crate::i18n::{I18n, use_i18n};
use crate::pages::app_settings::YesNoOption;
use crate::utils::note_html_for_display;

/// What the section shows.
#[derive(Clone, PartialEq)]
enum View {
    /// The status card: not linked, or linked.
    Status,
    /// The link's matching, waiting for the reader's choices.
    Matching(GeneanetLinkProposal),
    /// A sync's review.
    Review(GeneanetReview),
    /// What Apply did.
    Receipt(GeneanetReceipt),
}

/// Where a link or a sync stands while the window reads.
#[derive(Clone, PartialEq)]
struct Progress {
    phase: GeneanetSyncPhase,
    done: u32,
    total: u32,
}

#[component]
pub(crate) fn GeneanetSection(tree_id: Uuid) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let bridge = use_geneanet_bridge();
    let view = use_signal(|| View::Status);
    let progress = use_signal(|| None::<Progress>);
    let running = use_signal(|| false);
    let push_warnings = use_signal(Vec::<String>::new);
    let error = use_signal(|| None::<String>);
    let mut refresh = use_signal(|| 0u32);
    let status = crate::ui_observability::use_ui_resource("geneanet_sync_status", move || {
        let api = api.clone();
        let _ = refresh();
        async move { api.geneanet_sync_status(tree_id).await.ok() }
    });
    // The status last known: read again after each change, and set at once
    // from the answer of a change that returns it, so that the card never
    // shows the state before the change while the status is read again.
    let mut known = use_signal(|| None::<GeneanetStatus>);
    use_effect(move || {
        if let Some(Some(read)) = status() {
            known.set(Some(read));
        }
    });
    use_screen_scroll(view, error);
    let Some(bridge) = bridge else {
        return rsx! {};
    };

    let tools = Tools {
        tree_id,
        bridge,
        view,
        progress,
        running,
        push_warnings,
        error,
        status: known,
    };
    rsx! {
        div { class: "settings-section geneanet-sync",
            div { class: "settings-section-eyebrow", {i18n.t("common.export")} }
            h2 { class: "settings-section-title", {i18n.t("geneanet_sync.title")} }
            p { class: "settings-section-subtitle", {i18n.t("geneanet_sync.subtitle")} }
            if let Some(line) = progress().map(|p| progress_line(&i18n, &p)) {
                p { class: "geneanet-sync-progress", role: "status", "{line}" }
            }
            if let Some(message) = error() {
                p { class: "settings-feedback text-danger", role: "alert", "{message}" }
            }
            match view() {
                View::Status => rsx! {
                    if let Some(status) = known() {
                        StatusCard { tools: tools.clone(), status, on_changed: move |_| *refresh.write() += 1 }
                    }
                },
                View::Matching(proposal) => rsx! {
                    MatchingCard { tools: tools.clone(), proposal, on_changed: move |_| *refresh.write() += 1 }
                },
                View::Review(review) => rsx! {
                    ReviewCard { tools: tools.clone(), review, on_changed: move |_| *refresh.write() += 1 }
                },
                View::Receipt(receipt) => rsx! {
                    ReceiptCard { tools: tools.clone(), receipt }
                },
            }
        }
    }
}

/// The scrolling box the section is drawn in.
const PAGE_BODY: &str = ".sub-page-content";

/// Keeps what the section shows on screen. The page's box outlives each
/// screen, and the desktop's webview keeps its offset when a long review
/// gives way to a short receipt: the page would read as blank. A new screen
/// opens at its top, where a failure is said too, the buttons being at the
/// end of the review; a screen that only shortens, as under another filter,
/// is clamped.
fn use_screen_scroll(view: Signal<View>, error: Signal<Option<String>>) {
    use_effect(|| clamp::content(PAGE_BODY));
    use_effect(move || {
        let _screen = view.read();
        clamp::top(PAGE_BODY);
    });
    use_effect(move || {
        if error.read().is_some() {
            clamp::top(PAGE_BODY);
        }
    });
}

/// What every part of the section shares.
#[derive(Clone)]
struct Tools {
    tree_id: Uuid,
    bridge: GeneanetBridge,
    view: Signal<View>,
    progress: Signal<Option<Progress>>,
    /// A link or a sync runs, from the click to its end: the window opening
    /// and the sign-in included, before any progress is known.
    running: Signal<bool>,
    /// What the file replacing the Geneanet tree could not hold.
    push_warnings: Signal<Vec<String>>,
    error: Signal<Option<String>>,
    /// The status last known ([`GeneanetSection`]).
    status: Signal<Option<GeneanetStatus>>,
}

impl PartialEq for Tools {
    fn eq(&self, other: &Self) -> bool {
        self.tree_id == other.tree_id
    }
}

/// The line saying what the window reads.
fn progress_line(i18n: &I18n, progress: &Progress) -> String {
    let (done, total) = (progress.done.to_string(), progress.total.to_string());
    match progress.phase {
        GeneanetSyncPhase::Records if progress.total > 0 => i18n.t_args(
            "geneanet_sync.reading_records",
            &[("done", &done), ("total", &total)],
        ),
        GeneanetSyncPhase::Fetching if progress.total > 0 => i18n.t_args(
            "geneanet_sync.reading_media",
            &[("done", &done), ("total", &total)],
        ),
        GeneanetSyncPhase::Writing => i18n.t_args(
            "geneanet_sync.writing",
            &[("done", &done), ("total", &total)],
        ),
        GeneanetSyncPhase::Media => i18n.t("geneanet_sync.reading_collection"),
        GeneanetSyncPhase::Keys => i18n.t("geneanet_sync.reading_keys"),
        _ => i18n.t("geneanet_sync.reading_histories"),
    }
}

/// The message of a conversation's failure.
fn failure_key(failure: GeneanetSyncFailure) -> &'static str {
    match failure {
        GeneanetSyncFailure::SignedOut => "geneanet_sync.failure_signed_out",
        GeneanetSyncFailure::Locked => "geneanet_sync.failure_locked",
        GeneanetSyncFailure::Http => "geneanet_sync.failure_http",
        GeneanetSyncFailure::Refused => "geneanet_sync.failure_refused",
        GeneanetSyncFailure::WrongTree => "geneanet_sync.failure_wrong_tree",
        GeneanetSyncFailure::LinkedElsewhere => "geneanet_sync.failure_linked_elsewhere",
        GeneanetSyncFailure::NoSession => "geneanet_sync.failure_no_session",
        GeneanetSyncFailure::ReviewPending => "geneanet_sync.failure_review_pending",
        GeneanetSyncFailure::ReplacementPending => "geneanet_sync.failure_replacement_pending",
    }
}

/// What the window shows of itself, in the user's language.
fn window_strings(i18n: &I18n) -> WindowStrings {
    WindowStrings {
        title: i18n.t("geneanet.window_title"),
        heading: i18n.t("geneanet_sync.window_heading"),
        reading_list: i18n.t("geneanet_sync.reading_histories"),
        matching: i18n.t("geneanet_sync.reading_collection"),
        cancel_hint: i18n.t("geneanet_sync.window_cancel_hint"),
        idle: i18n.t("geneanet_sync.window_idle"),
    }
}

/// Opens the window and waits for it to reach the user's tree: the base
/// name and Sosa reference it read, and the channel its answers come on.
async fn open_window(
    bridge: &GeneanetBridge,
    strings: WindowStrings,
    base: Option<String>,
) -> Result<(UnboundedReceiver<SyncWindowEvent>, String, Option<i32>), &'static str> {
    let (events, mut rx) = unbounded();
    bridge.open_sync(events, strings, base);
    while let Some(event) = crate::geneanet::next_from_window(&mut rx).await {
        match event {
            SyncWindowEvent::Ready {
                base,
                sosa_reference,
            } => return Ok((rx, base, sosa_reference)),
            SyncWindowEvent::Failed(failure) => return Err(failure.i18n_key()),
            SyncWindowEvent::Cancelled => return Err("geneanet_sync.cancelled"),
            SyncWindowEvent::Opened | SyncWindowEvent::Answer(_) => {}
        }
    }
    Err("geneanet_sync.cancelled")
}

/// Runs every step's requests in the window and hands their answers to the
/// server, until a step asks for nothing more. The error is a message key.
async fn converse(
    api: &ApiClient,
    tools: &Tools,
    rx: &mut UnboundedReceiver<SyncWindowEvent>,
    mut step: GeneanetStep,
) -> Result<(), &'static str> {
    let mut progress = tools.progress;
    loop {
        if let Some(failure) = step.failure {
            return Err(failure_key(failure));
        }
        if step.requests.is_empty() {
            return Ok(());
        }
        progress.set(Some(Progress {
            phase: step.phase,
            done: step.done,
            total: step.total,
        }));
        let answers = run_step(tools, rx, step.requests).await?;
        step = api
            .answer_geneanet(tools.tree_id, &GeneanetAnswers { answers })
            .await
            .map_err(|_| "geneanet_sync.failure_server")?;
    }
}

/// The pause before each saisie call and history page, which the window
/// sends one at a time (docs/geneanet-sync.md §2, pace). It is kept here
/// rather than only by the page: a page Geneanet's window shows behind
/// another has its timers suspended, minutes at a time, and its own pause
/// then outlasts the request; this one leaves the page nothing to wait.
const PACE_MS: u32 = 1_000;

/// Runs one step's requests: the media collection and media in one go,
/// each saisie call and history page alone, a pause before it; their
/// answers.
async fn run_step(
    tools: &Tools,
    rx: &mut UnboundedReceiver<SyncWindowEvent>,
    requests: Vec<GeneanetRequest>,
) -> Result<Vec<GeneanetAnswer>, &'static str> {
    let wanted = requests.len();
    let (paced, bulk): (Vec<_>, Vec<_>) = requests.into_iter().partition(|request| {
        matches!(
            request.kind,
            GeneanetRequestKind::Saisie | GeneanetRequestKind::History | GeneanetRequestKind::Media
        )
    });
    let mut answers = Vec::with_capacity(wanted);
    if !bulk.is_empty() {
        tools.bridge.run_sync(bulk);
    }
    for request in paced {
        crate::utils::sleep_ms(PACE_MS).await;
        let id = request.id;
        tools.bridge.run_sync(vec![request]);
        while !answers
            .iter()
            .any(|answer: &GeneanetAnswer| answer.id == id)
        {
            answers.push(next_answer(rx).await?);
        }
    }
    while answers.len() < wanted {
        answers.push(next_answer(rx).await?);
    }
    Ok(answers)
}

/// The window's next answer; the error is a message key.
async fn next_answer(
    rx: &mut UnboundedReceiver<SyncWindowEvent>,
) -> Result<GeneanetAnswer, &'static str> {
    loop {
        match crate::geneanet::next_from_window(rx).await {
            Some(SyncWindowEvent::Answer(answer)) => return Ok(answer),
            Some(SyncWindowEvent::Failed(failure)) => return Err(failure.i18n_key()),
            Some(SyncWindowEvent::Cancelled) | None => return Err("geneanet_sync.cancelled"),
            Some(_) => {}
        }
    }
}

/// Starts a conversation, unless one runs: the buttons are busy from now.
fn begin(tools: &Tools) -> bool {
    let (mut running, mut error) = (tools.running, tools.error);
    if running() {
        return false;
    }
    running.set(true);
    error.set(None);
    true
}

/// Ends a conversation: the window is parked, hidden with its session for
/// the next link or sync, the progress line goes, and a failure is said.
/// A window refused to it ([`GeneanetFailure::AlreadyOpen`]) is another
/// conversation's or the import's, which it leaves alone.
fn finish(tools: &Tools, i18n: &I18n, outcome: Result<(), &'static str>) {
    let (mut progress, mut error, mut running) = (tools.progress, tools.error, tools.running);
    if outcome != Err(GeneanetFailure::AlreadyOpen.i18n_key()) {
        tools.bridge.park_sync();
    }
    progress.set(None);
    running.set(false);
    if let Err(key) = outcome {
        error.set(Some(i18n.t(key)));
    }
}

/// Picks the Geneanet tree's GeneWeb export.
async fn pick_export(i18n: &I18n) -> Option<(String, Vec<u8>)> {
    let file = rfd::AsyncFileDialog::new()
        .add_filter("GeneWeb", &["gw"])
        .add_filter(i18n.t("common.all_files"), &["*"])
        .set_title(i18n.t("geneanet_sync.pick_export"))
        .pick_file()
        .await?;
    Some((file.file_name(), file.read().await))
}

/// The link, up to its matching (docs/geneanet-sync.md §5, steps 1-3).
async fn link(api: ApiClient, tools: Tools, i18n: I18n) {
    let (mut view, mut running) = (tools.view, tools.running);
    if !begin(&tools) {
        return;
    }
    let Some((file_name, bytes)) = pick_export(&i18n).await else {
        running.set(false);
        return;
    };
    let outcome = async {
        let (mut rx, base, sosa_reference) =
            open_window(&tools.bridge, window_strings(&i18n), None).await?;
        let start = GeneanetLinkStart {
            gw_base64: encode(&bytes),
            file_name,
            base,
            sosa_reference,
        };
        let step = api
            .start_geneanet_link(tools.tree_id, &start)
            .await
            .map_err(|_| "geneanet_sync.failure_server")?;
        converse(&api, &tools, &mut rx, step).await?;
        api.geneanet_link_proposal(tools.tree_id)
            .await
            .map_err(|_| "geneanet_sync.failure_server")
    }
    .await;
    match outcome {
        Ok(proposal) => {
            finish(&tools, &i18n, Ok(()));
            view.set(View::Matching(proposal));
        }
        Err(key) => finish(&tools, &i18n, Err(key)),
    }
}

/// A sync, up to its review (docs/geneanet-sync.md §6.1, steps 1-4).
async fn synchronise(api: ApiClient, tools: Tools, i18n: I18n, base: String) {
    let mut view = tools.view;
    if !begin(&tools) {
        return;
    }
    let outcome = async {
        let (mut rx, read, _) =
            open_window(&tools.bridge, window_strings(&i18n), Some(base)).await?;
        let step = api
            .start_geneanet_sync(tools.tree_id, &read)
            .await
            .map_err(|_| "geneanet_sync.failure_server")?;
        converse(&api, &tools, &mut rx, step).await?;
        api.geneanet_review(tools.tree_id)
            .await
            .map_err(|_| "geneanet_sync.failure_server")
    }
    .await;
    match outcome {
        Ok(review) => {
            finish(&tools, &i18n, Ok(()));
            view.set(View::Review(review));
        }
        Err(key) => finish(&tools, &i18n, Err(key)),
    }
}

/// Applies the review: its receipt, or the review again when the tree
/// changed meanwhile. With the record-by-record writes on, what then waits
/// for Geneanet is written there at once.
async fn apply_review(
    api: ApiClient,
    tools: Tools,
    i18n: I18n,
    body: GeneanetApply,
    on_changed: EventHandler<()>,
    mut working: Signal<bool>,
) {
    let (mut view, mut error) = (tools.view, tools.error);
    match api.apply_geneanet_sync(tools.tree_id, &body).await {
        Ok(receipt) if receipt.review_changed => {
            if let Ok(review) = api.geneanet_review(tools.tree_id).await {
                view.set(View::Review(review));
            }
            error.set(Some(i18n.t("geneanet_sync.review_changed")));
        }
        Ok(receipt) => {
            let writes = (tools.status)()
                .filter(|status| {
                    status.record_writes && receipt.waiting + receipt.waiting_media > 0
                })
                .and_then(|status| status.base);
            view.set(View::Receipt(receipt));
            on_changed.call(());
            working.set(false);
            if let Some(base) = writes {
                write_waiting(api.clone(), tools.clone(), i18n, base).await;
            }
        }
        Err(_) => error.set(Some(i18n.t("geneanet_sync.failure_server"))),
    }
    working.set(false);
}

/// The waiting records written on Geneanet, one at a time
/// (docs/geneanet-sync.md §9.1); the status is read again after.
async fn write_waiting(api: ApiClient, tools: Tools, i18n: I18n, base: String) {
    let mut status = tools.status;
    if !begin(&tools) {
        return;
    }
    let outcome = async {
        let (mut rx, read, _) =
            open_window(&tools.bridge, window_strings(&i18n), Some(base)).await?;
        let step = api
            .start_geneanet_writes(tools.tree_id, &read)
            .await
            .map_err(|_| "geneanet_sync.failure_server")?;
        converse(&api, &tools, &mut rx, step).await
    }
    .await;
    finish(&tools, &i18n, outcome);
    if let Ok(read) = api.geneanet_sync_status(tools.tree_id).await {
        status.set(Some(read));
    }
}

/// The replacement of the Geneanet tree (docs/geneanet-sync.md §9.2): the
/// file, saved where the user chooses, then Geneanet's page for them to send
/// it. Saving nothing cancels it.
async fn replace(api: ApiClient, tools: Tools, i18n: I18n) {
    let (mut view, mut status, mut warnings) = (tools.view, tools.status, tools.push_warnings);
    let (mut running, mut error) = (tools.running, tools.error);
    if !begin(&tools) {
        return;
    }
    let outcome: Result<Option<Vec<String>>, &'static str> = async {
        let push = api
            .start_geneanet_push(tools.tree_id)
            .await
            .map_err(|_| "geneanet_sync.failure_server")?;
        if let Some(failure) = push.failure {
            return Err(failure_key(failure));
        }
        let (Some(gw), Some(name)) = (push.gw, push.file_name) else {
            return Err("geneanet_sync.failure_server");
        };
        let saved = match rfd::AsyncFileDialog::new()
            .add_filter("GeneWeb", &["gw"])
            .set_file_name(&name)
            .set_title(i18n.t("geneanet_sync.replace_save"))
            .save_file()
            .await
        {
            Some(file) => file
                .write(gw.as_bytes())
                .await
                .map_err(|_| "geneanet_sync.replace_save_failed")
                .map(|()| true),
            None => Ok(false),
        };
        if saved != Ok(true) {
            // No file to send: nothing is being replaced.
            api.cancel_geneanet_push(tools.tree_id)
                .await
                .map_err(|_| "geneanet_sync.failure_server")?;
            return saved.map(|_| None);
        }
        Ok(Some(push.warnings))
    }
    .await;
    running.set(false);
    match outcome {
        Ok(Some(list)) => {
            warnings.set(list);
            tools.bridge.open_replacement(window_strings(&i18n));
        }
        Ok(None) => {}
        Err(key) => error.set(Some(i18n.t(key))),
    }
    if let Ok(read) = api.geneanet_sync_status(tools.tree_id).await {
        status.set(Some(read));
    }
    view.set(View::Status);
}

fn encode(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Not linked: what the synchronisation does, and the link; linked: the
/// Geneanet tree, the last sync, what waits, Synchronise and Unlink.
#[component]
fn StatusCard(tools: Tools, status: GeneanetStatus, on_changed: EventHandler<()>) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let running = (tools.running)();
    let busy = running || tools.progress.read().is_some();
    if !status.linked {
        let tools = tools.clone();
        return rsx! {
            div { class: "settings-card",
                h3 { class: "settings-card-title", {i18n.t("geneanet_sync.not_linked_title")} }
                p { class: "settings-card-desc", {i18n.t("geneanet_sync.not_linked_desc")} }
                p { class: "settings-card-desc", {i18n.t("geneanet_sync.not_linked_window")} }
                BusyButton {
                    label: i18n.t("geneanet_sync.link"),
                    busy: running,
                    disabled: busy,
                    onclick: move |()| { spawn(link(api.clone(), tools.clone(), i18n)); },
                }
            }
        };
    }
    if let Some(since) = status.replaced_at {
        return rsx! {
            ReplacingCard { tools, since, on_changed }
        };
    }
    let base = status.base.clone().unwrap_or_default();
    let synced = status.synced_at.map_or_else(
        || i18n.t("geneanet_sync.never_synced"),
        |at| crate::components::history_diff::format_timestamp(&i18n, at),
    );
    let waiting = status.waiting.to_string();
    let review_held = status.review;
    let api_review = api.clone();
    let api_writes = api.clone();
    let api_send = api.clone();
    let tools_review = tools.clone();
    let tools_send = tools.clone();
    let base_send = base.clone();
    let waiting_media = status.waiting_media;
    let can_send = status.record_writes && status.waiting + waiting_media > 0;
    let refused = status.refused.clone();
    let tools_replace = tools.clone();
    let tree_id = tools.tree_id;
    rsx! {
        div { class: "settings-card",
            h3 { class: "settings-card-title", {i18n.t_args("geneanet_sync.linked_title", &[("base", &base)])} }
            p { class: "settings-card-desc", {i18n.t_args("geneanet_sync.last_sync", &[("date", &synced)])} }
            p { class: "settings-card-desc", {i18n.t_args("geneanet_sync.waiting", &[("count", &waiting)])} }
            if waiting_media > 0 {
                p { class: "settings-card-desc",
                    {i18n.t_args("geneanet_sync.waiting_media", &[("count", &waiting_media.to_string())])}
                }
            }
            YesNoOption {
                label: i18n.t("geneanet_sync.record_writes"),
                hint: i18n.t("geneanet_sync.record_writes_hint"),
                value: status.record_writes,
                on_change: move |enabled| {
                    let api = api_writes.clone();
                    spawn(async move {
                        if api.set_geneanet_record_writes(tree_id, enabled).await.is_ok() {
                            on_changed.call(());
                        }
                    });
                },
            }
            if !refused.is_empty() {
                h4 { class: "geneanet-sync-subtitle", {i18n.t("geneanet_sync.refused_title")} }
                ul { class: "geneanet-sync-warnings",
                    for refusal in refused {
                        li { key: "{refusal.entity_id}", {refusal_line(&i18n, &refusal)} }
                    }
                }
            }
            div { class: "geneanet-sync-actions",
                BusyButton {
                    label: i18n.t("geneanet_sync.synchronise"),
                    busy: running,
                    disabled: busy,
                    onclick: move |()| { spawn(synchronise(api.clone(), tools.clone(), i18n, base.clone())); },
                }
                if can_send {
                    button {
                        class: "btn btn-outline",
                        r#type: "button",
                        disabled: busy,
                        onclick: move |_| {
                            spawn(write_waiting(api_send.clone(), tools_send.clone(), i18n, base_send.clone()));
                        },
                        {i18n.t("geneanet_sync.send_waiting")}
                    }
                }
                if review_held {
                    button {
                        class: "btn btn-outline",
                        r#type: "button",
                        disabled: busy,
                        onclick: move |_| {
                            let (api, mut view) = (api_review.clone(), tools_review.view);
                            let tree_id = tools_review.tree_id;
                            spawn(async move {
                                if let Ok(review) = api.geneanet_review(tree_id).await {
                                    view.set(View::Review(review));
                                }
                            });
                        },
                        {i18n.t("geneanet_sync.open_review")}
                    }
                }
                if status.can_replace {
                    ReplaceButton { tools: tools_replace, disabled: busy }
                }
                UnlinkButton { tree_id, disabled: busy, on_changed }
            }
        }
    }
}

/// "Replace my Geneanet tree", behind a confirmation that says what the
/// replacement puts at risk (docs/geneanet-sync.md §9.2).
#[component]
fn ReplaceButton(tools: Tools, disabled: bool) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let mut confirming = use_signal(|| false);
    rsx! {
        button {
            class: "btn btn-outline btn-danger-outline",
            r#type: "button",
            disabled,
            onclick: move |_| confirming.set(true),
            {i18n.t("geneanet_sync.replace")}
        }
        if confirming() {
            ConfirmDialog {
                title: i18n.t("geneanet_sync.replace"),
                message: i18n.t("geneanet_sync.replace_confirm"),
                confirm_label: i18n.t("geneanet_sync.replace"),
                on_confirm: move |_| {
                    confirming.set(false);
                    spawn(replace(api.clone(), tools.clone(), i18n));
                },
                on_cancel: move |_| confirming.set(false),
            }
        }
    }
}

/// The Geneanet tree being replaced: what to do on Geneanet, what the file
/// could not hold, and the link after the replacement or its cancellation.
#[component]
fn ReplacingCard(
    tools: Tools,
    since: chrono::DateTime<chrono::Utc>,
    on_changed: EventHandler<()>,
) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let running = (tools.running)();
    let busy = running || tools.progress.read().is_some();
    let date = crate::components::history_diff::format_timestamp(&i18n, since);
    let warnings = (tools.push_warnings)();
    let (tools_link, tools_page) = (tools.clone(), tools.clone());
    let api_link = api.clone();
    let tree_id = tools.tree_id;
    let cancel = move |_| {
        let api = api.clone();
        let (mut status, mut error, mut warnings) =
            (tools.status, tools.error, tools.push_warnings);
        spawn(async move {
            match api.cancel_geneanet_push(tree_id).await {
                Ok(read) => {
                    warnings.set(Vec::new());
                    status.set(Some(read));
                    on_changed.call(());
                }
                Err(_) => error.set(Some(i18n.t("geneanet_sync.failure_server"))),
            }
        });
    };
    rsx! {
        div { class: "settings-card",
            h3 { class: "settings-card-title", {i18n.t("geneanet_sync.replacing_title")} }
            p { class: "settings-card-desc", {i18n.t_args("geneanet_sync.replacing_desc", &[("date", &date)])} }
            if !warnings.is_empty() {
                h4 { class: "geneanet-sync-subtitle", {i18n.t("geneanet_sync.replace_warnings")} }
                ul { class: "geneanet-sync-counts",
                    for warning in warnings {
                        li { "{warning}" }
                    }
                }
            }
            div { class: "geneanet-sync-actions",
                BusyButton {
                    label: i18n.t("geneanet_sync.relink"),
                    busy: running,
                    disabled: busy,
                    onclick: move |()| { spawn(link(api_link.clone(), tools_link.clone(), i18n)); },
                }
                button {
                    class: "btn btn-outline",
                    r#type: "button",
                    disabled: busy,
                    onclick: move |_| tools_page.bridge.open_replacement(window_strings(&i18n)),
                    {i18n.t("geneanet_sync.open_replace_page")}
                }
                button {
                    class: "btn btn-outline",
                    r#type: "button",
                    disabled: busy,
                    onclick: cancel,
                    {i18n.t("geneanet_sync.cancel_replace")}
                }
                UnlinkButton { tree_id, disabled: busy, on_changed }
            }
        }
    }
}

/// Unlink, behind a confirmation that says nothing is deleted.
#[component]
fn UnlinkButton(tree_id: Uuid, disabled: bool, on_changed: EventHandler<()>) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let bridge = use_geneanet_bridge();
    let mut confirming = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let mut working = use_signal(|| false);
    rsx! {
        button {
            class: "btn btn-outline btn-danger-outline",
            r#type: "button",
            disabled,
            onclick: move |_| confirming.set(true),
            {i18n.t("geneanet_sync.unlink")}
        }
        if confirming() {
            ConfirmDialog {
                title: i18n.t("geneanet_sync.unlink"),
                message: i18n.t("geneanet_sync.unlink_confirm"),
                confirm_label: i18n.t("geneanet_sync.unlink"),
                error: error(),
                busy: working(),
                on_confirm: move |_| {
                    let (api, bridge) = (api.clone(), bridge.clone());
                    working.set(true);
                    spawn(async move {
                        match api.unlink_geneanet(tree_id).await {
                            Ok(()) => {
                                // The parked window's session goes with the link.
                                if let Some(bridge) = &bridge {
                                    bridge.close();
                                }
                                confirming.set(false);
                                on_changed.call(());
                            }
                            Err(_) => error.set(Some(i18n.t("geneanet_sync.failure_server"))),
                        }
                        working.set(false);
                    });
                },
                on_cancel: move |_| confirming.set(false),
            }
        }
    }
}

/// The link's matching: the counts, the unmatched persons of each side
/// with their choices, and Link (docs/geneanet-sync.md §5, step 3).
#[component]
fn MatchingCard(
    tools: Tools,
    proposal: GeneanetLinkProposal,
    on_changed: EventHandler<()>,
) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let matches = use_signal(HashMap::<String, Uuid>::new);
    let mut local_only = use_signal(HashSet::<Uuid>::new);
    let mut working = use_signal(|| false);
    let count = |n: u32| n.to_string();
    let labels: HashMap<Uuid, String> = proposal
        .local_unmatched
        .iter()
        .filter_map(|p| Some((p.person_id?.uuid(), p.label.clone())))
        .collect();
    let local_ids: Vec<Uuid> = labels.keys().copied().collect();
    let every_local = local_ids.clone();
    let confirm = move |_| {
        let api = api.clone();
        let (mut view, mut error) = (tools.view, tools.error);
        let choices = GeneanetLinkChoices {
            matches: matches()
                .into_iter()
                .map(|(key, person)| GeneanetManualMatch {
                    key,
                    person_id: person.into(),
                })
                .collect(),
            local_only: local_only().into_iter().map(Into::into).collect(),
        };
        working.set(true);
        spawn(async move {
            match api.confirm_geneanet_link(tools.tree_id, &choices).await {
                Ok(linked) => {
                    let mut status = tools.status;
                    status.set(Some(linked));
                    view.set(View::Status);
                    on_changed.call(());
                }
                Err(_) => error.set(Some(i18n.t("geneanet_sync.failure_server"))),
            }
            working.set(false);
        });
    };
    rsx! {
        div { class: "settings-card geneanet-sync-matching",
            h3 { class: "settings-card-title", {i18n.t("geneanet_sync.matching_title")} }
            ul { class: "geneanet-sync-counts",
                li { {i18n.t_args("geneanet_sync.count_remote", &[("count", &count(proposal.remote_count))])} }
                li { {i18n.t_args("geneanet_sync.count_identity", &[("count", &count(proposal.by_identity))])} }
                li { {i18n.t_args("geneanet_sync.count_key", &[("count", &count(proposal.by_key))])} }
                li { {i18n.t_args("geneanet_sync.count_structure", &[("count", &count(proposal.by_structure))])} }
                if proposal.outside_tree > 0 {
                    li { {i18n.t_args("geneanet_sync.count_outside", &[("count", &count(proposal.outside_tree))])} }
                }
            }
            if !proposal.remote_unmatched.is_empty() {
                h4 { class: "geneanet-sync-subtitle", {i18n.t("geneanet_sync.remote_unmatched")} }
                p { class: "settings-card-desc", {i18n.t("geneanet_sync.remote_unmatched_desc")} }
                for person in proposal.remote_unmatched.clone() {
                    RemoteUnmatched { key: "{person.label}{person.key:?}", tree_id: tools.tree_id, person, matches, labels: labels.clone() }
                }
            }
            if !proposal.local_unmatched.is_empty() {
                h4 { class: "geneanet-sync-subtitle", {i18n.t("geneanet_sync.local_unmatched")} }
                p { class: "settings-card-desc", {i18n.t("geneanet_sync.local_unmatched_desc")} }
                label { class: "settings-check",
                    input {
                        r#type: "checkbox",
                        checked: !local_ids.is_empty() && local_ids.iter().all(|id| local_only().contains(id)),
                        onchange: move |event: FormEvent| {
                            let mut set = local_only.write();
                            if event.checked() { set.extend(every_local.iter().copied()); } else { set.clear(); }
                        },
                    }
                    span { class: "settings-check-label", {i18n.t("geneanet_sync.keep_all_local")} }
                }
                for person in proposal.local_unmatched.clone() {
                    if let Some(id) = person.person_id.map(|id| id.uuid()) {
                        label { class: "settings-check", key: "{id}",
                            input {
                                r#type: "checkbox",
                                checked: local_only().contains(&id),
                                onchange: move |event: FormEvent| {
                                    let mut set = local_only.write();
                                    if event.checked() { set.insert(id); } else { set.remove(&id); }
                                },
                            }
                            span { class: "settings-check-label",
                                {i18n.t_args("geneanet_sync.keep_local", &[("person", &person.label)])}
                            }
                        }
                    }
                }
            }
            div { class: "geneanet-sync-actions",
                BusyButton {
                    label: i18n.t("geneanet_sync.confirm_link"),
                    busy: working(),
                    disabled: false,
                    onclick: confirm,
                }
            }
        }
    }
}

/// An export person left unmatched: created in OxidGene, unless matched
/// by hand to a person of the tree.
#[component]
fn RemoteUnmatched(
    tree_id: Uuid,
    person: GeneanetUnmatched,
    matches: Signal<HashMap<String, Uuid>>,
    labels: HashMap<Uuid, String>,
) -> Element {
    let i18n = use_i18n();
    let mut matches = matches;
    // A person GeneWeb names by no key (`? ?`) is matched by key only: it
    // can only be created.
    let Some(key) = person.key.clone() else {
        return rsx! {
            div { class: "geneanet-sync-unmatched",
                div { class: "geneanet-sync-unmatched-label",
                    strong { "{person.label}" }
                    span { class: "text-muted", {i18n.t("geneanet_sync.create_in_oxidgene")} }
                }
            }
        };
    };
    let chosen = matches.read().get(&key).copied();
    let selected = chosen.map(|id| {
        let label = labels
            .get(&id)
            .cloned()
            .unwrap_or_else(|| i18n.t("geneanet_sync.matched_by_hand"));
        rsx! { span { "{label}" } }
    });
    rsx! {
        div { class: "geneanet-sync-unmatched",
            div { class: "geneanet-sync-unmatched-label",
                strong { "{person.label}" }
                span { class: "text-muted",
                    if chosen.is_some() { {i18n.t("geneanet_sync.matched_by_hand")} } else { {i18n.t("geneanet_sync.create_in_oxidgene")} }
                }
            }
            PersonPicker {
                tree_id,
                selected,
                search_placeholder: i18n.t("geneanet_sync.match_search"),
                change_label: i18n.t("geneanet_sync.match_by_hand"),
                clear_label: i18n.t("geneanet_sync.create_in_oxidgene"),
                empty_label: String::new(),
                on_change: move |picked: Option<Uuid>| {
                    let mut all = matches.write();
                    match picked {
                        Some(id) => { all.insert(key.clone(), id); }
                        None => { all.remove(&key); }
                    }
                },
            }
        }
    }
}

/// The reader's choice on one record.
#[derive(Clone, Default, PartialEq)]
struct Choice {
    side: Option<GeneanetSide>,
    postpone: bool,
    fields: BTreeMap<String, GeneanetSide>,
}

impl Choice {
    /// Whether it settles `record`.
    fn settles(&self, record: &GeneanetReviewRecord) -> bool {
        if self.postpone || self.side.is_some() {
            return true;
        }
        let conflicts: Vec<&str> = record
            .lines
            .iter()
            .filter(|line| line.kind == GeneanetChangeKind::Conflict)
            .map(|line| line.path.as_str())
            .collect();
        !conflicts.is_empty() && conflicts.iter().all(|path| self.fields.contains_key(*path))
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
    /// The filter a review opens on: the first that lists a record.
    fn first_listing(records: &[GeneanetReviewRecord]) -> Self {
        [Self::Conflicts, Self::ToOxidgene, Self::ToGeneanet]
            .into_iter()
            .find(|filter| records.iter().any(|record| filter.shows(record)))
            .unwrap_or(Self::Conflicts)
    }

    fn shows(self, record: &GeneanetReviewRecord) -> bool {
        match self {
            Self::Conflicts => record.needs_choice,
            Self::ToOxidgene => record.to_oxidgene,
            Self::ToGeneanet => record.to_geneanet,
        }
    }
}

/// The review: the records under three filters, each record's lines and
/// choices, the media changes, and Apply (docs/ui-settings.md §10b).
#[component]
fn ReviewCard(tools: Tools, review: GeneanetReview, on_changed: EventHandler<()>) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let opening = Filter::first_listing(&review.records);
    let mut filter = use_signal(move || opening);
    let mut choices = use_signal(HashMap::<String, Choice>::new);
    let media_choices = MediaChoices {
        postponed: use_signal(HashSet::new),
        send: use_signal(HashSet::new),
        delete: use_signal(HashSet::new),
    };
    let mut working = use_signal(|| false);
    let records = review.records.clone();
    let count = |f: Filter| records.iter().filter(|r| f.shows(r)).count().to_string();
    let settled = records
        .iter()
        .filter(|r| r.needs_choice)
        .all(|r| choices.read().get(&r.id).is_some_and(|c| c.settles(r)));
    let shown: Vec<GeneanetReviewRecord> = records
        .iter()
        .filter(|r| filter().shows(r))
        .cloned()
        .collect();
    let shown_ids: Vec<String> = shown.iter().map(|r| r.id.clone()).collect();
    let mut keep_all = move |side: GeneanetSide| {
        let mut all = choices.write();
        for id in &shown_ids {
            all.entry(id.clone()).or_default().side = Some(side);
        }
    };
    let mut keep_all_geneanet = keep_all.clone();
    let tools_apply = tools.clone();
    let apply = move |_| {
        let body = apply_body(&choices(), &media_choices.picked());
        working.set(true);
        spawn(apply_review(
            api.clone(),
            tools_apply.clone(),
            i18n,
            body,
            on_changed,
            working,
        ));
    };
    let replaceable = replaceable(&review);
    let tools_replace = tools.clone();
    let tabs = [
        (Filter::Conflicts, "geneanet_sync.filter_conflicts"),
        (Filter::ToOxidgene, "geneanet_sync.filter_to_oxidgene"),
        (Filter::ToGeneanet, "geneanet_sync.filter_to_geneanet"),
    ];
    rsx! {
        div { class: "settings-card geneanet-sync-review",
            h3 { class: "settings-card-title", {i18n.t("geneanet_sync.review_title")} }
            if records.is_empty() && review.media.is_empty() && review.orphan_deposits.is_empty() {
                p { class: "settings-card-desc", {i18n.t("geneanet_sync.review_empty")} }
            }
            ReadSummary { read: review.read.clone() }
            div { class: "geneanet-sync-filters", role: "tablist",
                for (tab, key) in tabs {
                    button {
                        class: if filter() == tab { "btn btn-sm btn-primary" } else { "btn btn-sm btn-outline" },
                        r#type: "button",
                        role: "tab",
                        aria_selected: filter() == tab,
                        onclick: move |_| filter.set(tab),
                        {i18n.t_args(key, &[("count", &count(tab))])}
                    }
                }
            }
            if !shown.is_empty() {
                div { class: "geneanet-sync-actions",
                    button { class: "btn btn-sm btn-outline", r#type: "button",
                        onclick: move |_| keep_all(GeneanetSide::Oxidgene),
                        {i18n.t("geneanet_sync.keep_oxidgene_all")}
                    }
                    button { class: "btn btn-sm btn-outline", r#type: "button",
                        onclick: move |_| keep_all_geneanet(GeneanetSide::Geneanet),
                        {i18n.t("geneanet_sync.keep_geneanet_all")}
                    }
                }
            }
            for record in shown {
                RecordReview { key: "{record.id}", record, choices }
            }
            if !review.media.is_empty() {
                h4 { class: "geneanet-sync-subtitle", {i18n.t("geneanet_sync.media_title")} }
                for change in review.media.clone() {
                    MediaReview { key: "{change.id}", change, postponed: media_choices.postponed }
                }
            }
            if !review.orphan_deposits.is_empty() {
                OrphanDeposits { deposits: review.orphan_deposits.clone(), chosen: media_choices.delete }
            }
            if !review.unsent_media.is_empty() {
                UnsentMedia { media: review.unsent_media.clone(), chosen: media_choices.send }
            }
            if review.indexed_records > 0 {
                p { class: "settings-card-desc",
                    {i18n.t_args("geneanet_sync.indexed_records", &[("count", &review.indexed_records.to_string())])}
                }
            }
            div { class: "geneanet-sync-actions",
                BusyButton {
                    label: i18n.t("geneanet_sync.apply"),
                    busy: working(),
                    disabled: !settled,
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

/// Whether `review` lists nothing for OxidGene: the Geneanet tree can then
/// be replaced without losing a change of Geneanet's (docs/geneanet-sync.md
/// §9.2).
fn replaceable(review: &GeneanetReview) -> bool {
    review.media.is_empty()
        && review.read.not_found.is_empty()
        && review
            .records
            .iter()
            .all(|r| !r.needs_choice && !r.to_oxidgene)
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

/// A GeneWeb key (`n|p|oc`) as a reader names the person: first name,
/// surname, and the occurrence when not zero.
fn key_label(key: &str) -> String {
    let mut parts = key.split('|');
    let (n, p, oc) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    match oc {
        "" | "0" => format!("{p} {n}"),
        oc => format!("{p} {n} ({oc})"),
    }
}

/// A step's primary button, which shows a spinner and takes no click while
/// its request runs: the link and Apply write the whole tree at once.
#[component]
fn BusyButton(label: String, busy: bool, disabled: bool, onclick: EventHandler<()>) -> Element {
    rsx! {
        button {
            class: "btn btn-primary",
            r#type: "button",
            disabled: busy || disabled,
            "aria-busy": busy,
            onclick: move |_| onclick.call(()),
            if busy {
                span { class: "btn-spinner" }
            }
            "{label}"
        }
    }
}

/// What Apply sends.
fn apply_body(choices: &HashMap<String, Choice>, media: &PickedMedia) -> GeneanetApply {
    GeneanetApply {
        resolutions: choices
            .iter()
            .map(|(record, choice)| GeneanetResolution {
                record: record.clone(),
                postpone: choice.postpone,
                side: choice.side,
                fields: choice
                    .fields
                    .iter()
                    .map(|(path, side)| GeneanetFieldChoice {
                        path: path.clone(),
                        side: *side,
                    })
                    .collect(),
            })
            .collect(),
        postponed_media: media.postponed.iter().cloned().collect(),
        send_media: media.send.iter().copied().collect(),
        delete_deposits: media.delete.iter().cloned().collect(),
    }
}

/// The reader's choices on the review's media.
#[derive(Clone, Copy)]
struct MediaChoices {
    /// Geneanet's changes left out of this sync.
    postponed: Signal<HashSet<String>>,
    /// The media to send to Geneanet.
    send: Signal<HashSet<Id>>,
    /// The deposits to delete on Geneanet.
    delete: Signal<HashSet<String>>,
}

impl MediaChoices {
    fn picked(&self) -> PickedMedia {
        PickedMedia {
            postponed: (self.postponed)(),
            send: (self.send)(),
            delete: (self.delete)(),
        }
    }
}

/// The choices of [`MediaChoices`] as Apply sends them.
#[derive(Default)]
struct PickedMedia {
    postponed: HashSet<String>,
    send: HashSet<Id>,
    delete: HashSet<String>,
}

/// Adds `value` to `set`, or takes it out.
fn toggle<T: Eq + std::hash::Hash + 'static>(mut set: Signal<HashSet<T>>, value: T) {
    let mut set = set.write();
    if !set.remove(&value) {
        set.insert(value);
    }
}

/// The deposits whose medium was deleted in OxidGene: each deleted on
/// Geneanet only when ticked (docs/geneanet-sync.md §10.3).
#[component]
fn OrphanDeposits(
    deposits: Vec<GeneanetOrphanDeposit>,
    chosen: Signal<HashSet<String>>,
) -> Element {
    let i18n = use_i18n();
    rsx! {
        h4 { class: "geneanet-sync-subtitle", {i18n.t("geneanet_sync.orphans_title")} }
        p { class: "settings-card-desc", {i18n.t("geneanet_sync.orphans_desc")} }
        ul { class: "geneanet-sync-picks",
            for deposit in deposits {
                li { key: "{deposit.id}",
                    label {
                        input {
                            r#type: "checkbox",
                            checked: chosen.read().contains(&deposit.id),
                            onchange: {
                                let id = deposit.id.clone();
                                move |_| toggle(chosen, id.clone())
                            },
                        }
                        span { {deposit.title.clone().unwrap_or_else(|| i18n.t("geneanet_sync.untitled"))} }
                    }
                }
            }
        }
    }
}

/// The media Geneanet does not hold: none is sent unless ticked, and each
/// is sent private (docs/geneanet-sync.md §10.3).
#[component]
fn UnsentMedia(media: Vec<GeneanetUnsentMedium>, chosen: Signal<HashSet<Id>>) -> Element {
    let i18n = use_i18n();
    let mut chosen_all = chosen;
    let mut chosen_none = chosen;
    let all: HashSet<Id> = media.iter().map(|medium| medium.media_id).collect();
    let count = media.len().to_string();
    let picked = chosen.read().len().to_string();
    rsx! {
        h4 { class: "geneanet-sync-subtitle",
            {i18n.t_args("geneanet_sync.unsent_title", &[("count", &count), ("picked", &picked)])}
        }
        p { class: "settings-card-desc", {i18n.t("geneanet_sync.unsent_desc")} }
        div { class: "geneanet-sync-actions",
            button {
                class: "btn btn-sm btn-outline",
                r#type: "button",
                onclick: move |_| chosen_all.set(all.clone()),
                {i18n.t("geneanet_sync.pick_all")}
            }
            button {
                class: "btn btn-sm btn-outline",
                r#type: "button",
                onclick: move |_| chosen_none.set(HashSet::new()),
                {i18n.t("geneanet_sync.pick_none")}
            }
        }
        ul { class: "geneanet-sync-picks",
            for medium in media {
                li { key: "{medium.media_id}",
                    label {
                        input {
                            r#type: "checkbox",
                            checked: chosen.read().contains(&medium.media_id),
                            onchange: move |_| toggle(chosen, medium.media_id),
                        }
                        span { "{medium.title}" }
                        span { class: "text-muted", {medium.persons.join(", ")} }
                        if medium.pages > 1 {
                            span { class: "text-muted",
                                {i18n.t_args("geneanet_sync.unsent_pages", &[("count", &medium.pages.to_string())])}
                            }
                        }
                    }
                }
            }
        }
    }
}

/// One record of the review: its name, what became of it, its lines, and
/// its choices.
#[component]
fn RecordReview(record: GeneanetReviewRecord, choices: Signal<HashMap<String, Choice>>) -> Element {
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
    let (id_side, id_postpone) = (id.clone(), id.clone());
    let mut set_side = move |side: GeneanetSide| {
        let mut all = choices.write();
        let entry = all.entry(id_side.clone()).or_default();
        entry.side = (entry.side != Some(side)).then_some(side);
        entry.postpone = false;
    };
    let mut set_side_geneanet = set_side.clone();
    let class = if record.needs_choice {
        "geneanet-sync-record geneanet-sync-record-choice"
    } else {
        "geneanet-sync-record"
    };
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
            div { class: "geneanet-sync-actions",
                button {
                    class: if choice.side == Some(GeneanetSide::Oxidgene) { "btn btn-sm btn-primary" } else { "btn btn-sm btn-outline" },
                    r#type: "button",
                    onclick: move |_| set_side(GeneanetSide::Oxidgene),
                    {i18n.t("geneanet_sync.keep_oxidgene")}
                }
                button {
                    class: if choice.side == Some(GeneanetSide::Geneanet) { "btn btn-sm btn-primary" } else { "btn btn-sm btn-outline" },
                    r#type: "button",
                    onclick: move |_| set_side_geneanet(GeneanetSide::Geneanet),
                    {i18n.t("geneanet_sync.keep_geneanet")}
                }
                button {
                    class: if choice.postpone { "btn btn-sm btn-primary" } else { "btn btn-sm btn-outline" },
                    r#type: "button",
                    onclick: move |_| {
                        let mut all = choices.write();
                        let entry = all.entry(id_postpone.clone()).or_default();
                        entry.postpone = !entry.postpone;
                    },
                    {i18n.t("geneanet_sync.postpone")}
                }
            }
        }
    }
}

/// One changed field or element: its three values, and for a conflict
/// the side it keeps.
#[component]
fn LineReview(
    record: String,
    line: crate::api::GeneanetReviewLine,
    choices: Signal<HashMap<String, Choice>>,
) -> Element {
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
            td { {field_label(&i18n, &line.field)} }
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
    let mut name = i18n.t(crate::utils::event_type_label_key(event.event_type));
    if let Some(description) = &event.description {
        name = format!("{name} ({description})");
    }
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

/// One media change, which the reader may postpone.
#[component]
fn MediaReview(change: GeneanetMediaChange, postponed: Signal<HashSet<String>>) -> Element {
    let i18n = use_i18n();
    let mut postponed = postponed;
    let id = change.id.clone();
    let what = i18n.t(media_key(change.kind));
    let about = [change.title.clone(), change.person.clone()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" — ");
    rsx! {
        label { class: "settings-check",
            input {
                r#type: "checkbox",
                checked: postponed.read().contains(&id),
                onchange: move |event: FormEvent| {
                    let mut all = postponed.write();
                    if event.checked() { all.insert(id.clone()); } else { all.remove(&id); }
                },
            }
            span { class: "settings-check-label", "{what} {about} · " {i18n.t("geneanet_sync.postpone")} }
        }
    }
}

/// What Apply did: on each side, and what Geneanet's side could not take.
#[component]
fn ReceiptCard(tools: Tools, receipt: GeneanetReceipt) -> Element {
    let i18n = use_i18n();
    let lines = [
        (
            "geneanet_sync.receipt_persons_created",
            receipt.persons_created,
        ),
        (
            "geneanet_sync.receipt_persons_changed",
            receipt.persons_changed,
        ),
        (
            "geneanet_sync.receipt_persons_deleted",
            receipt.persons_deleted,
        ),
        (
            "geneanet_sync.receipt_families_created",
            receipt.families_created,
        ),
        (
            "geneanet_sync.receipt_families_changed",
            receipt.families_changed,
        ),
        (
            "geneanet_sync.receipt_families_deleted",
            receipt.families_deleted,
        ),
        ("geneanet_sync.receipt_media", receipt.media_changes),
        ("geneanet_sync.receipt_waiting", receipt.waiting),
        ("geneanet_sync.receipt_postponed", receipt.postponed),
    ];
    rsx! {
        div { class: "settings-card",
            h3 { class: "settings-card-title", {i18n.t("geneanet_sync.receipt_title")} }
            ul { class: "geneanet-sync-counts",
                for (key, count) in lines.into_iter().filter(|(_, n)| *n > 0) {
                    li { {i18n.t_args(key, &[("count", &count.to_string())])} }
                }
            }
            if !receipt.warnings.is_empty() {
                h4 { class: "geneanet-sync-subtitle", {i18n.t("geneanet_sync.receipt_warnings")} }
                ul { class: "geneanet-sync-warnings",
                    for warning in receipt.warnings.clone() {
                        li { "{warning}" }
                    }
                }
            }
            button {
                class: "btn btn-primary",
                r#type: "button",
                onclick: move |_| { let mut view = tools.view; view.set(View::Status); },
                {i18n.t("common.close")}
            }
        }
    }
}

/// A record the writes left waiting, and why, in a line.
fn refusal_line(i18n: &I18n, refusal: &GeneanetRefusal) -> String {
    let why = match (refusal.reason, refusal.message.as_deref()) {
        (GeneanetRefusalReason::Geneanet, Some(message)) => {
            i18n.t_args("geneanet_sync.refused_by_geneanet", &[("message", message)])
        }
        (GeneanetRefusalReason::Geneanet, None) => i18n.t("geneanet_sync.refused_without_reason"),
        (GeneanetRefusalReason::NotOnGeneanet, _) => {
            i18n.t("geneanet_sync.refused_not_on_geneanet")
        }
        (GeneanetRefusalReason::SpousesChanged, _) => {
            i18n.t("geneanet_sync.refused_spouses_changed")
        }
        (GeneanetRefusalReason::FamiliesRemain, _) => {
            i18n.t("geneanet_sync.refused_families_remain")
        }
        (GeneanetRefusalReason::OneSpouse, _) => i18n.t("geneanet_sync.refused_one_spouse"),
    };
    format!("{} — {why}", refusal.label)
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
    use crate::api::{GeneanetRecordKind, GeneanetReviewLine};

    fn record(needs_choice: bool, kinds: &[GeneanetChangeKind]) -> GeneanetReviewRecord {
        GeneanetReviewRecord {
            id: "p:a".to_owned(),
            kind: GeneanetRecordKind::Person,
            change: GeneanetRecordChange::Changed,
            label: "Person A".to_owned(),
            entity_id: None,
            needs_choice,
            to_oxidgene: kinds.contains(&GeneanetChangeKind::ToOxidgene),
            to_geneanet: kinds.contains(&GeneanetChangeKind::ToGeneanet),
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
                })
                .collect(),
        }
    }

    #[test]
    fn a_conflict_is_settled_by_a_side_a_postponement_or_every_line() {
        let record = record(
            true,
            &[GeneanetChangeKind::Conflict, GeneanetChangeKind::Conflict],
        );
        let mut choice = Choice::default();
        assert!(!choice.settles(&record));
        choice
            .fields
            .insert("field0".to_owned(), GeneanetSide::Geneanet);
        assert!(!choice.settles(&record));
        choice
            .fields
            .insert("field1".to_owned(), GeneanetSide::Oxidgene);
        assert!(choice.settles(&record));
        assert!(
            Choice {
                postpone: true,
                ..Choice::default()
            }
            .settles(&record)
        );
        assert!(
            Choice {
                side: Some(GeneanetSide::Oxidgene),
                ..Choice::default()
            }
            .settles(&record)
        );
    }

    #[test]
    fn the_filters_list_conflicts_and_each_direction() {
        let both = record(
            false,
            &[
                GeneanetChangeKind::ToOxidgene,
                GeneanetChangeKind::ToGeneanet,
            ],
        );
        assert!(!Filter::Conflicts.shows(&both));
        assert!(Filter::ToOxidgene.shows(&both) && Filter::ToGeneanet.shows(&both));
        assert!(Filter::Conflicts.shows(&record(true, &[GeneanetChangeKind::Conflict])));
    }

    #[test]
    fn apply_sends_every_choice_and_postponed_medium() {
        let mut choices = HashMap::new();
        choices.insert(
            "p:a".to_owned(),
            Choice {
                fields: BTreeMap::from([("notes".to_owned(), GeneanetSide::Geneanet)]),
                ..Choice::default()
            },
        );
        let body = apply_body(
            &choices,
            &PickedMedia {
                postponed: HashSet::from(["m:d1".to_owned()]),
                delete: HashSet::from(["m:o5".to_owned()]),
                ..PickedMedia::default()
            },
        );
        assert_eq!(body.resolutions[0].fields[0].path, "notes");
        assert_eq!(body.postponed_media, ["m:d1"]);
        assert_eq!(body.delete_deposits, ["m:o5"]);
        assert!(body.send_media.is_empty());
    }
}
