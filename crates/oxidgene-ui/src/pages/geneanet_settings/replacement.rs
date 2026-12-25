//! The replacement of the Geneanet tree by this one, in one go
//! (docs/geneanet-sync.md §9.2): the review applied, a sync to see that
//! nothing else changed on Geneanet, an export of the Geneanet tree kept, the
//! user's confirmation, the file sent and waited for, then the tree linked
//! again to a fresh export, which says that every person is there.

use base64::Engine as _;
use dioxus::prelude::*;
use futures_channel::mpsc::UnboundedReceiver;
use futures_channel::oneshot;

use super::{
    GeneanetSyncFailure, Progress, Tools, View, answer_within, begin, converse, failure_key,
    finish, open_window, window_strings,
};
use crate::api::{
    ApiClient, GeneanetAnswer, GeneanetApply, GeneanetLinkChoices, GeneanetLinkProposal,
    GeneanetLinkStart, GeneanetPush, GeneanetPushStart, GeneanetSyncPhase,
};
use crate::components::confirm_dialog::ConfirmDialog;
use crate::geneanet::{KeptFile, SyncWindowEvent, TreeOperation, TreePage};
use crate::i18n::{I18n, use_i18n};

/// The operations' pages and API (observed 2026-12-25).
const EXPORT: &str = "/my-tree/operations/api/export";
const DOWNLOAD: &str = "/my-tree/operations/export/download/";
const UPDATE: &str = "/my-tree/operations/update";
const BROKEN_LINKS: &str = "/my-tree/operations/api/repair/get-broken-links";

/// What asks Geneanet for the whole tree as a GeneWeb file, no picture in it.
const EXPORT_BODY: &str =
    r#"{"type":"tree","format":"geneweb","portraitPictures":0,"chronicleMedia":0}"#;

/// What only the page of a replacement under way holds, in any language.
const UNDER_WAY: &str = "progress-step-10";

/// The first bytes of the archive an export ready is downloaded in; one not
/// ready answers a page.
const ZIP: &[u8] = b"PK\x03\x04";

/// The pause between two looks at an export or a replacement under way.
const WAIT_MS: u32 = 5_000;

/// How many looks an export is waited for (10 minutes), and a replacement
/// (an hour).
const EXPORT_LOOKS: u32 = 120;
const REPLACE_LOOKS: u32 = 720;

/// How many looks in a row may fail before a replacement is given up on:
/// Geneanet answers errors at times while it rebuilds a tree.
const FAILED_LOOKS: u32 = 12;

/// How long a request on the operations may take, and the file's upload.
const REQUEST_MS: u32 = 90_000;
const UPLOAD_MS: u32 = 900_000;

type Failure = &'static str;

/// What a replacement ended on.
#[derive(Clone, PartialEq)]
pub(super) struct Replaced {
    /// The persons of the Geneanet tree now, each one found again.
    persons: u32,
    /// The documents whose person Geneanet lost.
    broken_links: usize,
    /// What the file could not hold.
    warnings: Vec<String>,
}

/// The question of a replacement, and where its answer goes.
pub(super) struct Question {
    message: String,
    reply: oneshot::Sender<bool>,
}

/// The window's conversation on the tree's operations.
struct Operations<'a> {
    tools: &'a Tools,
    rx: UnboundedReceiver<SyncWindowEvent>,
    next: u32,
}

impl Operations<'_> {
    /// Runs `operation`, and waits for its answer.
    async fn run(
        &mut self,
        operation: TreeOperation,
        limit_ms: u32,
    ) -> Result<GeneanetAnswer, Failure> {
        let id = self.next;
        self.next += 1;
        self.tools.bridge.run_operation(id, operation);
        loop {
            let answer = answer_within(&mut self.rx, limit_ms).await?;
            if answer.id == id {
                return Ok(answer);
            }
        }
    }

    /// The bytes `path` answers, sent `body` when there is one.
    async fn request(&mut self, path: &str, body: Option<&str>) -> Result<Vec<u8>, Failure> {
        let operation = TreeOperation::Request {
            path: path.to_owned(),
            body: body.map(str::to_owned),
        };
        let answer = self.run(operation, REQUEST_MS).await?;
        bytes_of(&answer)
    }

    /// The Geneanet tree's export, in the archive Geneanet makes of it.
    async fn export(&mut self) -> Result<Vec<u8>, Failure> {
        let asked = self.request(EXPORT, Some(EXPORT_BODY)).await?;
        let key = export_key(&asked).ok_or(refused())?;
        for _ in 0..EXPORT_LOOKS {
            let archive = self.request(&format!("{DOWNLOAD}{key}"), None).await?;
            if archive.starts_with(ZIP) {
                return Ok(archive);
            }
            crate::utils::sleep_ms(WAIT_MS).await;
        }
        Err("geneanet_sync.failure_export")
    }

    /// Sends the file that replaces the tree. The first page after an
    /// earlier replacement has no form, and the next one does.
    async fn replace(&mut self, gw: &str) -> Result<(), Failure> {
        for _ in 0..2 {
            let gw_base64 = super::encode(gw.as_bytes());
            let answer = self
                .run(TreeOperation::Replace { gw_base64 }, UPLOAD_MS)
                .await?;
            if answer.error.is_none() {
                return Ok(());
            }
        }
        Err("geneanet_sync.failure_replace")
    }

    /// Waits for Geneanet to have rebuilt the tree.
    async fn rebuilt(&mut self) -> Result<(), Failure> {
        let mut failed = 0;
        for _ in 0..REPLACE_LOOKS {
            crate::utils::sleep_ms(WAIT_MS).await;
            match self.request(UPDATE, None).await {
                Ok(page) if !under_way(&page) => return Ok(()),
                Ok(_) => failed = 0,
                Err(key) if key == "geneanet_sync.cancelled" => return Err(key),
                Err(key) => {
                    failed += 1;
                    if failed == FAILED_LOOKS {
                        return Err(key);
                    }
                }
            }
        }
        Err("geneanet_sync.failure_timeout")
    }
}

/// The failure of an answer OxidGene does not understand.
const fn refused() -> Failure {
    "geneanet_sync.failure_refused"
}

fn bytes_of(answer: &GeneanetAnswer) -> Result<Vec<u8>, Failure> {
    match (&answer.data, answer.status) {
        (Some(data), _) => base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(|_| refused()),
        (None, Some(401 | 403)) => Err(failure_key(GeneanetSyncFailure::SignedOut)),
        (None, _) => Err(failure_key(GeneanetSyncFailure::Http)),
    }
}

/// The key an export asked for is downloaded by: letters and digits, as it
/// goes into a path.
fn export_key(answer: &[u8]) -> Option<String> {
    let answer: serde_json::Value = serde_json::from_slice(answer).ok()?;
    let key = answer.get("key")?.as_str()?;
    let plain = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    plain.then(|| key.to_owned())
}

/// Whether the update page says that a replacement is under way.
fn under_way(page: &[u8]) -> bool {
    page.windows(UNDER_WAY.len())
        .any(|part| part == UNDER_WAY.as_bytes())
}

/// How many documents wait for their person on Geneanet's repair page.
fn broken_links(answer: &[u8]) -> Option<usize> {
    let answer: serde_json::Value = serde_json::from_slice(answer).ok()?;
    let links = answer.get("broken_links")?.as_array()?;
    let media = |link: &serde_json::Value| {
        let media = link.get("medias").and_then(serde_json::Value::as_array);
        media.map_or(0, Vec::len)
    };
    Some(links.iter().map(media).sum())
}

/// Whether the link after a replacement leaves nothing for the user to
/// settle: every person of either side has theirs on the other.
fn settled(proposal: &GeneanetLinkProposal) -> bool {
    proposal.remote_unmatched.is_empty() && proposal.local_unmatched.is_empty()
}

/// Says what the replacement does, on the progress line.
fn doing(tools: &Tools, key: &'static str) {
    let mut progress = tools.progress;
    progress.set(Some(Progress {
        phase: GeneanetSyncPhase::Ready,
        done: 0,
        total: 0,
        doing: Some(key),
    }));
}

/// Applies `review` when there is one, then replaces the Geneanet tree.
pub(super) async fn replace(
    api: ApiClient,
    tools: Tools,
    i18n: I18n,
    review: Option<GeneanetApply>,
    on_changed: EventHandler<()>,
) {
    if !begin(&tools) {
        return;
    }
    if let Some(review) = review {
        match apply_first(&api, &tools, &review).await {
            Ok(true) => on_changed.call(()),
            Ok(false) => {
                finish(&tools, &i18n, Ok(()));
                on_changed.call(());
                return;
            }
            Err(key) => {
                finish(&tools, &i18n, Err(key));
                return;
            }
        }
    }
    let outcome = replace_applied(&api, &tools, &i18n).await;
    end(&api, &tools, &i18n, outcome).await;
}

/// Links the tree again after a replacement that was interrupted, once
/// Geneanet has rebuilt its tree.
pub(super) async fn resume(api: ApiClient, tools: Tools, i18n: I18n) {
    if !begin(&tools) {
        return;
    }
    let outcome = async {
        let (mut window, sosa) = open(&tools, &i18n).await?;
        doing(&tools, "geneanet_sync.replacing_wait");
        window.rebuilt().await?;
        link_again(&api, &mut window, sosa, Vec::new()).await
    }
    .await;
    end(&api, &tools, &i18n, outcome).await;
}

/// Ends the conversation on what it came to: the replacement done, a screen
/// already shown (`None`), or a failure; the status is read again.
async fn end(
    api: &ApiClient,
    tools: &Tools,
    i18n: &I18n,
    outcome: Result<Option<Replaced>, Failure>,
) {
    let (mut view, mut status) = (tools.view, tools.status);
    if let Ok(read) = api.geneanet_sync_status(tools.tree_id).await {
        status.set(Some(read));
    }
    match outcome {
        Ok(done) => {
            finish(tools, i18n, Ok(()));
            if let Some(done) = done {
                view.set(View::Replaced(done));
            }
        }
        Err(key) => {
            if matches!(*view.peek(), View::Receipt(_)) {
                view.set(View::Status);
            }
            finish(tools, i18n, Err(key));
        }
    }
}

/// Applies the review; whether the replacement can go on. The receipt shows
/// meanwhile, and says why when it cannot.
async fn apply_first(
    api: &ApiClient,
    tools: &Tools,
    review: &GeneanetApply,
) -> Result<bool, Failure> {
    let mut view = tools.view;
    let receipt = api
        .apply_geneanet_sync(tools.tree_id, review)
        .await
        .map_err(|_| "geneanet_sync.failure_server")?;
    if receipt.review_changed {
        if let Ok(review) = api.geneanet_review(tools.tree_id).await {
            view.set(View::Review(review));
        }
        return Err("geneanet_sync.review_changed");
    }
    let goes_on = receipt.can_replace;
    view.set(View::Receipt(receipt));
    Ok(goes_on)
}

/// Opens the window on the linked tree: the base's Sosa reference, for the
/// link that follows the replacement.
async fn open<'a>(tools: &'a Tools, i18n: &I18n) -> Result<(Operations<'a>, Option<i32>), Failure> {
    let base = base_of(tools)?;
    let (rx, _, sosa) = open_window(&tools.bridge, window_strings(i18n), Some(base)).await?;
    let window = Operations { tools, rx, next: 1 };
    Ok((window, sosa))
}

fn base_of(tools: &Tools) -> Result<String, Failure> {
    let status = tools.status.peek();
    let base = status.as_ref().and_then(|status| status.base.clone());
    base.ok_or("geneanet_sync.failure_server")
}

async fn replace_applied(
    api: &ApiClient,
    tools: &Tools,
    i18n: &I18n,
) -> Result<Option<Replaced>, Failure> {
    let (mut window, sosa) = open(tools, i18n).await?;
    let base = base_of(tools)?;
    nothing_to_take(api, &mut window, &base).await?;
    let (push, before) = keep(api, &mut window, &base).await?;
    // The tree is marked as being replaced: whatever ends before the file is
    // sent takes the mark back.
    match send(&mut window, i18n, &base, &push, before).await {
        Ok(true) => {}
        // Sent and not answered, the file may have been taken.
        Err(key) if key == "geneanet_sync.failure_timeout" => return Err(key),
        unsent => {
            let cancelled = api.cancel_geneanet_push(tools.tree_id).await;
            cancelled.map_err(|_| "geneanet_sync.failure_server")?;
            let mut view = tools.view;
            view.set(View::Status);
            return unsent.map(|_| None);
        }
    }
    doing(tools, "geneanet_sync.replacing_wait");
    window.rebuilt().await?;
    link_again(api, &mut window, sosa, push.warnings).await
}

/// Runs a sync, and fails, its review shown, when something changed on
/// Geneanet that the replacement would lose.
async fn nothing_to_take(
    api: &ApiClient,
    window: &mut Operations<'_>,
    base: &str,
) -> Result<(), Failure> {
    let server = |_| "geneanet_sync.failure_server";
    let tools = window.tools;
    let step = api.start_geneanet_sync(tools.tree_id, base).await;
    converse(api, tools, &mut window.rx, step.map_err(server)?).await?;
    let status = api.geneanet_sync_status(tools.tree_id).await;
    if status.map_err(server)?.can_replace {
        return Ok(());
    }
    let review = api.geneanet_review(tools.tree_id).await;
    let mut view = tools.view;
    view.set(View::Review(review.map_err(server)?));
    Err(failure_key(GeneanetSyncFailure::ReviewPending))
}

/// Keeps an export of the Geneanet tree, and gets the file that replaces it
/// and how many persons it replaces.
async fn keep(
    api: &ApiClient,
    window: &mut Operations<'_>,
    base: &str,
) -> Result<(GeneanetPush, u32), Failure> {
    let tools = window.tools;
    doing(tools, "geneanet_sync.replacing_backup");
    let backup = window.export().await?;
    if !tools.bridge.keep_file(base, KeptFile::Before, &backup) {
        return Err("geneanet_sync.failure_backup");
    }
    let start = GeneanetPushStart {
        backup_base64: Some(super::encode(&backup)),
    };
    let push = api.start_geneanet_push(tools.tree_id, &start).await;
    let push = push.map_err(|_| "geneanet_sync.failure_server")?;
    if let Some(failure) = push.failure {
        return Err(failure_key(failure));
    }
    let before = push.persons_on_geneanet.unwrap_or_default();
    Ok((push, before))
}

/// Keeps the file beside the backup and, confirmed, sends it: whether it
/// was sent.
async fn send(
    window: &mut Operations<'_>,
    i18n: &I18n,
    base: &str,
    push: &GeneanetPush,
    before: u32,
) -> Result<bool, Failure> {
    let tools = window.tools;
    let gw = push.gw.as_deref().unwrap_or_default();
    if push.persons == 0 || !tools.bridge.keep_file(base, KeptFile::Sent, gw.as_bytes()) {
        return Err("geneanet_sync.failure_backup");
    }
    if !confirmed(tools, i18n, before, push.persons).await {
        return Ok(false);
    }
    doing(tools, "geneanet_sync.replacing_send");
    window.replace(gw).await.map(|()| true)
}

/// Asks the user whether to replace the `before` persons of the Geneanet
/// tree with the `after` of this one.
async fn confirmed(tools: &Tools, i18n: &I18n, before: u32, after: u32) -> bool {
    let mut question = tools.question;
    let (reply, answer) = oneshot::channel();
    let folder = tools.bridge.kept_folder();
    let args = [
        ("geneanet", before.to_string()),
        ("oxidgene", after.to_string()),
        ("folder", folder),
    ];
    let args = args.each_ref().map(|(name, value)| (*name, value.as_str()));
    question.set(Some(Question {
        message: i18n.t_args("geneanet_sync.replace_confirm", &args),
        reply,
    }));
    doing(tools, "geneanet_sync.replacing_confirm");
    answer.await.unwrap_or(false)
}

/// Links the tree again to a fresh export of the Geneanet tree. Whatever
/// does not match by itself is the user's to settle, on the link's screen.
async fn link_again(
    api: &ApiClient,
    window: &mut Operations<'_>,
    sosa_reference: Option<i32>,
    warnings: Vec<String>,
) -> Result<Option<Replaced>, Failure> {
    let server = |_| "geneanet_sync.failure_server";
    let tools = window.tools;
    doing(tools, "geneanet_sync.replacing_check");
    let export = window.export().await?;
    let broken = window.request(BROKEN_LINKS, None).await;
    let start = GeneanetLinkStart {
        gw_base64: super::encode(&export),
        file_name: "export.gw".to_owned(),
        base: base_of(tools)?,
        sosa_reference,
    };
    let step = api.start_geneanet_link(tools.tree_id, &start).await;
    converse(api, tools, &mut window.rx, step.map_err(server)?).await?;
    let proposal = api.geneanet_link_proposal(tools.tree_id).await;
    let proposal = proposal.map_err(server)?;
    if !settled(&proposal) {
        let mut view = tools.view;
        view.set(View::Matching(proposal));
        return Ok(None);
    }
    let linked = api
        .confirm_geneanet_link(tools.tree_id, &GeneanetLinkChoices::default())
        .await;
    linked.map_err(server)?;
    Ok(Some(Replaced {
        persons: proposal.remote_count,
        broken_links: broken.ok().and_then(|b| broken_links(&b)).unwrap_or(0),
        warnings,
    }))
}

/// The question of the replacement under way, over the page.
#[component]
pub(super) fn Confirmation(tools: Tools) -> Element {
    let i18n = use_i18n();
    let mut question = tools.question;
    let message = question.read().as_ref().map(|asked| asked.message.clone());
    let mut answer = move |yes: bool| {
        if let Some(asked) = question.write().take() {
            let _ = asked.reply.send(yes);
        }
    };
    rsx! {
        if let Some(message) = message {
            ConfirmDialog {
                title: i18n.t("geneanet_sync.replace"),
                message,
                confirm_label: i18n.t("geneanet_sync.replace"),
                on_confirm: move |_| answer(true),
                on_cancel: move |_| answer(false),
            }
        }
    }
}

/// What the replacement came to.
#[component]
pub(super) fn ReplacedCard(tools: Tools, done: Replaced) -> Element {
    let i18n = use_i18n();
    let persons = done.persons.to_string();
    let broken = done.broken_links.to_string();
    let tools_repair = tools.clone();
    rsx! {
        div { class: "settings-card",
            h3 { class: "settings-card-title", {i18n.t("geneanet_sync.replaced_title")} }
            p { class: "settings-card-desc", {i18n.t_args("geneanet_sync.replaced_desc", &[("count", &persons)])} }
            if done.broken_links > 0 {
                p { class: "settings-card-desc", {i18n.t_args("geneanet_sync.replaced_broken", &[("count", &broken)])} }
            }
            if !done.warnings.is_empty() {
                h4 { class: "geneanet-sync-subtitle", {i18n.t("geneanet_sync.replace_warnings")} }
                ul { class: "geneanet-sync-counts",
                    for warning in done.warnings {
                        li { "{warning}" }
                    }
                }
            }
            div { class: "geneanet-sync-actions",
                button {
                    class: "btn btn-primary",
                    r#type: "button",
                    onclick: move |_| { let mut view = tools.view; view.set(View::Status); },
                    {i18n.t("common.close")}
                }
                if done.broken_links > 0 {
                    button {
                        class: "btn btn-outline",
                        r#type: "button",
                        onclick: move |_| tools_repair.bridge.open_page(window_strings(&i18n), TreePage::Repair),
                        {i18n.t("geneanet_sync.open_replace_page")}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_export_s_key_goes_into_a_path_only_when_plain() {
        assert_eq!(
            export_key(br#"{"done":true,"key":"a1B2c3"}"#).as_deref(),
            Some("a1B2c3")
        );
        for refused in [
            &br#"{"done":true}"#[..],
            br#"{"key":""}"#,
            br#"{"key":"../settings"}"#,
            b"<html>",
        ] {
            assert_eq!(export_key(refused), None);
        }
    }

    #[test]
    fn a_replacement_is_under_way_while_its_steps_show() {
        assert!(under_way(br#"<div id="progress-step-10" class="x">"#));
        assert!(!under_way(br#"<form id="form-upload">"#));
        assert!(!under_way(b""));
    }

    #[test]
    fn the_documents_without_their_person_are_counted() {
        let answer = br#"{"broken_links":[{"medias":[{},{}]},{"medias":[{}]},{"infos":[]}]}"#;
        assert_eq!(broken_links(answer), Some(3));
        assert_eq!(broken_links(br#"{"broken_links":[]}"#), Some(0));
        assert_eq!(broken_links(b"<html>"), None);
    }

    #[test]
    fn a_refused_operation_is_the_sign_in_s_or_geneanet_s() {
        let answer = |status, data: Option<&str>| GeneanetAnswer {
            id: 1,
            status,
            data: data.map(str::to_owned),
            error: None,
        };
        assert_eq!(bytes_of(&answer(Some(200), Some("AA=="))), Ok(vec![0]));
        assert_eq!(
            bytes_of(&answer(Some(403), None)),
            Err("geneanet_sync.failure_signed_out")
        );
        assert_eq!(
            bytes_of(&answer(None, None)),
            Err("geneanet_sync.failure_http")
        );
        assert_eq!(bytes_of(&answer(Some(200), Some("?"))), Err(refused()));
    }
}
