//! Dioxus router definition for the OxidGene frontend.
//!
//! Uses [`dioxus_router::Routable`] to define typed, compile-time-checked
//! routes.  The [`Route`] enum is consumed by both web and desktop targets.

use dioxus::prelude::*;

use crate::pages::search_query::SearchQuery;
pub use routes::Route;

/// The route enum alone, so that the one lint exception its derive needs
/// covers nothing else.
mod routes {
    // `Routable`'s derive (dioxus-router-macro 0.7.10, the latest 0.7)
    // wraps every segment's parse error in its route error with
    // `.map_err(|err| …(err))`. A `String` segment parses infallibly, so
    // `err` is `Infallible` and, from Rust 1.100, `unreachable_code` flags
    // that call. The code is generated, an `#[expect]` would be unfulfilled
    // on the stable toolchain, and an attribute on the enum does not reach
    // the impls the derive writes beside it: an inner allow on this module,
    // which holds the enum and nothing else, is the narrowest scope.
    #![allow(
        unreachable_code,
        reason = "Routable's derive maps the Infallible parse error of String segments"
    )]

    use dioxus::prelude::*;

    use crate::pages::search_query::SearchQuery;
    use crate::pages::statistics::Statistics;
    use crate::pages::tools::Tools;
    use crate::pages::{
        app_settings::{AppSettings, AppSettingsSection},
        couple_detail::CoupleDetail,
        dictionary::Dictionary,
        home::{Home, Invitations},
        kinship::Kinship,
        media_viewer::Media,
        not_found::NotFound,
        person_detail::PersonDetail,
        person_history::PersonHistory,
        search_results::SearchResults,
        settings::Settings,
        tree_detail::TreeDetail,
        unsubscribe::Unsubscribe,
    };

    /// All application routes.
    ///
    /// The `#[layout(Layout)]` attribute wraps matched routes in the shared
    /// [`crate::components::layout::Layout`] component, which renders a
    /// navigation bar and an [`Outlet`].
    #[derive(Debug, Clone, PartialEq, Routable)]
    pub enum Route {
        /// Application layout wrapper — all routes below share this chrome.
        #[layout(crate::components::layout::Layout)]
        //
        /// Home / landing page.
        #[route("/")]
        Home {},

        /// Where an invitation's link leads (docs/authorization.md §6.2): the
        /// homepage, whose invitations the user accepts or declines.
        #[route("/invitations")]
        Invitations {},

        /// Detail view for a single tree (shows persons, families, etc.).
        /// Optional `person` query param to focus on a specific person.
        #[route("/trees/:tree_id?:person")]
        TreeDetail {
            tree_id: String,
            person: Option<String>,
        },

        /// Search results page for a tree. The query holds the whole search —
        /// names, filters, order, view and page — so that the address is the
        /// search (docs/ui-search-results.md §1.1); its `origin` records which
        /// view the search was launched from ("person" for the person-detail
        /// page, empty/anything else for the pedigree view), so clicking a
        /// result returns to that same view.
        #[route("/trees/:tree_id/search?:..query")]
        SearchResults { tree_id: String, query: SearchQuery },

        /// Detail view for a person within a tree.
        #[route("/trees/:tree_id/persons/:person_id")]
        PersonDetail { tree_id: String, person_id: String },

        /// Every recorded version of a person, compared side by side.
        #[route("/trees/:tree_id/persons/:person_id/history")]
        PersonHistory { tree_id: String, person_id: String },

        /// Couple view: both spouses of a family side by side, and what they
        /// share across the two.
        #[route("/trees/:tree_id/couples/:family_id")]
        CoupleDetail { tree_id: String, family_id: String },

        /// How two persons of a tree are related, generation by generation.
        /// `to` is empty until a second person is chosen.
        #[route("/trees/:tree_id/kinship?:from&:to")]
        Kinship {
            tree_id: String,
            from: String,
            to: String,
        },

        /// Dictionary page for a tree: family names, sources, places,
        /// occupations and the rest, one tab each. The segments after
        /// `dictionary` name the tab and what it opens on — `sources`,
        /// `places/:place_id`, `tags/:tag` (docs/ui-dictionary.md §14) — and
        /// are one route, so that a tab is chosen without the page being
        /// mounted again.
        #[route("/trees/:tree_id/dictionary/:..path")]
        Dictionary { tree_id: String, path: Vec<String> },

        /// One document of a tree, in the media viewer (the Tags tab links to it).
        #[route("/trees/:tree_id/media/:media_id")]
        Media { tree_id: String, media_id: String },

        /// Statistics page for a tree: heat map of places, charts per period and
        /// notable records, one tab each. The tab is the segment after
        /// `statistics`, none for the one the viewer left it on.
        #[route("/trees/:tree_id/statistics/:..tab")]
        Statistics { tree_id: String, tab: Vec<String> },

        /// Tools page for a tree: anomalies, ancestry completeness, potential
        /// duplicates and date tools, one tab each. The tab is the segment after
        /// `tools`, none for the one the viewer left it on.
        #[route("/trees/:tree_id/tools/:..tab")]
        Tools { tree_id: String, tab: Vec<String> },

        /// Settings page for a tree.
        #[route("/trees/:tree_id/settings")]
        Settings { tree_id: String },

        /// The settings: the device's preferences and, in the web build's
        /// `oidc` mode, the signed-in user's account and an administrator's
        /// instance (docs/ui-app-settings.md).
        #[route("/settings")]
        AppSettings {},

        /// The settings, open on the section `section` names.
        #[route("/settings/:section")]
        AppSettingsSection { section: String },

        /// Where a mail's unsubscribe link leads (docs/messaging.md §2.3): the
        /// web build's accounts only, without signing in.
        #[route("/unsubscribe?:token")]
        Unsubscribe { token: String },

        /// Catch-all 404 page.
        #[end_layout]
        #[route("/:..segments")]
        NotFound { segments: Vec<String> },
    }
}

impl Route {
    /// The tree the page is about, for every page inside one.
    ///
    /// Deliberately exhaustive, without a catch-all arm: a new tree page has
    /// to be listed here, or it builds without the sidebar buttons that
    /// find their tree through this.
    pub fn tree_id(&self) -> Option<&str> {
        match self {
            Route::TreeDetail { tree_id, .. }
            | Route::SearchResults { tree_id, .. }
            | Route::PersonDetail { tree_id, .. }
            | Route::PersonHistory { tree_id, .. }
            | Route::CoupleDetail { tree_id, .. }
            | Route::Kinship { tree_id, .. }
            | Route::Dictionary { tree_id, .. }
            | Route::Media { tree_id, .. }
            | Route::Statistics { tree_id, .. }
            | Route::Tools { tree_id, .. }
            | Route::Settings { tree_id } => Some(tree_id),
            Route::Home {}
            | Route::Invitations {}
            | Route::AppSettings {}
            | Route::AppSettingsSection { .. }
            | Route::Unsubscribe { .. }
            | Route::NotFound { .. } => None,
        }
    }

    /// The kind of page, as the history lists it before what the page is
    /// about: the page's breadcrumb label where it has one.
    pub fn page_label_key(&self) -> &'static str {
        match self {
            Route::Home {} | Route::Invitations {} => "nav_history.page.home",
            Route::TreeDetail { .. } => "pedigree.breadcrumb",
            Route::SearchResults { .. } => "search.title",
            Route::PersonDetail { .. } => "nav_history.page.person",
            Route::PersonHistory { .. } => "history.breadcrumb",
            Route::CoupleDetail { .. } => "nav_history.page.couple",
            Route::Kinship { .. } => "kinship.breadcrumb",
            Route::Dictionary { .. } => "dictionary.breadcrumb",
            Route::Media { .. } => "dictionary.tab.media",
            Route::Statistics { .. } => "stats.breadcrumb",
            Route::Tools { .. } => "tools.breadcrumb",
            Route::Settings { .. } => "settings.breadcrumb",
            Route::AppSettings {} | Route::AppSettingsSection { .. } => "app_settings.title",
            Route::Unsubscribe { .. } => "unsubscribe.title",
            Route::NotFound { .. } => "not_found.title",
        }
    }

    /// Whether the page shows the navbar above everything else; the others
    /// open on their contextual topbar.
    pub fn shows_navbar(&self) -> bool {
        matches!(
            self,
            Route::Home {}
                | Route::Invitations {}
                | Route::AppSettings {}
                | Route::AppSettingsSection { .. }
                | Route::Unsubscribe { .. }
        )
    }
}

/// A handler pushing the route `route` makes of the tree `tree_id` and the
/// handler's input — a person id, a family id, nothing.
///
/// Built during render, where the router's navigator is reachable.
pub fn push_tree_route<T: 'static>(
    tree_id: &str,
    route: fn(String, T) -> Route,
) -> EventHandler<T> {
    let (nav, tree_id) = (dioxus::router::navigator(), tree_id.to_string());
    EventHandler::new(move |input| {
        nav.push(route(tree_id.clone(), input));
    })
}

/// As [`push_tree_route`], replacing the current entry of the history: for
/// a page whose subject went away, such as a person merged into another.
pub fn replace_tree_route<T: 'static>(
    tree_id: &str,
    route: fn(String, T) -> Route,
) -> EventHandler<T> {
    let (nav, tree_id) = (dioxus::router::navigator(), tree_id.to_string());
    EventHandler::new(move |input| {
        nav.replace(route(tree_id.clone(), input));
    })
}

/// A person's profile in a tree.
pub fn person_route(tree_id: String, person_id: uuid::Uuid) -> Route {
    Route::PersonDetail {
        tree_id,
        person_id: person_id.to_string(),
    }
}

/// A tree's pedigree, centred on `person` when one is given.
pub fn pedigree_route(tree_id: String, person: Option<uuid::Uuid>) -> Route {
    Route::TreeDetail {
        tree_id,
        person: person.map(|person| person.to_string()),
    }
}

/// The search for `last` and `first` in a tree, from the view `origin` names.
pub fn search_route(tree_id: String, last: &str, first: &str, origin: &str) -> Route {
    Route::SearchResults {
        tree_id,
        query: SearchQuery::names(last, first, origin),
    }
}

/// The Dictionary of a tree, open on the tab and the record the segments
/// `path` name (docs/ui-dictionary.md §14); none opens the family names.
pub fn dictionary_route(tree_id: String, path: &[&str]) -> Route {
    Route::Dictionary {
        tree_id,
        path: path.iter().map(|segment| (*segment).to_owned()).collect(),
    }
}

/// A couple's page in a tree.
pub fn couple_route(tree_id: String, family_id: uuid::Uuid) -> Route {
    Route::CoupleDetail {
        tree_id,
        family_id: family_id.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{Route, SearchQuery, dictionary_route};

    #[test]
    fn every_page_under_a_tree_names_it() {
        let tree = || "t".to_string();
        let pages = [
            Route::TreeDetail {
                tree_id: tree(),
                person: None,
            },
            Route::SearchResults {
                tree_id: tree(),
                query: SearchQuery::default(),
            },
            Route::PersonDetail {
                tree_id: tree(),
                person_id: "p".into(),
            },
            Route::PersonHistory {
                tree_id: tree(),
                person_id: "p".into(),
            },
            Route::CoupleDetail {
                tree_id: tree(),
                family_id: "f".into(),
            },
            Route::Kinship {
                tree_id: tree(),
                from: "p".into(),
                to: String::new(),
            },
            dictionary_route(tree(), &["places", "p"]),
            Route::Media {
                tree_id: tree(),
                media_id: "m".into(),
            },
            Route::Statistics {
                tree_id: tree(),
                tab: Vec::new(),
            },
            Route::Tools {
                tree_id: tree(),
                tab: vec!["words".into()],
            },
            Route::Settings { tree_id: tree() },
        ];
        for page in pages {
            assert_eq!(page.tree_id(), Some("t"), "{page:?}");
        }
        assert_eq!(Route::Home {}.tree_id(), None);
        assert_eq!(Route::AppSettings {}.tree_id(), None);
    }

    /// The settings open on a section their address names.
    #[test]
    fn the_settings_open_on_a_requested_section() {
        let plain: Route = "/settings".parse().unwrap();
        assert_eq!(plain, Route::AppSettings {});
        let profile = Route::AppSettingsSection {
            section: "profile".into(),
        };
        assert_eq!(profile.to_string(), "/settings/profile");
        assert_eq!("/settings/profile".parse::<Route>().unwrap(), profile);
    }

    /// A failed sign-in comes back to the home page with its error in the
    /// query, which the home route reads past.
    #[test]
    fn the_home_page_takes_a_sign_in_error_in_its_address() {
        let route: Route = "/?auth_error=signup_closed".parse().unwrap();
        assert_eq!(route, Route::Home {});
    }

    /// The history lists every kind of page by a label each language has.
    #[test]
    fn every_page_is_named_in_the_history() {
        let english = crate::i18n::Language::english().translations();
        for raw in [
            "/",
            "/trees/t?person=p",
            "/trees/t/search?last=a&first=b&origin=",
            "/trees/t/persons/p",
            "/trees/t/persons/p/history",
            "/trees/t/couples/f",
            "/trees/t/kinship?from=p&to=",
            "/trees/t/dictionary",
            "/trees/t/dictionary/occupations",
            "/trees/t/dictionary/tags/0195c0de-0000-7000-8000-000000000001",
            "/trees/t/dictionary/sources",
            "/trees/t/dictionary/sources/0195c0de-0000-7000-8000-000000000003",
            "/trees/t/dictionary/places/0195c0de-0000-7000-8000-000000000004",
            "/trees/t/dictionary/repositories/0195c0de-0000-7000-8000-000000000005",
            "/trees/t/media/0195c0de-0000-7000-8000-000000000002",
            "/trees/t/statistics",
            "/trees/t/statistics/records",
            "/trees/t/tools",
            "/trees/t/tools/words",
            "/trees/t/settings",
            "/settings",
            "/settings/profile",
            "/nowhere",
        ] {
            let route: Route = raw.parse().unwrap();
            let key = route.page_label_key();
            assert!(english.contains_key(key), "{raw}: {key}");
        }
    }

    /// A chip or a dot opens the Tags tab of the Dictionary on its tag, and
    /// the plain Dictionary keeps a URL without a trailing query.
    #[test]
    fn the_dictionary_opens_on_a_requested_tag() {
        let route: Route = "/trees/t/dictionary/tags/0195c0de-0000-7000-8000-000000000001"
            .parse()
            .unwrap();
        assert_eq!(
            route,
            dictionary_route(
                "t".into(),
                &["tags", "0195c0de-0000-7000-8000-000000000001"]
            )
        );
        let plain: Route = "/trees/t/dictionary".parse().unwrap();
        assert_eq!(plain, dictionary_route("t".into(), &[]));
        assert_eq!(plain.to_string(), "/trees/t/dictionary");
    }

    /// A tab, and a row of it, are the segments after `dictionary`, and
    /// round-trip through their URL: one route for the page, so that choosing
    /// a tab leaves it mounted.
    #[test]
    fn a_tab_and_a_record_are_segments_of_the_one_dictionary_route() {
        let id = "0195c0de-0000-7000-8000-000000000003";
        for (raw, path) in [
            ("/trees/t/dictionary/names".to_owned(), vec!["names"]),
            ("/trees/t/dictionary/places".to_owned(), vec!["places"]),
            (
                format!("/trees/t/dictionary/sources/{id}"),
                vec!["sources", id],
            ),
            (
                format!("/trees/t/dictionary/places/{id}"),
                vec!["places", id],
            ),
            (
                format!("/trees/t/dictionary/repositories/{id}"),
                vec!["repositories", id],
            ),
        ] {
            let route: Route = raw.parse().unwrap();
            assert_eq!(route, dictionary_route("t".into(), &path), "{raw}");
            assert_eq!(route.to_string(), raw);
        }
    }

    /// Tools and Statistics name their tab after the page, and a bare address
    /// names none.
    #[test]
    fn a_tab_is_the_segment_after_the_page() {
        for (raw, tab) in [
            ("/trees/t/tools", vec![]),
            ("/trees/t/tools/duplicates", vec!["duplicates"]),
        ] {
            let route: Route = raw.parse().unwrap();
            assert_eq!(
                route,
                Route::Tools {
                    tree_id: "t".into(),
                    tab: tab.iter().map(|tab| (*tab).to_owned()).collect(),
                }
            );
            assert_eq!(route.to_string(), raw);
        }
        let route: Route = "/trees/t/statistics/places".parse().unwrap();
        assert_eq!(
            route,
            Route::Statistics {
                tree_id: "t".into(),
                tab: vec!["places".into()],
            }
        );
    }

    /// A search is its address: what the topbar and every link built before
    /// still opens, and what the page writes reads back as the same search.
    #[test]
    fn a_search_is_its_address() {
        let old: Route = "/trees/t/search?last=Doe&first=Ann&origin=person"
            .parse()
            .unwrap();
        assert_eq!(
            old,
            Route::SearchResults {
                tree_id: "t".into(),
                query: SearchQuery::names("Doe", "Ann", "person"),
            }
        );
        let query =
            SearchQuery::from("last=A%26B&sex=f&born=1800..&tags=nope&page=2&sort=birth-desc");
        let route = Route::SearchResults {
            tree_id: "t".into(),
            query,
        };
        assert_eq!(route.to_string().parse::<Route>().unwrap(), route);
        let bare: Route = "/trees/t/search".parse().unwrap();
        assert_eq!(
            bare,
            Route::SearchResults {
                tree_id: "t".into(),
                query: SearchQuery::default(),
            }
        );
    }

    /// A document's own route round-trips through its URL.
    #[test]
    fn a_document_has_a_route_of_its_own() {
        let route = Route::Media {
            tree_id: "t".into(),
            media_id: "0195c0de-0000-7000-8000-000000000002".into(),
        };
        assert_eq!(
            route.to_string(),
            "/trees/t/media/0195c0de-0000-7000-8000-000000000002"
        );
        assert_eq!(route.to_string().parse::<Route>().unwrap(), route);
    }

    #[test]
    fn only_the_homepage_and_the_settings_show_the_navbar() {
        assert!(Route::Home {}.shows_navbar());
        assert!(Route::AppSettings {}.shows_navbar());
        assert!(!dictionary_route("t".into(), &[]).shows_navbar());
    }
}
