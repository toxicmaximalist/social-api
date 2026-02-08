//! Domain error types
//!
//! Defines all error types that can occur in the domain layer,
//! with mapping to HTTP status codes.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use thiserror::Error;
use uuid::Uuid;

/// Domain error type
#[derive(Debug, Error)]
pub enum DomainError {
    #[error("Unauthorized: {0}")]
    Unauthorized(String),

    #[error("Content not found: {content_type}/{content_id}")]
    ContentNotFound {
        content_type: String,
        content_id: String,
    },

    #[error("Unknown content type: {0}")]
    ContentTypeUnknown(String),

    #[error("Invalid content ID: {0}")]
    InvalidContentId(String),

    #[error("Batch too large: {size} items (max {max})")]
    BatchTooLarge { size: usize, max: usize },

    #[error("Invalid cursor: {0}")]
    InvalidCursor(String),

    #[error("Invalid time window: {0}")]
    InvalidWindow(String),

    #[error("Rate limited")]
    RateLimited { retry_after: u64 },

    #[error("Dependency unavailable: {service}")]
    DependencyUnavailable { service: String },

    #[error("Internal error: {0}")]
    Internal(String),
}

impl DomainError {
    /// Get the error code string
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unauthorized(_) => "UNAUTHORIZED",
            Self::ContentNotFound { .. } => "CONTENT_NOT_FOUND",
            Self::ContentTypeUnknown(_) => "CONTENT_TYPE_UNKNOWN",
            Self::InvalidContentId(_) => "INVALID_CONTENT_ID",
            Self::BatchTooLarge { .. } => "BATCH_TOO_LARGE",
            Self::InvalidCursor(_) => "INVALID_CURSOR",
            Self::InvalidWindow(_) => "INVALID_WINDOW",
            Self::RateLimited { .. } => "RATE_LIMITED",
            Self::DependencyUnavailable { .. } => "DEPENDENCY_UNAVAILABLE",
            Self::Internal(_) => "INTERNAL_ERROR",
        }
    }

    /// Get the HTTP status code
    pub fn status_code(&self) -> StatusCode {
        match self {
            Self::Unauthorized(_) => StatusCode::UNAUTHORIZED,
            Self::ContentNotFound { .. } => StatusCode::NOT_FOUND,
            Self::ContentTypeUnknown(_) => StatusCode::BAD_REQUEST,
            Self::InvalidContentId(_) => StatusCode::BAD_REQUEST,
            Self::BatchTooLarge { .. } => StatusCode::BAD_REQUEST,
            Self::InvalidCursor(_) => StatusCode::BAD_REQUEST,
            Self::InvalidWindow(_) => StatusCode::BAD_REQUEST,
            Self::RateLimited { .. } => StatusCode::TOO_MANY_REQUESTS,
            Self::DependencyUnavailable { .. } => StatusCode::SERVICE_UNAVAILABLE,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

/// Error response body following the API spec
#[derive(Debug, Serialize)]
pub struct ErrorResponse {
    pub error: ErrorBody,
}

#[derive(Debug, Serialize)]
pub struct ErrorBody {
    pub code: String,
    pub message: String,
    pub request_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}

impl ErrorResponse {
    pub fn new(error: &DomainError, request_id: impl Into<String>) -> Self {
        let details = match error {
            DomainError::ContentNotFound { content_type, content_id } => {
                Some(serde_json::json!({
                    "content_type": content_type,
                    "content_id": content_id
                }))
            }
            DomainError::BatchTooLarge { size, max } => {
                Some(serde_json::json!({
                    "size": size,
                    "max": max
                }))
            }
            DomainError::RateLimited { retry_after } => {
                Some(serde_json::json!({
                    "retry_after": retry_after
                }))
            }
            DomainError::DependencyUnavailable { service } => {
                Some(serde_json::json!({
                    "service": service
                }))
            }
            _ => None,
        };

        Self {
            error: ErrorBody {
                code: error.code().to_string(),
                message: error.to_string(),
                request_id: request_id.into(),
                details,
            },
        }
    }
}

/// Convert DomainError into an Axum response
impl IntoResponse for DomainError {
    fn into_response(self) -> Response {
        let status = self.status_code();
        
        // Use a placeholder request_id - in practice this is set by middleware
        let request_id = Uuid::new_v4().to_string();
        
        let mut response = axum::Json(ErrorResponse::new(&self, &request_id)).into_response();
        *response.status_mut() = status;

        // Add Retry-After header for rate limiting
        if let DomainError::RateLimited { retry_after } = &self {
            response.headers_mut().insert(
                "Retry-After",
                retry_after.to_string().parse().unwrap(),
            );
        }

        response
    }
}

/// Result type alias using DomainError
pub type DomainResult<T> = Result<T, DomainError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_error_codes() {
        assert_eq!(DomainError::Unauthorized("test".into()).code(), "UNAUTHORIZED");
        assert_eq!(
            DomainError::ContentNotFound {
                content_type: "post".into(),
                content_id: "123".into()
            }.code(),
            "CONTENT_NOT_FOUND"
        );
        assert_eq!(DomainError::ContentTypeUnknown("foo".into()).code(), "CONTENT_TYPE_UNKNOWN");
    }

    #[test]
    fn test_status_codes() {
        assert_eq!(DomainError::Unauthorized("test".into()).status_code(), StatusCode::UNAUTHORIZED);
        assert_eq!(DomainError::RateLimited { retry_after: 60 }.status_code(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(DomainError::Internal("error".into()).status_code(), StatusCode::INTERNAL_SERVER_ERROR);
    }
}
