use std::env;

use deontology_crypto_core::GENESIS_PREV_HASH;

const DEFAULT_ADMIN_PLACEHOLDER: &str = "replace_with_openssl_rand_hex_32";

/// Runtime configuration parsed strictly from environment variables.
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub database_url: String,
    pub api_host: String,
    pub api_port: u16,
    pub demo_mode: bool,
    pub tax_id_pepper_hex: String,
    pub admin_api_key: String,
    pub allowed_origins: Vec<String>,
}

impl AppConfig {
    /// Loads configuration from process environment (after optional `.env` loading).
    ///
    /// Fails closed when `DEMO_MODE=false` if secrets are missing, malformed, or left at
    /// `.env.example` placeholder values.
    pub fn from_env() -> Result<Self, String> {
        let database_url = env::var("DATABASE_URL")
            .map_err(|_| "DATABASE_URL must be set".to_string())?;
        if database_url.trim().is_empty() {
            return Err("DATABASE_URL must not be empty".to_string());
        }

        let api_host = env::var("API_HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
        let api_port = env::var("API_PORT")
            .unwrap_or_else(|_| "8080".to_string())
            .parse::<u16>()
            .map_err(|e| format!("API_PORT must be a valid u16 port: {e}"))?;

        let demo_mode = parse_bool_env("DEMO_MODE", true)?;

        let tax_id_pepper_hex = env::var("TAX_ID_PEPPER_HEX")
            .unwrap_or_else(|_| GENESIS_PREV_HASH.to_string())
            .trim()
            .to_ascii_lowercase();
        if tax_id_pepper_hex.len() != 64
            || !tax_id_pepper_hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err("TAX_ID_PEPPER_HEX must be 64 lowercase hex characters (32 bytes)".to_string());
        }

        let admin_api_key = env::var("ADMIN_API_KEY")
            .unwrap_or_else(|_| DEFAULT_ADMIN_PLACEHOLDER.to_string())
            .trim()
            .to_string();

        if !demo_mode {
            if tax_id_pepper_hex == GENESIS_PREV_HASH {
                return Err(
                    "TAX_ID_PEPPER_HEX cannot be all zeros when DEMO_MODE=false".to_string(),
                );
            }
            if admin_api_key.len() < 32 || admin_api_key == DEFAULT_ADMIN_PLACEHOLDER {
                return Err(
                    "ADMIN_API_KEY must be a non-placeholder secret >= 32 chars when DEMO_MODE=false"
                        .to_string(),
                );
            }
        } else {
            if tax_id_pepper_hex == GENESIS_PREV_HASH {
                tracing::warn!(
                    "DEMO_MODE=true with zeroed TAX_ID_PEPPER_HEX; never use this in production"
                );
            }
            if admin_api_key == DEFAULT_ADMIN_PLACEHOLDER {
                tracing::warn!(
                    "DEMO_MODE=true with placeholder ADMIN_API_KEY; rotate before exposing API"
                );
            }
        }

        let allowed_origins = env::var("CORS_ALLOWED_ORIGINS")
            .unwrap_or_else(|_| "*".to_string())
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        Ok(Self {
            database_url,
            api_host,
            api_port,
            demo_mode,
            tax_id_pepper_hex,
            admin_api_key,
            allowed_origins,
        })
    }

    pub fn bind_addr(&self) -> String {
        format!("{}:{}", self.api_host, self.api_port)
    }
}

fn parse_bool_env(name: &str, default: bool) -> Result<bool, String> {
    match env::var(name) {
        Ok(raw) => match raw.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Ok(true),
            "false" | "0" | "no" => Ok(false),
            other => Err(format!("{name} must be true/false (got '{other}')")),
        },
        Err(_) => Ok(default),
    }
}
