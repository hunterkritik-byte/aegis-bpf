use anyhow::{Context, Result};
use aya::{maps::RingBuf, programs::TracePoint, Ebpf};
use serde::Serialize;
use std::{collections::VecDeque, convert::TryInto, path::PathBuf, time::Duration};

const EVENT_SIZE: usize = 40;
const ABI_VERSION: u16 = 1;
const KIND_PROCESS_EXEC: u8 = 1;
const QUEUE_CAPACITY: usize = 4_096;
const BATCH_SIZE: usize = 128;

#[derive(Serialize)]
struct ProcessExecEvent {
    abi_version: u16,
    kind: u8,
    pid: u32,
    uid: u32,
    gid: u32,
    timestamp_ns: u64,
    comm: String,
}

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
    if pid == 0 || comm.is_empty() {
        return Ok(None);
    }
    Ok(Some(ProcessExecEvent {
        abi_version,
        kind,
        pid,
        uid,
        gid,
        timestamp_ns,
        comm,
    }))
}

#[tokio::main]
async fn main() -> Result<()> {
    env_logger::init();
    let path = std::env::var_os("AEGIS_BPF_OBJECT")
        .map(PathBuf::from)
        .unwrap_or_else(|| "target/bpfel-unknown-none/release/aegis-ebpf".into());
    let api_url = std::env::var("AEGIS_API_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:8080".into());
    let token = std::env::var("AEGIS_INGEST_TOKEN").ok();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()?;

    let mut bpf = Ebpf::load_file(&path)
        .with_context(|| format!("loading eBPF object {}", path.display()))?;
    let program: &mut TracePoint = bpf
        .program_mut("aegis_sched_process_exec")
        .context("missing tracepoint program")?
        .try_into()
        .context("wrong eBPF program type")?;
    program.load()?;
    program.attach("sched", "sched_process_exec")?;
    let map = bpf.take_map("EVENTS").context("missing EVENTS ring buffer")?;
    let mut ring = RingBuf::try_from(map)?;
    let mut pending = VecDeque::with_capacity(QUEUE_CAPACITY);
    let mut dropped = 0_u64;
    log::info!("observe mode active; forwarding events to {api_url}");

    loop {
        while let Some(item) = ring.next() {
            if let Some(event) = decode_event(item.as_ref())? {
                if pending.len() == QUEUE_CAPACITY {
                    pending.pop_front();
                    dropped += 1;
                }
                pending.push_back(event);
            }
        }

        if !pending.is_empty() {
            let batch: Vec<_> = pending.iter().take(BATCH_SIZE).cloned().collect();
            let mut request = client
                .post(format!("{api_url}/api/v1/events"))
                .json(&batch);
            if let Some(value) = &token {
                request = request.bearer_auth(value);
            }
            match request.send().await {
                Ok(response) if response.status().is_success() => {
                    for _ in 0..batch.len() {
                        pending.pop_front();
                    }
                    log::debug!("forwarded {} events; queue={} dropped={dropped}", batch.len(), pending.len());
                }
                Ok(response) => {
                    log::warn!("event API returned {}; retaining batch", response.status());
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                Err(error) => {
                    log::warn!("event delivery failed; retaining batch: {error}");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        } else {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}
