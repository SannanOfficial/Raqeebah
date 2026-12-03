//! Gives checkpoints signed before ML-DSA a post-quantum signature, once.
//!
//! A checkpoint written by an earlier version of this server carries only an
//! Ed25519 signature. That is sound today and will not stay so, which leaves a
//! window to use: while Ed25519 still cannot be forged, a signature that
//! verifies is proof the head beside it is genuine, and that proof can be
//! carried forward by signing the same head again with ML-DSA.
//!
//! **Once, and never again — the restriction is the whole point.** If this ran
//! on every start, it would hand a post-quantum signature to any row that had a
//! valid Ed25519 one, including rows forged by exactly the adversary ML-DSA is
//! here to stop: rewrite the chain, forge the Ed25519 signatures, leave the
//! post-quantum column empty, and wait for a restart to launder the lot. So the
//! fact that it has happened is recorded in the integrity store, outside
//! Postgres, where someone who can rewrite the database cannot unsay it. After
//! that, a checkpoint with no post-quantum signature is a finding.

use crate::integrity::IntegrityStore;
use crate::signing::Signer_;
use sqlx::PgPool;
use uuid::Uuid;

const MARKER: &str = "pq_countersigned";
const PAGE_SIZE: i64 = 500;

/// `undefined_column` and `undefined_table`: the migration has not been applied.
const SCHEMA_BEHIND: [&str; 2] = ["42703", "42P01"];
/// `insufficient_privilege`.
const PERMISSION_DENIED: &str = "42501";

#[derive(Debug, thiserror::Error)]
pub enum CountersignError {
    #[error(
        "this database has no post-quantum signature columns, so no checkpoint could \
         be signed. Apply 20261203120000_post_quantum_signatures.sql from the \
         migrations directory, then start the server again."
    )]
    SchemaBehind,
    #[error("could not countersign existing checkpoints: {0}")]
    Database(#[from] sqlx::Error),
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Recorded as done on an earlier start. Nothing was read or written.
    AlreadyDone,
    Done {
        countersigned: u64,
        /// Rows under this server's key whose Ed25519 signature did not verify.
        /// Left as they are; verification already reports them.
        rejected: u64,
    },
    /// The server's role may not update the signature tables. Nothing is
    /// recorded, so the next start tries again.
    Denied,
}

struct Table {
    name: &'static str,
    probe: &'static str,
    select: &'static str,
    update: &'static str,
}

// Written out rather than formatted from the table name, so every statement
// sent is a string literal.
const TABLES: [Table; 2] = [
    Table {
        name: "chain_signatures",
        probe: "SELECT pq_signature, pq_public_key_id FROM chain_signatures LIMIT 0",
        select: "SELECT id, chain_head, signature FROM chain_signatures \
                  WHERE pq_signature IS NULL AND public_key_id = $1 AND id > $2 \
                  ORDER BY id LIMIT $3",
        update: "UPDATE chain_signatures AS s \
                    SET pq_signature = u.pq_signature, pq_public_key_id = $3 \
                   FROM UNNEST($1::uuid[], $2::bytea[]) AS u(id, pq_signature) \
                  WHERE s.id = u.id AND s.pq_signature IS NULL",
    },
    Table {
        name: "audit_signatures",
        probe: "SELECT pq_signature, pq_public_key_id FROM audit_signatures LIMIT 0",
        select: "SELECT id, chain_head, signature FROM audit_signatures \
                  WHERE pq_signature IS NULL AND public_key_id = $1 AND id > $2 \
                  ORDER BY id LIMIT $3",
        update: "UPDATE audit_signatures AS s \
                    SET pq_signature = u.pq_signature, pq_public_key_id = $3 \
                   FROM UNNEST($1::uuid[], $2::bytea[]) AS u(id, pq_signature) \
                  WHERE s.id = u.id AND s.pq_signature IS NULL",
    },
];

/// Refuses to start against a schema that cannot hold a post-quantum signature.
///
/// The server does not run its own migrations, so a binary can be upgraded
/// without the schema. Here that would not be a missing feature: every insert
/// the signing worker makes names these columns, so every one would fail, and
/// the chain would go on growing with nothing signing it. That is a register
/// quietly losing the property it exists for, and it follows the convention
/// `check_embedding_dimensions` set — refuse, and say what to apply.
///
/// Checked on every start, not only the first: a database restored from an
/// older backup is behind again, whatever the integrity store remembers.
async fn ensure_schema(pg: &PgPool) -> Result<(), CountersignError> {
    for table in &TABLES {
        if let Err(e) = sqlx::query(table.probe).execute(pg).await {
            return Err(if has_code(&e, &SCHEMA_BEHIND) {
                CountersignError::SchemaBehind
            } else {
                CountersignError::Database(e)
            });
        }
    }

    Ok(())
}

fn has_code(error: &sqlx::Error, codes: &[&str]) -> bool {
    error
        .as_database_error()
        .and_then(|e| e.code())
        .is_some_and(|code| codes.contains(&code.as_ref()))
}

/// Must run before the signing worker starts and before the listener binds, so
/// nothing else is writing signatures while it reads them.
pub async fn run_once(
    pg: &PgPool,
    integrity: &IntegrityStore,
    signer: &Signer_,
) -> Result<Outcome, CountersignError> {
    ensure_schema(pg).await?;

    if integrity.marker(MARKER).await?.is_some() {
        return Ok(Outcome::AlreadyDone);
    }

    let mut countersigned = 0;
    let mut rejected = 0;

    for table in &TABLES {
        match countersign_table(pg, signer, table).await {
            Ok((signed, refused)) => {
                countersigned += signed;
                rejected += refused;
            }
            Err(e) if has_code(&e, &[PERMISSION_DENIED]) => {
                tracing::error!(
                    table = table.name,
                    "this role may not UPDATE the signature tables, so checkpoints signed \
                     before the upgrade keep only their Ed25519 signature and verification \
                     will report each one. Grant UPDATE on chain_signatures and \
                     audit_signatures for one start; it can be revoked again afterwards."
                );
                return Ok(Outcome::Denied);
            }
            Err(e) => return Err(e.into()),
        }
    }

    integrity.set_marker(MARKER, signer.pq_key_id()).await?;

    if countersigned > 0 || rejected > 0 {
        tracing::info!(
            countersigned,
            rejected,
            "existing checkpoints countersigned with ML-DSA"
        );
    }

    if rejected > 0 {
        tracing::error!(
            rejected,
            "INTEGRITY ALERT: checkpoints with an invalid Ed25519 signature were not \
             countersigned; run a full chain verification"
        );
    }

    Ok(Outcome::Done {
        countersigned,
        rejected,
    })
}

async fn countersign_table(
    pg: &PgPool,
    signer: &Signer_,
    table: &Table,
) -> Result<(u64, u64), sqlx::Error> {
    let key_id = signer.key_id();
    let mut cursor = Uuid::nil();
    let mut countersigned = 0;
    let mut rejected = 0;

    loop {
        let rows: Vec<(Uuid, String, String)> = sqlx::query_as(table.select)
            .bind(&key_id)
            .bind(cursor)
            .bind(PAGE_SIZE)
            .fetch_all(pg)
            .await?;

        let Some((last, _, _)) = rows.last() else {
            break;
        };
        cursor = *last;

        let mut ids = Vec::with_capacity(rows.len());
        let mut signatures = Vec::with_capacity(rows.len());

        for (id, chain_head, signature) in &rows {
            // The Ed25519 signature is the only reason to believe this head.
            // One that does not verify gets nothing: countersigning it would
            // turn a row verification rejects into one it accepts.
            if !signer.verify(chain_head, signature) {
                rejected += 1;
                continue;
            }

            ids.push(*id);
            signatures.push(signer.sign_pq(chain_head));
        }

        if ids.is_empty() {
            continue;
        }

        let updated = sqlx::query(table.update)
            .bind(&ids)
            .bind(&signatures)
            .bind(signer.pq_key_id())
            .execute(pg)
            .await?;

        countersigned += updated.rows_affected();
    }

    Ok((countersigned, rejected))
}
