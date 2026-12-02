//! The HTTP side of the web build's authentication
//! (docs/authentication.md): the `auth` feature, which the standalone server
//! enables and the desktop never does (§7). Accounts, sessions, tokens and
//! the session store are `oxidgene_service::auth`'s.
//!
//! - `layer` turns each request's cookie or bearer token into the
//!   [`Principal`](oxidgene_service::auth::Principal) every handler and
//!   resolver receives; `bff` answers the `/auth/*` routes of the
//!   Backend-for-Frontend.
//! - `session` checks a cookie-authenticated write's CSRF defences and
//!   answers a refused credential; `cookie` reads and writes the cookies.
//! - [`client`] reads the address a request comes from behind the trusted
//!   proxies, which the rate limits count by.

pub(crate) mod bff;
pub mod client;
pub(crate) mod cookie;
pub(crate) mod layer;
pub(crate) mod session;
