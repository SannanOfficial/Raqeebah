use crate::routes::query::EventRecord;
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::sync::Arc;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, broadcast};
use uuid::Uuid;

pub const CHANNEL_CAPACITY: usize = 256;
pub const MAX_SUBSCRIBERS: usize = 256;

const MAX_NOTICE_BYTES: usize = 64 * 1024;
const MAX_NOTICE_RECORDS: usize = 200;

pub struct Notice {
    pub project_id: Uuid,
    pub service_id: Uuid,
    pub body: NoticeBody,
}

pub enum NoticeBody {
    Events(Vec<EventRecord>),
    EventsElided {
        count: usize,
        run_ids: Vec<String>,
    },
    RunStarted {
        run_id: String,
        started_at: DateTime<Utc>,
    },
    ServiceRegistered {
        process_name: String,
    },
}

#[derive(Serialize)]
pub struct RunStartedFrame<'a> {
    pub service_id: Uuid,
    pub run_id: &'a str,
    pub started_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct ServiceRegisteredFrame<'a> {
    pub service_id: Uuid,
    pub process_name: &'a str,
}

#[derive(Serialize)]
pub struct RecordsFrame<'a> {
    pub records: Vec<&'a EventRecord>,
}

#[derive(Serialize)]
pub struct TallyFrame {
    pub count: usize,
}

/// The permit rides with the receiver so the seat is returned exactly when
/// the response body is dropped, which is when the client disconnects.
pub struct Subscription {
    pub rx: broadcast::Receiver<Arc<Notice>>,
    pub seat: OwnedSemaphorePermit,
}

#[derive(Clone)]
pub struct LiveHandle {
    tx: broadcast::Sender<Arc<Notice>>,
    seats: Arc<Semaphore>,
}

impl LiveHandle {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(CHANNEL_CAPACITY);
        Self {
            tx,
            seats: Arc::new(Semaphore::new(MAX_SUBSCRIBERS)),
        }
    }

    pub fn is_watched(&self) -> bool {
        self.tx.receiver_count() > 0
    }

    /// Sync and lossy, the same contract as `SignerHandle::notify`.
    ///
    /// `send` fails only when nobody is subscribed, which is the ordinary
    /// state, not an error. A full ring is not a failure either — it
    /// overwrites its oldest slot and the receiver that fell behind learns of
    /// it through `Lagged` on its next `recv`.
    pub fn publish(&self, notice: Notice) {
        let _ = self.tx.send(Arc::new(notice));
    }

    pub fn subscribe(&self) -> Option<Subscription> {
        let seat = Arc::clone(&self.seats).try_acquire_owned().ok()?;
        Some(Subscription {
            rx: self.tx.subscribe(),
            seat,
        })
    }
}

impl Default for LiveHandle {
    fn default() -> Self {
        Self::new()
    }
}

/// Keeps one notice under a size budget.
///
/// A message may be a megabyte, and the broadcast ring holds every slot until
/// it is overwritten regardless of whether anyone read it. Eliding bounds the
/// bus at `CHANNEL_CAPACITY * MAX_NOTICE_BYTES`; the subscriber refetches
/// instead of being handed the bodies.
pub fn events_body(records: Vec<EventRecord>) -> NoticeBody {
    let bytes: usize = records
        .iter()
        .map(|r| r.message.as_ref().map_or(0, |m| m.len()))
        .sum();

    if records.len() <= MAX_NOTICE_RECORDS && bytes <= MAX_NOTICE_BYTES {
        return NoticeBody::Events(records);
    }

    let mut run_ids: Vec<String> = records.iter().map(|r| r.run_id.clone()).collect();
    run_ids.sort();
    run_ids.dedup();

    NoticeBody::EventsElided {
        count: records.len(),
        run_ids,
    }
}
