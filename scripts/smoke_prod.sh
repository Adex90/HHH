#!/usr/bin/env bash
set -euo pipefail

APP_DOMAIN="${1:-}"
API_DOMAIN="${2:-}"
SAMPLE_LEI="${3:-}"
SAMPLE_ENTRY_ID="${4:-}"

if [[ -z "$APP_DOMAIN" || -z "$API_DOMAIN" ]]; then
  echo "Uso: $0 <APP_DOMAIN> <API_DOMAIN> [SAMPLE_LEI] [SAMPLE_ENTRY_ID]" >&2
  exit 1
fi

FAILS=0
TMPDIR="$(mktemp -d)"
trap 'rm -rf "$TMPDIR"' EXIT

check_http() {
  local name="$1" method="$2" url="$3" expected="$4" body="${5:-}" check_hsts="${6:-0}"
  local hdr="${TMPDIR}/h.txt" out="${TMPDIR}/b.txt" code
  if [[ -n "$body" ]]; then
    code="$(curl -sS -D "$hdr" -o "$out" -w '%{http_code}' -X "$method" -H 'Content-Type: application/json' -d "$body" "$url" || echo 000)"
  else
    code="$(curl -sS -D "$hdr" -o "$out" -w '%{http_code}' -X "$method" "$url" || echo 000)"
  fi

  local ok=1 detail="HTTP ${code}"
  [[ "$code" == "$expected" ]] || ok=0
  if [[ "$check_hsts" == "1" ]]; then
    if grep -iq '^strict-transport-security:.*max-age=' "$hdr"; then
      detail="${detail}, HSTS=OK"
    else
      detail="${detail}, HSTS=MISSING"
      ok=0
    fi
  fi

  if [[ "$ok" == "1" ]]; then
    echo "[PASS] $name ($detail)"
  else
    echo "[FAIL] $name ($detail)"
    FAILS=$((FAILS + 1))
  fi
}

echo "=== Deontology Clearing Post-TLS Smoke Tests ==="
check_http "APP / responde 200 + HSTS" GET "https://${APP_DOMAIN}/" 200 "" 1
check_http "API /health responde 200" GET "https://${API_DOMAIN}/health" 200

LEDGER_BODY="$(curl -sS "https://${API_DOMAIN}/v1/ledger/verify" || true)"
if echo "$LEDGER_BODY" | grep -q '"valid":true'; then
  echo "[PASS] API /v1/ledger/verify valid=true"
else
  echo "[FAIL] API /v1/ledger/verify ($LEDGER_BODY)"
  FAILS=$((FAILS + 1))
fi

check_http "API /v1/chambers accesible" GET "https://${API_DOMAIN}/v1/chambers" 200
check_http "API /v1/schema accesible" GET "https://${API_DOMAIN}/v1/schema" 200
check_http "API admin bloqueado (POST /v1/entities -> 404)" POST "https://${API_DOMAIN}/v1/entities" 404 '{}'
check_http "API quarantine bloqueado (403)" POST "https://${API_DOMAIN}/v1/attestations?governance_quarantine=true" 403 '{}'
check_http "BFF /v1/contracts sin key bloqueado (401)" GET "https://${APP_DOMAIN}/api/backend/v1/contracts" 401

if [[ -n "$SAMPLE_LEI" ]]; then
  check_http "API /v1/status/${SAMPLE_LEI} accesible" GET "https://${API_DOMAIN}/v1/status/${SAMPLE_LEI}" 200
fi
if [[ -n "$SAMPLE_ENTRY_ID" ]]; then
  check_http "API /v1/proofs/${SAMPLE_ENTRY_ID} accesible" GET "https://${API_DOMAIN}/v1/proofs/${SAMPLE_ENTRY_ID}" 200
fi

echo "Resumen smoke prod -> FAIL: ${FAILS}"
[[ "$FAILS" -eq 0 ]]
