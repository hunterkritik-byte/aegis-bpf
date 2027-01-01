use anyhow::{Context, Result};
use aya::{maps::RingBuf, programs::TracePoint, Ebpf};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{convert::TryInto, path::{Path, PathBuf}, time::Duration};
use tokio::sync::mpsc;

const EVENT_SIZE: usize = 40;
const ABI_VERSION: u16 = 1;
const KIND_PROCESS_EXEC: u8 = 1;
const QUEUE_CAPACITY: usize = 4_096;
const BATCH_SIZE: usize = 128;
const SPOOL_CAPACITY: i64 = 100_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ProcessExecEvent {
    abi_version: u16,
    kind: u8,
    pid: u32,
    uid: u32,
    gid: u32,
    timestamp_ns: u64,
    comm: String,
}

#[derive(Debug)]
struct SpoolRecord { id: i64, event: ProcessExecEvent }

fn decode_event(bytes: &[u8]) -> Result<Option<ProcessExecEvent>> {
    if bytes.len() != EVENT_SIZE {
        log::warn!("discarding event with unexpected size {}", bytes.len());
        return Ok(None);
    }
    let abi_version = u16::from_ne_bytes(bytes[0..2].try_into()?);
    let kind = bytes[2];
    if abi_version != ABI_VERSION || kind != KIND_PROCESS_EXEC {
        log::warn!("discarding unsupported event ABI={abi_version} kind={kind}");
        return Ok(None);
    }
    let pid = u32::from_ne_bytes(bytes[4..8].try_into()?);
    let uid = u32::from_ne_bytes(bytes[8..12].try_into()?);
    let gid = u32::from_ne_bytes(bytes[12..16].try_into()?);
    let timestamp_ns = u64::from_ne_bytes(bytes[16..24].try_into()?);
    let comm_bytes = &bytes[24..40];
    let end = comm_bytes.iter().position(|byte| *byte == 0).unwrap_or(comm_bytes.len());
    let comm = String::from_utf8_lossy(&comm_bytes[..end]).into_owned();
    if pid == 0 || comm.is_empty() { return Ok(None); }
    Ok(Some(ProcessExecEvent { abi_version, kind, pid, uid, gid, timestamp_ns, comm }))
}

fn open_spool(path: &Path) -> Result<Connection> {
    if let Some(parent) = path.parent() { std::fs::create_dir_all(parent)?; }
    let connection = Connection::open(path)?;
    connection.pragma_update(None, "journal_mode", "WAL")?;
    connection.pragma_update(None, "synchronous", "FULL")?;
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS pending_events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            payload TEXT NOT NULL,
            created_at INTEGER NOT NULL DEFAULT (unixepoch())
         );
         CREATE INDEX IF NOT EXISTS pending_events_id_idx ON pending_events(id);"
    )?;
    Ok(connection)
}

fn persist_event_with_limit(connection: &mut Connection, event: &ProcessExecEvent, capacity: i64) -> Result<bool> {
    let tx = connection.transaction()?;
    let count: i64 = tx.query_row("SELECT COUNT(*) FROM pending_events", [], |row| row.get(0))?;
    if count >= capacity { return Ok(false); }
    tx.execute("INSERT INTO pending_events(payload) VALUES (?1)", [serde_json::to_string(event)?])?;
    tx.commit()?;
    Ok(true)
}

fn persist_event(connection: &mut Connection, event: &ProcessExecEvent) -> Result<bool> {
    persist_event_with_limit(connection, event, SPOOL_CAPACITY)
}

fn read_batch(path: &Path) -> Result<Vec<SpoolRecord>> {
    let connection = open_spool(path)?;
    let mut statement = connection.prepare("SELECT id, payload FROM pending_events ORDER BY id LIMIT ?1")?;
    let rows = statement.query_map([BATCH_SIZE as i64], |row| {
        let id: i64 = row.get(0)?;
        let payload: String = row.get(1)?;
        Ok((id, payload))
    })?;
    let mut records = Vec::new();
    for row in rows {
        let (id, payload) = row?;
        records.push(SpoolRecord { id, event: serde_json::from_str(&payload)? });
    }
    Ok(records)
}

fn acknowledge_batch(path: &Path, ids: &[i64]) -> Result<()> {
    if ids.is_empty() { return Ok(()); }
    let mut connection = open_spool(path)?;
    let tx = connection.transaction()?;
    for id in ids { tx.execute("DELETE FROM pending_events WHERE id = ?1", [id])?; }
    tx.commit()?;
    Ok(())
}

async fn persist_events(mut receiver: mpsc::Receiver<ProcessExecEvent>, spool_path: PathBuf) {
    let mut connection = loop {
        match open_spool(&spool_path) {
            Ok(connection) => break connection,
            Err(error) => {
                log::error!("cannot open durable spool {}; retrying: {error}", spool_path.display());
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    };
    while let Some(event) = receiver.recv().await {
        let mut backoff = Duration::from_secs(1);
        loop {
            match persist_event(&mut connection, &event) {
                Ok(true) => break,
                Ok(false) => {
                    log::error!("durable spool reached its {SPOOL_CAPACITY}-event limit; holding current event and pausing ingestion");
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
                Err(error) => {
                    log::error!("cannot persist event; holding current event and retrying: {error}");
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(Duration::from_secs(30));
                    match open_spool(&spool_path) {
                        Ok(reopened) => connection = reopened,
                        Err(reopen_error) => log::error!("cannot reopen spool {}; retrying: {reopen_error}", spool_path.display()),
                    }
                }
            }
        }
    }
}

async fn deliver_spool(spool_path: PathBuf, api_url: String, token: String) {
    let client = match reqwest::Client::builder().timeout(Duration::from_secs(5)).build() {
        Ok(client) => client,
        Err(error) => { log::error!("cannot create HTTP client: {error}"); return; }
    };
    let mut backoff = Duration::from_secs(1);
    loop {
        let records = match read_batch(&spool_path) {
            Ok(records) => records,
            Err(error) => {
                log::error!("cannot read durable spool {}: {error}", spool_path.display());
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            }
        };
        if records.is_empty() {
            tokio::time::sleep(Duration::from_millis(500)).await;
            continue;
        }
        let batch: Vec<_> = records.iter().map(|record| record.event.clone()).collect();
        match client.post(format!("{api_url}/api/v1/events")).bearer_auth(&token).json(&batch).send().await {
            Ok(response) if response.status().is_success() => {
                let ids: Vec<_> = records.iter().map(|record| record.id).collect();
                if let Err(error) = acknowledge_batch(&spool_path, &ids) {
                    log::error!("API accepted events but local spool acknowledgement failed; duplicates may be resent: {error}");
                } else {
                    log::debug!("delivered and acknowledged {} spooled events", batch.len());
                }
                backoff = Duration::from_secs(1);
            }
            Ok(response) => {
                log::warn!("event API returned {}; retaining spool batch for retry", response.status());
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(Duration::from_secs(30));
            }
            Err(error) => {
                log::warn!("event delivery failed; retaining spool batch: {error}");
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(Duration::from_secs(30));
            }
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    env_logger::init();
    let path = std::env::var_os("AEGIS_BPF_OBJECT").map(PathBuf::from)
        .unwrap_or_else(|| "target/bpfel-unknown-none/release/aegis-ebpf".into());
    let api_url = std::env::var("AEGIS_API_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".into());
    let token = std::env::var("AEGIS_INGEST_TOKEN").context("AEGIS_INGEST_TOKEN is required")?;
    let spool_path = std::env::var_os("AEGIS_SPOOL_PATH").map(PathBuf::from)
        .unwrap_or_else(|| "/var/lib/aegis-bpf/spool.sqlite3".into());

    let mut bpf = Ebpf::load_file(&path).with_context(|| format!("loading eBPF object {}", path.display()))?;
    let program: &mut TracePoint = bpf.program_mut("aegis_sched_process_exec")
        .context("missing tracepoint program")?.try_into().context("wrong eBPF program type")?;
    program.load()?;
    program.attach("sched", "sched_process_exec")?;

    let map = bpf.take_map("EVENTS").context("missing EVENTS ring buffer")?;
    let mut ring = RingBuf::try_from(map)?;
    let (sender, receiver) = mpsc::channel(QUEUE_CAPACITY);
    tokio::spawn(persist_events(receiver, spool_path.clone()));
    tokio::spawn(deliver_spool(spool_path.clone(), api_url.clone(), token));
    log::info!("observe mode active; durable spool={} API={api_url}", spool_path.display());

    let mut dropped = 0_u64;
    loop {
        let mut received = 0_u32;
        while let Some(item) = ring.next() {
            received += 1;
            if let Some(event) = decode_event(item.as_ref())? {
                if sender.try_send(event).is_err() { dropped += 1; }
            }
        }
        if dropped > 0 && received > 0 { log::warn!("agent channel full; dropped {dropped} events since startup"); }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decodes_v1_process_event() {
        let mut bytes=[0_u8;EVENT_SIZE];
        bytes[0..2].copy_from_slice(&ABI_VERSION.to_ne_bytes()); bytes[2]=KIND_PROCESS_EXEC;
        bytes[4..8].copy_from_slice(&42_u32.to_ne_bytes()); bytes[8..12].copy_from_slice(&1000_u32.to_ne_bytes());
        bytes[12..16].copy_from_slice(&1001_u32.to_ne_bytes()); bytes[16..24].copy_from_slice(&987654_u64.to_ne_bytes());
        bytes[24..29].copy_from_slice(b"bash\0");
        let event=decode_event(&bytes).unwrap().unwrap();
        assert_eq!(event.pid,42); assert_eq!(event.uid,1000); assert_eq!(event.gid,1001);
        assert_eq!(event.timestamp_ns,987654); assert_eq!(event.comm,"bash");
    }
    #[test]
    fn rejects_wrong_size_and_unknown_abi() {
        assert!(decode_event(&[0;8]).unwrap().is_none());
        let mut bytes=[0_u8;EVENT_SIZE]; bytes[0..2].copy_from_slice(&99_u16.to_ne_bytes());
        assert!(decode_event(&bytes).unwrap().is_none());
    }
    fn test_path(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!("aegis-spool-{label}-{}-{}.sqlite",std::process::id(),std::thread::current().name().unwrap_or("test")))
    }
    fn test_event(pid: u32, comm: &str) -> ProcessExecEvent {
        ProcessExecEvent{abi_version:1,kind:1,pid,uid:1000,gid:1000,timestamp_ns:9,comm:comm.into()}
    }
    fn cleanup_spool(path: &Path) {
        let _=std::fs::remove_file(path);
        let _=std::fs::remove_file(path.with_extension("sqlite-wal"));
        let _=std::fs::remove_file(path.with_extension("sqlite-shm"));
    }
    #[test]
    fn sqlite_spool_persists_until_acknowledged() {
        let path=test_path("ack"); cleanup_spool(&path);
        let mut db=open_spool(&path).unwrap();
        assert!(persist_event(&mut db,&test_event(7,"bash")).unwrap());
        drop(db); // Simulate an agent process restart before delivery.
        let records=read_batch(&path).unwrap(); assert_eq!(records.len(),1); assert_eq!(records[0].event.pid,7);
        acknowledge_batch(&path,&[records[0].id]).unwrap(); assert!(read_batch(&path).unwrap().is_empty());
        cleanup_spool(&path);
    }
    #[test]
    fn sqlite_spool_recovers_and_drains_a_sustained_burst() {
        let path=test_path("burst"); cleanup_spool(&path);
        let mut db=open_spool(&path).unwrap();
        for pid in 1..=1024 { assert!(persist_event(&mut db,&test_event(pid,"load-test")).unwrap()); }
        drop(db); // Re-open as a fresh process would.
        let mut delivered=0;
        loop {
            let batch=read_batch(&path).unwrap();
            if batch.is_empty() { break; }
            assert!(batch.len()<=BATCH_SIZE);
            delivered+=batch.len();
            let ids:Vec<_>=batch.iter().map(|record|record.id).collect();
            acknowledge_batch(&path,&ids).unwrap();
        }
        assert_eq!(delivered,1024);
        cleanup_spool(&path);
    }
    #[test]
    fn sqlite_spool_enforces_capacity_without_overwriting_pending_events() {
        let path=test_path("capacity"); cleanup_spool(&path);
        let mut db=open_spool(&path).unwrap();
        assert!(persist_event_with_limit(&mut db,&test_event(1,"one"),1).unwrap());
        assert!(!persist_event_with_limit(&mut db,&test_event(2,"two"),1).unwrap());
        assert_eq!(read_batch(&path).unwrap().len(),1);
        cleanup_spool(&path);
    }
    #[test]
    fn sqlite_spool_reports_disk_full_and_recovers_when_space_returns() {
        let path=test_path("full"); cleanup_spool(&path);
        let mut db=open_spool(&path).unwrap();
        let page_count:i64=db.query_row("PRAGMA page_count",[],|row|row.get(0)).unwrap();
        db.pragma_update(None,"max_page_count",page_count).unwrap();
        let large=test_event(1,&"x".repeat(64*1024));
        assert!(persist_event(&mut db,&large).is_err());
        db.pragma_update(None,"max_page_count",2_147_483_646_i64).unwrap();
        assert!(persist_event(&mut db,&test_event(2,"recovered")).unwrap());
        assert_eq!(read_batch(&path).unwrap().len(),1);
        cleanup_spool(&path);
    }
}
