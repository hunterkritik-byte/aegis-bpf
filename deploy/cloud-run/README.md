# Google Cloud Run deployment

This guide deploys the **Rust HTTP API** to Cloud Run. The eBPF agent is not deployed to Cloud Run: it must run on a Linux host where it can load and attach the kernel tracepoint program.

## 1. Select a project and enable services

```bash
gcloud auth login
gcloud config set project YOUR_PROJECT_ID
gcloud services enable run.googleapis.com cloudbuild.googleapis.com secretmanager.googleapis.com
```

## 2. Create an ingestion secret

```bash
openssl rand -hex 32 | tr -d '\n' > /tmp/aegis-ingest-token
gcloud secrets create aegis-ingest-token --data-file=/tmp/aegis-ingest-token
rm -f /tmp/aegis-ingest-token
```

If the secret already exists, add a new version with `gcloud secrets versions add` instead of creating it again.

## 3. Build and deploy

From the repository root:

```bash
gcloud builds submit --config deploy/cloud-run/cloudbuild.yaml

gcloud run deploy aegis-bpf-api \
  --image gcr.io/$(gcloud config get-value project)/aegis-bpf-api:$(git rev-parse --short HEAD) \
  --region YOUR_REGION \
  --allow-unauthenticated \
  --set-secrets AEGIS_INGEST_TOKEN=aegis-ingest-token:latest
```

The API listens on the Cloud Run-provided `PORT`. After deployment, check the service URL:

```bash
curl --fail https://YOUR_SERVICE_URL/healthz
curl --fail https://YOUR_SERVICE_URL/api/v1/status
```

## 4. Configure the Linux agent

On the Linux host where the eBPF program is built and loaded, set:

```bash
export AEGIS_API_URL=https://YOUR_SERVICE_URL
export AEGIS_INGEST_TOKEN='the-same-secret-value'
```

Keep the token in a protected environment file or secret manager. Never put it in the web console or a `NEXT_PUBLIC_*` variable.

## Security and storage limitations

- `--allow-unauthenticated` makes the API's read endpoints publicly reachable. The ingestion endpoint still checks the bearer token because the secret is configured. If public reads are not acceptable, restrict ingress or place the service behind an authenticated gateway.
- The API currently stores its recent event window in process memory. Instance replacement or restart clears it.
- Cloud Run's local filesystem is not a durable event store.
- Do not use this preview as a compliance archive or production evidence store. Add persistent storage, retention controls and reader authentication before collecting sensitive fleet telemetry at scale.
