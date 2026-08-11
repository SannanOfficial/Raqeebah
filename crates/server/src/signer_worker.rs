use crate::integrity::IntegrityStore;
use crate::signing::Signer_;
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use uuid::Uuid;

/// Sign once a service accumulates this many unsigned events.
const EVENTS_PER_SIGNATURE: i64 = 100;
/// or once this long has passed since its last signature, whichever first.
const MAX_SIGNATURE_INTERVAL: Duration = Duration::from_secs(5);
/// How often the worker wakes to check the time-based condition.
const TICK_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy)]
pub struct WriteNotice {
    pub service_id: Uuid,
    pub sequence_number: i64,
}

#[derive(Clone)]
pub struct SignerHandle {
    tx: mpsc::Sender<WriteNotice>,
}

impl SignerHandle {
    /// Non-blocking. A full channel means the worker is behind; dropping the
    /// notice is safe because the next write for that service will trigger
    /// signing anyway, and the periodic tick catches it regardless.
    pub fn notify(&self, service_id: Uuid, sequence_number: i64) {
        if self
            .tx
            .try_send(WriteNotice {
                service_id,
                sequence_number,
            })
            .is_err()
        {
            tracing::debug!(%service_id, "signer queue full; notice dropped");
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

                let entry = pending.entry(notice.service_id).or_insert_with(|| Pending {
                    latest_sequence: notice.sequence_number,
                    // Seeded on first sign; assume nothing signed yet.
                    last_signed_sequence: 0,
                    last_signed_at: Instant::now(),
                });
                entry.latest_sequence = entry.latest_sequence.max(notice.sequence_number);

                if entry.due() {
                    sign_service(&pg, &integrity, &signer, notice.service_id, &mut pending).await;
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
