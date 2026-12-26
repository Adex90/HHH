use axum::http::HeaderMap;
use deontology_crypto_core::{ct_eq_bytes, sha256_hex};
use rand::{rngs::OsRng, RngCore};
use rust_decimal::Decimal;
use sqlx::Row;
use uuid::Uuid;

use crate::{error::ApiError, AppState};

/// Extracts a secret from `X-Admin-API-Key` or `Authorization: Bearer <token>`.
pub fn extract_admin_key(headers: &HeaderMap) -> Option<&str> {
    if let Some(val) = headers.get("x-admin-api-key").and_then(|v| v.to_str().ok()) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    extract_bearer_token(headers)
}

/// Extracts a Layer 1 client key from `X-API-Key` or `Authorization: Bearer <token>`.
pub fn extract_client_api_key(headers: &HeaderMap) -> Option<&str> {
    if let Some(val) = headers.get("x-api-key").and_then(|v| v.to_str().ok()) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    extract_bearer_token(headers)
}

fn extract_bearer_token(headers: &HeaderMap) -> Option<&str> {
    let auth = headers.get("authorization")?.to_str().ok()?.trim();
    let token = auth
        .strip_prefix("Bearer ")
        .or_else(|| auth.strip_prefix("bearer "))?
        .trim();
    if token.is_empty() {
        None
    } else {
        Some(token)
    }
}

/// Verifies `ADMIN_API_KEY` in constant time.
pub fn require_admin(headers: &HeaderMap, state: &AppState) -> Result<(), ApiError> {
    let provided = extract_admin_key(headers)
        .ok_or_else(|| ApiError::unauthorized("missing X-Admin-API-Key or Bearer token"))?;
    if !ct_eq_bytes(provided.as_bytes(), state.config.admin_api_key.as_bytes()) {
        return Err(ApiError::unauthorized("invalid admin API key"));
    }
    Ok(())
}

/// Generates a high-entropy Layer 1 API key (`dc_live_<64 hex chars>`).
///
/// The raw key is returned once on creation and never persisted in plaintext.
pub fn generate_api_key() -> (String, String) {
    let mut raw = [0u8; 32];
    OsRng.fill_bytes(&mut raw);
    let plaintext = format!("dc_live_{}", hex::encode(raw));
    let digest = sha256_hex(plaintext.as_bytes());
    (plaintext, digest)
}

/// Outcome of metering a Deontology Status API call against `api_query_logs`.
#[derive(Debug, Clone)]
pub struct QueryMeteringReceipt {
    pub query_id: i64,
    pub is_demo: bool,
    pub is_billable_extra: bool,
    pub fee_charged_usd: Decimal,
}

/// Authenticates (or allows free demo mode if `DEMO_MODE=true`) and appends an
/// immutable metering row in `api_query_logs`.
///
/// Commits immediately so even subsequent `404` status lookups are properly metered.
pub async fn meter_status_query(
    headers: &HeaderMap,
    state: &AppState,
    queried_lei: &str,
) -> Result<QueryMeteringReceipt, ApiError> {
    if let Some(raw_key) = extract_client_api_key(headers) {
        let key_hash = sha256_hex(raw_key.as_bytes());
        let mut tx = state.pool.begin().await?;

        // Serialize per-query quota evaluation for accurate rolling 365-day counting.
        sqlx::query("SELECT pg_advisory_xact_lock(704202602)")
            .execute(&mut *tx)
            .await?;

        let client_row = sqlx::query(
            r#"
            SELECT api_client_id, included_queries_per_year, extra_query_fee_usd, active
              FROM api_clients
             WHERE api_key_sha256 = $1
            "#,
        )
        .bind(&key_hash)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| ApiError::unauthorized("invalid Layer 1 API key"))?;

        let active: bool = client_row.try_get("active")?;
        if !active {
            return Err(ApiError::unauthorized("Layer 1 API client is inactive"));
        }

        let api_client_id: Uuid = client_row.try_get("api_client_id")?;
        let included_queries: i32 = client_row.try_get("included_queries_per_year")?;
        let extra_fee: Decimal = client_row.try_get("extra_query_fee_usd")?;

        let used_queries: i64 = sqlx::query_scalar(
            r#"
            SELECT COUNT(*)::BIGINT
              FROM api_query_logs
             WHERE api_client_id = $1
               AND NOT is_demo
               AND queried_at >= (now() - INTERVAL '365 days')
            "#,
        )
        .bind(api_client_id)
        .fetch_one(&mut *tx)
        .await?;

        let is_billable_extra = used_queries >= i64::from(included_queries);
        let fee_charged_usd = if is_billable_extra {
            extra_fee
        } else {
            Decimal::ZERO
        };

        let query_id: i64 = sqlx::query_scalar(
            r#"
            INSERT INTO api_query_logs (
                api_client_id, queried_lei, is_demo, is_billable_extra, fee_charged_usd
            )
            VALUES ($1, $2, false, $3, $4)
            RETURNING query_id
            "#,
        )
        .bind(api_client_id)
        .bind(queried_lei)
        .bind(is_billable_extra)
        .bind(fee_charged_usd)
        .fetch_one(&mut *tx)
        .await?;

        tx.commit().await?;

        Ok(QueryMeteringReceipt {
            query_id,
            is_demo: false,
            is_billable_extra,
            fee_charged_usd,
        })
    } else if state.config.demo_mode {
        let query_id: i64 = sqlx::query_scalar(
            r#"
            INSERT INTO api_query_logs (
                api_client_id, queried_lei, is_demo, is_billable_extra, fee_charged_usd
            )
            VALUES (NULL, $1, true, false, 0.00)
            RETURNING query_id
            "#,
        )
        .bind(queried_lei)
        .fetch_one(&state.pool)
        .await?;

        Ok(QueryMeteringReceipt {
            query_id,
            is_demo: true,
            is_billable_extra: false,
            fee_charged_usd: Decimal::ZERO,
        })
    } else {
        Err(ApiError::unauthorized(
            "X-API-Key header required when DEMO_MODE=false",
        ))
    }
}
