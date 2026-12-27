//! The synchronisation's Geneanet window (docs/geneanet-sync.md §2, §5,
//! §6.1): the user signs in, the window goes to their tree on
//! `gw.geneanet.org`, reads its base name and Sosa reference from the page
//! ([`script::TREE_PROBE`]), then runs each step's requests the server
//! built — saisie calls and history pages on `gw.geneanet.org`, the media
//! collection and the media writes on `www.geneanet.org`, media bytes on Geneanet's hosts — and
//! hands each answer back to the UI.
//!
//! The requests run in the page, on the user's session: the UI hands over
//! each saisie call and history page alone, a second after the previous
//! answer, and the page keeps the same pace as a guard
//! (`script::ipc_saisie`). The window
//! moves between the two hosts when a step needs the other, and runs the
//! step once the page has loaded. Nothing here reads, stores or logs a
//! cookie, a key or an answer.
//!
//! # One sign-in for every run of OxidGene
//!
//! A link or a sync over, the window is hidden rather than closed
//! ([`SyncWindow::park`]), and the next link or sync takes the same window ([`SyncWindow::reuse`]), which
//! checks the session hidden — the media manager says whether it is signed
//! in — and shows itself only to sign in again. The sign-in itself is the
//! windows' web profile's, which outlives them and OxidGene: a new window
//! is signed in until Geneanet ends the session or Unlink deletes the
//! profile (docs/geneanet-sync.md §11.2).

use std::collections::HashMap;
use std::time::Instant;

use dioxus::desktop::LogicalSize;
use dioxus::desktop::tao::window::Window;
use dioxus::desktop::wry::WebView;
use futures_channel::mpsc::UnboundedSender;
use oxidgene_geneanet::script;
use oxidgene_ui::api::{GeneanetAnswer, GeneanetRequest, GeneanetRequestKind};
use oxidgene_ui::geneanet::{
    GeneanetFailure, SyncWindowEvent, TreeOperation, TreePage, WindowStrings,
};
use tracing::warn;

/// Where the window goes for a link, before the base name is known: a page
/// of the user's own tree on `gw.geneanet.org`, which names it. When it
/// does not, the window stays a browser, and the user opens their tree
/// themselves (unverified live, docs/geneanet-sync.md §12).
pub const LINK_TREE_URL: &str = "https://gw.geneanet.org/my-tree/operations/export";

/// Where the user replaces their tree with a file ("Remplacer l'arbre",
/// docs/geneanet-sync.md §9.2): the tree's operations, beside the export
/// a link reads (observed 2026-12-25).
const REPLACE_TREE_URL: &str = "https://gw.geneanet.org/my-tree/operations/update";

/// Where Geneanet lists the documents whose person a replacement lost
/// (observed 2026-12-25).
const REPAIR_TREE_URL: &str = "https://gw.geneanet.org/my-tree/operations/repair";

/// The media manager, where the media collection runs, and where a parked
/// window checks that its session is still signed in: its probe says so.
const MEDIA_URL: &str = "https://www.geneanet.org/media/manager";

/// The window's size while it is a browser, the user signing in.
const BROWSER_SIZE: LogicalSize<f64> = LogicalSize::new(1100.0, 820.0);

/// The window's size once a status panel.
const STATUS_SIZE: LogicalSize<f64> = LogicalSize::new(420.0, 260.0);

/// What a request to open the synchronisation's window does, given the
/// windows there are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opening {
    /// Build a new window: none is kept, or the one kept is past its delay.
    New,
    /// Take the window kept since the last link or sync.
    Reuse,
    /// Refuse: a link, a sync or the import uses a window now.
    Busy,
}

/// What opening the synchronisation's window does: `import_open` when the
/// import's window is open, `sync` whether the kept window is parked
/// (`false` for a window in use), `None` for no window at all.
pub fn opening(import_open: bool, sync: Option<bool>) -> Opening {
    match (import_open, sync) {
        (true, _) | (false, Some(false)) => Opening::Busy,
        (false, Some(true)) => Opening::Reuse,
        (false, None) => Opening::New,
    }
}

/// The host a request runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Host {
    /// `gw.geneanet.org`: the saisie API, the histories, the renditions.
    Gw,
    /// `www.geneanet.org`: the media collection and the media writes.
    Www,
    /// The page of `gw.geneanet.org` where Geneanet replaces the tree, whose
    /// form sends the file.
    Replace,
}

fn host_of(request: &GeneanetRequest) -> Host {
    match request.kind {
        GeneanetRequestKind::MediaCollection | GeneanetRequestKind::Media => Host::Www,
        _ => Host::Gw,
    }
}

/// The address of a page of the user's tree.
pub fn tree_url(base: Option<&str>) -> String {
    match base {
        Some(base) => format!(
            "https://gw.geneanet.org/{}",
            oxidgene_geneanet::sync::request::percent_encode(base.as_bytes())
        ),
        None => LINK_TREE_URL.to_owned(),
    }
}

/// What a script of the window said, as the sync reads it.
#[derive(Debug)]
pub enum Said {
    /// A page starts, nothing of it drawn yet.
    Started,
    /// A page loaded; `signed_in` when the media API answered.
    Page { signed_in: bool },
    /// A page of `gw.geneanet.org` said what it knows of the tree.
    Tree {
        base: Option<String>,
        sosa_reference: Option<i32>,
    },
    /// A saisie call's or a history page's answer.
    Reply(script::SyncAnswer),
    /// The media collection read something more.
    Collecting,
    /// The media collection.
    Collected(String),
    /// The media collection failed.
    CollectionFailed,
    /// One medium of a fetch.
    Fetched {
        url: String,
        data: Option<String>,
        error: Option<String>,
    },
}

/// The synchronisation's window, once open.
pub struct SyncWindow {
    pub window: Window,
    pub webview: WebView,
    events: UnboundedSender<SyncWindowEvent>,
    strings: WindowStrings,
    /// The linked tree's base name; `None` for a link.
    base: Option<String>,
    signed_in: bool,
    ready: bool,
    /// What the status panel says, drawn again on each page once ready.
    message: String,
    host: Host,
    /// Whether a navigation is under way, whose page runs the queue.
    loading: bool,
    queued: Vec<GeneanetRequest>,
    /// The operation on the user's tree waiting for its page.
    operation: Option<(u32, TreeOperation)>,
    /// The id of the media collection's request, while it runs.
    collection: Option<u32>,
    /// The id of the last media collection run, which one of the same id
    /// goes on from.
    collected: Option<u32>,
    /// The ids of the media being fetched, by address.
    fetches: HashMap<String, u32>,
    /// When each saisie call and history page was handed to the page, by
    /// id: its answer logs how long it took, the page's pacing included.
    sent: HashMap<u32, Instant>,
    /// Hidden for the next link or sync, or browsed by the user: no link or
    /// sync uses it.
    parked: bool,
    /// Hidden while a reused window checks its session: shown only if
    /// Geneanet asks to sign in again.
    hidden: bool,
    /// The page a browsed window not yet signed in goes to once it is.
    browse_to: Option<&'static str>,
}

impl SyncWindow {
    pub fn new(
        window: Window,
        webview: WebView,
        events: UnboundedSender<SyncWindowEvent>,
        strings: WindowStrings,
        base: Option<String>,
    ) -> Self {
        let _ = events.unbounded_send(SyncWindowEvent::Opened);
        Self {
            window,
            webview,
            events,
            strings,
            base,
            signed_in: false,
            ready: false,
            message: String::new(),
            host: Host::Www,
            loading: false,
            queued: Vec::new(),
            operation: None,
            collection: None,
            collected: None,
            fetches: HashMap::new(),
            sent: HashMap::new(),
            parked: false,
            hidden: false,
            browse_to: None,
        }
    }

    /// Whether the window is parked: no link or sync uses it.
    pub fn is_parked(&self) -> bool {
        self.parked
    }

    /// Hides the window for the next link or sync, keeping its session in
    /// memory; whatever the last conversation left running is forgotten.
    pub fn park(&mut self) {
        if self.parked {
            return;
        }
        self.window.set_visible(false);
        self.parked = true;
        self.queued.clear();
        self.operation = None;
        self.collection = None;
        self.collected = None;
        self.fetches.clear();
        self.sent.clear();
    }

    /// Takes the parked window for a new link or sync: it goes, hidden, to
    /// the media manager, whose probe says whether the session is still
    /// signed in; signed in, it goes on to the tree as a new window would,
    /// and shows itself as the status panel once there; signed out, it shows
    /// itself as a browser for the user to sign in again.
    pub fn reuse(
        &mut self,
        events: UnboundedSender<SyncWindowEvent>,
        strings: WindowStrings,
        base: Option<String>,
    ) {
        self.events = events;
        self.strings = strings;
        self.base = base;
        self.parked = false;
        self.browse_to = None;
        self.hidden = true;
        self.signed_in = false;
        self.ready = false;
        self.send(SyncWindowEvent::Opened);
        self.go(Host::Www);
    }

    /// Shows the window, parked, as a browser on a page of the user's tree,
    /// for them to act there themselves: it keeps its session and says nothing to anyone; a window not yet
    /// signed in goes there once signed in.
    pub fn browse(&mut self, page: TreePage) {
        let url = match page {
            TreePage::Replace => REPLACE_TREE_URL,
            TreePage::Repair => REPAIR_TREE_URL,
        };
        self.park();
        if self.signed_in {
            self.navigate(url);
        } else {
            self.browse_to = Some(url);
        }
        self.show_browser();
    }

    /// Shows the window as a browser: a reused window's session is signed
    /// out.
    fn show_browser(&mut self) {
        self.hidden = false;
        self.window.set_title("Geneanet");
        self.window.set_inner_size(BROWSER_SIZE);
        self.window.set_visible(true);
    }

    fn send(&self, event: SyncWindowEvent) {
        let _ = self.events.unbounded_send(event);
    }

    /// The user closed the window.
    pub fn cancelled(&self) {
        self.send(SyncWindowEvent::Cancelled);
    }

    /// Takes what a script said; a parked window says nothing to anyone,
    /// and a browsed one goes, once signed in, where it was sent.
    pub fn said(&mut self, said: Said) {
        if self.parked {
            if let Said::Page { signed_in: true } = said
                && let Some(url) = self.browse_to.take()
            {
                self.signed_in = true;
                self.navigate(url);
            }
            return;
        }
        match said {
            Said::Started => self.draw_status(),
            Said::Page { signed_in } => self.page(signed_in),
            Said::Tree {
                base,
                sosa_reference,
            } => self.tree(base, sosa_reference),
            Said::Reply(reply) => self.reply(reply),
            Said::Collecting => {
                if self.collection.is_some() {
                    self.send(SyncWindowEvent::Collecting);
                }
            }
            Said::Collected(data) => {
                if let Some(id) = self.collection.take() {
                    self.answer(answer(id, Some(data), None));
                }
            }
            Said::CollectionFailed => {
                if let Some(id) = self.collection.take() {
                    self.answer(answer(id, None, Some("collection".to_owned())));
                }
            }
            Said::Fetched { url, data, error } => {
                if let Some(id) = self.fetches.remove(&url) {
                    self.answer(answer(id, data, error));
                }
            }
        }
    }

    /// Hands on a request's answer, logged with how long it took.
    fn reply(&mut self, reply: script::SyncAnswer) {
        let id = u32::try_from(reply.id).unwrap_or(u32::MAX);
        if let Some(sent) = self.sent.remove(&id) {
            tracing::info!(
                elapsed_ms = u64::try_from(sent.elapsed().as_millis()).unwrap_or(u64::MAX),
                waiting = self.sent.len(),
                "a request of the Geneanet window was answered"
            );
        }
        self.answer(GeneanetAnswer {
            id,
            status: reply.status,
            data: reply.data,
            error: reply.error,
        });
    }

    fn answer(&self, answer: GeneanetAnswer) {
        self.send(SyncWindowEvent::Answer(answer));
    }

    /// A page loaded: once signed in, the window goes to the tree; later,
    /// a loaded page runs what waits for it.
    fn page(&mut self, signed_in: bool) {
        if !signed_in && self.hidden && !self.signed_in {
            self.show_browser();
        }
        if signed_in && !self.signed_in {
            self.signed_in = true;
            self.go(Host::Gw);
            return;
        }
        self.loaded();
    }

    /// A page of the tree said what it knows: the first naming the base
    /// makes the window ready; any is a loaded page.
    fn tree(&mut self, base: Option<String>, sosa_reference: Option<i32>) {
        if let (false, Some(base)) = (self.ready, base) {
            self.ready = true;
            // The human part is over: a status panel, not a browser.
            self.hidden = false;
            self.window.set_title(&self.strings.title);
            self.window.set_inner_size(STATUS_SIZE);
            self.window.set_visible(true);
            self.status(self.strings.reading_list.clone());
            self.send(SyncWindowEvent::Ready {
                base,
                sosa_reference,
            });
        }
        self.loaded();
    }

    fn loaded(&mut self) {
        if self.loading {
            self.loading = false;
            self.draw_status();
            self.run_queued();
            self.run_operation();
        }
    }

    /// Runs an operation on the user's tree. The page that replaces it is
    /// loaded afresh, its form being gone once it has served.
    pub fn operate(&mut self, id: u32, operation: TreeOperation) {
        self.status(self.strings.replacing.clone());
        let replaces = matches!(operation, TreeOperation::Replace { .. });
        self.operation = Some((id, operation));
        if replaces {
            self.go(Host::Replace);
        } else if self.host == Host::Www {
            self.go(Host::Gw);
        } else if !self.loading {
            self.run_operation();
        }
    }

    /// Runs the operation waiting, the window being on its page.
    fn run_operation(&mut self) {
        let Some((id, operation)) = self.operation.take() else {
            return;
        };
        self.sent.insert(id, Instant::now());
        let id = u64::from(id);
        match operation {
            TreeOperation::Request { path, body } => {
                self.eval(&script::ipc_operation(id, &path, body.as_deref()));
            }
            TreeOperation::Replace { gw_base64 } => {
                self.eval(&script::ipc_replace_tree(id, &gw_base64));
            }
        }
    }

    /// Runs a step's requests. One still queued and asked again is waiting
    /// for a page that never came, which is loaded once more.
    pub fn run(&mut self, requests: Vec<GeneanetRequest>) {
        let waiting = |request: &GeneanetRequest| self.queued.iter().any(|q| q.id == request.id);
        if self.loading && !requests.is_empty() && requests.iter().all(waiting) {
            self.go(self.host);
            return;
        }
        self.queued.extend(requests);
        if !self.loading {
            self.run_queued();
        }
    }

    /// Runs the queued requests of the host the window is on; goes to the
    /// other host for the rest.
    fn run_queued(&mut self) {
        let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.queued)
            .into_iter()
            .partition(|request| host_of(request) == self.host);
        let mut fetches = Vec::new();
        for request in now {
            if matches!(
                request.kind,
                GeneanetRequestKind::Saisie
                    | GeneanetRequestKind::History
                    | GeneanetRequestKind::Media
            ) {
                self.sent.insert(request.id, Instant::now());
                tracing::info!(kind = ?request.kind, "a request is handed to the Geneanet window");
            }
            match request.kind {
                GeneanetRequestKind::Saisie => {
                    let body = request.body.as_deref().unwrap_or("");
                    self.eval(&script::ipc_saisie_at(
                        u64::from(request.id),
                        &request.url,
                        body,
                    ));
                }
                GeneanetRequestKind::History => {
                    self.eval(&script::ipc_history_at(u64::from(request.id), &request.url));
                }
                GeneanetRequestKind::Media => {
                    let form = request.body.as_deref().unwrap_or("");
                    self.eval(&script::ipc_media_at(
                        u64::from(request.id),
                        &request.url,
                        form,
                    ));
                }
                GeneanetRequestKind::MediaCollection => {
                    let resume = self.collected.replace(request.id) == Some(request.id);
                    self.collection = Some(request.id);
                    self.status(self.strings.matching.clone());
                    self.eval(&script::ipc_collection(resume));
                }
                GeneanetRequestKind::Fetch => fetches.push(request),
            }
        }
        self.fetch(fetches);
        if let Some(next) = later.first().map(host_of) {
            self.queued = later;
            self.go(next);
        }
    }

    /// Fetches media, a Geneanet address each; any other is refused.
    fn fetch(&mut self, requests: Vec<GeneanetRequest>) {
        let mut urls = Vec::new();
        for request in requests {
            if crate::geneanet::is_geneanet_url(&request.url) {
                self.fetches.insert(request.url.clone(), request.id);
                urls.push(request.url);
            } else {
                self.answer(answer(request.id, None, Some("not geneanet".to_owned())));
            }
        }
        if !urls.is_empty() {
            self.eval(&script::ipc_fetch(&urls));
        }
    }

    /// Moves the window to `host`; the queue runs once the page loaded.
    fn go(&mut self, host: Host) {
        let url = match host {
            Host::Gw => tree_url(self.base.as_deref()),
            Host::Www => MEDIA_URL.to_owned(),
            Host::Replace => REPLACE_TREE_URL.to_owned(),
        };
        self.host = host;
        self.loading = true;
        if !self.navigate(&url) {
            self.send(SyncWindowEvent::Failed(GeneanetFailure::WindowClosed));
        }
    }

    /// Loads `url` in the window; whether it could.
    fn navigate(&self, url: &str) -> bool {
        let moved = self.webview.load_url(url).is_ok();
        if !moved {
            warn!(
                error = "window_navigation",
                "could not move the Geneanet window"
            );
        }
        moved
    }

    /// Says `message` on the status panel, on this page and the next ones.
    fn status(&mut self, message: String) {
        self.message = message;
        self.draw_status();
    }

    /// Covers the page with the status panel, once the user's part is over:
    /// each page the window goes to starts without it.
    fn draw_status(&self) {
        if self.ready {
            self.eval(&script::status_overlay(
                &self.strings.heading,
                &self.message,
                &self.strings.cancel_hint,
            ));
        }
    }

    fn eval(&self, script: &str) {
        if self.webview.evaluate_script(script).is_err() {
            warn!(
                error = "sync_script",
                "could not run a synchronisation script in the Geneanet window"
            );
        }
    }
}

fn answer(id: u32, data: Option<String>, error: Option<String>) -> GeneanetAnswer {
    GeneanetAnswer {
        id,
        status: data.as_ref().map(|_| 200),
        data,
        error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(kind: GeneanetRequestKind) -> GeneanetRequest {
        GeneanetRequest {
            id: 1,
            kind,
            url: String::new(),
            body: None,
        }
    }

    #[test]
    fn the_collection_and_media_writes_run_on_www_and_everything_else_on_gw() {
        for kind in [
            GeneanetRequestKind::MediaCollection,
            GeneanetRequestKind::Media,
        ] {
            assert_eq!(host_of(&request(kind)), Host::Www);
        }
        for kind in [
            GeneanetRequestKind::Saisie,
            GeneanetRequestKind::History,
            GeneanetRequestKind::Fetch,
        ] {
            assert_eq!(host_of(&request(kind)), Host::Gw);
        }
    }

    #[test]
    fn the_tree_page_is_the_linked_base_or_the_users_own() {
        assert_eq!(tree_url(Some("base_a")), "https://gw.geneanet.org/base_a");
        assert_eq!(tree_url(Some("a b")), "https://gw.geneanet.org/a%20b");
        assert_eq!(tree_url(None), LINK_TREE_URL);
    }

    #[test]
    fn a_parked_window_is_reused_however_long_it_waited() {
        assert_eq!(opening(false, None), Opening::New);
        assert_eq!(opening(false, Some(true)), Opening::Reuse);
    }

    #[test]
    fn a_window_in_use_or_the_imports_refuses_another_link_or_sync() {
        assert_eq!(opening(false, Some(false)), Opening::Busy);
        assert_eq!(opening(true, None), Opening::Busy);
        assert_eq!(opening(true, Some(true)), Opening::Busy);
    }

    #[test]
    fn a_failed_medium_answers_its_error_without_status() {
        let failed = answer(3, None, Some("HTTP 404".to_owned()));
        assert_eq!((failed.id, failed.status), (3, None));
        assert_eq!(answer(4, Some("AA==".to_owned()), None).status, Some(200));
    }
}
