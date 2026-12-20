use crate::error::{AuthError, Result};
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey};
use reqwest::Client;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

#[derive(Clone, Debug)]
struct CachedJwks {
    keys: JwkSet,
    fetched_at: Instant,
}

pub struct JwksCache {
    client: Client,
    cache: Arc<RwLock<HashMap<String, CachedJwks>>>,
    ttl: Duration,
}

impl JwksCache {
    pub fn new(ttl_secs: u64) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("Failed to create HTTP client");

        Self {
            client,
            cache: Arc::new(RwLock::new(HashMap::new())),
            ttl: Duration::from_secs(ttl_secs),
        }
    }

    pub async fn get_jwks(&self, jwks_url: &str) -> Result<JwkSet> {
        let now = Instant::now();

        {
            let cache = self.cache.read().await;
            if let Some(cached) = cache.get(jwks_url)
                && now.duration_since(cached.fetched_at) < self.ttl
            {
                return Ok(cached.keys.clone());
            }
        }

        let response = self
            .client
            .get(jwks_url)
            .send()
            .await
            .map_err(|e| AuthError::JwksFetchFailed(e.to_string()))?;

        if !response.status().is_success() {
            return Err(AuthError::JwksFetchFailed(format!(
                "JWKS endpoint returned {}",
                response.status()
            )));
        }

        let jwks: JwkSet = response
            .json()
            .await
            .map_err(|e| AuthError::JwksFetchFailed(e.to_string()))?;

        let mut cache = self.cache.write().await;
        cache.insert(
            jwks_url.to_string(),
            CachedJwks {
                keys: jwks.clone(),
                fetched_at: Instant::now(),
            },
        );

        Ok(jwks)
    }

    /// Look up the decoding key for a `kid`.
    pub async fn get_decoding_key(
        &self,
        jwks_url: &str,
        kid: &str,
        alg: Algorithm,
    ) -> Result<DecodingKey> {
        let jwks = self.get_jwks(jwks_url).await?;
        let jwk = jwks.find(kid).ok_or_else(|| {
            AuthError::JwtVerificationFailed(format!("kid '{}' not in JWKS", kid))
        })?;

        DecodingKey::from_jwk(jwk).map_err(|e| {
            AuthError::JwtVerificationFailed(format!("invalid JWK for alg {alg:?}: {e}"))
        })
    }
}
