//! Application shell and layout.
//!
//! [`AppShell`] holds the state and styles shared by the whole application
//! above the router; [`Layout`] wraps all routed pages with a consistent
//! header/nav and renders the active route via [`Outlet`].

use dioxus::prelude::*;
use std::sync::LazyLock;

use crate::components::{
    account_nav, clamp, history_nav, remote_media, resource_view, toast, tree_cache,
};
use crate::i18n;
use crate::router::Route;

/// The logo (a 64×64 resize), embedded as the PNG itself.
const LOGO_PNG: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/brand/logo_64.png"
));

/// The logo as a data URL, encoded the first time a page draws it.
pub fn logo_data_url() -> &'static str {
    static URL: LazyLock<String> = LazyLock::new(|| crate::utils::png_data_url(LOGO_PNG));
    &URL
}

/// Stop a resized `<textarea>` from stranding its own text.
///
/// A textarea keeps the scroll offset it had while the user drags its grip
/// taller. Once the note is shorter than the new box there is nothing left to
/// scroll back with — no scrollbar, no wheel travel — so the offset can never
/// be undone and the first lines stay clipped above the top edge. That reads
/// as lost text. Re-clamping the offset on every size change puts it back.
///
/// The observer is attached the first time the user focuses a given textarea
/// rather than to all of them up front: the modals mount their fields lazily,
/// and re-scanning the DOM on every Dioxus mutation would cost far more than
/// the handful of fields anyone actually edits.
pub fn use_init_textarea_resize_clamp() {
    use_effect(move || {
        clamp::textareas();
    });
}

/// Everything the whole application shares, rendered once above the router.
///
/// The router draws each route's layout from that route's own template, so
/// [`Layout`] is torn down and mounted again on every navigation between
/// routes. State provided there started over each time: the language fell
/// back to English until it was detected again, the theme to the default
/// one, and the tree and pedigree view caches emptied, so the pedigree came
/// back on the tree's root. Held here, it lives as long as the window, and
/// the stylesheet is parsed once instead of on every navigation.
#[component]
pub fn AppShell() -> Element {
    let (lang_signal, language) = i18n::use_init_language();
    // The document says which language it is written in, as assistive
    // technology and the engine's own hyphenation and spelling need.
    use_effect(move || {
        crate::browser::page::set_language(lang_signal().code());
    });
    // The crash message is kept in the reader's language where a panic hook
    // reaches it: nothing can be translated once the application stopped.
    use_effect(move || crate::crash::remember(&i18n::I18n::new(lang_signal())));
    // After the language, which an account may choose (web build only).
    crate::account::use_init_account();
    let _sort_particles = crate::prefs::use_init_sort_particles();
    let _pedigree_defaults = crate::prefs::use_init_pedigree_defaults();
    let _pedigree_theme = crate::prefs::use_init_pedigree_theme();
    let _pedigree_view = crate::prefs::use_init_pedigree_view();
    let _date_style = crate::prefs::use_init_date_style();
    let _entry_options = crate::prefs::use_init_entry_options();
    let theme = crate::theme::use_init_theme();
    use_init_textarea_resize_clamp();
    let _writes = crate::writes::use_init_write_generations();
    let _tree_cache = tree_cache::use_init_tree_cache();
    let _view_cache = tree_cache::use_init_view_state_cache();
    let _current_person = tree_cache::use_init_current_person();
    // Before the router, which takes the history it finds above it.
    let _history = crate::nav_history::use_init_app_history();
    history_nav::use_init_history_list();
    toast::use_init_toasts();
    // Once the desktop's check of its database file has run.
    crate::database_check::use_dangling_rows_toast();
    resource_view::use_init_connectivity();
    remote_media::use_init_remote_media();

    // The palette is a block of custom properties, so it can be recomputed
    // and swapped on its own: the stylesheet below never changes, and
    // switching theme repaints without reparsing five thousand rules. It is
    // unlayered, so it outranks the layered stylesheet (`styles/layers.css`).
    let palette = use_memo(move || theme.read().active().css());
    // Paper gets the light palette whatever the screen shows; it follows the
    // active one so that it overrides it for print media only.
    let print_palette = use_hook(crate::components::print::print_palette_css);
    crate::components::print::use_init_print();

    rsx! {
        style { {palette()} }
        style { {print_palette} }
        style { {crate::styles::FONT_FACES.as_str()} }
        {crate::styles::stylesheet()}
        // Nothing translated is drawn before the language is settled.
        if language.get() {
            Router::<Route> {}
            history_nav::HistoryListHost {}
        }
        toast::ToastOutlet {}
    }
}

/// Shared layout rendered around every page.
///
/// Contains a navigation bar (shown only on Home / AppSettings) and an
/// [`Outlet`] for the matched child route. It is remounted on every
/// navigation between routes, so it holds no state: see [`AppShell`].
#[component]
pub fn Layout() -> Element {
    let route = use_route::<Route>();
    let account = crate::account::use_account();
    // Remounted on every navigation: a refusal counted since the mount is
    // this page's.
    let crate::account::AnonymousRefusals(refusals) = use_context();
    let at_mount = use_hook(|| *refusals.peek());
    let gate = crate::account::gate(&account.read(), &route, refusals() > at_mount);
    let tree_id = route
        .tree_id()
        .and_then(|tree| tree.parse::<uuid::Uuid>().ok());
    let tree_key = tree_id.map(|tree| tree.to_string()).unwrap_or_default();
    let app_nav_label = i18n::use_i18n().t("a11y.app_nav");

    rsx! {
        // What the viewer may do with the tree on screen, read once for the
        // page and every component in it (docs/authorization.md §11).
        crate::permissions::TreePermissionsProvider { key: "{tree_key}", tree_id,
          // Which tree's pictures the page draws, for the remote gate
          // (docs/cross-cutting.md §7.2).
          remote_media::RemoteMediaScope { tree_id,
            if route.shows_navbar() {
                nav { class: "app-nav", aria_label: app_nav_label,
                    div { class: "nav-start",
                        history_nav::HistoryNav {}
                        Link { to: Route::Home {}, class: "nav-logo",
                            img {
                                src: logo_data_url(),
                                alt: "OxidGene",
                                class: "nav-logo-img",
                            }
                        }
                    }
                    account_nav::AccountNav {}
                }
            }

            if tree_id.is_some() && gate == crate::account::Gate::Open {
                account_nav::VisitorBanner {}
            }
            main { class: "app-main",
                match gate {
                    crate::account::Gate::Open => rsx! { Outlet::<Route> {} },
                    crate::account::Gate::SignIn => rsx! { account_nav::SignInRequired {} },
                }
            }
          }
        }
        account_nav::AccountPrompts {}
    }
}
