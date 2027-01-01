#!/usr/bin/env bash
set -euo pipefail

API_ORIGIN="${API_ORIGIN:-http://127.0.0.1:8080}"
TOKEN="${AEGIS_INGEST_TOKEN:-}"

echo "Checking AEGIS API at ${API_ORIGIN}"
curl --fail --silent --show-error "${API_ORIGIN}/healthz"
echo
curl --fail --silent --show-error "${API_ORIGIN}/readyz"
echo
curl --fail --silent --show-error "${API_ORIGIN}/api/v1/status"
echo

if [[ -n "${TOKEN}" ]]; then
  echo "Submitting one synthetic smoke-test event to the selected API."
  curl --fail --silent --show-error \
    -H "Authorization: Bearer ${TOKEN}" \
    -H "Content-Type: application/json" \
    -d '[{"abi_version":1,"kind":1,"pid":424242,"uid":1000,"gid":1000,"timestamp_ns":1,"comm":"aegis-smoke"}]' \
    "${API_ORIGIN}/api/v1/events"
  echo
  curl --fail --silent --show-error "${API_ORIGIN}/api/v1/events"
  echo
else
  echo "Skipping ingestion smoke test: set AEGIS_INGEST_TOKEN to test authenticated ingestion."
fi
