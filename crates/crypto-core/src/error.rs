use thiserror::Error;

/// Unified error type for Deontology Clearing cryptographic and invariant operations.
#[derive(Debug, Error)]
pub enum CryptoCoreError {
    #[error("RFC 8785 canonicalization error: {0}")]
    Canonicalization(String),

    #[error("invalid Ed25519 key: {0}")]
    InvalidKey(String),

    #[error("invalid JWS structure or header: {0}")]
    InvalidJws(String),

    #[error("signature verification failed: {0}")]
    InvalidSignature(String),

    #[error("invalid SHA-256 hex digest: {0}")]
    InvalidHash(String),

    #[error("attestation invariant violation: {0}")]
    InvalidAttestation(String),

    #[error("JSON Schema validation failed: {0}")]
    SchemaValidation(String),

    #[error("Merkle tree/proof error: {0}")]
    MerkleError(String),

    #[error("hash-chain continuity violation: {0}")]
    ChainError(String),

    #[error("JSON serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("Base64 decoding error: {0}")]
    Base64(#[from] base64::DecodeError),

    #[error("Hex decoding error: {0}")]
    Hex(#[from] hex::FromHexError),
}
