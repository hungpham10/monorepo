use crate::Result;
use std::env;

/// Admin runtime configuration, read from the environment.
#[derive(Clone, Debug)]
pub struct AdminConfig {
    pub database_url: String,
    pub master_key: String,
    pub service_token_cache_ttl_secs: u64,
    pub jwks_cache_ttl_secs: u64,
    pub clock_skew_secs: u64,
}

impl AdminConfig {
    pub fn from_env() -> Result<Self> {
        let database_url = env::var("DATABASE_URL")
            .or_else(|_| env::var("DB_DSN"))
            .map_err(|_| {
                crate::AdminError::Tenant(tenant::TenantError::InvalidArgument(
                    "DATABASE_URL or DB_DSN must be set".into(),
                ))
            })?;

        let master_key = env::var("MASTER_KEY").map_err(|_| {
            crate::AdminError::Tenant(tenant::TenantError::InvalidArgument(
                "MASTER_KEY must be set".into(),
            ))
        })?;

        Ok(Self {
            database_url,
            master_key,
            service_token_cache_ttl_secs: env_u64("TOKEN_CACHE_TTL_SECS", 60),
            jwks_cache_ttl_secs: env_u64("JWKS_CACHE_TTL_SECS", 300),
            clock_skew_secs: env_u64("JWT_CLOCK_SKEW_SECS", 60),
        })
    }
}

fn env_u64(key: &str, default: u64) -> u64 {
    env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}
