use crate::error::{AuthError, Result};
use crate::store::AuthStore;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Role → effective permission mapping for the platform tenant.
///
/// The closure is produced by `AuthStore::role_closure`; this type only
/// holds it and answers permission questions, so it needs no database to
/// exercise in tests.
pub struct AdminRbac {
    closure: BTreeMap<String, BTreeSet<String>>,
}

impl AdminRbac {
    pub fn new(closure: BTreeMap<String, BTreeSet<String>>) -> Self {
        Self { closure }
    }

    /// Load the closure for `tenant_id` and build the mapper.
    pub async fn load(store: &Arc<AuthStore>, tenant_id: i64) -> Result<Self> {
        let closure = store.role_closure(tenant_id).await?;
        Ok(Self::new(
            closure
                .into_iter()
                .map(|(role, perms)| (role, perms.into_iter().collect()))
                .collect(),
        ))
    }

    /// Effective permissions for a set of JWT roles.
    pub fn map_roles_to_permissions(&self, roles: &[String]) -> Result<BTreeSet<String>> {
        let mut effective = BTreeSet::new();
        let mut matched = false;

        for role in roles {
            if let Some(perms) = self.closure.get(role) {
                matched = true;
                effective.extend(perms.iter().cloned());
            }
        }

        if !matched
            && let Some(perms) = self.closure.get("*")
        {
            matched = true;
            effective.extend(perms.iter().cloned());
        }

        if !matched {
            return Err(AuthError::NoMatchingRole);
        }

        Ok(effective)
    }

    pub fn known_roles(&self) -> Vec<&str> {
        self.closure.keys().map(String::as_str).collect()
    }
}