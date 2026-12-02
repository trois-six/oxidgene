//! The HTTP side of the `oidc` mode's sessions (docs/authentication.md
//! §4.4–§4.7, §5): the CSRF defences of a cookie-authenticated write and
//! the answer a refused credential gets. The sessions themselves are
//! `oxidgene_service::auth::session`'s.

use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use oxidgene_db::repo::Connections;
use oxidgene_service::auth::Oidc;
use oxidgene_service::auth::crypto::digest;
use oxidgene_service::auth::rate_limit::RateLimited;
pub(crate) use oxidgene_service::auth::session::Refusal;
use oxidgene_service::auth::session::ResolvedSession;
use oxidgene_service::auth::store::Session;

use super::cookie;
use crate::access::constant_time_eq;
use crate::rest::error::{ApiError, ErrorBody};

/// The header a cookie-authenticated write carries its CSRF token in.
pub(crate) const CSRF_HEADER: &str = "x-oxidgene-csrf";

/// The session the cookie value `cookie` names, its access token fresh and
/// valid, with its user. `writes` holds the headers of a state-changing
/// request, whose CSRF token and origin are checked first.
pub(crate) async fn resolve_session(
    oidc: &Oidc,
    db: &Connections,
    cookie: &str,
    writes: Option<&HeaderMap>,
) -> Result<ResolvedSession, Refusal> {
    let session = oidc.live_session(cookie).await?;
    if let Some(headers) = writes {
        check_write(oidc, headers, &session)?;
    }
    oidc.resolve_live_session(db, session).await
}

/// The three CSRF defences' two the server checks (§4.4): the CSRF header,
/// compared in constant time, and the origin.
pub(crate) fn check_write(
    oidc: &Oidc,
    headers: &HeaderMap,
    session: &Session,
) -> Result<(), Refusal> {
    // The session was found by its cookie's digest, so its CSRF digest is
    // that cookie's; the header must match it.
    let given = headers
        .get(CSRF_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(digest);
    let token_ok =
        given.is_some_and(|given| constant_time_eq(given.as_bytes(), session.csrf_hash.as_bytes()));
    let origin_ok = headers
        .get(header::ORIGIN)
        .is_none_or(|origin| origin.as_bytes() == oidc.config.public_origin.as_bytes());
    if token_ok && origin_ok {
        Ok(())
    } else {
        tracing::info!(
            auth = "csrf_refused",
            client_id = %session.client_id,
            "A write without its CSRF token or from another origin was refused"
        );
        Err(Refusal::forbidden())
    }
}

/// The answer to a refused credential: its status, the standard envelope,
/// the session cookie cleared when its session is gone, the wait of a
/// rate-limited caller, and why a bearer token was refused.
pub(crate) fn refusal_response(refusal: Refusal) -> Response {
    let (status, message) = match refusal.code() {
        "unauthenticated" => (StatusCode::UNAUTHORIZED, "Authentication is required"),
        "forbidden" => (StatusCode::FORBIDDEN, "The request is not allowed"),
        "rate_limited" => (
            StatusCode::TOO_MANY_REQUESTS,
            "Too many requests; try again later",
        ),
        _ => (
            StatusCode::SERVICE_UNAVAILABLE,
            "The identity provider is unavailable",
        ),
    };
    let body = ErrorBody {
        error: refusal.code().to_string(),
        message: message.to_string(),
        request_id: None,
    };
    let mut response = (status, axum::Json(body)).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if refusal.clears_session() {
        cookie::end_session(headers);
    }
    if let Some(seconds) = refusal.retry_after() {
        headers.insert(header::RETRY_AFTER, HeaderValue::from(seconds));
    }
    if refusal.is_bearer() && status == StatusCode::UNAUTHORIZED {
        headers.insert(
            header::WWW_AUTHENTICATE,
            HeaderValue::from_static("Bearer error=\"invalid_token\""),
        );
    }
    response
}

/// A request past its rate limit: `429 rate_limited`, with the seconds
/// until the window ends as `Retry-After`.
pub(crate) fn rate_limited_response(limited: RateLimited) -> Response {
    ApiError(limited.into()).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_clears_an_ended_session_and_explains_a_bearer_failure() {
        let response = refusal_response(Refusal::ended());
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
        assert!(cookie.contains("__Host-oxidgene=") && cookie.contains("Max-Age=0"));
        let response = refusal_response(Refusal::unauthenticated().bearer());
        assert_eq!(
            response.headers()[header::WWW_AUTHENTICATE],
            "Bearer error=\"invalid_token\""
        );
        assert!(response.headers().get(header::SET_COOKIE).is_none());
    }

    #[test]
    fn a_rate_limited_caller_is_told_how_long_to_wait() {
        let response = rate_limited_response(RateLimited { retry_after: 7 });
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response.headers()[header::RETRY_AFTER], "7");
    }
}
