use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::error::CryptoCoreError;

/// Required `prev_entry_sha256` for the genesis attestation (`seq_number = 1`).
pub const GENESIS_PREV_HASH: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

/// Computes raw 32-byte SHA-256 digest.
pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher.finalize().into()
}

/// Computes lowercase 64-character hex SHA-256 digest.
pub fn sha256_hex(data: &[u8]) -> String {
    hex::encode(sha256_bytes(data))
}

/// Returns `true` strictly for 64-character lowercase hexadecimal SHA-256 strings.
pub fn is_valid_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Parses a strictly lowercase 64-character SHA-256 hex digest into 32 raw bytes.
pub fn parse_sha256_hex(value: &str) -> Result<[u8; 32], CryptoCoreError> {
    if !is_valid_sha256_hex(value) {
        return Err(CryptoCoreError::InvalidHash(format!(
            "expected 64 lowercase hex chars, got length {}",
            value.len()
        )));
    }
    let decoded = hex::decode(value)?;
    let bytes: [u8; 32] = decoded.try_into().map_err(|_| {
        CryptoCoreError::InvalidHash("decoded SHA-256 digest must be 32 bytes".to_string())
    })?;
    Ok(bytes)
}

/// Constant-time equality comparison for byte slices.
pub fn ct_eq_bytes(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    bool::from(a.ct_eq(b))
}

/// Constant-time equality comparison for two strictly lowercase SHA-256 hex strings.
pub fn ct_eq_sha256_hex(a: &str, b: &str) -> bool {
    if !is_valid_sha256_hex(a) || !is_valid_sha256_hex(b) {
        return false;
    }
    ct_eq_bytes(a.as_bytes(), b.as_bytes())
}

/// Computes `entry_sha256` directly over the exact RFC 8785 canonical UTF-8 payload bytes.
pub fn compute_entry_sha256(canonical_payload_utf8: &[u8]) -> String {
    sha256_hex(canonical_payload_utf8)
}

/// Computes salted/peppered tax ID hash matching `entities.tax_id_salted_sha256`.
///
/// Formula: `SHA-256(pepper_bytes || b":" || trim(uppercase(tax_id)).as_bytes())`.
/// `pepper_hex` must be a valid 32-byte (64-char) hexadecimal string.
pub fn compute_salted_tax_id_hash(
    tax_id: &str,
    pepper_hex: &str,
) -> Result<String, CryptoCoreError> {
    if pepper_hex.len() != 64 {
        return Err(CryptoCoreError::InvalidHash(
            "TAX_ID_PEPPER_HEX must be 64 hex chars (32 bytes)".to_string(),
        ));
    }
    let pepper = hex::decode(pepper_hex)?;
    if pepper.len() != 32 {
        return Err(CryptoCoreError::InvalidHash(
            "decoded pepper must be exactly 32 bytes".to_string(),
        ));
    }
    let normalized = tax_id.trim().to_ascii_uppercase();
    if normalized.is_empty() {
        return Err(CryptoCoreError::InvalidAttestation(
            "tax_id must not be empty".to_string(),
        ));
    }

    let mut hasher = Sha256::new();
    hasher.update(&pepper);
    hasher.update(b":");
    hasher.update(normalized.as_bytes());
    let digest: [u8; 32] = hasher.finalize().into();
    Ok(hex::encode(digest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn genesis_hash_is_valid_64_zeros() {
        assert_eq!(GENESIS_PREV_HASH.len(), 64);
        assert!(is_valid_sha256_hex(GENESIS_PREV_HASH));
        assert!(GENESIS_PREV_HASH.bytes().all(|b| b == b'0'));
    }

    #[test]
    fn sha256_empty_matches_standard_vector() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn rejects_uppercase_and_short_hex() {
        let upper = GENESIS_PREV_HASH.replace('0', "A");
        assert!(!is_valid_sha256_hex(&upper));
        assert!(!is_valid_sha256_hex("deadbeef"));
        assert!(parse_sha256_hex(&upper).is_err());
    }

    #[test]
    fn salted_tax_id_normalizes_whitespace_and_case() {
        let pepper = "0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20";
        let h1 = compute_salted_tax_id_hash("  che-123.456.789  ", pepper).unwrap();
        let h2 = compute_salted_tax_id_hash("CHE-123.456.789", pepper).unwrap();
        assert!(ct_eq_sha256_hex(&h1, &h2));
        assert_eq!(h1.len(), 64);
    }
}
