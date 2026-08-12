use crate::integrity::IntegrityStore;
use crate::signing::Signer_;
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use uuid::Uuid;

const EVENTS_PER_SIGNATURE: i64 = 100;
const MAX_SIGNATURE_INTERVAL: Duration = Duration::from_secs(5);
const TICK_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy)]
pub enum WriteNotice {
    Event {
        service_id: Uuid,
        sequence_number: i64,
    },
    Audit {
        sequence_number: i64,
    },
}

#[derive(Clone)]
pub struct SignerHandle {
    tx: mpsc::Sender<WriteNotice>,
}

impl SignerHandle {
    pub fn notify(&self, service_id: Uuid, sequence_number: i64) {
        if self
            .tx
            .try_send(WriteNotice::Event {
                service_id,
                sequence_number,
            })
            .is_err()
        {
            tracing::debug!(%service_id, "signer queue full; notice dropped");
        }
    }

    pub fn notify_audit(&self, sequence_number: i64) {
        if self
            .tx
            .try_send(WriteNotice::Audit { sequence_number })
            .is_err()
        {
            tracing::warn!(sequence_number, "signer queue full; audit notice dropped");
        }
    }
}

struct Pending {
    latest_sequence: i64,
    last_signed_sequence: i64,
    last_signed_at: Instant,
}

impl Pending {
    fn due(&self) -> bool {
        let unsigned = self.latest_sequence - self.last_signed_sequence;
        if unsigned <= 0 {
            return false;
        }
        unsigned >= EVENTS_PER_SIGNATURE || self.last_signed_at.elapsed() >= MAX_SIGNATURE_INTERVAL
    }
}

struct AuditPending {
    latest_sequence: i64,
    last_signed_sequence: i64,
    last_signed_at: Instant,
}

impl AuditPending {
    fn due(&self) -> bool {
        let unsigned = self.latest_sequence - self.last_signed_sequence;
        if unsigned <= 0 {
            return false;
        }
        unsigned >= EVENTS_PER_SIGNATURE || self.last_signed_at.elapsed() >= MAX_SIGNATURE_INTERVAL
    }
}

pub fn spawn(pg: PgPool, integrity: IntegrityStore, signer: Arc<Signer_>) -> SignerHandle {
    let (tx, rx) = mpsc::channel(1024);
    tokio::spawn(run(rx, pg, integrity, signer));
    SignerHandle { tx }
}

async fn run(
    mut rx: mpsc::Receiver<WriteNotice>,
    pg: PgPool,
    integrity: IntegrityStore,
    signer: Arc<Signer_>,
) {
    let mut pending: HashMap<Uuid, Pending> = HashMap::new();
    let mut audit_pending: Option<AuditPending> = None;
    let mut ticker = tokio::time::interval(TICK_INTERVAL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    tracing::info!(
        events_per_signature = EVENTS_PER_SIGNATURE,
        interval_secs = MAX_SIGNATURE_INTERVAL.as_secs(),
        "signing worker started"
    );

    loop {
        tokio::select! {
            notice = rx.recv() => {
                let Some(notice) = notice else {
                    tracing::info!("signing worker shutting down");
                    return;
                };

                match notice {
                    WriteNotice::Event { service_id, sequence_number } => {
                        let entry = pending.entry(service_id).or_insert_with(|| Pending {
                            latest_sequence: sequence_number,
                            last_signed_sequence: 0,
                            last_signed_at: Instant::now(),
                        });
                        entry.latest_sequence = entry.latest_sequence.max(sequence_number);

                        if entry.due() {
                            sign_service(&pg, &integrity, &signer, service_id, &mut pending).await;
                        }
                    }

                    WriteNotice::Audit { sequence_number } => {
                        let entry = audit_pending.get_or_insert(AuditPending {
                            latest_sequence: sequence_number,
                            last_signed_sequence: 0,
                            last_signed_at: Instant::now(),
                        });
                        entry.latest_sequence = entry.latest_sequence.max(sequence_number);

                        if entry.due() {
                            sign_audit(&pg, &signer, &mut audit_pending).await;
                        }
                    }
                }
            }

            _ = ticker.tick() => {
                let due: Vec<Uuid> = pending
                    .iter()
                    .filter(|(_, p)| p.due())
                    .map(|(id, _)| *id)
                    .collect();

                for service_id in due {
                    sign_service(&pg, &integrity, &signer, service_id, &mut pending).await;
                }

                if audit_pending.as_ref().is_some_and(|p| p.due()) {
                    sign_audit(&pg, &signer, &mut audit_pending).await;
                }
            }
        }
    }
}

async fn sign_service(
    pg: &PgPool,
    integrity: &IntegrityStore,
    signer: &Signer_,
    service_id: Uuid,
    pending: &mut HashMap<Uuid, Pending>,
) {
    let head: Result<Option<(i64, String)>, _> = sqlx::query_as(
        "SELECT sequence_number, chain_hash FROM events \
          WHERE service_id = $1 \
          ORDER BY sequence_number DESC \
          LIMIT 1",
    )
    .bind(service_id)
    .fetch_optional(pg)
    .await;

    let (sequence_number, chain_head) = match head {
        Ok(Some(row)) => row,
        Ok(None) => return,
        Err(e) => {
            tracing::error!(error = %e, %service_id, "could not read chain head for signing");
            return;
        }
    };

    let signature = signer.sign(&chain_head);

    let result = sqlx::query(
        "INSERT INTO chain_signatures \
            (service_id, sequence_number, chain_head, signature, public_key_id) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (service_id, sequence_number) DO NOTHING",
    )
    .bind(service_id)
    .bind(sequence_number)
    .bind(&chain_head)
    .bind(&signature)
    .bind(signer.key_id())
    .execute(pg)
    .await;

    if let Err(e) = result {
        tracing::error!(error = %e, %service_id, "failed to store chain signature");
        return;
    }

    if let Err(e) = integrity
        .record(&service_id.to_string(), sequence_number, &chain_head)
        .await
    {
        tracing::error!(error = %e, %service_id, "failed to update integrity checkpoint");
    }

    if let Some(entry) = pending.get_mut(&service_id) {
        entry.last_signed_sequence = sequence_number;
        entry.last_signed_at = Instant::now();
    }

    tracing::debug!(%service_id, sequence_number, "chain head signed");
}

async fn sign_audit(pg: &PgPool, signer: &Signer_, pending: &mut Option<AuditPending>) {
    let head: Result<Option<(i64, String)>, _> = sqlx::query_as(
        "SELECT sequence_number, chain_hash FROM audit_log \
          ORDER BY sequence_number DESC LIMIT 1",
    )
    .fetch_optional(pg)
    .await;

    let (sequence_number, chain_head) = match head {
        Ok(Some(row)) => row,
        Ok(None) => return,
        Err(e) => {
            tracing::error!(error = %e, "could not read audit chain head for signing");
            return;
        }
    };

    let signature = signer.sign(&chain_head);

    let result = sqlx::query(
        "INSERT INTO audit_signatures \
            (sequence_number, chain_head, signature, public_key_id) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (sequence_number) DO NOTHING",
    )
    .bind(sequence_number)
    .bind(&chain_head)
    .bind(&signature)
    .bind(signer.key_id())
    .execute(pg)
    .await;

    if let Err(e) = result {
        tracing::error!(error = %e, "failed to store audit chain signature");
        return;
    }

    if let Some(entry) = pending {
        entry.last_signed_sequence = sequence_number;
        entry.last_signed_at = Instant::now();
    }

    tracing::debug!(sequence_number, "audit chain head signed");
}
