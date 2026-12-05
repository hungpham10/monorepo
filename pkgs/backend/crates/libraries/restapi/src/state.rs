use std::io::Error;
use std::sync::Arc;

use resolver::Resolver;
use sea_orm::DatabaseConnection;
use secret::Secret;

#[derive(Clone)]
pub struct AppState {
    secret: Arc<Secret>,
    resolver: Option<Arc<Resolver>>,
}

impl AppState {
    pub async fn new() -> Result<Self, Error> {
        let secret = Arc::new(Secret::new().await?);
        let resolver = Arc::new(Resolver::new(secret.clone()).await?);

        Ok(Self {
            secret,
            resolver: Some(resolver),
        })
    }

    /// State without a database, cache or stream backend.
    ///
    /// Gates and routes that only inspect the request input work against this
    /// state; calling [`AppState::database`] on it panics. Useful for tests.
    pub fn stateless() -> Self {
        Self {
            secret: Arc::new(Secret::stateless()),
            resolver: None,
        }
    }

    pub async fn secret(&self, key: &str, path: &str) -> Result<String, Error> {
        self.secret.get(key, path).await
    }

    pub async fn database(&self, tenant_id: i64) -> &DatabaseConnection {
        self.resolver
            .as_ref()
            .expect("AppState has no database backend")
            .database(tenant_id)
    }
}
