pub mod api_clients;
pub mod attestations;
pub mod chambers;
pub mod contracts;
pub mod demo;
pub mod entities;

use axum::{
    extract::State,
    http::{header, HeaderName, HeaderValue, Method, StatusCode},
    routing::{get, patch, post},
    Json, Router,
};
use deontology_crypto_core::ATTESTATION_SCHEMA_JSON;
use serde::Serialize;
use serde_json::Value;
use tower_http::{
    cors::{Any, CorsLayer},
    trace::TraceLayer,
};

use crate::{config::AppConfig, error::ApiError, AppState};

#[derive(Debug, Serialize)]
struct HealthResponse {
    status: &'static str,
    service: &'static str,
    version: &'static str,
    db: &'static str,
    demo_mode: bool,
}

async fn health(State(state): State<AppState>) -> Result<Json<HealthResponse>, ApiError> {
    let ping: i32 = sqlx::query_scalar("SELECT 1")
        .fetch_one(&state.pool)
        .await?;
    if ping != 1 {
        return Err(ApiError::internal("unexpected database ping response"));
    }

    Ok(Json(HealthResponse {
        status: "ok",
        service: "deontology-api",
        version: env!("CARGO_PKG_VERSION"),
        db: "connected",
        demo_mode: state.config.demo_mode,
    }))
}

async fn get_schema() -> Result<(StatusCode, Json<Value>), ApiError> {
    let schema: Value = serde_json::from_str(ATTESTATION_SCHEMA_JSON)
        .map_err(|e| ApiError::internal(format!("embedded schema parse error: {e}")))?;
    Ok((StatusCode::OK, Json(schema)))
}

fn build_cors_layer(config: &AppConfig) -> CorsLayer {
    let methods = [
        Method::GET,
        Method::POST,
        Method::PATCH,
        Method::OPTIONS,
    ];
    let headers = [
        header::CONTENT_TYPE,
        header::AUTHORIZATION,
        HeaderName::from_static("x-api-key"),
        HeaderName::from_static("x-admin-api-key"),
    ];

    let base = CorsLayer::new()
        .allow_methods(methods)
        .allow_headers(headers);

    if config.allowed_origins.iter().any(|o| o == "*") {
        base.allow_origin(Any)
    } else {
        let parsed: Vec<HeaderValue> = config
            .allowed_origins
            .iter()
            .filter_map(|o| HeaderValue::from_str(o).ok())
            .collect();
        if parsed.is_empty() {
            base.allow_origin(Any)
        } else {
            base.allow_origin(parsed)
        }
    }
}

/// Builds the complete Axum 0.7 router for `deontology-api`.
pub fn build_router(state: AppState) -> Router {
    let cors = build_cors_layer(&state.config);

    Router::new()
        // Health & Schema
        .route("/health", get(health))
        .route("/v1/schema", get(get_schema))
        // Legal entities (KYB — LEGAL_ENTITY only)
        .route(
            "/v1/entities",
            post(entities::create_entity).get(entities::list_entities),
        )
        .route("/v1/entities/:lei", get(entities::get_entity_by_lei))
        // Accredited chambers & Ed25519 key governance
        .route(
            "/v1/chambers",
            post(chambers::create_chamber).get(chambers::list_chambers),
        )
        .route(
            "/v1/chambers/:chamber_id/keys",
            post(chambers::register_chamber_key),
        )
        .route(
            "/v1/chambers/:chamber_id/keys/:key_id/revoke",
            post(chambers::revoke_chamber_key),
        )
        .route(
            "/v1/governance/chamber-share",
            get(chambers::get_chamber_annual_share),
        )
        // Commercial contracts & off-balance-sheet collateral
        .route(
            "/v1/contracts",
            post(contracts::create_contract).get(contracts::list_contracts),
        )
        .route("/v1/contracts/:contract_id", get(contracts::get_contract))
        .route(
            "/v1/contracts/:contract_id/pdf",
            get(contracts::download_contract_pdf),
        )
        .route(
            "/v1/contracts/:contract_id/clause",
            get(contracts::download_contract_clause),
        )
        .route(
            "/v1/contracts/:contract_id/collateral",
            patch(contracts::update_collateral_status),
        )
        // Layer 1 API clients & 3-layer revenue telemetry
        .route(
            "/v1/api-clients",
            post(api_clients::create_api_client).get(api_clients::list_api_clients),
        )
        .route(
            "/v1/api-clients/:api_client_id/revoke",
            post(api_clients::revoke_api_client),
        )
        .route("/v1/metrics/revenue", get(api_clients::get_revenue_metrics))
        // Attestations, RFC 6962 proofs, and full ledger verification
        .route("/v1/attestations", post(attestations::ingest_attestation))
        .route(
            "/v1/attestations/:entry_id",
            get(attestations::get_attestation),
        )
        .route("/v1/proofs/:entry_id", get(attestations::get_merkle_proof))
        .route("/v1/ledger/verify", get(attestations::verify_ledger))
        // Deontology Status API (public data-minimized view; both aliases supported)
        .route("/v1/status/:lei", get(attestations::get_entity_status))
        .route(
            "/v1/entities/:lei/status",
            get(attestations::get_entity_status),
        )
        // Optional cryptographic demo seeding (requires DEMO_MODE=true + ADMIN_API_KEY)
        .route("/v1/demo/seed", post(demo::seed_demo_data))
        .layer(cors)
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
