use axum::Json;
use axum::extract::State;
use axum::response::IntoResponse;
use axum_extra::extract::CookieJar;
use axum_extra::extract::cookie::{Cookie, SameSite};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::ServerState;
use crate::audit::{self, AuditAction, AuditEntry};
use crate::error::ApiResult;
use crate::sessions;
use crate::users;

#[derive(Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Serialize)]
pub struct LoginResponse {
    pub email: String,
    pub role: users::Role,
    pub expires_at: DateTime<Utc>,
}

pub async fn login(
    State(state): State<ServerState>,
    jar: CookieJar,
    Json(body): Json<LoginRequest>,
) -> ApiResult<impl IntoResponse> {
    let user = match users::authenticate(&state.db, &body.email, &body.password).await {
        Ok(user) => user,
        Err(e) => {
            record_audit(
                &state,
                AuditEntry {
                    actor_id: None,
                    actor_email: Some(body.email.trim().to_lowercase()),
                    action: AuditAction::LoginFailed,
                    target_id: body.email.trim().to_lowercase(),
                    details: serde_json::json!({}),
                },
            )
            .await;

            return Err(e);
        }
    };

    let session = sessions::create(&state.db, user.id, state.config.session_lifetime_days).await?;

    record_audit(
        &state,
        AuditEntry {
            actor_id: Some(user.id),
            actor_email: Some(user.email.clone()),
            action: AuditAction::Login,
            target_id: user.id.to_string(),
            details: serde_json::json!({ "role": user.role }),
        },
    )
    .await;

    let mut cookie = Cookie::new(sessions::COOKIE_NAME, session.token);
    cookie.set_http_only(true);
    cookie.set_same_site(SameSite::Lax);
    cookie.set_path("/");
    cookie.set_secure(state.config.secure_cookies);

    let response = Json(LoginResponse {
        email: user.email,
        role: user.role,
        expires_at: session.expires_at,
    });

    Ok((jar.add(cookie), response))
}

pub async fn logout(
    State(state): State<ServerState>,
    jar: CookieJar,
) -> ApiResult<impl IntoResponse> {
    if let Some(cookie) = jar.get(sessions::COOKIE_NAME) {
        sessions::destroy(&state.db, cookie.value()).await?;
    }

    let mut removal = Cookie::from(sessions::COOKIE_NAME);
    removal.set_path("/");

    Ok((jar.remove(removal), Json(serde_json::json!({ "ok": true }))))
}

async fn record_audit(state: &ServerState, entry: AuditEntry) {
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "could not open transaction for audit entry");
            return;
        }
    };

    match audit::record(&mut tx, entry).await {
        Ok(outcome) => {
            if let Err(e) = tx.commit().await {
                tracing::error!(error = %e, "could not commit audit entry");
                return;
            }
            state.signer_worker.notify_audit(outcome.sequence_number);
        }
        Err(e) => tracing::error!(error = %e, "could not record audit entry"),
    }
}
