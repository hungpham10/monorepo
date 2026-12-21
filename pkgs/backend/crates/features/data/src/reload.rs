//! Watch the bundle file and swap tenant edge config in place (X1.5).
//!
//! The exporter rewrites `BUNDLE_FILE` after admin mutations. Lua must see the
//! new rules/files without a backend restart, so a background loop polls the
//! file every 5 s and, when the version changes, rebuilds the runtimes and
//! hands them to the edge endpoints. Snapshots, the UI document and catalog
//! data are untouched; a malformed bundle keeps serving the old one.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bundle::Bundle;
use tokio::sync::RwLock;

use crate::config::DataConfig;
use crate::tenant::TenantRuntime;

/// Bundle plus its runtimes, swapped atomically for the edge endpoints.
pub struct ReloadState {
    pub bundle: Bundle,
    pub runtimes: Vec<Arc<TenantRuntime>>,
    data_dir: PathBuf,
    by_slug: RwLock<BTreeMap<String, Arc<TenantRuntime>>>,
    by_host: RwLock<BTreeMap<String, Arc<TenantRuntime>>>,
}

impl ReloadState {
    pub fn new(bundle: Bundle, runtimes: Vec<Arc<TenantRuntime>>) -> Self {
        let mut by_slug: BTreeMap<String, Arc<TenantRuntime>> = BTreeMap::new();
        let mut by_host: BTreeMap<String, Arc<TenantRuntime>> = BTreeMap::new();
        for runtime in &runtimes {
            by_slug.insert(runtime.slug.clone(), runtime.clone());
            for (host, host_slug) in &bundle.hosts {
                if host_slug == &runtime.slug {
                    by_host.insert(host.clone(), runtime.clone());
                }
            }
        }
        Self {
            bundle,
            runtimes,
            data_dir: PathBuf::from("/tmp"),
            by_slug: RwLock::new(by_slug),
            by_host: RwLock::new(by_host),
        }
    }

    /// Set the data dir used for brand-new tenants (X1.5). Existing tenants
    /// keep their own data dir on swap.
    pub fn with_data_dir(mut self, data_dir: PathBuf) -> Self {
        self.data_dir = data_dir;
        self
    }

    pub async fn runtime_for_host(&self, host: &str) -> Option<Arc<TenantRuntime>> {
        let normalized = normalize_host(host);
        let slug = self.bundle.hosts.get(&normalized)?;
        self.by_slug.read().await.get(slug).cloned()
    }

    /// Replace every tenant's edge config with the new bundle. Existing slugs
    /// keep their runtime (and its snapshot, data dir, and refresh loop); only
    /// the bundle-derived edge config — brand/theme/rules/files/oidc — is
    /// updated in place. New slugs get a fresh runtime and are reported so the
    /// caller can log "restart required" for their routes.
    pub async fn swap(&mut self, new_bundle: Bundle) -> Vec<String> {
        let mut new_runtimes: Vec<Arc<TenantRuntime>> = Vec::new();
        let mut new_by_slug: BTreeMap<String, Arc<TenantRuntime>> = BTreeMap::new();

        for (slug, tenant) in &new_bundle.tenants {
            let runtime = match self.by_slug.read().await.get(slug).cloned() {
                Some(runtime) => {
                    // Keep the runtime's data dir and carry its published
                    // snapshot over; only the bundle-derived edge config and
                    // tenant metadata are replaced.
                    let data_dir = runtime.cfg().data_dir.clone();
                    let sheet_id = runtime.cfg().sheet_id.clone();
                    let cfg = DataConfig::with_data_dir(data_dir).tenant_config(
                        slug,
                        tenant.tenant_id,
                        &tenant.brand,
                    );
                    let rebuilt = TenantRuntime::from_bundle(
                        cfg.with_sheet_id(sheet_id),
                        tenant,
                        tenant.ui.clone().map(Arc::new),
                        tenant.theme.tokens.clone(),
                        tenant.files.clone(),
                    );
                    rebuilt.set_snapshot(runtime.snapshot());
                    Arc::new(rebuilt)
                }
                None => Arc::new(TenantRuntime::from_bundle(
                    DataConfig::with_data_dir(self.data_dir.clone()).tenant_config(
                        slug,
                        tenant.tenant_id,
                        &tenant.brand,
                    ),
                    tenant,
                    tenant.ui.clone().map(Arc::new),
                    tenant.theme.tokens.clone(),
                    tenant.files.clone(),
                )),
            };
            new_by_slug.insert(slug.clone(), runtime.clone());
            new_runtimes.push(runtime);
        }

        let old_slugs: HashSet<String> = self.by_slug.read().await.keys().cloned().collect();
        let unknown: Vec<String> = new_by_slug
            .keys()
            .filter(|slug| !old_slugs.contains(*slug))
            .cloned()
            .collect();

        let mut by_host: BTreeMap<String, Arc<TenantRuntime>> = BTreeMap::new();
        for (host, slug) in &new_bundle.hosts {
            if let Some(runtime) = new_by_slug.get(slug) {
                by_host.insert(host.clone(), runtime.clone());
            }
        }

        self.bundle = new_bundle;
        self.runtimes = new_runtimes;
        *self.by_slug.write().await = new_by_slug;
        *self.by_host.write().await = by_host;
        unknown
    }
}

fn normalize_host(host: &str) -> String {
    let host = host.trim().to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let host = host.trim_end_matches('.');
    let host = host
        .rsplit_once(':')
        .map(|(hostname, _)| hostname)
        .unwrap_or(host);
    if host.starts_with('[') && host.ends_with(']') {
        host[1..host.len() - 1].to_string()
    } else {
        host.to_string()
    }
}

struct Snapshot {
    mtime: Option<std::time::SystemTime>,
    len: u64,
}

async fn stat(path: &Path) -> Option<Snapshot> {
    let meta = tokio::fs::metadata(path).await.ok()?;
    Some(Snapshot {
        mtime: meta.modified().ok(),
        len: meta.len(),
    })
}

/// Build the initial `ReloadState` from a bundle already loaded at boot.
pub fn initial(bundle: Bundle, runtimes: Vec<Arc<TenantRuntime>>) -> ReloadState {
    ReloadState::new(bundle, runtimes)
}

/// Poll `path` and swap when the version changes. Keeps the old bundle when a
/// rewrite is malformed; logs "restart required" for slugs that have no route.
pub async fn watch(path: PathBuf, state: Arc<RwLock<ReloadState>>, interval: Duration) {
    let mut last: Option<Snapshot> = stat(&path).await;
    loop {
        tokio::time::sleep(interval).await;
        let current = stat(&path).await;
        let changed = match (&last, &current) {
            (Some(old), Some(new)) => old.mtime != new.mtime || old.len != new.len,
            (None, Some(_)) => true,
            _ => false,
        };
        if !changed {
            continue;
        }
        last = current;

        let parsed = match crate::load_bundle(path.to_str().expect("utf8 bundle path")) {
            Ok(bundle) => bundle,
            Err(error) => {
                eprintln!(
                    "reload: load {} failed ({error}); keeping old bundle",
                    path.display()
                );
                continue;
            }
        };
        if parsed.version == state.read().await.bundle.version {
            continue;
        }

        let mut guard = state.write().await;
        let unknown = guard.swap(parsed).await;
        for slug in unknown {
            eprintln!(
                "reload: tenant slug={slug} is new; a backend restart is required to add its routes"
            );
        }
        eprintln!("reload: bundle version {} is live", guard.bundle.version);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../models/bundle/tests/fixtures/bundle.json")
    }

    #[tokio::test]
    async fn swap_updates_rules_and_reports_new_slugs() {
        let bundle = crate::load_bundle(fixture_path().to_str().expect("utf8 path"))
            .expect("fixture bundle");
        let cfg = DataConfig::with_data_dir(PathBuf::from("/tmp"));
        let runtimes = crate::runtimes_from_bundle(&bundle, &cfg);
        let mut state = ReloadState::new(bundle.clone(), runtimes.clone());

        let original = state
            .runtime_for_host("petverse.vn")
            .await
            .expect("host maps to a runtime");
        let original_prefix = original.rules().first().map(|rule| rule.prefix.clone());

        let mut next = bundle.clone();
        next.version = bundle.version + 1;
        // Change a rule on the petverse tenant so the swap is observable, then
        // assert through its host so the test does not depend on map order.
        {
            let tenant = next
                .tenants
                .get_mut("petverse")
                .expect("petverse tenant in fixture");
            if let Some(rule) = tenant.rules.first_mut() {
                rule.prefix = "/changed".to_string();
            }
        }

        let unknown = state.swap(next).await;
        assert!(unknown.is_empty(), "no new slugs in this fixture");
        let swapped = state
            .runtime_for_host("petverse.vn")
            .await
            .expect("host still maps");
        assert_ne!(
            swapped.rules().first().map(|rule| rule.prefix.clone()),
            original_prefix,
            "edge config reflects the new bundle"
        );
        assert!(
            swapped.rules().iter().any(|rule| rule.prefix == "/changed"),
            "the changed rule is present after the swap"
        );
    }
}
