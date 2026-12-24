mod entity;
mod error;
mod store;
mod validation;

use sea_orm::DatabaseConnection;

pub use entity::host_slug;
pub use error::{Result, TenantError};
pub use store::TenantStore;
pub use validation::{
    normalize_host, validate_host, validate_image_path, validate_path_prefix, validate_slug,
};

pub async fn connect(database_url: &str) -> Result<DatabaseConnection> {
    let opt = sea_orm::ConnectOptions::new(database_url.to_string());
    sea_orm::Database::connect(opt)
        .await
        .map_err(TenantError::Database)
}

pub fn new_store(db: DatabaseConnection) -> TenantStore {
    TenantStore::new(db)
}
