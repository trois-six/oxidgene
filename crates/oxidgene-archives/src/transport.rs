//! How an adapter's requests reach a portal.
//!
//! An adapter never builds a client: it sends [`PortalRequest`]s through a
//! [`PortalFetch`] bound to the collection's portal, which a
//! [`PortalTransport`] opens. A request goes to the portal's origin, or to
//! another origin the adapter's settings declare (an API host), never
//! elsewhere, and carries only a few allow-listed headers. The `native`
//! feature provides a transport over `reqwest`; the desktop provides another
//! that runs the requests inside its archive window, the only one that passes
//! a portal's anti-bot challenge.

use std::fmt;
use std::time::Duration;

use serde::Deserialize;

pub use crate::platform::markup::{
    ANTI_BOT_JSON, Guard, Signature, VisibleCheck, anti_bot, anti_bot_refused, shows_check_widget,
    visible_checks,
};
use crate::platform::{Access, BoxFuture, PortalEndpoint};

/// How OxidGene names itself to a portal.
pub const USER_AGENT: &str = concat!(
    "OxidGene/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/trois-six/oxidgene)"
);

/// The default bound on one request, connection included
/// (`NativeOptions::timeout`). Requests are never retried.
///
/// A reader waits for one lookup they asked for: some engines take 15 to 20
/// seconds to search their most populated localities (100 rows of the Sarthe
/// portal's `Le Mans`, uncached), and a shorter bound fails exactly the
/// lookups that need the portal most.
pub const TIMEOUT: Duration = Duration::from_secs(30);

/// The default largest response body read, and the largest refused page
/// read to describe it; a search answer is a few hundred kilobytes at most.
pub const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;

/// The headers an adapter may set, compared without case. Cookies belong to
/// the transport, which keeps them for the connection.
pub const ALLOWED_HEADERS: [&str; 3] = ["Accept", "Content-Type", "ApiKey"];

/// The method of a portal request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
    Get,
    Post,
}

impl Method {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
        }
    }
}

/// One request an adapter sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortalRequest {
    pub method: Method,
    /// A path and query on the portal's origin (`/search?q=…`), or an
    /// absolute address on an origin the endpoint declares.
    pub url: String,
    /// Allow-listed headers ([`ALLOWED_HEADERS`]).
    pub headers: Vec<(String, String)>,
    /// The body of a `POST`: form-encoded or JSON, as `Content-Type` says.
    pub body: Option<String>,
}

impl PortalRequest {
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: Method::Get,
            url: url.into(),
            headers: Vec::new(),
            body: None,
        }
    }

    pub fn post(url: impl Into<String>, content_type: &str, body: impl Into<String>) -> Self {
        Self {
            method: Method::Post,
            url: url.into(),
            headers: vec![("Content-Type".to_owned(), content_type.to_owned())],
            body: Some(body.into()),
        }
    }

    pub fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_owned(), value.into()));
        self
    }
}

/// Requests on one portal, within one resolution: cookies a response sets are
/// sent back by the following requests of the same fetcher.
pub trait PortalFetch: Send + Sync {
    /// Sends one request and returns the response body.
    fn request<'a>(
        &'a self,
        request: &'a PortalRequest,
    ) -> BoxFuture<'a, Result<String, FetchError>>;

    /// A `GET` of a path and query on the portal's origin.
    fn get<'a>(&'a self, path_and_query: &'a str) -> BoxFuture<'a, Result<String, FetchError>> {
        Box::pin(async move { self.request(&PortalRequest::get(path_and_query)).await })
    }

    /// Loads a path and query on the portal's origin as the browser page
    /// itself, waits, within [`TIMEOUT`], until its document holds an
    /// element matching `ready` — a CSS selector naming what the portal's
    /// own scripts render once they have loaded their data — and returns the
    /// document's markup as rendered. For a portal whose access is
    /// [`Access::Page`], which refuses the requests a
    /// script sends. Only a browser transport loads pages; any other refuses
    /// with [`FetchError::NotAllowed`].
    fn page<'a>(
        &'a self,
        _path_and_query: &'a str,
        _ready: &'a str,
    ) -> BoxFuture<'a, Result<String, FetchError>> {
        Box::pin(async { Err(FetchError::NotAllowed) })
    }
}

/// Opens fetchers on portals.
pub trait PortalTransport: Send + Sync {
    /// Whether requests run in a browser page, which passes the anti-bot
    /// challenge of a portal whose access is `browser`.
    fn is_browser(&self) -> bool;

    /// A fetcher bound to the endpoint's origins. A browser transport first
    /// loads the endpoint's start page.
    fn connect<'a>(
        &'a self,
        endpoint: &'a PortalEndpoint,
    ) -> BoxFuture<'a, Result<Box<dyn PortalFetch + 'a>, FetchError>>;
}

/// Why a request to a portal failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// No answer within [`TIMEOUT`].
    Timeout,
    /// The connection failed, or the window carrying it closed.
    Network,
    /// The portal answered with an error status.
    Status(u16),
    /// The native transport's answer to an error status: the status, and
    /// what its page says ([`Refusal`]), to tell a plain `403` from a WAF's
    /// block page, or a `429` rate limit from a refusal. Only
    /// `NativeFetcher` answers so; the other
    /// transports report [`Self::Status`] or [`Self::Challenged`]. A
    /// resolution takes it as the one it stands for ([`Self::plain`]).
    Refused(Refusal),
    /// An anti-bot challenge answered with an error status in place of the
    /// portal. A challenge answered as a success is the adapter's to tell,
    /// once it cannot read the answer (`markup::unreadable`).
    Challenged,
    /// The body exceeds [`MAX_BODY_BYTES`].
    TooLarge,
    /// The request, or a redirect, left the endpoint's origins.
    NotSameOrigin,
    /// The request carries a header outside [`ALLOWED_HEADERS`], or a body
    /// on a `GET`; a script's request to a portal that admits page loads
    /// only; a page load through a transport that loads no page; or plain
    /// `http` to a portal the catalogue does not mark `insecure_http`.
    NotAllowed,
    /// The request budget a caller set on the native transport
    /// (`NativeOptions::budget`) is spent for the portal's origin: refused
    /// before it is sent.
    BudgetSpent,
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timeout => f.write_str("the portal did not answer in time"),
            Self::Network => f.write_str("the portal could not be reached"),
            Self::Status(status) => write!(f, "the portal answered with status {status}"),
            Self::Refused(refusal) => refusal.fmt(f),
            Self::Challenged => f.write_str("an anti-bot challenge answered for the portal"),
            Self::TooLarge => f.write_str("the portal's answer is too large"),
            Self::NotSameOrigin => f.write_str("the request left the portal's origins"),
            Self::NotAllowed => f.write_str("the request carries what a portal request may not"),
            Self::BudgetSpent => f.write_str("the request budget for the portal is spent"),
        }
    }
}

impl std::error::Error for FetchError {}

impl FetchError {
    /// The error without the page of a refusal: [`Self::Challenged`] for an
    /// anti-bot page, [`Self::Status`] for any other, as the transports that
    /// read no page answer. Any other error is itself.
    #[must_use]
    pub fn plain(self) -> Self {
        match self {
            Self::Refused(refusal) if refusal.is_anti_bot() => Self::Challenged,
            Self::Refused(refusal) => Self::Status(refusal.status),
            other => other,
        }
    }

    /// The refusal a page carried, for a caller classifying the answer.
    pub const fn refusal(&self) -> Option<&Refusal> {
        match self {
            Self::Refused(refusal) => Some(refusal),
            _ => None,
        }
    }
}

/// The longest title or excerpt a [`Refusal`] keeps, in characters.
pub const REFUSAL_TEXT_CHARS: usize = 200;

/// What an answer with an error status said, enough to classify it without
/// the body: its status, the title of its page, and whether it is an
/// anti-bot page.
///
/// The page's text may name the client (a WAF writes the refused address on
/// its block page): log it as the description of a refusal, never as a
/// record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The HTTP status.
    pub status: u16,
    /// The text of the page's `<title>`, at most [`REFUSAL_TEXT_CHARS`]
    /// characters: `Attack detected`, `Down for maintenance`.
    pub title: Option<String>,
    /// The first words of the page's text, at most [`REFUSAL_TEXT_CHARS`]
    /// characters, for a page that has no title; empty otherwise.
    pub excerpt: String,
    /// The anti-bot signature (`challenges.json`) the page bears, if any.
    pub signature: Option<&'static Signature>,
}

impl Refusal {
    /// Describes an answer with an error `status` and `body`.
    pub fn new(status: u16, body: &str) -> Self {
        let title = crate::platform::markup::title(body)
            .map(|title| bounded(&title))
            .filter(|title| !title.is_empty());
        let excerpt = if title.is_some() {
            String::new()
        } else {
            let head = &body[..body.floor_char_boundary(4096)];
            bounded(&crate::platform::markup::strip_tags(head))
        };
        Self {
            status,
            title,
            excerpt,
            signature: anti_bot_refused(body),
        }
    }

    /// Whether the page is an anti-bot page, a challenge or a block.
    pub const fn is_anti_bot(&self) -> bool {
        self.signature.is_some()
    }

    /// Whether the page is a block, a refusal nobody passes from this client:
    /// a WAF's `Attack detected`, `Request Rejected` or `Access Denied`,
    /// Cloudflare's error page. A plain `403` — a portal's own refusal — is
    /// none, nor is a check a browser passes. The classification is the
    /// `block` signatures of `challenges.json`, the one list the adapters
    /// and the desktop window read.
    pub fn is_waf_block(&self) -> bool {
        self.signature.is_some_and(Signature::is_block)
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the portal answered with status {}", self.status)?;
        match (&self.title, self.excerpt.as_str()) {
            (Some(title), _) => write!(f, " (\"{title}\")"),
            (None, "") => Ok(()),
            (None, excerpt) => write!(f, " (\"{excerpt}\")"),
        }
    }
}

/// `text` cut to [`REFUSAL_TEXT_CHARS`] characters.
fn bounded(text: &str) -> String {
    text.chars().take(REFUSAL_TEXT_CHARS).collect()
}

/// The absolute address of `path_and_query` on `origin`, refusing anything
/// that is not a path on that origin.
pub fn portal_url(origin: &str, path_and_query: &str) -> Result<String, FetchError> {
    let on_origin = path_and_query.starts_with('/')
        && !path_and_query.starts_with("//")
        && is_clean(path_and_query);
    if on_origin {
        Ok(format!("{origin}{path_and_query}"))
    } else {
        Err(FetchError::NotSameOrigin)
    }
}

/// No fragment, backslash, whitespace or control character.
fn is_clean(text: &str) -> bool {
    !text.contains(['\\', '#']) && !text.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Whether a transport may reach the endpoint at all: every origin, and the
/// start page, on `https`, or on plain `http` for an endpoint whose
/// collection the catalogue marks `insecure_http` (Archive Portals §3.1).
/// The native transport, the desktop window and the live checks' bridge
/// refuse anything else before a request leaves.
pub fn check_scheme(endpoint: &PortalEndpoint) -> Result<(), FetchError> {
    let allowed = |address: &str| {
        address.starts_with("https://")
            || (endpoint.insecure_http && address.starts_with("http://"))
    };
    if endpoint.origins().all(allowed) && allowed(&endpoint.start) {
        Ok(())
    } else {
        Err(FetchError::NotAllowed)
    }
}

/// The absolute address a request goes to on `endpoint`, once checked: a path
/// on the portal's origin or an address on a declared origin, allow-listed
/// headers without line breaks, and a body only on a `POST`. A portal that
/// admits page loads only is sent no request: its anti-bot measure would
/// refuse it, and may then refuse the pages too.
pub fn request_url(
    endpoint: &PortalEndpoint,
    request: &PortalRequest,
) -> Result<String, FetchError> {
    check_scheme(endpoint)?;
    if endpoint.access == Access::Page {
        return Err(FetchError::NotAllowed);
    }
    let headers_allowed = request.headers.iter().all(|(name, value)| {
        ALLOWED_HEADERS
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(name))
            && !value.contains(['\r', '\n'])
    });
    if !headers_allowed || (request.method == Method::Get && request.body.is_some()) {
        return Err(FetchError::NotAllowed);
    }
    if request.url.starts_with('/') {
        return portal_url(&endpoint.origin, &request.url);
    }
    let declared = endpoint.origins().any(|origin| {
        request.url.strip_prefix(origin).is_some_and(|rest| {
            rest.is_empty() || (rest.starts_with('/') && !rest.starts_with("//"))
        })
    });
    if declared && is_clean(&request.url) {
        Ok(request.url.clone())
    } else {
        Err(FetchError::NotSameOrigin)
    }
}

/// The absolute address of a page a browser transport loads on `endpoint`
/// ([`PortalFetch::page`]), once checked: a path on the portal's origin, and
/// a `ready` selector to wait for.
pub fn page_url(
    endpoint: &PortalEndpoint,
    path_and_query: &str,
    ready: &str,
) -> Result<String, FetchError> {
    check_scheme(endpoint)?;
    if ready.trim().is_empty() {
        return Err(FetchError::NotAllowed);
    }
    portal_url(&endpoint.origin, path_and_query)
}

/// The error of an answer with an error status: a challenge when its body is
/// an anti-bot page (often a `403` or a `429`), the status otherwise.
pub(crate) fn refusal(status: u16, body: &str) -> FetchError {
    if crate::platform::markup::is_challenge(body) {
        FetchError::Challenged
    } else {
        FetchError::Status(status)
    }
}

/// The answer of a request a browser page ran with its own `fetch`, or of a
/// page it loaded, as a browser transport receives it: the status, final
/// address and body, or the `error` that stopped it — `timeout`,
/// `challenged` for a page an anti-bot check or block kept in place of the
/// portal's, anything else a network failure.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct PageAnswer {
    #[serde(default)]
    pub status: Option<u16>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

impl PageAnswer {
    /// The body, once the answer is checked: a success status, a final
    /// address still on one of `origins` after redirects, a bounded size.
    /// An error status whose body is an anti-bot page is a challenge.
    pub fn result(self, origins: &[String]) -> Result<String, FetchError> {
        match self.error.as_deref() {
            Some("timeout") => return Err(FetchError::Timeout),
            Some("challenged") => return Err(FetchError::Challenged),
            Some(_) => return Err(FetchError::Network),
            None => {}
        }
        let status = self.status.ok_or(FetchError::Network)?;
        let on_origin = self
            .url
            .as_deref()
            .and_then(origin_of)
            .is_some_and(|origin| origins.iter().any(|allowed| allowed == origin));
        if !on_origin {
            return Err(FetchError::NotSameOrigin);
        }
        let body = self.body.unwrap_or_default();
        if !(200..300).contains(&status) {
            return Err(refusal(status, &body));
        }
        if body.len() > MAX_BODY_BYTES {
            return Err(FetchError::TooLarge);
        }
        Ok(body)
    }
}

/// The address a redirect's `Location` names from `current`, as a browser
/// resolves it (RFC 3986 §5.2): an absolute address as written, an absolute
/// path on `current`'s origin, a query alone on `current`'s path
/// (`?page=2` from `/base/Form.asp?MOD=1` is `/base/Form.asp?page=2`), and a
/// relative path in `current`'s directory (`FrmRechListeHaut.asp?RechDoc=1`
/// from `/base/Recherche/FrmRechDOCCritere.asp`).
pub fn redirect_url(current: &str, location: &str) -> String {
    let Some(origin) = origin_of(current) else {
        return location.to_owned();
    };
    // A scheme ends at the first `:`, ahead of any `/`, `?` or `#`: an
    // address in the query of a relative reference is no scheme.
    let head = &location[..location.find(['/', '?', '#']).unwrap_or(location.len())];
    if head.contains(':') || location.starts_with("//") {
        location.to_owned()
    } else if location.starts_with('/') {
        format!("{origin}{location}")
    } else {
        let path = &current[origin.len()..];
        let path = &path[..path.find(['?', '#']).unwrap_or(path.len())];
        let path = if path.is_empty() { "/" } else { path };
        if location.starts_with('?') {
            return format!("{origin}{path}{location}");
        }
        let directory = &path[..path.rfind('/').map_or(0, |slash| slash + 1)];
        format!("{origin}{directory}{location}")
    }
}

/// The `scheme://host[:port]` of an absolute address.
pub fn origin_of(url: &str) -> Option<&str> {
    let after_scheme = url.find("://")? + 3;
    let end = url[after_scheme..]
        .find(['/', '?', '#'])
        .map_or(url.len(), |at| after_scheme + at);
    (end > after_scheme).then(|| &url[..end])
}

#[cfg(feature = "native")]
pub use native::{NativeFetcher, NativeOptions, NativeTransport};

#[cfg(feature = "native")]
mod native {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use super::{
        BoxFuture, FetchError, MAX_BODY_BYTES, Method, PortalEndpoint, PortalFetch, PortalRequest,
        PortalTransport, Refusal, TIMEOUT, USER_AGENT, check_scheme, origin_of, redirect_url,
        request_url,
    };

    /// The most redirects followed, all within the endpoint's origins.
    const MAX_REDIRECTS: usize = 5;

    /// How the native transport names itself and paces its requests. The
    /// default is OxidGene's: its identifying `User-Agent`, no spacing and
    /// no budget, a resolution sending a handful of requests per reader's
    /// click (Archive Portals §8). A tool that reads more of a portal sets
    /// its own name, spacing and budget.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct NativeOptions {
        /// The `User-Agent` of every request.
        pub user_agent: String,
        /// The least time between two requests to one origin, each redirect
        /// counted, over every fetcher of the transport.
        pub spacing: Duration,
        /// The most requests sent to one origin over the transport's life,
        /// each redirect counted; a request past it fails with
        /// [`FetchError::BudgetSpent`] before it is sent.
        pub budget: Option<u32>,
        /// The bound on one request, connection and body included.
        pub timeout: Duration,
        /// The largest text answer read, a `request` or `get` of an adapter.
        pub max_body_bytes: usize,
        /// The largest image read ([`NativeFetcher::bytes`]): a view at the
        /// portal's full resolution is far larger than a search answer.
        pub max_image_bytes: usize,
    }

    impl Default for NativeOptions {
        fn default() -> Self {
            Self {
                user_agent: USER_AGENT.to_owned(),
                spacing: Duration::ZERO,
                budget: None,
                timeout: TIMEOUT,
                max_body_bytes: MAX_BODY_BYTES,
                max_image_bytes: MAX_BODY_BYTES,
            }
        }
    }

    /// Requests from this process over `reqwest`, for portals whose access is
    /// `any`.
    ///
    /// Redirects are followed here rather than by `reqwest`, so that each
    /// hop's address is checked against the endpoint's origins and the
    /// cookies a redirect sets reach the fetcher's jar.
    pub struct NativeTransport {
        client: reqwest::Client,
        pace: Arc<Pace>,
    }

    impl NativeTransport {
        /// OxidGene's transport, with the default [`NativeOptions`].
        ///
        /// # Errors
        ///
        /// The `reqwest` error when the client cannot be built (its TLS
        /// backend fails to initialise), for the caller to log.
        pub fn new() -> Result<Self, reqwest::Error> {
            Self::with_options(NativeOptions::default())
        }

        /// A transport with the caller's name, spacing, budget, timeout and
        /// body bounds.
        ///
        /// # Errors
        ///
        /// The `reqwest` error when the client cannot be built: its TLS
        /// backend fails to initialise, or the `User-Agent` is no header
        /// value.
        pub fn with_options(options: NativeOptions) -> Result<Self, reqwest::Error> {
            let client = reqwest::Client::builder()
                .user_agent(options.user_agent.as_str())
                .timeout(options.timeout)
                .retry(reqwest::retry::never())
                .redirect(reqwest::redirect::Policy::none())
                // A fresh connection per request: some portals answer
                // `HTTP/1.0` with `Connection: Keep-Alive`, then drop the
                // reused connection mid-answer (Pas-de-Calais). A resolution
                // sends a handful of requests, so pooling saves little.
                .pool_max_idle_per_host(0)
                .build()?;
            Ok(Self {
                client,
                pace: Arc::new(Pace {
                    spacing: options.spacing,
                    budget: options.budget,
                    max_body_bytes: options.max_body_bytes,
                    max_image_bytes: options.max_image_bytes,
                    origins: Mutex::new(HashMap::new()),
                }),
            })
        }

        /// The requests sent to `origin` so far, each redirect counted.
        pub fn requests_sent(&self, origin: &str) -> u32 {
            self.pace.origins.lock().map_or(0, |origins| {
                origins.get(origin).map_or(0, |sent| sent.count)
            })
        }

        /// A fetcher bound to the endpoint's origins, which also reads binary
        /// answers ([`NativeFetcher::bytes`]).
        ///
        /// # Errors
        ///
        /// [`FetchError::NotAllowed`] for an endpoint whose origins are not
        /// `https` and that the catalogue does not mark `insecure_http`.
        pub fn fetcher(&self, endpoint: &PortalEndpoint) -> Result<NativeFetcher, FetchError> {
            check_scheme(endpoint)?;
            Ok(NativeFetcher {
                client: self.client.clone(),
                endpoint: endpoint.clone(),
                jar: CookieJar::default(),
                pace: Arc::clone(&self.pace),
            })
        }
    }

    impl PortalTransport for NativeTransport {
        fn is_browser(&self) -> bool {
            false
        }

        fn connect<'a>(
            &'a self,
            endpoint: &'a PortalEndpoint,
        ) -> BoxFuture<'a, Result<Box<dyn PortalFetch + 'a>, FetchError>> {
            let fetch = self.fetcher(endpoint);
            Box::pin(async move { fetch.map(|fetch| Box::new(fetch) as Box<dyn PortalFetch>) })
        }
    }

    /// What the transport's fetchers share: the spacing and the budget per
    /// origin, and when each origin may be sent its next request.
    struct Pace {
        spacing: Duration,
        budget: Option<u32>,
        max_body_bytes: usize,
        max_image_bytes: usize,
        origins: Mutex<HashMap<String, Sent>>,
    }

    #[derive(Default)]
    struct Sent {
        count: u32,
        next: Option<Instant>,
    }

    impl Pace {
        /// Counts one request to `origin` against the budget and reserves
        /// its turn: how long to wait before sending it.
        fn reserve(&self, origin: &str) -> Result<Duration, FetchError> {
            let mut origins = self.origins.lock().map_err(|_| FetchError::Network)?;
            let sent = origins.entry(origin.to_owned()).or_default();
            if self.budget.is_some_and(|budget| sent.count >= budget) {
                return Err(FetchError::BudgetSpent);
            }
            sent.count += 1;
            let now = Instant::now();
            let at = sent.next.filter(|next| *next > now).unwrap_or(now);
            sent.next = Some(at + self.spacing);
            Ok(at - now)
        }
    }

    /// Requests on one portal within one resolution, or one download: the
    /// cookies its answers set are sent back by its following requests.
    pub struct NativeFetcher {
        client: reqwest::Client,
        endpoint: PortalEndpoint,
        jar: CookieJar,
        pace: Arc<Pace>,
    }

    impl NativeFetcher {
        /// The body of a `GET` of `url`, a path and query on the portal's
        /// origin or an absolute address on one of the endpoint's origins,
        /// as bytes with the answer's `Content-Type`: an image, for a tool
        /// downloading the views. OxidGene itself never requests one
        /// (Archive Portals §8).
        ///
        /// # Errors
        ///
        /// As [`PortalFetch::request`]: an error status, a redirect off the
        /// endpoint's origins, a body past the bound, a spent budget.
        pub async fn bytes(&self, url: &str) -> Result<(Vec<u8>, Option<String>), FetchError> {
            let response = self.send(&PortalRequest::get(url)).await?;
            let content_type = response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            let body = read_body(response, self.pace.max_image_bytes).await?;
            Ok((body, content_type))
        }

        /// The final answer to `request`, a success, after its redirects.
        async fn send(&self, request: &PortalRequest) -> Result<reqwest::Response, FetchError> {
            let mut hop = request.clone();
            hop.url = request_url(&self.endpoint, request)?;
            let mut redirect = 0;
            for _ in 0..=MAX_REDIRECTS {
                let response = self.send_one(&hop).await?;
                let status = response.status();
                if !status.is_redirection() {
                    if !status.is_success() {
                        // Read, bounded, only to describe the refusal: its
                        // title, and whether it is an anti-bot page.
                        let body = read_body(response, MAX_BODY_BYTES)
                            .await
                            .map(|body| String::from_utf8_lossy(&body).into_owned())
                            .unwrap_or_default();
                        return Err(FetchError::Refused(Refusal::new(status.as_u16(), &body)));
                    }
                    return Ok(response);
                }
                let location = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or(FetchError::Status(status.as_u16()))?;
                redirect = status.as_u16();
                let next = redirect_url(&hop.url, location);
                hop.url = request_url(&self.endpoint, &PortalRequest::get(next))?;
                // A 303, and in practice a 301 or 302 after a form, turn the
                // request into a `GET`; 307 and 308 keep it.
                if !matches!(status.as_u16(), 307 | 308) {
                    hop.method = Method::Get;
                    hop.body = None;
                }
            }
            // Out of redirects, on the portal's own origins: a loop the
            // portal answers, reported with its last redirect status.
            Err(FetchError::Status(redirect))
        }

        async fn text(&self, request: &PortalRequest) -> Result<String, FetchError> {
            let response = self.send(request).await?;
            let body = read_body(response, self.pace.max_body_bytes).await?;
            Ok(String::from_utf8_lossy(&body).into_owned())
        }

        /// One hop, with the jar's cookies for its origin, keeping the
        /// cookies its response sets, once its turn on the origin has come.
        async fn send_one(&self, hop: &PortalRequest) -> Result<reqwest::Response, FetchError> {
            let origin = origin_of(&hop.url).ok_or(FetchError::NotSameOrigin)?;
            let wait = self.pace.reserve(origin)?;
            if !wait.is_zero() {
                tokio::time::sleep(wait).await;
            }
            let method = match hop.method {
                Method::Get => reqwest::Method::GET,
                Method::Post => reqwest::Method::POST,
            };
            let mut builder = self.client.request(method, &hop.url);
            for (name, value) in &hop.headers {
                builder = builder.header(name.as_str(), value.as_str());
            }
            if let Some(cookies) = self.jar.header(origin) {
                builder = builder.header(reqwest::header::COOKIE, cookies);
            }
            if let Some(body) = &hop.body {
                builder = builder.body(body.clone());
            }
            let response = builder.send().await.map_err(classify)?;
            for value in response.headers().get_all(reqwest::header::SET_COOKIE) {
                if let Ok(value) = value.to_str() {
                    self.jar.store(origin, value);
                }
            }
            Ok(response)
        }
    }

    impl PortalFetch for NativeFetcher {
        fn request<'a>(
            &'a self,
            request: &'a PortalRequest,
        ) -> BoxFuture<'a, Result<String, FetchError>> {
            Box::pin(self.text(request))
        }
    }

    async fn read_body(
        mut response: reqwest::Response,
        bound: usize,
    ) -> Result<Vec<u8>, FetchError> {
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(classify)? {
            if body.len() + chunk.len() > bound {
                return Err(FetchError::TooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }

    /// A `reqwest` failure as the transport reports it: a request it could
    /// not even build (a header value it refuses) is one this crate may not
    /// send, not a portal out of reach.
    fn classify(error: reqwest::Error) -> FetchError {
        if error.is_timeout() {
            FetchError::Timeout
        } else if error.is_builder() {
            FetchError::NotAllowed
        } else {
            FetchError::Network
        }
    }

    /// The cookies of one fetcher, by origin, for as long as the resolution
    /// it serves.
    ///
    /// Kept by hand rather than with `reqwest`'s cookie store: a fetcher
    /// lives for one resolution on the few origins of one portal, so the
    /// attributes that scope a cookie in a browser (domain, path, expiry)
    /// have nothing to separate, and the store would add two crates to the
    /// server for what a name-value list does. A cookie set empty, or with
    /// `Max-Age=0`, is removed.
    #[derive(Default)]
    pub(super) struct CookieJar(Mutex<Vec<(String, String, String)>>);

    impl CookieJar {
        pub(super) fn store(&self, origin: &str, set_cookie: &str) {
            let mut attributes = set_cookie.split(';');
            let Some((name, value)) = attributes.next().and_then(|pair| pair.split_once('='))
            else {
                return;
            };
            let (name, value) = (name.trim(), value.trim());
            if name.is_empty() {
                return;
            }
            let expired = value.is_empty()
                || attributes.any(|attribute| {
                    attribute.trim().split_once('=').is_some_and(|(key, age)| {
                        key.eq_ignore_ascii_case("max-age") && age.trim().starts_with(['0', '-'])
                    })
                });
            let Ok(mut cookies) = self.0.lock() else {
                return;
            };
            cookies.retain(|(at, known, _)| !(at == origin && known == name));
            if !expired {
                cookies.push((origin.to_owned(), name.to_owned(), value.to_owned()));
            }
        }

        pub(super) fn header(&self, origin: &str) -> Option<String> {
            let cookies = self.0.lock().ok()?;
            let header = cookies
                .iter()
                .filter(|(at, _, _)| at == origin)
                .map(|(_, name, value)| format!("{name}={value}"))
                .collect::<Vec<_>>()
                .join("; ");
            (!header.is_empty()).then_some(header)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::super::REFUSAL_TEXT_CHARS;
        use super::*;

        #[test]
        fn a_request_reqwest_cannot_build_is_not_allowed() {
            let error = reqwest::Client::new()
                .get("https://archives.example.org/")
                .header("x-test", "a\0b")
                .build()
                .expect_err("a NUL byte is no header value");
            assert_eq!(classify(error), FetchError::NotAllowed);
        }

        #[test]
        fn builds_a_client_that_is_not_a_browser() {
            let transport = NativeTransport::new().expect("a client");
            assert!(!transport.is_browser());
            assert_eq!(NativeOptions::default().user_agent, USER_AGENT);
        }

        #[test]
        fn defaults_to_the_bounds_of_oxidgene() {
            let options = NativeOptions::default();
            assert_eq!(options.timeout, Duration::from_secs(30));
            assert_eq!(options.max_body_bytes, 8 * 1024 * 1024);
            assert_eq!(options.max_image_bytes, 8 * 1024 * 1024);
        }

        /// A portal on the loopback address answering each connection in
        /// turn with `(status line, body)`, after `delay`; its endpoint, over
        /// plain `http`, which only a catalogue exception allows.
        fn serve(answers: Vec<(&'static str, Vec<u8>)>, delay: Duration) -> PortalEndpoint {
            use std::io::{Read, Write};
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
            let origin = format!("http://{}", listener.local_addr().expect("an address"));
            std::thread::spawn(move || {
                for (status, body) in answers {
                    let Ok((mut stream, _)) = listener.accept() else {
                        return;
                    };
                    let mut request = [0_u8; 4096];
                    let _ = stream.read(&mut request);
                    std::thread::sleep(delay);
                    let head = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(&body);
                }
            });
            PortalEndpoint {
                start: format!("{origin}/"),
                origin,
                other_origins: Vec::new(),
                access: crate::platform::Access::Any,
                insecure_http: true,
            }
        }

        async fn refused(status: &'static str, page: &str) -> FetchError {
            let endpoint = serve(vec![(status, page.as_bytes().to_vec())], Duration::ZERO);
            let transport = NativeTransport::new().expect("a client");
            let fetcher = transport.fetcher(&endpoint).expect("a fetcher");
            fetcher.get("/page").await.expect_err("an error status")
        }

        #[tokio::test]
        async fn a_refusal_carries_its_status_and_the_title_of_its_page() {
            let error = refused(
                "403 Forbidden",
                "<html><head><title> Attack detected </title></head><body>Your request was blocked.</body></html>",
            )
            .await;
            let refusal = error.refusal().expect("a refusal");
            assert_eq!(refusal.status, 403);
            assert_eq!(refusal.title.as_deref(), Some("Attack detected"));
            assert!(refusal.excerpt.is_empty());
            assert!(refusal.is_anti_bot() && refusal.is_waf_block());
            assert_eq!(
                error.to_string(),
                "the portal answered with status 403 (\"Attack detected\")"
            );
            // A resolution sees what it saw before: an anti-bot page.
            assert_eq!(error.plain(), FetchError::Challenged);
        }

        #[tokio::test]
        async fn a_plain_forbidden_is_no_waf_block() {
            let error = refused(
                "403 Forbidden",
                "<html><head><title>403 Forbidden</title></head><body>Directory listing denied.</body></html>",
            )
            .await;
            let refusal = error.refusal().expect("a refusal");
            assert_eq!(
                (refusal.status, refusal.title.as_deref()),
                (403, Some("403 Forbidden"))
            );
            assert!(!refusal.is_anti_bot() && !refusal.is_waf_block());
            assert_eq!(error.plain(), FetchError::Status(403));
        }

        #[tokio::test]
        async fn a_check_is_told_from_a_block_and_keeps_its_status() {
            let error = refused(
                "429 Too Many Requests",
                "<html><head><title>Un instant…</title></head><body>…</body></html>",
            )
            .await;
            let refusal = error.refusal().expect("a refusal");
            assert_eq!(refusal.status, 429);
            assert!(refusal.is_anti_bot() && !refusal.is_waf_block());
        }

        #[tokio::test]
        async fn a_page_without_a_title_gives_its_first_words_bounded() {
            let text = "Down for maintenance ".repeat(40);
            let error = refused("503 Service Unavailable", &format!("<p>{text}</p>")).await;
            let refusal = error.refusal().expect("a refusal");
            assert_eq!(refusal.status, 503);
            assert_eq!(refusal.title, None);
            assert!(refusal.excerpt.starts_with("Down for maintenance Down"));
            assert_eq!(refusal.excerpt.chars().count(), REFUSAL_TEXT_CHARS);
            assert_eq!(error.plain(), FetchError::Status(503));
            // An empty answer says nothing more than its status.
            let error = refused("500 Internal Server Error", "").await;
            assert_eq!(error.to_string(), "the portal answered with status 500");
        }

        #[tokio::test]
        async fn a_multibyte_page_is_cut_on_a_character() {
            let error = refused("502 Bad Gateway", &"é".repeat(5000)).await;
            let refusal = error.refusal().expect("a refusal");
            assert_eq!(refusal.excerpt.chars().count(), REFUSAL_TEXT_CHARS);
        }

        #[tokio::test]
        async fn gives_up_after_the_timeout_the_caller_set() {
            let endpoint = serve(
                vec![("200 OK", b"late".to_vec())],
                Duration::from_millis(1500),
            );
            let transport = NativeTransport::with_options(NativeOptions {
                timeout: Duration::from_millis(200),
                ..NativeOptions::default()
            })
            .expect("a client");
            let fetcher = transport.fetcher(&endpoint).expect("a fetcher");
            assert_eq!(fetcher.get("/slow").await, Err(FetchError::Timeout));
        }

        #[tokio::test]
        async fn bounds_text_and_images_apart() {
            let page = vec![b'a'; 100];
            let endpoint = serve(
                vec![
                    ("200 OK", page.clone()),
                    ("200 OK", page.clone()),
                    ("200 OK", page.clone()),
                ],
                Duration::ZERO,
            );
            let transport = NativeTransport::with_options(NativeOptions {
                max_body_bytes: 50,
                max_image_bytes: 200,
                ..NativeOptions::default()
            })
            .expect("a client");
            let fetcher = transport.fetcher(&endpoint).expect("a fetcher");
            // Text past its bound is refused; the same size is an image
            // within its own.
            assert_eq!(fetcher.get("/text").await, Err(FetchError::TooLarge));
            let (bytes, content_type) = fetcher.bytes("/image").await.expect("an image");
            assert_eq!(bytes, page);
            assert_eq!(content_type.as_deref(), Some("text/html"));

            let strict = NativeTransport::with_options(NativeOptions {
                max_image_bytes: 99,
                ..NativeOptions::default()
            })
            .expect("a client");
            let fetcher = strict.fetcher(&endpoint).expect("a fetcher");
            assert_eq!(fetcher.bytes("/image").await, Err(FetchError::TooLarge));
        }

        #[test]
        fn spaces_and_counts_the_requests_of_each_origin() {
            let transport = NativeTransport::with_options(NativeOptions {
                user_agent: "example-tool/1".to_owned(),
                spacing: Duration::from_secs(8),
                budget: Some(2),
                ..NativeOptions::default()
            })
            .expect("a client");
            let pace = &transport.pace;
            let portal = "https://archives.example.org";
            // The first request goes at once, the next waits its turn.
            assert_eq!(pace.reserve(portal), Ok(Duration::ZERO));
            let wait = pace.reserve(portal).expect("within the budget");
            assert!(wait > Duration::from_secs(7) && wait <= Duration::from_secs(8));
            // Another origin has its own turn and budget.
            assert_eq!(pace.reserve("https://api.example.org"), Ok(Duration::ZERO));
            // The budget spent, nothing more is sent to the origin.
            assert_eq!(pace.reserve(portal), Err(FetchError::BudgetSpent));
            assert_eq!(transport.requests_sent(portal), 2);
            assert_eq!(transport.requests_sent("https://api.example.org"), 1);
            // OxidGene's own transport neither spaces nor counts against a
            // budget.
            let own = NativeTransport::new().expect("a client");
            for _ in 0..3 {
                assert_eq!(own.pace.reserve(portal), Ok(Duration::ZERO));
            }
        }

        #[test]
        fn keeps_cookies_per_origin_until_removed() {
            let jar = CookieJar::default();
            let portal = "https://archives.example.org";
            jar.store(portal, "session=abc; Path=/; HttpOnly");
            jar.store(portal, "licence=1");
            jar.store("https://api.example.org", "key=z");
            assert_eq!(
                jar.header(portal).as_deref(),
                Some("session=abc; licence=1")
            );

            jar.store(portal, "session=def");
            assert_eq!(
                jar.header(portal).as_deref(),
                Some("licence=1; session=def")
            );
            jar.store(portal, "licence=; Max-Age=0");
            jar.store(portal, "session=gone; Max-Age=0");
            assert_eq!(jar.header(portal), None);
            assert_eq!(
                jar.header("https://api.example.org").as_deref(),
                Some("key=z")
            );
            jar.store(portal, "malformed");
            assert_eq!(jar.header(portal), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::Access;

    fn endpoint() -> PortalEndpoint {
        PortalEndpoint {
            origin: "https://archives.example.org".to_owned(),
            other_origins: vec!["https://api.example.org".to_owned()],
            start: "https://archives.example.org/search".to_owned(),
            access: Access::Any,
            insecure_http: false,
        }
    }

    #[test]
    fn identifies_oxidgene() {
        assert!(USER_AGENT.starts_with("OxidGene/"));
        assert!(USER_AGENT.ends_with("(+https://github.com/trois-six/oxidgene)"));
    }

    #[test]
    fn stays_on_the_portal_origin() {
        let origin = "https://archives.example.org";
        assert_eq!(
            portal_url(origin, "/_recherche-api/moteur?refUnique=x").as_deref(),
            Ok("https://archives.example.org/_recherche-api/moteur?refUnique=x")
        );
        for path in [
            "//elsewhere.example.org/",
            "https://elsewhere.example.org/",
            "relative",
            "/path with space",
            "/path#fragment",
            "/\\elsewhere",
            "",
        ] {
            assert_eq!(
                portal_url(origin, path),
                Err(FetchError::NotSameOrigin),
                "{path}"
            );
        }
    }

    #[test]
    fn reaches_only_the_declared_origins() {
        let endpoint = endpoint();
        assert_eq!(
            request_url(&endpoint, &PortalRequest::get("/search?q=1")).as_deref(),
            Ok("https://archives.example.org/search?q=1")
        );
        let api = PortalRequest::post("https://api.example.org/v1/Query", "application/json", "{}")
            .header("ApiKey", "public");
        assert_eq!(
            request_url(&endpoint, &api).as_deref(),
            Ok("https://api.example.org/v1/Query")
        );
        for url in [
            "https://elsewhere.example.org/v1",
            "https://api.example.org.elsewhere.example/v1",
            "http://archives.example.org/search",
            "https://api.example.org//elsewhere.example/",
        ] {
            assert_eq!(
                request_url(&endpoint, &PortalRequest::get(url)),
                Err(FetchError::NotSameOrigin),
                "{url}"
            );
        }
    }

    #[test]
    fn reaches_plain_http_only_for_a_marked_endpoint() {
        let plain = PortalEndpoint {
            origin: "http://archives.example.org".to_owned(),
            other_origins: Vec::new(),
            start: "http://archives.example.org/search".to_owned(),
            ..endpoint()
        };
        assert_eq!(check_scheme(&plain), Err(FetchError::NotAllowed));
        assert_eq!(
            request_url(&plain, &PortalRequest::get("/search?q=1")),
            Err(FetchError::NotAllowed)
        );
        assert_eq!(
            page_url(&plain, "/search", "table"),
            Err(FetchError::NotAllowed)
        );
        let marked = PortalEndpoint {
            insecure_http: true,
            ..plain
        };
        assert_eq!(check_scheme(&marked), Ok(()));
        assert_eq!(
            request_url(&marked, &PortalRequest::get("/search?q=1")).as_deref(),
            Ok("http://archives.example.org/search?q=1")
        );
        // A redirect to the same host over `https` leaves the declared
        // origin: a host answered by another server, which upgrades every
        // request, is not followed there (Archive Portals §11.3, overseas).
        assert_eq!(
            request_url(
                &marked,
                &PortalRequest::get(redirect_url(
                    "http://archives.example.org/search?q=1",
                    "https://archives.example.org/search?q=1"
                ))
            ),
            Err(FetchError::NotSameOrigin)
        );
        // A start page on another scheme is refused all the same.
        let mixed = PortalEndpoint {
            start: "ftp://archives.example.org/".to_owned(),
            ..marked
        };
        assert_eq!(check_scheme(&mixed), Err(FetchError::NotAllowed));
        assert_eq!(check_scheme(&endpoint()), Ok(()));
    }

    #[test]
    fn sends_only_allow_listed_headers_and_bodies_on_posts() {
        let endpoint = endpoint();
        let accepted = PortalRequest::get("/search").header("accept", "application/json");
        assert!(request_url(&endpoint, &accepted).is_ok());
        for request in [
            PortalRequest::get("/search").header("Cookie", "session=stolen"),
            PortalRequest::get("/search").header("Accept", "text/html\r\nX-Other: 1"),
            PortalRequest {
                body: Some("q=1".to_owned()),
                ..PortalRequest::get("/search")
            },
        ] {
            assert_eq!(
                request_url(&endpoint, &request),
                Err(FetchError::NotAllowed),
                "{request:?}"
            );
        }
        let form = PortalRequest::post("/search", "application/x-www-form-urlencoded", "q=1");
        assert_eq!(form.method.as_str(), "POST");
        assert!(request_url(&endpoint, &form).is_ok());
    }

    #[test]
    fn a_portal_admitting_pages_only_is_sent_no_request() {
        let endpoint = PortalEndpoint {
            access: Access::Page,
            ..endpoint()
        };
        assert_eq!(
            request_url(&endpoint, &PortalRequest::get("/search?q=1")),
            Err(FetchError::NotAllowed)
        );
        assert_eq!(
            page_url(&endpoint, "/search?q=1", "table.results").as_deref(),
            Ok("https://archives.example.org/search?q=1")
        );
        assert_eq!(
            page_url(&endpoint, "https://api.example.org/v1", "table"),
            Err(FetchError::NotSameOrigin)
        );
        assert_eq!(
            page_url(&endpoint, "/search", " "),
            Err(FetchError::NotAllowed)
        );
        assert!(Access::Page.needs_browser() && Access::Browser.needs_browser());
        assert!(!Access::Any.needs_browser());
    }

    #[test]
    fn a_transport_that_loads_no_page_refuses_one() {
        struct Plain;
        impl PortalFetch for Plain {
            fn request<'a>(
                &'a self,
                _request: &'a PortalRequest,
            ) -> BoxFuture<'a, Result<String, FetchError>> {
                Box::pin(async { Ok(String::new()) })
            }
        }
        assert_eq!(
            crate::tests::block_on(Plain.page("/search", "table")),
            Err(FetchError::NotAllowed)
        );
    }

    #[test]
    fn checks_the_answer_of_a_page() {
        let origins = vec!["https://archives.example.org".to_owned()];
        let url = "https://archives.example.org/_recherche-api/moteur";
        let answer = |status: u16, url: &str, body: &str| PageAnswer {
            status: Some(status),
            url: Some(url.to_owned()),
            body: Some(body.to_owned()),
            error: None,
        };
        assert_eq!(answer(200, url, "{}").result(&origins), Ok("{}".to_owned()));
        assert_eq!(
            answer(503, url, "").result(&origins),
            Err(FetchError::Status(503))
        );
        assert_eq!(
            answer(200, "https://elsewhere.example.org/", "").result(&origins),
            Err(FetchError::NotSameOrigin)
        );
        // A challenge refusing the request, and one let through as a success,
        // which the adapter tells apart when it cannot read it.
        assert_eq!(
            answer(403, url, "<html><title>Request Rejected</title></html>").result(&origins),
            Err(FetchError::Challenged)
        );
        assert_eq!(
            answer(403, url, "Forbidden").result(&origins),
            Err(FetchError::Status(403))
        );
        let failed = |error: &str| PageAnswer {
            error: Some(error.to_owned()),
            ..PageAnswer::default()
        };
        assert_eq!(failed("timeout").result(&origins), Err(FetchError::Timeout));
        assert_eq!(
            failed("challenged").result(&origins),
            Err(FetchError::Challenged)
        );
        assert_eq!(failed("network").result(&origins), Err(FetchError::Network));
        let parsed: PageAnswer = serde_json::from_str(
            r#"{"status": 200, "url": "https://archives.example.org/", "body": "x"}"#,
        )
        .unwrap();
        assert_eq!(parsed.result(&origins), Ok("x".to_owned()));
    }

    #[test]
    fn resolves_a_redirect_as_a_browser_does() {
        let current = "https://archives.example.org/base/Recherche/Form.asp?MOD=1";
        for (location, expected) in [
            (
                "List.asp?RechDoc=1",
                "https://archives.example.org/base/Recherche/List.asp?RechDoc=1",
            ),
            ("/other?a=1", "https://archives.example.org/other?a=1"),
            (
                "https://elsewhere.example.org/x",
                "https://elsewhere.example.org/x",
            ),
            ("//elsewhere.example.org/x", "//elsewhere.example.org/x"),
            (
                "?page=2",
                "https://archives.example.org/base/Recherche/Form.asp?page=2",
            ),
            (
                "List.asp?back=https://archives.example.org/x",
                "https://archives.example.org/base/Recherche/List.asp?back=https://archives.example.org/x",
            ),
        ] {
            assert_eq!(redirect_url(current, location), expected, "{location}");
        }
        assert_eq!(
            redirect_url("https://archives.example.org", "list.asp"),
            "https://archives.example.org/list.asp"
        );
        assert_eq!(
            redirect_url("https://archives.example.org", "?page=2"),
            "https://archives.example.org/?page=2"
        );
    }

    #[test]
    fn reads_the_origin_of_an_address() {
        assert_eq!(
            origin_of("https://archives.example.org/a/b?c"),
            Some("https://archives.example.org")
        );
        assert_eq!(
            origin_of("https://archives.example.org:8443"),
            Some("https://archives.example.org:8443")
        );
        assert_eq!(origin_of("/path"), None);
        assert_eq!(origin_of("https:///path"), None);
    }
}
