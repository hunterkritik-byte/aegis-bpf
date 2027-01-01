# AEGIS-BPF

AEGIS-BPF is an open-source Linux runtime telemetry foundation written in Rust. The initial sensor observes process execution through the `sched_process_exec` tracepoint, sends versioned events through an eBPF ring buffer, and forwards them from the Aya userspace agent to a Rust HTTP API.

## Current scope

- Rust-only eBPF program using `aya-ebpf`; no C sensor or Clang build.
- Process execution events: PID, UID, GID, kernel monotonic timestamp, and command name.
- Versioned 40-byte event ABI shared between kernel and userspace.
- Bounded userspace retry queue and batched HTTP delivery.
- API validation, optional bearer-token protection for ingestion, and a bounded recent-event buffer.
- Web console reads live API status and events. It does not generate synthetic security metrics.
- Observe-only: no blocking, killing, policy enforcement, or automatic remediation.

The API currently keeps its recent-event buffer in process memory. Events already accepted by the API are lost when the API restarts; durable database storage and persistent agent spooling remain production-hardening work.

## Requirements

- Linux 6.1+ recommended.
- Rust stable for userspace; nightly plus `rust-src` for the eBPF target.
- `bpf-linker` for linking the eBPF object.
- Kernel BPF support and sufficient privileges to load tracepoint programs.

## Build

```bash
rustup toolchain install stable
rustup toolchain install nightly --component rust-src
cargo install bpf-linker --locked

cargo build --workspace
cargo +nightly build -Z build-std=core -p aegis-ebpf --release --target bpfel-unknown-none
```

The eBPF object is written to `target/bpfel-unknown-none/release/aegis-ebpf`.

## Run

Start the API:

```bash
PORT=8080 AEGIS_INGEST_TOKEN='replace-with-a-long-random-token' cargo run -p aegis-api
```

Start the agent as a privileged user on a supported Linux host:

```bash
AEGIS_API_URL=http://127.0.0.1:8080 \
AEGIS_INGEST_TOKEN='replace-with-a-long-random-token' \
AEGIS_BPF_OBJECT=target/bpfel-unknown-none/release/aegis-ebpf \
cargo run -p aegis-agent
```

The token must match on the agent and API. If no token is configured on the API, ingestion is unauthenticated; set a token for any network-accessible deployment.

## API

- `GET /healthz` — liveness.
- `GET /readyz` — readiness.
- `GET /api/v1/status` — telemetry state and buffered-event count.
- `GET /api/v1/events` — up to 100 most recent events.
- `POST /api/v1/events` — ingest a JSON array of up to 256 process events.

Example web environment:

```bash
AEGIS_API_ORIGIN=https://your-api-service.example
```

Set `AEGIS_API_ORIGIN` on the Next.js hosting service so its rewrite proxies `/api/v1/*` to the API service. Do not expose the ingestion token in the browser; it belongs only on the API and agent.

## Validation

GitHub Actions checks the Rust userspace workspace on x86_64 and aarch64, builds the eBPF target with nightly `build-std`, and builds the Next.js web console.
