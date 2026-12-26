use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use chrono::{DateTime, Utc};
use deontology_crypto_core::sha256_hex;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::{
    auth::require_admin,
    clauses::{build_optin_clause_text, ClauseParams},
    error::ApiError,
    validation::{
        validate_collateral_status, validate_iso2, validate_iso4217, validate_len_range,
    },
    AppState,
};

#[derive(Debug, Deserialize)]
pub struct CreateContractRequest {
    pub client_entity_id: Uuid,
    pub counterparty_entity_id: Uuid,
    pub chamber_id: String,
    pub seat_jurisdiction_iso2: Option<String>,
    pub language_code: Option<String>,
    pub governing_law: String,
    pub currency_iso4217: Option<String>,
    pub contract_value_usd: Decimal,
    pub term_days: Option<i32>,
    pub bond_pct: Option<Decimal>,
    pub clearing_fee_rate: Option<Decimal>,
    pub actuarial_fee_rate: Option<Decimal>,
    pub clause_package_text: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ListContractsQuery {
    pub limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateCollateralStatusRequest {
    pub collateral_status: String,
}

#[derive(Debug, Serialize)]
pub struct ContractResponse {
    pub contract_id: Uuid,
    pub client_entity_id: Uuid,
    pub counterparty_entity_id: Uuid,
    pub chamber_id: String,
    pub seat_jurisdiction_iso2: String,
    pub language_code: String,
    pub governing_law: String,
    pub currency_iso4217: String,
    pub contract_value_usd: Decimal,
    pub term_days: i32,
    pub bond_pct: Decimal,
    pub clearing_fee_rate: Decimal,
    pub actuarial_fee_rate: Decimal,
    pub arbitrator_count: i16,
    pub optin_clause_sha256: String,
    pub clause_package_text: String,
    pub collateral_status: String,
    pub collateral_updated_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    // Derived off-balance-sheet telemetry (zero custody)
    pub bond_amount_usd: Decimal,
    pub avg_simultaneous_exposure_usd: Decimal,
    pub estimated_clearing_fee_usd: Decimal,
    pub estimated_actuarial_fee_usd: Decimal,
}

fn map_contract_row(row: &sqlx::postgres::PgRow) -> Result<ContractResponse, ApiError> {
    let contract_value_usd: Decimal = row.try_get("contract_value_usd")?;
    let term_days: i32 = row.try_get("term_days")?;
    let bond_pct: Decimal = row.try_get("bond_pct")?;
    let clearing_fee_rate: Decimal = row.try_get("clearing_fee_rate")?;
    let actuarial_fee_rate: Decimal = row.try_get("actuarial_fee_rate")?;

    let bond_amount_usd = (contract_value_usd * bond_pct).round_dp(2);
    let exposure_raw =
        contract_value_usd * bond_pct * Decimal::from(term_days) / Decimal::from(360u32);
    let avg_simultaneous_exposure_usd = exposure_raw.round_dp(2);
    let estimated_clearing_fee_usd = (contract_value_usd * clearing_fee_rate).round_dp(2);
    let estimated_actuarial_fee_usd = (exposure_raw * actuarial_fee_rate).round_dp(2);

    Ok(ContractResponse {
        contract_id: row.try_get("contract_id")?,
        client_entity_id: row.try_get("client_entity_id")?,
        counterparty_entity_id: row.try_get("counterparty_entity_id")?,
        chamber_id: row.try_get("chamber_id")?,
        seat_jurisdiction_iso2: row.try_get("seat_jurisdiction_iso2")?,
        language_code: row.try_get("language_code")?,
        governing_law: row.try_get("governing_law")?,
        currency_iso4217: row.try_get("currency_iso4217")?,
        contract_value_usd,
        term_days,
        bond_pct,
        clearing_fee_rate,
        actuarial_fee_rate,
        arbitrator_count: row.try_get("arbitrator_count")?,
        optin_clause_sha256: row.try_get("optin_clause_sha256")?,
        clause_package_text: row.try_get("clause_package_text")?,
        collateral_status: row.try_get("collateral_status")?,
        collateral_updated_at: row.try_get("collateral_updated_at")?,
        created_at: row.try_get("created_at")?,
        bond_amount_usd,
        avg_simultaneous_exposure_usd,
        estimated_clearing_fee_usd,
        estimated_actuarial_fee_usd,
    })
}

/// `POST /v1/contracts` — Registers an immutable commercial contract with bilingual `[X]/[Y]/[Z]` opt-in clause.
pub async fn create_contract(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateContractRequest>,
) -> Result<(StatusCode, Json<ContractResponse>), ApiError> {
    require_admin(&headers, &state)?;

    if req.client_entity_id == req.counterparty_entity_id {
        return Err(ApiError::unprocessable(
            "DISTINCT_PARTIES_REQUIRED",
            "client_entity_id and counterparty_entity_id must be distinct legal entities",
        ));
    }

    let chamber_id = validate_len_range(&req.chamber_id, "chamber_id", 4, 64)?;
    let governing_law = validate_len_range(&req.governing_law, "governing_law", 2, 200)?;
    let language_code = req
        .language_code
        .as_deref()
        .unwrap_or("en")
        .trim()
        .to_ascii_lowercase();
    if language_code != "en" && language_code != "es" {
        return Err(ApiError::unprocessable(
            "INVALID_LANGUAGE",
            "language_code must be 'en' or 'es'",
        ));
    }
    let currency_iso4217 =
        validate_iso4217(req.currency_iso4217.as_deref().unwrap_or("USD"))?;

    if req.contract_value_usd <= Decimal::ZERO {
        return Err(ApiError::unprocessable(
            "INVALID_VALUE",
            "contract_value_usd must be > 0",
        ));
    }

    let term_days = req.term_days.unwrap_or(90);
    if !(1..=3650).contains(&term_days) {
        return Err(ApiError::unprocessable(
            "INVALID_TERM",
            "term_days must be between 1 and 3650",
        ));
    }

    let bond_pct = req.bond_pct.unwrap_or_else(|| Decimal::new(2000, 4));
    if bond_pct < Decimal::ZERO || bond_pct > Decimal::ONE {
        return Err(ApiError::unprocessable(
            "INVALID_BOND_PCT",
            "bond_pct must be between 0 and 1",
        ));
    }

    let clearing_fee_rate = req
        .clearing_fee_rate
        .unwrap_or_else(|| Decimal::new(350, 5));
    if clearing_fee_rate < Decimal::new(250, 5) || clearing_fee_rate > Decimal::new(600, 5) {
        return Err(ApiError::unprocessable(
            "INVALID_CLEARING_RATE",
            "clearing_fee_rate must be between 0.00250 and 0.00600",
        ));
    }

    let actuarial_fee_rate = req
        .actuarial_fee_rate
        .unwrap_or_else(|| Decimal::new(1000, 5));
    if actuarial_fee_rate < Decimal::ZERO || actuarial_fee_rate > Decimal::new(10000, 5) {
        return Err(ApiError::unprocessable(
            "INVALID_ACTUARIAL_RATE",
            "actuarial_fee_rate must be between 0 and 0.10000",
        ));
    }

    let threshold = Decimal::new(50_000_000, 2); // 500,000.00
    let arbitrator_count: i16 = if req.contract_value_usd <= threshold {
        1
    } else {
        3
    };

    let client_lei: String = sqlx::query_scalar("SELECT lei FROM entities WHERE id = $1")
        .bind(req.client_entity_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| ApiError::not_found("client_entity_id not found"))?;

    let counterparty_lei: String = sqlx::query_scalar("SELECT lei FROM entities WHERE id = $1")
        .bind(req.counterparty_entity_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| ApiError::not_found("counterparty_entity_id not found"))?;

    let chamber_row = sqlx::query(
        r#"
        SELECT legal_name, seat_jurisdiction_iso2, is_governance_signer, accreditation_active
          FROM chambers
         WHERE chamber_id = $1
        "#,
    )
    .bind(&chamber_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| ApiError::not_found("chamber_id not found"))?;

    let chamber_name: String = chamber_row.try_get("legal_name")?;
    let chamber_seat: String = chamber_row.try_get("seat_jurisdiction_iso2")?;
    let is_gov: bool = chamber_row.try_get("is_governance_signer")?;
    let active: bool = chamber_row.try_get("accreditation_active")?;

    if is_gov || !active {
        return Err(ApiError::unprocessable(
            "CHAMBER_NOT_ELIGIBLE",
            "contract chamber must be an active non-governance accredited chamber",
        ));
    }

    let seat_iso2 = match req.seat_jurisdiction_iso2 {
        Some(ref s) => validate_iso2(s, "seat_jurisdiction_iso2")?,
        None => chamber_seat,
    };

    let clause_package_text = match req.clause_package_text {
        Some(ref custom) if !custom.trim().is_empty() => custom.trim().to_string(),
        _ => build_optin_clause_text(&ClauseParams {
            language_code: &language_code,
            client_lei: &client_lei,
            counterparty_lei: &counterparty_lei,
            chamber_id: &chamber_id,
            chamber_name: &chamber_name,
            seat_jurisdiction_iso2: &seat_iso2,
            governing_law: &governing_law,
            currency_iso4217: &currency_iso4217,
            contract_value_usd: req.contract_value_usd,
            term_days,
            bond_pct,
            arbitrator_count,
        }),
    };

    let optin_clause_sha256 = sha256_hex(clause_package_text.as_bytes());

    let row = sqlx::query(
        r#"
        INSERT INTO contracts (
            client_entity_id,
            counterparty_entity_id,
            chamber_id,
            seat_jurisdiction_iso2,
            language_code,
            governing_law,
            currency_iso4217,
            contract_value_usd,
            term_days,
            bond_pct,
            clearing_fee_rate,
            actuarial_fee_rate,
            arbitrator_count,
            optin_clause_sha256,
            clause_package_text,
            collateral_status
        )
        VALUES (
            $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15,
            'PENDING'::collateral_status_enum
        )
        RETURNING
            contract_id,
            client_entity_id,
            counterparty_entity_id,
            chamber_id,
            seat_jurisdiction_iso2,
            language_code,
            governing_law,
            currency_iso4217,
            contract_value_usd,
            term_days,
            bond_pct,
            clearing_fee_rate,
            actuarial_fee_rate,
            arbitrator_count,
            optin_clause_sha256,
            clause_package_text,
            collateral_status::TEXT AS collateral_status,
            collateral_updated_at,
            created_at
        "#,
    )
    .bind(req.client_entity_id)
    .bind(req.counterparty_entity_id)
    .bind(&chamber_id)
    .bind(&seat_iso2)
    .bind(&language_code)
    .bind(&governing_law)
    .bind(&currency_iso4217)
    .bind(req.contract_value_usd)
    .bind(term_days)
    .bind(bond_pct)
    .bind(clearing_fee_rate)
    .bind(actuarial_fee_rate)
    .bind(arbitrator_count)
    .bind(&optin_clause_sha256)
    .bind(&clause_package_text)
    .fetch_one(&state.pool)
    .await?;

    Ok((StatusCode::CREATED, Json(map_contract_row(&row)?)))
}

/// `GET /v1/contracts` — Lists registered contracts (admin-scoped).
pub async fn list_contracts(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListContractsQuery>,
) -> Result<Json<Vec<ContractResponse>>, ApiError> {
    require_admin(&headers, &state)?;
    let limit = query.limit.unwrap_or(100).clamp(1, 500);

    let rows = sqlx::query(
        r#"
        SELECT
            contract_id,
            client_entity_id,
            counterparty_entity_id,
            chamber_id,
            seat_jurisdiction_iso2,
            language_code,
            governing_law,
            currency_iso4217,
            contract_value_usd,
            term_days,
            bond_pct,
            clearing_fee_rate,
            actuarial_fee_rate,
            arbitrator_count,
            optin_clause_sha256,
            clause_package_text,
            collateral_status::TEXT AS collateral_status,
            collateral_updated_at,
            created_at
          FROM contracts
         ORDER BY created_at DESC
         LIMIT $1
        "#,
    )
    .bind(limit)
    .fetch_all(&state.pool)
    .await?;

    let contracts = rows
        .iter()
        .map(map_contract_row)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(contracts))
}

/// `GET /v1/contracts/:contract_id` — Fetches one contract with derived off-balance-sheet fees.
pub async fn get_contract(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(contract_id): Path<Uuid>,
) -> Result<Json<ContractResponse>, ApiError> {
    require_admin(&headers, &state)?;

    let row = sqlx::query(
        r#"
        SELECT
            contract_id,
            client_entity_id,
            counterparty_entity_id,
            chamber_id,
            seat_jurisdiction_iso2,
            language_code,
            governing_law,
            currency_iso4217,
            contract_value_usd,
            term_days,
            bond_pct,
            clearing_fee_rate,
            actuarial_fee_rate,
            arbitrator_count,
            optin_clause_sha256,
            clause_package_text,
            collateral_status::TEXT AS collateral_status,
            collateral_updated_at,
            created_at
          FROM contracts
         WHERE contract_id = $1
        "#,
    )
    .bind(contract_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| ApiError::not_found("contract not found"))?;

    Ok(Json(map_contract_row(&row)?))
}

/// `PATCH /v1/contracts/:contract_id/collateral` — Updates strictly `collateral_status` (enforced by DB trigger).
pub async fn update_collateral_status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(contract_id): Path<Uuid>,
    Json(req): Json<UpdateCollateralStatusRequest>,
) -> Result<Json<ContractResponse>, ApiError> {
    require_admin(&headers, &state)?;
    let status = validate_collateral_status(&req.collateral_status)?;

    let row = sqlx::query(
        r#"
        UPDATE contracts
           SET collateral_status = $2::collateral_status_enum
         WHERE contract_id = $1
        RETURNING
            contract_id,
            client_entity_id,
            counterparty_entity_id,
            chamber_id,
            seat_jurisdiction_iso2,
            language_code,
            governing_law,
            currency_iso4217,
            contract_value_usd,
            term_days,
            bond_pct,
            clearing_fee_rate,
            actuarial_fee_rate,
            arbitrator_count,
            optin_clause_sha256,
            clause_package_text,
            collateral_status::TEXT AS collateral_status,
            collateral_updated_at,
            created_at
        "#,
    )
    .bind(contract_id)
    .bind(status)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| ApiError::not_found("contract not found"))?;

    Ok(Json(map_contract_row(&row)?))
}
