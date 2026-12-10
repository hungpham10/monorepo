pub mod entity;
pub mod error;
pub mod store;
pub mod validation;

pub use error::{TenantError, Result};
pub use store::TenantStore;
pub use entity::{tenant, host_slug};
pub use validation::{normalize_host, validate_slug, validate_host, validate_path_prefix};
use sea_orm::DatabaseConnection;

pub async fn connect(database_url: &str) -> Result<DatabaseConnection> {
    let opt = sea_orm::ConnectOptions::new(database_url.to_string());
    sea_orm::Database::connect(opt).await.map_err(TenantError::Database)
}

pub fn new_store(db: DatabaseConnection) -> TenantStore {
    TenantStore::new(db)
}