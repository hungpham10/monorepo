//! Snapshot persist, warm start, and the refresh loop (`docs/08 §4.3–§4.5`).
//!
//! Warm start order: persisted `snapshot.json` → refreshed in the background
//! (the Postgres search store lands with M1.5b and stays ahead of the file
//! when present). A corrupt file falls through to `NotReady` — never a panic.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use sha2::{Digest, Sha256};

use crate::normalize::{Normalized, normalize};
use crate::report::{RefreshReport, SheetReport, write_report};
use crate::snapshot::{PersistedSnapshot, Snapshot};
use crate::source::Source;
use crate::tenant::TenantRuntime;

/// `"<unix_ms>-<sha8>"` over the canonical catalog JSON (§4.3).
pub fn make_data_version(
    products: &[catalog::Product],
    filters: &[catalog::FilterCategory],
    navigation: &[catalog::NavigationItem],
    site_info: &catalog::SiteInfo,
) -> String {
    let canonical = serde_json::json!({
        "products": products,
        "filters": filters,
        "navigation": navigation,
        "site_info": site_info,
    });
    let text = serde_json::to_string(&canonical).unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    let digest = hasher.finalize();
    let sha8: String = digest[..4].iter().map(|b| format!("{b:02x}")).collect();
    format!("{}-{sha8}", Utc::now().timestamp_millis())
}

/// Persist `snapshot.json` (tmp → fsync → prev → rename), keeping one `.prev`.
pub fn save_snapshot(data_dir: &Path, snapshot: &Snapshot) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let persisted = PersistedSnapshot::from(snapshot);
    let text = serde_json::to_string_pretty(&persisted)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let cur = data_dir.join("snapshot.json");
    let prev = data_dir.join("snapshot.prev.json");
    let tmp = data_dir.join("snapshot.json.tmp");
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
    }
    if cur.exists() {
        let _ = std::fs::rename(&cur, &prev);
    }
    std::fs::rename(&tmp, &cur)?;
    Ok(())
}

/// Load a persisted snapshot; corrupt/missing → `None` (caller stays NotReady).
pub fn load_snapshot(data_dir: &Path) -> Option<Snapshot> {
    let text = std::fs::read_to_string(data_dir.join("snapshot.json")).ok()?;
    let persisted: PersistedSnapshot = serde_json::from_str(&text).ok()?;
    if persisted.format != 1 {
        return None;
    }
    Some(persisted.into_snapshot())
}

/// Boot warm start: publish the persisted snapshot when valid.
/// Returns `true` when the tenant is Ready.
pub fn warm_start(runtime: &TenantRuntime) -> bool {
    match load_snapshot(&runtime.cfg().data_dir) {
        Some(snap) => {
            let version = snap.data_version.clone();
            let n = snap.products.len();
            runtime.publish(Arc::new(snap));
            eprintln!(
                "warm start slug={} source=file version={version} docs={n}",
                runtime.slug
            );
            true
        }
        None => {
            eprintln!(
                "warm start slug={} source=none (NotReady, refresh in background)",
                runtime.slug
            );
            false
        }
    }
}

fn report_sheets(
    normalized: &Normalized,
    failed: bool,
) -> std::collections::BTreeMap<String, SheetReport> {
    let mut sheets = normalized.counts.clone();
    for name in &normalized.stale {
        if let Some(s) = sheets.get_mut(*name) {
            s.stale = true;
        }
    }
    let _ = failed;
    sheets
}

/// Refresh assuming the caller holds the runtime refresh lock.
/// All-or-nothing for critical sheets (`products`/`nutrition`); optional
/// sheets keep previous values and mark `stale` on error (§3.7).
pub async fn refresh_with_guard(
    runtime: &TenantRuntime,
    source: &dyn Source,
) -> Result<Arc<Snapshot>, String> {
    let data_dir = runtime.cfg().data_dir.clone();
    let raw = source
        .fetch()
        .await
        .map_err(|e| format!("fetch failed: {e}"))?;
    let normalized = normalize(&raw);

    let critical_rejected = normalized
        .counts
        .get("products")
        .map(|s| s.rejected)
        .unwrap_or(0)
        + normalized
            .counts
            .get("nutrition")
            .map(|s| s.rejected)
            .unwrap_or(0);
    if critical_rejected > 0 {
        let report = RefreshReport::new(
            false,
            false,
            runtime.snapshot().map(|s| s.data_version.clone()),
            report_sheets(&normalized, true),
            normalized.errors.clone(),
        );
        write_report(&data_dir, &report);
        runtime.record_error(format!(
            "refresh rejected: {critical_rejected} critical row(s)"
        ));
        return Err(format!(
            "refresh rejected: {critical_rejected} critical row(s)"
        ));
    }

    let previous = runtime.snapshot();
    let filters = if normalized.stale.contains(&"filters") {
        previous
            .as_ref()
            .map(|p| p.filters.clone())
            .unwrap_or_default()
    } else {
        normalized.filters.clone()
    };
    let navigation = if normalized.stale.contains(&"navigation") {
        previous
            .as_ref()
            .map(|p| p.navigation.clone())
            .unwrap_or_default()
    } else {
        normalized.navigation.clone()
    };
    let site_info = if normalized.stale.contains(&"site") {
        previous
            .as_ref()
            .map(|p| p.site_info.clone())
            .unwrap_or_else(|| catalog::SiteInfo {
                copyright: String::new(),
                announcement: String::new(),
            })
    } else {
        normalized.site_info.clone()
    };

    // Write-through skip: unchanged content keeps the version (§4.4) — the
    // `sha8` half of the version is content-derived, so compare it.
    let version = make_data_version(&normalized.products, &filters, &navigation, &site_info);
    let version = match &previous {
        Some(prev) if prev.data_version.rsplit('-').next() == version.rsplit('-').next() => {
            prev.data_version.clone()
        }
        _ => version,
    };

    let snapshot = Arc::new(Snapshot::new(
        version.clone(),
        Utc::now(),
        normalized.products.clone(),
        filters,
        navigation,
        site_info,
    ));

    if let Err(e) = save_snapshot(&data_dir, &snapshot) {
        runtime.record_error(format!("persist failed: {e}"));
        return Err(format!("persist failed: {e}"));
    }
    runtime.publish(snapshot.clone());

    let report = RefreshReport::new(
        true,
        true,
        Some(version),
        report_sheets(&normalized, false),
        normalized.errors.clone(),
    );
    write_report(&data_dir, &report);
    Ok(snapshot)
}

/// Refresh acquiring the runtime lock itself (webhook path, M1.7).
pub async fn run_refresh(
    runtime: &TenantRuntime,
    source: &dyn Source,
) -> Result<Arc<Snapshot>, String> {
    let _guard = runtime.refresh_lock().lock().await;
    refresh_with_guard(runtime, source).await
}

/// Background loop: one tick per `interval`, skipping ticks while a refresh
/// is already running (shared mutex with the webhook, §4.5).
pub fn spawn_refresh_loop(
    runtime: Arc<TenantRuntime>,
    source: Arc<dyn Source>,
    interval: Duration,
) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(interval).await;
            let Some(_guard) = runtime.try_lock_refresh() else {
                eprintln!("refresh slug={} skipped (already running)", runtime.slug);
                continue;
            };
            match refresh_with_guard(&runtime, source.as_ref()).await {
                Ok(snap) => {
                    eprintln!(
                        "refresh slug={} version={}",
                        runtime.slug, snap.data_version
                    );
                }
                Err(e) => {
                    eprintln!("refresh slug={} failed: {e}", runtime.slug);
                }
            }
            drop(_guard);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::RawSheets;
    use std::collections::HashMap;

    struct StaticSource(RawSheets);
    #[async_trait::async_trait]
    impl Source for StaticSource {
        async fn fetch(&self) -> crate::source::Result<RawSheets> {
            Ok(self.0.clone())
        }
    }

    fn row(pairs: &[(&str, &str)]) -> crate::source::Row {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn good_raw() -> RawSheets {
        RawSheets {
            products: vec![row(&[
                ("id", "p1"),
                ("name", "Cat Food"),
                ("product_type", "dry"),
                ("life_stage", "adult"),
                ("price", "~ 100.000đ"),
                ("protein", "30"),
                ("moisture", "10"),
                ("carb", "20"),
            ])],
            nutrition: vec![],
            filters: vec![row(&[
                ("category", "product_type"),
                ("label", "Hạt khô"),
                ("value", "dry"),
            ])],
            navigation: vec![row(&[("label", "Trang chủ"), ("url", "/")])],
            site: vec![row(&[("key", "copyright"), ("value", "© test")])],
        }
    }

    fn runtime_in(dir: &std::path::Path) -> TenantRuntime {
        TenantRuntime::new(
            crate::config::TenantDataConfig::new("petverse", 2, "Lazy Cat", dir.to_path_buf()),
            None,
            Default::default(),
            vec![],
        )
    }

    #[tokio::test]
    async fn good_refresh_publishes_and_persists() {
        let dir = std::env::temp_dir().join(format!("lc-refresh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rt = runtime_in(&dir);
        let snap = refresh_with_guard(&rt, &StaticSource(good_raw()))
            .await
            .expect("refresh");
        assert_eq!(snap.products.len(), 1);
        assert!(rt.snapshot().is_some());
        // Persisted file round-trips.
        let loaded = load_snapshot(&dir).expect("loaded");
        assert_eq!(loaded.data_version, snap.data_version);
        assert_eq!(loaded.products.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn bad_products_keep_previous_snapshot() {
        let dir = std::env::temp_dir().join(format!("lc-refresh-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rt = runtime_in(&dir);
        refresh_with_guard(&rt, &StaticSource(good_raw()))
            .await
            .expect("first");
        let before = rt.snapshot().unwrap().data_version.clone();

        let mut bad = good_raw();
        bad.products.push(row(&[
            ("id", "p1"), // duplicate
            ("name", "Dup"),
            ("product_type", "dry"),
            ("life_stage", "adult"),
        ]));
        assert!(refresh_with_guard(&rt, &StaticSource(bad)).await.is_err());
        assert_eq!(rt.snapshot().unwrap().data_version, before);
        let _: HashMap<String, String> = HashMap::new();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
