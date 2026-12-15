//! The synchronisation's Geneanet window (docs/geneanet-sync.md §2, §5,
//! §6.1): the user signs in, the window goes to their tree on
//! `gw.geneanet.org`, reads its base name and Sosa reference from the page
//! ([`script::TREE_PROBE`]), then runs each step's requests the server
//! built — saisie calls and history pages on `gw.geneanet.org`, the media
//! collection on `www.geneanet.org`, media bytes on Geneanet's hosts — and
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
//! # One sign-in per run of OxidGene
//!
//! A link or a sync over, the window is hidden rather than closed
//! ([`SyncWindow::park`]): its incognito session stays in memory, and the
//! next link or sync takes the same window ([`SyncWindow::reuse`]), which
//! checks the session hidden — the media manager says whether it is signed
//! in — and shows itself only to sign in again. Nothing reaches the disk:
//! the session dies with the window, which is dropped when OxidGene quits,
//! on Unlink, when the user closes it, when the import opens its own, and
//! once parked longer than [`PARKED_FOR`] (docs/geneanet-sync.md §11.2).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use dioxus::desktop::LogicalSize;
use dioxus::desktop::tao::window::Window;
use dioxus::desktop::wry::WebView;
use futures_channel::mpsc::UnboundedSender;
use oxidgene_geneanet::script;
use oxidgene_ui::api::{GeneanetAnswer, GeneanetRequest, GeneanetRequestKind};
use oxidgene_ui::geneanet::{GeneanetFailure, SyncWindowEvent, WindowStrings};
use tracing::warn;

/// Where the window goes for a link, before the base name is known: a page
/// of the user's own tree on `gw.geneanet.org`, which names it. When it
/// does not, the window stays a browser, and the user opens their tree
/// themselves (unverified live, docs/geneanet-sync.md §12).
pub const LINK_TREE_URL: &str = "https://gw.geneanet.org/my-tree/operations/export";

/// Where the user replaces their tree with a file ("Remplacer l'arbre",
/// docs/geneanet-sync.md §9.2): the tree's operations, beside the export
/// a link reads. When the page is elsewhere, the user finds it from there
/// themselves (unverified live, docs/geneanet-sync.md §12).
pub const REPLACE_TREE_URL: &str = "https://gw.geneanet.org/my-tree/operations/import";

/// The media manager, where the media collection runs, and where a parked
/// window checks that its session is still signed in: its probe says so.
const MEDIA_URL: &str = "https://www.geneanet.org/media/manager";

/// How long a parked window keeps its session for the next link or sync.
///
/// Long enough to chain a link, its matching, the first sync and its review,
/// then another sync, without signing in again; short enough that a session
/// signed in with "remember me" (which Geneanet keeps valid for months) does
/// not stay usable in memory for the rest of a day nobody synchronises. The
/// window is dropped at the first event of the event loop past this delay,
/// and never reused past it.
pub const PARKED_FOR: Duration = Duration::from_secs(30 * 60);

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
/// import's window is open, `parked_since` the moment the kept window was
/// parked (`None` for a window in use), `None` for no window at all.
pub fn opening(import_open: bool, sync: Option<Option<Instant>>, now: Instant) -> Opening {
    match (import_open, sync) {
        (true, _) | (false, Some(None)) => Opening::Busy,
        (false, Some(Some(parked))) if !expired(parked, now) => Opening::Reuse,
        (false, Some(Some(_)) | None) => Opening::New,
    }
}

/// Whether a window parked at `parked` is past [`PARKED_FOR`] at `now`.
pub fn expired(parked: Instant, now: Instant) -> bool {
    now.saturating_duration_since(parked) >= PARKED_FOR
}

/// The host a request runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Host {
    /// `gw.geneanet.org`: the saisie API, the histories, the renditions.
    Gw,
    /// `www.geneanet.org`: the media collection.
    Www,
}

fn host_of(request: &GeneanetRequest) -> Host {
    match request.kind {
        GeneanetRequestKind::MediaCollection => Host::Www,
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
    /// A page loaded; `signed_in` when the media API answered.
    Page { signed_in: bool },
    /// A page of `gw.geneanet.org` said what it knows of the tree.
    Tree {
        base: Option<String>,
        sosa_reference: Option<i32>,
    },
    /// A saisie call's or a history page's answer.
    Reply(script::SyncAnswer),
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
    host: Host,
    /// Whether a navigation is under way, whose page runs the queue.
    loading: bool,
    queued: Vec<GeneanetRequest>,
    /// The id of the media collection's request, while it runs.
    collection: Option<u32>,
    /// The ids of the media being fetched, by address.
    fetches: HashMap<String, u32>,
    /// When each saisie call and history page was handed to the page, by
    /// id: its answer logs how long it took, the page's pacing included.
    sent: HashMap<u32, Instant>,
    /// When the window was hidden for the next link or sync; `None` in use.
    parked: Option<Instant>,
    /// Hidden while a reused window checks its session: shown only if
    /// Geneanet asks to sign in again.
    hidden: bool,
    /// Shown, parked, as a browser on a page the user acts on themselves:
    /// it never expires while shown.
    browsing: bool,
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
            host: Host::Www,
            loading: false,
            queued: Vec::new(),
            collection: None,
            fetches: HashMap::new(),
            sent: HashMap::new(),
            parked: None,
            hidden: false,
            browsing: false,
            browse_to: None,
        }
    }

    /// When the window was parked; `None` while a link or sync uses it.
    pub fn parked_since(&self) -> Option<Instant> {
        self.parked
    }

    /// Hides the window for the next link or sync, keeping its session in
    /// memory; whatever the last conversation left running is forgotten.
    pub fn park(&mut self) {
        if self.parked.is_some() {
            return;
        }
        self.window.set_visible(false);
        self.parked = Some(Instant::now());
        self.queued.clear();
        self.collection = None;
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
        self.parked = None;
        self.browsing = false;
        self.browse_to = None;
        self.hidden = true;
        self.signed_in = false;
        self.ready = false;
        self.send(SyncWindowEvent::Opened);
        self.go(Host::Www);
    }

    /// Shows the window, parked, as a browser on the page where Geneanet
    /// replaces the tree with a file, for the user to send it themselves:
    /// it keeps its session and says nothing to anyone; a window not yet
    /// signed in goes there once signed in.
    pub fn browse_replacement(&mut self) {
        self.park();
        self.browsing = true;
        if self.signed_in {
            self.navigate(REPLACE_TREE_URL);
        } else {
            self.browse_to = Some(REPLACE_TREE_URL);
        }
        self.show_browser();
    }

    /// Whether the user browses the window, parked and shown.
    pub fn browsing(&self) -> bool {
        self.browsing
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
        if self.parked.is_some() {
            if let Said::Page { signed_in: true } = said
                && let Some(url) = self.browse_to.take()
            {
                self.signed_in = true;
                self.navigate(url);
            }
            return;
        }
        match said {
            Said::Page { signed_in } => self.page(signed_in),
            Said::Tree {
                base,
                sosa_reference,
            } => self.tree(base, sosa_reference),
            Said::Reply(reply) => {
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
            self.status(&self.strings.reading_list.clone());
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
            self.run_queued();
        }
    }

    /// Runs a step's requests.
    pub fn run(&mut self, requests: Vec<GeneanetRequest>) {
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
                GeneanetRequestKind::Saisie | GeneanetRequestKind::History
            ) {
                self.sent.insert(request.id, Instant::now());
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
                GeneanetRequestKind::MediaCollection => {
                    self.collection = Some(request.id);
                    self.status(&self.strings.matching.clone());
                    self.eval(&script::ipc_collection());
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

    fn status(&self, message: &str) {
        if self.ready {
            self.eval(&script::status_overlay(
                &self.strings.heading,
                message,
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
    fn the_collection_runs_on_www_and_everything_else_on_gw() {
        assert_eq!(
            host_of(&request(GeneanetRequestKind::MediaCollection)),
            Host::Www
        );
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
    fn a_parked_window_is_reused_within_its_delay_and_never_past_it() {
        let parked = Instant::now();
        let soon = parked + Duration::from_secs(60);
        let late = parked + PARKED_FOR;
        assert_eq!(opening(false, None, soon), Opening::New);
        assert_eq!(opening(false, Some(Some(parked)), soon), Opening::Reuse);
        assert_eq!(opening(false, Some(Some(parked)), late), Opening::New);
        assert!(!expired(parked, soon));
        assert!(expired(parked, late));
        // A clock read before the parking is no time at all.
        assert!(!expired(soon, parked));
    }

    #[test]
    fn a_window_in_use_or_the_imports_refuses_another_link_or_sync() {
        let now = Instant::now();
        assert_eq!(opening(false, Some(None), now), Opening::Busy);
        assert_eq!(opening(true, None, now), Opening::Busy);
        assert_eq!(opening(true, Some(Some(now)), now), Opening::Busy);
    }

    #[test]
    fn a_failed_medium_answers_its_error_without_status() {
        let failed = answer(3, None, Some("HTTP 404".to_owned()));
        assert_eq!((failed.id, failed.status), (3, None));
        assert_eq!(answer(4, Some("AA==".to_owned()), None).status, Some(200));
    }
}
