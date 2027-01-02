mod config;
mod entity;
mod error;
mod extractor;
mod jwks;
mod rbac;
mod services;
mod store;
mod verify;

pub use config::{AdminOidcConfig, PLATFORM_TENANT_ID};
pub use entity::{KeyVersion, Oidc, OidcColumn, OidcModel, RoleEntity, RoleMap};
pub use error::{AuthError, Result};
pub use extractor::{AdminUser, AuthHttpError, AuthState, admin_scope, authenticate};
pub use jwks::JwksCache;
pub use rbac::AdminRbac;
pub use services::AuthServices;
pub use store::AuthStore;
pub use verify::{JwtClaims, JwtVerifier};

use std::time::Duration;

use sea_orm::DatabaseConnection;

pub async fn connect(database_url: &str) -> Result<DatabaseConnection> {
    let mut opt = sea_orm::ConnectOptions::new(database_url.to_string());
    opt.max_connections(4)
        .min_connections(0)
        .connect_timeout(Duration::from_secs(10))
        .acquire_timeout(Duration::from_secs(10))
        .idle_timeout(Duration::from_secs(30))
        .max_lifetime(Duration::from_secs(300));
    sea_orm::Database::connect(opt)
        .await
        .map_err(AuthError::Database)
}

pub fn new_store(db: DatabaseConnection) -> AuthStore {
    AuthStore::new(db)
}
