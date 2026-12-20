use crate::error::{AuthError, Result};
use crate::store::AuthStore;
use std::env;
use std::sync::Arc;

/// Platform tenant id. Fixed by schema: `platform.internal` is tenant 1.
pub const PLATFORM_TENANT_ID: i64 = 1;

#[derive(Clone, Debug)]
pub struct AdminOidcConfig {
    pub tenant_id: i64,
    pub name: String,
    pub issuer: String,
    pub jwks_url: String,
    pub client_id: String,
    pub client_secret_ref: Option<i64>,
    pub expected_alg: String,
    pub audience: String,
    pub role_claim: String,
}

impl AdminOidcConfig {
    /// DB first (platform tenant, `ADMIN_OIDC_NAME`), env fallback in debug builds.
    pub async fn load(store: &Arc<AuthStore>) -> Result<Self> {
        let name = env::var("ADMIN_OIDC_NAME").unwrap_or_else(|_| "admin".to_string());
        let audience = env::var("ADMIN_OIDC_AUDIENCE").ok();
        let role_claim = env::var("ADMIN_ROLE_CLAIM").unwrap_or_else(|_| "roles".to_string());

        if let Some(row) = store.oidc_config(PLATFORM_TENANT_ID, &name).await? {
            let issuer = row.oidc_issuer.ok_or_else(|| {
                AuthError::AuthUnavailable(format!("sys_oidc[{name}] has no oidc_issuer"))
            })?;
            let jwks_url = row.oidc_jwks_url.ok_or_else(|| {
                AuthError::AuthUnavailable(format!("sys_oidc[{name}] has no oidc_jwks_url"))
            })?;
            let client_id = row.oidc_client_id.ok_or_else(|| {
                AuthError::AuthUnavailable(format!("sys_oidc[{name}] has no oidc_client_id"))
            })?;

            return Ok(Self {
                tenant_id: PLATFORM_TENANT_ID,
                name,
                audience: audience.unwrap_or_else(|| client_id.clone()),
                issuer,
                jwks_url,
                client_secret_ref: row.oidc_client_secret,
                expected_alg: row.oidc_expected_alg.unwrap_or_else(|| "RS256".into()),
                client_id,
                role_claim,
            });
        }

        if cfg!(debug_assertions) {
            let issuer = env_var("ADMIN_OIDC_ISSUER")?;
            let jwks_url = env_var("ADMIN_OIDC_JWKS_URL")?;
            let client_id = env_var("ADMIN_OIDC_CLIENT_ID")?;

            return Ok(Self {
                tenant_id: PLATFORM_TENANT_ID,
                name,
                audience: audience.unwrap_or_else(|| client_id.clone()),
                issuer,
                jwks_url,
                client_secret_ref: None,
                expected_alg: env::var("ADMIN_OIDC_ALG").unwrap_or_else(|_| "RS256".into()),
                client_id,
                role_claim,
            });
        }

        Err(AuthError::AuthUnavailable(format!(
            "no sys_oidc row for platform tenant {PLATFORM_TENANT_ID} named '{name}'"
        )))
    }
}

fn env_var(key: &str) -> Result<String> {
    env::var(key).map_err(|_| AuthError::AuthUnavailable(format!("{key} is not set")))
}
