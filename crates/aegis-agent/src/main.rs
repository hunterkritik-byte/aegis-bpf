use anyhow::{Context, Result};
use aya::{maps::RingBuf, programs::TracePoint, Ebpf};
use serde::Serialize;
use std::{convert::TryInto, path::PathBuf, time::Duration};
use tokio::sync::mpsc;

const EVENT_SIZE: usize = 40;
const ABI_VERSION: u16 = 1;
const KIND_PROCESS_EXEC: u8 = 1;
const QUEUE_CAPACITY: usize = 4_096;
const BATCH_SIZE: usize = 128;

#[derive(Clone, Debug, Serialize)]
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
    Ok(Some(ProcessExecEvent { abi_version, kind, pid, uid, gid, timestamp_ns, comm }))
}

async fn forward_events(
    mut receiver: mpsc::Receiver<ProcessExecEvent>,
    api_url: String,
    token: Option<String>,
) {
    let client = match reqwest::Client::builder().timeout(Duration::from_secs(5)).build() {
        Ok(client) => client,
        Err(error) => {
            log::error!("cannot create HTTP client: {error}");
            return;
        }
    };

    while let Some(first) = receiver.recv().await {
        let mut batch = Vec::with_capacity(BATCH_SIZE);
        batch.push(first);
        while batch.len() < BATCH_SIZE {
            match receiver.try_recv() {
                Ok(event) => batch.push(event),
                Err(_) => break,
            }
        }

        let mut backoff = Duration::from_secs(1);
        loop {
            let mut request = client
                .post(format!("{api_url}/api/v1/events"))
                .json(&batch);
            if let Some(value) = &token {
                request = request.bearer_auth(value);
            }
            match request.send().await {
                Ok(response) if response.status().is_success() => {
                    log::debug!("forwarded {} process events", batch.len());
                    break;
                }
                Ok(response) if response.status().is_client_error() => {
                    log::error!(
                        "event API rejected batch with {}; dropping this batch",
                        response.status()
                    );
                    break;
                }
                Ok(response) => {
                    log::warn!("event API returned {}; retrying batch", response.status());
                }
                Err(error) => {
                    log::warn!("event delivery failed; retrying batch: {error}");
                }
            }
            tokio::time::sleep(backoff).await;
            backoff = (backoff * 2).min(Duration::from_secs(30));
        }
    }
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
    let (sender, receiver) = mpsc::channel(QUEUE_CAPACITY);
    tokio::spawn(forward_events(receiver, api_url.clone(), token));
    log::info!("observe mode active; forwarding events to {api_url}");

    let mut dropped = 0_u64;
    loop {
        let mut received = 0_u32;
        while let Some(item) = ring.next() {
            received += 1;
            if let Some(event) = decode_event(item.as_ref())? {
                if sender.try_send(event).is_err() {
                    dropped += 1;
                }
            }
        }
        if dropped > 0 && received > 0 {
            log::warn!("agent queue full; dropped {dropped} events since startup");
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_v1_process_event() {
        let mut bytes = [0_u8; EVENT_SIZE];
        bytes[0..2].copy_from_slice(&ABI_VERSION.to_ne_bytes());
        bytes[2] = KIND_PROCESS_EXEC;
        bytes[4..8].copy_from_slice(&42_u32.to_ne_bytes());
        bytes[8..12].copy_from_slice(&1000_u32.to_ne_bytes());
        bytes[12..16].copy_from_slice(&1001_u32.to_ne_bytes());
        bytes[16..24].copy_from_slice(&987654_u64.to_ne_bytes());
        bytes[24..29].copy_from_slice(b"bash\0");

        let event = decode_event(&bytes).unwrap().unwrap();
        assert_eq!(event.pid, 42);
        assert_eq!(event.uid, 1000);
        assert_eq!(event.gid, 1001);
        assert_eq!(event.timestamp_ns, 987654);
        assert_eq!(event.comm, "bash");
    }

    #[test]
    fn rejects_wrong_size_and_unknown_abi() {
        assert!(decode_event(&[0; 8]).unwrap().is_none());
        let mut bytes = [0_u8; EVENT_SIZE];
        bytes[0..2].copy_from_slice(&99_u16.to_ne_bytes());
        assert!(decode_event(&bytes).unwrap().is_none());
    }
}
