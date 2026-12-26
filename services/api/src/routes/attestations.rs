use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use chrono::{DateTime, Utc};
use deontology_crypto_core::{
    compute_root_hex, ct_eq_sha256_hex, generate_inclusion_proof, parse_public_key_b64url,
    validate_attestation_invariants, validate_attestation_json, verify_chain_link,
    verify_inclusion_proof, verify_signed_attestation_json, verify_stored_attestation_record,
    Attestation, AttestationStatus, MerkleInclusionProof, UnpaidBandUsd,
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::Row;
use uuid::Uuid;

use crate::{
    auth::{meter_status_query, require_admin},
    error::ApiError,
    validation::validate_lei,
    AppState,
};

#[derive(Debug, Deserialize)]
pub struct IngestAttestationQuery {
    #[serde(default)]
    pub governance_quarantine: bool,
}

#[derive(Debug, Serialize)]
pub struct IngestAttestationResponse {
    pub entry_id: Uuid,
    pub seq_number: i64,
    pub prev_entry_sha256: String,
    pub entry_sha256: String,
    pub evidence_merkle_root: String,
    pub ledger_merkle_root: String,
    pub status: AttestationStatus,
    pub is_governance_quarantine: bool,
    pub chamber_id: String,
    pub key_id: String,
}

#[derive(Debug, Serialize)]
pub struct StoredAttestationResponse {
    pub entry_id: Uuid,
    pub seq_number: i64,
    pub prev_entry_sha256: String,
    pub entry_sha256: String,
    pub evidence_merkle_root: String,
    pub ledger_merkle_root: String,
    pub is_governance_quarantine: bool,
    pub ingested_at: DateTime<Utc>,
    pub attestation: Value,
}

#[derive(Debug, Deserialize)]
pub struct ProofQuery {
    pub at_seq: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct InclusionProofResponse {
    pub entry_id: Uuid,
    pub seq_number: i64,
    pub prev_entry_sha256: String,
    pub entry_sha256: String,
    pub evidence_merkle_root: String,
    pub anchored_seq_number: i64,
    pub anchored_merkle_root: String,
    pub verified_server_side: bool,
    pub proof: MerkleInclusionProof,
}

#[derive(Debug, Serialize)]
pub struct LedgerVerificationIssue {
    pub entry_id: Option<Uuid>,
    pub seq_number: i64,
    pub check: &'static str,
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct LedgerVerifyResponse {
    pub valid: bool,
    pub entries_checked: usize,
    pub merkle_roots_checked: usize,
    pub latest_seq_number: Option<i64>,
    pub latest_entry_sha256: Option<String>,
    pub latest_merkle_root: Option<String>,
    pub historical_non_active_key_entries: usize,
    pub failures: Vec<LedgerVerificationIssue>,
}

/// Strictly data-minimized response backing the public Deontology Status API.
/// Contains ZERO `case_reference`, `award_sha256`, `optin_clause_sha256`, or `tax_id_salted_sha256`.
#[derive(Debug, Serialize)]
pub struct PublicEntityStatusResponse {
    pub lei: String,
    pub status: String,
    pub unpaid_band_usd: String,
    pub collateral_executed: bool,
    pub last_verified_at: DateTime<Utc>,
    pub entry_id: Uuid,
    pub seq_number: i64,
    pub evidence_merkle_root: String,
    pub issuing_chamber_id: String,
    pub key_id: String,
    pub metering: MeteringSummary,
}

#[derive(Debug, Serialize)]
pub struct MeteringSummary {
    pub query_id: i64,
    pub is_demo: bool,
    pub is_billable_extra: bool,
    pub fee_charged_usd: Decimal,
}

pub fn attestation_status_to_sql(status: AttestationStatus) -> &'static str {
    match status {
        AttestationStatus::CleanRecord => "CLEAN_RECORD",
        AttestationStatus::UnpaidFinalAward => "UNPAID_FINAL_AWARD",
        AttestationStatus::BondExecuted => "BOND_EXECUTED",
        AttestationStatus::DisputedExecution => "DISPUTED_EXECUTION",
        AttestationStatus::Settled => "SETTLED",
        AttestationStatus::Annulled => "ANNULLED",
    }
}

pub fn unpaid_band_to_sql(band: UnpaidBandUsd) -> &'static str {
    match band {
        UnpaidBandUsd::None => "NONE",
        UnpaidBandUsd::Lt50k => "LT_50K",
        UnpaidBandUsd::Band50k250k => "50K_250K",
        UnpaidBandUsd::Band250k1m => "250K_1M",
        UnpaidBandUsd::Gt1m => "GT_1M",
    }
}

/// `POST /v1/attestations` — Ingests a Draft 2020-12 validated, RFC 8785 canonicalized,
/// Ed25519 detached-JWS signed attestation into the append-only hash chain and RFC 6962 Merkle log.
pub async fn ingest_attestation(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<IngestAttestationQuery>,
    Json(raw_value): Json<Value>,
) -> Result<(StatusCode, Json<IngestAttestationResponse>), ApiError> {
    if query.governance_quarantine {
        require_admin(&headers, &state)?;
    }

    // Fail fast on schema or invariant errors before acquiring DB locks.
    validate_attestation_json(&raw_value)?;
    let parsed: Attestation = serde_json::from_value(raw_value.clone())
        .map_err(|e| ApiError::unprocessable("INVALID_ATTESTATION", e.to_string()))?;
    validate_attestation_invariants(&parsed)?;

    let seq_i64 = i64::try_from(parsed.seq_number).map_err(|_| {
        ApiError::unprocessable("INVALID_SEQ", "seq_number exceeds PostgreSQL BIGINT range")
    })?;
    let epoch_i32 = i32::try_from(parsed.issuing_chamber.accreditation_epoch).map_err(|_| {
        ApiError::unprocessable(
            "INVALID_EPOCH",
            "accreditation_epoch exceeds PostgreSQL INTEGER range",
        )
    })?;

    if query.governance_quarantine
        && (parsed.status != AttestationStatus::DisputedExecution
            || parsed.supersedes_entry_id.is_none())
    {
        return Err(ApiError::unprocessable(
            "INVALID_QUARANTINE_SHAPE",
            "governance quarantine requires status=DISPUTED_EXECUTION and non-null supersedes_entry_id",
        ));
    }

    let mut tx = state.pool.begin().await?;
    // Acquire the same advisory lock used by `enforce_attestation_insert_invariants()`
    // so chain-head checks, attestation append, and Merkle root computation are linearizable.
    sqlx::query("SELECT pg_advisory_xact_lock(704202601)")
        .execute(&mut *tx)
        .await?;

    // 1. Subject entity existence and metadata consistency check.
    let entity_row = sqlx::query(
        "SELECT jurisdiction_iso2, tax_id_salted_sha256 FROM entities WHERE lei = $1",
    )
    .bind(&parsed.subject_entity.lei)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| {
        ApiError::not_found(format!(
            "subject entity LEI '{}' is not onboarded",
            parsed.subject_entity.lei
        ))
    })?;

    let stored_iso2: String = entity_row.try_get("jurisdiction_iso2")?;
    let stored_tax_hash: String = entity_row.try_get("tax_id_salted_sha256")?;
    if stored_iso2 != parsed.subject_entity.jurisdiction_iso2 {
        return Err(ApiError::unprocessable(
            "ENTITY_METADATA_MISMATCH",
            "subject_entity.jurisdiction_iso2 does not match onboarded entity",
        ));
    }
    if !ct_eq_sha256_hex(
        &stored_tax_hash,
        &parsed.subject_entity.tax_id_salted_sha256,
    ) {
        return Err(ApiError::unprocessable(
            "ENTITY_METADATA_MISMATCH",
            "subject_entity.tax_id_salted_sha256 does not match onboarded entity",
        ));
    }

    // 2. Issuing chamber checks.
    let chamber_row = sqlx::query(
        r#"
        SELECT seat_jurisdiction_iso2, is_governance_signer, accreditation_active
          FROM chambers
         WHERE chamber_id = $1
        "#,
    )
    .bind(&parsed.issuing_chamber.chamber_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| {
        ApiError::not_found(format!(
            "issuing chamber '{}' not found",
            parsed.issuing_chamber.chamber_id
        ))
    })?;

    let seat_iso2: String = chamber_row.try_get("seat_jurisdiction_iso2")?;
    let is_gov_signer: bool = chamber_row.try_get("is_governance_signer")?;
    let accreditation_active: bool = chamber_row.try_get("accreditation_active")?;

    if !accreditation_active {
        return Err(ApiError::forbidden(
            "CHAMBER_INACTIVE",
            "issuing chamber accreditation is inactive",
        ));
    }
    if seat_iso2 != parsed.issuing_chamber.seat_jurisdiction_iso2 {
        return Err(ApiError::unprocessable(
            "CHAMBER_SEAT_MISMATCH",
            "issuing_chamber.seat_jurisdiction_iso2 does not match accredited chamber",
        ));
    }
    if query.governance_quarantine && !is_gov_signer {
        return Err(ApiError::forbidden(
            "GOVERNANCE_SIGNER_REQUIRED",
            "governance_quarantine attestations must be signed by a governance signer chamber",
        ));
    }

    // 3. Signing key lookup and active-epoch enforcement.
    let key_row = sqlx::query(
        r#"
        SELECT chamber_id, accreditation_epoch, public_key_b64url, status::TEXT AS status
          FROM chamber_keys
         WHERE key_id = $1
        "#,
    )
    .bind(&parsed.signature.key_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| {
        ApiError::not_found(format!("signing key '{}' not found", parsed.signature.key_id))
    })?;

    let key_chamber: String = key_row.try_get("chamber_id")?;
    let key_epoch: i32 = key_row.try_get("accreditation_epoch")?;
    let key_pubkey: String = key_row.try_get("public_key_b64url")?;
    let key_status: String = key_row.try_get("status")?;

    if key_chamber != parsed.issuing_chamber.chamber_id || key_epoch != epoch_i32 {
        return Err(ApiError::unprocessable(
            "KEY_EPOCH_MISMATCH",
            "signing key does not belong to the declared (chamber_id, accreditation_epoch)",
        ));
    }
    if key_status != "ACTIVE" {
        return Err(ApiError::forbidden(
            "KEY_NOT_ACTIVE",
            format!("signing key '{}' is '{key_status}'; only ACTIVE keys may sign", parsed.signature.key_id),
        ));
    }

    let verifying_key = parse_public_key_b64url(&key_pubkey)?;
    // Full schema + invariant + RFC 8785 + Ed25519 detached JWS verification.
    let envelope = verify_signed_attestation_json(&raw_value, &verifying_key)?;

    // 4. Chain-head verification.
    let prev_row = sqlx::query(
        "SELECT seq_number, entry_sha256 FROM attestations ORDER BY seq_number DESC LIMIT 1",
    )
    .fetch_optional(&mut *tx)
    .await?;

    let (prev_seq, prev_hash): (Option<u64>, Option<String>) = match prev_row {
        Some(r) => {
            let s: i64 = r.try_get("seq_number")?;
            let h: String = r.try_get("entry_sha256")?;
            (Some(s as u64), Some(h))
        }
        None => (None, None),
    };
    verify_chain_link(prev_seq, prev_hash.as_deref(), &envelope.attestation)?;

    if let Some(sup_id) = envelope.attestation.supersedes_entry_id {
        let sup_exists: Option<i64> =
            sqlx::query_scalar("SELECT seq_number FROM attestations WHERE entry_id = $1")
                .bind(sup_id)
                .fetch_optional(&mut *tx)
                .await?;
        if sup_exists.is_none() {
            return Err(ApiError::unprocessable(
                "MISSING_SUPERSEDED_ENTRY",
                format!("supersedes_entry_id '{sup_id}' does not exist in ledger"),
            ));
        }
    }

    let status_sql = attestation_status_to_sql(envelope.attestation.status);
    let band_sql = unpaid_band_to_sql(envelope.attestation.financial_scope.unpaid_band_usd);

    sqlx::query(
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
            $28, $29
        )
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
    .bind(epoch_i32)
    .bind(&envelope.attestation.issuing_chamber.seat_jurisdiction_iso2)
    .bind(&envelope.attestation.case_reference.award_sha256)
    .bind(&envelope.attestation.case_reference.optin_clause_sha256)
    .bind(envelope.attestation.case_reference.award_finalized_at)
    .bind(envelope.attestation.case_reference.grace_period_expired_at)
    .bind(status_sql)
    .bind(&envelope.attestation.financial_scope.currency_iso4217)
    .bind(band_sql)
    .bind(envelope.attestation.financial_scope.collateral_executed)
    .bind(&envelope.attestation.proof.merkle_root)
    .bind(&envelope.attestation.proof.notice_delivery_sha256)
    .bind(&envelope.attestation.proof.settlement_receipt_sha256)
    .bind(&envelope.attestation.signature.alg)
    .bind(&envelope.attestation.signature.key_id)
    .bind(&envelope.attestation.signature.jws_detached)
    .bind(&envelope.canonical_payload_text)
    .bind(query.governance_quarantine)
    .execute(&mut *tx)
    .await?;

    // 5. Compute and anchor the RFC 6962 ledger Merkle root over canonical_payload_text leaves.
    let leaves: Vec<String> = sqlx::query_scalar(
        "SELECT canonical_payload_text FROM attestations ORDER BY seq_number ASC",
    )
    .fetch_all(&mut *tx)
    .await?;

    let leaf_slices: Vec<&[u8]> = leaves.iter().map(|s| s.as_bytes()).collect();
    let ledger_merkle_root = compute_root_hex(&leaf_slices);

    sqlx::query(
        r#"
        INSERT INTO merkle_roots (seq_number, leaf_count, merkle_root)
        VALUES ($1, $2, $3)
        "#,
    )
    .bind(seq_i64)
    .bind(leaf_slices.len() as i64)
    .bind(&ledger_merkle_root)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok((
        StatusCode::CREATED,
        Json(IngestAttestationResponse {
            entry_id: envelope.attestation.entry_id,
            seq_number: seq_i64,
            prev_entry_sha256: envelope.attestation.prev_entry_sha256,
            entry_sha256: envelope.entry_sha256,
            evidence_merkle_root: envelope.attestation.proof.merkle_root,
            ledger_merkle_root,
            status: envelope.attestation.status,
            is_governance_quarantine: query.governance_quarantine,
            chamber_id: envelope.attestation.issuing_chamber.chamber_id,
            key_id: envelope.attestation.signature.key_id,
        }),
    ))
}

/// `GET /v1/attestations/:entry_id` — Retrieves the full signed attestation envelope (admin-scoped).
pub async fn get_attestation(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(entry_id): Path<Uuid>,
) -> Result<Json<StoredAttestationResponse>, ApiError> {
    require_admin(&headers, &state)?;

    let row = sqlx::query(
        r#"
        SELECT
            a.entry_id,
            a.seq_number,
            a.prev_entry_sha256,
            a.entry_sha256,
            a.merkle_root AS evidence_merkle_root,
            m.merkle_root AS ledger_merkle_root,
            a.canonical_payload_text,
            a.sig_jws_detached,
            a.is_governance_quarantine,
            a.ingested_at
          FROM attestations a
          JOIN merkle_roots m ON m.seq_number = a.seq_number
         WHERE a.entry_id = $1
        "#,
    )
    .bind(entry_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| ApiError::not_found("attestation not found"))?;

    let canonical_payload_text: String = row.try_get("canonical_payload_text")?;
    let sig_jws_detached: String = row.try_get("sig_jws_detached")?;

    let mut attestation: Value = serde_json::from_str(&canonical_payload_text)
        .map_err(|e| ApiError::internal(format!("stored canonical JSON invalid: {e}")))?;
    if let Some(sig_obj) = attestation
        .get_mut("signature")
        .and_then(Value::as_object_mut)
    {
        sig_obj.insert("jws_detached".to_string(), Value::String(sig_jws_detached));
    }

    Ok(Json(StoredAttestationResponse {
        entry_id: row.try_get("entry_id")?,
        seq_number: row.try_get("seq_number")?,
        prev_entry_sha256: row.try_get("prev_entry_sha256")?,
        entry_sha256: row.try_get("entry_sha256")?,
        evidence_merkle_root: row.try_get("evidence_merkle_root")?,
        ledger_merkle_root: row.try_get("ledger_merkle_root")?,
        is_governance_quarantine: row.try_get("is_governance_quarantine")?,
        ingested_at: row.try_get("ingested_at")?,
        attestation,
    }))
}

/// `GET /v1/proofs/:entry_id` — Returns a public, data-minimized RFC 6962 Merkle inclusion proof.
pub async fn get_merkle_proof(
    State(state): State<AppState>,
    Path(entry_id): Path<Uuid>,
    Query(query): Query<ProofQuery>,
) -> Result<Json<InclusionProofResponse>, ApiError> {
    let entry_row = sqlx::query(
        r#"
        SELECT seq_number, prev_entry_sha256, entry_sha256, merkle_root AS evidence_merkle_root
          FROM attestations
         WHERE entry_id = $1
        "#,
    )
    .bind(entry_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| ApiError::not_found("attestation not found"))?;

    let entry_seq: i64 = entry_row.try_get("seq_number")?;
    let prev_entry_sha256: String = entry_row.try_get("prev_entry_sha256")?;
    let entry_sha256: String = entry_row.try_get("entry_sha256")?;
    let evidence_merkle_root: String = entry_row.try_get("evidence_merkle_root")?;

    let root_row = match query.at_seq {
        Some(target) => {
            if target < entry_seq {
                return Err(ApiError::unprocessable(
                    "INVALID_ANCHOR_SEQ",
                    format!("at_seq ({target}) must be >= entry seq_number ({entry_seq})"),
                ));
            }
            sqlx::query("SELECT seq_number, merkle_root FROM merkle_roots WHERE seq_number = $1")
                .bind(target)
                .fetch_optional(&state.pool)
                .await?
                .ok_or_else(|| ApiError::not_found("anchored Merkle root snapshot not found"))?
        }
        None => sqlx::query(
            "SELECT seq_number, merkle_root FROM merkle_roots ORDER BY seq_number DESC LIMIT 1",
        )
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| ApiError::not_found("no anchored Merkle roots found"))?,
    };

    let anchored_seq: i64 = root_row.try_get("seq_number")?;
    let anchored_merkle_root: String = root_row.try_get("merkle_root")?;

    let leaves: Vec<String> = sqlx::query_scalar(
        "SELECT canonical_payload_text FROM attestations WHERE seq_number <= $1 ORDER BY seq_number ASC",
    )
    .bind(anchored_seq)
    .fetch_all(&state.pool)
    .await?;

    let leaf_slices: Vec<&[u8]> = leaves.iter().map(|s| s.as_bytes()).collect();
    let leaf_index = (entry_seq - 1) as usize;
    let proof = generate_inclusion_proof(&leaf_slices, leaf_index)?;
    verify_inclusion_proof(leaf_slices[leaf_index], &proof, &anchored_merkle_root)?;

    Ok(Json(InclusionProofResponse {
        entry_id,
        seq_number: entry_seq,
        prev_entry_sha256,
        entry_sha256,
        evidence_merkle_root,
        anchored_seq_number: anchored_seq,
        anchored_merkle_root,
        verified_server_side: true,
        proof,
    }))
}

/// `GET /v1/ledger/verify` — Full public cryptographic audit of hash chain, Ed25519 signatures, and Merkle roots.
pub async fn verify_ledger(
    State(state): State<AppState>,
) -> Result<Json<LedgerVerifyResponse>, ApiError> {
    let rows = sqlx::query(
        r#"
        SELECT
            a.entry_id,
            a.seq_number,
            a.prev_entry_sha256,
            a.entry_sha256,
            a.canonical_payload_text,
            a.sig_jws_detached,
            k.public_key_b64url,
            k.status::TEXT AS key_status
          FROM attestations a
          JOIN chamber_keys k ON k.key_id = a.sig_key_id
         ORDER BY a.seq_number ASC
        "#,
    )
    .fetch_all(&state.pool)
    .await?;

    let root_rows = sqlx::query(
        "SELECT seq_number, leaf_count, merkle_root FROM merkle_roots ORDER BY seq_number ASC",
    )
    .fetch_all(&state.pool)
    .await?;

    let mut roots_by_seq = std::collections::HashMap::with_capacity(root_rows.len());
    for rr in &root_rows {
        let s: i64 = rr.try_get("seq_number")?;
        let lc: i64 = rr.try_get("leaf_count")?;
        let mr: String = rr.try_get("merkle_root")?;
        roots_by_seq.insert(s, (lc, mr));
    }

    let mut failures = Vec::new();
    let mut leaves: Vec<String> = Vec::with_capacity(rows.len());
    let mut prev_seq: Option<i64> = None;
    let mut prev_hash: Option<String> = None;
    let mut latest_merkle_root: Option<String> = None;
    let mut non_active_key_entries: usize = 0;

    for (idx, row) in rows.iter().enumerate() {
        let entry_id: Uuid = row.try_get("entry_id")?;
        let seq_number: i64 = row.try_get("seq_number")?;
        let row_prev_hash: String = row.try_get("prev_entry_sha256")?;
        let entry_sha256: String = row.try_get("entry_sha256")?;
        let canonical_payload_text: String = row.try_get("canonical_payload_text")?;
        let sig_jws_detached: String = row.try_get("sig_jws_detached")?;
        let pubkey_b64url: String = row.try_get("public_key_b64url")?;
        let key_status: String = row.try_get("key_status")?;

        if key_status != "ACTIVE" {
            non_active_key_entries += 1;
        }

        // 1. Gapless hash-chain continuity check.
        let expected_seq = (idx as i64) + 1;
        if seq_number != expected_seq {
            failures.push(LedgerVerificationIssue {
                entry_id: Some(entry_id),
                seq_number,
                check: "SEQ_GAPLESS",
                message: format!("expected seq_number {expected_seq}, got {seq_number}"),
            });
        }
        match (prev_seq, prev_hash.as_deref()) {
            (None, None) => {
                if !ct_eq_sha256_hex(&row_prev_hash, deontology_crypto_core::GENESIS_PREV_HASH) {
                    failures.push(LedgerVerificationIssue {
                        entry_id: Some(entry_id),
                        seq_number,
                        check: "GENESIS_PREV_HASH",
                        message: "genesis entry prev_entry_sha256 must be 64 zeros".to_string(),
                    });
                }
            }
            (Some(ps), Some(ph)) => {
                if seq_number != ps + 1 || !ct_eq_sha256_hex(&row_prev_hash, ph) {
                    failures.push(LedgerVerificationIssue {
                        entry_id: Some(entry_id),
                        seq_number,
                        check: "CHAIN_LINK",
                        message: format!("prev_entry_sha256 does not link cleanly to entry {ps}"),
                    });
                }
            }
            _ => {}
        }

        // 2. Stored entry digest + RFC 7797+8037 Ed25519 signature verification.
        match parse_public_key_b64url(&pubkey_b64url) {
            Ok(vk) => {
                if let Err(err) = verify_stored_attestation_record(
                    &canonical_payload_text,
                    &entry_sha256,
                    &sig_jws_detached,
                    &vk,
                ) {
                    failures.push(LedgerVerificationIssue {
                        entry_id: Some(entry_id),
                        seq_number,
                        check: "HASH_AND_SIGNATURE",
                        message: err.to_string(),
                    });
                }
            }
            Err(err) => {
                failures.push(LedgerVerificationIssue {
                    entry_id: Some(entry_id),
                    seq_number,
                    check: "PUBLIC_KEY_PARSE",
                    message: err.to_string(),
                });
            }
        }

        // 3. Running RFC 6962 Merkle root comparison.
        leaves.push(canonical_payload_text);
        let slices: Vec<&[u8]> = leaves.iter().map(|s| s.as_bytes()).collect();
        let computed_root = compute_root_hex(&slices);
        match roots_by_seq.get(&seq_number) {
            Some((lc, stored_root)) => {
                if *lc != (leaves.len() as i64) {
                    failures.push(LedgerVerificationIssue {
                        entry_id: Some(entry_id),
                        seq_number,
                        check: "MERKLE_LEAF_COUNT",
                        message: format!("leaf_count {lc} != {}", leaves.len()),
                    });
                }
                if !ct_eq_sha256_hex(&computed_root, stored_root) {
                    failures.push(LedgerVerificationIssue {
                        entry_id: Some(entry_id),
                        seq_number,
                        check: "MERKLE_ROOT",
                        message: "stored merkle_root does not match recomputed RFC 6962 root"
                            .to_string(),
                    });
                }
            }
            None => {
                failures.push(LedgerVerificationIssue {
                    entry_id: Some(entry_id),
                    seq_number,
                    check: "MERKLE_ROOT_MISSING",
                    message: format!("missing merkle_roots row for seq_number {seq_number}"),
                });
            }
        }

        latest_merkle_root = Some(computed_root);
        prev_seq = Some(seq_number);
        prev_hash = Some(entry_sha256);
    }

    if root_rows.len() != rows.len() {
        failures.push(LedgerVerificationIssue {
            entry_id: None,
            seq_number: 0,
            check: "MERKLE_ROOT_COUNT_MISMATCH",
            message: format!(
                "attestations count ({}) != merkle_roots count ({})",
                rows.len(),
                root_rows.len()
            ),
        });
    }

    Ok(Json(LedgerVerifyResponse {
        valid: failures.is_empty(),
        entries_checked: rows.len(),
        merkle_roots_checked: root_rows.len(),
        latest_seq_number: prev_seq,
        latest_entry_sha256: prev_hash,
        latest_merkle_root,
        historical_non_active_key_entries: non_active_key_entries,
        failures,
    }))
}

/// `GET /v1/status/:lei` and `GET /v1/entities/:lei/status` — Data-minimized Deontology Status API.
pub async fn get_entity_status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(lei_raw): Path<String>,
) -> Result<Json<PublicEntityStatusResponse>, ApiError> {
    let lei = validate_lei(&lei_raw)?;

    // Meter query first (commits immediately so even 404 lookups are accounted for).
    let receipt = meter_status_query(&headers, &state, &lei).await?;

    let row = sqlx::query(
        r#"
        SELECT
            lei,
            status::TEXT AS status,
            unpaid_band_usd::TEXT AS unpaid_band_usd,
            collateral_executed,
            last_verified_at,
            entry_id,
            seq_number,
            merkle_root,
            issuing_chamber_id,
            key_id
          FROM v_public_entity_latest_status
         WHERE lei = $1
        "#,
    )
    .bind(&lei)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| ApiError::not_found(format!("no attestation found for LEI '{lei}'")))?;

    Ok(Json(PublicEntityStatusResponse {
        lei: row.try_get("lei")?,
        status: row.try_get("status")?,
        unpaid_band_usd: row.try_get("unpaid_band_usd")?,
        collateral_executed: row.try_get("collateral_executed")?,
        last_verified_at: row.try_get("last_verified_at")?,
        entry_id: row.try_get("entry_id")?,
        seq_number: row.try_get("seq_number")?,
        evidence_merkle_root: row.try_get("merkle_root")?,
        issuing_chamber_id: row.try_get("issuing_chamber_id")?,
        key_id: row.try_get("key_id")?,
        metering: MeteringSummary {
            query_id: receipt.query_id,
            is_demo: receipt.is_demo,
            is_billable_extra: receipt.is_billable_extra,
            fee_charged_usd: receipt.fee_charged_usd,
        },
    }))
}
