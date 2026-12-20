//! Composition root for the admin API (Track A foundation + Track B routes).
//!
//! `AdminServices` wires `TenantStore`, `TokenServices` and `AuthServices`
//! together. Track B adds the authenticated admin routes on their own Unix
//! socket (`routes.rs`) and the bundle exporter trigger they share.

pub mod admin;
pub mod config;
pub mod entity;
pub mod jq;
pub mod sys_registry;
pub mod routes;
pub mod ui;

use std::sync::Arc;

use auth::{AuthError, AuthServices, AuthState, AdminOidcConfig, AdminRbac, JwksCache, JwtVerifier};
use crypto::MasterKey;
use sea_orm::DatabaseConnection;
use tenant::{TenantError, TenantStore};
use token::{TokenError, TokenServices, TokenStore};

pub use config::AdminConfig;
pub use routes::AdminRuntime;
pub use sys_registry::SysRegistryService;

#[derive(Debug, thiserror::Error)]
pub enum AdminError {
    #[error("sys registry: {0}")]
    SysRegistry(#[from] sys_registry::SysError),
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

/// The admin services plus the store they share and the master key used to
/// seal vault secrets.
pub struct AdminServices {
    pub store: Arc<TenantStore>,
    pub tokens: TokenServices,
    pub auth: AuthServices,
    pub db: DatabaseConnection,
    pub auth_store: Arc<auth::store::AuthStore>,
    pub master_key: MasterKey,
    /// API/table/article registry port từ algorithm (`sys_api_map`, `sys_table_map`, `sys_database_map`, `sys_articlemap`).
    pub sys_registry: Arc<SysRegistryService>,
    pub jwks_cache_ttl_secs: u64,
    pub clock_skew_secs: u64,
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
        let token_store = Arc::new(TokenStore::new(
            db.clone(),
            master_key.clone(),
            config.service_token_cache_ttl_secs,
        ));
        let sys_registry = Arc::new(SysRegistryService::new(db.clone(), token_store.clone()));
        let tokens = TokenServices::new(token_store);

        let auth_store = Arc::new(auth::store::AuthStore::new(db.clone()));
        let auth = AuthServices::new(auth_store.clone());

        Ok(Self {
            store,
            tokens,
            auth,
            db,
            auth_store,
            master_key,
            sys_registry,
            jwks_cache_ttl_secs: config.jwks_cache_ttl_secs,
            clock_skew_secs: config.clock_skew_secs,
        })
    }

    /// Build the OIDC JWT verifier + RBAC mapper used by the admin listener.
    pub async fn auth_state(&self) -> auth::Result<AuthState> {
        let config = Arc::new(AdminOidcConfig::load(&self.auth_store).await?);
        let jwks = Arc::new(JwksCache::new(self.jwks_cache_ttl_secs));
        let verifier = Arc::new(JwtVerifier::new(
            jwks,
            config,
            self.clock_skew_secs,
        ));
        let rbac = Arc::new(
            AdminRbac::load(&self.auth_store, auth::PLATFORM_TENANT_ID).await?,
        );
        Ok(AuthState { verifier, rbac })
    }
}
