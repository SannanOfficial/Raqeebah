use crate::audit::{self, AuditAction, AuditEntry};
use crate::error::{ApiError, ApiResult};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashSet;
use uuid::Uuid;

const PAGE_SIZE: i64 = 1000;

/// How many recovered entries are named in the audit entry's own details.
const MAX_DETAIL_ENTRIES: usize = 200;

/// The actions whose `target_id` is a user id.
///
/// This is what keeps the candidate set bounded. Every tombstone's target is
/// an event id, so accepting any uuid-shaped target would grow the search with
/// the register rather than with the number of accounts.
const USER_TARGET_ACTIONS: [&str; 9] = [
    "login",
    "login_failed",
    "create_user",
    "delete_user",
    "update_role",
    "revoke_sessions",
    "grant_membership",
    "revoke_membership",
    "reset_superadmin",
];

pub struct Recovery {
    pub sequence_number: i64,
    pub action: String,
    pub actor_email: Option<String>,
    pub actor_id: Uuid,
    pub content_hash: String,
}

pub struct Unrecovered {
    pub sequence_number: i64,
    pub action: String,
    pub actor_email: Option<String>,
}

/// An entry that does not reproduce its hash but still holds an actor id.
///
/// The foreign key only ever nulled this column, so a mismatch on a populated
/// actor is a different change — something wrote to the row directly. The
/// repair refuses to run at all in that case rather than tidying around
/// evidence of it.
pub struct Suspect {
    pub sequence_number: i64,
    pub action: String,
    pub actor_id: Uuid,
}

pub struct Plan {
    pub scanned: i64,
    pub reproducing: i64,
    pub candidates: usize,
    pub recovered: Vec<Recovery>,
    pub unrecovered: Vec<Unrecovered>,
    pub suspect: Vec<Suspect>,
    pub foreign_key_present: bool,
    pub can_update: bool,
}

impl Plan {
    pub fn nothing_to_do(&self) -> bool {
        self.recovered.is_empty() && self.unrecovered.is_empty() && self.suspect.is_empty()
    }
}

type Row = (
    i64,
    Option<Uuid>,
    Option<String>,
    String,
    String,
    Value,
    String,
);

pub async fn plan(pg: &PgPool) -> ApiResult<Plan> {
    let candidates = candidate_actors(pg).await?;

    let mut plan = Plan {
        scanned: 0,
        reproducing: 0,
        candidates: candidates.len(),
        recovered: Vec::new(),
        unrecovered: Vec::new(),
        suspect: Vec::new(),
        foreign_key_present: foreign_key_present(pg).await?,
        can_update: can_update(pg).await?,
    };

    let mut after = 0i64;

    loop {
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT sequence_number, user_id, actor_email, action, target_id, \
                    details, content_hash \
               FROM audit_log \
              WHERE sequence_number > $1 \
              ORDER BY sequence_number ASC \
              LIMIT $2",
        )
        .bind(after)
        .bind(PAGE_SIZE)
        .fetch_all(pg)
        .await?;

        if rows.is_empty() {
            break;
        }

        for (sequence_number, user_id, actor_email, action, target_id, details, content_hash) in
            rows
        {
            after = sequence_number;
            plan.scanned += 1;

            let stored = audit::hash_content(
                user_id,
                actor_email.as_deref(),
                &action,
                &target_id,
                &details,
            );

            if stored == content_hash {
                plan.reproducing += 1;
                continue;
            }

            if let Some(actor_id) = user_id {
                plan.suspect.push(Suspect {
                    sequence_number,
                    action,
                    actor_id,
                });
                continue;
            }

            let matched: Vec<Uuid> = candidates
                .iter()
                .copied()
                .filter(|candidate| {
                    audit::hash_content(
                        Some(*candidate),
                        actor_email.as_deref(),
                        &action,
                        &target_id,
                        &details,
                    ) == content_hash
                })
                .collect();

            match matched.as_slice() {
                [actor_id] => plan.recovered.push(Recovery {
                    sequence_number,
                    action,
                    actor_email,
                    actor_id: *actor_id,
                    content_hash,
                }),
                // Two candidates producing one digest would take a SHA-256
                // collision, since the four trailing fields are fixed and the
                // actor field is a fixed width. Treated as a broken premise
                // rather than a case to resolve.
                [_, _, ..] => plan.suspect.push(Suspect {
                    sequence_number,
                    action,
                    actor_id: matched[0],
                }),
                [] => plan.unrecovered.push(Unrecovered {
                    sequence_number,
                    action,
                    actor_email,
                }),
            }
        }
    }

    Ok(plan)
}

/// Every id the log itself offers as a possible actor.
///
/// Aggregated in Postgres so what comes back is bounded by how many accounts
/// have ever existed, not by how long the log is.
async fn candidate_actors(pg: &PgPool) -> ApiResult<HashSet<Uuid>> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT DISTINCT user_id::text FROM audit_log WHERE user_id IS NOT NULL \
         UNION \
         SELECT DISTINCT target_id FROM audit_log \
          WHERE action = ANY($1::text[]) AND length(target_id) = 36",
    )
    .bind(USER_TARGET_ACTIONS.map(|a| a.to_string()).to_vec())
    .fetch_all(pg)
    .await?;

    // Parsed here rather than cast in SQL: `login_failed` stores an email in
    // `target_id`, and a cast that Postgres chose to evaluate before the
    // filter would fail on it.
    Ok(rows
        .into_iter()
        .filter_map(|(value,)| Uuid::parse_str(&value).ok())
        .collect())
}

async fn foreign_key_present(pg: &PgPool) -> ApiResult<bool> {
    let (present,): (bool,) = sqlx::query_as(
        "SELECT EXISTS ( \
             SELECT 1 FROM pg_constraint c \
               JOIN pg_attribute a \
                 ON a.attrelid = c.conrelid AND a.attnum = ANY (c.conkey) \
              WHERE c.conrelid = 'audit_log'::regclass \
                AND c.contype = 'f' \
                AND a.attname = 'user_id')",
    )
    .fetch_one(pg)
    .await?;

    Ok(present)
}

async fn can_update(pg: &PgPool) -> ApiResult<bool> {
    let (allowed,): (bool,) =
        sqlx::query_as("SELECT has_table_privilege(current_user, 'audit_log', 'UPDATE')")
            .fetch_one(pg)
            .await?;

    Ok(allowed)
}

/// Writes the recovered ids and records having done so.
///
/// Returns the sequence number of the audit entry describing the repair.
pub async fn apply(pg: &PgPool, plan: &Plan) -> ApiResult<i64> {
    let mut tx = pg.begin().await?;

    sqlx::query("LOCK TABLE audit_log IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await?;

    for recovery in &plan.recovered {
        // The three predicates are the safety argument. `user_id IS NULL`
        // means this can only fill a hole, never overwrite a surviving actor;
        // `content_hash` means the row is still the one the id was proven
        // against. Nothing else is in SET — the digest that proves the
        // recovery is never rewritten, which is what stops a wrong id being
        // laundered into looking right.
        let result = sqlx::query(
            "UPDATE audit_log SET user_id = $1 \
              WHERE sequence_number = $2 \
                AND user_id IS NULL \
                AND content_hash = $3",
        )
        .bind(recovery.actor_id)
        .bind(recovery.sequence_number)
        .bind(&recovery.content_hash)
        .execute(&mut *tx)
        .await?;

        if result.rows_affected() != 1 {
            return Err(ApiError::BadRequest(format!(
                "entry {} changed under this run; nothing was written",
                recovery.sequence_number
            )));
        }
    }

    let outcome = audit::record(
        &mut tx,
        AuditEntry {
            actor_id: None,
            actor_email: Some("cli".to_string()),
            action: AuditAction::RepairAuditActors,
            target_id: "audit_log".to_string(),
            details: details(plan),
        },
    )
    .await?;

    tx.commit().await?;

    Ok(outcome.sequence_number)
}

fn details(plan: &Plan) -> Value {
    let listed: Vec<Value> = plan
        .recovered
        .iter()
        .take(MAX_DETAIL_ENTRIES)
        .map(|r| {
            json!({
                "sequence_number": r.sequence_number,
                "actor_id": r.actor_id.to_string(),
                "actor_email": r.actor_email,
            })
        })
        .collect();

    json!({
        "entries_scanned": plan.scanned,
        "repaired": listed,
        "repaired_total": plan.recovered.len(),
        "repaired_truncated": plan.recovered.len() > MAX_DETAIL_ENTRIES,
        "unrecovered": plan
            .unrecovered
            .iter()
            .map(|u| u.sequence_number)
            .collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(actor: Option<Uuid>) -> (Option<String>, String, String, Value, String) {
        let email = Some("someone@example.com".to_string());
        let action = "login".to_string();
        let target = Uuid::nil().to_string();
        let details = json!({"role": "viewer"});
        let hash = audit::hash_content(actor, email.as_deref(), &action, &target, &details);
        (email, action, target, details, hash)
    }

    #[test]
    fn only_the_original_actor_reproduces_the_hash() {
        let actor = Uuid::new_v4();
        let (email, action, target, details, hash) = entry(Some(actor));

        assert_eq!(
            audit::hash_content(Some(actor), email.as_deref(), &action, &target, &details),
            hash
        );

        for _ in 0..64 {
            assert_ne!(
                audit::hash_content(
                    Some(Uuid::new_v4()),
                    email.as_deref(),
                    &action,
                    &target,
                    &details
                ),
                hash
            );
        }
    }

    #[test]
    fn an_entry_born_without_an_actor_still_reproduces() {
        let (email, action, target, details, hash) = entry(None);

        assert_eq!(
            audit::hash_content(None, email.as_deref(), &action, &target, &details),
            hash
        );
    }
}
