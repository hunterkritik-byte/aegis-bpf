# Security Policy

## Project status

AEGIS-BPF is an early-development, observe-only telemetry project. It is not a hardened endpoint security product and does not provide prevention or guaranteed evidence retention.

## Reporting a vulnerability

Please do not publish sensitive exploit details in a public issue before maintainers have had an opportunity to investigate.

Use GitHub's private vulnerability reporting for this repository when available. Otherwise, contact the repository owner privately through their GitHub profile. Include the affected component, tested commit/version, impact, and a concise reproduction in an authorized test environment.

Do not include real user data, credentials, access tokens, or other secrets in a report.

## Deployment security

- Deploy only to systems you own or are explicitly authorized to monitor.
- Treat process telemetry as sensitive operational data.
- Configure a strong `AEGIS_INGEST_TOKEN`; use TLS for remote ingestion.
- Restrict network access to API read endpoints. Reader authentication is not yet implemented in the preview.
- Do not rely on in-memory event buffers for durable audit or compliance records.
- AEGIS-BPF is observe-only and is not a replacement for endpoint protection, access control, or incident response.
