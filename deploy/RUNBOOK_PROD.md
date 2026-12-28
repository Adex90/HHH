# Deontology Clearing - Runbook de despliegue externo (TLS)

## Variables requeridas en entorno de produccion (`.env`)
- `APP_DOMAIN`: dominio del portal web (ej. `app.tu-dominio.com`).
- `API_DOMAIN`: dominio publico de la API (ej. `api.tu-dominio.com`).
- `ACME_EMAIL`: correo para certificados ACME en Caddy.
- `POSTGRES_DB`, `POSTGRES_USER`, `POSTGRES_PASSWORD`: credenciales de PostgreSQL (evitar caracteres reservados de URL en `POSTGRES_PASSWORD`, como `@`, `:`, `/`, `#`, o usar cadena alfanumerica/hex).
- `TAX_ID_PEPPER_HEX`: clave hex de 32 bytes para hash de identificadores fiscales.
- `ADMIN_API_KEY`: secreto aleatorio de >= 32 bytes (nunca commitear).

## Despliegue
```powershell
docker compose -f docker-compose.prod.yml up --build -d
$ErrorActionPreference = "Stop"
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
$fence = ([string][char]96) * 3

$runbook = @'
# Deontology Clearing - Runbook de despliegue externo (TLS)

## Variables requeridas en entorno de produccion (`.env`)
- `APP_DOMAIN`: dominio del portal web (ej. `app.tu-dominio.com`).
- `API_DOMAIN`: dominio publico de la API (ej. `api.tu-dominio.com`).
- `ACME_EMAIL`: correo para certificados ACME en Caddy.
- `POSTGRES_DB`, `POSTGRES_USER`, `POSTGRES_PASSWORD`: credenciales de PostgreSQL (evitar caracteres reservados de URL en `POSTGRES_PASSWORD`, como `@`, `:`, `/`, `#`, o usar cadena alfanumerica/hex).
- `TAX_ID_PEPPER_HEX`: clave hex de 32 bytes para hash de identificadores fiscales.
- `ADMIN_API_KEY`: secreto aleatorio de >= 32 bytes (nunca commitear).

## Despliegue
powershell
docker compose -f docker-compose.prod.yml up --build -d

Solo Caddy publica `80/tcp`, `443/tcp` y `443/udp`. `deontology-postgres`, `deontology-api` y `deontology-web` quedan aislados en la red interna de Compose; el frontend habla con la API via `API_INTERNAL_URL=http://deontology-api:8080`, por lo que las llamadas desde `/console` son mismo origen.

## Verificacion post-despliegue
1. `GET https://<APP_DOMAIN>/` responde `200` con `Strict-Transport-Security`.
2. `GET https://<API_DOMAIN>/v1/ledger/verify` responde `200` con `valid: true`.
3. `GET https://<API_DOMAIN>/v1/proofs/<entry_id>` y `GET https://<API_DOMAIN>/v1/status/<LEI>` accesibles publicamente.
4. `POST https://<API_DOMAIN>/v1/entities` responde `404` (ruta admin bloqueada externamente).
5. `POST https://<API_DOMAIN>/v1/attestations?governance_quarantine=true` responde `403`.
6. Descargas admin de contratos (`/v1/contracts/:id/pdf` y `/v1/contracts/:id/clause`) solo operan via `/console` en `APP_DOMAIN` con `X-Admin-API-Key`.
7. Programar `pg_dump` diario cifrado fuera del host (no ejecutar `DELETE`/`TRUNCATE` sobre tablas append-only).