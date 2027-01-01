# AEGIS-BPF

**Rust-first Linux runtime telemetry, built from the kernel up.**\n\n[![CI](https://github.com/hunterkritik-byte/aegis-bpf/actions/workflows/ci.yml/badge.svg)](https://github.com/hunterkritik-byte/aegis-bpf/actions/workflows/ci.yml) [![License: Apache-2.0](https://img.shields.io/badge/License-Apache--2.0-blue.svg)](LICENSE)

AEGIS-BPF is an open-source, observe-only Linux runtime sensor and event console. A Rust eBPF program observes process execution, an Aya userspace agent forwards versioned events, a Rust API validates and exposes them, and a Next.js console displays the real API data.

> **Project maturity:** early development / preview. The current release is suitable for controlled testing on Linux hosts you administer. It is not a hardened endpoint security product. It does not block processes or prevent attacks. Events are persisted in PostgreSQL and queued in a local SQLite spool, but delivery and host capture are not guaranteed under disk exhaustion, queue saturation, network failure or host-level loss.

[Live console](https://aegis-bpf-console.onrender.com) · [API health](https://aegis-bpf-api-preview.onrender.com/healthz) · [API status](https://aegis-bpf-api-preview.onrender.com/api/v1/status)\n\n[Source code](https://github.com/hunterkritik-byte/aegis-bpf) · [Issues](https://github.com/hunterkritik-byte/aegis-bpf/issues) · [Security policy](SECURITY.md)

## What works today

| Component | Current behavior |
| --- | --- |
| eBPF sensor | Rust `aya-ebpf` tracepoint program for `sched_process_exec` |
| Event ABI | Versioned fixed-size event with PID, UID, GID, kernel timestamp and command |
| Userspace agent | Aya ring-buffer reader, durable SQLite spool, acknowledged JSON batch delivery |
| HTTP API | Health/readiness, authenticated event ingestion and authenticated status/event reads backed by PostgreSQL |
| Web console | Password-protected console with signed 8-hour sessions and server-side authenticated API proxy |
| Operating mode | Observe only; no blocking or automatic remediation |

The API persists events in PostgreSQL. The agent writes events to a local SQLite spool before delivery and removes them only after a successful API response. Delivery is at-least-once: if the API commits a batch but the acknowledgement is lost, the agent can resend it and duplicate records may appear. The spool is capped at 100,000 pending events; monitor its disk usage and logs. The kernel ring buffer and in-memory handoff channel can still overflow under load, so this is not a lossless capture guarantee.

## Architecture

```text
Linux kernel
  sched_process_exec tracepoint
          |
          v
Rust eBPF sensor (aya-ebpf)
          |
          v
BPF ring buffer
          |
          v
Rust agent (Aya)
  decode -> bounded queue -> HTTP batch
          |
          v
Rust API (Axum)
  validate -> bounded recent-event buffer
          |
          v
Next.js console
  status + real process events
```

The shared event ABI is defined in `crates/aegis-common`. Its current version is 1 and its layout is 40 bytes. Changes to field order, alignment, or meaning require an ABI version change and coordinated updates to the eBPF program and agent.

## Requirements

### Build environment

- Linux development host recommended.
- Linux kernel with BPF and tracepoint support. Linux 6.1+ is the project's target baseline; actual kernel configuration and permissions still matter.
- Rust stable for userspace crates.
- Rust nightly with `rust-src` for the eBPF target.
- `bpf-linker`.
- For the web console: Node.js 22 and npm.

### Runtime permissions

Loading eBPF programs generally requires elevated privileges or appropriately delegated capabilities, plus a kernel configured for BPF. Run the agent only on machines you own or are explicitly authorized to monitor. The sensor observes process execution metadata; treat the resulting events as operationally sensitive.

## Quick start

### 1. Get the source

```bash
git clone https://github.com/hunterkritik-byte/aegis-bpf.git
cd aegis-bpf
```

### 2. Install build tools

```bash
rustup toolchain install stable
rustup toolchain install nightly --component rust-src
rustup target add bpfel-unknown-none --toolchain nightly
cargo install bpf-linker --locked
```

### 3. Build

```bash
cargo fmt --all -- --check
cargo clippy --workspace --exclude aegis-ebpf --all-targets -- -D warnings
cargo test --workspace --exclude aegis-ebpf
cargo build --workspace --exclude aegis-ebpf --release
cargo +nightly build -Z build-std=core -p aegis-ebpf --release --target bpfel-unknown-none
```

The eBPF object is generated at:

`target/bpfel-unknown-none/release/aegis-ebpf`

### 4. Start the API

Set a database connection string, separate long private ingestion and read tokens, and an event-retention window. Do not commit secrets to Git or expose them in browser-side configuration.

```bash
export AEGIS_INGEST_TOKEN="$(openssl rand -hex 32)"
export PORT=8080
cargo run --release -p aegis-api
```

In another terminal, confirm the API is ready:

```bash
curl --fail http://127.0.0.1:8080/healthz
curl --fail http://127.0.0.1:8080/readyz
curl --fail http://127.0.0.1:8080/api/v1/status
```

### 5. Start the agent

Use the same ingestion token as the API. The agent persists pending events to `/var/lib/aegis-bpf/spool.sqlite3` by default; override this with `AEGIS_SPOOL_PATH` if needed. Ensure the directory is writable by the agent and included in your host backup policy:

```bash
export AEGIS_API_URL=http://127.0.0.1:8080
export AEGIS_INGEST_TOKEN='paste-the-same-private-token-here'
export AEGIS_BPF_OBJECT="$PWD/target/bpfel-unknown-none/release/aegis-ebpf"
cargo build --release -p aegis-agent
sudo --preserve-env=AEGIS_API_URL,AEGIS_INGEST_TOKEN,AEGIS_BPF_OBJECT \
  ./target/release/aegis-agent
```

The agent should log that observe mode is active and identify the API destination. Run ordinary commands in another terminal, then inspect:

```bash
curl --fail http://127.0.0.1:8080/api/v1/status
curl --fail http://127.0.0.1:8080/api/v1/events
```

If using `sudo cargo` is undesirable, build the agent first and run the compiled binary with the required privileges. Keep the environment token private.

### 6. Start the web console

```bash
cd web
npm install
AEGIS_API_ORIGIN=http://127.0.0.1:8080 npm run dev
```

Open `http://localhost:3000`. The browser calls the Next.js same-origin `/api/v1/*` routes, and the Next.js server proxies those requests to `AEGIS_API_ORIGIN` using `AEGIS_READ_TOKEN`. The browser never receives the API read or ingestion token. Configure `AEGIS_CONSOLE_PASSWORD` and a separate random `AEGIS_CONSOLE_SESSION_SECRET` (at least 32 characters); users must sign in at `/login`. Sessions expire after eight hours.

For a production web build:

```bash
npm run build
npm run start
```

Set `AEGIS_API_ORIGIN` in the web host's server-side environment before building/deploying. Use the API's public HTTPS origin.

## Configuration reference

| Variable | Used by | Default | Meaning |
| --- | --- | --- | --- |
| `PORT` | API | `8080` | HTTP listen port |
| `DATABASE_URL` | API | required | PostgreSQL connection string for durable event storage |\n| `AEGIS_INGEST_TOKEN` | API + agent | required | Shared bearer token for event ingestion |\n| `AEGIS_READ_TOKEN` | API + Next.js server | required | Separate bearer token for status/event reads |\n| `AEGIS_EVENT_RETENTION_DAYS` | API | `30` | PostgreSQL event retention window (1–3650 days) |\n| `AEGIS_SPOOL_PATH` | Agent | `/var/lib/aegis-bpf/spool.sqlite3` | Local SQLite durable delivery spool |
| `AEGIS_API_URL` | Agent | `http://127.0.0.1:8080` | API base URL |
| `AEGIS_BPF_OBJECT` | Agent | local release object path | Compiled eBPF object file |
| `AEGIS_API_ORIGIN` | Next.js server | `http://127.0.0.1:8080` | API origin used by the authenticated server-side proxy |\n| `AEGIS_CONSOLE_PASSWORD` | Next.js server | required | Password for console sign-in |\n| `AEGIS_CONSOLE_SESSION_SECRET` | Next.js server | required | HMAC signing secret for 8-hour sessions (32+ characters) |

Both API tokens are mandatory and must be distinct, long random values. The API rejects unauthenticated ingestion and read requests. The Next.js proxy injects the read token server-side after the console session is validated. Use TLS between the agent and API whenever traffic crosses an untrusted network. Never put secrets in `NEXT_PUBLIC_*` variables or client-side code.

## HTTP API

`GET /api/v1/status` and `GET /api/v1/events` require `Authorization: Bearer <AEGIS_READ_TOKEN>`. `POST /api/v1/events` requires the separate `AEGIS_INGEST_TOKEN`. Health and readiness endpoints remain unauthenticated for platform probes.

### `GET /healthz`

Liveness response:

```json
{"status":"ok","service":"aegis-bpf-api","api":"v1"}
```

### `GET /readyz`

Returns `ready` when the HTTP service is accepting requests.

### `GET /api/v1/status`

Returns observe-mode state, buffered event count, telemetry freshness and the receive time of the most recent event.

### `GET /api/v1/events`

Returns up to 100 persisted events, newest first.

### `POST /api/v1/events`

Accepts a JSON array of 1–256 process execution events. When configured, the API requires:

```http
Authorization: Bearer <AEGIS_INGEST_TOKEN>
Content-Type: application/json
```

Example body:

```json
[
  {
    "abi_version": 1,
    "kind": 1,
    "pid": 1234,
    "uid": 1000,
    "gid": 1000,
    "timestamp_ns": 123456789,
    "comm": "example"
  }
]
```

The kernel timestamp is monotonic time from the host and is not a wall-clock timestamp. The API's `received_at` field is Unix time in seconds.

## Deployment

### Render API

The repository includes `render.yaml` and `Dockerfile.api` for an API web service. In Render:

1. Create a new Blueprint deployment from this repository.
2. Confirm the `aegis-bpf-api` service and Dockerfile path.
3. Add `AEGIS_INGEST_TOKEN` as a secret environment variable.
4. Deploy and check `https://<your-api-host>/healthz`.
5. Set the same token on each agent that should submit events.

**Important:** Render's ephemeral filesystem is not used for API event retention; PostgreSQL is the system of record. Configure database backups, monitor storage and retention, and protect the read token and console password. Do not treat this early preview as a compliance archive or a fully hardened production evidence store.

### Linux service management\n\nFor a systemd-based Linux host, see [the agent service installation guide](deploy/systemd/README.md). It includes a unit file and protected environment-file example.\n\n### Web hosting

Deploy the `web` directory as a Next.js application. Configure the server-side environment variable:

```text
AEGIS_API_ORIGIN=https://<your-api-host>
```

Configure `AEGIS_READ_TOKEN`, `AEGIS_CONSOLE_PASSWORD` and `AEGIS_CONSOLE_SESSION_SECRET` as private server-side variables. The web application does not need the ingestion token. Visit `/login` and confirm authenticated status/event reads work.

### Google Cloud Run

The API container can be deployed to Cloud Run from the repository's `Dockerfile.api` using a Google Cloud project you control. Configure `PORT` through the platform default and set `AEGIS_INGEST_TOKEN` as a Secret Manager-backed environment variable. Restrict ingress and read access according to your environment. Cloud Run's local filesystem is not a durable database; use managed persistent storage before relying on retained event history.

## Troubleshooting

| Symptom | Checks |
| --- | --- |
| Agent cannot load the object | Confirm `AEGIS_BPF_OBJECT` points to the compiled eBPF file and that the file exists. |
| Permission denied loading eBPF | Check kernel BPF configuration, privileges/capabilities and host security policy. |
| API returns 401 on ingestion | Confirm API and agent use the exact same ingestion token. |\n| API returns 401 on reads | Confirm the Next.js server's `AEGIS_READ_TOKEN` matches the API's read token. |\n| Console shows 503 on login | Set `AEGIS_CONSOLE_PASSWORD` and a 32+ character `AEGIS_CONSOLE_SESSION_SECRET`. |
| API returns 422 | Confirm ABI version 1, event kind 1, nonzero PID and a non-empty command name. |
| Console says API unavailable | Check API health and the web server's `AEGIS_API_ORIGIN`. |
| Console says waiting for events | Confirm the agent is running, attached to the tracepoint and targeting the correct API. |
| Agent backlog grows | Check API reachability, token configuration, spool disk space and agent logs. |\n| Duplicate events appear | Delivery is at-least-once; a lost acknowledgement can cause a retry after the database commit. |

## Development and CI

GitHub Actions validates:

- Rust formatting, Clippy and userspace tests on x86_64.
- Userspace cross-compilation checks for x86_64 and aarch64.
- Rust eBPF compilation with nightly `build-std`.
- Next.js production build.

Useful commands:

```bash
make fmt
make lint
make test
make build
```

The eBPF target is built separately with nightly as shown in the build section.

## Security and privacy

- Run only on hosts you administer or are authorized to monitor.
- Process names and identifiers can be sensitive operational data.
- Use strong ingestion tokens and TLS on untrusted networks.
- Restrict read access to the API; read endpoints are currently public unless protected by deployment/network controls.
- Do not treat this preview as a prevention product or durable audit log.
- Report vulnerabilities privately using the process in [SECURITY.md](SECURITY.md).

## Roadmap

- Durable agent spool and delivery acknowledgements.
- Persistent API event storage with retention controls.
- Authentication and authorization for console/API readers.
- Event schema evolution and compatibility tests.
- Container and process lineage context.
- Explainable detection rules with evidence.
- Deployment hardening, operational metrics and load testing.

## License

Apache-2.0. See [LICENSE](LICENSE).
