#!/usr/bin/env bash
set -euo pipefail

APPLY_UFW=0
SSH_PORT="${SSH_PORT:-22}"
for arg in "$@"; do
  case "$arg" in
    --apply-ufw) APPLY_UFW=1 ;;
    *) echo "Opcion desconocida: $arg (soporta --apply-ufw)" >&2; exit 1 ;;
  esac
done

echo "==> Verificando Docker y Compose v2..."
command -v docker >/dev/null 2>&1 || { echo "ERROR: instala Docker Engine primero." >&2; exit 1; }
docker compose version
command -v openssl >/dev/null 2>&1 || { echo "ERROR: instala openssl para respaldos cifrados." >&2; exit 1; }

echo "==> Preparando directorios y permisos..."
mkdir -p ./backups
chmod 700 ./backups
chmod 750 ./scripts/*.sh ./deploy/*.sh 2>/dev/null || true
if [[ -f ./.env.prod ]]; then
  chmod 600 ./.env.prod
  echo "OK: chmod 600 .env.prod"
else
  echo "AVISO: aun no existe .env.prod en $(pwd)."
fi

if [[ "$APPLY_UFW" -eq 1 ]]; then
  if [[ "$(id -u)" -ne 0 ]]; then
    echo "ERROR: --apply-ufw requiere root/sudo." >&2
    exit 1
  fi
  command -v ufw >/dev/null 2>&1 || { echo "ERROR: instala ufw (apt-get install -y ufw)." >&2; exit 1; }
  echo "==> Configurando UFW (SSH ${SSH_PORT}/tcp, 80/tcp, 443/tcp, 443/udp)..."
  ufw default deny incoming
  ufw default allow outgoing
  ufw allow "${SSH_PORT}/tcp"
  ufw allow 80/tcp
  ufw allow 443/tcp
  ufw allow 443/udp
  ufw --force enable
  ufw status verbose
else
  echo "Modo seco firewall: ejecuta con 'sudo SSH_PORT=22 ./deploy/setup_vps.sh --apply-ufw' para aplicar UFW."
fi

echo "OK: VPS listo para levantar docker-compose.prod.yml."
