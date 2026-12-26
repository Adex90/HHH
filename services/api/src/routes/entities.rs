use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use chrono::{DateTime, Utc};
use deontology_crypto_core::compute_salted_tax_id_hash;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::{
    auth::require_admin,
    error::ApiError,
    validation::{validate_iso2, validate_lei, validate_len_range},
    AppState,
};

#[derive(Debug, Deserialize)]
pub struct CreateEntityRequest {
    pub entity_type: Option<String>,
    pub lei: String,
    pub legal_name: String,
    pub jurisdiction_iso2: String,
    pub tax_id: String,
}

#[derive(Debug, Deserialize)]
pub struct ListEntitiesQuery {
    pub jurisdiction_iso2: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct EntityResponse {
    pub id: Uuid,
    pub entity_type: String,
    pub lei: String,
    pub legal_name: String,
    pub jurisdiction_iso2: String,
    pub tax_id_salted_sha256: String,
    pub created_at: DateTime<Utc>,
}

fn map_entity_row(row: &sqlx::postgres::PgRow) -> Result<EntityResponse, ApiError> {
    Ok(EntityResponse {
        id: row.try_get("id")?,
        entity_type: row.try_get("entity_type")?,
        lei: row.try_get("lei")?,
        legal_name: row.try_get("legal_name")?,
        jurisdiction_iso2: row.try_get("jurisdiction_iso2")?,
        tax_id_salted_sha256: row.try_get("tax_id_salted_sha256")?,
        created_at: row.try_get("created_at")?,
    })
}

/// `POST /v1/entities` — Onboards a `LEGAL_ENTITY` with peppered SHA-256 tax ID hashing.
pub async fn create_entity(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateEntityRequest>,
) -> Result<(StatusCode, Json<EntityResponse>), ApiError> {
    require_admin(&headers, &state)?;

    if let Some(et) = req.entity_type.as_deref() {
        if et.trim() != "LEGAL_ENTITY" {
            return Err(ApiError::unprocessable(
                "LEGAL_ENTITY_ONLY",
                "only LEGAL_ENTITY onboarding is permitted; natural persons are excluded",
            ));
        }
    }

    let lei = validate_lei(&req.lei)?;
    let legal_name = validate_len_range(&req.legal_name, "legal_name", 2, 200)?;
    let jurisdiction_iso2 = validate_iso2(&req.jurisdiction_iso2, "jurisdiction_iso2")?;
    let tax_id_salted_sha256 =
        compute_salted_tax_id_hash(&req.tax_id, &state.config.tax_id_pepper_hex)?;

    let row = sqlx::query(
        r#"
        INSERT INTO entities (entity_type, lei, legal_name, jurisdiction_iso2, tax_id_salted_sha256)
        VALUES ('LEGAL_ENTITY'::entity_type_enum, $1, $2, $3, $4)
        RETURNING
            id,
            entity_type::TEXT AS entity_type,
            lei,
            legal_name,
            jurisdiction_iso2,
            tax_id_salted_sha256,
            created_at
        "#,
    )
    .bind(&lei)
    .bind(&legal_name)
    .bind(&jurisdiction_iso2)
    .bind(&tax_id_salted_sha256)
    .fetch_one(&state.pool)
    .await?;

    Ok((StatusCode::CREATED, Json(map_entity_row(&row)?)))
}

/// `GET /v1/entities` — Lists onboarded legal entities (admin-scoped).
pub async fn list_entities(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListEntitiesQuery>,
) -> Result<Json<Vec<EntityResponse>>, ApiError> {
    require_admin(&headers, &state)?;

    let limit = query.limit.unwrap_or(100).clamp(1, 500);
    let rows = if let Some(ref iso2_raw) = query.jurisdiction_iso2 {
        let iso2 = validate_iso2(iso2_raw, "jurisdiction_iso2")?;
        sqlx::query(
            r#"
            SELECT
                id,
                entity_type::TEXT AS entity_type,
                lei,
                legal_name,
                jurisdiction_iso2,
                tax_id_salted_sha256,
                created_at
              FROM entities
             WHERE jurisdiction_iso2 = $1
             ORDER BY created_at DESC
             LIMIT $2
            "#,
        )
        .bind(iso2)
        .bind(limit)
        .fetch_all(&state.pool)
        .await?
    } else {
        sqlx::query(
            r#"
            SELECT
                id,
                entity_type::TEXT AS entity_type,
                lei,
                legal_name,
                jurisdiction_iso2,
                tax_id_salted_sha256,
                created_at
              FROM entities
             ORDER BY created_at DESC
             LIMIT $1
            "#,
        )
        .bind(limit)
        .fetch_all(&state.pool)
        .await?
    };

    let entities = rows
        .iter()
        .map(map_entity_row)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(entities))
}

/// `GET /v1/entities/:lei` — Fetches a single onboarded legal entity (admin-scoped).
pub async fn get_entity_by_lei(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(lei_raw): Path<String>,
) -> Result<Json<EntityResponse>, ApiError> {
    require_admin(&headers, &state)?;
    let lei = validate_lei(&lei_raw)?;

    let row = sqlx::query(
        r#"
        SELECT
            id,
            entity_type::TEXT AS entity_type,
            lei,
            legal_name,
            jurisdiction_iso2,
            tax_id_salted_sha256,
            created_at
          FROM entities
         WHERE lei = $1
        "#,
    )
    .bind(lei)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| ApiError::not_found("entity not found"))?;

    Ok(Json(map_entity_row(&row)?))
}
