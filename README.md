# Deontology Clearing

**B2B Clearinghouse of Insurability and Voluntary Contractual Exclusion** — interoperable technical registry of arbitral compliance for cross-border B2B trade.

- **Institutional name / protocol:** `Deontology Clearing` (short mark: `Deontology`)
- **Public verification API:** `Deontology Status API` (`GET /v1/status/{lei}` / proxied at `/api/backend/v1/status/{lei}`)
- **Schema `$id`:** `[https://schema.deontology.clearing/v1/attestation.schema.json](https://schema.deontology.clearing/v1/attestation.schema.json)` (JSON Schema Draft 2020-12)
- **Container & service prefix:** `deontology-` (`deontology-postgres`, `deontology-api`, `deontology-web`)

---

## Core Invariants (Enforced in Software & Database)

1. **Legal entities only (`LEGAL_ENTITY`):** Onboarding natural persons or consumer personal data is rejected.
2. **Strict separation of roles:** Never issues arbitral awards, never holds real funds on balance sheet (collateral stays in external *bankruptcy-remote* accounts tracked only as `COVERED`, `RELEASED`, `EXECUTED`, `EXPIRED`), and never coordinates counterparty rejections or pricing (*antitrust* shield).
3. **Objective facts and final proof only (*Safe Harbor*):** `UNPAID_FINAL_AWARD` requires `optin_clause_sha256`, a valid signature from an accredited arbitration chamber, and **at least 30 calendar days** between `award_finalized_at` and `grace_period_expired_at`.
4. **Zero non-contractual attributes:** `schemas/attestation.schema.json` enforces `"additionalProperties": false` at the root and every nested object.
5. **Immutable *append-only* log:** PostgreSQL `BEFORE UPDATE OR DELETE` triggers block mutations on `attestations`. Rectifications append new rows referencing `supersedes_entry_id` (`SETTLED`, `ANNULLED`, `DISPUTED_EXECUTION`).
6. **Data minimization on Status API:** Never exposes `case_reference`, `award_sha256`, or raw `tax_id`. Returns only status, `unpaid_band_usd`, collateral execution flag, verification timestamp, Merkle root, and inclusion proof.
7. **Anti-collusion chamber governance:** Chambers operate with `accreditation_epoch` and rotatable/revocable `Ed25519` keys. Concentration cap is **35%** of annual attestations. Revoking a chamber quarantines its active attestations from the last **90 days** by appending neutral `DISPUTED_EXECUTION` entries.

---

## Architecture & Tech Stack

| Layer | Technology | Container | Port |
| :--- | :--- | :--- | :--- |
| **Database** | PostgreSQL 16 (`BEFORE UPDATE OR DELETE` append-only triggers) | `deontology-postgres` | `5432` |
| **Crypto Core** | Rust (`deontology-crypto-core`: RFC 8785 JCS, RFC 7797+8037 Ed25519 detached JWS, RFC 6962 binary Merkle tree, `subtle` constant-time checks) | *(workspace crate)* | — |
| **Backend API** | Rust / Axum (`services/api`, `sqlx`, `jsonschema`) | `deontology-api` | `8080` |
| **Web Portal** | Next.js `16.5.3` (App Router, Turbopack, TypeScript, Tailwind CSS, PostCSS `8.5.35`, `node:20-alpine` >=20.9.0) | `deontology-web` | `3000` |

### Web Routes (`apps/web`)
- `/` — Institutional overview & ledger status
- `/verify` — Public LEI lookup against the Deontology Status API with client-side Merkle inclusion proof verifier
- `/governance` — Hash-chain integrity monitor, Merkle roots, chamber share vs. 35% cap (`#801818` alert), key governance, and 3-layer revenue telemetry
- `/console` — Authenticated operational console (including `[X]/[Y]/[Z]` contract package generator, `optin_clause_sha256`, and off-balance-sheet collateral status updates)
- `/api/health` — Frontend health endpoint
- `/api/backend/[...path]` — Allowlisted server-side proxy to `deontology-api` (async `await context.params` for Next.js 16)

---

## Quick Start (Production-Mode Local Stack)

### 1. Configure `.env` (Mandatory)

`docker-compose.yml` enforces non-empty secrets and defaults `DEMO_MODE` to `false`. Generate 64-character hex values for both `ADMIN_API_KEY` and `TAX_ID_PEPPER_HEX` (never commit `.env`):

```powershell
$rng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
$b1 = New-Object byte[] 32; $rng.GetBytes($b1)
$b2 = New-Object byte[] 32; $rng.GetBytes($b2)
$rng.Dispose()
"DEMO_MODE=false"
"ADMIN_API_KEY=$(($b1 | ForEach-Object { $_.ToString('x2') }) -join '')"
"TAX_ID_PEPPER_HEX=$(($b2 | ForEach-Object { $_.ToString('x2') }) -join '')"
```

### 2. Start the Full Stack

Because `deontology-api` and `deontology-web` use `profiles: ["full"]`, start all three containers with:

```powershell
docker compose --profile full up --build -d
docker compose --profile full ps
```

Confirm `deontology-postgres`, `deontology-api`, and `deontology-web` all report `(healthy)`.

---

## Verification & Test Commands

```powershell
# 1. Rust unit & crypto-core tests (RFC 8785, JWS, Merkle, invariants)
cargo test

# 2. Frontend typecheck, production build & dependency audit
cd apps/web
npm run typecheck
npm run build
npm audit
cd ../..

# 3. Phase 4 full-stack verification (7/7 checks against Dockerized web + API)
.\scripts\verify_phase4.ps1

# 4. Phase 5 adversarial E2E test suite
.\scripts\test_e2e_adversarial.ps1
```

> **Note on `verify_phase3.ps1`:** Step `3/10` calls `POST /v1/demo/seed`, which intentionally returns **`403 Forbidden`** when `DEMO_MODE=false`. Use `.\scripts\verify_phase4.ps1` and `.\scripts\test_e2e_adversarial.ps1` for production-mode verification.

---

## 3-Layer Revenue Formula (Telemetry Only)

- **Layer 1 (Bureau / API):** `$3,000 USD/yr` base + extra queries (`$15–$45 USD`)
- **Layer 2 (Clearing fee):** `0.35%` of contract value (configurable `0.25%–0.60%`)
- **Layer 3 (Actuarial / fronting fee):** `1.0%` annualized on average simultaneous exposure (`20%` bond x `90/360` days)
- **Baseline validation example:** 1 client x 18 contracts/yr x `$250,000 USD` (`$4.5M` volume, `$225k` average simultaneous exposure) = `$3,000 + $15,750 + $2,250 = $21,000 USD/yr` ARPU.