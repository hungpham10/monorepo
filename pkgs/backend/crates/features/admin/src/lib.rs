//! Composition root for the admin foundation crates.
//!
//! Slice S6 keeps this deliberately thin: it wires `TenantStore`,
//! `TokenServices` and `AuthServices` together so the HTTP layer (added in
//! Track B once `serve_all` exists) has a single handle to hold.

pub mod admin;
pub mod config;

use crypto::MasterKey;
use auth::{AuthError, AuthServices};
use tenant::{TenantError, TenantStore};
use token::{TokenError, TokenServices, TokenStore};
use std::sync::Arc;

pub use config::AdminConfig;

#[derive(Debug, thiserror::Error)]
pub enum AdminError {
    #[error("tenant: {0}")]
    Tenant(#[from] TenantError),
    #[error("token: {0}")]
    Token(#[from] TokenError),
    #[error("auth: {0}")]
    Auth(#[from] AuthError),
    #[error("crypto: {0}")]
    Crypto(#[from] crypto::CryptoError),
}

pub type Result<T> = std::result::Result<T, AdminError>;

/// The three admin services plus the store they share.
pub struct AdminServices {
    pub store: Arc<TenantStore>,
    pub tokens: TokenServices,
    pub auth: AuthServices,
}

impl AdminServices {
    /// Connect to Postgres and build every admin service.
    ///
    /// Fails closed: no `MASTER_KEY` or no admin OIDC config means no admin
    /// services, rather than a partially working surface.
    pub async fn connect(config: &AdminConfig) -> Result<Self> {
        let db = tenant::connect(&config.database_url).await?;
        let store = Arc::new(TenantStore::new(db.clone()));

        let master_key = MasterKey::parse(&config.master_key)?;
        let tokens = TokenServices::new(
            Arc::new(TokenStore::new(db.clone(), master_key.clone(), config.service_token_cache_ttl_secs)),
        );

        let auth_store = Arc::new(auth::store::AuthStore::new(db.clone()));
        let auth = AuthServices::new(auth_store);

        Ok(Self { store, tokens, auth })
    }
}