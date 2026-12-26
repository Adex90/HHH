use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    Json,
};
use chrono::{Duration, Timelike, Utc};
use deontology_crypto_core::{
    compute_root_hex, compute_salted_tax_id_hash, sha256_hex, sign_attestation, Attestation,
    AttestationStatus, CaseReference, ChamberKeyPair, EntityType, FinancialScope, IssuingChamber,
    Proof, SignatureBlock, SubjectEntity, UnpaidBandUsd, GENESIS_PREV_HASH,
};
use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::Row;
use uuid::Uuid;

use crate::{
    auth::{generate_api_key, require_admin},
    clauses::{build_optin_clause_text, ClauseParams},
    error::ApiError,
    routes::attestations::{attestation_status_to_sql, unpaid_band_to_sql},
    AppState,
};

#[derive(Debug, Serialize)]
pub struct DemoSeedResponse {
    pub already_seeded: bool,
    pub entities_seeded: usize,
    pub chambers_seeded: usize,
    pub contracts_seeded: usize,
    pub attestations_seeded: usize,
    pub demo_api_key: Option<String>,
    pub signing_key_custody_note: &'static str,
    pub sample_leis: Vec<&'static str>,
}

/// `POST /v1/demo/seed` — Idempotent cryptographic sample dataset (blocked unless `DEMO_MODE=true`).
pub async fn seed_demo_data(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<(StatusCode, Json<DemoSeedResponse>), ApiError> {
    if !state.config.demo_mode {
        return Err(ApiError::forbidden(
            "DEMO_MODE_DISABLED",
            "POST /v1/demo/seed is disabled when DEMO_MODE=false",
        ));
    }
    require_admin(&headers, &state)?;

    let sample_leis = vec![
        "5493001KJTIIGC8Y1R12",
        "5493008H4K3J9L2M1N34",
        "5493007P2Q5R8S1T4U56",
    ];

    let mut tx = state.pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(704202601)")
        .execute(&mut *tx)
        .await?;

    let existing_att_count: i64 = sqlx::query_scalar("SELECT COUNT(*)::BIGINT FROM attestations")
        .fetch_one(&mut *tx)
        .await?;
    if existing_att_count > 0 {
        tx.commit().await?;
        return Ok((
            StatusCode::OK,
            Json(DemoSeedResponse {
                already_seeded: true,
                entities_seeded: 0,
                chambers_seeded: 0,
                contracts_seeded: 0,
                attestations_seeded: 0,
                demo_api_key: None,
                signing_key_custody_note:
                    "Ledger already contains attestations; existing state preserved.",
                sample_leis,
            }),
        ));
    }

    // 1. Seed 3 LEGAL_ENTITY records.
    let pepper = &state.config.tax_id_pepper_hex;
    let entity_specs = [
        ("5493001KJTIIGC8Y1R12", "Alpha Industrial AG", "CH", "CHE-123.456.789"),
        ("5493008H4K3J9L2M1N34", "Meridian Supply S.A. de C.V.", "MX", "MSU240115AB1"),
        ("5493007P2Q5R8S1T4U56", "Helios Logistics Pte. Ltd.", "SG", "202012345K"),
    ];

    let mut entity_ids = Vec::with_capacity(entity_specs.len());
    let mut entity_tax_hashes = Vec::with_capacity(entity_specs.len());
    for (lei, name, iso2, tax_id) in entity_specs {
        let tax_hash = compute_salted_tax_id_hash(tax_id, pepper)?;
        let id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO entities (entity_type, lei, legal_name, jurisdiction_iso2, tax_id_salted_sha256)
            VALUES ('LEGAL_ENTITY'::entity_type_enum, $1, $2, $3, $4)
            ON CONFLICT (lei) DO UPDATE SET legal_name = EXCLUDED.legal_name
            RETURNING id
            "#,
        )
        .bind(lei)
        .bind(name)
        .bind(iso2)
        .bind(&tax_hash)
        .fetch_one(&mut *tx)
        .await?;
        let actual_tax_hash: String =
            sqlx::query_scalar("SELECT tax_id_salted_sha256 FROM entities WHERE id = $1")
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
        entity_ids.push(id);
        entity_tax_hashes.push(actual_tax_hash);
    }

    // 2. Seed 3 accredited chambers + 1 governance signer chamber with ephemeral Ed25519 keys.
    let kp_sg = ChamberKeyPair::generate();
    let kp_ch = ChamberKeyPair::generate();
    let kp_gb = ChamberKeyPair::generate();
    let kp_gov = ChamberKeyPair::generate();

    let chambers = [
        ("CHAMBER-SG-001", "Singapore Mercantile Arbitration Chamber", "SG", 12, false, "chamber-sg-001-ed25519-2026", &kp_sg),
        ("CHAMBER-CH-001", "Zurich Cross-Border Commercial Chamber", "CH", 18, false, "chamber-ch-001-ed25519-2026", &kp_ch),
        ("CHAMBER-GB-001", "London Maritime & Trade Arbitration Court", "GB", 22, false, "chamber-gb-001-ed25519-2026", &kp_gb),
        ("CHAMBER-GOV-001", "Deontology Registry Governance Council", "CH", 0, true, "chamber-gov-001-ed25519-2026", &kp_gov),
    ];

    for (cid, name, seat, yrs, is_gov, kid, kp) in chambers {
        sqlx::query(
            r#"
            INSERT INTO chambers (chamber_id, legal_name, seat_jurisdiction_iso2, years_operating, is_governance_signer)
            VALUES ($1, $2, $3, $4, $5)
            ON CONFLICT (chamber_id) DO NOTHING
            "#,
        )
        .bind(cid)
        .bind(name)
        .bind(seat)
        .bind(yrs)
        .bind(is_gov)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            r#"
            INSERT INTO chamber_keys (key_id, chamber_id, accreditation_epoch, algorithm, public_key_b64url, status)
            VALUES ($1, $2, 1, 'Ed25519', $3, 'ACTIVE'::chamber_key_status_enum)
            ON CONFLICT (key_id) DO NOTHING
            "#,
        )
        .bind(kid)
        .bind(cid)
        .bind(kp.public_key_b64url())
        .execute(&mut *tx)
        .await?;
    }

    // 3. Seed 2 bilingual contracts (<= 500k => 1 arb; > 500k => 3 arbs) if empty.
    let existing_contracts: i64 = sqlx::query_scalar("SELECT COUNT(*)::BIGINT FROM contracts")
        .fetch_one(&mut *tx)
        .await?;
    let mut contracts_seeded = 0usize;
    let optin_hash_for_att: String;

    if existing_contracts == 0 {
        let clause_en = build_optin_clause_text(&ClauseParams {
            language_code: "en",
            client_lei: entity_specs[0].0,
            counterparty_lei: entity_specs[2].0,
            chamber_id: "CHAMBER-SG-001",
            chamber_name: "Singapore Mercantile Arbitration Chamber",
            seat_jurisdiction_iso2: "SG",
            governing_law: "Singapore International Arbitration Act",
            currency_iso4217: "USD",
            contract_value_usd: Decimal::new(25_000_000, 2),
            term_days: 90,
            bond_pct: Decimal::new(2000, 4),
            arbitrator_count: 1,
        });
        let hash_en = sha256_hex(clause_en.as_bytes());
        optin_hash_for_att = hash_en.clone();

        sqlx::query(
            r#"
            INSERT INTO contracts (
                client_entity_id, counterparty_entity_id, chamber_id, seat_jurisdiction_iso2,
                language_code, governing_law, currency_iso4217, contract_value_usd, term_days,
                bond_pct, clearing_fee_rate, actuarial_fee_rate, arbitrator_count,
                optin_clause_sha256, clause_package_text, collateral_status
            )
            VALUES (
                $1, $2, 'CHAMBER-SG-001', 'SG', 'en', 'Singapore International Arbitration Act',
                'USD', 250000.00, 90, 0.2000, 0.00350, 0.01000, 1, $3, $4,
                'COVERED'::collateral_status_enum
            )
            "#,
        )
        .bind(entity_ids[0])
        .bind(entity_ids[2])
        .bind(&hash_en)
        .bind(&clause_en)
        .execute(&mut *tx)
        .await?;

        let clause_es = build_optin_clause_text(&ClauseParams {
            language_code: "es",
            client_lei: entity_specs[1].0,
            counterparty_lei: entity_specs[0].0,
            chamber_id: "CHAMBER-CH-001",
            chamber_name: "Zurich Cross-Border Commercial Chamber",
            seat_jurisdiction_iso2: "CH",
            governing_law: "Codigo Suizo de Obligaciones / Ley de Derecho Internacional Privado",
            currency_iso4217: "USD",
            contract_value_usd: Decimal::new(120_000_000, 2),
            term_days: 180,
            bond_pct: Decimal::new(2000, 4),
            arbitrator_count: 3,
        });
        let hash_es = sha256_hex(clause_es.as_bytes());

        sqlx::query(
            r#"
            INSERT INTO contracts (
                client_entity_id, counterparty_entity_id, chamber_id, seat_jurisdiction_iso2,
                language_code, governing_law, currency_iso4217, contract_value_usd, term_days,
                bond_pct, clearing_fee_rate, actuarial_fee_rate, arbitrator_count,
                optin_clause_sha256, clause_package_text, collateral_status
            )
            VALUES (
                $1, $2, 'CHAMBER-CH-001', 'CH', 'es',
                'Codigo Suizo de Obligaciones / Ley de Derecho Internacional Privado',
                'USD', 1200000.00, 180, 0.2000, 0.00350, 0.01000, 3, $3, $4,
                'PENDING'::collateral_status_enum
            )
            "#,
        )
        .bind(entity_ids[1])
        .bind(entity_ids[0])
        .bind(&hash_es)
        .bind(&clause_es)
        .execute(&mut *tx)
        .await?;

        contracts_seeded = 2;
    } else {
        optin_hash_for_att = sha256_hex(b"demo-optin-clause");
    }

    // 4. Provision one Layer 1 API client if none exists yet.
    let existing_clients: i64 = sqlx::query_scalar("SELECT COUNT(*)::BIGINT FROM api_clients")
        .fetch_one(&mut *tx)
        .await?;
    let demo_api_key = if existing_clients == 0 {
        let (raw_key, key_hash) = generate_api_key();
        sqlx::query(
            r#"
            INSERT INTO api_clients (
                entity_id, api_key_sha256, annual_base_fee_usd, included_queries_per_year, extra_query_fee_usd
            )
            VALUES ($1, $2, 3000.00, 100, 25.00)
            "#,
        )
        .bind(entity_ids[0])
        .bind(&key_hash)
        .execute(&mut *tx)
        .await?;
        Some(raw_key)
    } else {
        None
    };

    // 5. Build, sign (RFC 8785 + RFC 7797/8037), chain, and anchor 4 attestations.
    //    CHAMBER-SG-001 signs 2/4 = 50% (demonstrates >35% anti-collusion warning).
    let now = Utc::now().with_nanosecond(0).unwrap_or_else(Utc::now);
    let award_finalized = now - Duration::days(45);
    let grace_expired = now - Duration::days(10); // 35 days after finalized (>30d Safe Harbor)

    let entry2_id = Uuid::new_v4();
    let specs: Vec<(
        Uuid,
        u64,
        Option<Uuid>,
        usize,
        &str,
        &str,
        &str,
        &ChamberKeyPair,
        AttestationStatus,
        UnpaidBandUsd,
        bool,
        Option<String>,
    )> = vec![
        (
            Uuid::new_v4(),
            1,
            None,
            0,
            "CHAMBER-SG-001",
            "SG",
            "chamber-sg-001-ed25519-2026",
            &kp_sg,
            AttestationStatus::CleanRecord,
            UnpaidBandUsd::None,
            false,
            None,
        ),
        (
            entry2_id,
            2,
            None,
            1,
            "CHAMBER-SG-001",
            "SG",
            "chamber-sg-001-ed25519-2026",
            &kp_sg,
            AttestationStatus::UnpaidFinalAward,
            UnpaidBandUsd::Band50k250k,
            false,
            None,
        ),
        (
            Uuid::new_v4(),
            3,
            None,
            2,
            "CHAMBER-CH-001",
            "CH",
            "chamber-ch-001-ed25519-2026",
            &kp_ch,
            AttestationStatus::BondExecuted,
            UnpaidBandUsd::Lt50k,
            true,
            None,
        ),
        (
            Uuid::new_v4(),
            4,
            Some(entry2_id),
            1,
            "CHAMBER-GB-001",
            "GB",
            "chamber-gb-001-ed25519-2026",
            &kp_gb,
            AttestationStatus::Settled,
            UnpaidBandUsd::None,
            false,
            Some(sha256_hex(b"demo-settlement-receipt-seq-4")),
        ),
    ];

    let mut prev_hash = GENESIS_PREV_HASH.to_string();
    let mut leaves: Vec<String> = Vec::with_capacity(specs.len());

    for (
        entry_id,
        seq,
        supersedes,
        entity_idx,
        chamber_id,
        seat_iso2,
        key_id,
        kp,
        status,
        band,
        collateral_executed,
        receipt_hash,
    ) in specs
    {
        let award_hash = sha256_hex(format!("demo-award-seq-{seq}").as_bytes());
        let notice_hash = sha256_hex(format!("demo-notice-seq-{seq}").as_bytes());
        let evidence_root = compute_root_hex(&[
            award_hash.as_bytes(),
            optin_hash_for_att.as_bytes(),
            notice_hash.as_bytes(),
        ]);

        // Fetch exact stored chamber key_id public key match note: we already inserted fresh keys
        // only when absent; ensure key matches what's in DB before signing.
        let db_pub: String =
            sqlx::query_scalar("SELECT public_key_b64url FROM chamber_keys WHERE key_id = $1")
                .bind(key_id)
                .fetch_one(&mut *tx)
                .await?;
        if db_pub != kp.public_key_b64url() {
            return Err(ApiError::conflict(
                "demo chambers already exist with different keys; reset DB or ingest via POST /v1/attestations",
            ));
        }

        let att = Attestation {
            schema_version: "1.0.0".to_string(),
            entry_id,
            seq_number: seq,
            prev_entry_sha256: prev_hash.clone(),
            issued_at: now - Duration::days((4 - seq) as i64),
            supersedes_entry_id: supersedes,
            subject_entity: SubjectEntity {
                entity_type: EntityType::LegalEntity,
                lei: entity_specs[entity_idx].0.to_string(),
                jurisdiction_iso2: entity_specs[entity_idx].2.to_string(),
                tax_id_salted_sha256: entity_tax_hashes[entity_idx].clone(),
            },
            issuing_chamber: IssuingChamber {
                chamber_id: chamber_id.to_string(),
                accreditation_epoch: 1,
                seat_jurisdiction_iso2: seat_iso2.to_string(),
            },
            case_reference: CaseReference {
                award_sha256: award_hash,
                optin_clause_sha256: optin_hash_for_att.clone(),
                award_finalized_at: award_finalized,
                grace_period_expired_at: grace_expired,
            },
            status,
            financial_scope: FinancialScope {
                currency_iso4217: "USD".to_string(),
                unpaid_band_usd: band,
                collateral_executed,
            },
            proof: Proof {
                merkle_root: evidence_root,
                notice_delivery_sha256: notice_hash,
                settlement_receipt_sha256: receipt_hash,
            },
            signature: SignatureBlock {
                alg: "Ed25519".to_string(),
                key_id: key_id.to_string(),
                jws_detached: String::new(),
            },
        };

        let envelope = sign_attestation(att, kp)?;
        let seq_i64 = seq as i64;

        let _row = sqlx::query(
            r#"
            INSERT INTO attestations (
                entry_id, seq_number, prev_entry_sha256, entry_sha256, schema_version,
                issued_at, supersedes_entry_id,
                entity_type, subject_lei, subject_jurisdiction_iso2, tax_id_salted_sha256,
                chamber_id, accreditation_epoch, seat_jurisdiction_iso2,
                award_sha256, optin_clause_sha256, award_finalized_at, grace_period_expired_at,
                status, currency_iso4217, unpaid_band_usd, collateral_executed,
                merkle_root, notice_delivery_sha256, settlement_receipt_sha256,
                sig_alg, sig_key_id, sig_jws_detached,
                canonical_payload_text, is_governance_quarantine
            )
            VALUES (
                $1, $2, $3, $4, $5,
                $6, $7,
                'LEGAL_ENTITY'::entity_type_enum, $8, $9, $10,
                $11, $12, $13,
                $14, $15, $16, $17,
                $18::attestation_status_enum, $19, $20::unpaid_band_enum, $21,
                $22, $23, $24,
                $25, $26, $27,
                $28, false
            )
            RETURNING entry_id
            "#,
        )
        .bind(envelope.attestation.entry_id)
        .bind(seq_i64)
        .bind(&envelope.attestation.prev_entry_sha256)
        .bind(&envelope.entry_sha256)
        .bind(&envelope.attestation.schema_version)
        .bind(envelope.attestation.issued_at)
        .bind(envelope.attestation.supersedes_entry_id)
        .bind(&envelope.attestation.subject_entity.lei)
        .bind(&envelope.attestation.subject_entity.jurisdiction_iso2)
        .bind(&envelope.attestation.subject_entity.tax_id_salted_sha256)
        .bind(&envelope.attestation.issuing_chamber.chamber_id)
        .bind(1i32)
        .bind(&envelope.attestation.issuing_chamber.seat_jurisdiction_iso2)
        .bind(&envelope.attestation.case_reference.award_sha256)
        .bind(&envelope.attestation.case_reference.optin_clause_sha256)
        .bind(envelope.attestation.case_reference.award_finalized_at)
        .bind(envelope.attestation.case_reference.grace_period_expired_at)
        .bind(attestation_status_to_sql(envelope.attestation.status))
        .bind(&envelope.attestation.financial_scope.currency_iso4217)
        .bind(unpaid_band_to_sql(
            envelope.attestation.financial_scope.unpaid_band_usd,
        ))
        .bind(envelope.attestation.financial_scope.collateral_executed)
        .bind(&envelope.attestation.proof.merkle_root)
        .bind(&envelope.attestation.proof.notice_delivery_sha256)
        .bind(&envelope.attestation.proof.settlement_receipt_sha256)
        .bind(&envelope.attestation.signature.alg)
        .bind(&envelope.attestation.signature.key_id)
        .bind(&envelope.attestation.signature.jws_detached)
        .bind(&envelope.canonical_payload_text)
        .fetch_one(&mut *tx)
        .await?;

        leaves.push(envelope.canonical_payload_text);
        let slices: Vec<&[u8]> = leaves.iter().map(|s| s.as_bytes()).collect();
        let ledger_root = compute_root_hex(&slices);

        sqlx::query(
            "INSERT INTO merkle_roots (seq_number, leaf_count, merkle_root) VALUES ($1, $2, $3)",
        )
        .bind(seq_i64)
        .bind(seq_i64)
        .bind(&ledger_root)
        .execute(&mut *tx)
        .await?;

        prev_hash = envelope.entry_sha256;
    }

    // Touch Row import check isn't unused — verify final head via query.
    let head_row = sqlx::query("SELECT seq_number FROM merkle_roots ORDER BY seq_number DESC LIMIT 1")
        .fetch_one(&mut *tx)
        .await?;
    let anchored_total: i64 = head_row.try_get("seq_number")?;

    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(DemoSeedResponse {
            already_seeded: false,
            entities_seeded: 3,
            chambers_seeded: 4,
            contracts_seeded,
            attestations_seeded: anchored_total as usize,
            demo_api_key,
            signing_key_custody_note:
                "Demo Ed25519 signing keys were generated ephemerally in memory and discarded after signing; only public keys were persisted.",
            sample_leis,
        }),
    ))
}
