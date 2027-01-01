# Install the AEGIS agent with systemd

This is an example for a Linux host that you administer. The agent requires permission to load and attach the eBPF tracepoint program. The sample unit runs as root for compatibility; review and reduce privileges to the capabilities supported by your kernel and distribution before production use.

1. Build the userspace agent and eBPF object using the root README build steps.
2. Install the binaries and object in stable locations:

```bash
sudo install -D -m 0755 target/release/aegis-agent /usr/local/bin/aegis-agent
sudo install -D -m 0644 target/bpfel-unknown-none/release/aegis-ebpf /opt/aegis/ebpf/aegis-ebpf
sudo install -d -m 0750 /etc/aegis
```

3. Copy `aegis-agent.env.example` to `/etc/aegis/aegis-agent.env`, edit the API URL and token, and restrict access:

```bash
sudo install -m 0600 deploy/systemd/aegis-agent.env.example /etc/aegis/aegis-agent.env
sudoedit /etc/aegis/aegis-agent.env
```

4. Install and start the unit:

```bash
sudo install -m 0644 deploy/systemd/aegis-agent.service.example /etc/systemd/system/aegis-agent.service
sudo systemctl daemon-reload
sudo systemctl enable --now aegis-agent
sudo systemctl status aegis-agent
sudo journalctl -u aegis-agent -f
```

The agent is observe-only. It does not block or terminate processes. Events are persisted to a local SQLite spool at `/var/lib/aegis-bpf/spool.sqlite3` by default and retained until the API acknowledges delivery. Protect this directory and include it in host backup/monitoring policy. A full 100,000-event spool stops accepting additional events; monitor logs and disk capacity. The in-memory handoff queue can still overflow under extreme load, so this is not a lossless capture guarantee.
