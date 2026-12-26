# Deontology Clearing

B2B clearinghouse of insurability and voluntary contractual exclusion -- an interoperable, append-only technical registry of objective arbitral compliance for cross-border commercial trade (`LEGAL_ENTITY` only).

- **Brand / Protocol:** Deontology Clearing (`Deontology`)
- **Public Verification Layer:** Deontology Status API (`GET /v1/entities/{lei}/status`)
- **Schema ID:** `https://schema.deontology.clearing/v1/attestation.schema.json`

> **Security notice:** This repository is public. Never commit `.env`, private Ed25519 keys, or real `TAX_ID_PEPPER_HEX` values. Only `.env.example` belongs in Git.

## Repository Status (Phased Build)

```text
.
|-- .env.example                    # Phase 1 -- config template (no secrets)
|-- .gitignore                      # Phase 1 -- blocks .env, keys, target/, node_modules/
|-- Cargo.toml                      # Phase 1 -- virtual workspace (no broken member paths)
|-- docker-compose.yml              # Phase 1 -- deontology-postgres active; api/web under profile "full"
|-- migrations/
|   `-- 0001_init.sql               # Phase 1 -- PostgreSQL 16 schema + append-only triggers + views
|-- schemas/
|   `-- attestation.schema.json     # Phase 1 -- strict JSON Schema Draft 2020-12
|-- scripts/
|   `-- verify_phase1.sql           # Phase 1 -- transactional DB invariant self-test
|-- crates/crypto-core/             # Phase 2 -- RFC 8785, RFC 7797+8037 Ed25519, RFC 6962 Merkle
|-- services/api/                   # Phase 3 -- Axum REST API + Deontology Status API
`-- apps/web/                       # Phase 4 -- Next.js Swiss-grid UI
```

## Phase 1 Quick Verification

```bash
cp .env.example .env
# Edit .env locally if you want custom credentials (never commit .env).

# Start PostgreSQL 16 and automatically run migrations/0001_init.sql
docker compose up -d deontology-postgres

# Run transactional invariant checks (rolls back cleanly after verification)
docker exec -i deontology-postgres psql -v ON_ERROR_STOP=1 -U deontology_app -d deontology < scripts/verify_phase1.sql
```

## Core Invariants Enforced in Phase 1

1. **`LEGAL_ENTITY` only** at schema and database enum levels.
2. **Strict JSON Schema (`additionalProperties: false`)** blocking any non-contractual attribute.
3. **30-day Safe Harbor** CHECK constraint for `UNPAID_FINAL_AWARD`.
4. **Immutable append-only triggers** blocking `UPDATE` and `DELETE` on `attestations`, `merkle_roots`, and `api_query_logs` (`ERRCODE = 42501`).
5. **Gapless hash-chain advisory lock** verifying `seq_number` and `prev_entry_sha256` on every insert.
6. **Data-minimized public view** (`v_public_entity_latest_status`) excluding `case_reference`, `award_sha256`, and `tax_id_salted_sha256`.
7. **Chamber governance guard** preventing reactivation of revoked Ed25519 keys and tracking the 35% rolling annual cap (`v_chamber_annual_share`).
