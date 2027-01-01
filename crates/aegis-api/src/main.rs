use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    env,
    net::SocketAddr,
    sync::{Arc, RwLock},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::net::TcpListener;

const EVENT_CAPACITY: usize = 2_000;
const MAX_BATCH: usize = 256;

#[derive(Clone)]
struct AppState {
    events: Arc<RwLock<VecDeque<StoredEvent>>>,
    ingest_token: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct ProcessExecEvent {
    abi_version: u16,
    kind: u8,
    pid: u32,
    uid: u32,
    gid: u32,
    timestamp_ns: u64,
    comm: String,
}

#[derive(Clone, Debug, Serialize)]
struct StoredEvent {
    received_at: u64,
    event: ProcessExecEvent,
}

#[derive(Serialize)]
struct Status {
    status: &'static str,
    service: &'static str,
    api: &'static str,
    mode: &'static str,
    telemetry: &'static str,
    events_buffered: usize,
    last_event_at: Option<u64>,
}

fn valid_event(event: &ProcessExecEvent) -> bool {
    event.abi_version == 1
        && event.kind == 1
        && event.pid > 0
        && !event.comm.trim().is_empty()
        && event.comm.len() <= 64
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "status": "ok",
        "service": "aegis-bpf-api",
        "api": "v1"
    }))
}

async fn ready() -> &'static str {
    "ready"
}

async fn status(State(state): State<AppState>) -> Json<Status> {
    let events = state.events.read().expect("event lock poisoned");
    let last_event_at = events.back().map(|item| item.received_at);
    let connected = last_event_at
        .map(|at| now_seconds().saturating_sub(at) <= 30)
        .unwrap_or(false);
    Json(Status {
        status: "ok",
        service: "aegis-bpf-api",
        api: "v1",
        mode: "observe",
        telemetry: if connected { "receiving" } else { "waiting" },
        events_buffered: events.len(),
        last_event_at,
    })
}

async fn list_events(State(state): State<AppState>) -> Json<Vec<StoredEvent>> {
    let events = state.events.read().expect("event lock poisoned");
    Json(events.iter().rev().take(100).cloned().collect())
}

async fn ingest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(batch): Json<Vec<ProcessExecEvent>>,
) -> Result<(StatusCode, Json<serde_json::Value>), StatusCode> {
    if let Some(expected) = &state.ingest_token {
        let supplied = headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok());
        if supplied != Some(format!("Bearer {expected}").as_str()) {
            return Err(StatusCode::UNAUTHORIZED);
        }
    }
    if batch.is_empty() || batch.len() > MAX_BATCH {
        return Err(StatusCode::BAD_REQUEST);
    }
    if batch.iter().any(|event| !valid_event(event)) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }

    let received_at = now_seconds();
    let mut events = state.events.write().expect("event lock poisoned");
    for event in batch {
        if events.len() == EVENT_CAPACITY {
            events.pop_front();
        }
        events.push_back(StoredEvent { received_at, event });
    }
    Ok((
        StatusCode::ACCEPTED,
        Json(serde_json::json!({
            "accepted": true,
            "events_buffered": events.len()
        })),
    ))
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let port = env::var("PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(8080);
    let state = AppState {
        events: Arc::new(RwLock::new(VecDeque::with_capacity(EVENT_CAPACITY))),
        ingest_token: env::var("AEGIS_INGEST_TOKEN")
            .ok()
            .filter(|value| !value.is_empty()),
    };
    let app = Router::new()
        .route("/healthz", get(health))
        .route("/readyz", get(ready))
        .route("/api/v1/status", get(status))
        .route("/api/v1/events", get(list_events).post(ingest))
        .with_state(state);
    let address = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = TcpListener::bind(address).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_event() -> ProcessExecEvent {
        ProcessExecEvent {
            abi_version: 1,
            kind: 1,
            pid: 123,
            uid: 1000,
            gid: 1000,
            timestamp_ns: 456,
            comm: "bash".to_owned(),
        }
    }

    #[test]
    fn accepts_valid_process_event() {
        assert!(valid_event(&sample_event()));
    }

    #[test]
    fn rejects_invalid_abi_kind_pid_and_command() {
        let mut event = sample_event();
        event.abi_version = 2;
        assert!(!valid_event(&event));
        let mut event = sample_event();
        event.kind = 2;
        assert!(!valid_event(&event));
        let mut event = sample_event();
        event.pid = 0;
        assert!(!valid_event(&event));
        let mut event = sample_event();
        event.comm = " ".to_owned();
        assert!(!valid_event(&event));
    }
}
