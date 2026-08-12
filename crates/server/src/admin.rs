use axum::http::HeaderMap;

use crate::ServerState;
use crate::error::{ApiError, ApiResult};
use crate::keys;

pub fn require_admin(state: &ServerState, headers: &HeaderMap) -> ApiResult<()> {
    let Some(expected) = state.config.admin_token.as_deref() else {
        return Ok(());
    };

    let provided = headers
        .get("x-admin-token")
        .and_then(|v| v.to_str().ok())
        .ok_or(ApiError::Unauthenticated)?;

    if keys::hashes_match(&keys::hash_api_key(provided), &keys::hash_api_key(expected)) {
        Ok(())
    } else {
        Err(ApiError::Forbidden)
    }
}
