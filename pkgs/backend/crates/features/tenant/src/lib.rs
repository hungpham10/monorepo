mod entity;
mod error;
mod store;
mod validation;

use std::time::Duration;

use sea_orm::{ConnectOptions, DatabaseConnection};

pub use entity::host_slug;
pub use error::{Result, TenantError};
pub use store::TenantStore;
pub use validation::{
    normalize_host, validate_host, validate_image_path, validate_path_prefix, validate_slug,
};

pub async fn connect(database_url: &str) -> Result<DatabaseConnection> {
    // Production Postgres (Aiven) has a small connection ceiling (20 total,
    // 3 reserved for superuser). Keep every app pool bounded and release idle
    // connections quickly instead of SeaORM's defaults (100 max, long idle).
    let mut opt = ConnectOptions::new(database_url.to_string());
    opt.max_connections(4)
        .min_connections(0)
        .connect_timeout(Duration::from_secs(10))
        .acquire_timeout(Duration::from_secs(10))
        .idle_timeout(Duration::from_secs(30))
        .max_lifetime(Duration::from_secs(300));
    sea_orm::Database::connect(opt)
        .await
        .map_err(TenantError::Database)
}

pub fn new_store(db: DatabaseConnection) -> TenantStore {
    TenantStore::new(db)
}
