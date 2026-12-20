use crate::entity::{
    KeyVersionModel, OidcModel, RoleMapModel, RoleModel, key_version, oidc, role, role_map,
};
use crate::error::Result;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, IntoActiveModel,
    PaginatorTrait, QueryFilter, Set, TransactionTrait,
};
use std::collections::BTreeMap;

pub struct AuthStore {
    db: DatabaseConnection,
}

impl AuthStore {
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }

    pub fn db(&self) -> &DatabaseConnection {
        &self.db
    }

    // ============================================================
    // OIDC
    // ============================================================

    pub async fn oidc_config(&self, tenant_id: i64, name: &str) -> Result<Option<OidcModel>> {
        Ok(oidc::Entity::find()
            .filter(oidc::Column::TenantId.eq(tenant_id))
            .filter(oidc::Column::Name.eq(name))
            .one(&self.db)
            .await?)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn upsert_oidc(
        &self,
        tenant_id: i64,
        name: String,
        jwt_mode: Option<String>,
        jwt_secret: Option<i64>,
        oidc_jwks_url: Option<String>,
        oidc_issuer: Option<String>,
        oidc_client_id: Option<String>,
        oidc_client_secret: Option<i64>,
        oidc_expected_alg: Option<String>,
        session_secret: Option<i64>,
    ) -> Result<OidcModel> {
        let txn = self.db.begin().await?;

        let existing = oidc::Entity::find()
            .filter(oidc::Column::TenantId.eq(tenant_id))
            .filter(oidc::Column::Name.eq(&name))
            .one(&txn)
            .await?;

        let model = if let Some(existing) = existing {
            let mut active_model = existing.into_active_model();
            active_model.jwt_mode = Set(jwt_mode);
            active_model.jwt_secret = Set(jwt_secret);
            active_model.oidc_jwks_url = Set(oidc_jwks_url);
            active_model.oidc_issuer = Set(oidc_issuer);
            active_model.oidc_client_id = Set(oidc_client_id);
            active_model.oidc_client_secret = Set(oidc_client_secret);
            active_model.oidc_expected_alg = Set(oidc_expected_alg);
            active_model.session_secret = Set(session_secret);
            active_model.update(&txn).await?
        } else {
            oidc::ActiveModel {
                tenant_id: Set(tenant_id),
                name: Set(name),
                jwt_mode: Set(jwt_mode),
                jwt_secret: Set(jwt_secret),
                oidc_jwks_url: Set(oidc_jwks_url),
                oidc_issuer: Set(oidc_issuer),
                oidc_client_id: Set(oidc_client_id),
                oidc_client_secret: Set(oidc_client_secret),
                oidc_expected_alg: Set(oidc_expected_alg),
                session_secret: Set(session_secret),
                ..Default::default()
            }
            .insert(&txn)
            .await?
        };

        txn.commit().await?;
        Ok(model)
    }

    // ============================================================
    // Roles / Role Map
    // ============================================================

    pub async fn list_roles(&self, tenant_id: i64) -> Result<Vec<RoleModel>> {
        Ok(role::Entity::find()
            .filter(role::Column::TenantId.eq(tenant_id))
            .all(&self.db)
            .await?)
    }

    pub async fn upsert_role(
        &self,
        tenant_id: i64,
        name: String,
        parent_id: Option<i64>,
        permissions: serde_json::Value,
    ) -> Result<RoleModel> {
        let txn = self.db.begin().await?;

        // Check if role exists first
        let existing = role::Entity::find()
            .filter(role::Column::TenantId.eq(tenant_id))
            .filter(role::Column::Name.eq(&name))
            .one(&txn)
            .await?;

        // Validate RBAC whenever a parent is set. New roles have no id yet,
        // so only the existing role can create a cycle.
        if let Some(parent_id) = parent_id {
            Self::validate_rbac_parent(
                &txn,
                tenant_id,
                existing.as_ref().map(|role| role.id),
                parent_id,
            )
            .await?;
        }

        let model = if let Some(existing) = existing {
            let mut active_model = existing.into_active_model();
            active_model.parent_id = Set(parent_id);
            active_model.permissions = Set(permissions);
            active_model.update(&txn).await?
        } else {
            role::ActiveModel {
                tenant_id: Set(tenant_id),
                name: Set(name),
                parent_id: Set(parent_id),
                permissions: Set(permissions),
                ..Default::default()
            }
            .insert(&txn)
            .await?
        };

        txn.commit().await?;
        Ok(model)
    }

    pub async fn delete_role(&self, tenant_id: i64, name: &str) -> Result<()> {
        let txn = self.db.begin().await?;

        let role_model = role::Entity::find()
            .filter(role::Column::TenantId.eq(tenant_id))
            .filter(role::Column::Name.eq(name))
            .one(&txn)
            .await?
            .ok_or_else(|| crate::error::AuthError::RoleNotFound(name.to_string()))?;

        // Check if any other role has this as parent
        let children = role::Entity::find()
            .filter(role::Column::ParentId.eq(role_model.id))
            .count(&txn)
            .await?;
        if children > 0u64 {
            return Err(crate::error::AuthError::InvalidArgument(
                "cannot delete role with children; reassign or delete children first".into(),
            ));
        }

        // Check if any role_map references this role
        let role_maps = role_map::Entity::find()
            .filter(role_map::Column::TenantId.eq(tenant_id))
            .filter(role_map::Column::RoleId.eq(role_model.id))
            .count(&txn)
            .await?;
        if role_maps > 0u64 {
            return Err(crate::error::AuthError::InvalidArgument(
                "cannot delete role referenced by role_map; delete role_maps first".into(),
            ));
        }

        role::Entity::delete_by_id(role_model.id).exec(&txn).await?;
        txn.commit().await?;
        Ok(())
    }

    pub async fn list_role_maps(&self, tenant_id: i64) -> Result<Vec<RoleMapModel>> {
        Ok(role_map::Entity::find()
            .filter(role_map::Column::TenantId.eq(tenant_id))
            .all(&self.db)
            .await?)
    }

    pub async fn upsert_role_map(
        &self,
        tenant_id: i64,
        oidc_claim: String,
        claim_value: String,
        role_id: i64,
    ) -> Result<RoleMapModel> {
        let txn = self.db.begin().await?;

        // Verify role exists and belongs to tenant
        let _role = role::Entity::find()
            .filter(role::Column::Id.eq(role_id))
            .filter(role::Column::TenantId.eq(tenant_id))
            .one(&txn)
            .await?
            .ok_or_else(|| crate::error::AuthError::RoleNotFound(role_id.to_string()))?;

        let existing = role_map::Entity::find()
            .filter(role_map::Column::TenantId.eq(tenant_id))
            .filter(role_map::Column::OidcClaim.eq(&oidc_claim))
            .filter(role_map::Column::ClaimValue.eq(&claim_value))
            .one(&txn)
            .await?;

        let model = if let Some(existing) = existing {
            let mut active_model = existing.into_active_model();
            active_model.role_id = Set(role_id);
            active_model.update(&txn).await?
        } else {
            role_map::ActiveModel {
                tenant_id: Set(tenant_id),
                oidc_claim: Set(oidc_claim),
                claim_value: Set(claim_value),
                role_id: Set(role_id),
                ..Default::default()
            }
            .insert(&txn)
            .await?
        };

        txn.commit().await?;
        Ok(model)
    }

    pub async fn role_closure(&self, tenant_id: i64) -> Result<BTreeMap<String, Vec<String>>> {
        Self::compute_role_closure(&self.db, tenant_id).await
    }

    // ============================================================
    // Key Version
    // ============================================================

    pub async fn list_key_versions(&self) -> Result<Vec<KeyVersionModel>> {
        Ok(key_version::Entity::find().all(&self.db).await?)
    }

    pub async fn upsert_key_version(
        &self,
        key_hash: String,
        state: String,
    ) -> Result<KeyVersionModel> {
        let txn = self.db.begin().await?;

        let existing = key_version::Entity::find()
            .filter(key_version::Column::KeyHash.eq(&key_hash))
            .one(&txn)
            .await?;

        let model = if let Some(existing) = existing {
            let mut active_model = existing.into_active_model();
            active_model.state = Set(state);
            active_model.update(&txn).await?
        } else {
            key_version::ActiveModel {
                key_hash: Set(key_hash),
                state: Set(state),
                ..Default::default()
            }
            .insert(&txn)
            .await?
        };

        txn.commit().await?;
        Ok(model)
    }

    // ============================================================
    // RBAC Validation
    // ============================================================

    async fn validate_rbac_parent<C>(
        db: &C,
        tenant_id: i64,
        role_id: Option<i64>,
        new_parent_id: i64,
    ) -> Result<()>
    where
        C: sea_orm::ConnectionTrait,
    {
        use crate::entity::{role, role::Column};
        use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};

        if role_id == Some(new_parent_id) {
            return Err(crate::error::AuthError::SelfParent);
        }

        // Check parent exists and belongs to same tenant
        let parent = role::Entity::find()
            .filter(Column::Id.eq(new_parent_id))
            .filter(Column::TenantId.eq(tenant_id))
            .one(db)
            .await?;

        if parent.is_none() {
            return Err(crate::error::AuthError::RoleNotFound(format!(
                "parent role {}",
                new_parent_id
            )));
        }

        // Check for cycle: walk up from new_parent_id to see if we hit role_id
        let mut current_id = new_parent_id;
        let mut depth = 0;
        const MAX_DEPTH: u32 = 8;

        while let Some(parent_role) = role::Entity::find()
            .filter(Column::Id.eq(current_id))
            .filter(Column::TenantId.eq(tenant_id))
            .one(db)
            .await?
        {
            if role_id == Some(parent_role.id) {
                return Err(crate::error::AuthError::RoleCycle(
                    role_id.unwrap_or_default().to_string(),
                ));
            }

            if let Some(parent_id) = parent_role.parent_id {
                current_id = parent_id;
                depth += 1;
                if depth > MAX_DEPTH {
                    return Err(crate::error::AuthError::RoleDepthExceeded);
                }
            } else {
                break;
            }
        }

        Ok(())
    }

    // ============================================================
    // Role Closure
    // ============================================================

    async fn compute_role_closure(
        db: &sea_orm::DatabaseConnection,
        tenant_id: i64,
    ) -> Result<BTreeMap<String, Vec<String>>> {
        use crate::entity::{role, role::Column};
        use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
        use std::collections::{BTreeMap, BTreeSet};

        let roles = role::Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .all(db)
            .await?;

        // Build parent map
        let mut parent_map: BTreeMap<i64, Option<i64>> = BTreeMap::new();
        let mut permissions_map: BTreeMap<i64, Vec<String>> = BTreeMap::new();
        let mut name_map: BTreeMap<i64, String> = BTreeMap::new();

        for role in &roles {
            parent_map.insert(role.id, role.parent_id);
            let perms: Vec<String> = role
                .permissions
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            permissions_map.insert(role.id, perms);
            name_map.insert(role.id, role.name.clone());
        }

        // Compute closure for each role
        let mut closure: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

        for role in &roles {
            let mut perms = BTreeSet::new();
            let mut current_id = role.id;
            let mut visited = BTreeSet::new();
            let mut depth = 0u32;

            loop {
                if !visited.insert(current_id) {
                    return Err(crate::error::AuthError::RoleCycle(role.name.clone()));
                }
                if let Some(role_perms) = permissions_map.get(&current_id) {
                    perms.extend(role_perms.iter().cloned());
                }
                if let Some(Some(parent_id)) = parent_map.get(&current_id) {
                    current_id = *parent_id;
                    depth += 1;
                    if depth > 8 {
                        return Err(crate::error::AuthError::RoleDepthExceeded);
                    }
                } else {
                    break;
                }
            }

            closure.insert(role.name.clone(), perms);
        }

        // Convert to Vec
        let result: BTreeMap<String, Vec<String>> = closure
            .into_iter()
            .map(|(k, v)| (k, v.into_iter().collect()))
            .collect();

        Ok(result)
    }
}
