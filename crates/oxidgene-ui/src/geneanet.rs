//! The seam between the import wizard and a Geneanet login window.
//!
//! The login step of the wizard needs something this crate cannot do and must not
//! know how to do: open a second browser window on geneanet.org, let the user
//! sign in, and issue the collection requests *from inside it*. That is a
//! `wry`/`tao` job, and pulling `dioxus-desktop` in here would make the whole
//! UI unbuildable for the web target.
//!
//! So the wizard declares what it needs and the desktop binary supplies it.
//! [`GeneanetBridge`] is put into the Dioxus context by
//! `oxidgene-desktop`; the web build provides none, `use_geneanet_bridge`
//! returns `None`, and the step renders the "this needs the desktop app"
//! explanation instead of a button that could not work.
//!
//! # Why *every* request comes from the window rather than from Rust
//!
//! geneanet.org sits behind Cloudflare, which challenges clients on their
//! TLS/HTTP2 fingerprint. Measured against the live site: no direct download
//! succeeds, whatever the cookie and whatever the stack. So this is not an
//! optimisation and not a preference — the window is the only place the bytes
//! can come from, for the media as much as for the metadata.
//!
//! Issuing the requests in a real browser engine, on the user's own session,
//! against their own data, is not a way around that check: it is the thing the
//! check is asking for. See `docs/geneanet-media-import.md` §8.

use std::collections::HashMap;
use std::sync::Arc;

use dioxus::prelude::*;
use futures_channel::mpsc::UnboundedSender;

/// What the login window reports back as it goes.
///
/// A channel rather than a callback: the window runs on the platform event
/// loop, not on Dioxus's, so what crosses between them has to be `Send`.
#[derive(Debug, Clone)]
pub enum GeneanetEvent {
    /// The window is open and waiting for the user to sign in.
    Opened,
    /// The session is established; collection is starting.
    SignedIn,
    /// Stage 1 — reading the photo list. `total` is 0 until known.
    Collecting { done: usize, total: usize },
    /// Stage 2 — asking Geneanet each photo's exact byte length, which is what
    /// the archives are matched against.
    Sizing { done: usize, total: usize },
    /// Everything gathered. `collection` is the JSON the server turns into a
    /// manifest; `deposit_sizes` is stage 2's output. The session itself
    /// stays in the window, which fetches what the archives do not cover.
    Collected {
        collection: String,
        deposit_sizes: HashMap<i64, u64>,
        account: Option<String>,
        /// How many media the account actually holds — pages included.
        ///
        /// Reported rather than inferred: `deposit_sizes` only covers the
        /// single-page deposits that could be measured, so using its length
        /// would undercount an account with documents in it.
        photo_count: usize,
    },
    /// One medium came back from the window, written to disk.
    ///
    /// A **path**, not the bytes. The gather only runs on the desktop, where
    /// the server is in-process and shares the filesystem, so carrying several
    /// hundred pictures through the UI and back out in a request body would
    /// buffer them three times over and inflate them by a third on the way —
    /// the same reasoning that makes the archives step hand over archive paths.
    ///
    /// `error` is set instead when that one could not be fetched; the run
    /// carries on and the import reports it as skipped.
    Fetched {
        url: String,
        path: Option<String>,
        error: Option<String>,
    },
    /// Progress through a fetch batch.
    Fetching { done: usize, total: usize },
    /// Every URL of the batch has been attempted.
    FetchDone,
    /// The user closed the window before signing in. Not an error — the step
    /// simply returns to its initial state.
    Cancelled,
    /// The window could not go on. A reason rather than a message: the
    /// desktop binary has no translation tables, the wizard words it.
    Failed(GeneanetFailure),
}

/// Why the login window stopped, as the wizard tells the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeneanetFailure {
    /// A second window was asked for while one is open.
    AlreadyOpen,
    /// Media were asked for after the window was closed.
    WindowClosed,
    /// The window finished without having read a collection.
    NoCollection,
    /// The collection script failed in the page.
    CollectionFailed,
    /// Geneanet returned a collection shape OxidGene cannot read.
    InvalidCollection,
}

impl GeneanetFailure {
    /// The translation key of the message the wizard shows.
    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::AlreadyOpen => "geneanet.error_window_open",
            Self::WindowClosed => "geneanet.error_window_closed",
            Self::NoCollection => "geneanet.error_no_collection",
            Self::CollectionFailed => "geneanet.error_collection_failed",
            Self::InvalidCollection => "geneanet.error_collection_invalid",
        }
    }
}

/// What the login window puts on screen, already translated.
///
/// The window is opened by the desktop binary, which has no access to the
/// UI's translation tables — so the wizard hands it the finished strings
/// rather than keys. Nothing here is a number: the modal owns the progress
/// bars, and two counters for one operation could only disagree.
#[derive(Debug, Clone)]
pub struct WindowStrings {
    /// The window's own title bar.
    pub title: String,
    /// Heading of the status panel, once signing in is done.
    pub heading: String,
    /// Shown while the person↔photo list is being read.
    pub reading_list: String,
    /// Shown while photos are being matched against the local archives.
    pub matching: String,
    /// The line telling the user that closing the window cancels.
    pub cancel_hint: String,
    /// Shown once collection is done and the window is only being kept for the
    /// import — otherwise the panel would go on claiming to be working.
    pub idle: String,
    /// Shown while the Geneanet tree is being replaced.
    pub replacing: String,
}

/// What the synchronisation's window does on the operations of the user's
/// Geneanet tree, answered as a request is
/// ([`SyncWindowEvent::Answer`]; docs/geneanet-sync.md §9.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeOperation {
    /// Reads `path`, or sends it the JSON `body`; answered with the bytes,
    /// base64-encoded.
    Request { path: String, body: Option<String> },
    /// Replaces the tree with a `.gw` file, base64-encoded, by the form of
    /// Geneanet's page; answered once Geneanet took the file.
    Replace { gw_base64: String },
}

/// A page of the user's Geneanet tree shown for them to act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreePage {
    /// Where Geneanet replaces the tree with a file.
    Replace,
    /// Where Geneanet lists the documents whose person it lost.
    Repair,
}

/// A file kept of a replacement, in the folder [`GeneanetCollector::kept_folder`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeptFile {
    /// The export of the Geneanet tree before it, in Geneanet's ZIP archive.
    Before,
    /// The file OxidGene replaced it with.
    Sent,
}

/// How much the login window has to collect.
///
/// The byte lengths are the expensive half of the login step — one `HEAD` per
/// single-page deposit, several hundred on a real account — and they exist for
/// exactly one purpose: matching a photo against the user's data archives. An
/// import that keeps Geneanet's renditions has no archive to match against, so
/// asking for them would be several hundred requests spent on an answer
/// nothing reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Collect {
    /// The media list alone: who is on which view, the boxes drawn round them,
    /// and every rendition URL. Enough for a renditions import.
    ListOnly,
    /// The list, then each single-page deposit's exact byte length.
    ListAndSizes,
}

/// What the synchronisation's window reports (docs/geneanet-sync.md §5,
/// §6.1).
#[derive(Debug, Clone)]
pub enum SyncWindowEvent {
    /// The window is open, on Geneanet's sign-in when the user is signed
    /// out.
    Opened,
    /// The window reached a page of the user's tree on `gw.geneanet.org`:
    /// its base name, and its Sosa reference when the page gave it.
    Ready {
        base: String,
        sosa_reference: Option<i32>,
    },
    /// The media collection read something more.
    Collecting,
    /// One request's answer.
    Answer(oxidgene_contract::geneanet_sync::GeneanetAnswer),
    /// The user closed the window.
    Cancelled,
    /// The window could not go on.
    Failed(GeneanetFailure),
}

/// Opens the Geneanet login window and drives the collection.
///
/// Implemented by `oxidgene-desktop`: what the UI cannot do for itself,
/// the import's collection and the synchronisation's requests.
pub trait GeneanetCollector: Send + Sync {
    /// Opens the window for a link or a sync: the user signs in, then the
    /// window goes to their tree and reports [`SyncWindowEvent::Ready`].
    /// `base` is the linked tree's base name, `None` for a link.
    fn open_sync(
        &self,
        events: UnboundedSender<SyncWindowEvent>,
        strings: WindowStrings,
        base: Option<String>,
    );

    /// Runs a step's requests in the window opened by
    /// [`Self::open_sync`], each answered by a [`SyncWindowEvent::Answer`].
    fn run_sync(&self, requests: Vec<oxidgene_contract::geneanet_sync::GeneanetRequest>);

    /// Ends a link's or a sync's use of the window: it is hidden, its
    /// session kept in memory for the next [`Self::open_sync`], which shows
    /// it only to sign in again; it goes on quitting, after a delay without
    /// use, or on [`Self::close`] (docs/geneanet-sync.md §11.2).
    fn park_sync(&self);

    /// Runs an operation in the window opened by [`Self::open_sync`],
    /// answered by a [`SyncWindowEvent::Answer`] of the same `id`.
    fn run_operation(&self, id: u32, operation: TreeOperation);

    /// Keeps a file of the replacement of the tree `base`, for its user
    /// alone; whether it could.
    fn keep_file(&self, base: &str, kind: KeptFile, bytes: &[u8]) -> bool;

    /// The folder of the files kept, as the user is told of it.
    fn kept_folder(&self) -> String;

    /// Shows the synchronisation's window as a browser on a page of the
    /// user's tree, for them to act there themselves (docs/geneanet-sync.md
    /// §9.2): the parked window, signed in, when there is one, else a new
    /// one, which goes there once the user signed in. It keeps its session
    /// while shown, and the next [`Self::open_sync`] takes it.
    fn open_page(&self, strings: WindowStrings, page: TreePage);

    /// Opens the window and reports progress on `events` until it sends a
    /// terminal event ([`GeneanetEvent::Collected`],
    /// [`GeneanetEvent::Cancelled`] or [`GeneanetEvent::Failed`]).
    ///
    /// `collect` decides whether the sizing pass runs at all; with
    /// [`Collect::ListOnly`] the reported `deposit_sizes` are empty.
    fn start(
        &self,
        events: UnboundedSender<GeneanetEvent>,
        strings: WindowStrings,
        collect: Collect,
    );

    /// Fetches media bytes through the window that is already signed in.
    ///
    /// Every direct download is challenged by Cloudflare whatever the cookie,
    /// so this is not an optimisation — it is the only way the bytes arrive.
    /// Reports one [`GeneanetEvent::Fetched`] per URL and a final
    /// [`GeneanetEvent::FetchDone`].
    ///
    /// The window must still be open; the wizard keeps it so until the import
    /// finishes rather than closing it after collection.
    fn fetch(&self, urls: Vec<String>, events: UnboundedSender<GeneanetEvent>);

    /// Closes the window, the synchronisation's parked one included; the
    /// profile keeps the sign-in.
    ///
    /// It is deliberately *not* closed when collection ends — the import
    /// fetches through the same session — so the wizard says when it is done
    /// with it: the import finished, or the modal was dismissed.
    fn close(&self);

    /// Closes the window and deletes its profile, the sign-in to Geneanet
    /// with it: unlinking the tree signs out (docs/geneanet-sync.md §11.2).
    fn sign_out(&self);
}

/// Context handle the wizard looks for.
///
/// Cloneable and cheap: it is read on every render of the Geneanet tab, which
/// only wants to know whether the capability exists at all.
#[derive(Clone)]
pub struct GeneanetBridge(Arc<dyn GeneanetCollector>);

impl GeneanetBridge {
    pub fn new(collector: Arc<dyn GeneanetCollector>) -> Self {
        Self(collector)
    }

    pub fn start(
        &self,
        events: UnboundedSender<GeneanetEvent>,
        strings: WindowStrings,
        collect: Collect,
    ) {
        self.0.start(events, strings, collect);
    }

    pub fn fetch(&self, urls: Vec<String>, events: UnboundedSender<GeneanetEvent>) {
        self.0.fetch(urls, events);
    }

    pub fn close(&self) {
        self.0.close();
    }

    pub fn sign_out(&self) {
        self.0.sign_out();
    }

    pub fn open_sync(
        &self,
        events: UnboundedSender<SyncWindowEvent>,
        strings: WindowStrings,
        base: Option<String>,
    ) {
        self.0.open_sync(events, strings, base);
    }

    pub fn run_sync(&self, requests: Vec<oxidgene_contract::geneanet_sync::GeneanetRequest>) {
        self.0.run_sync(requests);
    }

    pub fn park_sync(&self) {
        self.0.park_sync();
    }

    pub fn run_operation(&self, id: u32, operation: TreeOperation) {
        self.0.run_operation(id, operation);
    }

    pub fn keep_file(&self, base: &str, kind: KeptFile, bytes: &[u8]) -> bool {
        self.0.keep_file(base, kind, bytes)
    }

    pub fn kept_folder(&self) -> String {
        self.0.kept_folder()
    }

    pub fn open_page(&self, strings: WindowStrings, page: TreePage) {
        self.0.open_page(strings, page);
    }
}

impl std::fmt::Debug for GeneanetBridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GeneanetBridge")
    }
}

/// The bridge, if this build has one.
///
/// `None` on the web target, and on any desktop build that did not install
/// one. The wizard treats both the same way — it says the step needs the
/// desktop app rather than offering a button that cannot work.
pub fn use_geneanet_bridge() -> Option<GeneanetBridge> {
    try_use_context::<GeneanetBridge>()
}

/// How often a wait on a Geneanet window wakes.
const WAKE_MS: u32 = 200;

/// The next message of a Geneanet window, `None` once it is gone; every
/// wait on one, the import's and the synchronisation's, reads through it.
///
/// The desktop's window hands what its page says over on the application's
/// event loop, which runs only when something happens: a page answering is
/// not such a thing (its IPC callback runs inside GTK's iteration, and an
/// idle loop then waits for the next event without calling the
/// application), so an answer waited for the next mouse move, minutes at a
/// time (observed 2026-12-15). Waking every 200 ms while waiting is
/// what makes the loop run, take what the page said and pass on what the
/// UI queued since.
pub async fn next_from_window<T>(
    rx: &mut futures_channel::mpsc::UnboundedReceiver<T>,
) -> Option<T> {
    use futures_util::StreamExt as _;
    use futures_util::future::{Either, select};
    loop {
        let tick = std::pin::pin!(crate::utils::sleep_ms(WAKE_MS));
        if let Either::Left((message, _)) = select(rx.next(), tick).await {
            return message;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{DateStyle, I18n, Language};

    /// Every reason the login window can stop with is worded in each built-in
    /// language, rather than shown as English text from the desktop binary.
    #[test]
    fn every_failure_is_translated() {
        for failure in [
            GeneanetFailure::AlreadyOpen,
            GeneanetFailure::WindowClosed,
            GeneanetFailure::NoCollection,
            GeneanetFailure::CollectionFailed,
            GeneanetFailure::InvalidCollection,
        ] {
            for language in Language::builtins() {
                let i18n = I18n(language, DateStyle::DEFAULT);
                assert!(
                    i18n.try_t(failure.i18n_key()).is_some(),
                    "{failure:?} in {}",
                    language.code()
                );
            }
        }
    }
}
