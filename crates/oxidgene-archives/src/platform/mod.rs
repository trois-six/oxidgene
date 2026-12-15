//! Portal platforms: one adapter per publishing software, shared by every
//! archive that runs it and configured per collection by its `portal`
//! settings.
//!
//! An adapter is code and an archive is data: the catalogue names the
//! platform of each collection, and the registry ([`builtin`]) maps that name
//! to the adapter.
//!
//! What does not depend on a platform is shared by every adapter:
//! `query` percent-encodes query strings, `markup` scans portal markup,
//! `select` chooses the cited register among a search's results,
//! `locality` writes a cited locality as a portal's list may,
//! `iiif` reads an image service and builds a view's image, `view`
//! assembles the `View` target of the chosen register, and [`viewer`]
//! describes each platform's viewer for the reader's page.

mod archinoe;
mod archives32;
mod arkotheque;
mod bach;
mod caomec2;
mod gaia;
pub(crate) use crate::iiif;
pub mod licence;
mod ligeo;
pub(crate) mod locality;
pub(crate) mod markup;
mod mnesys;
mod pleade;
mod prismia;
pub(crate) mod query;
pub(crate) mod select;
mod thot;
pub(crate) mod view;
pub mod viewer;
mod visualys;

use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};

pub use archinoe::Archinoe;
pub use archives32::Archives32;
pub use arkotheque::Arkotheque;
pub use bach::Bach;
pub use caomec2::Caomec2;
pub use gaia::Gaia;
pub use ligeo::Ligeo;
pub use mnesys::Mnesys;
pub use pleade::Pleade;
pub use prismia::Prismia;
pub(crate) use query::Query;
pub use thot::Thot;
pub use visualys::Visualys;

use crate::catalog::{Archive, CatalogError, Collection};
use crate::citation::CitationParts;
use crate::transport::PortalFetch;
use crate::{ArchiveTarget, ResolveError};

/// A boxed future, as the trait methods of adapters and transports return.
///
/// The bound is `Send` on every target: the resolver runs in the server's
/// request handlers and on the desktop's runtime, which move work between
/// threads, and the web build only parses and builds offline targets, so it
/// never implements a transport whose futures could not be `Send`.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// How a portal may be reached.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// Any HTTP client.
    #[default]
    Any,
    /// Only a browser: an anti-bot challenge blocks other clients.
    Browser,
    /// Only a browser loading the portal's pages: its anti-bot measure
    /// refuses even the requests a page's script sends itself, while the
    /// portal's own scripts render what a loaded page shows. Every request
    /// is then a page load ([`PortalFetch::page`]), never a `fetch`.
    Page,
}

impl Access {
    /// Whether only a browser reaches the portal.
    pub fn needs_browser(self) -> bool {
        self != Self::Any
    }
}

/// Where a collection's portal answers, as a transport needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortalEndpoint {
    /// The portal origin, `https://host`: the window's page, and the origin
    /// of every request written as a path.
    pub origin: String,
    /// Further origins the portal's own pages call, such as an API host,
    /// declared by the adapter's settings. A request may name one in an
    /// absolute address; no other origin is ever reached.
    pub other_origins: Vec<String>,
    /// The page a browser transport loads before issuing requests: the
    /// lightest page of the portal's origin that passes its checks, chosen
    /// by the adapter.
    pub start: String,
    pub access: Access,
    /// Whether the portal's origins may be plain `http`: only for a
    /// collection the catalogue marks `insecure_http`, an exception the
    /// specification names (Archive Portals §3.1). Every transport refuses
    /// an `http` origin otherwise.
    pub insecure_http: bool,
}

impl PortalEndpoint {
    /// Every origin a request may reach, the portal's first.
    pub fn origins(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.origin.as_str()).chain(self.other_origins.iter().map(String::as_str))
    }
}

/// A reuse licence a portal shows before the pages of a collection
/// (Archive Portals §6.1): where a reader enters, the licence page they
/// accept it on, and the pages behind it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Licence {
    /// The address a reader enters by, which leads to the licence page.
    pub entry: String,
    /// The licence page's address, which the reader leaves by accepting.
    pub page: String,
    /// The start of every address behind the licence: a site's root.
    pub scope: String,
}

impl Licence {
    /// Whether `url` is a page behind the licence: within its scope, and
    /// neither the entry nor the licence page.
    pub fn guards(&self, url: &str) -> bool {
        url.starts_with(&self.scope) && url != self.entry && !self.is_page(url)
    }

    /// Whether `url` is the licence page, whatever its query.
    pub fn is_page(&self, url: &str) -> bool {
        url.strip_prefix(&self.page)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(['?', '#']))
    }
}

/// One portal platform.
pub trait Platform: Send + Sync {
    /// The catalogue value of `platform` this adapter answers to.
    fn id(&self) -> &'static str;

    /// Rejects a collection whose `portal` settings it cannot use, or whose
    /// acts the settings do not search, at load time.
    fn validate(&self, collection: &Collection) -> Result<(), CatalogError>;

    /// Where the collection's portal answers; `None` only for settings that
    /// [`Platform::validate`] would refuse.
    fn endpoint(&self, collection: &Collection) -> Option<PortalEndpoint>;

    /// The collection's search page, filtered by the citation where the
    /// platform allows it, built without any request.
    fn results_url(&self, collection: &Collection, citation: &CitationParts) -> Option<String>;

    /// Whether the adapter searches a portal by its pages, one whose access
    /// is [`Access::Page`]: the catalogue refuses such a collection for any
    /// other adapter.
    fn reads_pages(&self) -> bool {
        false
    }

    /// Whether the collection is told apart by the cited persons' names
    /// ([`CitationParts::person`], [`CitationParts::couple`]): an index of
    /// persons whose search takes the person's, or tables split into ranges
    /// of surnames, which compare them with their rows and never send them.
    /// The one kind of collection a resolution passes the names to. `false`
    /// by default.
    fn searches_by_name(&self, _collection: &Collection) -> bool {
        false
    }

    /// The reuse licence the portal shows a reader before any page of the
    /// collection, which OxidGene never accepts on the reader's behalf: a
    /// client opens its entry first, and the target once the reader has
    /// accepted it. `None` for a portal without one, or whose viewer asks
    /// for it itself.
    fn licence(&self, _collection: &Collection) -> Option<Licence> {
        None
    }

    /// Whether the portal answers a `GET` from its address alone, no
    /// session state changing with it: a client reusing an answer for the
    /// same address within one run gets what the portal would have sent.
    /// `false` by default, as a wizard's or a session's `GET` moves its
    /// state.
    fn stateless_gets(&self) -> bool {
        false
    }

    /// Resolves a citation to a target in this collection: `View` when one
    /// register matches, `Results` with the match count otherwise.
    fn resolve<'a>(
        &'a self,
        archive: &'a Archive,
        collection: &'a Collection,
        citation: &'a CitationParts,
        fetch: &'a dyn PortalFetch,
    ) -> BoxFuture<'a, Result<ArchiveTarget, ResolveError>>;

    /// Completes a resolved `target` of `citation` in this collection with
    /// each view's [`original`](crate::ArchiveView::original) image, where
    /// its address takes requests the resolution did not send — a
    /// register's manifest, a view's viewer page —, over the fetcher that
    /// resolved it. A viewer without an address per view, whose target
    /// lists no view, gets the cited views, each addressed by the register's
    /// viewer. Only a
    /// [`Resolver`](crate::Resolver) built
    /// [`with_originals`](crate::Resolver::with_originals) calls it, never
    /// OxidGene's own (Archive Portals §8). Nothing more by default.
    fn originals<'a>(
        &'a self,
        _archive: &'a Archive,
        _collection: &'a Collection,
        _citation: &'a CitationParts,
        _target: &'a mut ArchiveTarget,
        _fetch: &'a dyn PortalFetch,
    ) -> BoxFuture<'a, Result<(), ResolveError>> {
        Box::pin(async { Ok(()) })
    }
}

/// Every adapter OxidGene ships.
pub fn builtin() -> Vec<Box<dyn Platform>> {
    vec![
        Box::new(Arkotheque),
        Box::new(Archinoe::new()),
        Box::new(Archives32),
        Box::new(Bach),
        Box::new(Caomec2),
        Box::new(Gaia),
        Box::new(Ligeo),
        Box::new(Mnesys),
        Box::new(Pleade),
        Box::new(Prismia),
        Box::new(Thot),
        Box::new(Visualys),
    ]
}

/// Refuses, for an adapter that cannot search series yet, a collection that
/// holds one, so that the catalogue says so rather than offering a link no
/// search can follow.
pub(crate) fn refuse_series(platform: &str, collection: &Collection) -> Result<(), CatalogError> {
    match collection.series().next() {
        Some(series) => Err(CatalogError::new(format!(
            "{platform} settings: the adapter cannot search a series yet (`{series}`)"
        ))),
        None => Ok(()),
    }
}

/// The path of an absolute address on the portal's `origin`, its host
/// written with or without `www.`, as some portals write their own
/// addresses; `None` for an address elsewhere.
pub(crate) fn path_on<'a>(address: &'a str, origin: &str) -> Option<&'a str> {
    let host = |url: &'a str| {
        url.strip_prefix("https://")
            .map(|rest| rest.trim_start_matches("www."))
    };
    let rest = host(address)?;
    let origin_host = origin.strip_prefix("https://")?.trim_start_matches("www.");
    rest.strip_prefix(origin_host)
        .filter(|path| path.starts_with('/'))
}

/// Whether `text` is an `https` origin: a scheme and a host, no path.
pub(crate) fn is_https_origin(text: &str) -> bool {
    is_origin(text, "https://")
}

/// Whether `text` is an origin of `scheme`: the scheme and a host, no path.
fn is_origin(text: &str, scheme: &str) -> bool {
    text.strip_prefix(scheme).is_some_and(|host| {
        !host.is_empty() && !host.contains(['/', '?', '#', ' ']) && !host.ends_with(':')
    })
}

/// Whether `text` may be a collection's portal origin: an `https` origin,
/// or a plain `http` one for a collection the catalogue marks
/// `insecure_http` (Archive Portals §3.1).
pub(crate) fn is_portal_origin(collection: &Collection, text: &str) -> bool {
    is_https_origin(text) || (collection.insecure_http && is_origin(text, "http://"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the adapters whose portals answer a `GET` from its address
    /// alone let a client reuse an answer.
    #[test]
    fn only_arkotheque_answers_stateless_gets() {
        let stateless: Vec<&str> = builtin()
            .iter()
            .filter(|platform| platform.stateless_gets())
            .map(|platform| platform.id())
            .collect();
        assert_eq!(stateless, ["arkotheque"]);
    }

    #[test]
    fn recognizes_an_https_origin() {
        assert!(is_https_origin("https://archives.example.org"));
        assert!(is_https_origin("https://archives.example.org:8443"));
        for text in [
            "http://archives.example.org",
            "https://archives.example.org/",
            "https://archives.example.org/path",
            "https://",
            "archives.example.org",
        ] {
            assert!(!is_https_origin(text), "{text}");
        }
    }

    #[test]
    fn admits_plain_http_only_for_a_marked_collection() {
        let mut collection: Collection = serde_json::from_value(serde_json::json!({
            "id": "registers",
            "acts": ["N"],
            "platform": "caomec2",
            "portal": {}
        }))
        .unwrap();
        assert!(is_portal_origin(
            &collection,
            "https://archives.example.org"
        ));
        assert!(!is_portal_origin(
            &collection,
            "http://archives.example.org"
        ));
        collection.insecure_http = true;
        assert!(is_portal_origin(&collection, "http://archives.example.org"));
        assert!(is_portal_origin(
            &collection,
            "https://archives.example.org"
        ));
        assert!(!is_portal_origin(
            &collection,
            "http://archives.example.org/path"
        ));
        assert!(!is_portal_origin(&collection, "ftp://archives.example.org"));
    }

    #[test]
    fn adapters_that_cannot_search_a_series_say_so() {
        let registry = crate::ArchiveRegistry::embedded();
        for platform in ["archinoe", "prismia"] {
            let mut collection = registry
                .archives()
                .iter()
                .flat_map(|archive| &archive.collections)
                .find(|collection| collection.platform == platform)
                .expect("a catalogued collection")
                .clone();
            let adapter = registry.platform(platform).unwrap();
            assert_eq!(adapter.validate(&collection), Ok(()), "{platform}");
            collection
                .acts
                .push(crate::Act::Series(crate::Series::MilitaryRegister));
            let error = adapter.validate(&collection).unwrap_err().to_string();
            assert!(
                error.contains("cannot search a series yet (`RM`)"),
                "{platform}: {error}"
            );
        }
    }

    #[test]
    fn adapter_ids_are_unique() {
        let platforms = builtin();
        for (index, platform) in platforms.iter().enumerate() {
            assert!(
                platforms[..index]
                    .iter()
                    .all(|other| other.id() != platform.id()),
                "{} is registered twice",
                platform.id()
            );
        }
    }
}
