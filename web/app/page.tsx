"use client";

import { useEffect, useState } from "react";

type Status = {
  status: string;
  service: string;
  api: string;
  mode: string;
  telemetry: "receiving" | "waiting";
  events_buffered: number;
  last_event_at: number | null;
};
type Event = {
  received_at: number;
  event: { pid: number; uid: number; gid: number; timestamp_ns: number; comm: string };
};

export default function Home() {
  const [status, setStatus] = useState<Status | null>(null);
  const [events, setEvents] = useState<Event[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [lastUpdated, setLastUpdated] = useState<number | null>(null);

  useEffect(() => {
    let active = true;
    const refresh = async () => {
      try {
        const [statusResponse, eventsResponse] = await Promise.all([
          fetch("/api/v1/status", { cache: "no-store" }),
          fetch("/api/v1/events", { cache: "no-store" }),
        ]);
        if (!statusResponse.ok || !eventsResponse.ok) throw new Error("The AEGIS API returned an unsuccessful response.");
        const [nextStatus, nextEvents] = await Promise.all([
          statusResponse.json() as Promise<Status>,
          eventsResponse.json() as Promise<Event[]>,
        ]);
        if (active) {
          setStatus(nextStatus);
          setEvents(nextEvents);
          setError(null);
          setLastUpdated(Date.now());
        }
      } catch (cause) {
        if (active) setError(cause instanceof Error ? cause.message : "API unavailable");
      }
    };
    void refresh();
    const timer = window.setInterval(() => void refresh(), 5_000);
    return () => { active = false; window.clearInterval(timer); };
  }, []);

  const time = (seconds: number) => new Date(seconds * 1_000).toLocaleTimeString();

  return (
    <main>
      <nav>
        <a className="logo" href="#">◈ AEGIS<span> / BPF</span></a>
        <div><a href="#platform">Platform</a><a href="#telemetry">Telemetry</a><a href="#architecture">Architecture</a><a href="https://github.com/hunterkritik-byte/aegis-bpf">GitHub ↗</a></div>
        <div className="nav-actions"><a className="navbutton" href="https://github.com/hunterkritik-byte/aegis-bpf">Explore source ↗</a><a className="navbutton" href="/api/auth/logout">Sign out</a></div>
      </nav>
      <section className="hero">
        <div>
          <label><i/> OPEN-SOURCE LINUX RUNTIME SECURITY</label>
          <h1>Runtime security.<br/><em>From the kernel up.</em></h1>
          <p>Kernel-level process telemetry for Linux workloads. Built in Rust, powered by eBPF, and surfaced through a live event pipeline.</p>
          <a className="primary" href="#telemetry">Open live console ↓</a>
          <small>LINUX 6.1+　·　x86_64 + AARCH64　·　PURE RUST eBPF</small>
        </div>
        <aside>
          <div className="hud">AEGIS / TELEMETRY PLANE <b>● {status?.telemetry === "receiving" ? "LIVE EVENTS" : "OBSERVE MODE"}</b></div>
          <div className="rings">
            <div className="center">◈<strong>AEGIS</strong><small>KERNEL SENSOR</small></div>
            <div className="node n1">01 / SOURCE<strong>Linux kernel</strong><small>Tracepoints · eBPF</small></div>
            <div className="node n2">02 / STREAM<strong>Event pipeline</strong><small>Ring buffer · HTTP API</small></div>
            <div className="node n3">03 / CONSOLE<strong>Live telemetry</strong><small>Observed process events</small></div>
          </div>
          <div className="hud bottom">OBSERVE → INGEST → INSPECT <span>NO ENFORCEMENT</span></div>
        </aside>
      </section>
      <div className="strip"><span>ENGINEERED FOR LINUX</span><b>RUST-FIRST</b><b>AYA eBPF</b><b>LIVE EVENT API</b><b>OBSERVE MODE</b></div>

      <section id="telemetry" className="section telemetry">
        <label>01 — LIVE TELEMETRY</label>
        <h2>Signals from the<br/><em>running system.</em></h2>
        <p className="intro">This console displays events received by the AEGIS API. It does not generate sample activity or synthetic security scores.</p>
        <div className="telemetry-grid">
          <article className="telemetry-card"><small>API CONNECTION</small>
            <strong className={error ? "state-down" : status?.telemetry === "receiving" ? "state-live" : "state-wait"}>{error ? "UNAVAILABLE" : status?.telemetry === "receiving" ? "RECEIVING" : status ? "WAITING FOR EVENTS" : "CONNECTING"}</strong>
            <p>{error ?? (status ? "Connected to the AEGIS event API." : "Checking API health…")}</p>
          </article>
          <article className="telemetry-card"><small>BUFFERED EVENTS</small><strong>{status?.events_buffered ?? "—"}</strong><p>Most recent events held by the API</p></article>
          <article className="telemetry-card"><small>LAST API UPDATE</small><strong>{lastUpdated ? time(Math.floor(lastUpdated / 1_000)) : "—"}</strong><p>Console refreshes every five seconds</p></article>
        </div>
        <div className="event-panel">
          <div className="event-heading"><b>PROCESS EXECUTION EVENTS</b><span>{events.length} returned · newest first</span></div>
          {events.length === 0 ? (
            <div className="empty-events">{error ? "Unable to load events. Check the API deployment and AEGIS_API_ORIGIN." : "No process events have reached the API yet. Start the Linux AEGIS agent to stream kernel events."}</div>
          ) : (
            <div className="event-table-wrap"><table><thead><tr><th>RECEIVED</th><th>PROCESS</th><th>PID</th><th>UID</th><th>GID</th></tr></thead>
              <tbody>{events.map((item, index) => <tr key={item.event.timestamp_ns + "-" + item.event.pid + "-" + index}>
                <td>{time(item.received_at)}</td><td className="process-name">{item.event.comm}</td><td>{item.event.pid}</td><td>{item.event.uid}</td><td>{item.event.gid}</td>
              </tr>)}</tbody></table></div>
          )}
        </div>
      </section>

      <section id="platform" className="section">
        <label>02 — PLATFORM</label><h2>Visibility where<br/><em>it matters most.</em></h2>
        <p className="intro">AEGIS starts at the kernel boundary and builds a trustworthy view of runtime behavior. Capabilities are designed around explicit scope, bounded overhead and inspectable evidence.</p>
        <div className="features">
          <article><small>01</small><h3>Kernel-native telemetry</h3><p>Observe process execution at the Linux kernel boundary with Rust-only eBPF sensors.</p></article>
          <article><small>02</small><h3>Container context</h3><p>Build toward workload identity using namespaces, cgroups and process lineage.</p></article>
          <article><small>03</small><h3>Explainable detection</h3><p>Turn runtime signals into auditable findings with evidence and policy rationale.</p></article>
        </div>
      </section>
      <section id="architecture" className="architecture">
        <div><label>03 — ARCHITECTURE</label><h2>One language.<br/><em>Two execution planes.</em></h2><p>Rust in kernel and userspace. Aya provides the eBPF toolchain and loader; a versioned event ABI keeps the boundary explicit.</p></div>
        <div className="layers">
          <article><small>KERNEL SPACE</small><b>aya-ebpf sensor</b><span>Tracepoints · event capture</span></article><div>RING BUFFER ↓</div>
          <article><small>USER SPACE</small><b>aya agent</b><span>Decode · bounded retry queue · HTTP forwarding</span></article><div>EVENT API ↓</div>
          <article><small>CONTROL PLANE</small><b>Rust API + web</b><span>Live status · process event stream</span></article>
        </div>
      </section>
      <section className="section status">
        <label>04 — PROJECT STATUS</label><h2>Built in the open.<br/><em>Evidence over estimates.</em></h2>
        <p>The API exposes real events received from the Linux agent. When no agent is connected, the console says so rather than displaying fabricated metrics. Events are persisted in PostgreSQL, the Linux agent keeps an acknowledged local SQLite spool, and console/API reads require authentication. Production readiness still depends on host validation, access operations and retention policy.</p>
        <div className="facts"><span>Kernel baseline <b>Linux 6.1+</b></span><span>Architectures <b>x86_64 · aarch64</b></span><span>Telemetry <b>{status?.telemetry ?? "Unknown"}</b></span><span>Enforcement <b>Not enabled</b></span></div>
      </section>
      <footer>◈ AEGIS / BPF <span>OPEN SOURCE · BUILT WITH RUST</span><a href="https://github.com/hunterkritik-byte/aegis-bpf">SOURCE CODE ↗</a></footer>
    </main>
  );
}
