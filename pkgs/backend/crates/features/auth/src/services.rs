use crate::error::Result;
use crate::store::AuthStore;
use std::collections::BTreeMap;
use std::sync::Arc;

/// AuthServices wraps AuthStore and provides higher-level authentication operations
/// including JWT verification, RBAC permission mapping, and admin token management.
pub struct AuthServices {
    store: Arc<AuthStore>,
}

impl AuthServices {
    pub fn new(store: Arc<AuthStore>) -> Self {
        Self { store }
    }

    /// Create AuthServices from TenantStore
    pub fn from_tenant_store(tenant_store: Arc<crate::store::AuthStore>) -> Self {
        Self {
            store: tenant_store,
        }
    }

    /// Load OIDC configuration for a tenant by name
    pub async fn oidc_config(
        &self,
        tenant_id: i64,
        name: &str,
    ) -> Result<Option<crate::entity::OidcModel>> {
        self.store.oidc_config(tenant_id, name).await
    }

    /// List roles for a tenant
    pub async fn list_roles(&self, tenant_id: i64) -> Result<Vec<crate::entity::RoleModel>> {
        self.store.list_roles(tenant_id).await
    }

    /// Get role closure (effective permissions) for a tenant
    pub async fn role_closure(&self, tenant_id: i64) -> Result<BTreeMap<String, Vec<String>>> {
        self.store.role_closure(tenant_id).await
    }

    /// List role mappings for a tenant
    pub async fn list_role_maps(&self, tenant_id: i64) -> Result<Vec<crate::entity::RoleMapModel>> {
        self.store.list_role_maps(tenant_id).await
    }
}
