use crate::entity::UserColumn;
use crate::entity::token_map;
use crate::entity::user;

use crate::error::{Result, TokenError};
use base64::Engine;
use chrono::{DateTime, FixedOffset, Utc};
use crypto::sha256_hex;
use crypto::{MasterKey, open, seal};
use rand::RngCore;
use sea_orm::sea_query::OnConflict;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, IntoActiveModel, QueryFilter,
    QuerySelect, Set, TransactionTrait,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

/// Decrypted service-token cache: `(tenant_id, service) -> (plaintext, expires_at)`.
type TokenCache = Arc<RwLock<HashMap<(i64, String), (Vec<u8>, Instant)>>>;

/// Token store - handles both service tokens (sys_token_map) and user tokens (sys_user)
pub struct TokenStore {
    db: DatabaseConnection,
    master_key: MasterKey,
    cache: TokenCache,
    cache_ttl: Duration,
}

impl TokenStore {
    pub fn new(db: DatabaseConnection, master_key: MasterKey, cache_ttl_secs: u64) -> Self {
        Self {
            db,
            master_key,
            cache: Arc::new(RwLock::new(HashMap::new())),
            cache_ttl: Duration::from_secs(cache_ttl_secs),
        }
    }

    pub fn db(&self) -> &DatabaseConnection {
        &self.db
    }

    // ============================================================
    // Service tokens (sys_token_map)
    // ============================================================

    pub async fn put_service_token(
        &self,
        tenant_id: i64,
        service: &str,
        plaintext: &[u8],
    ) -> Result<()> {
        let blob = seal(
            &self.master_key,
            format!("{}:{}", tenant_id, service).as_bytes(),
            plaintext,
        )?;

        let txn = self.db.begin().await?;
        token_map::Entity::insert(token_map::ActiveModel {
            tenant_id: Set(tenant_id),
            service: Set(service.to_string()),
            token: Set(blob),
            ..Default::default()
        })
        .on_conflict(
            OnConflict::columns([token_map::Column::TenantId, token_map::Column::Service])
                .update_columns([token_map::Column::Token, token_map::Column::UpdatedAt])
                .to_owned(),
        )
        .exec(&txn)
        .await?;
        txn.commit().await?;

        // Invalidate cache
        let mut cache = self.cache.write().await;
        cache.remove(&(tenant_id, service.to_string()));

        Ok(())
    }

    pub async fn get_service_token(&self, tenant_id: i64, service: &str) -> Result<Vec<u8>> {
        // Check cache first
        {
            let cache = self.cache.read().await;
            if let Some((value, expires_at)) = cache.get(&(tenant_id, service.to_string()))
                && *expires_at > Instant::now()
            {
                return Ok(value.clone());
            }
        }

        // Cache miss or expired - decrypt from DB
        let record: Option<token_map::Model> = token_map::Entity::find()
            .filter(token_map::Column::TenantId.eq(tenant_id))
            .filter(token_map::Column::Service.eq(service))
            .one(&self.db)
            .await?;

        let record = record.ok_or(TokenError::ServiceTokenNotFound {
            tenant_id,
            service: service.to_string(),
        })?;

        let plaintext = open(
            &self.master_key,
            format!("{}:{}", tenant_id, service).as_bytes(),
            &record.token,
        )?;

        // Update cache
        let mut cache = self.cache.write().await;
        cache.insert(
            (tenant_id, service.to_string()),
            (plaintext.clone(), Instant::now() + self.cache_ttl),
        );

        Ok(plaintext)
    }

    pub async fn delete_service_token(&self, tenant_id: i64, service: &str) -> Result<()> {
        token_map::Entity::delete_many()
            .filter(token_map::Column::TenantId.eq(tenant_id))
            .filter(token_map::Column::Service.eq(service))
            .exec(&self.db)
            .await?;

        // Invalidate cache
        let mut cache = self.cache.write().await;
        cache.remove(&(tenant_id, service.to_string()));

        Ok(())
    }

    pub async fn list_service_tokens(&self, tenant_id: i64) -> Result<Vec<String>> {
        Ok(token_map::Entity::find()
            .filter(token_map::Column::TenantId.eq(tenant_id))
            .select_only()
            .column(token_map::Column::Service)
            .into_tuple::<String>()
            .all(&self.db)
            .await?)
    }

    // ============================================================
    // User tokens (sys_user) - abt_* tokens
    // ============================================================

    pub async fn issue_user_token(
        &self,
        tenant_id: i64,
        user_id: &str,
        expires_at: Option<DateTime<Utc>>,
    ) -> Result<(String, String, Option<DateTime<Utc>>)> {
        // Generate 32 random bytes
        let mut token_bytes = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut token_bytes);

        // Base64url encode (no padding)
        let token_b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(token_bytes);
        let plaintext_token = format!("abt_{}", token_b64);

        // Compute SHA-256 hash for storage
        let token_hash = sha256_hex(plaintext_token.as_bytes());

        let txn = self.db.begin().await?;

        // Convert Utc to FixedOffset for storage
        let expires_at_fixed =
            expires_at.map(|dt| dt.with_timezone(&FixedOffset::east_opt(0).unwrap()));

        user::ActiveModel {
            tenant_id: Set(tenant_id),
            user_id: Set(user_id.to_string()),
            token_hash: Set(token_hash.clone()),
            token_id: Set(None),
            expires_at: Set(expires_at_fixed),
            revoked_at: Set(None),
            last_used_at: Set(None),
            purpose: Set("user".to_string()),
            scopes: Set(serde_json::json!([])),
            used_count: Set(0),
            ..Default::default()
        }
        .insert(&txn)
        .await?;

        txn.commit().await?;

        Ok((plaintext_token, token_hash, expires_at))
    }

    pub async fn resolve_user_token(
        &self,
        tenant_id: i64,
        presented_token: &str,
    ) -> Result<String> {
        let token_hash = sha256_hex(presented_token.as_bytes());

        let txn = self.db.begin().await?;

        let user_model: Option<user::Model> = user::Entity::find()
            .filter(UserColumn::TenantId.eq(tenant_id))
            .filter(UserColumn::TokenHash.eq(&token_hash))
            .one(&txn)
            .await?;

        let user_model = user_model.ok_or(TokenError::UserTokenNotFound)?;

        // Save user_id before moving user_model
        let user_id = user_model.user_id.clone();

        // Check expiration
        if let Some(expires_at) = user_model.expires_at {
            let expires_utc: DateTime<Utc> = expires_at.into();
            if expires_utc < Utc::now() {
                return Err(TokenError::TokenExpired);
            }
        }

        // Check revocation
        if user_model.revoked_at.is_some() {
            return Err(TokenError::TokenRevoked);
        }
        // AI ingest tokens must never authenticate as a normal user token.
        if user_model.purpose == "ai_ingest" {
            return Err(TokenError::UserTokenNotFound);
        }

        // Update last_used_at
        let mut active_model = user_model.into_active_model();
        let now_fixed = Utc::now().with_timezone(&FixedOffset::east_opt(0).unwrap());
        active_model.last_used_at = Set(Some(now_fixed));
        active_model.update(&txn).await?;

        txn.commit().await?;

        Ok(user_id)
    }

    pub async fn revoke_user_token_by_hash(&self, tenant_id: i64, token_hash: &str) -> Result<()> {
        let txn = self.db.begin().await?;

        let user_model: Option<user::Model> = user::Entity::find()
            .filter(UserColumn::TenantId.eq(tenant_id))
            .filter(UserColumn::TokenHash.eq(token_hash))
            .one(&txn)
            .await?;

        let user_model = user_model.ok_or(TokenError::UserTokenNotFound)?;

        let mut active_model = user_model.into_active_model();
        let now_fixed = Utc::now().with_timezone(&FixedOffset::east_opt(0).unwrap());
        active_model.revoked_at = Set(Some(now_fixed));
        active_model.update(&txn).await?;

        txn.commit().await?;

        Ok(())
    }

    pub async fn revoke_user_token(&self, tenant_id: i64, presented_token: &str) -> Result<()> {
        let token_hash = sha256_hex(presented_token.as_bytes());
        self.revoke_user_token_by_hash(tenant_id, &token_hash).await
    }

    pub async fn list_user_tokens(&self, tenant_id: i64) -> Result<Vec<user::Model>> {
        Ok(user::Entity::find()
            .filter(UserColumn::TenantId.eq(tenant_id))
            .all(&self.db)
            .await?)
    }

    /// Issue a short-lived `abt_` token for LLM ingest (purpose=ai_ingest).
    /// Reuses sys_user; each token gets its own `ai:<uuid>` user_id so the
    /// (tenant_id, user_id) unique constraint is never hit.
    #[allow(clippy::too_many_arguments)]
    pub async fn issue_ai_token(
        &self,
        tenant_id: i64,
        label: Option<String>,
        created_by: &str,
        expires_at: Option<DateTime<Utc>>,
        max_uses: Option<i32>,
        scopes: Vec<String>,
    ) -> Result<(String, String, Option<DateTime<Utc>>)> {
        let mut token_bytes = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut token_bytes);
        let plaintext_token = format!(
            "abt_{}",
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(token_bytes)
        );
        let token_hash = sha256_hex(plaintext_token.as_bytes());
        let mut id_bytes = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut id_bytes);
        let token_uid: String = id_bytes.iter().map(|b| format!("{b:02x}")).collect();
        let user_id = format!("ai:{token_uid}");
        let expires_at_fixed =
            expires_at.map(|dt| dt.with_timezone(&FixedOffset::east_opt(0).unwrap()));
        user::ActiveModel {
            tenant_id: Set(tenant_id),
            user_id: Set(user_id.clone()),
            token_hash: Set(token_hash.clone()),
            token_id: Set(None),
            expires_at: Set(expires_at_fixed),
            revoked_at: Set(None),
            last_used_at: Set(None),
            purpose: Set("ai_ingest".to_string()),
            scopes: Set(serde_json::Value::Array(
                scopes.into_iter().map(serde_json::Value::String).collect(),
            )),
            max_uses: Set(max_uses),
            used_count: Set(0),
            label: Set(label),
            created_by: Set(Some(created_by.to_string())),
            ..Default::default()
        }
        .insert(&self.db)
        .await?;
        Ok((plaintext_token, user_id, expires_at))
    }

    pub async fn list_ai_tokens(&self, tenant_id: i64) -> Result<Vec<user::Model>> {
        Ok(user::Entity::find()
            .filter(UserColumn::TenantId.eq(tenant_id))
            .filter(UserColumn::Purpose.eq("ai_ingest"))
            .all(&self.db)
            .await?)
    }

    /// Resolve + consume one AI token use. Checks purpose, scope, expiry,
    /// revocation and max_uses atomically (no nginx cache: revoke is instant).
    pub async fn resolve_ai_token(
        &self,
        tenant_id: i64,
        presented_token: &str,
        required_scope: &str,
    ) -> Result<String> {
        let token_hash = sha256_hex(presented_token.as_bytes());
        let txn = self.db.begin().await?;
        let row: Option<user::Model> = user::Entity::find()
            .filter(UserColumn::TenantId.eq(tenant_id))
            .filter(UserColumn::TokenHash.eq(&token_hash))
            .one(&txn)
            .await?;
        let row = row.ok_or(TokenError::UserTokenNotFound)?;
        if row.purpose != "ai_ingest" || row.revoked_at.is_some() {
            return Err(TokenError::UserTokenNotFound);
        }
        if let Some(exp) = row.expires_at {
            let expires_utc: DateTime<Utc> = exp.into();
            if expires_utc < Utc::now() {
                return Err(TokenError::TokenExpired);
            }
        }
        let scopes: Vec<String> = row
            .scopes
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if !scopes.iter().any(|s| s == required_scope || s == "*") {
            return Err(TokenError::TokenScopeDenied);
        }
        if let Some(max) = row.max_uses
            && row.used_count >= max
        {
            return Err(TokenError::TokenScopeDenied);
        }
        let user_id = row.user_id.clone();
        let active_row = row.clone();
        let mut active = active_row.into_active_model();
        active.used_count = Set(row.used_count + 1);
        active.last_used_at = Set(Some(
            Utc::now().with_timezone(&FixedOffset::east_opt(0).unwrap()),
        ));
        active.update(&txn).await?;
        txn.commit().await?;
        Ok(user_id)
    }

    /// Revoke an AI token by its user_id (which is `ai:<uuid>`).
    pub async fn revoke_ai_token(&self, tenant_id: i64, user_id: &str) -> Result<bool> {
        let txn = self.db.begin().await?;
        let row: Option<user::Model> = user::Entity::find()
            .filter(UserColumn::TenantId.eq(tenant_id))
            .filter(UserColumn::UserId.eq(user_id))
            .filter(UserColumn::Purpose.eq("ai_ingest"))
            .one(&txn)
            .await?;
        let Some(row) = row else {
            return Ok(false);
        };
        if row.revoked_at.is_some() {
            return Ok(true);
        }
        let mut active = row.into_active_model();
        active.revoked_at = Set(Some(
            Utc::now().with_timezone(&FixedOffset::east_opt(0).unwrap()),
        ));
        active.update(&txn).await?;
        txn.commit().await?;
        Ok(true)
    }

    pub async fn get_user_token_metadata(
        &self,
        tenant_id: i64,
        user_id: &str,
    ) -> Result<Option<user::Model>> {
        Ok(user::Entity::find()
            .filter(UserColumn::TenantId.eq(tenant_id))
            .filter(UserColumn::UserId.eq(user_id))
            .one(&self.db)
            .await?)
    }
}

pub fn new_token_store(
    db: DatabaseConnection,
    master_key: MasterKey,
    cache_ttl_secs: u64,
) -> TokenStore {
    TokenStore::new(db, master_key, cache_ttl_secs)
}
