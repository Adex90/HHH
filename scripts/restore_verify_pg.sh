#!/usr/bin/env bash
set -euo pipefail

BACKUP_FILE="${1:-}"
PASS_FILE="${2:-${BACKUP_PASSPHRASE_FILE:-}}"

if [[ -z "$BACKUP_FILE" || ! -f "$BACKUP_FILE" ]]; then
  echo "Uso: $0 <ruta/deontology-*.dump.enc> <archivo_passphrase>" >&2
  exit 1
fi
if [[ -z "$PASS_FILE" || ! -s "$PASS_FILE" ]]; then
  echo "ERROR: archivo de passphrase faltante o vacio." >&2
  exit 1
fi

SUM_FILE="${BACKUP_FILE}.sha256"
if [[ -f "$SUM_FILE" ]]; then
  echo "==> Verificando checksum SHA-256..."
  (cd "$(dirname "$BACKUP_FILE")" && sha256sum -c "$(basename "$SUM_FILE")")
fi

TMPDIR="$(mktemp -d)"
CONTAINER="dc-restore-check-$$"
cleanup() {
  docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
  rm -rf "$TMPDIR"
}
trap cleanup EXIT

echo "==> Descifrando en directorio temporal..."
openssl enc -d -aes-256-cbc -pbkdf2 -iter 200000 -pass "file:${PASS_FILE}" -in "$BACKUP_FILE" -out "${TMPDIR}/restore.dump"

echo "==> Levantando PostgreSQL temporal aislado (--network none)..."
docker run -d --name "$CONTAINER" --network none \
  -e POSTGRES_PASSWORD=restorecheck \
  -e POSTGRES_DB=restore_check \
  postgres:16-alpine >/dev/null

for _ in $(seq 1 30); do
  if docker exec "$CONTAINER" pg_isready -U postgres -d restore_check >/dev/null 2>&1; then
    break
  fi
  sleep 1
done

docker cp "${TMPDIR}/restore.dump" "${CONTAINER}:/tmp/restore.dump"
echo "==> Restaurando dump con pg_restore..."
docker exec "$CONTAINER" pg_restore --no-owner --no-privileges -U postgres -d restore_check /tmp/restore.dump

echo "==> Conteo de filas por tabla publica:"
docker exec "$CONTAINER" psql -U postgres -d restore_check -Atc \
  "SELECT tablename FROM pg_tables WHERE schemaname = 'public' ORDER BY tablename;" \
  | while IFS= read -r tbl; do
      cnt="$(docker exec "$CONTAINER" psql -U postgres -d restore_check -Atc "SELECT count(*) FROM \"public\".\"${tbl}\";")"
      echo "  - ${tbl}: ${cnt}"
    done

echo "PASS: respaldo descifrado y restaurado correctamente en instancia aislada."
