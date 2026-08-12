use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::audit;
use crate::chain;
use crate::error::ApiResult;
use crate::integrity::IntegrityStore;
use crate::signing::Signer_;

const PAGE_SIZE: i64 = 1000;

#[derive(Debug, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Finding {
    /// The stored content does not match its content hash. The record was
    /// altered directly in the database.
    ContentHashMismatch {
        sequence_number: i64,
        expected: String,
        stored: String,
    },
    /// A row's stored chain hash does not match what its contents produce.
    /// The record was altered, or one before it was.
    ChainHashMismatch {
        sequence_number: i64,
        expected: String,
        stored: String,
    },
    /// Sequence numbers skip a value. A record was removed from the middle.
    SequenceGap { after: i64, next: i64 },
    /// A stored signature does not verify against the public key.
    InvalidSignature { sequence_number: i64 },
    /// A signature attests to a chain head that no longer matches the records.
    SignatureHeadMismatch {
        sequence_number: i64,
        signed_head: String,
        actual_head: String,
    },
    /// The local checkpoint records more events than the database holds.
    /// Events were removed from the end of the chain.
    Truncated { checkpoint: i64, actual: i64 },
    /// The chain was signed with a key this server does not hold.
    UnknownSigningKey {
        sequence_number: i64,
        public_key_id: String,
    },
}

#[derive(Debug, Serialize)]
pub struct VerificationReport {
    pub service_id: Uuid,
    pub events_checked: i64,
    pub signatures_checked: i64,
    pub findings: Vec<Finding>,
    pub verified: bool,
}

/// Recomputes a service's entire chain and checks it against every stored
/// signature and the local checkpoint.
///
/// Three independent checks run here, catching different tampering:
///   - content hashes, which catch a message edited directly in the database
///   - chain hashes, which catch reordering, insertion, or an edited hash
///   - signatures and the local checkpoint, which catch a wholesale rewrite
///     or a truncation that would otherwise leave a self-consistent chain
///
/// Note what this proves and what it does not. It proves no event was altered
/// or removed since it was written, assuming the signing key was not
/// compromised. It proves nothing about whether the events were true when
/// submitted, it should go without saying, but a
/// legitimate key can sign false statements.
pub async fn verify_service(
    pg: &PgPool,
    integrity: &IntegrityStore,
    signer: &Signer_,
    service_id: Uuid,
) -> ApiResult<VerificationReport> {
    let mut findings = Vec::new();
    let mut previous_hash = chain::genesis_hash().to_string();
    let mut previous_sequence = 0i64;
    let mut events_checked = 0i64;
    let mut hashes_by_sequence: Vec<(i64, String)> = Vec::new();

    loop {
        let rows: Vec<(
            i64,
            String,
            String,
            String,
            String,
            Option<Vec<u8>>,
            Option<String>,
        )> = sqlx::query_as(
            "SELECT sequence_number, run_id, status, content_hash, chain_hash, \
                    content_salt, message \
               FROM events \
              WHERE service_id = $1 AND sequence_number > $2 \
              ORDER BY sequence_number ASC \
              LIMIT $3",
        )
        .bind(service_id)
        .bind(previous_sequence)
        .bind(PAGE_SIZE)
        .fetch_all(pg)
        .await?;

        if rows.is_empty() {
            break;
        }

        for (sequence_number, run_id, status, content_hash, chain_hash, content_salt, message) in
            rows
        {
            if previous_sequence != 0 && sequence_number != previous_sequence + 1 {
                findings.push(Finding::SequenceGap {
                    after: previous_sequence,
                    next: sequence_number,
                });
            }

            // A tombstoned row has its salt destroyed, so its content can no
            // longer be recomputed — that is the point of tombstoning. Its
            // position in the chain stays verifiable because the chain hash
            // covers content_hash rather than the message itself.
            if let Some(salt) = &content_salt {
                let expected_content = chain::hash_content(salt, message.as_deref());
                if expected_content != content_hash {
                    findings.push(Finding::ContentHashMismatch {
                        sequence_number,
                        expected: expected_content,
                        stored: content_hash.clone(),
                    });
                }
            }

            let expected_chain = chain::compute_chain_hash(
                &previous_hash,
                sequence_number,
                service_id,
                &run_id,
                &status,
                &content_hash,
            );

            if expected_chain != chain_hash {
                findings.push(Finding::ChainHashMismatch {
                    sequence_number,
                    expected: expected_chain,
                    stored: chain_hash.clone(),
                });
            }

            // Continue from the stored hash rather than the recomputed one.
            // Otherwise a single tampered row would report every subsequent
            // event as broken, burying the actual point of divergence.
            previous_hash = chain_hash.clone();
            previous_sequence = sequence_number;
            events_checked += 1;

            hashes_by_sequence.push((sequence_number, chain_hash));
        }
    }

    let signatures: Vec<(i64, String, String, String)> = sqlx::query_as(
        "SELECT sequence_number, chain_head, signature, public_key_id \
           FROM chain_signatures \
          WHERE service_id = $1 \
          ORDER BY sequence_number ASC",
    )
    .bind(service_id)
    .fetch_all(pg)
    .await?;

    let signatures_checked = signatures.len() as i64;
    let current_key_id = signer.key_id();

    for (sequence_number, signed_head, signature, public_key_id) in signatures {
        if public_key_id != current_key_id {
            findings.push(Finding::UnknownSigningKey {
                sequence_number,
                public_key_id,
            });
            continue;
        }

        if !signer.verify(&signed_head, &signature) {
            findings.push(Finding::InvalidSignature { sequence_number });
            continue;
        }

        // The signature is valid, so the head it covers is what the server
        // saw at that moment. If the events no longer produce that head, they
        // changed after signing.
        if let Some((_, actual)) = hashes_by_sequence
            .iter()
            .find(|(seq, _)| *seq == sequence_number)
        {
            if actual != &signed_head {
                findings.push(Finding::SignatureHeadMismatch {
                    sequence_number,
                    signed_head,
                    actual_head: actual.clone(),
                });
            }
        }
    }

    if let Some(checkpoint) = integrity.get(&service_id.to_string()).await.ok().flatten() {
        if checkpoint.sequence_number > previous_sequence {
            findings.push(Finding::Truncated {
                checkpoint: checkpoint.sequence_number,
                actual: previous_sequence,
            });
        }
    }

    Ok(VerificationReport {
        service_id,
        events_checked,
        signatures_checked,
        verified: findings.is_empty(),
        findings,
    })
}

#[derive(Debug, Serialize)]
pub struct AuditVerificationReport {
    pub entries_checked: i64,
    pub signatures_checked: i64,
    pub findings: Vec<Finding>,
    pub verified: bool,
}

/// Recomputes the audit chain and checks it against every stored signature.
///
/// Separate from the event chain because it answers a different question: the
/// event chain proves the records were not altered; the audit chain proves the
/// account of who altered them was not altered either. Without this, a
/// superadmin could tombstone an event and remove the row naming them as the
/// actor, leaving the event chain intact and the deletion unattributed.
///
/// There is no local checkpoint for the audit chain, so truncation of its tail
/// is not detectable here — a gap in the middle is, via sequence numbers.
pub async fn verify_audit_log(pg: &PgPool, signer: &Signer_) -> ApiResult<AuditVerificationReport> {
    let mut findings = Vec::new();
    let mut previous_hash = audit::genesis_hash().to_string();
    let mut previous_sequence = 0i64;
    let mut entries_checked = 0i64;
    let mut hashes_by_sequence: Vec<(i64, String)> = Vec::new();

    loop {
        let rows: Vec<(
            i64,
            Option<Uuid>,
            Option<String>,
            String,
            String,
            Value,
            String,
            String,
        )> = sqlx::query_as(
            "SELECT sequence_number, user_id, actor_email, action, target_id, \
                    details, content_hash, chain_hash \
               FROM audit_log \
              WHERE sequence_number > $1 \
              ORDER BY sequence_number ASC \
              LIMIT $2",
        )
        .bind(previous_sequence)
        .bind(PAGE_SIZE)
        .fetch_all(pg)
        .await?;

        if rows.is_empty() {
            break;
        }

        for (
            sequence_number,
            user_id,
            actor_email,
            action,
            target_id,
            details,
            content_hash,
            chain_hash,
        ) in rows
        {
            if previous_sequence != 0 && sequence_number != previous_sequence + 1 {
                findings.push(Finding::SequenceGap {
                    after: previous_sequence,
                    next: sequence_number,
                });
            }

            // Rehash the stored fields rather than trusting content_hash.
            // Without this, editing `action` or `target_id` directly would
            // leave content_hash untouched and the chain would still verify.
            let expected_content = audit::hash_content(
                user_id,
                actor_email.as_deref(),
                &action,
                &target_id,
                &details,
            );

            if expected_content != content_hash {
                findings.push(Finding::ContentHashMismatch {
                    sequence_number,
                    expected: expected_content,
                    stored: content_hash.clone(),
                });
            }

            let expected_chain =
                audit::compute_chain_hash(&previous_hash, sequence_number, &content_hash);

            if expected_chain != chain_hash {
                findings.push(Finding::ChainHashMismatch {
                    sequence_number,
                    expected: expected_chain,
                    stored: chain_hash.clone(),
                });
            }

            previous_hash = chain_hash.clone();
            previous_sequence = sequence_number;
            entries_checked += 1;

            hashes_by_sequence.push((sequence_number, chain_hash));
        }
    }

    let signatures: Vec<(i64, String, String, String)> = sqlx::query_as(
        "SELECT sequence_number, chain_head, signature, public_key_id \
           FROM audit_signatures ORDER BY sequence_number ASC",
    )
    .fetch_all(pg)
    .await?;

    let signatures_checked = signatures.len() as i64;
    let current_key_id = signer.key_id();

    for (sequence_number, signed_head, signature, public_key_id) in signatures {
        if public_key_id != current_key_id {
            findings.push(Finding::UnknownSigningKey {
                sequence_number,
                public_key_id,
            });
            continue;
        }

        if !signer.verify(&signed_head, &signature) {
            findings.push(Finding::InvalidSignature { sequence_number });
            continue;
        }

        if let Some((_, actual)) = hashes_by_sequence
            .iter()
            .find(|(seq, _)| *seq == sequence_number)
        {
            if actual != &signed_head {
                findings.push(Finding::SignatureHeadMismatch {
                    sequence_number,
                    signed_head,
                    actual_head: actual.clone(),
                });
            }
        }
    }

    Ok(AuditVerificationReport {
        entries_checked,
        signatures_checked,
        verified: findings.is_empty(),
        findings,
    })
}
