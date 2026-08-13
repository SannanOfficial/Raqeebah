use chrono::Utc;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::error::ApiResult;

const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

pub(crate) fn genesis_hash() -> &'static str {
    GENESIS_HASH
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditAction {
    TombstoneEvent,
    RevokeService,
    RegisterService,
    DeleteService,
    CreateUser,
    DeleteUser,
    UpdateRole,
    CreateProject,
    DeleteProject,
    GrantMembership,
    RevokeMembership,
    RevokeSessions,
    ResetSuperadmin,
    RepairAuditActors,
    Login,
    LoginFailed,
}

impl AuditAction {
    pub fn as_str(&self) -> &'static str {
        match self {
            AuditAction::TombstoneEvent => "tombstone_event",
            AuditAction::RevokeService => "revoke_service",
            AuditAction::RegisterService => "register_service",
            AuditAction::DeleteService => "delete_service",
            AuditAction::CreateUser => "create_user",
            AuditAction::DeleteUser => "delete_user",
            AuditAction::UpdateRole => "update_role",
            AuditAction::CreateProject => "create_project",
            AuditAction::DeleteProject => "delete_project",
            AuditAction::GrantMembership => "grant_membership",
            AuditAction::RevokeMembership => "revoke_membership",
            AuditAction::RevokeSessions => "revoke_sessions",
            AuditAction::ResetSuperadmin => "reset_superadmin",
            AuditAction::RepairAuditActors => "repair_audit_actors",
            AuditAction::Login => "login",
            AuditAction::LoginFailed => "login_failed",
        }
    }
}

pub struct AuditEntry {
    pub actor_id: Option<Uuid>,
    pub actor_email: Option<String>,
    pub action: AuditAction,
    pub target_id: String,
    pub details: Value,
}

pub struct AuditOutcome {
    pub sequence_number: i64,
    pub chain_hash: String,
}

pub(crate) fn hash_content(
    actor_id: Option<Uuid>,
    actor_email: Option<&str>,
    action: &str,
    target_id: &str,
    details: &Value,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(
        actor_id
            .map(|id| id.to_string())
            .unwrap_or_default()
            .as_bytes(),
    );
    hasher.update(actor_email.unwrap_or("").as_bytes());
    hasher.update(action.as_bytes());
    hasher.update(target_id.as_bytes());
    hasher.update(details.to_string().as_bytes());
    hex::encode(hasher.finalize())
}

pub(crate) fn compute_chain_hash(
    previous_chain_hash: &str,
    sequence_number: i64,
    content_hash: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(previous_chain_hash.as_bytes());
    hasher.update(sequence_number.to_string().as_bytes());
    hasher.update(content_hash.as_bytes());
    hex::encode(hasher.finalize())
}

async fn current_head(tx: &mut Transaction<'_, Postgres>) -> ApiResult<(i64, String)> {
    sqlx::query("LOCK TABLE audit_log IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut **tx)
        .await?;

    let row: Option<(i64, String)> = sqlx::query_as(
        "SELECT sequence_number, chain_hash FROM audit_log \
          ORDER BY sequence_number DESC LIMIT 1",
    )
    .fetch_optional(&mut **tx)
    .await?;

    Ok(row.unwrap_or((0, GENESIS_HASH.to_string())))
}

pub async fn next_position(
    tx: &mut Transaction<'_, Postgres>,
    entry: &AuditEntry,
) -> ApiResult<(i64, String, String)> {
    let (previous_sequence, previous_hash) = current_head(tx).await?;
    let sequence_number = previous_sequence + 1;

    let content_hash = hash_content(
        entry.actor_id,
        entry.actor_email.as_deref(),
        entry.action.as_str(),
        &entry.target_id,
        &entry.details,
    );

    let chain_hash = compute_chain_hash(&previous_hash, sequence_number, &content_hash);

    Ok((sequence_number, content_hash, chain_hash))
}

pub async fn record(
    tx: &mut Transaction<'_, Postgres>,
    entry: AuditEntry,
) -> ApiResult<AuditOutcome> {
    let (sequence_number, content_hash, chain_hash) = next_position(tx, &entry).await?;

    sqlx::query(
        "INSERT INTO audit_log ( \
            sequence_number, user_id, actor_email, action, target_id, \
            details, content_hash, chain_hash, timestamp \
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(sequence_number)
    .bind(entry.actor_id)
    .bind(&entry.actor_email)
    .bind(entry.action.as_str())
    .bind(&entry.target_id)
    .bind(&entry.details)
    .bind(&content_hash)
    .bind(&chain_hash)
    .bind(Utc::now())
    .execute(&mut **tx)
    .await?;

    Ok(AuditOutcome {
        sequence_number,
        chain_hash,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_hash_changes_with_any_input() {
        let base = compute_chain_hash("prev", 1, "content");
        assert_ne!(base, compute_chain_hash("other", 1, "content"));
        assert_ne!(base, compute_chain_hash("prev", 2, "content"));
        assert_ne!(base, compute_chain_hash("prev", 1, "other"));
    }

    #[test]
    fn content_hash_covers_every_field() {
        let id = Some(Uuid::nil());
        let details = serde_json::json!({"reason": "gdpr"});
        let base = hash_content(id, Some("a@b.c"), "tombstone_event", "t1", &details);

        assert_ne!(
            base,
            hash_content(None, Some("a@b.c"), "tombstone_event", "t1", &details)
        );
        assert_ne!(
            base,
            hash_content(id, Some("x@y.z"), "tombstone_event", "t1", &details)
        );
        assert_ne!(
            base,
            hash_content(id, Some("a@b.c"), "revoke_service", "t1", &details)
        );
        assert_ne!(
            base,
            hash_content(id, Some("a@b.c"), "tombstone_event", "t2", &details)
        );
        assert_ne!(
            base,
            hash_content(
                id,
                Some("a@b.c"),
                "tombstone_event",
                "t1",
                &serde_json::json!({"reason": "other"})
            )
        );
    }

    #[test]
    fn action_strings_are_unique() {
        let all = [
            AuditAction::TombstoneEvent,
            AuditAction::RevokeService,
            AuditAction::RegisterService,
            AuditAction::DeleteService,
            AuditAction::CreateUser,
            AuditAction::DeleteUser,
            AuditAction::UpdateRole,
            AuditAction::CreateProject,
            AuditAction::DeleteProject,
            AuditAction::GrantMembership,
            AuditAction::RevokeMembership,
            AuditAction::RevokeSessions,
            AuditAction::ResetSuperadmin,
            AuditAction::RepairAuditActors,
            AuditAction::Login,
            AuditAction::LoginFailed,
        ];

        let mut seen = std::collections::HashSet::new();
        for action in all {
            assert!(
                seen.insert(action.as_str()),
                "duplicate: {}",
                action.as_str()
            );
        }
    }
}
