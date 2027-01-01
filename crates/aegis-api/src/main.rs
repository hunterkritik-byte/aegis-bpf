use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};
use sqlx::{postgres::PgPoolOptions, FromRow, PgPool};
use std::{env, net::SocketAddr, time::{Duration, SystemTime, UNIX_EPOCH}};
use tokio::net::TcpListener;

const MAX_BATCH: usize = 256;
const MAX_EVENTS: i64 = 100;

#[derive(Clone)]
struct AppState {
    db: PgPool,
    ingest_token: String,
    read_token: String,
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
    id: i64,
    received_at: i64,
    event: ProcessExecEvent,
}

#[derive(Serialize)]
struct Status {
    status: &'static str,
    service: &'static str,
    api: &'static str,
    mode: &'static str,
    telemetry: &'static str,
    events_buffered: i64,
    last_event_at: Option<i64>,
}

fn valid_event(event: &ProcessExecEvent) -> bool {
    event.abi_version == 1 && event.kind == 1 && event.pid > 0
        && !event.comm.trim().is_empty() && event.comm.len() <= 64
        && event.timestamp_ns <= i64::MAX as u64
}

fn authorized(headers: &HeaderMap, expected: &str) -> bool {
    headers.get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .is_some_and(|value| value == expected)
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({"status":"ok","service":"aegis-bpf-api","api":"v1"}))
}

async fn ready(State(state): State<AppState>) -> Result<&'static str, StatusCode> {
    sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(&state.db).await
        .map(|_| "ready").map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
}

async fn status(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Status>, StatusCode> {
    if !authorized(&headers, &state.read_token) { return Err(StatusCode::UNAUTHORIZED); }
    let row = sqlx::query_as::<_, (i64, Option<i64>)>(
        "SELECT COUNT(*), MAX(received_at) FROM process_events"
    ).fetch_one(&state.db).await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let connected = row.1.is_some_and(|at| now_seconds().saturating_sub(at) <= 30);
    Ok(Json(Status {
        status: "ok", service: "aegis-bpf-api", api: "v1", mode: "observe",
        telemetry: if connected { "receiving" } else { "waiting" },
        events_buffered: row.0, last_event_at: row.1,
    }))
}

async fn list_events(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Vec<StoredEvent>>, StatusCode> {
    if !authorized(&headers, &state.read_token) { return Err(StatusCode::UNAUTHORIZED); }
    let rows = sqlx::query_as::<_, (i64, i64, i16, i16, i64, i64, i64, i64, String)>(
        "SELECT id, received_at, abi_version, kind, pid, uid, gid, timestamp_ns, comm FROM process_events ORDER BY id DESC LIMIT $1"
    ).bind(MAX_EVENTS).fetch_all(&state.db).await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let events = rows.into_iter().map(|(id, received_at, abi_version, kind, pid, uid, gid, timestamp_ns, comm)| StoredEvent {
        id, received_at,
        event: ProcessExecEvent {
            abi_version: abi_version as u16, kind: kind as u8,
            pid: pid as u32, uid: uid as u32, gid: gid as u32,
            timestamp_ns: timestamp_ns as u64, comm,
        },
    }).collect();
    Ok(Json(events))
}

async fn ingest(
    State(state): State<AppState>, headers: HeaderMap, Json(batch): Json<Vec<ProcessExecEvent>>,
) -> Result<(StatusCode, Json<serde_json::Value>), StatusCode> {
    if !authorized(&headers, &state.ingest_token) { return Err(StatusCode::UNAUTHORIZED); }
    if batch.is_empty() || batch.len() > MAX_BATCH { return Err(StatusCode::BAD_REQUEST); }
    if batch.iter().any(|event| !valid_event(event)) { return Err(StatusCode::UNPROCESSABLE_ENTITY); }

    let received_at = now_seconds() as i64;
    let mut tx = state.db.begin().await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    for event in &batch {
        sqlx::query("INSERT INTO process_events (received_at,abi_version,kind,pid,uid,gid,timestamp_ns,comm) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)")
            .bind(received_at).bind(event.abi_version as i16).bind(event.kind as i16)
            .bind(event.pid as i64).bind(event.uid as i64).bind(event.gid as i64)
            .bind(event.timestamp_ns as i64).bind(&event.comm)
            .execute(&mut *tx).await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    }
    tx.commit().await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok((StatusCode::ACCEPTED, Json(serde_json::json!({"accepted":true,"events_persisted":batch.len()}))))
}

fn now_seconds() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let database_url = env::var("DATABASE_URL").expect("DATABASE_URL is required for durable event storage");
    let ingest_token = env::var("AEGIS_INGEST_TOKEN").expect("AEGIS_INGEST_TOKEN is required");
    let read_token = env::var("AEGIS_READ_TOKEN").expect("AEGIS_READ_TOKEN is required");
    anyhow::ensure!(ingest_token.len() >= 32, "AEGIS_INGEST_TOKEN must be at least 32 characters");
    anyhow::ensure!(read_token.len() >= 32, "AEGIS_READ_TOKEN must be at least 32 characters");

    let db = PgPoolOptions::new().max_connections(10).connect(&database_url).await?;
    sqlx::query("CREATE TABLE IF NOT EXISTS process_events (id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY, received_at BIGINT NOT NULL, abi_version SMALLINT NOT NULL, kind SMALLINT NOT NULL, pid BIGINT NOT NULL, uid BIGINT NOT NULL, gid BIGINT NOT NULL, timestamp_ns BIGINT NOT NULL, comm TEXT NOT NULL)")
        .execute(&db).await?;
    sqlx::query("CREATE INDEX IF NOT EXISTS process_events_received_id_idx ON process_events (received_at DESC, id DESC)")
        .execute(&db).await?;

    let retention_days = env::var("AEGIS_EVENT_RETENTION_DAYS").ok()
        .and_then(|value| value.parse::<i64>().ok()).unwrap_or(30);
    anyhow::ensure!((1..=3650).contains(&retention_days), "AEGIS_EVENT_RETENTION_DAYS must be between 1 and 3650");
    let cutoff = now_seconds() as i64 - retention_days * 86_400;
    sqlx::query("DELETE FROM process_events WHERE received_at < $1").bind(cutoff).execute(&db).await?;
    let cleanup_db = db.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(6 * 60 * 60));
        loop {
            interval.tick().await;
            let cutoff = now_seconds() as i64 - retention_days * 86_400;
            if let Err(error) = sqlx::query("DELETE FROM process_events WHERE received_at < $1")
                .bind(cutoff).execute(&cleanup_db).await {
                log::error!("event retention cleanup failed: {error}");
            }
        }
    });

    let port = env::var("PORT").ok().and_then(|value| value.parse().ok()).unwrap_or(8080);
    let state = AppState { db, ingest_token, read_token };
    let app = Router::new()
        .route("/healthz", get(health))
        .route("/readyz", get(ready))
        .route("/api/v1/status", get(status))
        .route("/api/v1/events", get(list_events).post(ingest))
        .with_state(state);
    let listener = TcpListener::bind(SocketAddr::from(([0,0,0,0], port))).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample_event() -> ProcessExecEvent {
        ProcessExecEvent { abi_version:1, kind:1, pid:123, uid:1000, gid:1000, timestamp_ns:456, comm:"bash".into() }
    }
    #[test] fn accepts_valid_event() { assert!(valid_event(&sample_event())); }
    #[test] fn rejects_invalid_fields() {
        let mut e=sample_event(); e.abi_version=2; assert!(!valid_event(&e));
        let mut e=sample_event(); e.kind=2; assert!(!valid_event(&e));
        let mut e=sample_event(); e.pid=0; assert!(!valid_event(&e));
        let mut e=sample_event(); e.comm=" ".into(); assert!(!valid_event(&e));
    }
    #[test] fn bearer_auth_is_exact() {
        let mut h=HeaderMap::new(); h.insert(header::AUTHORIZATION, "Bearer secret".parse().unwrap());
        assert!(authorized(&h,"secret")); assert!(!authorized(&h,"other"));
    }
}
