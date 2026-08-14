use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Argon2, password_hash::rand_core::OsRng};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Viewer,
    Admin,
    Superadmin,
}

impl Role {
    pub fn as_str(&self) -> &'static str {
        match self {
            Role::Viewer => "viewer",
            Role::Admin => "admin",
            Role::Superadmin => "superadmin",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "viewer" => Some(Role::Viewer),
            "admin" => Some(Role::Admin),
            "superadmin" => Some(Role::Superadmin),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    ViewEvents,
    CreateProject,
    DeleteProject,
    ManageApiKeys,
    RevokeService,
    DeleteService,
    ManageUsers,
    ManageAdmins,
    TombstoneEvent,
    VerifyChain,
}

pub fn can(role: Role, action: Action) -> bool {
    use Action::*;
    use Role::*;

    match action {
        ViewEvents | VerifyChain => true,
        CreateProject | DeleteProject | ManageApiKeys | RevokeService | DeleteService
        | ManageUsers => matches!(role, Admin | Superadmin),
        ManageAdmins | TombstoneEvent => matches!(role, Superadmin),
    }
}

pub fn require(role: Role, action: Action) -> ApiResult<()> {
    if can(role, action) {
        Ok(())
    } else {
        Err(ApiError::Forbidden)
    }
}

#[derive(Debug, Clone)]
pub struct User {
    pub id: Uuid,
    pub email: String,
    pub role: Role,
}

pub fn hash_password(password: &str) -> Result<String, argon2::password_hash::Error> {
    let salt = SaltString::generate(&mut OsRng);
    Ok(Argon2::default()
        .hash_password(password.as_bytes(), &salt)?
        .to_string())
}

pub fn verify_password(password: &str, stored_hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(stored_hash) else {
        return false;
    };

    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

pub const MIN_PASSWORD_LENGTH: usize = 12;

pub fn validate_password(password: &str) -> ApiResult<()> {
    if password.chars().count() < MIN_PASSWORD_LENGTH {
        return Err(ApiError::BadRequest(format!(
            "password must be at least {MIN_PASSWORD_LENGTH} characters"
        )));
    }
    Ok(())
}

fn normalise_email(email: &str) -> ApiResult<String> {
    let email = email.trim().to_lowercase();
    if email.is_empty() || !email.contains('@') {
        return Err(ApiError::BadRequest("a valid email is required".into()));
    }
    Ok(email)
}

pub async fn create_user(
    pool: &PgPool,
    email: &str,
    password: &str,
    role: Role,
) -> ApiResult<Uuid> {
    validate_password(password)?;
    let email = normalise_email(email)?;

    let hash = hash_password(password)
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("password hashing failed: {e}")))?;

    let existing: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM users WHERE email = $1")
        .bind(&email)
        .fetch_optional(pool)
        .await?;

    if existing.is_some() {
        return Err(ApiError::BadRequest(format!(
            "a user with email '{email}' already exists"
        )));
    }

    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO users (email, password_hash, role) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(&email)
    .bind(&hash)
    .bind(role.as_str())
    .fetch_one(pool)
    .await?;

    Ok(id)
}

/// Checks an email and password.
///
/// The Argon2 work runs on the blocking pool, not on an async worker. It costs
/// ~19 MB and tens of milliseconds by design, and doing that inline blocks the
/// executor thread it lands on — with a handful of workers, enough concurrent
/// logins stop the runtime answering *anything*, ingest included. That is a
/// denial of service against the whole product from an unauthenticated
/// endpoint, and no request-rate limit fixes it, because the damage is done by
/// the requests that are admitted. `spawn_blocking` moves it somewhere that
/// blocking is expected; `LoginGuard` bounds how many run at once.
pub async fn authenticate(pool: &PgPool, email: &str, password: &str) -> ApiResult<User> {
    let email = email.trim().to_lowercase();

    let row: Option<(Uuid, String, String, String)> =
        sqlx::query_as("SELECT id, email, password_hash, role FROM users WHERE email = $1")
            .bind(&email)
            .fetch_optional(pool)
            .await?;

    let password = password.to_string();

    let Some((id, email, password_hash, role)) = row else {
        // Hash anyway so a missing account does not return measurably faster
        // than a wrong password, which would allow enumerating valid emails.
        // Off the async workers for the same reason as the real path — and this
        // is the branch an attacker reaches without needing a valid account.
        let _ = tokio::task::spawn_blocking(move || hash_password(&password)).await;
        return Err(ApiError::Unauthenticated);
    };

    let verified = tokio::task::spawn_blocking(move || verify_password(&password, &password_hash))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("password verification failed: {e}")))?;

    if !verified {
        return Err(ApiError::Unauthenticated);
    }

    let role = Role::parse(&role)
        .ok_or_else(|| ApiError::Internal(anyhow::anyhow!("unknown role in database: {role}")))?;

    Ok(User { id, email, role })
}

/// Returns the current superadmin, if one exists.
///
/// Raqeebah allows exactly one. Uniqueness is enforced by the create and reset
/// paths rather than a database constraint, since a partial unique index on
/// role would block the reset flow's brief window where both exist.
pub async fn find_superadmin(pool: &PgPool) -> ApiResult<Option<(Uuid, String)>> {
    let row: Option<(Uuid, String)> =
        sqlx::query_as("SELECT id, email FROM users WHERE role = 'superadmin' LIMIT 1")
            .fetch_optional(pool)
            .await?;

    Ok(row)
}

/// Creates or replaces the superadmin, and records the change in the audit log.
///
/// This is the recovery path for a lost password, a departed operator, or a
/// superadmin who has gone rogue. It is deliberately only reachable from the
/// host — anyone with shell access can already edit the database directly, so
/// this adds no new exposure while making the action auditable rather than
/// invisible.
///
/// An existing superadmin is demoted to admin rather than deleted, so their
/// history and any audit entries referencing them stay intact.
pub async fn reset_superadmin(
    pool: &PgPool,
    email: &str,
    password: &str,
) -> ApiResult<(Uuid, Option<String>)> {
    validate_password(password)?;
    let email = normalise_email(email)?;

    let hash = hash_password(password)
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("password hashing failed: {e}")))?;

    let mut tx = pool.begin().await?;

    let previous: Option<(Uuid, String)> =
        sqlx::query_as("SELECT id, email FROM users WHERE role = 'superadmin' LIMIT 1")
            .fetch_optional(&mut *tx)
            .await?;

    if let Some((previous_id, _)) = &previous {
        sqlx::query("UPDATE users SET role = 'admin', updated_at = now() WHERE id = $1")
            .bind(previous_id)
            .execute(&mut *tx)
            .await?;
    }

    // Upsert: the target may already exist as a viewer or admin being
    // promoted, or may be entirely new.
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO users (email, password_hash, role) VALUES ($1, $2, 'superadmin') \
         ON CONFLICT (email) DO UPDATE SET \
            password_hash = EXCLUDED.password_hash, \
            role = 'superadmin', \
            updated_at = now() \
         RETURNING id",
    )
    .bind(&email)
    .bind(&hash)
    .fetch_one(&mut *tx)
    .await?;

    let previous_email = previous.map(|(_, e)| e);

    let outcome = crate::audit::record(
        &mut tx,
        crate::audit::AuditEntry {
            // The actor is whoever holds shell access, so they have no account.
            actor_id: None,
            actor_email: Some("cli".to_string()),
            action: crate::audit::AuditAction::ResetSuperadmin,
            target_id: id.to_string(),
            details: serde_json::json!({
                "new_superadmin": email,
                "demoted": previous_email,
            }),
        },
    )
    .await?;

    tx.commit().await?;

    tracing::info!(
        sequence_number = outcome.sequence_number,
        "superadmin reset recorded in audit log"
    );

    Ok((id, previous_email))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_round_trip() {
        let hash = hash_password("correct horse battery").unwrap();
        assert!(verify_password("correct horse battery", &hash));
        assert!(!verify_password("wrong password here", &hash));
    }

    #[test]
    fn same_password_hashes_differently() {
        let a = hash_password("same password xyz").unwrap();
        let b = hash_password("same password xyz").unwrap();
        assert_ne!(a, b, "salting should make identical passwords differ");
        assert!(verify_password("same password xyz", &a));
        assert!(verify_password("same password xyz", &b));
    }

    #[test]
    fn malformed_hash_does_not_verify() {
        assert!(!verify_password("anything", "not-a-valid-hash"));
    }

    #[test]
    fn only_superadmin_can_tombstone_or_manage_admins() {
        assert!(!can(Role::Viewer, Action::TombstoneEvent));
        assert!(!can(Role::Admin, Action::TombstoneEvent));
        assert!(can(Role::Superadmin, Action::TombstoneEvent));

        assert!(!can(Role::Admin, Action::ManageAdmins));
        assert!(can(Role::Superadmin, Action::ManageAdmins));

        assert!(can(Role::Admin, Action::DeleteService));
        assert!(can(Role::Admin, Action::DeleteProject));
    }

    #[test]
    fn viewers_cannot_manage_anything() {
        assert!(!can(Role::Viewer, Action::CreateProject));
        assert!(!can(Role::Viewer, Action::DeleteProject));
        assert!(!can(Role::Viewer, Action::ManageApiKeys));
        assert!(!can(Role::Viewer, Action::DeleteService));
        assert!(!can(Role::Viewer, Action::ManageUsers));
        assert!(can(Role::Viewer, Action::ViewEvents));
    }

    #[test]
    fn password_length_enforced() {
        assert!(validate_password("short").is_err());
        assert!(validate_password("long enough password").is_ok());
    }

    #[test]
    fn email_normalisation() {
        assert_eq!(
            normalise_email("  Admin@Example.COM ").unwrap(),
            "admin@example.com"
        );
        assert!(normalise_email("not-an-email").is_err());
        assert!(normalise_email("").is_err());
    }
}
