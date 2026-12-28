# Deontology Clearing — Runbook de produccion (Fase 7)

## 1. Requisitos previos en el VPS (Ubuntu 24.04 / Debian 12 recomendado)
- Docker Engine + Docker Compose v2, `openssl`, `curl`, `ufw`.
- Registros DNS `A`/`AAAA` apuntando a la IP publica del VPS para `APP_DOMAIN` y `API_DOMAIN` (subdominios distintos).
- No ejecutar `docker-compose.yml` y `docker-compose.prod.yml` a la vez en el mismo host (comparten nombres de contenedor y el volumen `deontology-pgdata`).

## 2. Preparar `.env.prod` (nunca commitear)
En local (Windows):
```powershell
.\scripts\init_env_prod.ps1 -AppDomain "app.tu-dominio.com" -ApiDomain "api.tu-dominio.com" -AcmeEmail "ops@tu-dominio.com"
.\scripts\preflight_prod.ps1 -EnvFile ".env.prod" -SkipLiveCheck
```
Subir `.env.prod` por canal seguro (`scp`) a la raiz del repo en el VPS y protegerlo con `chmod 600 .env.prod`.
Guarda una copia cifrada offline de `TAX_ID_PEPPER_HEX` y `ADMIN_API_KEY`: perder `TAX_ID_PEPPER_HEX` impide verificar hashes fiscales historicos.

## 3. Firewall, permisos y despliegue
En el VPS:
```bash
chmod +x ./deploy/setup_vps.sh ./scripts/*.sh
sudo SSH_PORT=22 ./deploy/setup_vps.sh --apply-ufw
docker compose --env-file .env.prod -f docker-compose.prod.yml up --build -d
docker compose --env-file .env.prod -f docker-compose.prod.yml ps
```
Solo Caddy publica `80/tcp`, `443/tcp` y `443/udp`. `deontology-postgres`, `deontology-api` y `deontology-web` quedan aislados en la red interna.

## 4. Verificacion post-TLS (smoke tests)
Desde VPS o local:
```bash
./scripts/smoke_prod.sh app.tu-dominio.com api.tu-dominio.com
```
```powershell
.\scripts\smoke_prod.ps1 -AppDomain "app.tu-dominio.com" -ApiDomain "api.tu-dominio.com"
```
Confirmar manualmente en navegador que `https://<APP_DOMAIN>/console` abre, acepta `X-Admin-API-Key`, genera PDF de contratos y muestra el badge `SHA-256 OK`.

## 5. Respaldos diarios cifrados y prueba de restauracion
Crear un archivo de passphrase fuera del repo (ej. `/root/.dc_backup_pass`, `chmod 600`, con copia offline):
```bash
BACKUP_PASSPHRASE_FILE=/root/.dc_backup_pass ./scripts/backup_pg.sh .env.prod
./scripts/restore_verify_pg.sh ./backups/deontology-deontology-*.dump.enc /root/.dc_backup_pass
```
Cron diario sugerido (`crontab -e`):
```bash
15 3 * * * cd /opt/deontology && BACKUP_PASSPHRASE_FILE=/root/.dc_backup_pass ./scripts/backup_pg.sh .env.prod >> /var/log/dc_backup.log 2>&1
```
Copiar `./backups/*.dump.enc` y `.sha256` fuera del host (ej. `rclone` a almacenamiento cifrado externo). Nunca ejecutar `DELETE` ni `TRUNCATE` sobre tablas append-only.

## 6. Verificacion diaria de integridad del ledger
```bash
curl -fsS https://<API_DOMAIN>/v1/ledger/verify | grep -q '"valid":true'
```
