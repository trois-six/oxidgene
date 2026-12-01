//! The seam between the window and the check of the desktop's database file
//! (`docs/architecture.md` §8.4, `docs/ui-app-settings.md` §2).
//!
//! At every start the desktop checks its database file in the background.
//! A row naming a row that does not exist does not stop the application —
//! the file is still copied and written — but the reader is told: a toast
//! once the check has run, and a notice at the top of App Settings for as
//! long as the application runs on that file. The check is the desktop's
//! alone, so, like the print dialog ([`crate::components::print`]), the
//! capability is a trait the desktop binary implements and puts into the
//! Dioxus context; the web build provides none and says nothing.

use std::sync::Arc;

use dioxus::prelude::*;
use futures_util::future::BoxFuture;

use crate::i18n::use_i18n;

/// What the check of the database file run at start found.
///
/// Implemented by `oxidgene-desktop`.
pub trait DatabaseCheck: Send + Sync {
    /// The rows of the file naming a row that does not exist, once the
    /// check has run: the future resolves when it has.
    fn dangling(&self) -> BoxFuture<'static, usize>;
}

/// Context handle the window reads the check through.
#[derive(Clone)]
pub struct DatabaseCheckBridge(Arc<dyn DatabaseCheck>);

impl DatabaseCheckBridge {
    pub fn new(check: Arc<dyn DatabaseCheck>) -> Self {
        Self(check)
    }
}

impl std::fmt::Debug for DatabaseCheckBridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DatabaseCheckBridge")
    }
}

/// The dangling rows the check found, `None` while it runs and on a build
/// without the check. Not a page's load: the check runs on its own time,
/// and nothing on the page waits for it.
pub fn use_dangling_rows() -> Option<usize> {
    let bridge = try_use_context::<DatabaseCheckBridge>();
    let mut found = use_signal(|| None);
    use_hook(move || {
        if let Some(bridge) = bridge {
            spawn(async move {
                let dangling = bridge.0.dangling().await;
                found.set(Some(dangling));
            });
        }
    });
    found()
}

/// Raise, once the check has run, the toast saying the file holds rows
/// naming rows that do not exist: called once, by the shell.
pub fn use_dangling_rows_toast() {
    let i18n = use_i18n();
    let toasts = crate::components::toast::use_toasts();
    let dangling = use_dangling_rows();
    let mut told = use_signal(|| false);
    use_effect(move || {
        if let Some(count) = dangling.filter(|count| *count > 0)
            && !*told.peek()
        {
            told.set(true);
            toasts.warning(dangling_message(&i18n, count));
        }
    });
}

/// The sentence both the toast and the notice say.
pub fn dangling_message(i18n: &crate::i18n::I18n, count: usize) -> String {
    i18n.t_plural("database.dangling", count)
}
