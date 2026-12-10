use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::io::Error;
use std::sync::{Arc, RwLock};

use resolver::Resolver;
use sea_orm::DatabaseConnection;
use secret::Secret;

#[derive(Clone)]
pub struct AppState {
    secret: Arc<Secret>,
    resolver: Option<Arc<Resolver>>,
    extensions: Arc<RwLock<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>>,
}

impl AppState {
    pub async fn new() -> Result<Self, Error> {
        let secret = Arc::new(Secret::new().await?);
        let resolver = Arc::new(Resolver::new(secret.clone()).await?);

        Ok(Self {
            secret,
            resolver: Some(resolver),
            extensions: Arc::new(RwLock::new(HashMap::new())),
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
            extensions: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub async fn secret(&self, key: &str, path: &str) -> Result<String, Error> {
        self.secret.get(key, path).await
    }

    /// Whether a database backend is attached. Admin scope uses this to fail
    /// closed with 503 when the DB is down instead of panicking in
    /// [`AppState::database`]; public routes never query the DB.
    pub fn has_database(&self) -> bool {
        self.resolver.is_some()
    }

    pub async fn database(&self, tenant_id: i64) -> &DatabaseConnection {
        self.resolver
            .as_ref()
            .expect("AppState has no database backend")
            .database(tenant_id)
    }

    pub fn insert<T: Send + Sync + 'static>(&self, value: Arc<T>) -> Option<Arc<T>> {
        let mut map = self
            .extensions
            .write()
            .expect("AppState extensions poisoned");
        map.insert(TypeId::of::<T>(), value)
            .and_then(|old| old.downcast::<T>().ok())
    }

    pub fn extension<T: Send + Sync + 'static>(&self) -> Option<Arc<T>> {
        let map = self
            .extensions
            .read()
            .expect("AppState extensions poisoned");
        map.get(&TypeId::of::<T>())
            .cloned()
            .and_then(|value| value.downcast::<T>().ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    struct Counter(u32);

    #[test]
    fn extensions_roundtrip_and_replace() {
        let state = AppState::stateless();
        assert!(state.extension::<Counter>().is_none());

        let first = Arc::new(Counter(1));
        assert!(state.insert(first.clone()).is_none());
        assert_eq!(state.extension::<Counter>().as_deref(), Some(&Counter(1)));

        let second = Arc::new(Counter(2));
        let old = state.insert(second.clone()).expect("previous value");
        assert_eq!(old.as_ref(), &Counter(1));
        assert_eq!(state.extension::<Counter>().as_deref(), Some(&Counter(2)));
    }

    #[test]
    fn stateless_state_has_no_database() {
        assert!(!AppState::stateless().has_database());
    }

    #[test]
    fn extensions_wrong_type_is_none_and_clone_shares() {
        let state = AppState::stateless();
        state.insert(Arc::new(Counter(7)));

        assert!(state.extension::<String>().is_none());

        let clone = state.clone();
        assert_eq!(clone.extension::<Counter>().as_deref(), Some(&Counter(7)));
        clone.insert(Arc::new(Counter(9)));
        assert_eq!(state.extension::<Counter>().as_deref(), Some(&Counter(9)));
    }
}
