use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use chrono::{DateTime, Utc};
use deontology_crypto_core::parse_public_key_b64url;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::{
    auth::require_admin,
    error::ApiError,
    validation::{validate_iso2, validate_len_range},
    AppState,
};

#[derive(Debug, Deserialize)]
pub struct CreateChamberRequest {
    pub chamber_id: String,
    pub legal_name: String,
    pub seat_jurisdiction_iso2: String,
    pub years_operating: i32,
    #[serde(default)]
    pub is_governance_signer: bool,
}

#[derive(Debug, Serialize)]
pub struct ChamberKeyResponse {
    pub key_id: String,
    pub chamber_id: String,
    pub accreditation_epoch: i32,
    pub algorithm: String,
    pub public_key_b64url: String,
    pub status: String,
    pub activated_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub revocation_reason: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ChamberResponse {
    pub chamber_id: String,
    pub legal_name: String,
    pub seat_jurisdiction_iso2: String,
    pub years_operating: i32,
    pub is_governance_signer: bool,
    pub accreditation_active: bool,
    pub created_at: DateTime<Utc>,
    pub keys: Vec<ChamberKeyResponse>,
}

#[derive(Debug, Deserialize)]
pub struct RegisterChamberKeyRequest {
    pub key_id: String,
    pub accreditation_epoch: i32,
    pub public_key_b64url: String,
    #[serde(default)]
    pub rotate_active: bool,
}

#[derive(Debug, Deserialize)]
pub struct RevokeChamberKeyRequest {
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct ChamberAnnualShareResponse {
    pub chamber_id: String,
    pub seat_jurisdiction_iso2: String,
    pub accreditation_active: bool,
    pub annual_attestations: i64,
    pub total_annual: i64,
    pub share_pct: Decimal,
    pub exceeds_35pct_cap: bool,
}

fn map_key_row(row: &sqlx::postgres::PgRow) -> Result<ChamberKeyResponse, ApiError> {
    Ok(ChamberKeyResponse {
        key_id: row.try_get("key_id")?,
        chamber_id: row.try_get("chamber_id")?,
        accreditation_epoch: row.try_get("accreditation_epoch")?,
        algorithm: row.try_get("algorithm")?,
        public_key_b64url: row.try_get("public_key_b64url")?,
        status: row.try_get("status")?,
        activated_at: row.try_get("activated_at")?,
        revoked_at: row.try_get("revoked_at")?,
        revocation_reason: row.try_get("revocation_reason")?,
    })
}

/// `POST /v1/chambers` — Accredits a new arbitration chamber (track record >= 5 yrs unless governance signer).
pub async fn create_chamber(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateChamberRequest>,
) -> Result<(StatusCode, Json<ChamberResponse>), ApiError> {
    require_admin(&headers, &state)?;

    let chamber_id = validate_len_range(&req.chamber_id, "chamber_id", 4, 64)?;
    let legal_name = validate_len_range(&req.legal_name, "legal_name", 2, 200)?;
    let seat_iso2 = validate_iso2(&req.seat_jurisdiction_iso2, "seat_jurisdiction_iso2")?;

    if !req.is_governance_signer && req.years_operating < 5 {
        return Err(ApiError::unprocessable(
            "INSUFFICIENT_TRACK_RECORD",
            "accredited arbitration chambers require at least 5 years operating",
        ));
    }

    let row = sqlx::query(
        r#"
        INSERT INTO chambers (
            chamber_id, legal_name, seat_jurisdiction_iso2, years_operating, is_governance_signer
        )
        VALUES ($1, $2, $3, $4, $5)
        RETURNING
            chamber_id,
            legal_name,
            seat_jurisdiction_iso2,
            years_operating,
            is_governance_signer,
            accreditation_active,
            created_at
        "#,
    )
    .bind(&chamber_id)
    .bind(&legal_name)
    .bind(&seat_iso2)
    .bind(req.years_operating)
    .bind(req.is_governance_signer)
    .fetch_one(&state.pool)
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(ChamberResponse {
            chamber_id: row.try_get("chamber_id")?,
            legal_name: row.try_get("legal_name")?,
            seat_jurisdiction_iso2: row.try_get("seat_jurisdiction_iso2")?,
            years_operating: row.try_get("years_operating")?,
            is_governance_signer: row.try_get("is_governance_signer")?,
            accreditation_active: row.try_get("accreditation_active")?,
            created_at: row.try_get("created_at")?,
            keys: Vec::new(),
        }),
    ))
}

/// `GET /v1/chambers` — Public transparency list of accredited chambers and key epochs.
pub async fn list_chambers(
    State(state): State<AppState>,
) -> Result<Json<Vec<ChamberResponse>>, ApiError> {
    let chamber_rows = sqlx::query(
        r#"
        SELECT
            chamber_id,
            legal_name,
            seat_jurisdiction_iso2,
            years_operating,
            is_governance_signer,
            accreditation_active,
            created_at
          FROM chambers
         ORDER BY is_governance_signer ASC, chamber_id ASC
        "#,
    )
    .fetch_all(&state.pool)
    .await?;

    let key_rows = sqlx::query(
        r#"
        SELECT
            key_id,
            chamber_id,
            accreditation_epoch,
            algorithm,
            public_key_b64url,
            status::TEXT AS status,
            activated_at,
            revoked_at,
            revocation_reason
          FROM chamber_keys
         ORDER BY chamber_id ASC, accreditation_epoch DESC
        "#,
    )
    .fetch_all(&state.pool)
    .await?;

    let mut all_keys = Vec::with_capacity(key_rows.len());
    for kr in &key_rows {
        all_keys.push(map_key_row(kr)?);
    }

    let mut result = Vec::with_capacity(chamber_rows.len());
    for cr in &chamber_rows {
        let cid: String = cr.try_get("chamber_id")?;
        let keys: Vec<ChamberKeyResponse> = all_keys
            .iter()
            .filter(|k| k.chamber_id == cid)
            .map(|k| ChamberKeyResponse {
                key_id: k.key_id.clone(),
                chamber_id: k.chamber_id.clone(),
                accreditation_epoch: k.accreditation_epoch,
                algorithm: k.algorithm.clone(),
                public_key_b64url: k.public_key_b64url.clone(),
                status: k.status.clone(),
                activated_at: k.activated_at,
                revoked_at: k.revoked_at,
                revocation_reason: k.revocation_reason.clone(),
            })
            .collect();

        result.push(ChamberResponse {
            chamber_id: cid,
            legal_name: cr.try_get("legal_name")?,
            seat_jurisdiction_iso2: cr.try_get("seat_jurisdiction_iso2")?,
            years_operating: cr.try_get("years_operating")?,
            is_governance_signer: cr.try_get("is_governance_signer")?,
            accreditation_active: cr.try_get("accreditation_active")?,
            created_at: cr.try_get("created_at")?,
            keys,
        });
    }

    Ok(Json(result))
}

/// `POST /v1/chambers/:chamber_id/keys` — Registers a validated Ed25519 public key epoch.
pub async fn register_chamber_key(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(chamber_id): Path<String>,
    Json(req): Json<RegisterChamberKeyRequest>,
) -> Result<(StatusCode, Json<ChamberKeyResponse>), ApiError> {
    require_admin(&headers, &state)?;

    let chamber_id = validate_len_range(&chamber_id, "chamber_id", 4, 64)?;
    let key_id = validate_len_range(&req.key_id, "key_id", 8, 64)?;
    if req.accreditation_epoch < 1 {
        return Err(ApiError::unprocessable(
            "INVALID_EPOCH",
            "accreditation_epoch must be >= 1",
        ));
    }
    let pubkey_b64url = req.public_key_b64url.trim().to_string();
    // Strict cryptographic validation of Ed25519 point (43-char unpadded Base64url).
    let _ = parse_public_key_b64url(&pubkey_b64url)?;

    let mut tx = state.pool.begin().await?;

    let exists: Option<bool> = sqlx::query_scalar(
        "SELECT accreditation_active FROM chambers WHERE chamber_id = $1",
    )
    .bind(&chamber_id)
    .fetch_optional(&mut *tx)
    .await?;

    if exists.is_none() {
        return Err(ApiError::not_found(format!(
            "chamber '{chamber_id}' not found"
        )));
    }

    if req.rotate_active {
        sqlx::query(
            r#"
            UPDATE chamber_keys
               SET status = 'ROTATED'::chamber_key_status_enum
             WHERE chamber_id = $1
               AND status = 'ACTIVE'::chamber_key_status_enum
            "#,
        )
        .bind(&chamber_id)
        .execute(&mut *tx)
        .await?;
    }

    let row = sqlx::query(
        r#"
        INSERT INTO chamber_keys (
            key_id, chamber_id, accreditation_epoch, algorithm, public_key_b64url, status
        )
        VALUES ($1, $2, $3, 'Ed25519', $4, 'ACTIVE'::chamber_key_status_enum)
        RETURNING
            key_id,
            chamber_id,
            accreditation_epoch,
            algorithm,
            public_key_b64url,
            status::TEXT AS status,
            activated_at,
            revoked_at,
            revocation_reason
        "#,
    )
    .bind(&key_id)
    .bind(&chamber_id)
    .bind(req.accreditation_epoch)
    .bind(&pubkey_b64url)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok((StatusCode::CREATED, Json(map_key_row(&row)?)))
}

/// `POST /v1/chambers/:chamber_id/keys/:key_id/revoke` — Permanently revokes a key epoch.
pub async fn revoke_chamber_key(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((chamber_id, key_id)): Path<(String, String)>,
    Json(req): Json<RevokeChamberKeyRequest>,
) -> Result<Json<ChamberKeyResponse>, ApiError> {
    require_admin(&headers, &state)?;

    let reason = validate_len_range(&req.reason, "reason", 3, 500)?;

    let row = sqlx::query(
        r#"
        UPDATE chamber_keys
           SET status = 'REVOKED'::chamber_key_status_enum,
               revoked_at = now(),
               revocation_reason = $3
         WHERE chamber_id = $1
           AND key_id = $2
        RETURNING
            key_id,
            chamber_id,
            accreditation_epoch,
            algorithm,
            public_key_b64url,
            status::TEXT AS status,
            activated_at,
            revoked_at,
            revocation_reason
        "#,
    )
    .bind(chamber_id.trim())
    .bind(key_id.trim())
    .bind(&reason)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| ApiError::not_found("chamber key not found"))?;

    Ok(Json(map_key_row(&row)?))
}

/// `GET /v1/governance/chamber-share` — Rolling 365-day share per chamber vs 35% anti-collusion cap.
pub async fn get_chamber_annual_share(
    State(state): State<AppState>,
) -> Result<Json<Vec<ChamberAnnualShareResponse>>, ApiError> {
    let rows = sqlx::query(
        r#"
        SELECT
            chamber_id,
            seat_jurisdiction_iso2,
            accreditation_active,
            annual_attestations,
            total_annual::BIGINT AS total_annual,
            share_pct,
            exceeds_35pct_cap
          FROM v_chamber_annual_share
        "#,
    )
    .fetch_all(&state.pool)
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        out.push(ChamberAnnualShareResponse {
            chamber_id: row.try_get("chamber_id")?,
            seat_jurisdiction_iso2: row.try_get("seat_jurisdiction_iso2")?,
            accreditation_active: row.try_get("accreditation_active")?,
            annual_attestations: row.try_get("annual_attestations")?,
            total_annual: row.try_get("total_annual")?,
            share_pct: row.try_get("share_pct")?,
            exceeds_35pct_cap: row.try_get("exceeds_35pct_cap")?,
        });
    }

    Ok(Json(out))
}
