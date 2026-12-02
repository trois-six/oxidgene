//! Starting the HTTP side of the backend: what the web server and the
//! desktop app's embedded server add to the shared steps of
//! `oxidgene_service::startup`.

use axum::Router;
use axum::http::HeaderValue;
use axum::routing::get;
use oxidgene_service::startup::{FailureKind, or_exit};

/// The header value `text`, or the end of the process (see [`or_exit`]):
/// `message` is logged under the `error` code `code`.
pub fn header_value_or_exit(text: &str, code: &'static str, message: &'static str) -> HeaderValue {
    or_exit(
        text.parse::<HeaderValue>().map_err(|_| InvalidHeader),
        code,
        message,
    )
}

/// A configured value that is no header value.
struct InvalidHeader;

impl FailureKind for InvalidHeader {
    fn failure_kind(&self) -> &'static str {
        "invalid_header_value"
    }
}

/// `api` behind a `GET /healthz` answering `200 OK` with `{"status":"ok"}`.
pub fn with_health_check(api: Router) -> Router {
    Router::new().route("/healthz", get(healthz)).merge(api)
}

async fn healthz() -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({ "status": "ok" }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_value_that_parses_is_kept() {
        assert_eq!(
            header_value_or_exit("https://example.invalid", "test", "test"),
            "https://example.invalid"
        );
        let invalid = "a\nb".parse::<HeaderValue>().map_err(|_| InvalidHeader);
        assert_eq!(
            invalid.err().map(|failure| failure.failure_kind()),
            Some("invalid_header_value")
        );
    }
}
