pub mod config;
pub mod entity;
pub mod error;
pub mod extractor;
pub mod jwks;
pub mod rbac;
pub mod services;
pub mod store;
pub mod verify;

pub use config::{AdminOidcConfig, PLATFORM_TENANT_ID};
pub use entity::{KeyVersion, Oidc, RoleEntity, RoleMap};
pub use error::{AuthError, Result};
pub use extractor::{AdminUser, AuthHttpError, AuthState, admin_scope, authenticate};
pub use jwks::JwksCache;
pub use rbac::AdminRbac;
pub use services::AuthServices;
pub use store::AuthStore;
pub use verify::{JwtClaims, JwtVerifier};

use sea_orm::DatabaseConnection;

pub async fn connect(database_url: &str) -> Result<DatabaseConnection> {
    let opt = sea_orm::ConnectOptions::new(database_url.to_string());
    sea_orm::Database::connect(opt).await.map_err(AuthError::Database)
}

pub fn new_store(db: DatabaseConnection) -> AuthStore {
    AuthStore::new(db)
}