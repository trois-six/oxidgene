//! Error handling: maps `OxidGeneError` to Axum HTTP responses.

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use oxidgene_core::OxidGeneError;
use oxidgene_core::error::ArchiveFailure;
use serde::Serialize;
use tracing::error;
use uuid::Uuid;

use crate::request_context::RequestContext;
use oxidgene_service::error_contract::{BUSY_RETRY_AFTER_SECS, classify, error_kind, is_busy};

/// JSON error body returned to clients.
#[derive(Debug, Serialize)]
pub struct ErrorBody {
    pub error: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<Uuid>,
}

/// Wrapper around `OxidGeneError` that implements `IntoResponse`.
pub struct ApiError(pub OxidGeneError);

impl From<OxidGeneError> for ApiError {
    fn from(err: OxidGeneError) -> Self {
        Self(err)
    }
}

impl ErrorBody {
    /// The public envelope for a domain error: its stable code and safe
    /// message, plus a logged request ID when the failure was unexpected.
    ///
    /// Shared by every surface that reports errors as JSON, so they cannot
    /// disagree on what a failure discloses.
    pub(crate) fn from_error(error: &OxidGeneError) -> Self {
        let contract = classify(error);
        let request_id = contract.unexpected.then(Uuid::now_v7);
        if let Some(request_id) = request_id {
            let request = RequestContext::current();
            error!(
                %request_id,
                error = contract.code,
                error.kind = error_kind(error),
                http.request.method = request.as_ref().map(|request| request.method.as_str()),
                http.route = request.as_ref().and_then(RequestContext::route),
                "request failed"
            );
        }
        Self {
            error: contract.code.to_string(),
            message: contract.message.to_string(),
            request_id,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = ErrorBody::from_error(&self.0);
        let mut response = (status(&self.0), axum::Json(body)).into_response();
        let retry_after = match self.0 {
            OxidGeneError::RateLimited { retry_after } => Some(retry_after),
            ref error if is_busy(error) => Some(BUSY_RETRY_AFTER_SECS),
            _ => None,
        };
        if let Some(retry_after) = retry_after
            && let Ok(value) = axum::http::HeaderValue::from_str(&retry_after.to_string())
        {
            response
                .headers_mut()
                .insert(axum::http::header::RETRY_AFTER, value);
        }
        response
    }
}

/// Give the documented error envelope to a client error no handler wrote.
///
/// Axum's extractors reject a request before the handler runs — an invalid
/// UUID in the path, a malformed or mistyped JSON body, a missing content
/// type, a body over the route's limit. Those answers are plain text, which a client parsing
/// [`ErrorBody`] cannot read. Applied once to the whole REST router, this
/// rewrites them into the envelope with the code their status stands for;
/// anything already JSON is left alone. A data error (`422`) is a validation
/// error like any other and is reported as `400`, the one status the
/// contract gives it.
pub async fn envelope_rejections(response: Response) -> Response {
    let status = response.status();
    let is_json = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("application/json"));
    if is_json || !status.is_client_error() {
        return response;
    }
    let (status, code, message) = match status {
        StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => (
            StatusCode::BAD_REQUEST,
            "validation_error",
            "The request is invalid",
        ),
        StatusCode::NOT_FOUND => (status, "not_found", "The requested resource was not found"),
        StatusCode::PAYLOAD_TOO_LARGE => (
            status,
            "payload_too_large",
            "The request exceeds the size limit",
        ),
        StatusCode::UNSUPPORTED_MEDIA_TYPE => (
            status,
            "unsupported_media_type",
            "The request format is unsupported",
        ),
        _ => return response,
    };
    let body = ErrorBody {
        error: code.to_string(),
        message: message.to_string(),
        request_id: None,
    };
    (status, axum::Json(body)).into_response()
}

/// The answer to a path no route matches: `404 not_found`, in the envelope.
pub async fn unknown_route() -> Response {
    let body = ErrorBody {
        error: "not_found".to_string(),
        message: "The requested resource was not found".to_string(),
        request_id: None,
    };
    (StatusCode::NOT_FOUND, axum::Json(body)).into_response()
}

fn status(error: &OxidGeneError) -> StatusCode {
    match error {
        OxidGeneError::NotFound { .. } => StatusCode::NOT_FOUND,
        OxidGeneError::Validation(_) | OxidGeneError::Gedcom(_) => StatusCode::BAD_REQUEST,
        OxidGeneError::Conflict(_) => StatusCode::CONFLICT,
        // A row a constraint of the schema refused (`error_contract`).
        OxidGeneError::Database(error) if error.kind().is_constraint_violation() => {
            StatusCode::CONFLICT
        }
        // A write the database could not take in time: to be sent again.
        error if is_busy(error) => StatusCode::SERVICE_UNAVAILABLE,
        OxidGeneError::Unauthenticated => StatusCode::UNAUTHORIZED,
        OxidGeneError::Forbidden => StatusCode::FORBIDDEN,
        OxidGeneError::RateLimited { .. } => StatusCode::TOO_MANY_REQUESTS,
        OxidGeneError::TooLarge(_) | OxidGeneError::QuotaExceeded => StatusCode::PAYLOAD_TOO_LARGE,
        OxidGeneError::Database(_) | OxidGeneError::Io(_) | OxidGeneError::Internal(_) => {
            StatusCode::INTERNAL_SERVER_ERROR
        }
        OxidGeneError::Archive(failure) => match failure {
            ArchiveFailure::NotACitation | ArchiveFailure::NoAdapter => {
                StatusCode::UNPROCESSABLE_ENTITY
            }
            ArchiveFailure::UnexpectedResponse
            | ArchiveFailure::Challenged
            | ArchiveFailure::Unreachable => StatusCode::BAD_GATEWAY,
            ArchiveFailure::Timeout => StatusCode::GATEWAY_TIMEOUT,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_errors_do_not_expose_their_internal_message() {
        let contract = classify(&OxidGeneError::Validation(
            "private field value".to_string(),
        ));

        assert_eq!(contract.code, "validation_error");
        assert_eq!(contract.message, "The request is invalid");
        assert!(!contract.unexpected);
    }

    #[test]
    fn unexpected_errors_receive_a_request_id() {
        let contract = classify(&OxidGeneError::Database("private SQL".into()));
        let request_id = contract.unexpected.then(Uuid::now_v7);

        assert_eq!(contract.code, "database_error");
        assert_eq!(contract.message, "The request could not be completed");
        assert!(request_id.is_some());
    }

    /// The status follows the code: a row the schema refused answers `409`
    /// like any other conflict, any other database failure `500`.
    #[test]
    fn a_broken_constraint_answers_as_a_conflict() {
        use oxidgene_core::error::DatabaseErrorKind;

        let refused = OxidGeneError::database(DatabaseErrorKind::UniqueViolation, "private SQL");
        assert_eq!(status(&refused), StatusCode::CONFLICT);
        let body = ErrorBody::from_error(&refused);
        assert_eq!(body.error, "conflict");
        assert!(body.request_id.is_none());

        let failed = OxidGeneError::database(DatabaseErrorKind::Connection, "private SQL");
        assert_eq!(status(&failed), StatusCode::INTERNAL_SERVER_ERROR);
    }

    /// A write the database was too busy to take answers `503 busy` with
    /// `Retry-After`, and is not logged as a server failure.
    #[test]
    fn a_busy_database_answers_as_retryable() {
        use oxidgene_core::error::DatabaseErrorKind;

        let response = ApiError(OxidGeneError::database(
            DatabaseErrorKind::Busy,
            "private SQL",
        ))
        .into_response();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            response
                .headers()
                .get(header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok()),
            Some("1")
        );
        let body =
            ErrorBody::from_error(&OxidGeneError::database(DatabaseErrorKind::Busy, "private"));
        assert_eq!(body.error, "busy");
        assert!(body.request_id.is_none());
    }
}
