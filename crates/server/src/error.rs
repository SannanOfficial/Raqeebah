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

    #[error("rate limit exceeded; retry after {retry_after_seconds}s")]
    RateLimited { retry_after_seconds: u32 },

    #[error("database error")]
    Database(#[from] sqlx::Error),

    #[error("internal error")]
    Internal(#[from] anyhow::Error),
}

/// A hint longer than a client's own maximum backoff tells it something it
/// will not honour. The CLI caps at 60s, so there is nothing to gain past that.
///
/// Since the SDKs began reading this header rather than ignoring it, that is a
/// coupling rather than an observation: all three clamp an incoming hint to the
/// same 60 seconds, so a larger value here would be silently cut down at the
/// other end. Raising it means raising `MAX_BACKOFF` in `crates/core`,
/// `sdks/node` and `sdks/python` in the same change.
const MAX_RETRY_AFTER_SECONDS: u64 = 60;

impl ApiError {
    /// The only way to build a `RateLimited`, so the header can never be zero.
    ///
    /// `Retry-After` is whole delta-seconds: a fractional wait rendered as `0`
    /// invites an immediate retry, which is the opposite of what a refusal is
    /// asking for. Rounding up and flooring at one makes that unrepresentable
    /// rather than merely discouraged.
    pub fn rate_limited(wait: std::time::Duration) -> Self {
        let seconds = wait.as_micros().div_ceil(1_000_000) as u64;
        ApiError::RateLimited {
            retry_after_seconds: seconds.clamp(1, MAX_RETRY_AFTER_SECONDS) as u32,
        }
    }

    fn status(&self) -> StatusCode {
        match self {
            ApiError::InvalidApiKey
            | ApiError::BadSignature
            | ApiError::StaleTimestamp
            | ApiError::Unauthenticated => StatusCode::UNAUTHORIZED,

            ApiError::ServiceRevoked | ApiError::Forbidden => StatusCode::FORBIDDEN,

            ApiError::NotFound(_) => StatusCode::NOT_FOUND,
            ApiError::BadRequest(_) => StatusCode::BAD_REQUEST,
            ApiError::RateLimited { .. } => StatusCode::TOO_MANY_REQUESTS,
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
            ApiError::RateLimited { .. } => "rate_limited",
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
        let code = self.code();

        let retry_after = match &self {
            ApiError::RateLimited {
                retry_after_seconds,
            } => Some(*retry_after_seconds),
            _ => None,
        };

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

        let mut response = (
            status,
            Json(ErrorBody {
                error: code,
                message,
            }),
        )
            .into_response();

        if let Some(seconds) = retry_after {
            response
                .headers_mut()
                .insert(axum::http::header::RETRY_AFTER, seconds.into());
        }

        response
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// `Retry-After` is whole seconds, and a rendered `0` invites the immediate
    /// retry a refusal is trying to prevent. The constructor is the only way to
    /// build the variant precisely so this cannot be got wrong at a call site.
    #[test]
    fn a_retry_hint_is_never_zero() {
        for wait in [
            Duration::ZERO,
            Duration::from_micros(1),
            Duration::from_millis(999),
        ] {
            let ApiError::RateLimited {
                retry_after_seconds,
            } = ApiError::rate_limited(wait)
            else {
                panic!("expected a rate limit");
            };
            assert_eq!(retry_after_seconds, 1, "{wait:?} must round up to 1");
        }
    }

    #[test]
    fn a_retry_hint_rounds_up_and_is_capped() {
        let secs = |d| match ApiError::rate_limited(d) {
            ApiError::RateLimited {
                retry_after_seconds,
            } => retry_after_seconds,
            _ => unreachable!(),
        };

        assert_eq!(secs(Duration::from_millis(2500)), 3);
        assert_eq!(secs(Duration::from_secs(20)), 20);
        // Past a client's own maximum backoff the hint tells it nothing it
        // would honour.
        assert_eq!(
            secs(Duration::from_secs(3600)),
            MAX_RETRY_AFTER_SECONDS as u32
        );
    }

    /// The wire contract the CLI and the dashboard both depend on. A unit-to-
    /// struct variant change is exactly where a match arm quietly goes missing.
    #[test]
    fn rate_limited_still_maps_to_429_and_its_stable_code() {
        let e = ApiError::rate_limited(Duration::from_secs(1));
        assert_eq!(e.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(e.code(), "rate_limited");
    }
}
