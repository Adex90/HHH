use std::sync::OnceLock;

use chrono::{DateTime, Duration, Utc};
use ed25519_dalek::VerifyingKey;
use jsonschema::Validator;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::canonical::canonicalize_attestation_payload;
use crate::error::CryptoCoreError;
use crate::hash::{compute_entry_sha256, ct_eq_sha256_hex, is_valid_sha256_hex, GENESIS_PREV_HASH};
use crate::jws::{verify_detached, ChamberKeyPair};

/// Embedded Draft 2020-12 JSON Schema (`schemas/attestation.schema.json`).
pub const ATTESTATION_SCHEMA_JSON: &str =
    include_str!("../../../schemas/attestation.schema.json");

static ATTESTATION_VALIDATOR: OnceLock<Validator> = OnceLock::new();

fn attestation_validator() -> Result<&'static Validator, CryptoCoreError> {
    if let Some(v) = ATTESTATION_VALIDATOR.get() {
        return Ok(v);
    }
    let schema: Value = serde_json::from_str(ATTESTATION_SCHEMA_JSON)?;
    let validator = jsonschema::validator_for(&schema)
        .map_err(|e| CryptoCoreError::SchemaValidation(e.to_string()))?;
    let _ = ATTESTATION_VALIDATOR.set(validator);
    Ok(ATTESTATION_VALIDATOR
        .get()
        .expect("validator initialized in OnceLock"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EntityType {
    LegalEntity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AttestationStatus {
    CleanRecord,
    UnpaidFinalAward,
    BondExecuted,
    DisputedExecution,
    Settled,
    Annulled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnpaidBandUsd {
    #[serde(rename = "NONE")]
    None,
    #[serde(rename = "LT_50K")]
    Lt50k,
    #[serde(rename = "50K_250K")]
    Band50k250k,
    #[serde(rename = "250K_1M")]
    Band250k1m,
    #[serde(rename = "GT_1M")]
    Gt1m,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubjectEntity {
    pub entity_type: EntityType,
    pub lei: String,
    pub jurisdiction_iso2: String,
    pub tax_id_salted_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IssuingChamber {
    pub chamber_id: String,
    pub accreditation_epoch: u32,
    pub seat_jurisdiction_iso2: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseReference {
    pub award_sha256: String,
    pub optin_clause_sha256: String,
    pub award_finalized_at: DateTime<Utc>,
    pub grace_period_expired_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FinancialScope {
    pub currency_iso4217: String,
    pub unpaid_band_usd: UnpaidBandUsd,
    pub collateral_executed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proof {
    pub merkle_root: String,
    pub notice_delivery_sha256: String,
    // Always serialized (as JSON string or null) because `proof.required` includes it.
    pub settlement_receipt_sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignatureBlock {
    pub alg: String,
    pub key_id: String,
    pub jws_detached: String,
}

/// Complete verifiable B2B compliance attestation matching `schemas/attestation.schema.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attestation {
    pub schema_version: String,
    pub entry_id: Uuid,
    pub seq_number: u64,
    pub prev_entry_sha256: String,
    pub issued_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supersedes_entry_id: Option<Uuid>,
    pub subject_entity: SubjectEntity,
    pub issuing_chamber: IssuingChamber,
    pub case_reference: CaseReference,
    pub status: AttestationStatus,
    pub financial_scope: FinancialScope,
    pub proof: Proof,
    pub signature: SignatureBlock,
}

/// Output produced by signing or verifying an attestation, aligned with `attestations` columns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedAttestationEnvelope {
    pub attestation: Attestation,
    pub canonical_payload_text: String,
    pub entry_sha256: String,
}

/// Validates a raw `serde_json::Value` against the embedded Draft 2020-12 schema.
pub fn validate_attestation_json(instance: &Value) -> Result<(), CryptoCoreError> {
    let validator = attestation_validator()?;
    let errors: Vec<String> = validator
        .iter_errors(instance)
        .map(|err| err.to_string())
        .collect();
    if !errors.is_empty() {
        return Err(CryptoCoreError::SchemaValidation(errors.join("; ")));
    }
    Ok(())
}

/// Validates all domain and PostgreSQL-mirrored invariants on an attestation.
///
/// Does not verify the cryptographic signature; call `verify_signed_attestation` for full verification.
pub fn validate_attestation_invariants(att: &Attestation) -> Result<(), CryptoCoreError> {
    if att.schema_version != "1.0.0" {
        return Err(CryptoCoreError::InvalidAttestation(
            "schema_version must be '1.0.0'".to_string(),
        ));
    }

    if att.entry_id.get_version_num() != 4 {
        return Err(CryptoCoreError::InvalidAttestation(
            "entry_id must be a UUIDv4".to_string(),
        ));
    }

    if att.seq_number < 1 {
        return Err(CryptoCoreError::InvalidAttestation(
            "seq_number must be >= 1".to_string(),
        ));
    }

    if att.seq_number == 1 {
        if !ct_eq_sha256_hex(&att.prev_entry_sha256, GENESIS_PREV_HASH) {
            return Err(CryptoCoreError::ChainError(
                "genesis attestation (seq_number = 1) must have 64-zero prev_entry_sha256"
                    .to_string(),
            ));
        }
    } else if !is_valid_sha256_hex(&att.prev_entry_sha256)
        || ct_eq_sha256_hex(&att.prev_entry_sha256, GENESIS_PREV_HASH)
    {
        return Err(CryptoCoreError::ChainError(
            "non-genesis attestation must have valid non-zero prev_entry_sha256".to_string(),
        ));
    }

    if let Some(sup_id) = att.supersedes_entry_id {
        if sup_id.get_version_num() != 4 {
            return Err(CryptoCoreError::InvalidAttestation(
                "supersedes_entry_id must be a UUIDv4".to_string(),
            ));
        }
        if sup_id == att.entry_id {
            return Err(CryptoCoreError::InvalidAttestation(
                "attestation cannot supersede itself".to_string(),
            ));
        }
    }

    // Subject entity checks (`LEGAL_ENTITY` only).
    if att.subject_entity.entity_type != EntityType::LegalEntity {
        return Err(CryptoCoreError::InvalidAttestation(
            "only LEGAL_ENTITY subjects are allowed".to_string(),
        ));
    }
    if !is_valid_lei(&att.subject_entity.lei) {
        return Err(CryptoCoreError::InvalidAttestation(
            "subject_entity.lei must match ^[A-Z0-9]{18}[0-9]{2}$".to_string(),
        ));
    }
    if !is_valid_iso2(&att.subject_entity.jurisdiction_iso2) {
        return Err(CryptoCoreError::InvalidAttestation(
            "subject_entity.jurisdiction_iso2 must be 2 uppercase ASCII letters".to_string(),
        ));
    }
    if !is_valid_sha256_hex(&att.subject_entity.tax_id_salted_sha256) {
        return Err(CryptoCoreError::InvalidHash(
            "subject_entity.tax_id_salted_sha256 must be 64 lowercase hex chars".to_string(),
        ));
    }

    // Issuing chamber checks.
    let chamber_len = att.issuing_chamber.chamber_id.chars().count();
    if !(4..=64).contains(&chamber_len) {
        return Err(CryptoCoreError::InvalidAttestation(
            "issuing_chamber.chamber_id length must be 4..=64".to_string(),
        ));
    }
    if att.issuing_chamber.accreditation_epoch < 1
        || att.issuing_chamber.accreditation_epoch > i32::MAX as u32
    {
        return Err(CryptoCoreError::InvalidAttestation(
            "issuing_chamber.accreditation_epoch must fit positive PostgreSQL INTEGER".to_string(),
        ));
    }
    if !is_valid_iso2(&att.issuing_chamber.seat_jurisdiction_iso2) {
        return Err(CryptoCoreError::InvalidAttestation(
            "issuing_chamber.seat_jurisdiction_iso2 must be 2 uppercase ASCII letters".to_string(),
        ));
    }

    // Case reference and 30-day Safe Harbor rule.
    if !is_valid_sha256_hex(&att.case_reference.award_sha256) {
        return Err(CryptoCoreError::InvalidHash(
            "case_reference.award_sha256 must be 64 lowercase hex chars".to_string(),
        ));
    }
    if !is_valid_sha256_hex(&att.case_reference.optin_clause_sha256) {
        return Err(CryptoCoreError::InvalidHash(
            "case_reference.optin_clause_sha256 must be 64 lowercase hex chars".to_string(),
        ));
    }
    if att.status == AttestationStatus::UnpaidFinalAward {
        let min_expiry = att.case_reference.award_finalized_at + Duration::days(30);
        if att.case_reference.grace_period_expired_at < min_expiry {
            return Err(CryptoCoreError::InvalidAttestation(
                "30-day Safe Harbor violated: UNPAID_FINAL_AWARD requires grace_period_expired_at >= award_finalized_at + 30 days".to_string(),
            ));
        }
    }

    // Financial scope checks.
    if !is_valid_iso4217(&att.financial_scope.currency_iso4217) {
        return Err(CryptoCoreError::InvalidAttestation(
            "financial_scope.currency_iso4217 must be 3 uppercase ASCII letters".to_string(),
        ));
    }

    // Proof checks & SETTLED receipt requirement.
    if !is_valid_sha256_hex(&att.proof.merkle_root) {
        return Err(CryptoCoreError::InvalidHash(
            "proof.merkle_root must be 64 lowercase hex chars".to_string(),
        ));
    }
    if !is_valid_sha256_hex(&att.proof.notice_delivery_sha256) {
        return Err(CryptoCoreError::InvalidHash(
            "proof.notice_delivery_sha256 must be 64 lowercase hex chars".to_string(),
        ));
    }
    match &att.proof.settlement_receipt_sha256 {
        Some(receipt_hash) => {
            if !is_valid_sha256_hex(receipt_hash) {
                return Err(CryptoCoreError::InvalidHash(
                    "proof.settlement_receipt_sha256 must be 64 lowercase hex chars".to_string(),
                ));
            }
        }
        None if att.status == AttestationStatus::Settled => {
            return Err(CryptoCoreError::InvalidAttestation(
                "SETTLED attestation requires non-null proof.settlement_receipt_sha256".to_string(),
            ));
        }
        None => {}
    }

    // Signature metadata checks.
    if att.signature.alg != "Ed25519" {
        return Err(CryptoCoreError::InvalidAttestation(
            "signature.alg must be 'Ed25519'".to_string(),
        ));
    }
    let key_id_len = att.signature.key_id.chars().count();
    if !(8..=64).contains(&key_id_len) {
        return Err(CryptoCoreError::InvalidAttestation(
            "signature.key_id length must be 8..=64".to_string(),
        ));
    }

    Ok(())
}

/// Validates gapless hash-chain continuity relative to the previous ledger head.
pub fn verify_chain_link(
    prev_seq: Option<u64>,
    prev_entry_sha256: Option<&str>,
    current: &Attestation,
) -> Result<(), CryptoCoreError> {
    match (prev_seq, prev_entry_sha256) {
        (None, None) => {
            if current.seq_number != 1 {
                return Err(CryptoCoreError::ChainError(format!(
                    "genesis entry must have seq_number = 1, got {}",
                    current.seq_number
                )));
            }
            if !ct_eq_sha256_hex(&current.prev_entry_sha256, GENESIS_PREV_HASH) {
                return Err(CryptoCoreError::ChainError(
                    "genesis entry prev_entry_sha256 must be 64 zeros".to_string(),
                ));
            }
        }
        (Some(last_seq), Some(last_hash)) => {
            if current.seq_number != last_seq + 1 {
                return Err(CryptoCoreError::ChainError(format!(
                    "expected seq_number {}, got {}",
                    last_seq + 1,
                    current.seq_number
                )));
            }
            if !ct_eq_sha256_hex(&current.prev_entry_sha256, last_hash) {
                return Err(CryptoCoreError::ChainError(format!(
                    "prev_entry_sha256 does not match entry {last_seq}"
                )));
            }
        }
        _ => {
            return Err(CryptoCoreError::ChainError(
                "prev_seq and prev_entry_sha256 must either both be Some or both be None"
                    .to_string(),
            ));
        }
    }
    Ok(())
}

/// Validates invariants, computes RFC 8785 `canonical_payload_text` (excluding
/// `signature.jws_detached`), signs with Ed25519 detached JWS (RFC 7797+8037),
/// verifies the completed object against `schemas/attestation.schema.json`, and
/// returns the signed envelope with `entry_sha256`.
pub fn sign_attestation(
    mut attestation: Attestation,
    key_pair: &ChamberKeyPair,
) -> Result<SignedAttestationEnvelope, CryptoCoreError> {
    validate_attestation_invariants(&attestation)?;

    let raw_val = serde_json::to_value(&attestation)?;
    let canonical_payload_text = canonicalize_attestation_payload(&raw_val)?;
    let payload_bytes = canonical_payload_text.as_bytes();

    attestation.signature.jws_detached = key_pair.sign_detached(payload_bytes);
    let final_val = serde_json::to_value(&attestation)?;
    validate_attestation_json(&final_val)?;

    let entry_sha256 = compute_entry_sha256(payload_bytes);

    Ok(SignedAttestationEnvelope {
        attestation,
        canonical_payload_text,
        entry_sha256,
    })
}

/// Performs full verification: Draft 2020-12 schema check, domain invariants,
/// RFC 8785 canonicalization, RFC 7797+8037 Ed25519 strict verification, and
/// returns `canonical_payload_text` and `entry_sha256`.
pub fn verify_signed_attestation(
    attestation: &Attestation,
    verifying_key: &VerifyingKey,
) -> Result<SignedAttestationEnvelope, CryptoCoreError> {
    let raw_val = serde_json::to_value(attestation)?;
    validate_attestation_json(&raw_val)?;
    validate_attestation_invariants(attestation)?;

    let canonical_payload_text = canonicalize_attestation_payload(&raw_val)?;
    let payload_bytes = canonical_payload_text.as_bytes();

    verify_detached(
        verifying_key,
        &attestation.signature.jws_detached,
        payload_bytes,
    )?;

    let entry_sha256 = compute_entry_sha256(payload_bytes);

    Ok(SignedAttestationEnvelope {
        attestation: attestation.clone(),
        canonical_payload_text,
        entry_sha256,
    })
}

/// Validates and verifies a raw incoming JSON attestation `Value` directly,
/// preserving exact wire-level fields (such as explicit `supersedes_entry_id: null`).
pub fn verify_signed_attestation_json(
    raw_value: &Value,
    verifying_key: &VerifyingKey,
) -> Result<SignedAttestationEnvelope, CryptoCoreError> {
    validate_attestation_json(raw_value)?;
    let attestation: Attestation = serde_json::from_value(raw_value.clone())?;
    validate_attestation_invariants(&attestation)?;

    let canonical_payload_text = canonicalize_attestation_payload(raw_value)?;
    let payload_bytes = canonical_payload_text.as_bytes();

    verify_detached(
        verifying_key,
        &attestation.signature.jws_detached,
        payload_bytes,
    )?;

    let entry_sha256 = compute_entry_sha256(payload_bytes);

    Ok(SignedAttestationEnvelope {
        attestation,
        canonical_payload_text,
        entry_sha256,
    })
}

/// Re-verifies stored PostgreSQL attestation columns (`canonical_payload_text`,
/// `entry_sha256`, `sig_jws_detached`) without reconstructing JSON via `JSONB`.
pub fn verify_stored_attestation_record(
    canonical_payload_text: &str,
    expected_entry_sha256: &str,
    detached_jws: &str,
    verifying_key: &VerifyingKey,
) -> Result<(), CryptoCoreError> {
    let computed_hash = compute_entry_sha256(canonical_payload_text.as_bytes());
    if !ct_eq_sha256_hex(&computed_hash, expected_entry_sha256) {
        return Err(CryptoCoreError::ChainError(
            "stored entry_sha256 does not match SHA-256(canonical_payload_text)".to_string(),
        ));
    }
    verify_detached(
        verifying_key,
        detached_jws,
        canonical_payload_text.as_bytes(),
    )
}

fn is_valid_lei(lei: &str) -> bool {
    let bytes = lei.as_bytes();
    if bytes.len() != 20 {
        return false;
    }
    bytes[..18]
        .iter()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && bytes[18..].iter().all(|b| b.is_ascii_digit())
}

fn is_valid_iso2(code: &str) -> bool {
    let bytes = code.as_bytes();
    bytes.len() == 2 && bytes.iter().all(|b| b.is_ascii_uppercase())
}

fn is_valid_iso4217(code: &str) -> bool {
    let bytes = code.as_bytes();
    bytes.len() == 3 && bytes.iter().all(|b| b.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::sha256_hex;

    fn sample_attestation(
        seq: u64,
        prev: &str,
        status: AttestationStatus,
        grace_days: i64,
    ) -> Attestation {
        let finalized = DateTime::parse_from_rfc3339("2026-11-01T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let issued = finalized + Duration::days(35);
        let receipt = if status == AttestationStatus::Settled {
            Some(sha256_hex(b"receipt"))
        } else {
            None
        };

        Attestation {
            schema_version: "1.0.0".to_string(),
            entry_id: Uuid::parse_str("11111111-1111-4111-8111-111111111111").unwrap(),
            seq_number: seq,
            prev_entry_sha256: prev.to_string(),
            issued_at: issued,
            supersedes_entry_id: None,
            subject_entity: SubjectEntity {
                entity_type: EntityType::LegalEntity,
                lei: "5493001KJTIIGC8Y1R12".to_string(),
                jurisdiction_iso2: "CH".to_string(),
                tax_id_salted_sha256: sha256_hex(b"tax"),
            },
            issuing_chamber: IssuingChamber {
                chamber_id: "CHAMBER-SG-001".to_string(),
                accreditation_epoch: 1,
                seat_jurisdiction_iso2: "SG".to_string(),
            },
            case_reference: CaseReference {
                award_sha256: sha256_hex(b"award"),
                optin_clause_sha256: sha256_hex(b"optin"),
                award_finalized_at: finalized,
                grace_period_expired_at: finalized + Duration::days(grace_days),
            },
            status,
            financial_scope: FinancialScope {
                currency_iso4217: "USD".to_string(),
                unpaid_band_usd: UnpaidBandUsd::Band50k250k,
                collateral_executed: false,
            },
            proof: Proof {
                merkle_root: sha256_hex(b"root"),
                notice_delivery_sha256: sha256_hex(b"notice"),
                settlement_receipt_sha256: receipt,
            },
            signature: SignatureBlock {
                alg: "Ed25519".to_string(),
                key_id: "chamber-sg-001-ed25519-2026".to_string(),
                jws_detached: String::new(),
            },
        }
    }

    #[test]
    fn sign_verify_and_stored_record_roundtrip() {
        let kp = ChamberKeyPair::generate();
        let att = sample_attestation(1, GENESIS_PREV_HASH, AttestationStatus::UnpaidFinalAward, 30);
        let signed = sign_attestation(att, &kp).unwrap();

        let verified = verify_signed_attestation(&signed.attestation, &kp.verifying_key()).unwrap();
        assert_eq!(verified.entry_sha256, signed.entry_sha256);
        assert_eq!(verified.canonical_payload_text, signed.canonical_payload_text);

        let raw_val = serde_json::to_value(&signed.attestation).unwrap();
        let verified_raw =
            verify_signed_attestation_json(&raw_val, &kp.verifying_key()).unwrap();
        assert_eq!(verified_raw.entry_sha256, signed.entry_sha256);

        assert!(verify_stored_attestation_record(
            &signed.canonical_payload_text,
            &signed.entry_sha256,
            &signed.attestation.signature.jws_detached,
            &kp.verifying_key()
        )
        .is_ok());
    }

    #[test]
    fn rejects_safe_harbor_under_30_days() {
        let kp = ChamberKeyPair::generate();
        let att = sample_attestation(1, GENESIS_PREV_HASH, AttestationStatus::UnpaidFinalAward, 29);
        assert!(sign_attestation(att, &kp).is_err());
    }

    #[test]
    fn rejects_settled_without_receipt() {
        let kp = ChamberKeyPair::generate();
        let mut att = sample_attestation(1, GENESIS_PREV_HASH, AttestationStatus::Settled, 35);
        att.proof.settlement_receipt_sha256 = None;
        assert!(sign_attestation(att, &kp).is_err());
    }

    #[test]
    fn rejects_tampered_field_and_extra_json_property() {
        let kp = ChamberKeyPair::generate();
        let att = sample_attestation(1, GENESIS_PREV_HASH, AttestationStatus::CleanRecord, 35);
        let mut signed = sign_attestation(att, &kp).unwrap();

        let mut val = serde_json::to_value(&signed.attestation).unwrap();
        val["rogue_field"] = Value::String("not-allowed".to_string());
        assert!(validate_attestation_json(&val).is_err());

        signed.attestation.financial_scope.collateral_executed = true;
        assert!(verify_signed_attestation(&signed.attestation, &kp.verifying_key()).is_err());
    }

    #[test]
    fn verifies_chain_link_genesis_and_next() {
        let kp = ChamberKeyPair::generate();
        let g = sample_attestation(1, GENESIS_PREV_HASH, AttestationStatus::CleanRecord, 35);
        let signed_g = sign_attestation(g, &kp).unwrap();
        assert!(verify_chain_link(None, None, &signed_g.attestation).is_ok());

        let mut e2 = sample_attestation(
            2,
            &signed_g.entry_sha256,
            AttestationStatus::UnpaidFinalAward,
            30,
        );
        e2.entry_id = Uuid::parse_str("22222222-2222-4222-8222-222222222222").unwrap();
        assert!(verify_chain_link(Some(1), Some(&signed_g.entry_sha256), &e2).is_ok());

        e2.prev_entry_sha256 = sha256_hex(b"tampered");
        assert!(verify_chain_link(Some(1), Some(&signed_g.entry_sha256), &e2).is_err());
    }
}
