# Google Cloud Run deployment

The API can run as a container on Cloud Run. This is a control-plane/API deployment only; the eBPF agent must run on a Linux host where it can load the sensor. Cloud Run is not the place to run the host eBPF sensor.

## Build and deploy

From the repository root, with the Google Cloud CLI authenticated and a project selected:

```bash
gcloud config set project YOUR_PROJECT_ID
gcloud services enable run.googleapis.com cloudbuild.googleapis.com secretmanager.googleapis.com

openssl rand -hex 32 | tr -d '\n' > /tmp/aegis-ingest-token
gcloud secrets create aegis-ingest-token --data-file=/tmp/aegis-ingest-token
rm -f /tmp/aegis-ingest-token

gcloud run deploy aegis-bpf-api \
  --source . \
  --dockerfile Dockerfile.api \
  --region YOUR_REGION \
  --allow-unauthenticated \
  --set-secrets AEGIS_INGEST_TOKEN=aegis-ingest-token:latest
```

The API currently has public read endpoints and protects ingestion only when the token is configured. If public reads are not appropriate, put the service behind an authenticated gateway or restrict ingress before using it with sensitive telemetry.

## Important limitations

- The API stores events in process memory. Instance replacement or restart clears the event window.
- Cloud Run's writable filesystem is not a durable event store.
- Configure persistent storage and reader authentication before using this service for production evidence or sensitive fleet monitoring.
- Do not put the ingestion token in the browser or web application's public environment.
