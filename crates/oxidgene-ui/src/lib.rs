//! OxidGene frontend library — shared Dioxus components for web and desktop.
//!
//! This crate provides:
//! - [`api::ApiClient`] — typed HTTP client for the backend REST API
//! - [`router::Route`] — compile-time-checked routing
//! - [`components`] — shared layout and reusable UI widgets
//! - [`pages`] — one component per route
//! - [`theme`] — the colour palette, built in or supplied by the user
//! - [`App`] — top-level application component

pub mod account;
pub mod api;
pub mod archive_viewer;
pub mod assistant;
pub mod backoff;
pub mod browser;
pub mod components;
pub mod crash;
pub mod database_check;
pub mod date_words;
pub mod geneanet;
pub mod gesture;
pub mod i18n;
pub mod image_host;
pub mod listeners;
pub mod nav_history;
pub mod notifications;
pub mod pages;
pub mod permissions;
pub mod placeholder;
pub mod prefs;
pub mod router;
pub mod shared;
pub mod sharing;
pub mod styles;
pub mod theme;
pub mod ui_observability;
pub mod utils;
pub mod writes;

use dioxus::prelude::*;

/// Top-level application component.
///
/// Renders the [`router::Route`] router inside the application shell, which
/// holds the state every page shares.  The caller must provide an
/// [`api::ApiClient`] in the Dioxus context *before* launching.
#[component]
pub fn App() -> Element {
    rsx! {
        components::layout::AppShell {}
    }
}
