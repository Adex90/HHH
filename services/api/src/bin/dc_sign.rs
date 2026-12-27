use std::collections::HashMap;
use std::env;

use chrono::{Duration, Timelike, Utc};
use deontology_crypto_core::{
    compute_root_hex, sha256_hex, sign_attestation, Attestation, AttestationStatus, CaseReference,
    ChamberKeyPair, EntityType, FinancialScope, IssuingChamber, Proof, SignatureBlock,
    SubjectEntity, UnpaidBandUsd,
};
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

#[derive(Serialize)]
struct ChamberKeyBundle {
    chamber_id: String,
    legal_name: String,
    seat_jurisdiction_iso2: String,
    years_operating: i32,
    is_governance_signer: bool,
    key_id: String,
    public_key_b64url: String,
}

#[derive(Serialize)]
struct SignedAttestationBundle {
    label: String,
    entry_id: Uuid,
    seq_number: u64,
    entry_sha256: String,
    issued_at: String,
    attestation: Value,
}

#[derive(Serialize)]
struct SeedBundle {
    chambers: Vec<ChamberKeyBundle>,
    attestations: Vec<SignedAttestationBundle>,
}

#[derive(Serialize)]
struct QuarantineBundle {
    cutoff_90d_iso: String,
    test_chamber: ChamberKeyBundle,
    gov_chamber: ChamberKeyBundle,
    stale_att: SignedAttestationBundle,
    recent_att: SignedAttestationBundle,
    bad_signer_quarantine_att: SignedAttestationBundle,
    gov_quarantine_att: SignedAttestationBundle,
    post_revoke_att: SignedAttestationBundle,
}

fn parse_flags(args: &[String]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut i = 0;
    while i + 1 < args.len() {
        if args[i].starts_with("--") {
            map.insert(args[i].clone(), args[i + 1].clone());
            i += 2;
        } else {
            i += 1;
        }
    }
    map
}

fn req<'a>(flags: &'a HashMap<String, String>, key: &str) -> Result<&'a str, String> {
    flags
        .get(key)
        .map(|s| s.as_str())
        .ok_or_else(|| format!("missing required flag {key}"))
}

fn build_signed(
    label: &str,
    entry_id: Uuid,
    seq_number: u64,
    prev_entry_sha256: &str,
    issued_at: chrono::DateTime<Utc>,
    supersedes_entry_id: Option<Uuid>,
    subject_lei: &str,
    subject_iso2: &str,
    subject_tax_hash: &str,
    chamber_id: &str,
    seat_iso2: &str,
    key_id: &str,
    kp: &ChamberKeyPair,
    optin_hash: &str,
    award_tag: &str,
    award_finalized_at: chrono::DateTime<Utc>,
    grace_period_expired_at: chrono::DateTime<Utc>,
    status: AttestationStatus,
    band: UnpaidBandUsd,
    collateral_executed: bool,
    receipt_hash: Option<String>,
) -> Result<SignedAttestationBundle, Box<dyn std::error::Error>> {
    let award_hash = sha256_hex(award_tag.as_bytes());
    let notice_hash = sha256_hex(format!("notice:{award_tag}").as_bytes());
    let evidence_root = compute_root_hex(&[
        award_hash.as_bytes(),
        optin_hash.as_bytes(),
        notice_hash.as_bytes(),
    ]);

    let att = Attestation {
        schema_version: "1.0.0".to_string(),
        entry_id,
        seq_number,
        prev_entry_sha256: prev_entry_sha256.to_string(),
        issued_at,
        supersedes_entry_id,
        subject_entity: SubjectEntity {
            entity_type: EntityType::LegalEntity,
            lei: subject_lei.to_string(),
            jurisdiction_iso2: subject_iso2.to_string(),
            tax_id_salted_sha256: subject_tax_hash.to_string(),
        },
        issuing_chamber: IssuingChamber {
            chamber_id: chamber_id.to_string(),
            accreditation_epoch: 1,
            seat_jurisdiction_iso2: seat_iso2.to_string(),
        },
        case_reference: CaseReference {
            award_sha256: award_hash,
            optin_clause_sha256: optin_hash.to_string(),
            award_finalized_at,
            grace_period_expired_at,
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

    let env = sign_attestation(att, kp)?;
    Ok(SignedAttestationBundle {
        label: label.to_string(),
        entry_id: env.attestation.entry_id,
        seq_number,
        entry_sha256: env.entry_sha256,
        issued_at: env.attestation.issued_at.to_rfc3339(),
        attestation: serde_json::to_value(&env.attestation)?,
    })
}

fn cmd_seed(flags: &HashMap<String, String>) -> Result<(), Box<dyn std::error::Error>> {
    let prev_seq: u64 = req(flags, "--prev-seq")?.parse()?;
    let prev_hash = req(flags, "--prev-hash")?;
    let optin_hash = req(flags, "--optin-hash")?;
    let suffix = flags
        .get("--key-suffix")
        .map(|s| s.as_str())
        .unwrap_or("2026-prod");

    let alpha_lei = req(flags, "--alpha-lei")?;
    let alpha_iso2 = req(flags, "--alpha-iso2")?;
    let alpha_tax = req(flags, "--alpha-tax-hash")?;
    let meridian_lei = req(flags, "--meridian-lei")?;
    let meridian_iso2 = req(flags, "--meridian-iso2")?;
    let meridian_tax = req(flags, "--meridian-tax-hash")?;
    let helios_lei = req(flags, "--helios-lei")?;
    let helios_iso2 = req(flags, "--helios-iso2")?;
    let helios_tax = req(flags, "--helios-tax-hash")?;

    let kp_sg = ChamberKeyPair::generate();
    let kp_ch = ChamberKeyPair::generate();
    let kp_mx = ChamberKeyPair::generate();
    let kp_gov = ChamberKeyPair::generate();

    let key_sg = format!("chamber-sg-001-{suffix}");
    let key_ch = format!("chamber-ch-001-{suffix}");
    let key_mx = format!("chamber-mx-001-{suffix}");
    let key_gov = format!("chamber-gov-001-{suffix}");

    let chambers = vec![
        ChamberKeyBundle {
            chamber_id: "CHAMBER-SG-001".to_string(),
            legal_name: "Singapore Mercantile Arbitration Chamber".to_string(),
            seat_jurisdiction_iso2: "SG".to_string(),
            years_operating: 12,
            is_governance_signer: false,
            key_id: key_sg.clone(),
            public_key_b64url: kp_sg.public_key_b64url(),
        },
        ChamberKeyBundle {
            chamber_id: "CHAMBER-CH-001".to_string(),
            legal_name: "Zurich Cross-Border Commercial Chamber".to_string(),
            seat_jurisdiction_iso2: "CH".to_string(),
            years_operating: 18,
            is_governance_signer: false,
            key_id: key_ch.clone(),
            public_key_b64url: kp_ch.public_key_b64url(),
        },
        ChamberKeyBundle {
            chamber_id: "CHAMBER-MX-001".to_string(),
            legal_name: "Mexico Cross-Border Commercial Chamber".to_string(),
            seat_jurisdiction_iso2: "MX".to_string(),
            years_operating: 10,
            is_governance_signer: false,
            key_id: key_mx.clone(),
            public_key_b64url: kp_mx.public_key_b64url(),
        },
        ChamberKeyBundle {
            chamber_id: "CHAMBER-GOV-001".to_string(),
            legal_name: "Deontology Registry Governance Council".to_string(),
            seat_jurisdiction_iso2: "CH".to_string(),
            years_operating: 0,
            is_governance_signer: true,
            key_id: key_gov.clone(),
            public_key_b64url: kp_gov.public_key_b64url(),
        },
    ];

    let now = Utc::now().with_nanosecond(0).unwrap_or_else(Utc::now);
    let award_fin = now - Duration::days(45);
    let grace_exp = now - Duration::days(10);

    // CHAMBER-SG-001 signs 2/4 = 50% (>35% anti-collusion warning demo)
    let a1 = build_signed(
        "CLEAN_RECORD",
        Uuid::new_v4(),
        prev_seq + 1,
        prev_hash,
        now - Duration::days(3),
        None,
        alpha_lei,
        alpha_iso2,
        alpha_tax,
        "CHAMBER-SG-001",
        "SG",
        &key_sg,
        &kp_sg,
        optin_hash,
        &format!("seed-award-{suffix}-1"),
        award_fin,
        grace_exp,
        AttestationStatus::CleanRecord,
        UnpaidBandUsd::None,
        false,
        None,
    )?;

    let a2 = build_signed(
        "UNPAID_FINAL_AWARD",
        Uuid::new_v4(),
        prev_seq + 2,
        &a1.entry_sha256,
        now - Duration::days(2),
        None,
        meridian_lei,
        meridian_iso2,
        meridian_tax,
        "CHAMBER-SG-001",
        "SG",
        &key_sg,
        &kp_sg,
        optin_hash,
        &format!("seed-award-{suffix}-2"),
        award_fin,
        grace_exp,
        AttestationStatus::UnpaidFinalAward,
        UnpaidBandUsd::Band50k250k,
        false,
        None,
    )?;

    let a3 = build_signed(
        "BOND_EXECUTED",
        Uuid::new_v4(),
        prev_seq + 3,
        &a2.entry_sha256,
        now - Duration::days(1),
        None,
        helios_lei,
        helios_iso2,
        helios_tax,
        "CHAMBER-CH-001",
        "CH",
        &key_ch,
        &kp_ch,
        optin_hash,
        &format!("seed-award-{suffix}-3"),
        award_fin,
        grace_exp,
        AttestationStatus::BondExecuted,
        UnpaidBandUsd::Lt50k,
        true,
        None,
    )?;

    let a4 = build_signed(
        "SETTLED",
        Uuid::new_v4(),
        prev_seq + 4,
        &a3.entry_sha256,
        now,
        Some(a2.entry_id),
        meridian_lei,
        meridian_iso2,
        meridian_tax,
        "CHAMBER-MX-001",
        "MX",
        &key_mx,
        &kp_mx,
        optin_hash,
        &format!("seed-award-{suffix}-4"),
        award_fin,
        grace_exp,
        AttestationStatus::Settled,
        UnpaidBandUsd::None,
        false,
        Some(sha256_hex(format!("seed-receipt-{suffix}-4").as_bytes())),
    )?;

    let bundle = SeedBundle {
        chambers,
        attestations: vec![a1, a2, a3, a4],
    };
    println!("{}", serde_json::to_string(&bundle)?);
    Ok(())
}

fn cmd_quarantine(flags: &HashMap<String, String>) -> Result<(), Box<dyn std::error::Error>> {
    let prev_seq: u64 = req(flags, "--prev-seq")?.parse()?;
    let prev_hash = req(flags, "--prev-hash")?;
    let entity_lei = req(flags, "--entity-lei")?;
    let entity_iso2 = req(flags, "--entity-iso2")?;
    let entity_tax = req(flags, "--entity-tax-hash")?;
    let optin_hash = req(flags, "--optin-hash")?;
    let suffix = req(flags, "--suffix")?;

    let kp_test = ChamberKeyPair::generate();
    let kp_gov = ChamberKeyPair::generate();

    let test_chamber_id = format!("CHAMBER-QT-{suffix}");
    let test_key_id = format!("chamber-qt-{suffix}");
    let gov_chamber_id = format!("CHAMBER-GOV-QT-{suffix}");
    let gov_key_id = format!("chamber-gov-qt-{suffix}");

    let test_chamber = ChamberKeyBundle {
        chamber_id: test_chamber_id.clone(),
        legal_name: format!("Quarantine Test Chamber {suffix}"),
        seat_jurisdiction_iso2: "MX".to_string(),
        years_operating: 8,
        is_governance_signer: false,
        key_id: test_key_id.clone(),
        public_key_b64url: kp_test.public_key_b64url(),
    };

    let gov_chamber = ChamberKeyBundle {
        chamber_id: gov_chamber_id.clone(),
        legal_name: format!("Quarantine Test Governance {suffix}"),
        seat_jurisdiction_iso2: "CH".to_string(),
        years_operating: 0,
        is_governance_signer: true,
        key_id: gov_key_id.clone(),
        public_key_b64url: kp_gov.public_key_b64url(),
    };

    let now = Utc::now().with_nanosecond(0).unwrap_or_else(Utc::now);
    let cutoff = now - Duration::days(90);

    // 1. Stale entry (120 days old -> outside 90-day quarantine window)
    let stale_att = build_signed(
        "STALE_OUTSIDE_90D",
        Uuid::new_v4(),
        prev_seq + 1,
        prev_hash,
        now - Duration::days(120),
        None,
        entity_lei,
        entity_iso2,
        entity_tax,
        &test_chamber_id,
        "MX",
        &test_key_id,
        &kp_test,
        optin_hash,
        &format!("qt-stale-{suffix}"),
        now - Duration::days(160),
        now - Duration::days(125),
        AttestationStatus::UnpaidFinalAward,
        UnpaidBandUsd::Band50k250k,
        false,
        None,
    )?;

    // 2. Recent entry (10 days old -> inside 90-day quarantine window)
    let recent_att = build_signed(
        "RECENT_INSIDE_90D",
        Uuid::new_v4(),
        prev_seq + 2,
        &stale_att.entry_sha256,
        now - Duration::days(10),
        None,
        entity_lei,
        entity_iso2,
        entity_tax,
        &test_chamber_id,
        "MX",
        &test_key_id,
        &kp_test,
        optin_hash,
        &format!("qt-recent-{suffix}"),
        now - Duration::days(50),
        now - Duration::days(15),
        AttestationStatus::UnpaidFinalAward,
        UnpaidBandUsd::Band50k250k,
        false,
        None,
    )?;

    // 3. Adversarial: non-governance signer attempting governance_quarantine=true (must be 403)
    let bad_signer_quarantine_att = build_signed(
        "BAD_SIGNER_QUARANTINE",
        Uuid::new_v4(),
        prev_seq + 3,
        &recent_att.entry_sha256,
        now,
        Some(recent_att.entry_id),
        entity_lei,
        entity_iso2,
        entity_tax,
        &test_chamber_id,
        "MX",
        &test_key_id,
        &kp_test,
        optin_hash,
        &format!("qt-bad-gov-{suffix}"),
        now - Duration::days(50),
        now - Duration::days(15),
        AttestationStatus::DisputedExecution,
        UnpaidBandUsd::None,
        false,
        None,
    )?;

    // 4. Valid governance quarantine superseding the in-window recent_att (must be 201)
    let gov_quarantine_att = build_signed(
        "GOV_QUARANTINE_90D",
        Uuid::new_v4(),
        prev_seq + 3,
        &recent_att.entry_sha256,
        now,
        Some(recent_att.entry_id),
        entity_lei,
        entity_iso2,
        entity_tax,
        &gov_chamber_id,
        "CH",
        &gov_key_id,
        &kp_gov,
        optin_hash,
        &format!("qt-gov-{suffix}"),
        now - Duration::days(50),
        now - Duration::days(15),
        AttestationStatus::DisputedExecution,
        UnpaidBandUsd::None,
        false,
        None,
    )?;

    // 5. Post-revocation attempt signed by the revoked test key (must be 403 KEY_NOT_ACTIVE)
    let post_revoke_att = build_signed(
        "POST_REVOKE_BLOCKED",
        Uuid::new_v4(),
        prev_seq + 4,
        &gov_quarantine_att.entry_sha256,
        now,
        None,
        entity_lei,
        entity_iso2,
        entity_tax,
        &test_chamber_id,
        "MX",
        &test_key_id,
        &kp_test,
        optin_hash,
        &format!("qt-post-revoke-{suffix}"),
        now - Duration::days(50),
        now - Duration::days(15),
        AttestationStatus::CleanRecord,
        UnpaidBandUsd::None,
        false,
        None,
    )?;

    let bundle = QuarantineBundle {
        cutoff_90d_iso: cutoff.to_rfc3339(),
        test_chamber,
        gov_chamber,
        stale_att,
        recent_att,
        bad_signer_quarantine_att,
        gov_quarantine_att,
        post_revoke_att,
    };
    println!("{}", serde_json::to_string(&bundle)?);
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first().map(|s| s.as_str()) else {
        return Err("usage: dc_sign <seed|quarantine> --flag value ...".into());
    };
    let flags = parse_flags(&args[1..]);
    match cmd {
        "seed" => cmd_seed(&flags),
        "quarantine" => cmd_quarantine(&flags),
        other => Err(format!("unknown subcommand: {other}").into()),
    }
}