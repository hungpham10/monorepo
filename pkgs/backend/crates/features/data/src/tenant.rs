//! Per-tenant runtime state shared by the public routes (`docs/08 §4.2`).
//!
//! One `RwLock<RuntimeState>` guards the current snapshot, the last
//! successful refresh time, and the last refresh error. Readers take a read
//! lock, clone the `Arc<Snapshot>`, and work on RAM only — never on IO.

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

use tokio::sync::Mutex;

use crate::config::TenantDataConfig;
use crate::snapshot::Snapshot;

/// Readiness of one tenant's catalog snapshot.
#[derive(Debug, Clone, PartialEq)]
pub enum TenantStatus {
    /// No snapshot published yet (boot, or every load attempt failed).
    NotReady,
    /// A snapshot is published; `data_version` mirrors `X-Data-Version`
    /// and `last_refresh` is RFC 3339. `last_ingest_at` is RFC 3339 of
    /// the last DB-truth ingest publish (`docs/08 §3.8`), `None` until
    /// the first ingest.
    Ready {
        data_version: String,
        last_refresh: String,
        last_ingest_at: Option<String>,
    },
}

#[derive(Debug, Default)]
struct RuntimeState {
    snapshot: Option<Arc<Snapshot>>,
    last_refresh: Option<chrono::DateTime<chrono::Utc>>,
    last_ingest_at: Option<chrono::DateTime<chrono::Utc>>,
    last_error: Option<String>,
}

/// Runtime handle for one tenant slug, captured by its route handlers.
///
/// The slug never comes from the request: each tenant module closes over
/// its own `TenantRuntime`, so a crafted request cannot cross tenants.
pub struct TenantRuntime {
    pub slug: String,
    pub tenant_id: i64,
    pub brand: String,
    cfg: TenantDataConfig,
    /// UI render document from the bundle (`docs/10 §9`): immutable between
    /// bundle reloads, deliberately outside the snapshot `RwLock`.
    ui: Option<Arc<bundle::UiDoc>>,
    /// Tenant theme tokens (token merge base for render resolution, §5).
    theme_tokens: BTreeMap<String, String>,
    /// Filemap rules for absolute image URLs at resolve time (§5 step 4).
    files: Vec<bundle::FileRule>,
    inner: RwLock<RuntimeState>,
    /// Serializes refreshes (loop + webhook share it); at most one runs.
    refresh: Mutex<()>,
}

impl TenantRuntime {
    pub fn new(
        cfg: TenantDataConfig,
        ui: Option<Arc<bundle::UiDoc>>,
        theme_tokens: BTreeMap<String, String>,
        files: Vec<bundle::FileRule>,
    ) -> Self {
        Self {
            slug: cfg.slug.clone(),
            tenant_id: cfg.tenant_id,
            brand: cfg.brand.clone(),
            cfg,
            ui,
            theme_tokens,
            files,
            inner: RwLock::new(RuntimeState::default()),
            refresh: Mutex::new(()),
        }
    }

    /// UI document for this tenant (render GraphQL context). `None` → screens
    /// resolve to `null` and the frontend falls back to static pages.
    pub fn ui(&self) -> Option<&Arc<bundle::UiDoc>> {
        self.ui.as_ref()
    }

    pub fn theme_tokens(&self) -> &BTreeMap<String, String> {
        &self.theme_tokens
    }

    pub fn files(&self) -> &[bundle::FileRule] {
        &self.files
    }

    pub fn cfg(&self) -> &TenantDataConfig {
        &self.cfg
    }

    /// Refresh serialization guard. `try_lock_refresh` lets the loop skip a
    /// tick instead of queueing (`docs/08 §4.5`).
    pub fn refresh_lock(&self) -> &Mutex<()> {
        &self.refresh
    }

    pub fn try_lock_refresh(&self) -> Option<tokio::sync::MutexGuard<'_, ()>> {
        self.refresh.try_lock().ok()
    }

    /// Current snapshot, if one has been published. Cheap `Arc` clone.
    pub fn snapshot(&self) -> Option<Arc<Snapshot>> {
        self.inner
            .read()
            .expect("TenantRuntime state lock poisoned")
            .snapshot
            .clone()
    }

    /// Readiness for `/v1/health` (`docs/08 §4.6`).
    pub fn status(&self) -> TenantStatus {
        let state = self
            .inner
            .read()
            .expect("TenantRuntime state lock poisoned");
        match (&state.snapshot, &state.last_refresh) {
            (Some(snap), Some(when)) => TenantStatus::Ready {
                data_version: snap.data_version.clone(),
                last_refresh: when.to_rfc3339(),
                last_ingest_at: state.last_ingest_at.map(|t| t.to_rfc3339()),
            },
            _ => TenantStatus::NotReady,
        }
    }

    /// Publish a new snapshot atomically: snapshot + `last_refresh` swap
    /// under one write lock; clears the previous error.
    pub fn publish(&self, snapshot: Arc<Snapshot>) {
        let mut state = self
            .inner
            .write()
            .expect("TenantRuntime state lock poisoned");
        state.snapshot = Some(snapshot);
        state.last_refresh = Some(chrono::Utc::now());
        state.last_error = None;
    }

    /// Publish with explicit timestamps (DB warm start + ingest publish):
    /// `refreshed_at` becomes `last_refresh`; `ingested_at` (when given)
    /// becomes `last_ingest_at`. Clears the previous error.
    pub fn publish_at(
        &self,
        snapshot: Arc<Snapshot>,
        refreshed_at: chrono::DateTime<chrono::Utc>,
        ingested_at: Option<chrono::DateTime<chrono::Utc>>,
    ) {
        let mut state = self
            .inner
            .write()
            .expect("TenantRuntime state lock poisoned");
        state.snapshot = Some(snapshot);
        state.last_refresh = Some(refreshed_at);
        if let Some(at) = ingested_at {
            state.last_ingest_at = Some(at);
        }
        state.last_error = None;
    }

    /// Record a refresh failure. Never drops the current snapshot.
    pub fn record_error(&self, message: impl Into<String>) {
        let mut state = self
            .inner
            .write()
            .expect("TenantRuntime state lock poisoned");
        state.last_error = Some(message.into());
    }

    pub fn last_error(&self) -> Option<String> {
        self.inner
            .read()
            .expect("TenantRuntime state lock poisoned")
            .last_error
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

#[cfg(test)]
mod tests {
    use super::*;
    use catalog::{LifeStage, Product, ProductType, SiteInfo};

    fn empty_snapshot(version: &str) -> Arc<Snapshot> {
        Arc::new(Snapshot::new(
            version.to_string(),
            chrono::Utc::now(),
            vec![Product {
                id: "p1".to_string(),
                name: "P".to_string(),
                image_url: String::new(),
                price: String::new(),
                brand: String::new(),
                product_type: ProductType::Dry,
                life_stage: LifeStage::Adult,
                species: catalog::Species::All,
                health_needs: vec![],
                protein_pct: None,
                carb_pct: None,
                nutrition: None,
                description: String::new(),
                ingredients: String::new(),
                highlights: Vec::new(),
                warnings: Vec::new(),
            }],
            vec![],
            vec![],
            SiteInfo {
                copyright: String::new(),
                announcement: String::new(),
            },
        ))
    }

    fn runtime() -> TenantRuntime {
        TenantRuntime::new(
            TenantDataConfig::new(
                "petverse",
                2,
                "Lazy Cat Petverse",
                std::path::PathBuf::from("/tmp/lazycat-test"),
            ),
            None,
            BTreeMap::new(),
            vec![],
        )
    }

    #[test]
    fn starts_not_ready_then_publish_flips_ready() {
        let rt = runtime();
        assert_eq!(rt.status(), TenantStatus::NotReady);
        assert!(rt.snapshot().is_none());

        rt.publish(empty_snapshot("2026-12-10-v3"));
        let status = rt.status();
        assert!(
            matches!(status, TenantStatus::Ready { .. }),
            "expected Ready after publish: {status:?}"
        );
        if let TenantStatus::Ready { data_version, .. } = status {
            assert_eq!(data_version, "2026-12-10-v3");
        }
        assert_eq!(rt.snapshot().expect("snapshot").products.len(), 1);
    }

    #[test]
    fn record_error_keeps_snapshot() {
        let rt = runtime();
        rt.publish(empty_snapshot("v1"));
        rt.record_error("sheet timeout");
        assert!(rt.snapshot().is_some());
        assert_eq!(rt.last_error().as_deref(), Some("sheet timeout"));
        // A later successful publish clears the error.
        rt.publish(empty_snapshot("v2"));
        assert!(rt.last_error().is_none());
    }
}
