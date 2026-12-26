-- =============================================================================
-- Deontology Clearing — Phase 1 PostgreSQL 16 Initial Schema
-- Enforces legal-entity-only onboarding, off-balance-sheet collateral tracking,
-- 30-day Safe Harbor grace periods, append-only immutability, hash-chain
-- continuity, chamber key governance, and anti-collusion monitoring.
-- =============================================================================

CREATE EXTENSION IF NOT EXISTS pgcrypto;

-- -----------------------------------------------------------------------------
-- Enumerated Domain Types
-- -----------------------------------------------------------------------------

CREATE TYPE entity_type_enum AS ENUM ('LEGAL_ENTITY');

CREATE TYPE attestation_status_enum AS ENUM (
    'CLEAN_RECORD',
    'UNPAID_FINAL_AWARD',
    'BOND_EXECUTED',
    'DISPUTED_EXECUTION',
    'SETTLED',
    'ANNULLED'
);

CREATE TYPE unpaid_band_enum AS ENUM (
    'NONE',
    'LT_50K',
    '50K_250K',
    '250K_1M',
    'GT_1M'
);

CREATE TYPE collateral_status_enum AS ENUM (
    'PENDING',
    'COVERED',
    'RELEASED',
    'EXECUTED',
    'EXPIRED'
);

CREATE TYPE chamber_key_status_enum AS ENUM (
    'ACTIVE',
    'ROTATED',
    'REVOKED'
);

-- -----------------------------------------------------------------------------
-- Shared Immutability Trigger Functions
-- -----------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION prevent_append_only_mutation()
RETURNS TRIGGER
LANGUAGE plpgsql
AS $$
BEGIN
    RAISE EXCEPTION
        'Deontology immutability violation: % is forbidden on append-only table %.%',
        TG_OP, TG_TABLE_SCHEMA, TG_TABLE_NAME
        USING ERRCODE = '42501';
END;
$$;

-- -----------------------------------------------------------------------------
-- 1. Legal Entities (KYB Onboarding — Strictly LEGAL_ENTITY)
-- -----------------------------------------------------------------------------

CREATE TABLE entities (
    id                      UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    entity_type             entity_type_enum NOT NULL DEFAULT 'LEGAL_ENTITY',
    lei                     CHAR(20) NOT NULL UNIQUE,
    legal_name              TEXT NOT NULL,
    jurisdiction_iso2       CHAR(2) NOT NULL,
    tax_id_salted_sha256    CHAR(64) NOT NULL UNIQUE,
    created_at              TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT chk_entities_legal_only
        CHECK (entity_type = 'LEGAL_ENTITY'),
    CONSTRAINT chk_entities_lei_format
        CHECK (lei ~ '^[A-Z0-9]{18}[0-9]{2}$'),
    CONSTRAINT chk_entities_legal_name_len
        CHECK (char_length(btrim(legal_name)) BETWEEN 2 AND 200),
    CONSTRAINT chk_entities_jurisdiction_iso2
        CHECK (jurisdiction_iso2 ~ '^[A-Z]{2}$'),
    CONSTRAINT chk_entities_tax_hash_hex
        CHECK (tax_id_salted_sha256 ~ '^[a-f0-9]{64}$')
);

CREATE INDEX idx_entities_jurisdiction ON entities (jurisdiction_iso2);

-- -----------------------------------------------------------------------------
-- 2. Accredited Arbitration Chambers & Ed25519 Key Epochs
-- -----------------------------------------------------------------------------

CREATE TABLE chambers (
    chamber_id              VARCHAR(64) PRIMARY KEY,
    legal_name              TEXT NOT NULL,
    seat_jurisdiction_iso2  CHAR(2) NOT NULL,
    years_operating         INTEGER NOT NULL,
    is_governance_signer    BOOLEAN NOT NULL DEFAULT false,
    accreditation_active    BOOLEAN NOT NULL DEFAULT true,
    created_at              TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT chk_chambers_id_len
        CHECK (char_length(chamber_id) BETWEEN 4 AND 64),
    CONSTRAINT chk_chambers_name_len
        CHECK (char_length(btrim(legal_name)) BETWEEN 2 AND 200),
    CONSTRAINT chk_chambers_seat_iso2
        CHECK (seat_jurisdiction_iso2 ~ '^[A-Z]{2}$'),
    CONSTRAINT chk_chambers_track_record
        CHECK (is_governance_signer OR years_operating >= 5)
);

CREATE TABLE chamber_keys (
    key_id                  VARCHAR(64) PRIMARY KEY,
    chamber_id              VARCHAR(64) NOT NULL REFERENCES chambers(chamber_id) ON DELETE RESTRICT,
    accreditation_epoch     INTEGER NOT NULL,
    algorithm               TEXT NOT NULL DEFAULT 'Ed25519',
    public_key_b64url       TEXT NOT NULL,
    status                  chamber_key_status_enum NOT NULL DEFAULT 'ACTIVE',
    activated_at            TIMESTAMPTZ NOT NULL DEFAULT now(),
    revoked_at              TIMESTAMPTZ,
    revocation_reason       TEXT,

    CONSTRAINT uq_chamber_epoch
        UNIQUE (chamber_id, accreditation_epoch),
    CONSTRAINT chk_chamber_keys_id_len
        CHECK (char_length(key_id) BETWEEN 8 AND 64),
    CONSTRAINT chk_chamber_keys_epoch_pos
        CHECK (accreditation_epoch >= 1),
    CONSTRAINT chk_chamber_keys_alg
        CHECK (algorithm = 'Ed25519'),
    CONSTRAINT chk_chamber_keys_pubkey_len
        CHECK (char_length(public_key_b64url) = 43 AND public_key_b64url ~ '^[A-Za-z0-9_-]{43}$'),
    CONSTRAINT chk_chamber_keys_revoked_ts
        CHECK (
            (status = 'REVOKED' AND revoked_at IS NOT NULL)
            OR (status <> 'REVOKED' AND revoked_at IS NULL)
        )
);

CREATE UNIQUE INDEX idx_chamber_one_active_key
    ON chamber_keys (chamber_id)
    WHERE status = 'ACTIVE';

CREATE OR REPLACE FUNCTION prevent_revoked_key_reactivation()
RETURNS TRIGGER
LANGUAGE plpgsql
AS $$
BEGIN
    IF OLD.status = 'REVOKED' THEN
        RAISE EXCEPTION
            'Deontology governance violation: revoked key % cannot be modified or reactivated',
            OLD.key_id
            USING ERRCODE = '42501';
    END IF;
    IF OLD.chamber_id <> NEW.chamber_id
       OR OLD.accreditation_epoch <> NEW.accreditation_epoch
       OR OLD.public_key_b64url <> NEW.public_key_b64url THEN
        RAISE EXCEPTION
            'Deontology governance violation: key identity fields on % are immutable',
            OLD.key_id
            USING ERRCODE = '42501';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER trg_chamber_keys_guard
    BEFORE UPDATE ON chamber_keys
    FOR EACH ROW
    EXECUTE FUNCTION prevent_revoked_key_reactivation();

CREATE TRIGGER trg_chamber_keys_no_delete
    BEFORE DELETE ON chamber_keys
    FOR EACH ROW
    EXECUTE FUNCTION prevent_append_only_mutation();

-- -----------------------------------------------------------------------------
-- 3. Contracts & Off-Balance-Sheet Collateral Tracking ([X]/[Y]/[Z])
-- -----------------------------------------------------------------------------

CREATE TABLE contracts (
    contract_id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    client_entity_id        UUID NOT NULL REFERENCES entities(id) ON DELETE RESTRICT,
    counterparty_entity_id  UUID NOT NULL REFERENCES entities(id) ON DELETE RESTRICT,
    chamber_id              VARCHAR(64) NOT NULL REFERENCES chambers(chamber_id) ON DELETE RESTRICT,
    seat_jurisdiction_iso2  CHAR(2) NOT NULL,
    language_code           VARCHAR(8) NOT NULL DEFAULT 'en',
    governing_law           TEXT NOT NULL,
    currency_iso4217        CHAR(3) NOT NULL DEFAULT 'USD',
    contract_value_usd      NUMERIC(18,2) NOT NULL,
    term_days               INTEGER NOT NULL DEFAULT 90,
    bond_pct                NUMERIC(5,4) NOT NULL DEFAULT 0.2000,
    clearing_fee_rate       NUMERIC(6,5) NOT NULL DEFAULT 0.00350,
    actuarial_fee_rate      NUMERIC(6,5) NOT NULL DEFAULT 0.01000,
    arbitrator_count        SMALLINT NOT NULL,
    optin_clause_sha256     CHAR(64) NOT NULL,
    clause_package_text     TEXT NOT NULL,
    collateral_status       collateral_status_enum NOT NULL DEFAULT 'PENDING',
    collateral_updated_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_at              TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT chk_contracts_distinct_parties
        CHECK (client_entity_id <> counterparty_entity_id),
    CONSTRAINT chk_contracts_seat_iso2
        CHECK (seat_jurisdiction_iso2 ~ '^[A-Z]{2}$'),
    CONSTRAINT chk_contracts_lang
        CHECK (language_code IN ('en', 'es')),
    CONSTRAINT chk_contracts_currency
        CHECK (currency_iso4217 ~ '^[A-Z]{3}$'),
    CONSTRAINT chk_contracts_value_pos
        CHECK (contract_value_usd > 0),
    CONSTRAINT chk_contracts_term_days
        CHECK (term_days BETWEEN 1 AND 3650),
    CONSTRAINT chk_contracts_bond_pct
        CHECK (bond_pct >= 0 AND bond_pct <= 1),
    CONSTRAINT chk_contracts_clearing_rate
        CHECK (clearing_fee_rate BETWEEN 0.00250 AND 0.00600),
    CONSTRAINT chk_contracts_actuarial_rate
        CHECK (actuarial_fee_rate BETWEEN 0 AND 0.10000),
    CONSTRAINT chk_contracts_arbitrators
        CHECK (
            (contract_value_usd <= 500000.00 AND arbitrator_count = 1)
            OR (contract_value_usd > 500000.00 AND arbitrator_count = 3)
        ),
    CONSTRAINT chk_contracts_optin_hash
        CHECK (optin_clause_sha256 ~ '^[a-f0-9]{64}$')
);

CREATE INDEX idx_contracts_client ON contracts (client_entity_id);
CREATE INDEX idx_contracts_created_at ON contracts (created_at);

CREATE OR REPLACE FUNCTION guard_contract_immutable_terms()
RETURNS TRIGGER
LANGUAGE plpgsql
AS $$
BEGIN
    IF OLD.client_entity_id IS DISTINCT FROM NEW.client_entity_id
       OR OLD.counterparty_entity_id IS DISTINCT FROM NEW.counterparty_entity_id
       OR OLD.chamber_id IS DISTINCT FROM NEW.chamber_id
       OR OLD.seat_jurisdiction_iso2 IS DISTINCT FROM NEW.seat_jurisdiction_iso2
       OR OLD.contract_value_usd IS DISTINCT FROM NEW.contract_value_usd
       OR OLD.term_days IS DISTINCT FROM NEW.term_days
       OR OLD.bond_pct IS DISTINCT FROM NEW.bond_pct
       OR OLD.clearing_fee_rate IS DISTINCT FROM NEW.clearing_fee_rate
       OR OLD.actuarial_fee_rate IS DISTINCT FROM NEW.actuarial_fee_rate
       OR OLD.arbitrator_count IS DISTINCT FROM NEW.arbitrator_count
       OR OLD.optin_clause_sha256 IS DISTINCT FROM NEW.optin_clause_sha256
       OR OLD.clause_package_text IS DISTINCT FROM NEW.clause_package_text THEN
        RAISE EXCEPTION
            'Deontology contract integrity violation: only collateral_status may be updated on contract %',
            OLD.contract_id
            USING ERRCODE = '42501';
    END IF;
    NEW.collateral_updated_at := now();
    RETURN NEW;
END;
$$;

CREATE TRIGGER trg_contracts_immutable_terms
    BEFORE UPDATE ON contracts
    FOR EACH ROW
    EXECUTE FUNCTION guard_contract_immutable_terms();

CREATE TRIGGER trg_contracts_no_delete
    BEFORE DELETE ON contracts
    FOR EACH ROW
    EXECUTE FUNCTION prevent_append_only_mutation();

-- -----------------------------------------------------------------------------
-- 4. Layer 1 API Clients & Append-Only Query Metering Log
-- -----------------------------------------------------------------------------

CREATE TABLE api_clients (
    api_client_id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    entity_id                 UUID NOT NULL REFERENCES entities(id) ON DELETE RESTRICT,
    api_key_sha256            CHAR(64) NOT NULL UNIQUE,
    annual_base_fee_usd       NUMERIC(12,2) NOT NULL DEFAULT 3000.00,
    included_queries_per_year INTEGER NOT NULL DEFAULT 100,
    extra_query_fee_usd       NUMERIC(8,2) NOT NULL DEFAULT 25.00,
    active                    BOOLEAN NOT NULL DEFAULT true,
    created_at                TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT chk_api_clients_key_hash
        CHECK (api_key_sha256 ~ '^[a-f0-9]{64}$'),
    CONSTRAINT chk_api_clients_base_fee
        CHECK (annual_base_fee_usd >= 0),
    CONSTRAINT chk_api_clients_included_queries
        CHECK (included_queries_per_year >= 0),
    CONSTRAINT chk_api_clients_extra_fee
        CHECK (extra_query_fee_usd BETWEEN 15.00 AND 45.00)
);

CREATE TABLE api_query_logs (
    query_id          BIGSERIAL PRIMARY KEY,
    api_client_id     UUID REFERENCES api_clients(api_client_id) ON DELETE RESTRICT,
    queried_lei       CHAR(20) NOT NULL,
    is_demo           BOOLEAN NOT NULL DEFAULT false,
    is_billable_extra BOOLEAN NOT NULL DEFAULT false,
    fee_charged_usd   NUMERIC(8,2) NOT NULL DEFAULT 0.00,
    queried_at        TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT chk_query_logs_lei
        CHECK (queried_lei ~ '^[A-Z0-9]{18}[0-9]{2}$'),
    CONSTRAINT chk_query_logs_fee
        CHECK (fee_charged_usd >= 0),
    CONSTRAINT chk_query_logs_demo_free
        CHECK (NOT is_demo OR fee_charged_usd = 0.00)
);

CREATE INDEX idx_api_query_logs_client_ts ON api_query_logs (api_client_id, queried_at);

CREATE TRIGGER trg_api_query_logs_immutable
    BEFORE UPDATE OR DELETE ON api_query_logs
    FOR EACH ROW
    EXECUTE FUNCTION prevent_append_only_mutation();

-- -----------------------------------------------------------------------------
-- 5. Immutable Append-Only Attestations Log
-- -----------------------------------------------------------------------------

CREATE TABLE attestations (
    entry_id                  UUID PRIMARY KEY,
    seq_number                BIGINT NOT NULL UNIQUE,
    prev_entry_sha256         CHAR(64) NOT NULL,
    entry_sha256              CHAR(64) NOT NULL UNIQUE,
    schema_version            TEXT NOT NULL DEFAULT '1.0.0',
    issued_at                 TIMESTAMPTZ NOT NULL,
    supersedes_entry_id       UUID REFERENCES attestations(entry_id) ON DELETE RESTRICT,

    -- subject_entity
    entity_type               entity_type_enum NOT NULL DEFAULT 'LEGAL_ENTITY',
    subject_lei               CHAR(20) NOT NULL REFERENCES entities(lei) ON DELETE RESTRICT,
    subject_jurisdiction_iso2 CHAR(2) NOT NULL,
    tax_id_salted_sha256      CHAR(64) NOT NULL,

    -- issuing_chamber
    chamber_id                VARCHAR(64) NOT NULL REFERENCES chambers(chamber_id) ON DELETE RESTRICT,
    accreditation_epoch       INTEGER NOT NULL,
    seat_jurisdiction_iso2    CHAR(2) NOT NULL,

    -- case_reference (never exposed on Deontology Status API)
    award_sha256              CHAR(64) NOT NULL,
    optin_clause_sha256       CHAR(64) NOT NULL,
    award_finalized_at        TIMESTAMPTZ NOT NULL,
    grace_period_expired_at   TIMESTAMPTZ NOT NULL,

    -- status & financial_scope
    status                    attestation_status_enum NOT NULL,
    currency_iso4217          CHAR(3) NOT NULL,
    unpaid_band_usd           unpaid_band_enum NOT NULL,
    collateral_executed       BOOLEAN NOT NULL,

    -- proof
    merkle_root               CHAR(64) NOT NULL,
    notice_delivery_sha256    CHAR(64) NOT NULL,
    settlement_receipt_sha256 CHAR(64),

    -- signature
    sig_alg                   TEXT NOT NULL DEFAULT 'Ed25519',
    sig_key_id                VARCHAR(64) NOT NULL REFERENCES chamber_keys(key_id) ON DELETE RESTRICT,
    sig_jws_detached          TEXT NOT NULL,

    -- Exact RFC 8785 canonical UTF-8 payload (without signature.jws_detached)
    -- stored as TEXT so JSONB key reordering never breaks re-verification.
    canonical_payload_text    TEXT NOT NULL,
    is_governance_quarantine  BOOLEAN NOT NULL DEFAULT false,
    ingested_at               TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT chk_att_seq_positive
        CHECK (seq_number >= 1),
    CONSTRAINT chk_att_genesis_prev_hash
        CHECK (
            (seq_number = 1 AND prev_entry_sha256 = repeat('0', 64))
            OR (seq_number > 1 AND prev_entry_sha256 ~ '^[a-f0-9]{64}$' AND prev_entry_sha256 <> repeat('0', 64))
        ),
    CONSTRAINT chk_att_entry_hash_hex
        CHECK (entry_sha256 ~ '^[a-f0-9]{64}$'),
    CONSTRAINT chk_att_schema_version
        CHECK (schema_version = '1.0.0'),
    CONSTRAINT chk_att_no_self_supersede
        CHECK (supersedes_entry_id IS NULL OR supersedes_entry_id <> entry_id),
    CONSTRAINT chk_att_legal_entity_only
        CHECK (entity_type = 'LEGAL_ENTITY'),
    CONSTRAINT chk_att_subject_iso2
        CHECK (subject_jurisdiction_iso2 ~ '^[A-Z]{2}$'),
    CONSTRAINT chk_att_tax_hash_hex
        CHECK (tax_id_salted_sha256 ~ '^[a-f0-9]{64}$'),
    CONSTRAINT chk_att_epoch_pos
        CHECK (accreditation_epoch >= 1),
    CONSTRAINT chk_att_seat_iso2
        CHECK (seat_jurisdiction_iso2 ~ '^[A-Z]{2}$'),
    CONSTRAINT chk_att_award_hash_hex
        CHECK (award_sha256 ~ '^[a-f0-9]{64}$'),
    CONSTRAINT chk_att_optin_hash_hex
        CHECK (optin_clause_sha256 ~ '^[a-f0-9]{64}$'),
    CONSTRAINT chk_att_safe_harbor_30d
        CHECK (
            status <> 'UNPAID_FINAL_AWARD'
            OR grace_period_expired_at >= (award_finalized_at + INTERVAL '30 days')
        ),
    CONSTRAINT chk_att_currency
        CHECK (currency_iso4217 ~ '^[A-Z]{3}$'),
    CONSTRAINT chk_att_merkle_root_hex
        CHECK (merkle_root ~ '^[a-f0-9]{64}$'),
    CONSTRAINT chk_att_notice_hash_hex
        CHECK (notice_delivery_sha256 ~ '^[a-f0-9]{64}$'),
    CONSTRAINT chk_att_settlement_receipt_hex
        CHECK (settlement_receipt_sha256 IS NULL OR settlement_receipt_sha256 ~ '^[a-f0-9]{64}$'),
    CONSTRAINT chk_att_settled_requires_receipt
        CHECK (status <> 'SETTLED' OR settlement_receipt_sha256 IS NOT NULL),
    CONSTRAINT chk_att_sig_alg
        CHECK (sig_alg = 'Ed25519'),
    CONSTRAINT chk_att_jws_len
        CHECK (char_length(sig_jws_detached) >= 64),
    CONSTRAINT chk_att_quarantine_shape
        CHECK (
            NOT is_governance_quarantine
            OR (status = 'DISPUTED_EXECUTION' AND supersedes_entry_id IS NOT NULL)
        )
);

CREATE INDEX idx_att_subject_lei_seq ON attestations (subject_lei, seq_number DESC);
CREATE INDEX idx_att_chamber_issued ON attestations (chamber_id, issued_at DESC);
CREATE INDEX idx_att_supersedes ON attestations (supersedes_entry_id) WHERE supersedes_entry_id IS NOT NULL;
CREATE INDEX idx_att_status ON attestations (status);

CREATE OR REPLACE FUNCTION enforce_attestation_insert_invariants()
RETURNS TRIGGER
LANGUAGE plpgsql
AS $$
DECLARE
    v_last_seq      BIGINT;
    v_last_hash     CHAR(64);
    v_key_chamber   VARCHAR(64);
    v_key_epoch     INTEGER;
    v_key_status    chamber_key_status_enum;
BEGIN
    -- Serialize appends across concurrent writers to guarantee gapless hash chaining.
    PERFORM pg_advisory_xact_lock(704202601);

    SELECT seq_number, entry_sha256
      INTO v_last_seq, v_last_hash
      FROM attestations
     ORDER BY seq_number DESC
     LIMIT 1;

    IF v_last_seq IS NULL THEN
        IF NEW.seq_number <> 1 THEN
            RAISE EXCEPTION 'Deontology chain error: genesis entry must have seq_number = 1 (got %)', NEW.seq_number
                USING ERRCODE = '23514';
        END IF;
        IF NEW.prev_entry_sha256 <> repeat('0', 64) THEN
            RAISE EXCEPTION 'Deontology chain error: genesis entry prev_entry_sha256 must be 64 zeros'
                USING ERRCODE = '23514';
        END IF;
    ELSE
        IF NEW.seq_number <> v_last_seq + 1 THEN
            RAISE EXCEPTION 'Deontology chain error: expected seq_number %, got %', v_last_seq + 1, NEW.seq_number
                USING ERRCODE = '23514';
        END IF;
        IF NEW.prev_entry_sha256 <> v_last_hash THEN
            RAISE EXCEPTION 'Deontology chain error: prev_entry_sha256 does not match entry %', v_last_seq
                USING ERRCODE = '23514';
        END IF;
    END IF;

    -- Validate signing key ownership, epoch match, and active status.
    SELECT chamber_id, accreditation_epoch, status
      INTO v_key_chamber, v_key_epoch, v_key_status
      FROM chamber_keys
     WHERE key_id = NEW.sig_key_id;

    IF NOT FOUND THEN
        RAISE EXCEPTION 'Deontology key error: unknown key_id %', NEW.sig_key_id
            USING ERRCODE = '23503';
    END IF;

    IF v_key_chamber <> NEW.chamber_id OR v_key_epoch <> NEW.accreditation_epoch THEN
        RAISE EXCEPTION 'Deontology key error: key % does not match (%, epoch %)',
            NEW.sig_key_id, NEW.chamber_id, NEW.accreditation_epoch
            USING ERRCODE = '23514';
    END IF;

    IF v_key_status <> 'ACTIVE' THEN
        RAISE EXCEPTION 'Deontology key error: signing key % is % (only ACTIVE keys may sign)',
            NEW.sig_key_id, v_key_status
            USING ERRCODE = '42501';
    END IF;

    RETURN NEW;
END;
$$;

CREATE TRIGGER trg_attestations_before_insert
    BEFORE INSERT ON attestations
    FOR EACH ROW
    EXECUTE FUNCTION enforce_attestation_insert_invariants();

CREATE TRIGGER trg_attestations_immutable
    BEFORE UPDATE OR DELETE ON attestations
    FOR EACH ROW
    EXECUTE FUNCTION prevent_append_only_mutation();

-- -----------------------------------------------------------------------------
-- 6. Immutable Binary Merkle Tree Roots Log
-- -----------------------------------------------------------------------------

CREATE TABLE merkle_roots (
    seq_number   BIGINT PRIMARY KEY REFERENCES attestations(seq_number) ON DELETE RESTRICT,
    leaf_count   BIGINT NOT NULL,
    merkle_root  CHAR(64) NOT NULL,
    anchored_at  TIMESTAMPTZ NOT NULL DEFAULT now(),

    CONSTRAINT chk_merkle_leaf_count_match
        CHECK (leaf_count = seq_number),
    CONSTRAINT chk_merkle_roots_hex
        CHECK (merkle_root ~ '^[a-f0-9]{64}$')
);

CREATE TRIGGER trg_merkle_roots_immutable
    BEFORE UPDATE OR DELETE ON merkle_roots
    FOR EACH ROW
    EXECUTE FUNCTION prevent_append_only_mutation();

-- -----------------------------------------------------------------------------
-- 7. Analytical & Data-Minimized Public Views
-- -----------------------------------------------------------------------------

-- Public data-minimized view backing Deontology Status API (NO case_reference, NO tax_id).
CREATE VIEW v_public_entity_latest_status AS
SELECT DISTINCT ON (a.subject_lei)
    a.subject_lei           AS lei,
    a.status,
    a.unpaid_band_usd,
    a.collateral_executed,
    a.issued_at             AS last_verified_at,
    a.entry_id,
    a.seq_number,
    a.merkle_root,
    a.chamber_id            AS issuing_chamber_id,
    a.sig_key_id            AS key_id
FROM attestations a
ORDER BY a.subject_lei, a.seq_number DESC;

-- Anti-collusion rolling 365-day share per chamber (excludes governance quarantine entries).
CREATE VIEW v_chamber_annual_share AS
WITH counts AS (
    SELECT
        c.chamber_id,
        c.seat_jurisdiction_iso2,
        c.accreditation_active,
        COUNT(a.entry_id) FILTER (
            WHERE a.issued_at >= (now() - INTERVAL '365 days')
              AND NOT a.is_governance_quarantine
        ) AS annual_attestations
    FROM chambers c
    LEFT JOIN attestations a ON a.chamber_id = c.chamber_id
    WHERE NOT c.is_governance_signer
    GROUP BY c.chamber_id, c.seat_jurisdiction_iso2, c.accreditation_active
),
totals AS (
    SELECT COALESCE(SUM(annual_attestations), 0) AS total_annual
    FROM counts
)
SELECT
    counts.chamber_id,
    counts.seat_jurisdiction_iso2,
    counts.accreditation_active,
    counts.annual_attestations,
    totals.total_annual,
    ROUND(
        CASE
            WHEN totals.total_annual = 0 THEN 0.00
            ELSE (counts.annual_attestations::NUMERIC / totals.total_annual::NUMERIC) * 100.0
        END,
        2
    ) AS share_pct,
    CASE
        WHEN totals.total_annual = 0 THEN false
        ELSE (counts.annual_attestations::NUMERIC / totals.total_annual::NUMERIC) > 0.35
    END AS exceeds_35pct_cap
FROM counts
CROSS JOIN totals
ORDER BY counts.annual_attestations DESC, counts.chamber_id ASC;

-- Three-layer revenue telemetry summary (calculation only; zero balance-sheet custody).
CREATE VIEW v_revenue_metrics_summary AS
WITH layer1 AS (
    SELECT
        COALESCE((SELECT SUM(annual_base_fee_usd) FROM api_clients WHERE active), 0)::NUMERIC(18,2)
            AS api_base_annual_usd,
        COALESCE((SELECT SUM(fee_charged_usd) FROM api_query_logs WHERE NOT is_demo), 0)::NUMERIC(18,2)
            AS api_extra_queries_usd
),
layers23 AS (
    SELECT
        COUNT(*)::BIGINT AS total_contracts,
        COALESCE(SUM(contract_value_usd), 0)::NUMERIC(18,2) AS total_contract_volume_usd,
        COALESCE(SUM(contract_value_usd * bond_pct * (term_days::NUMERIC / 360.0)), 0)::NUMERIC(18,2)
            AS avg_simultaneous_exposure_usd,
        COALESCE(SUM(contract_value_usd * clearing_fee_rate), 0)::NUMERIC(18,2)
            AS clearing_fees_usd,
        COALESCE(SUM(contract_value_usd * bond_pct * (term_days::NUMERIC / 360.0) * actuarial_fee_rate), 0)::NUMERIC(18,2)
            AS actuarial_fronting_fees_usd
    FROM contracts
)
SELECT
    layer1.api_base_annual_usd,
    layer1.api_extra_queries_usd,
    (layer1.api_base_annual_usd + layer1.api_extra_queries_usd)::NUMERIC(18,2) AS layer1_total_usd,
    layers23.total_contracts,
    layers23.total_contract_volume_usd,
    layers23.avg_simultaneous_exposure_usd,
    layers23.clearing_fees_usd AS layer2_clearing_usd,
    layers23.actuarial_fronting_fees_usd AS layer3_actuarial_usd,
    (
        layer1.api_base_annual_usd
        + layer1.api_extra_queries_usd
        + layers23.clearing_fees_usd
        + layers23.actuarial_fronting_fees_usd
    )::NUMERIC(18,2) AS total_accrued_revenue_usd
FROM layer1
CROSS JOIN layers23;
