//! Per-tenant runtime state shared by the public routes.
//!
//! Đợt 2 only carries metadata + readiness; the catalog `Snapshot` lives here
//! from Đợt 3 on. Public routes read [`TenantStatus`] to answer `/health`.

use std::sync::RwLock;

/// Readiness of one tenant's catalog snapshot.
#[derive(Debug, Clone, PartialEq)]
pub enum TenantStatus {
    /// No snapshot in RAM yet (boot, or snapshot load failed).
    NotReady,
    /// Snapshot loaded; `data_version` mirrors `X-Data-Version`.
    Ready {
        data_version: String,
        last_refresh: String,
    },
}

/// Runtime handle for one tenant slug, captured by its route handlers.
pub struct TenantRuntime {
    pub slug: String,
    pub tenant_id: i64,
    pub brand: String,
    pub status: RwLock<TenantStatus>,
}

impl TenantRuntime {
    pub fn new(slug: String, tenant_id: i64, brand: String) -> Self {
        Self {
            slug,
            tenant_id,
            brand,
            status: RwLock::new(TenantStatus::NotReady),
        }
    }

    /// Mark the snapshot ready (Đợt 3 calls this after a successful load).
    pub fn mark_ready(&self, data_version: String, last_refresh: String) {
        let mut status = self
            .status
            .write()
            .expect("TenantRuntime status lock poisoned");
        *status = TenantStatus::Ready {
            data_version,
            last_refresh,
        };
    }

    /// Snapshot of the current readiness (cloned; cheap enough per request).
    pub fn status(&self) -> TenantStatus {
        self.status
            .read()
            .expect("TenantRuntime status lock poisoned")
            .clone()
    }
}

impl std::fmt::Debug for TenantRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TenantRuntime")
            .field("slug", &self.slug)
            .field("tenant_id", &self.tenant_id)
            .field("brand", &self.brand)
            .field("status", &self.status())
            .finish()
    }
}
