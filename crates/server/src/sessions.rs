use chrono::{DateTime, TimeDelta, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};
use crate::keys;
use crate::users::{Role, User};

pub const COOKIE_NAME: &str = "raqeebah_session";

fn generate_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("OS entropy source unavailable");
    hex::encode(bytes)
}

pub struct NewSession {
    pub token: String,
    pub expires_at: DateTime<Utc>,
}

pub async fn create(pool: &PgPool, user_id: Uuid, lifetime_days: i64) -> ApiResult<NewSession> {
    let token = generate_token();
    let token_hash = keys::hash_api_key(&token);
    let expires_at = Utc::now() + TimeDelta::days(lifetime_days);

    sqlx::query("INSERT INTO sessions (user_id, token_hash, expires_at) VALUES ($1, $2, $3)")
        .bind(user_id)
        .bind(&token_hash)
        .bind(expires_at)
        .execute(pool)
        .await?;

    Ok(NewSession { token, expires_at })
}

pub async fn resolve(pool: &PgPool, token: &str) -> ApiResult<User> {
    let token_hash = keys::hash_api_key(token);

    let row: Option<(Uuid, String, String)> = sqlx::query_as(
        "SELECT u.id, u.email, u.role \
           FROM sessions s \
           JOIN users u ON u.id = s.user_id \
          WHERE s.token_hash = $1 AND s.expires_at > now()",
    )
    .bind(&token_hash)
    .fetch_optional(pool)
    .await?;

    let Some((id, email, role)) = row else {
        return Err(ApiError::Unauthenticated);
    };

    let role = Role::parse(&role)
        .ok_or_else(|| ApiError::Internal(anyhow::anyhow!("unknown role in database: {role}")))?;

    Ok(User { id, email, role })
}

pub async fn destroy(pool: &PgPool, token: &str) -> ApiResult<()> {
    let token_hash = keys::hash_api_key(token);

    sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
        .bind(&token_hash)
        .execute(pool)
        .await?;

    Ok(())
}

pub async fn destroy_all_for_user(pool: &PgPool, user_id: Uuid) -> ApiResult<u64> {
    let result = sqlx::query("DELETE FROM sessions WHERE user_id = $1")
        .bind(user_id)
        .execute(pool)
        .await?;

    Ok(result.rows_affected())
}

pub async fn purge_expired(pool: &PgPool) -> ApiResult<u64> {
    let result = sqlx::query("DELETE FROM sessions WHERE expires_at <= now()")
        .execute(pool)
        .await?;

    Ok(result.rows_affected())
}
