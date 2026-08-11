use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ApiError {
    #[error("invalid api key")]
    InvalidApiKey,

    #[error("signature verification failed")]
    BadSignature,

    #[error("request timestamp outside the accepted window")]
    StaleTimestamp,

    #[error("service is revoked")]
    ServiceRevoked,

    #[error("authentication required")]
    Unauthenticated,

    #[error("permission denied")]
    Forbidden,

    #[error("{0} not found")]
    NotFound(&'static str),

    #[error("{0}")]
    BadRequest(String),

    #[error("{feature} is unavailable: {reason}")]
    FeatureUnavailable {
        feature: &'static str,
        reason: &'static str,
    },

    #[error("rate limit exceeded")]
    RateLimited,

    #[error("database error")]
    Database(#[from] sqlx::Error),

    #[error("internal error")]
    Internal(#[from] anyhow::Error),
}

impl ApiError {
    fn status(&self) -> StatusCode {
        match self {
            ApiError::InvalidApiKey
            | ApiError::BadSignature
            | ApiError::StaleTimestamp
            | ApiError::Unauthenticated => StatusCode::UNAUTHORIZED,

            ApiError::ServiceRevoked | ApiError::Forbidden => StatusCode::FORBIDDEN,

            ApiError::NotFound(_) => StatusCode::NOT_FOUND,
            ApiError::BadRequest(_) => StatusCode::BAD_REQUEST,
            ApiError::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            ApiError::FeatureUnavailable { .. } => StatusCode::NOT_IMPLEMENTED,

            ApiError::Database(_) | ApiError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn code(&self) -> &'static str {
        match self {
            ApiError::InvalidApiKey => "invalid_api_key",
            ApiError::BadSignature => "bad_signature",
            ApiError::StaleTimestamp => "stale_timestamp",
            ApiError::ServiceRevoked => "service_revoked",
            ApiError::Unauthenticated => "unauthenticated",
            ApiError::Forbidden => "forbidden",
            ApiError::NotFound(_) => "not_found",
            ApiError::BadRequest(_) => "bad_request",
            ApiError::FeatureUnavailable { .. } => "feature_unavailable",
            ApiError::RateLimited => "rate_limited",
            ApiError::Database(_) | ApiError::Internal(_) => "internal_error",
        }
    }
}

#[derive(Serialize)]
struct ErrorBody {
    error: &'static str,
    message: String,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.status();

        let message = match &self {
            ApiError::Database(e) => {
                tracing::error!(error = %e, "database error");
                "an internal error occurred".to_string()
            }
            ApiError::Internal(e) => {
                tracing::error!(error = %e, "internal error");
                "an internal error occurred".to_string()
            }
            other => {
                tracing::debug!(error = %other, "request rejected");
                other.to_string()
            }
        };

        (
            status,
            Json(ErrorBody {
                error: self.code(),
                message,
            }),
        )
            .into_response()
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
