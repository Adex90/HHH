//! Deontology Clearing REST API & Deontology Status API (Axum 0.7 + SQLx + PostgreSQL 16).

pub mod auth;
pub mod clauses;
pub mod pdf;
pub mod config;
pub mod error;
pub mod routes;
pub mod validation;

use sqlx::PgPool;

pub use config::AppConfig;
pub use routes::build_router;

/// Shared cloneable application state injected into Axum handlers.
#[derive(Debug, Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub config: AppConfig,
}
