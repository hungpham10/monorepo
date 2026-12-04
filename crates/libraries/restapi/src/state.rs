use std::io::Error;
use std::sync::Arc;

use sea_orm::DatabaseConnection;
use secret::Secret;
use resolver::Resolver;

#[derive(Clone)]
pub struct AppState {
    secret: Arc<Secret>,
    resolver: Arc<Resolver>,
}

impl AppState {
    pub async fn new() -> Result<Self, Error> {
        let secret = Arc::new(Secret::new().await?);
        let resolver = Arc::new(Resolver::new(secret.clone()).await?);

        Ok(Self { secret, resolver, })
    }

    pub async fn secret(&self, key: &str, path: &str) -> Result<String, Error> {
        self.secret.get(key, path).await
    }

    pub async fn database(&self, tenant_id: i64) -> &DatabaseConnection {
        self.resolver.database(tenant_id)
    }
}
