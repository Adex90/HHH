use std::fmt;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use rand::rngs::OsRng;
use serde_json::Value;

use crate::error::CryptoCoreError;

/// Exact RFC 7797 + RFC 8037 detached EdDSA protected header JSON.
pub const PROTECTED_HEADER_JSON: &str = r#"{"alg":"EdDSA","b64":false,"crit":["b64"]}"#;

/// Base64url (no-padding) encoding of `PROTECTED_HEADER_JSON`.
pub const PROTECTED_HEADER_B64URL: &str =
    "eyJhbGciOiJFZERTQSIsImI2NCI6ZmFsc2UsImNyaXQiOlsiYjY0Il19";

/// Ed25519 signing key wrapper for an accredited arbitration chamber epoch.
///
/// `Debug` intentionally redacts secret key bytes to avoid accidental leakage in logs.
pub struct ChamberKeyPair {
    signing_key: SigningKey,
}

impl fmt::Debug for ChamberKeyPair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChamberKeyPair")
            .field("public_key_b64url", &self.public_key_b64url())
            .field("secret_key", &"[REDACTED]")
            .finish()
    }
}

impl ChamberKeyPair {
    /// Generates a fresh Ed25519 keypair from OS cryptographic entropy.
    pub fn generate() -> Self {
        let signing_key = SigningKey::generate(&mut OsRng);
        Self { signing_key }
    }

    /// Reconstructs a keypair from a raw 32-byte Ed25519 secret seed.
    pub fn from_secret_bytes(secret: &[u8; 32]) -> Self {
        let signing_key = SigningKey::from_bytes(secret);
        Self { signing_key }
    }

    /// Returns the raw 32-byte Ed25519 secret seed (handle only in secure custody).
    pub fn secret_key_bytes(&self) -> [u8; 32] {
        self.signing_key.to_bytes()
    }

    /// Returns the Ed25519 verifying (public) key.
    pub fn verifying_key(&self) -> VerifyingKey {
        self.signing_key.verifying_key()
    }

    /// Returns the raw 32-byte public key encoded as 43-char Base64url without padding,
    /// matching `chamber_keys.public_key_b64url`.
    pub fn public_key_b64url(&self) -> String {
        encode_public_key_b64url(&self.verifying_key())
    }

    /// Signs arbitrary unencoded payload bytes using RFC 7797 (`b64: false`) + RFC 8037 (EdDSA)
    /// detached compact JWS format: `<protected_b64url>..<signature_b64url>`.
    pub fn sign_detached(&self, payload: &[u8]) -> String {
        let mut signing_input =
            Vec::with_capacity(PROTECTED_HEADER_B64URL.len() + 1 + payload.len());
        signing_input.extend_from_slice(PROTECTED_HEADER_B64URL.as_bytes());
        signing_input.push(b'.');
        signing_input.extend_from_slice(payload);

        let signature: Signature = self.signing_key.sign(&signing_input);
        let sig_b64 = URL_SAFE_NO_PAD.encode(signature.to_bytes());
        format!("{PROTECTED_HEADER_B64URL}..{sig_b64}")
    }
}

/// Encodes an Ed25519 public key into 43-character unpadded Base64url.
pub fn encode_public_key_b64url(verifying_key: &VerifyingKey) -> String {
    URL_SAFE_NO_PAD.encode(verifying_key.to_bytes())
}

/// Parses a 43-character unpadded Base64url raw 32-byte Ed25519 public key.
pub fn parse_public_key_b64url(encoded: &str) -> Result<VerifyingKey, CryptoCoreError> {
    if encoded.len() != 43 {
        return Err(CryptoCoreError::InvalidKey(format!(
            "expected 43 base64url chars for Ed25519 public key, got {}",
            encoded.len()
        )));
    }
    let decoded = URL_SAFE_NO_PAD.decode(encoded)?;
    let bytes: [u8; 32] = decoded.try_into().map_err(|_| {
        CryptoCoreError::InvalidKey("decoded Ed25519 public key must be 32 bytes".to_string())
    })?;
    VerifyingKey::from_bytes(&bytes)
        .map_err(|e| CryptoCoreError::InvalidKey(format!("invalid Ed25519 point: {e}")))
}

/// Verifies an RFC 7797 (`b64: false`) + RFC 8037 (EdDSA) detached compact JWS
/// against the exact unencoded `payload` bytes using `verify_strict`.
pub fn verify_detached(
    verifying_key: &VerifyingKey,
    detached_jws: &str,
    payload: &[u8],
) -> Result<(), CryptoCoreError> {
    let mut parts = detached_jws.split('.');
    let header_b64 = parts
        .next()
        .ok_or_else(|| CryptoCoreError::InvalidJws("missing protected header".to_string()))?;
    let empty_payload = parts
        .next()
        .ok_or_else(|| CryptoCoreError::InvalidJws("missing detached payload slot".to_string()))?;
    let sig_b64 = parts
        .next()
        .ok_or_else(|| CryptoCoreError::InvalidJws("missing signature segment".to_string()))?;
    if parts.next().is_some() {
        return Err(CryptoCoreError::InvalidJws(
            "compact JWS must contain exactly 3 dot-separated segments".to_string(),
        ));
    }

    if !empty_payload.is_empty() {
        return Err(CryptoCoreError::InvalidJws(
            "expected detached JWS with empty payload segment ('..')".to_string(),
        ));
    }

    validate_protected_header(header_b64)?;

    let sig_bytes_vec = URL_SAFE_NO_PAD.decode(sig_b64)?;
    let sig_bytes: [u8; 64] = sig_bytes_vec.try_into().map_err(|_| {
        CryptoCoreError::InvalidJws("Ed25519 signature must decode to 64 bytes".to_string())
    })?;
    let signature = Signature::from_bytes(&sig_bytes);

    let mut signing_input = Vec::with_capacity(header_b64.len() + 1 + payload.len());
    signing_input.extend_from_slice(header_b64.as_bytes());
    signing_input.push(b'.');
    signing_input.extend_from_slice(payload);

    verifying_key
        .verify_strict(&signing_input, &signature)
        .map_err(|e| CryptoCoreError::InvalidSignature(e.to_string()))
}

fn validate_protected_header(header_b64: &str) -> Result<(), CryptoCoreError> {
    let header_bytes = URL_SAFE_NO_PAD.decode(header_b64)?;
    let header_val: Value = serde_json::from_slice(&header_bytes)?;
    let header_obj = header_val.as_object().ok_or_else(|| {
        CryptoCoreError::InvalidJws("protected header must be a JSON object".to_string())
    })?;

    match header_obj.get("alg").and_then(Value::as_str) {
        Some("EdDSA") => {}
        _ => {
            return Err(CryptoCoreError::InvalidJws(
                "protected header 'alg' must be 'EdDSA'".to_string(),
            ));
        }
    }

    match header_obj.get("b64").and_then(Value::as_bool) {
        Some(false) => {}
        _ => {
            return Err(CryptoCoreError::InvalidJws(
                "protected header 'b64' must be boolean false (RFC 7797)".to_string(),
            ));
        }
    }

    let crit = header_obj
        .get("crit")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            CryptoCoreError::InvalidJws(
                "protected header 'crit' must be an array containing 'b64'".to_string(),
            )
        })?;

    if crit.is_empty() {
        return Err(CryptoCoreError::InvalidJws(
            "protected header 'crit' must not be empty".to_string(),
        ));
    }

    let mut has_b64 = false;
    for item in crit {
        match item.as_str() {
            Some("b64") => {
                if has_b64 {
                    return Err(CryptoCoreError::InvalidJws(
                        "duplicate 'b64' entry in protected header 'crit'".to_string(),
                    ));
                }
                has_b64 = true;
            }
            Some(other) => {
                return Err(CryptoCoreError::InvalidJws(format!(
                    "unsupported critical header parameter '{other}'"
                )));
            }
            None => {
                return Err(CryptoCoreError::InvalidJws(
                    "protected header 'crit' entries must be strings".to_string(),
                ));
            }
        }
    }

    if !has_b64 {
        return Err(CryptoCoreError::InvalidJws(
            "protected header 'crit' must include 'b64'".to_string(),
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_header_constant_matches_encoding() {
        assert_eq!(
            URL_SAFE_NO_PAD.encode(PROTECTED_HEADER_JSON.as_bytes()),
            PROTECTED_HEADER_B64URL
        );
    }

    #[test]
    fn sign_and_verify_detached_roundtrip() {
        let kp = ChamberKeyPair::generate();
        let pub_b64 = kp.public_key_b64url();
        assert_eq!(pub_b64.len(), 43);

        let payload = br#"{"status":"CLEAN_RECORD"}"#;
        let jws = kp.sign_detached(payload);
        assert!(jws.contains(".."));

        let parsed_vk = parse_public_key_b64url(&pub_b64).unwrap();
        assert!(verify_detached(&parsed_vk, &jws, payload).is_ok());
        assert!(verify_detached(&parsed_vk, &jws, br#"{"status":"SETTLED"}"#).is_err());

        let other = ChamberKeyPair::generate();
        assert!(verify_detached(&other.verifying_key(), &jws, payload).is_err());
    }

    #[test]
    fn rejects_non_detached_and_unknown_crit() {
        let kp = ChamberKeyPair::generate();
        let payload = b"hello";
        let valid = kp.sign_detached(payload);
        let non_detached = valid.replace("..", ".aGVsbG8.");
        assert!(verify_detached(&kp.verifying_key(), &non_detached, payload).is_err());

        let bad_hdr = URL_SAFE_NO_PAD.encode(r#"{"alg":"EdDSA","b64":false,"crit":["b64","exp"]}"#);
        let sig_part = valid.split("..").nth(1).unwrap();
        let bad_jws = format!("{bad_hdr}..{sig_part}");
        assert!(verify_detached(&kp.verifying_key(), &bad_jws, payload).is_err());
    }

    #[test]
    fn debug_redacts_secret_key() {
        let kp = ChamberKeyPair::from_secret_bytes(&[7u8; 32]);
        let dbg = format!("{kp:?}");
        assert!(dbg.contains("[REDACTED]"));
    }
}
