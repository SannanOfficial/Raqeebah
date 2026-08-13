use crate::ServerState;
use crate::auth::Authenticated;
use crate::error::{ApiError, ApiResult};
use crate::live::{
    Notice, NoticeBody, RecordsFrame, RunStartedFrame, ServiceRegisteredFrame, Subscription,
    TallyFrame,
};
use crate::routes::query::authorise_project;
use crate::sessions;
use axum::extract::{Query, State};
use axum::http::header::HeaderName;
use axum::response::{
    IntoResponse,
    sse::{Event, KeepAlive, Sse},
};
use axum_extra::extract::CookieJar;
use serde::Deserialize;
use std::convert::Infallible;
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::MissedTickBehavior;
use uuid::Uuid;

const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(15);
const REAUTH_INTERVAL: Duration = Duration::from_secs(30);
const RECONNECT_HINT: Duration = Duration::from_secs(5);
const DENIED_RETRY: Duration = Duration::from_secs(300);
const SUBSCRIBER_RETRY: Duration = Duration::from_secs(30);

/// How far past the ordinary hint a shutdown may spread reconnections.
const SHUTDOWN_SPREAD: Duration = Duration::from_secs(30);

/// When a client should come back after a shutdown.
///
/// Base plus jitter, never jitter alone: nobody should return *before* the old
/// process has finished exiting, so the floor stays at the ordinary hint.
///
/// The spread is the point. Every connected browser holds the same 5s hint, so
/// without it all of them — up to the full 256 seats — reconnect on the same
/// tick, each costing a session lookup and a project authorisation against a
/// ten-connection pool, aimed at a process still running its startup work.
/// Spreading over half a minute turns that into a handful per second.
///
/// Takes its entropy as an argument so the window can be tested.
fn reconnect_after(spread: u64) -> Duration {
    RECONNECT_HINT + Duration::from_millis(spread % (SHUTDOWN_SPREAD.as_millis() as u64 + 1))
}

fn random_spread() -> u64 {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).expect("OS entropy source unavailable");
    u64::from_le_bytes(bytes)
}

/// Enough bytes to push past a proxy or a browser that will not paint a
/// stream until its first buffer fills.
const PRIMER_BYTES: usize = 2048;

#[derive(Deserialize)]
pub struct StreamQuery {
    pub project_id: Uuid,
    pub service_id: Option<Uuid>,
    pub run_id: Option<String>,
}

enum Deny {
    Unauthenticated,
    Forbidden,
    Transient,
}

impl Deny {
    fn reason(&self) -> &'static str {
        match self {
            Deny::Unauthenticated => "unauthenticated",
            Deny::Forbidden => "forbidden",
            Deny::Transient => "transient",
        }
    }
}

/// Re-runs the whole authorisation, not just the membership.
///
/// `authorise_project` takes the `User` captured when the stream opened, so on
/// its own it would never notice an expired session. The session is resolved
/// again first, and the fresh user is what gets checked.
///
/// A database error is not an answer about authorisation, so it holds the
/// stream open and tries again on the next tick. Only a real refusal closes it.
async fn still_permitted(
    state: &ServerState,
    token: Option<&str>,
    project_id: Uuid,
) -> Result<(), Deny> {
    let Some(token) = token else {
        return Err(Deny::Unauthenticated);
    };

    let user = match sessions::resolve(&state.db, token).await {
        Ok(user) => user,
        Err(ApiError::Unauthenticated) => return Err(Deny::Unauthenticated),
        Err(_) => return Err(Deny::Transient),
    };

    match authorise_project(state, &user, project_id).await {
        Ok(()) => Ok(()),
        Err(ApiError::Forbidden) | Err(ApiError::NotFound(_)) => Err(Deny::Forbidden),
        Err(_) => Err(Deny::Transient),
    }
}

/// Turns one notice into the frames this subscriber should see.
///
/// `scoped` decides the shape once, when the connection opens: a terminal
/// receives records, everything else receives a count. Inferring it from the
/// narrowing would be wrong for an events table filtered to one service, which
/// wants a refresh rather than a thousand appended rows.
fn render(notice: &Notice, params: &StreamQuery, scoped: bool) -> Vec<Event> {
    if notice.project_id != params.project_id {
        return Vec::new();
    }

    if let Some(service_id) = params.service_id {
        if notice.service_id != service_id {
            return Vec::new();
        }
    }

    let mut frames = Vec::new();

    match &notice.body {
        NoticeBody::Events(records) => {
            let matched: Vec<_> = records
                .iter()
                .filter(|r| params.run_id.as_ref().is_none_or(|run| *run == r.run_id))
                .collect();

            if matched.is_empty() {
                return frames;
            }

            let count = matched.len();
            if scoped {
                frames.push(json_frame("records", &RecordsFrame { records: matched }));
            } else {
                frames.push(json_frame("tally", &TallyFrame { count }));
            }
        }
        NoticeBody::EventsElided { count, run_ids } => {
            let relevant = params
                .run_id
                .as_ref()
                .is_none_or(|run| run_ids.iter().any(|r| r == run));

            if relevant {
                frames.push(json_frame("tally", &TallyFrame { count: *count }));
            }
        }
        NoticeBody::RunStarted { run_id, started_at } => {
            if params.run_id.as_ref().is_none_or(|run| run == run_id) {
                frames.push(json_frame(
                    "run_started",
                    &RunStartedFrame {
                        service_id: notice.service_id,
                        run_id,
                        started_at: *started_at,
                    },
                ));
            }
        }
        NoticeBody::ServiceRegistered { process_name } => {
            frames.push(json_frame(
                "service_registered",
                &ServiceRegisteredFrame {
                    service_id: notice.service_id,
                    process_name,
                },
            ));
        }
    }

    frames
}

/// `Event::data` panics on a newline, and a log message is full of them, so
/// every payload goes out as JSON.
fn json_frame<T: serde::Serialize>(name: &str, payload: &T) -> Event {
    match Event::default().event(name).json_data(payload) {
        Ok(event) => event,
        Err(error) => {
            tracing::error!(%error, name, "could not serialise a live frame");
            Event::default().event("tally").data("{\"count\":0}")
        }
    }
}

pub async fn live(
    State(state): State<ServerState>,
    Authenticated(user): Authenticated,
    jar: CookieJar,
    Query(params): Query<StreamQuery>,
) -> ApiResult<impl IntoResponse> {
    authorise_project(&state, &user, params.project_id).await?;

    // A seat frees when a person closes a tab, not in milliseconds — and a full
    // house of 256 will not clear inside the dashboard's own first backoff step.
    let subscription = state
        .live
        .subscribe()
        .ok_or_else(|| ApiError::rate_limited(SUBSCRIBER_RETRY))?;
    let token = jar
        .get(sessions::COOKIE_NAME)
        .map(|cookie| cookie.value().to_owned());

    let scoped = params.service_id.is_some() || params.run_id.is_some();

    let shutdown = state.shutdown.clone();

    let body = async_stream::stream! {
        let Subscription { mut rx, seat: _seat } = subscription;

        yield Ok::<Event, Infallible>(Event::default().comment(" ".repeat(PRIMER_BYTES)));
        yield Ok(Event::default()
            .event("open")
            .retry(RECONNECT_HINT)
            .data("{}"));

        let mut reauth = tokio::time::interval(REAUTH_INTERVAL);
        reauth.set_missed_tick_behavior(MissedTickBehavior::Delay);
        reauth.tick().await;

        loop {
            tokio::select! {
                received = rx.recv() => match received {
                    Ok(notice) => {
                        for frame in render(&notice, &params, scoped) {
                            yield Ok(frame);
                        }
                    }
                    Err(RecvError::Lagged(skipped)) => {
                        yield Ok(Event::default()
                            .event("lagged")
                            .data(format!("{{\"skipped\":{skipped}}}")));
                    }
                    Err(RecvError::Closed) => break,
                },
                _ = reauth.tick() => {
                    match still_permitted(&state, token.as_deref(), params.project_id).await {
                        Ok(()) => {}
                        Err(Deny::Transient) => {
                            tracing::warn!("could not re-check a live subscription; holding it open");
                        }
                        Err(reason) => {
                            // Ending the body is not enough on its own: the
                            // browser reads EOF as a network error and
                            // reconnects. This frame is what tells the client
                            // to stop, and the retry hint is the fallback if
                            // it does not.
                            yield Ok(Event::default()
                                .event("denied")
                                .retry(DENIED_RETRY)
                                .data(format!("{{\"reason\":\"{}\"}}", reason.reason())));
                            break;
                        }
                    }
                }
                _ = shutdown.wait() => {
                    // Deliberately not `denied`: the dashboard treats that as a
                    // permanent refusal and never reconnects, so reusing it
                    // would leave every open tab dead after a routine restart.
                    // An unrecognised event name is ignored by EventSource
                    // while its `retry` is still honoured, which is exactly the
                    // degradation we want.
                    yield Ok(Event::default()
                        .event("shutdown")
                        .retry(reconnect_after(random_spread()))
                        .data("{}"));
                    break;
                }
            }
        }
    };

    Ok((
        [(HeaderName::from_static("x-accel-buffering"), "no")],
        Sse::new(body).keep_alive(KeepAlive::new().interval(KEEPALIVE_INTERVAL)),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shutdown must never tell a client to come back *sooner* than normal —
    /// that would aim the reconnect at a process still on its way down. The
    /// floor is the ordinary hint and the spread only ever adds to it.
    #[test]
    fn a_shutdown_reconnect_hint_stays_within_its_window() {
        let upper = RECONNECT_HINT + SHUTDOWN_SPREAD;

        for spread in [0, 1, 999, 15_000, 30_000, 30_001, u64::MAX] {
            let hint = reconnect_after(spread);
            assert!(hint >= RECONNECT_HINT, "{spread} produced {hint:?}");
            assert!(hint <= upper, "{spread} produced {hint:?}");
        }
    }

    /// If every client got the same hint the spread would be decorative, and
    /// 256 subscribers would reconnect on one tick.
    #[test]
    fn the_hint_actually_spreads() {
        let first = reconnect_after(0);
        assert!((0..40_000).any(|spread| reconnect_after(spread) != first));
    }
}
