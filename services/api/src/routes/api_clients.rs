use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::{
    auth::{generate_api_key, require_admin},
    error::ApiError,
    AppState,
};

#[derive(Debug, Deserialize)]
pub struct CreateApiClientRequest {
    pub entity_id: Uuid,
    pub annual_base_fee_usd: Option<Decimal>,
    pub included_queries_per_year: Option<i32>,
    pub extra_query_fee_usd: Option<Decimal>,
}

#[derive(Debug, Serialize)]
pub struct CreateApiClientResponse {
    pub api_client_id: Uuid,
    pub entity_id: Uuid,
    /// Returned exactly once at creation; only its SHA-256 digest is stored.
    pub api_key: String,
    pub annual_base_fee_usd: Decimal,
    pub included_queries_per_year: i32,
    pub extra_query_fee_usd: Decimal,
    pub active: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct ApiClientSummary {
    pub api_client_id: Uuid,
    pub entity_id: Uuid,
    pub annual_base_fee_usd: Decimal,
    pub included_queries_per_year: i32,
    pub extra_query_fee_usd: Decimal,
    pub active: bool,
    pub queries_last_365d: i64,
    pub billable_extra_queries_last_365d: i64,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct RevenueMetricsResponse {
    pub api_base_annual_usd: Decimal,
    pub api_extra_queries_usd: Decimal,
    pub layer1_total_usd: Decimal,
    pub total_contracts: i64,
    pub total_contract_volume_usd: Decimal,
    pub avg_simultaneous_exposure_usd: Decimal,
    pub layer2_clearing_usd: Decimal,
    pub layer3_actuarial_usd: Decimal,
    pub total_accrued_revenue_usd: Decimal,
    pub total_demo_queries: i64,
}

/// `POST /v1/api-clients` — Provisions a Layer 1 Status API client key (admin-scoped).
pub async fn create_api_client(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateApiClientRequest>,
) -> Result<(StatusCode, Json<CreateApiClientResponse>), ApiError> {
    require_admin(&headers, &state)?;

    let annual_base_fee_usd = req
        .annual_base_fee_usd
        .unwrap_or_else(|| Decimal::new(300_000, 2));
    if annual_base_fee_usd < Decimal::ZERO {
        return Err(ApiError::unprocessable(
            "INVALID_BASE_FEE",
            "annual_base_fee_usd must be >= 0",
        ));
    }

    let included_queries_per_year = req.included_queries_per_year.unwrap_or(100);
    if included_queries_per_year < 0 {
        return Err(ApiError::unprocessable(
            "INVALID_QUOTA",
            "included_queries_per_year must be >= 0",
        ));
    }

    let extra_query_fee_usd = req
        .extra_query_fee_usd
        .unwrap_or_else(|| Decimal::new(2_500, 2));
    if extra_query_fee_usd < Decimal::new(1_500, 2) || extra_query_fee_usd > Decimal::new(4_500, 2)
    {
        return Err(ApiError::unprocessable(
            "INVALID_EXTRA_QUERY_FEE",
            "extra_query_fee_usd must be between 15.00 and 45.00",
        ));
    }

    let (raw_key, key_sha256) = generate_api_key();

    let row = sqlx::query(
        r#"
        INSERT INTO api_clients (
            entity_id, api_key_sha256, annual_base_fee_usd, included_queries_per_year, extra_query_fee_usd
        )
        VALUES ($1, $2, $3, $4, $5)
        RETURNING
            api_client_id,
            entity_id,
            annual_base_fee_usd,
            included_queries_per_year,
            extra_query_fee_usd,
            active,
            created_at
        "#,
    )
    .bind(req.entity_id)
    .bind(&key_sha256)
    .bind(annual_base_fee_usd)
    .bind(included_queries_per_year)
    .bind(extra_query_fee_usd)
    .fetch_one(&state.pool)
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(CreateApiClientResponse {
            api_client_id: row.try_get("api_client_id")?,
            entity_id: row.try_get("entity_id")?,
            api_key: raw_key,
            annual_base_fee_usd: row.try_get("annual_base_fee_usd")?,
            included_queries_per_year: row.try_get("included_queries_per_year")?,
            extra_query_fee_usd: row.try_get("extra_query_fee_usd")?,
            active: row.try_get("active")?,
            created_at: row.try_get("created_at")?,
        }),
    ))
}

/// `GET /v1/api-clients` — Lists Layer 1 API clients and rolling 365-day usage (no key hashes leaked).
pub async fn list_api_clients(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<ApiClientSummary>>, ApiError> {
    require_admin(&headers, &state)?;

    let rows = sqlx::query(
        r#"
        SELECT
            c.api_client_id,
            c.entity_id,
            c.annual_base_fee_usd,
            c.included_queries_per_year,
            c.extra_query_fee_usd,
            c.active,
            COUNT(q.query_id) FILTER (
                WHERE NOT q.is_demo AND q.queried_at >= (now() - INTERVAL '365 days')
            )::BIGINT AS queries_last_365d,
            COUNT(q.query_id) FILTER (
                WHERE NOT q.is_demo AND q.is_billable_extra AND q.queried_at >= (now() - INTERVAL '365 days')
            )::BIGINT AS billable_extra_queries_last_365d,
            c.created_at
          FROM api_clients c
          LEFT JOIN api_query_logs q ON q.api_client_id = c.api_client_id
         GROUP BY c.api_client_id
         ORDER BY c.created_at DESC
        "#,
    )
    .fetch_all(&state.pool)
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        out.push(ApiClientSummary {
            api_client_id: row.try_get("api_client_id")?,
            entity_id: row.try_get("entity_id")?,
            annual_base_fee_usd: row.try_get("annual_base_fee_usd")?,
            included_queries_per_year: row.try_get("included_queries_per_year")?,
            extra_query_fee_usd: row.try_get("extra_query_fee_usd")?,
            active: row.try_get("active")?,
            queries_last_365d: row.try_get("queries_last_365d")?,
            billable_extra_queries_last_365d: row.try_get("billable_extra_queries_last_365d")?,
            created_at: row.try_get("created_at")?,
        });
    }
    Ok(Json(out))
}

/// `GET /v1/metrics/revenue` — Three-layer revenue telemetry summary (calculation only; zero custody).
pub async fn get_revenue_metrics(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<RevenueMetricsResponse>, ApiError> {
    require_admin(&headers, &state)?;

    let row = sqlx::query(
        r#"
        SELECT
            api_base_annual_usd,
            api_extra_queries_usd,
            layer1_total_usd,
            total_contracts,
            total_contract_volume_usd,
            avg_simultaneous_exposure_usd,
            layer2_clearing_usd,
            layer3_actuarial_usd,
            total_accrued_revenue_usd
          FROM v_revenue_metrics_summary
        "#,
    )
    .fetch_one(&state.pool)
    .await?;

    let total_demo_queries: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::BIGINT FROM api_query_logs WHERE is_demo",
    )
    .fetch_one(&state.pool)
    .await?;

    Ok(Json(RevenueMetricsResponse {
        api_base_annual_usd: row.try_get("api_base_annual_usd")?,
        api_extra_queries_usd: row.try_get("api_extra_queries_usd")?,
        layer1_total_usd: row.try_get("layer1_total_usd")?,
        total_contracts: row.try_get("total_contracts")?,
        total_contract_volume_usd: row.try_get("total_contract_volume_usd")?,
        avg_simultaneous_exposure_usd: row.try_get("avg_simultaneous_exposure_usd")?,
        layer2_clearing_usd: row.try_get("layer2_clearing_usd")?,
        layer3_actuarial_usd: row.try_get("layer3_actuarial_usd")?,
        total_accrued_revenue_usd: row.try_get("total_accrued_revenue_usd")?,
        total_demo_queries,
    }))
}

#[derive(Debug, Serialize)]
pub struct RevokeApiClientResponse {
    pub api_client_id: Uuid,
    pub entity_id: Uuid,
    pub active: bool,
    pub already_revoked: bool,
}

/// `POST /v1/api-clients/:api_client_id/revoke` - Disables a Layer 1 Status API client key (admin-scoped).
pub async fn revoke_api_client(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(api_client_id): Path<Uuid>,
) -> Result<Json<RevokeApiClientResponse>, ApiError> {
    require_admin(&headers, &state)?;

    let row = sqlx::query(
        r#"
        WITH prev AS (
            SELECT api_client_id, active AS was_active
              FROM api_clients
             WHERE api_client_id = $1
               FOR UPDATE
        ),
        upd AS (
            UPDATE api_clients c
               SET active = false
              FROM prev
             WHERE c.api_client_id = prev.api_client_id
            RETURNING c.api_client_id, c.entity_id, c.active
        )
        SELECT
            u.api_client_id,
            u.entity_id,
            u.active,
            (NOT p.was_active) AS already_revoked
          FROM upd u
          JOIN prev p ON p.api_client_id = u.api_client_id
        "#,
    )
    .bind(api_client_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| ApiError::not_found("API client not found"))?;

    Ok(Json(RevokeApiClientResponse {
        api_client_id: row.try_get("api_client_id")?,
        entity_id: row.try_get("entity_id")?,
        active: row.try_get("active")?,
        already_revoked: row.try_get("already_revoked")?,
    }))
}