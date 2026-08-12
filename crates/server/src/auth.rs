use crate::ServerState;
use crate::error::ApiError;
use crate::keys;
use crate::sessions;
use crate::users::{Role, User};
use axum::body::Bytes;
use axum::extract::{FromRequest, FromRequestParts, Request};
use axum::http::HeaderMap;
use axum::http::request::Parts;
use axum_extra::extract::CookieJar;
use chrono::Utc;
use hmac::{Hmac, KeyInit, Mac};
use serde::de::DeserializeOwned;
use sha2::Sha256;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

const MAX_DRIFT_SECONDS: i64 = 60;
const MAX_FUTURE_DRIFT_SECONDS: i64 = 5;

pub struct AuthenticatedService<T> {
    pub service_id: Uuid,
    pub project_id: Uuid,
    pub payload: T,
}

impl<T> FromRequest<ServerState> for AuthenticatedService<T>
where
    T: DeserializeOwned,
{
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &ServerState) -> Result<Self, Self::Rejection> {
        let headers = req.headers().clone();
        let service_id = parse_uuid_header(&headers, "x-service-id")?;
        let timestamp = parse_timestamp_header(&headers)?;
        let signature = header_str(&headers, "x-signature")?.to_string();

        check_timestamp(timestamp)?;

        let bytes = Bytes::from_request(req, state)
            .await
            .map_err(|_| ApiError::BadRequest("could not read request body".into()))?;

        let service = lookup_service(state, service_id).await?;
        verify_signature(&service.api_key_hash, timestamp, &bytes, &signature)?;

        let payload: T = serde_json::from_slice(&bytes)
            .map_err(|e| ApiError::BadRequest(format!("invalid json: {e}")))?;

        Ok(AuthenticatedService {
            service_id: service.id,
            project_id: service.project_id,
            payload,
        })
    }
}

struct ServiceRecord {
    id: Uuid,
    project_id: Uuid,
    api_key_hash: String,
}

async fn lookup_service(state: &ServerState, id: Uuid) -> Result<ServiceRecord, ApiError> {
    let row: Option<(Uuid, Uuid, String, bool)> =
        sqlx::query_as("SELECT id, project_id, api_key_hash, revoked FROM services WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.db)
            .await?;

    let (id, project_id, api_key_hash, revoked) = row.ok_or(ApiError::InvalidApiKey)?;

    if revoked {
        return Err(ApiError::ServiceRevoked);
    }

    Ok(ServiceRecord {
        id,
        project_id,
        api_key_hash,
    })
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Result<&'a str, ApiError> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .ok_or(ApiError::Unauthenticated)
}

fn parse_uuid_header(headers: &HeaderMap, name: &str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(header_str(headers, name)?).map_err(|_| ApiError::InvalidApiKey)
}

fn parse_timestamp_header(headers: &HeaderMap) -> Result<i64, ApiError> {
    header_str(headers, "x-timestamp")?
        .parse()
        .map_err(|_| ApiError::StaleTimestamp)
}

fn check_timestamp(timestamp: i64) -> Result<(), ApiError> {
    let drift = Utc::now().timestamp() - timestamp;
    if drift > MAX_DRIFT_SECONDS || drift < -MAX_FUTURE_DRIFT_SECONDS {
        return Err(ApiError::StaleTimestamp);
    }
    Ok(())
}

fn verify_signature(
    api_key_hash: &str,
    timestamp: i64,
    body: &[u8],
    provided: &str,
) -> Result<(), ApiError> {
    let mut mac =
        HmacSha256::new_from_slice(api_key_hash.as_bytes()).map_err(|_| ApiError::BadSignature)?;
    mac.update(timestamp.to_string().as_bytes());
    mac.update(body);

    let expected = hex::encode(mac.finalize().into_bytes());

    if keys::hashes_match(&expected, provided) {
        Ok(())
    } else {
        Err(ApiError::BadSignature)
    }
}

pub struct Authenticated(pub User);

impl FromRequestParts<ServerState> for Authenticated {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &ServerState,
    ) -> Result<Self, Self::Rejection> {
        let jar = CookieJar::from_headers(&parts.headers);

        let cookie = jar
            .get(sessions::COOKIE_NAME)
            .ok_or(ApiError::Unauthenticated)?;

        let user = sessions::resolve(&state.db, cookie.value()).await?;

        Ok(Authenticated(user))
    }
}

pub fn sees_all_projects(role: Role) -> bool {
    matches!(role, Role::Admin | Role::Superadmin)
}
