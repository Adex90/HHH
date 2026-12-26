use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use deontology_crypto_core::CryptoCoreError;
use serde::Serialize;

#[derive(Debug, Serialize)]
struct ErrorEnvelope {
    error: ErrorBody,
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    code: &'static str,
    message: String,
}

/// Structured HTTP error type mapped cleanly from domain, crypto, and PostgreSQL errors.
#[derive(Debug)]
pub enum ApiError {
    BadRequest(&'static str, String),
    Unauthorized(String),
    Forbidden(&'static str, String),
    NotFound(String),
    Conflict(String),
    Unprocessable(&'static str, String),
    Internal(String),
}

impl ApiError {
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::BadRequest("BAD_REQUEST", message.into())
    }

    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::Unauthorized(message.into())
    }

    pub fn forbidden(code: &'static str, message: impl Into<String>) -> Self {
        Self::Forbidden(code, message.into())
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::NotFound(message.into())
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::Conflict(message.into())
    }

    pub fn unprocessable(code: &'static str, message: impl Into<String>) -> Self {
        Self::Unprocessable(code, message.into())
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::Internal(message.into())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code, message) = match self {
            Self::BadRequest(c, m) => (StatusCode::BAD_REQUEST, c, m),
            Self::Unauthorized(m) => (StatusCode::UNAUTHORIZED, "UNAUTHORIZED", m),
            Self::Forbidden(c, m) => (StatusCode::FORBIDDEN, c, m),
            Self::NotFound(m) => (StatusCode::NOT_FOUND, "NOT_FOUND", m),
            Self::Conflict(m) => (StatusCode::CONFLICT, "CONFLICT", m),
            Self::Unprocessable(c, m) => (StatusCode::UNPROCESSABLE_ENTITY, c, m),
            Self::Internal(m) => {
                tracing::error!(error = %m, "internal server error");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "INTERNAL_ERROR",
                    "internal server error".to_string(),
                )
            }
        };

        (
            status,
            Json(ErrorEnvelope {
                error: ErrorBody { code, message },
            }),
        )
            .into_response()
    }
}

impl From<CryptoCoreError> for ApiError {
    fn from(err: CryptoCoreError) -> Self {
        match err {
            CryptoCoreError::SchemaValidation(m) => Self::unprocessable("SCHEMA_VALIDATION", m),
            CryptoCoreError::InvalidAttestation(m) => Self::unprocessable("INVALID_ATTESTATION", m),
            CryptoCoreError::InvalidHash(m) => Self::unprocessable("INVALID_HASH", m),
            CryptoCoreError::InvalidSignature(m) => Self::unprocessable("INVALID_SIGNATURE", m),
            CryptoCoreError::InvalidJws(m) => Self::unprocessable("INVALID_JWS", m),
            CryptoCoreError::InvalidKey(m) => Self::unprocessable("INVALID_KEY", m),
            CryptoCoreError::ChainError(m) => Self::unprocessable("CHAIN_ERROR", m),
            CryptoCoreError::MerkleError(m) => Self::unprocessable("MERKLE_ERROR", m),
            CryptoCoreError::Canonicalization(m) => Self::unprocessable("CANONICALIZATION_ERROR", m),
            CryptoCoreError::Serialization(e) => {
                Self::bad_request(format!("JSON serialization error: {e}"))
            }
            CryptoCoreError::Base64(e) => Self::unprocessable("INVALID_BASE64", e.to_string()),
            CryptoCoreError::Hex(e) => Self::unprocessable("INVALID_HEX", e.to_string()),
        }
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(err: sqlx::Error) -> Self {
        match err {
            sqlx::Error::RowNotFound => Self::not_found("record not found"),
            sqlx::Error::Database(db_err) => {
                let code = db_err.code().map(|c| c.to_string()).unwrap_or_default();
                let msg = db_err.message().to_string();
                match code.as_str() {
                    "23505" => Self::conflict(format!("unique constraint violation: {msg}")),
                    "23503" => Self::unprocessable("FOREIGN_KEY_VIOLATION", msg),
                    "23514" => Self::unprocessable("INVARIANT_VIOLATION", msg),
                    "42501" => Self::forbidden("GOVERNANCE_OR_IMMUTABILITY_VIOLATION", msg),
                    "22P02" => Self::bad_request(format!("invalid input syntax: {msg}")),
                    _ => Self::internal(format!("database error ({code}): {msg}")),
                }
            }
            other => Self::internal(format!("database error: {other}")),
        }
    }
}
