//! Tree Settings → Geneanet (docs/ui-settings.md §10b): linking the tree to
//! the user's own Geneanet tree, synchronising it, and the review of a
//! sync. Desktop only: the section needs the Geneanet window the desktop
//! injects ([`crate::geneanet`]), and the web build offers neither the item
//! nor the section.
//!
//! A link and a sync are conversations with the server: each step's
//! requests run in the window, and their answers go back to the server,
//! which says what to send next ([`converse`]).

use std::collections::{HashMap, HashSet};

use dioxus::prelude::*;
use futures_channel::mpsc::{UnboundedReceiver, unbounded};
use uuid::Uuid;

use crate::api::{
    ApiClient, GeneanetAnswer, GeneanetAnswers, GeneanetApply, GeneanetLinkChoices,
    GeneanetLinkProposal, GeneanetLinkStart, GeneanetManualMatch, GeneanetReceipt, GeneanetRefusal,
    GeneanetRefusalReason, GeneanetRequest, GeneanetRequestKind, GeneanetReview, GeneanetStatus,
    GeneanetStep, GeneanetSyncFailure, GeneanetSyncPhase, GeneanetUnmatched,
};
use crate::components::clamp;
use crate::components::confirm_dialog::ConfirmDialog;
use crate::components::person_picker::PersonPicker;
use crate::geneanet::{
    GeneanetBridge, GeneanetFailure, SyncWindowEvent, TreePage, WindowStrings, use_geneanet_bridge,
};
use crate::i18n::{I18n, use_i18n};
use crate::pages::app_settings::YesNoOption;

mod replacement;
mod review;

use replacement::{Confirmation, Question, Replaced, ReplacedCard};
use review::ReviewCard;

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
    /// The Geneanet tree replaced.
    Replaced(Replaced),
}

/// Where a link or a sync stands while the window reads.
#[derive(Clone, PartialEq)]
struct Progress {
    phase: GeneanetSyncPhase,
    done: u32,
    total: u32,
    /// What a replacement does, a message key, instead of the phase.
    doing: Option<&'static str>,
}

#[component]
pub(crate) fn GeneanetSection(tree_id: Uuid) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    let bridge = use_geneanet_bridge();
    let view = use_signal(|| View::Status);
    let progress = use_signal(|| None::<Progress>);
    let running = use_signal(|| false);
    let applying = use_signal(|| false);
    let question = use_signal(|| None::<Question>);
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
        section: dioxus::core::current_scope_id(),
        tree_id,
        bridge,
        view,
        progress,
        running,
        applying,
        question,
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
            Confirmation { tools: tools.clone() }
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
                    ReceiptCard { tools: tools.clone(), receipt, on_changed: move |_| *refresh.write() += 1 }
                },
                View::Replaced(done) => rsx! {
                    ReplacedCard { tools: tools.clone(), done }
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
    /// The section's scope, which outlives its screens ([`spawn_in`]).
    section: ScopeId,
    tree_id: Uuid,
    bridge: GeneanetBridge,
    view: Signal<View>,
    progress: Signal<Option<Progress>>,
    /// A link or a sync runs, from the click to its end: the window opening
    /// and the sign-in included, before any progress is known.
    running: Signal<bool>,
    /// A review is being applied, before its receipt.
    applying: Signal<bool>,
    /// The confirmation a replacement waits for.
    question: Signal<Option<Question>>,
    error: Signal<Option<String>>,
    /// The status last known ([`GeneanetSection`]).
    status: Signal<Option<GeneanetStatus>>,
}

/// Runs `task` as `scope`'s own. A task spawned by a screen stops with it:
/// one that changes the screen and goes on, as Apply does with its receipt
/// before it writes on Geneanet, belongs to the section.
fn spawn_in(scope: ScopeId, task: impl Future<Output = ()> + 'static) {
    dioxus::core::Runtime::current().in_scope(scope, || {
        spawn(task);
    });
}

impl PartialEq for Tools {
    fn eq(&self, other: &Self) -> bool {
        self.tree_id == other.tree_id
    }
}

/// The line saying what the window reads.
fn progress_line(i18n: &I18n, progress: &Progress) -> String {
    if let Some(key) = progress.doing {
        return i18n.t(key);
    }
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
        GeneanetSyncPhase::Media if progress.done > 0 => {
            i18n.t_args("geneanet_sync.reading_collection_done", &[("done", &done)])
        }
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
        replacing: i18n.t("geneanet_sync.replacing_title"),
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
            SyncWindowEvent::Opened | SyncWindowEvent::Collecting | SyncWindowEvent::Answer(_) => {}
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
            doing: None,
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

/// How long the window has to answer one request. Past it the conversation
/// ends rather than wait for ever: a request the page lost, moving to
/// another, or Geneanet never answered has no other end. A write sent and
/// not answered may have been taken: it stays chosen, and the next sync
/// reads what became of it.
const fn answer_limit_ms(kind: GeneanetRequestKind) -> u32 {
    match kind {
        // An upload carries every page of a document.
        GeneanetRequestKind::Media => 600_000,
        // A page's image, however large it is.
        GeneanetRequestKind::Fetch => 300_000,
        _ => 90_000,
    }
}

/// How long the media collection may read nothing more before it is asked
/// again.
const COLLECTION_SILENCE_MS: u32 = 60_000;

/// The pauses before the media collection is asked again, after a read that
/// failed or never ended. They are the application's for [`PACE_MS`]'s reason.
const COLLECTION_PAUSES_MS: [u32; 4] = [1_000, 3_000, 9_000, 27_000];

/// Runs the media collection, `send` handing it to the window: asked again,
/// it goes on from what it read. `on_read` is told how many reads were done.
async fn collect(
    rx: &mut UnboundedReceiver<SyncWindowEvent>,
    send: impl Fn(),
    on_read: impl Fn(u32),
    silence_ms: u32,
    pauses_ms: &[u32],
) -> Result<GeneanetAnswer, &'static str> {
    let mut pauses = pauses_ms.iter();
    loop {
        send();
        let answer = collected(rx, &on_read, silence_ms).await;
        let missed = match &answer {
            Ok(answer) => answer.error.is_some(),
            Err(key) => *key == "geneanet_sync.failure_timeout",
        };
        let Some(pause) = pauses.next().filter(|_| missed) else {
            return answer;
        };
        tracing::info!("the media collection of a Geneanet sync is asked again");
        crate::utils::sleep_ms(*pause).await;
    }
}

/// The media collection's answer, `silence_ms` at most after its last read.
async fn collected(
    rx: &mut UnboundedReceiver<SyncWindowEvent>,
    on_read: impl Fn(u32),
    silence_ms: u32,
) -> Result<GeneanetAnswer, &'static str> {
    let mut reads = 0;
    loop {
        match within(next_said(rx), silence_ms).await? {
            Some(answer) => return Ok(answer),
            None => {
                reads += 1;
                on_read(reads);
            }
        }
    }
}

/// Runs one step's requests: the media collection alone, media in one go,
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
    let (collections, bulk): (Vec<_>, Vec<_>) = bulk
        .into_iter()
        .partition(|request| request.kind == GeneanetRequestKind::MediaCollection);
    for request in collections {
        let send = || tools.bridge.run_sync(vec![request.clone()]);
        let progress = tools.progress;
        let on_read = move |reads| {
            if let Some(progress) = progress.write_unchecked().as_mut() {
                progress.done = reads;
            }
        };
        let answer = collect(
            rx,
            send,
            on_read,
            COLLECTION_SILENCE_MS,
            &COLLECTION_PAUSES_MS,
        );
        answers.push(answer.await?);
    }
    if !bulk.is_empty() {
        tools.bridge.run_sync(bulk);
    }
    for request in paced {
        crate::utils::sleep_ms(PACE_MS).await;
        let (id, limit) = (request.id, answer_limit_ms(request.kind));
        tools.bridge.run_sync(vec![request]);
        while !answers
            .iter()
            .any(|answer: &GeneanetAnswer| answer.id == id)
        {
            answers.push(answer_within(rx, limit).await?);
        }
    }
    while answers.len() < wanted {
        answers.push(answer_within(rx, answer_limit_ms(GeneanetRequestKind::Fetch)).await?);
    }
    Ok(answers)
}

/// The window's next answer, waited for `limit_ms` at most.
async fn answer_within(
    rx: &mut UnboundedReceiver<SyncWindowEvent>,
    limit_ms: u32,
) -> Result<GeneanetAnswer, &'static str> {
    within(next_answer(rx), limit_ms).await
}

/// What `answer` gives, waited for `limit_ms` at most.
async fn within<T>(
    answer: impl Future<Output = Result<T, &'static str>>,
    limit_ms: u32,
) -> Result<T, &'static str> {
    use futures_util::future::{Either, select};
    let answer = std::pin::pin!(answer);
    let limit = std::pin::pin!(crate::utils::sleep_ms(limit_ms));
    match select(answer, limit).await {
        Either::Left((answer, _)) => answer,
        Either::Right(_) => {
            tracing::warn!(limit_ms, "the Geneanet window did not answer a request");
            Err("geneanet_sync.failure_timeout")
        }
    }
}

/// The window's next answer; the error is a message key.
async fn next_answer(
    rx: &mut UnboundedReceiver<SyncWindowEvent>,
) -> Result<GeneanetAnswer, &'static str> {
    loop {
        if let Some(answer) = next_said(rx).await? {
            return Ok(answer);
        }
    }
}

/// The window's next answer, or `None` for a read of its media collection.
async fn next_said(
    rx: &mut UnboundedReceiver<SyncWindowEvent>,
) -> Result<Option<GeneanetAnswer>, &'static str> {
    loop {
        match crate::geneanet::next_from_window(rx).await {
            Some(SyncWindowEvent::Answer(answer)) => return Ok(Some(answer)),
            Some(SyncWindowEvent::Collecting) => return Ok(None),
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

/// Whether the failure `key` words is the account's: Geneanet refused the
/// sign-in kept, or it is another account's. Kept, it would fail every
/// later conversation the same way: the next one signs in afresh.
fn needs_sign_in(key: &str) -> bool {
    [
        GeneanetSyncFailure::SignedOut,
        GeneanetSyncFailure::WrongTree,
        GeneanetSyncFailure::LinkedElsewhere,
    ]
    .into_iter()
    .any(|failure| failure_key(failure) == key)
}

/// Ends a conversation: the window is parked, hidden with its session for
/// the next link or sync, or signed out ([`needs_sign_in`]), the progress line goes, and a failure is said.
/// A window refused to it ([`GeneanetFailure::AlreadyOpen`]) is another
/// conversation's or the import's, which it leaves alone.
fn finish(tools: &Tools, i18n: &I18n, outcome: Result<(), &'static str>) {
    let (mut progress, mut error, mut running) = (tools.progress, tools.error, tools.running);
    match outcome {
        Err(key) if key == GeneanetFailure::AlreadyOpen.i18n_key() => {}
        Err(key) if needs_sign_in(key) => tools.bridge.sign_out(),
        _ => tools.bridge.park_sync(),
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
) {
    let (mut view, mut error, mut applying) = (tools.view, tools.error, tools.applying);
    applying.set(true);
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
            applying.set(false);
            view.set(View::Receipt(receipt));
            on_changed.call(());
            if let Some(base) = writes {
                write_waiting(api.clone(), tools.clone(), i18n, base).await;
            }
            return;
        }
        Err(_) => error.set(Some(i18n.t("geneanet_sync.failure_server"))),
    }
    applying.set(false);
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
                div { class: "geneanet-sync-actions",
                    BusyButton {
                        label: i18n.t("geneanet_sync.link"),
                        busy: running,
                        disabled: busy,
                        onclick: move |()| { spawn(link(api.clone(), tools.clone(), i18n)); },
                    }
                    SignOutButton { disabled: busy }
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
    let api_outside = api.clone();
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
            YesNoOption {
                label: i18n.t("geneanet_sync.outside_tree"),
                hint: i18n.t("geneanet_sync.outside_tree_hint"),
                value: status.outside_tree,
                on_change: move |enabled| {
                    let api = api_outside.clone();
                    spawn(async move {
                        if api.set_geneanet_outside_tree(tree_id, enabled).await.is_ok() {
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
                if !status.record_writes {
                    ReplaceButton { tools: tools_replace, disabled: busy, on_changed }
                }
                UnlinkButton { tree_id, disabled: busy, on_changed }
            }
        }
    }
}

/// "Replace my Geneanet tree" ([`replacement::replace`]), which asks for a
/// confirmation once it knows what it replaces.
#[component]
fn ReplaceButton(tools: Tools, disabled: bool, on_changed: EventHandler<()>) -> Element {
    let i18n = use_i18n();
    let api = use_context::<ApiClient>();
    rsx! {
        button {
            class: "btn btn-outline btn-danger-outline",
            r#type: "button",
            disabled,
            onclick: move |_| {
                let task = replacement::replace(api.clone(), tools.clone(), i18n, None, on_changed);
                spawn_in(tools.section, task);
            },
            {i18n.t("geneanet_sync.replace")}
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
    let folder = tools.bridge.kept_folder();
    let (tools_link, tools_page, tools_resume) = (tools.clone(), tools.clone(), tools.clone());
    let (api_link, api_resume) = (api.clone(), api.clone());
    let tree_id = tools.tree_id;
    let cancel = move |_| {
        let api = api.clone();
        let (mut status, mut error) = (tools.status, tools.error);
        spawn(async move {
            match api.cancel_geneanet_push(tree_id).await {
                Ok(read) => {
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
            p { class: "settings-card-desc", {i18n.t_args("geneanet_sync.replacing_desc", &[("date", &date), ("folder", &folder)])} }
            div { class: "geneanet-sync-actions",
                BusyButton {
                    label: i18n.t("geneanet_sync.relink"),
                    busy: running,
                    disabled: busy,
                    onclick: move |()| {
                        let task = replacement::resume(api_resume.clone(), tools_resume.clone(), i18n);
                        spawn_in(tools_resume.section, task);
                    },
                }
                button {
                    class: "btn btn-outline",
                    r#type: "button",
                    disabled: busy,
                    onclick: move |_| { spawn(link(api_link.clone(), tools_link.clone(), i18n)); },
                    {i18n.t("geneanet_sync.relink_file")}
                }
                button {
                    class: "btn btn-outline",
                    r#type: "button",
                    disabled: busy,
                    onclick: move |_| tools_page.bridge.open_page(window_strings(&i18n), TreePage::Replace),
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

/// Signs out of Geneanet: deletes the sign-in the window keeps, so that the
/// next opening asks for one, to another account for instance.
#[component]
fn SignOutButton(disabled: bool) -> Element {
    let i18n = use_i18n();
    let bridge = use_geneanet_bridge();
    let mut done = use_signal(|| false);
    rsx! {
        button {
            class: "btn btn-outline",
            r#type: "button",
            disabled,
            onclick: move |_| {
                if let Some(bridge) = &bridge {
                    bridge.sign_out();
                    done.set(true);
                }
            },
            {i18n.t("geneanet_sync.sign_out")}
        }
        if done() {
            span { class: "settings-card-desc", role: "status", {i18n.t("geneanet_sync.signed_out")} }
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
                                // The sign-in to Geneanet goes with the link.
                                if let Some(bridge) = &bridge {
                                    bridge.sign_out();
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

/// What Apply did: on each side, and what Geneanet's side could not take.
#[component]
fn ReceiptCard(tools: Tools, receipt: GeneanetReceipt, on_changed: EventHandler<()>) -> Element {
    let i18n = use_i18n();
    // Record by record, what waits is being written: no replacement then.
    let by_record = (tools.status)().is_some_and(|status| status.record_writes);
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
        ("geneanet_sync.receipt_untouched", receipt.untouched),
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
            if !by_record && !receipt.can_replace {
                p { class: "settings-card-desc", {i18n.t("geneanet_sync.failure_review_pending")} }
            }
            div { class: "geneanet-sync-actions",
                if !by_record && receipt.can_replace {
                    ReplaceButton { tools: tools.clone(), disabled: (tools.running)(), on_changed }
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

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn a_refused_or_foreign_account_is_signed_out_and_nothing_else() {
        for failure in [
            GeneanetSyncFailure::SignedOut,
            GeneanetSyncFailure::WrongTree,
            GeneanetSyncFailure::LinkedElsewhere,
        ] {
            assert!(needs_sign_in(failure_key(failure)), "{failure:?}");
        }
        for failure in [
            GeneanetSyncFailure::Locked,
            GeneanetSyncFailure::Http,
            GeneanetSyncFailure::Refused,
            GeneanetSyncFailure::NoSession,
        ] {
            assert!(!needs_sign_in(failure_key(failure)), "{failure:?}");
        }
        assert!(!needs_sign_in("geneanet_sync.cancelled"));
    }

    /// A request the window never answered used to be waited for for ever.
    #[tokio::test]
    async fn a_request_never_answered_ends_the_conversation() {
        let (events, mut rx) = unbounded();
        assert_eq!(
            answer_within(&mut rx, 20).await.err(),
            Some("geneanet_sync.failure_timeout")
        );
        let answer = GeneanetAnswer {
            id: 4,
            status: Some(200),
            data: None,
            error: None,
        };
        events
            .unbounded_send(SyncWindowEvent::Answer(answer))
            .unwrap();
        assert_eq!(answer_within(&mut rx, 5_000).await.unwrap().id, 4);
    }

    /// A collection that failed, or went silent, is asked again; past the
    /// last pause, the conversation ends rather than wait for ever.
    #[tokio::test]
    async fn a_media_collection_is_asked_again_then_given_up() {
        let answer = |error: Option<&str>| {
            SyncWindowEvent::Answer(GeneanetAnswer {
                id: 7,
                status: None,
                data: None,
                error: error.map(str::to_owned),
            })
        };
        let (events, mut rx) = unbounded();
        let (sent, reads) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
        let send = || {
            sent.set(sent.get() + 1);
            // The first run fails, the second says nothing, the third answers.
            let said = match sent.get() {
                1 => vec![SyncWindowEvent::Collecting, answer(Some("collection"))],
                2 => Vec::new(),
                _ => vec![
                    SyncWindowEvent::Collecting,
                    SyncWindowEvent::Collecting,
                    answer(None),
                ],
            };
            for event in said {
                events.unbounded_send(event).unwrap();
            }
        };
        let done = collect(&mut rx, send, |n| reads.set(n), 20, &[1, 1]).await;
        assert!(done.unwrap().error.is_none());
        assert_eq!((sent.get(), reads.get()), (3, 2));

        let silent = collect(&mut rx, || sent.set(sent.get() + 1), |_| {}, 20, &[1]).await;
        assert_eq!(silent.err(), Some("geneanet_sync.failure_timeout"));
        assert_eq!(sent.get(), 5);
    }

    type Steps = std::rc::Rc<std::cell::RefCell<Vec<&'static str>>>;

    /// A section whose screen starts a task that replaces it.
    #[component]
    fn Section(steps: Steps) -> Element {
        let shown = use_signal(|| true);
        let section = dioxus::core::current_scope_id();
        rsx! {
            if shown() {
                Screen { section, shown, steps }
            }
        }
    }

    #[component]
    fn Screen(section: ScopeId, shown: Signal<bool>, steps: Steps) -> Element {
        use_hook(move || {
            let mut shown = shown;
            spawn_in(section, async move {
                steps.borrow_mut().push("applied");
                shown.set(false);
                crate::utils::sleep_ms(5).await;
                steps.borrow_mut().push("written");
            });
        });
        rsx! {}
    }

    /// Apply's task stopped with the review once the receipt replaced it:
    /// the window opened and was never asked anything.
    #[tokio::test]
    async fn a_task_goes_on_once_its_screen_is_replaced() {
        let steps = Steps::default();
        let props = SectionProps {
            steps: steps.clone(),
        };
        let mut dom = VirtualDom::new_with_props(Section, props);
        dom.rebuild_in_place();
        for _ in 0..8 {
            let _ = tokio::time::timeout(std::time::Duration::from_millis(50), dom.wait_for_work())
                .await;
            dom.render_immediate(&mut dioxus::core::NoOpMutations);
        }
        assert_eq!(*steps.borrow(), ["applied", "written"]);
    }

    #[test]
    fn an_upload_has_longer_to_be_answered() {
        assert!(
            answer_limit_ms(GeneanetRequestKind::Media)
                > answer_limit_ms(GeneanetRequestKind::Saisie)
        );
    }
}
