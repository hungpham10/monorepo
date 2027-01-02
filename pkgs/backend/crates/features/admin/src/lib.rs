//! Composition root for the admin API (Track A foundation + Track B routes).
//!
//! `AdminServices` wires `TenantStore`, `TokenServices`, `AuthServices`, and
//! the dynamic API/table/content registries together. Track B adds the
//! authenticated admin routes on their own Unix socket (`routes.rs`) and the
//! bundle exporter trigger they share.

mod admin;
mod config;
mod content;
mod entity;
mod routes;
pub mod ui;

use std::sync::Arc;

use auth::{
    AdminOidcConfig, AdminRbac, AuthError, AuthServices, AuthState, JwksCache, JwtVerifier,
};
use crypto::MasterKey;
use sea_orm::DatabaseConnection;
use secret::Secret;
use tenant::{TenantError, TenantStore};
use token::{TokenError, TokenServices, TokenStore};

pub use admin::configure;
pub use config::AdminConfig;
pub use content::ContentService;
pub use routes::{AdminRuntime, configure as configure_routes};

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

/// The admin services plus the store they share and the master key used to
/// seal vault secrets.
pub struct AdminServices {
    pub store: Arc<TenantStore>,
    pub tokens: TokenServices,
    pub auth: AuthServices,
    pub db: DatabaseConnection,
    /// S3-compatible object store for image uploads; `None` when S3 is not
    /// configured (upload/delete of S3 objects then fail closed with 503).
    pub storage: Option<Arc<dyn storage::ObjectStore>>,
    pub auth_store: Arc<auth::AuthStore>,
    pub master_key: MasterKey,
    /// `sys_api_map`: HTTP API schemas + jq parser execution.
    pub api: Arc<dynapi::DynApiService>,
    /// `sys_table_map` / `sys_database_map`: dynamic RDBMS schemas.
    pub tables: Arc<dyntables::DynTableService>,
    /// `sys_articlemap` / `sys_sitemap` content registry.
    pub content: Arc<ContentService>,
    pub devices: Arc<device::DeviceService>,
    pub jwks_cache_ttl_secs: u64,
    pub clock_skew_secs: u64,
}

impl AdminServices {
    /// Connect to Postgres and build every admin service.
    ///
    /// Fails closed: no `MASTER_KEY` or no admin OIDC config means no admin
    /// services, rather than a partially working surface.
    pub async fn connect_with_secret(config: &AdminConfig, secret: Arc<Secret>) -> Result<Self> {
        let db = tenant::connect(&config.database_url).await?;
        let store = Arc::new(TenantStore::new(db.clone()));

        let master_key = MasterKey::parse(&config.master_key)?;
        let token_store = Arc::new(TokenStore::new(
            db.clone(),
            master_key.clone(),
            config.service_token_cache_ttl_secs,
        ));
        let api = Arc::new(dynapi::DynApiService::new(db.clone()));
        let tables = Arc::new(dyntables::DynTableService::new(
            db.clone(),
            token_store.clone(),
        ));
        let content = Arc::new(ContentService::new(db.clone()));
        let tokens = TokenServices::new(token_store);
        let object_store = storage::S3Store::from_env_with_secret(&secret)
            .await
            .map(|store| Arc::new(store) as Arc<dyn storage::ObjectStore>);

        let auth_store = Arc::new(auth::AuthStore::new(db.clone()));
        let auth = AuthServices::new(auth_store.clone());
        let devices = Arc::new(device::DeviceService::new(
            db.clone(),
            master_key.clone(),
            device::DeviceConfig::from_env(),
        ));

        Ok(Self {
            devices,
            store,
            tokens,
            auth,
            db,
            storage: object_store,
            auth_store,
            master_key,
            api,
            tables,
            content,
            jwks_cache_ttl_secs: config.jwks_cache_ttl_secs,
            clock_skew_secs: config.clock_skew_secs,
        })
    }

    /// Connect using environment variables only (no Infisical lookup).
    ///
    /// Kept for tests/local tools; the server passes a real `Secret` so S3
    /// settings can be loaded lazily from Infisical.
    pub async fn connect(config: &AdminConfig) -> Result<Self> {
        Self::connect_with_secret(config, Arc::new(Secret::stateless())).await
    }

    /// Build the OIDC JWT verifier + RBAC mapper used by the admin listener.
    pub async fn auth_state(&self) -> auth::Result<AuthState> {
        let config = Arc::new(AdminOidcConfig::load(&self.auth_store).await?);
        let jwks = Arc::new(JwksCache::new(self.jwks_cache_ttl_secs));
        let verifier = Arc::new(JwtVerifier::new(jwks, config, self.clock_skew_secs));
        let rbac = Arc::new(AdminRbac::load(&self.auth_store, auth::PLATFORM_TENANT_ID).await?);
        Ok(AuthState { verifier, rbac })
    }
}
