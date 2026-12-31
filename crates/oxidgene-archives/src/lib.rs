//! The archives OxidGene knows, and how a cited source becomes the address of
//! its image on the archive's portal.
//!
//! - [`catalog`]: the archive services, one embedded JSON document each.
//! - [`citation`]: normalized citations read into [`CitationParts`].
//! - [`recognize`]: citations written in any convention, read from the
//!   source, the citation, the repositories and the cited event.
//! - [`vocabulary`]: the words of citations, as data per language.
//! - [`platform`]: one adapter per portal software.
//! - [`transport`]: how an adapter's requests reach a portal.
//! - `live` (feature `live`): the live checks of the portals, never part of
//!   an application.
//!
//! [`ArchiveRegistry`] joins the catalogue to the adapters, and [`Resolver`]
//! turns parsed citations into [`ArchiveTarget`]s. The crate has no UI and no
//! storage, and compiles to WebAssembly without the `native` transport, where
//! it parses citations and builds offline targets only.

pub mod catalog;
pub mod citation;
pub mod iiif;
#[cfg(any(test, feature = "live"))]
pub mod live;
pub mod platform;
pub mod recognize;
pub mod transport;
pub mod vocabulary;
pub mod zoomify;

use std::collections::HashMap;
use std::fmt;
use std::sync::{LazyLock, Mutex, OnceLock};

use oxidgene_core::remote_media::{HostTrust, RemoteAddress};
use serde::{Deserialize, Serialize};

pub use catalog::{Archive, CatalogError, Collection, Display, Level, Period};
pub use citation::{
    Act, ActKind, CallNumber, CitationGrammar, CitationParts, CitedPerson, CitedView, Series, Side,
};
pub use platform::licence::{
    DeclaredLicence, LICENCES_JSON, LicenceKind, LicencePrompt, LicenceSource, licence_prompt,
};
pub use platform::viewer::{GoTo, Submit, VIEWERS_JSON, Viewer, viewer, viewers};
pub use platform::{Access, Licence, Platform, PortalEndpoint};
pub use recognize::{
    CitationEvidence, CitedEvent, Found, HeldAt, Part, PlaceLookup, Recognition, Signal,
    SuppliedParts, Unrecognized,
};
pub use transport::{FetchError, Method, PortalFetch, PortalRequest, PortalTransport, Refusal};
#[cfg(feature = "native")]
pub use transport::{NativeFetcher, NativeOptions, NativeTransport};
pub use vocabulary::{Vocabulary, VocabularyError};
pub use zoomify::{Zoomify, ZoomifyError, ZoomifyLevel, ZoomifyTile};

/// Where a resolved citation opens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ArchiveTarget {
    /// The cited views, or the register when the citation names no view.
    View {
        url: String,
        views: Vec<ArchiveView>,
        view_count: Option<u16>,
        call_number: Option<String>,
        attribution: Option<String>,
        /// Present when the register counts another number of images than
        /// the citation: its views may not be the cited pages.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        renumbering: Option<Renumbering>,
        /// The reuse licence or attribution the portal's answers declare
        /// for the register (Archive Portals §5.2). A library field: the
        /// interfaces neither send nor read it.
        #[serde(skip)]
        licence: Option<DeclaredLicence>,
    },
    /// Several or no registers matched: the portal's filtered results.
    /// `matches` is `None` when the address was built without a request.
    Results {
        url: String,
        matches: Option<usize>,
        /// The registers the citation could not tell apart, when the
        /// adapter lists them: what each shows and which parts of the
        /// citation it agrees with. A library field: the interfaces neither
        /// send nor read it.
        #[serde(skip)]
        candidates: Vec<RegisterCandidate>,
    },
}

/// A register a citation matched without choosing it (Archive Portals
/// §4.3, step 3): what the portal shows of it, and how it fares against
/// each part of the citation, so that a reader can tell why several remain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisterCandidate {
    /// The record's title, when the portal's answer carries one.
    pub title: Option<String>,
    pub locality: Option<String>,
    pub call_number: Option<String>,
    /// The acts as displayed.
    pub act: Option<String>,
    pub parish: Option<String>,
    /// The period as displayed.
    pub period: Option<String>,
    /// The register's image count.
    pub images: Option<u16>,
    /// The act or matricule numbers the register spans.
    pub numbers: Option<(u32, u32)>,
    /// The citation's parts, in the order selection tests them, with the
    /// register's verdict on each.
    pub agreement: Vec<Agreement>,
}

/// One part of a citation and a register's verdict on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Agreement {
    /// `call number`, `act`, `parish`, `year`, `period`, `number`, `images`.
    pub part: &'static str,
    /// Whether the register agrees with the part: `None` when the citation
    /// lacks it or the register shows nothing to compare.
    pub agrees: Option<bool>,
}

impl ArchiveTarget {
    /// The target with what the portal declares for the register's images:
    /// a `View` takes `licence`, `Results` holds no register.
    pub(crate) fn declaring(mut self, declared: Option<DeclaredLicence>) -> Self {
        if let Self::View { licence, .. } = &mut self {
            *licence = declared;
        }
        self
    }

    /// The page to open.
    pub fn url(&self) -> &str {
        match self {
            Self::View { url, .. } | Self::Results { url, .. } => url,
        }
    }
}

/// How a register's numbering differs from the citation's: the register,
/// digitised or bound again since, counts `view_count` images where the
/// citation counted `cited_count` (Archive Portals §7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Renumbering {
    /// The register's image count as cited.
    pub cited_count: u16,
    /// How far the views opened are from the cited numbers: the images of
    /// the earlier years the register now holds before the cited ones,
    /// `0` when the cited numbers are kept.
    pub shifted_by: u16,
}

/// One cited view of a resolved register.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveView {
    /// One-based view number in the register: as cited, or as estimated
    /// when the register's numbering differs (`renumbering`).
    pub view: u16,
    /// The portal page opened on this view.
    pub url: String,
    /// The image's persistent address, when the portal publishes one.
    pub ark: Option<String>,
    /// Present only for a `display: "iiif"` archive.
    pub image: Option<ArchiveImage>,
    /// The view's whole image at the portal's full resolution, where the
    /// portal serves one and the resolution read its address (Archive
    /// Portals §5.2). A library field: the interfaces neither send nor read
    /// it, and OxidGene never requests it.
    #[serde(skip)]
    pub original: Option<OriginalImage>,
}

/// Where a view's whole image is served at the portal's full resolution,
/// as the portal's own viewer loads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OriginalImage {
    /// A plain image file, served whole.
    File { url: String },
    /// An IIIF Image API service, whose `info.json` is `<service>/info.json`;
    /// `url` asks it for the whole image at full size (`full/full` in
    /// version 2, `full/max` in version 3).
    Iiif { service: String, url: String },
    /// A Zoomify tile pyramid, served as tiles only: `<base>/ImageProperties.xml`
    /// gives its size and tile size, and `<base>/TileGroup<g>/<z>-<x>-<y>.jpg`
    /// its tiles.
    Zoomify { base: String },
}

impl OriginalImage {
    /// The address of the whole image, `None` for a tile pyramid.
    pub fn url(&self) -> Option<&str> {
        match self {
            Self::File { url } | Self::Iiif { url, .. } => Some(url),
            Self::Zoomify { .. } => None,
        }
    }

    /// The address of the properties of a Zoomify pyramid
    /// (`ImageProperties.xml`), `None` for any other original.
    pub fn zoomify_properties_url(&self) -> Option<String> {
        match self {
            Self::Zoomify { base } => Some(Zoomify::properties_url(base)),
            Self::File { .. } | Self::Iiif { .. } => None,
        }
    }

    /// The pyramid of a Zoomify original, from its `ImageProperties.xml`:
    /// its largest level's tile grid and tile addresses. `None` for any
    /// other original.
    pub fn zoomify(&self, properties: &str) -> Option<Result<Zoomify, ZoomifyError>> {
        match self {
            Self::Zoomify { base } => Some(Zoomify::parse(base, properties)),
            Self::File { .. } | Self::Iiif { .. } => None,
        }
    }
}

/// An image OxidGene may show itself, for a `display: "iiif"` archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveImage {
    /// The address the viewer loads.
    pub picture: String,
    /// The smallest address the archive serves.
    pub thumbnail: String,
    pub width: u32,
    pub height: u32,
}

/// Why a citation could not be resolved. Each variant has a stable
/// [`code`](Self::code), which the interface translates as
/// `archive_viewer.<code>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveError {
    /// The archive is not catalogued, or no collection with an adapter holds
    /// the cited act.
    NoAdapter,
    /// The portal answered, but not as the adapter expects: what differed,
    /// without any response content.
    UnexpectedResponse(String),
    /// An anti-bot challenge answered in place of the portal: not a change
    /// of the portal's shape, and nothing the adapter can pass.
    Challenged,
    /// The portal did not answer in time, or its gateway said so (`504`).
    Timeout,
    /// The portal could not be reached, answered with a server error, or
    /// with a maintenance page in place of its own.
    Unreachable,
}

impl ResolveError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NoAdapter => "no_adapter",
            Self::UnexpectedResponse(_) => "unexpected_response",
            Self::Challenged => "challenged",
            Self::Timeout => "timeout",
            Self::Unreachable => "unreachable",
        }
    }
}

impl fmt::Display for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedResponse(detail) => write!(f, "unexpected_response: {detail}"),
            other => f.write_str(other.code()),
        }
    }
}

impl std::error::Error for ResolveError {}

/// The status a gateway answers when the server behind it did not answer
/// in time.
pub const GATEWAY_TIMEOUT: u16 = 504;

/// The status of a portal limiting the rate of its clients' requests.
const TOO_MANY_REQUESTS: u16 = 429;

impl From<FetchError> for ResolveError {
    fn from(error: FetchError) -> Self {
        match error.plain() {
            // A gateway's own timeout: the portal behind it did not answer.
            FetchError::Timeout | FetchError::Status(GATEWAY_TIMEOUT) => Self::Timeout,
            FetchError::Network => Self::Unreachable,
            FetchError::Challenged => Self::Challenged,
            // A rate limit is passed by waiting: the portal did not change.
            FetchError::Status(status) if status >= 500 || status == TOO_MANY_REQUESTS => {
                Self::Unreachable
            }
            other => Self::UnexpectedResponse(other.to_string()),
        }
    }
}

/// The text a citation of a source is read from: the source title, followed
/// by the citation's page as further fields when it names one, so that a
/// page naming the act or the views completes a title naming the register.
/// The page's last field wins over the title's for the views.
pub fn cited_text(title: &str, page: Option<&str>) -> String {
    match page.map(str::trim).filter(|page| !page.is_empty()) {
        Some(page) => format!("{} - {page}", title.trim_end()),
        None => title.to_owned(),
    }
}

/// The catalogue joined to the adapters.
pub struct ArchiveRegistry {
    archives: Vec<Archive>,
    platforms: Vec<Box<dyn Platform>>,
    /// The words citations are written with, every language's.
    vocabularies: Vec<Vocabulary>,
    /// The hosts the catalogued portals answer on, each with whether it
    /// answers over plain `http`: read from the catalogue on the first
    /// [`Self::host_trust`], and as fixed as the catalogue is.
    portal_hosts: OnceLock<HashMap<String, bool>>,
}

static EMBEDDED: LazyLock<ArchiveRegistry> = LazyLock::new(|| {
    ArchiveRegistry::new(catalog::EMBEDDED, platform::builtin())
        .unwrap_or_else(|error| panic!("the embedded archive catalogue: {error}"))
});

impl ArchiveRegistry {
    /// The embedded catalogue with the built-in adapters. Its validity is a
    /// test of this crate, so loading it cannot fail at run time.
    pub fn embedded() -> &'static Self {
        &EMBEDDED
    }

    /// A registry over catalogue documents given as `(country directory,
    /// JSON)`, validated against `platforms`, reading citations with the
    /// embedded vocabularies.
    pub fn new(
        documents: &[(&str, &str)],
        platforms: Vec<Box<dyn Platform>>,
    ) -> Result<Self, CatalogError> {
        let archives = catalog::load(documents, &platforms)?;
        Ok(Self {
            archives,
            platforms,
            vocabularies: vocabulary::embedded(),
            portal_hosts: OnceLock::new(),
        })
    }

    /// The registry reading citations with `vocabularies` instead of the
    /// embedded ones.
    #[must_use]
    pub fn with_vocabularies(mut self, vocabularies: Vec<Vocabulary>) -> Self {
        self.vocabularies = vocabularies;
        self
    }

    /// The vocabularies serving an archive's country, which write found
    /// parts back in its language.
    pub fn vocabularies(&self) -> &[Vocabulary] {
        &self.vocabularies
    }

    /// Every archive, in catalogue order: by country, then by file name.
    pub fn archives(&self) -> &[Archive] {
        &self.archives
    }

    /// What the catalogue says of the pictures of `host`, a host as
    /// [`RemoteAddress`] reads it: trusted when a catalogued portal answers
    /// on it — the origins its adapter declares — and over plain `http`
    /// too for a portal the catalogue marks `insecure_http`
    /// (Archive Portals §3.1).
    pub fn host_trust(&self, host: &str) -> HostTrust {
        let hosts = self.portal_hosts.get_or_init(|| {
            let mut hosts = HashMap::new();
            let endpoints = self.archives.iter().flat_map(|archive| {
                archive.collections.iter().filter_map(|collection| {
                    self.platform(&collection.platform)?.endpoint(collection)
                })
            });
            for endpoint in endpoints {
                for origin in endpoint.origins() {
                    if let Some(address) = RemoteAddress::parse(origin) {
                        *hosts.entry(address.host).or_default() |= !address.secure;
                    }
                }
            }
            hosts
        });
        match hosts.get(host) {
            Some(true) => HostTrust::TrustedPlainHttp,
            Some(false) => HostTrust::Trusted,
            None => HostTrust::Unknown,
        }
    }

    /// The archive citations starting with `code` belong to.
    pub fn archive(&self, code: &str) -> Option<&Archive> {
        self.archives
            .iter()
            .find(|archive| archive.citation_codes.iter().any(|known| known == code))
    }

    /// The adapter of a platform.
    pub fn platform(&self, id: &str) -> Option<&dyn Platform> {
        self.platforms
            .iter()
            .find(|platform| platform.id() == id)
            .map(AsRef::as_ref)
    }

    /// Whether `collection` is searched per person, by the cited person's
    /// name ([`Platform::searches_by_name`]).
    pub fn searches_by_name(&self, collection: &Collection) -> bool {
        self.platform(&collection.platform)
            .is_some_and(|platform| platform.searches_by_name(collection))
    }

    /// Reads a source title with the grammar of the archive its code names,
    /// or the default grammar for a code the catalogue does not list. The
    /// decennial tables of one kind (`TD - 1923-1932 - M`) are read as the
    /// archive files them ([`Archive::decennial_table`]).
    pub fn parse(&self, title: &str) -> Option<CitationParts> {
        let code = citation::code_of(title)?;
        let archive = self.archive(code);
        let grammar = archive
            .map(|archive| archive.citation.clone())
            .unwrap_or_default();
        let mut parts = CitationParts::parse(title, &grammar)?;
        if let Some(archive) = archive {
            parts.act = archive.decennial_table(parts.act, None);
        }
        Some(parts)
    }

    /// The archive of a source title, when the title is a citation of a
    /// catalogued archive with a collection holding its act: the condition
    /// for offering the source as a link.
    pub fn link(&self, title: &str) -> Option<(&Archive, CitationParts)> {
        let citation = self.parse(title)?;
        let archive = self.archive(&citation.code)?;
        archive.holds(&citation.act).then_some((archive, citation))
    }

    /// The archive and the collections to try, in order: those holding the
    /// act whose period contains the year, or, when none does, every one
    /// holding the act.
    pub fn candidates(&self, citation: &CitationParts) -> Option<(&Archive, Vec<&Collection>)> {
        let archive = self.archive(&citation.code)?;
        let mut collections: Vec<_> = archive.collections_for(citation).collect();
        if collections.is_empty() {
            collections = archive
                .collections
                .iter()
                .filter(|collection| collection.holds(&citation.act))
                .collect();
        }
        (!collections.is_empty()).then_some((archive, collections))
    }

    /// Where the portal of the first of a citation's
    /// [`candidates`](Self::candidates) answers: the collection a
    /// resolution tries first, and the portal a client paces and remembers
    /// it by.
    pub fn endpoint_for(&self, citation: &CitationParts) -> Option<PortalEndpoint> {
        let (_, collections) = self.candidates(citation)?;
        let collection = collections.first()?;
        self.platform(&collection.platform)?.endpoint(collection)
    }

    /// The reuse licence a reader passes before `url`, an address of the
    /// archive citations of `code` name: that of the collection whose pages
    /// it guards (Archive Portals §6.1). `None` when no licence stands
    /// before it, `url` being the licence's entry or page included.
    pub fn licence(&self, code: &str, url: &str) -> Option<Licence> {
        let archive = self.archive(code)?;
        archive.collections.iter().find_map(|collection| {
            self.platform(&collection.platform)?
                .licence(collection)
                .filter(|licence| licence.guards(url))
        })
    }

    /// The target built without any request: the first candidate
    /// collection's search page, or the archive's website.
    pub fn offline_target(&self, citation: &CitationParts) -> Result<ArchiveTarget, ResolveError> {
        let (archive, collections) = self.candidates(citation).ok_or(ResolveError::NoAdapter)?;
        let url = collections
            .iter()
            .find_map(|collection| {
                self.platform(&collection.platform)?
                    .results_url(collection, citation)
            })
            .unwrap_or_else(|| archive.website.clone());
        Ok(ArchiveTarget::Results {
            url,
            matches: None,
            candidates: Vec::new(),
        })
    }

    /// The viewer a resolved target of `citation` opens in: that of the
    /// first candidate collection whose portal serves the target's origin.
    pub fn viewer_at(&self, citation: &CitationParts, url: &str) -> Option<&'static Viewer> {
        let origin = transport::origin_of(url)?;
        let (_, collections) = self.candidates(citation)?;
        collections.into_iter().find_map(|collection| {
            let endpoint = self.platform(&collection.platform)?.endpoint(collection)?;
            if !endpoint.origins().any(|served| served == origin) {
                return None;
            }
            platform::viewer::viewer(&collection.platform)
        })
    }
}

impl fmt::Debug for ArchiveRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ArchiveRegistry")
            .field(
                "archives",
                &self
                    .archives
                    .iter()
                    .map(|archive| &archive.id)
                    .collect::<Vec<_>>(),
            )
            .field(
                "platforms",
                &self
                    .platforms
                    .iter()
                    .map(|platform| platform.id())
                    .collect::<Vec<_>>(),
            )
            .finish()
    }
}

/// How many resolved targets a resolver keeps before starting afresh.
const CACHE_CAPACITY: usize = 256;

/// Resolves citations, one per reader's click, and keeps what it found for
/// the session so that opening the same citation again sends no request.
#[derive(Debug)]
pub struct Resolver<'r> {
    registry: &'r ArchiveRegistry,
    cache: Mutex<HashMap<CitationParts, ArchiveTarget>>,
    originals: bool,
}

impl<'r> Resolver<'r> {
    pub fn new(registry: &'r ArchiveRegistry) -> Self {
        Self {
            registry,
            cache: Mutex::new(HashMap::new()),
            originals: false,
        }
    }

    /// A resolver that also gives each resolved view its
    /// [`original`](ArchiveView::original) image where the adapter needs
    /// more requests to find it ([`Platform::originals`]), on the same
    /// fetcher, so with the same cookies. For a tool downloading the views
    /// a reader may read; OxidGene's own resolver is never built so (Archive
    /// Portals §8).
    #[must_use]
    pub fn with_originals(mut self) -> Self {
        self.originals = true;
        self
    }

    pub fn registry(&self) -> &'r ArchiveRegistry {
        self.registry
    }

    /// Tries the candidate collections in order until one finds the register.
    /// A register counting another number of images than the citation may be
    /// another one under the same call number (a commune's Catholic and
    /// Protestant registers): the collections left are then tried for one
    /// counting the cited number, and the first register found opens failing
    /// that. When none finds a register, the first search that ran gives the filtered results;
    /// failing that, the first error; failing that, the offline target of a
    /// collection the transport cannot reach.
    pub async fn resolve(
        &self,
        citation: &CitationParts,
        transport: &dyn PortalTransport,
    ) -> Result<ArchiveTarget, ResolveError> {
        let (archive, collections) = self
            .registry
            .candidates(citation)
            .ok_or(ResolveError::NoAdapter)?;
        // The cited persons' names reach a collection searched per person
        // only: no other adapter sees them, and they do not split the cache
        // of a register several persons' events cite.
        let unnamed;
        let citation = if citation.names_anyone()
            && !collections
                .iter()
                .any(|collection| self.registry.searches_by_name(collection))
        {
            unnamed = CitationParts {
                person: None,
                couple: Vec::new(),
                ..citation.clone()
            };
            &unnamed
        } else {
            citation
        };
        if let Some(target) = self.cached(citation) {
            return Ok(target);
        }

        let mut recounted: Option<ArchiveTarget> = None;
        let mut searched = None;
        let mut offline = None;
        let mut failure = None;
        for collection in collections {
            match self
                .resolve_in(archive, collection, citation, transport)
                .await
            {
                Ok(target @ ArchiveTarget::View { .. }) => {
                    if opens(&target, recounted.as_ref(), citation) {
                        self.remember(citation, &target);
                        return Ok(target);
                    }
                    recounted.get_or_insert(target);
                }
                Ok(
                    target @ ArchiveTarget::Results {
                        matches: Some(_), ..
                    },
                ) => {
                    searched.get_or_insert(target);
                }
                Ok(target) => {
                    offline.get_or_insert(target);
                }
                Err(error) => {
                    failure.get_or_insert(error);
                }
            }
        }
        if let Some(target) = recounted.or(searched) {
            self.remember(citation, &target);
            return Ok(target);
        }
        match (failure, offline) {
            (Some(error), _) => Err(error),
            (None, Some(target)) => Ok(target),
            (None, None) => self.registry.offline_target(citation),
        }
    }

    async fn resolve_in(
        &self,
        archive: &Archive,
        collection: &Collection,
        citation: &CitationParts,
        transport: &dyn PortalTransport,
    ) -> Result<ArchiveTarget, ResolveError> {
        let platform = self
            .registry
            .platform(&collection.platform)
            .ok_or(ResolveError::NoAdapter)?;
        let endpoint = platform
            .endpoint(collection)
            .ok_or(ResolveError::NoAdapter)?;
        if endpoint.access.needs_browser() && !transport.is_browser() {
            let url = platform
                .results_url(collection, citation)
                .unwrap_or_else(|| archive.website.clone());
            return Ok(ArchiveTarget::Results {
                url,
                matches: None,
                candidates: Vec::new(),
            });
        }
        let fetch = transport.connect(&endpoint).await?;
        let mut target = platform
            .resolve(archive, collection, citation, fetch.as_ref())
            .await?;
        if beyond_the_register(&target, citation) {
            return Ok(ArchiveTarget::Results {
                url: platform
                    .results_url(collection, citation)
                    .unwrap_or_else(|| archive.website.clone()),
                matches: Some(0),
                candidates: Vec::new(),
            });
        }
        if let ArchiveTarget::View { licence, .. } = &mut target
            && licence.is_none()
        {
            *licence = platform
                .licence(collection)
                .map(|page| DeclaredLicence::page(&page));
        }
        if self.originals && matches!(target, ArchiveTarget::View { .. }) {
            platform
                .originals(archive, collection, citation, &mut target, fetch.as_ref())
                .await?;
        }
        Ok(target)
    }

    fn cached(&self, citation: &CitationParts) -> Option<ArchiveTarget> {
        self.cache.lock().ok()?.get(&cache_key(citation)).cloned()
    }

    fn remember(&self, citation: &CitationParts, target: &ArchiveTarget) {
        if let Ok(mut cache) = self.cache.lock() {
            if cache.len() >= CACHE_CAPACITY {
                cache.clear();
            }
            cache.insert(cache_key(citation), target.clone());
        }
    }
}

/// A citation as the cache keys it: without the event's day, which only
/// tells apart the parts of a register, so that the events citing one
/// title, the same act on the same view, share their register.
fn cache_key(citation: &CitationParts) -> CitationParts {
    CitationParts {
        event_date: None,
        ..citation.clone()
    }
}

/// Whether a register was chosen although a cited view lies beyond its
/// images: strong evidence of another register than the cited one (a
/// citation of an older digitisation, split otherwise), which opening it on
/// its first image would hide — unless the register carries the cited call
/// number, such as a person's row of an index of matricules, one view of the
/// register the citation counts. The filtered results land instead, as for
/// no register.
fn beyond_the_register(target: &ArchiveTarget, citation: &CitationParts) -> bool {
    let ArchiveTarget::View {
        views,
        view_count: Some(count),
        ..
    } = target
    else {
        return false;
    };
    views.is_empty()
        && citation.views.iter().any(|cited| cited.view > *count)
        && !carries_the_cited_call_number(target, citation)
}

/// Whether a register shows the cited call number.
fn carries_the_cited_call_number(target: &ArchiveTarget, citation: &CitationParts) -> bool {
    let ArchiveTarget::View {
        call_number: Some(shown),
        ..
    } = target
    else {
        return false;
    };
    citation
        .call_number
        .as_ref()
        .is_some_and(|cited| cited.matches(shown))
}

/// Whether a register found is opened at once: the first one unless it counts
/// another number of images than cited, and after such a `first` one, only a
/// register counting the cited number, whose call number is no worse a match.
fn opens(target: &ArchiveTarget, first: Option<&ArchiveTarget>, citation: &CitationParts) -> bool {
    let counted = counts_as_cited(target, citation);
    let Some(first) = first else {
        return counted != Some(false);
    };
    counted == Some(true)
        && (carries_the_cited_call_number(target, citation)
            || !carries_the_cited_call_number(first, citation))
}

/// Whether a register counts the cited number of images; `None` when the
/// citation or the portal gives no count.
fn counts_as_cited(target: &ArchiveTarget, citation: &CitationParts) -> Option<bool> {
    let ArchiveTarget::View { view_count, .. } = target else {
        return None;
    };
    Some((*view_count)? == citation.view_count?)
}

#[cfg(test)]
mod tests;
