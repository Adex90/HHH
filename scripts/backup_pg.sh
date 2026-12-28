#!/usr/bin/env bash
set -euo pipefail

ENV_FILE="${1:-.env.prod}"
BACKUP_DIR="${BACKUP_DIR:-./backups}"
RETENTION_DAYS="${RETENTION_DAYS:-30}"
CONTAINER_NAME="${PG_CONTAINER:-deontology-postgres}"
PASS_FILE="${BACKUP_PASSPHRASE_FILE:-}"

if [[ ! -f "$ENV_FILE" ]]; then
  echo "ERROR: no existe $ENV_FILE" >&2
  exit 1
fi
if [[ -z "$PASS_FILE" || ! -s "$PASS_FILE" ]]; then
  echo "ERROR: define BACKUP_PASSPHRASE_FILE apuntando a un archivo no vacio con la frase de cifrado (chmod 600, guardado fuera del repo)." >&2
  exit 1
fi

read_env_var() {
  local key="$1"
  local default_val="$2"
  local raw
  raw="$(grep -E "^[[:space:]]*${key}=" "$ENV_FILE" | head -n1 | cut -d= -f2- | tr -d '\r' || true)"
  raw="${raw#\"}"; raw="${raw%\"}"
  raw="${raw#\'}"; raw="${raw%\'}"
  if [[ -z "$raw" ]]; then echo "$default_val"; else echo "$raw"; fi
}

PG_DB="$(read_env_var POSTGRES_DB deontology)"
PG_USER="$(read_env_var POSTGRES_USER deontology_app)"

mkdir -p "$BACKUP_DIR"
chmod 700 "$BACKUP_DIR"

TS="$(date -u +%Y%m%dT%H%M%SZ)"
BASENAME="deontology-${PG_DB}-${TS}.dump.enc"
OUT_FILE="${BACKUP_DIR}/${BASENAME}"
SUM_FILE="${OUT_FILE}.sha256"

cleanup() {
  if [[ "${BACKUP_OK:-0}" -ne 1 ]]; then
    rm -f "$OUT_FILE" "$SUM_FILE"
  fi
}
trap cleanup EXIT

docker exec "$CONTAINER_NAME" pg_dump -U "$PG_USER" -d "$PG_DB" -Fc \
  | openssl enc -aes-256-cbc -pbkdf2 -iter 200000 -salt -pass "file:${PASS_FILE}" -out "$OUT_FILE"

if [[ ! -s "$OUT_FILE" ]]; then
  echo "ERROR: el archivo cifrado resulto vacio." >&2
  exit 1
fi

(cd "$BACKUP_DIR" && sha256sum "$BASENAME" > "${BASENAME}.sha256")
chmod 600 "$OUT_FILE" "$SUM_FILE"
BACKUP_OK=1

find "$BACKUP_DIR" -type f -name 'deontology-*.dump.enc*' -mtime +"$RETENTION_DAYS" -delete
echo "OK: respaldo cifrado creado en $OUT_FILE ($(wc -c < "$OUT_FILE") bytes)"
echo "Checksum: $(cat "$SUM_FILE")"
