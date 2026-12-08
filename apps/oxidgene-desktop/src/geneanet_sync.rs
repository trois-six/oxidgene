//! The synchronisation's Geneanet window (docs/geneanet-sync.md §2, §5,
//! §6.1): the user signs in, the window goes to their tree on
//! `gw.geneanet.org`, reads its base name and Sosa reference from the page
//! ([`script::TREE_PROBE`]), then runs each step's requests the server
//! built — saisie calls and history pages on `gw.geneanet.org`, the media
//! collection on `www.geneanet.org`, media bytes on Geneanet's hosts — and
//! hands each answer back to the UI.
//!
//! The requests run in the page, on the user's session, paced by the page
//! itself (one at a time, a second apart: `script::ipc_saisie`). The window
//! moves between the two hosts when a step needs the other, and runs the
//! step once the page has loaded. Nothing here reads, stores or logs a
//! cookie, a key or an answer.

use std::collections::HashMap;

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

/// The media manager, where the media collection runs.
const MEDIA_URL: &str = "https://www.geneanet.org/media/manager";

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
        }
    }

    fn send(&self, event: SyncWindowEvent) {
        let _ = self.events.unbounded_send(event);
    }

    /// The user closed the window.
    pub fn cancelled(&self) {
        self.send(SyncWindowEvent::Cancelled);
    }

    /// Takes what a script said.
    pub fn said(&mut self, said: Said) {
        match said {
            Said::Page { signed_in } => self.page(signed_in),
            Said::Tree {
                base,
                sosa_reference,
            } => self.tree(base, sosa_reference),
            Said::Reply(reply) => self.answer(GeneanetAnswer {
                id: u32::try_from(reply.id).unwrap_or(u32::MAX),
                status: reply.status,
                data: reply.data,
                error: reply.error,
            }),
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
            self.window.set_title(&self.strings.title);
            self.window.set_inner_size(LogicalSize::new(420.0, 260.0));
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
        if self.webview.load_url(&url).is_err() {
            warn!(
                error = "window_navigation",
                "could not move the Geneanet window"
            );
            self.send(SyncWindowEvent::Failed(GeneanetFailure::WindowClosed));
        }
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
    fn a_failed_medium_answers_its_error_without_status() {
        let failed = answer(3, None, Some("HTTP 404".to_owned()));
        assert_eq!((failed.id, failed.status), (3, None));
        assert_eq!(answer(4, Some("AA==".to_owned()), None).status, Some(200));
    }
}
