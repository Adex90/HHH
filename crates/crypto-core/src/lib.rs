//! Core cryptographic primitives and domain invariants for Deontology Clearing.
//!
//! Standards implemented:
//! - RFC 8785: JSON Canonicalization Scheme (JCS)
//! - RFC 7797 + RFC 8037: Unencoded detached compact JWS using EdDSA (Ed25519)
//! - RFC 6962: Domain-separated binary Merkle hash tree and audit inclusion proofs
//! - Draft 2020-12 JSON Schema validation against `schemas/attestation.schema.json`

pub mod attestation;
pub mod canonical;
pub mod error;
pub mod hash;
pub mod jws;
pub mod merkle;

pub use attestation::{
    sign_attestation, validate_attestation_invariants, validate_attestation_json,
    verify_chain_link, verify_signed_attestation, verify_signed_attestation_json,
    verify_stored_attestation_record, Attestation, AttestationStatus, CaseReference, EntityType,
    FinancialScope, IssuingChamber, Proof, SignatureBlock, SignedAttestationEnvelope,
    SubjectEntity, UnpaidBandUsd, ATTESTATION_SCHEMA_JSON,
};
pub use canonical::{canonicalize_attestation_payload, to_jcs_bytes, to_jcs_string};
pub use error::CryptoCoreError;
pub use hash::{
    compute_entry_sha256, compute_salted_tax_id_hash, ct_eq_bytes, ct_eq_sha256_hex,
    is_valid_sha256_hex, parse_sha256_hex, sha256_bytes, sha256_hex, GENESIS_PREV_HASH,
};
pub use jws::{
    encode_public_key_b64url, parse_public_key_b64url, verify_detached, ChamberKeyPair,
    PROTECTED_HEADER_B64URL, PROTECTED_HEADER_JSON,
};
pub use merkle::{
    compute_root, compute_root_hex, generate_inclusion_proof, hash_leaf, hash_node,
    verify_inclusion_proof, MerkleInclusionProof, ProofNode, ProofSide, LEAF_PREFIX, NODE_PREFIX,
};
