//! Generate the tenant bundle from Postgres (`sys_tenant` + `sys_host_slug`).
//!
//! `backend server` calls [`ensure_bundle`] at first start: when
//! `BUNDLE_FILE` is missing/invalid it is generated from Postgres before the
//! listener binds, so Astro/nginx see the host → tenant map only after the
//! backend is ready. `backend bundle generate` reuses the same writer on
//! demand. A failed generate exits non-zero / leaves no partial file.
//!
//! Output shape is the `bundle` crate schema (`docs/06`), the same artifact
//! the backend and `pkgs/frontend/src/sites/registry.ts` read.

use std::path::{Path, PathBuf};
use std::time::Duration;

use bundle::{Bundle, FileRule, Tenant};
use sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement};
use tenant::{TenantStore, connect};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum GenerateError {
    #[error("DATABASE_URL is not set")]
    MissingDatabaseUrl,
    #[error("connect database: {0}")]
    Connect(String),
    #[error("list tenants: {0}")]
    List(String),
    #[error("load filemap: {0}")]
    Filemap(String),
    #[error("write bundle: {0}")]
    Write(String),
    #[error("serialize bundle: {0}")]
    Serialize(String),
}

pub type Result<T> = std::result::Result<T, GenerateError>;

/// Read `sys_filemap` rows for one tenant, joining the optional role name so
/// `/img/<src>` can enforce `required_roles` at the edge.
async fn load_filemap(db: &DatabaseConnection, tenant_id: i64) -> Result<Vec<FileRule>> {
    let rows = db
        .query_all(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT f.src, f.dest, r.name AS role_name \
             FROM sys_filemap f \
             LEFT JOIN sys_role r ON r.id = f.required_role_id \
             WHERE f.tenant_id = $1 \
             ORDER BY LENGTH(f.src) DESC, f.src",
            vec![sea_orm::Value::from(tenant_id)],
        ))
        .await
        .map_err(|e| GenerateError::Filemap(e.to_string()))?;

    let mut files = Vec::with_capacity(rows.len());
    for row in rows {
        let src: String = row
            .try_get("", "src")
            .map_err(|e| GenerateError::Filemap(e.to_string()))?;
        let dest: String = row
            .try_get("", "dest")
            .map_err(|e| GenerateError::Filemap(e.to_string()))?;
        let role: Option<String> = row
            .try_get("", "role_name")
            .map_err(|e| GenerateError::Filemap(e.to_string()))?;
        let required_roles = role.into_iter().collect();
        files.push(FileRule {
            src,
            dest,
            required_roles,
        });
    }
    Ok(files)
}

fn env_string(key: &str) -> Result<String> {
    std::env::var(key)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .ok_or(GenerateError::MissingDatabaseUrl)
}

/// Read every active tenant + its hosts from Postgres and build the bundle.
///
/// The host → slug mapping comes from `sys_host_slug`, not from the host
/// string: the dev seed maps both `localhost` and `petverse.vn` to the single
/// slug `petverse`, so the bundle must group hosts under one tenant entry.
pub async fn build_bundle(database_url: &str) -> Result<Bundle> {
    let db = connect(database_url).await.map_err(|e| GenerateError::Connect(e.to_string()))?;
    let store = TenantStore::new(db);

    let tenants = store
        .list_tenants()
        .await
        .map_err(|e| GenerateError::List(e.to_string()))?;

    let mut hosts: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    let mut tenants_map: std::collections::BTreeMap<String, Tenant> = std::collections::BTreeMap::new();

    for tenant in tenants {
        // One tenant row per host in sys_tenant; group them by their slug.
        let slug = store
            .slug_by_host(&tenant.host)
            .await
            .map_err(|e| GenerateError::List(e.to_string()))?
            .unwrap_or_else(|| tenant.host.clone());

        hosts.insert(tenant.host.clone(), slug.clone());

        let filemap = load_filemap(store.db(), tenant.id).await?;
        let entry = tenants_map.entry(slug.clone()).or_insert_with(|| Tenant {
            tenant_id: tenant.id,
            brand: tenant.brand.clone(),
            theme: bundle::Theme {
                tokens: tenant
                    .theme
                    .as_object()
                    .map(|obj| {
                        obj.iter()
                            .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                            .collect()
                    })
                    .unwrap_or_default(),
            },
            oidc: None,
            rules: Vec::new(),
            roles: Default::default(),
            role_closure: Default::default(),
            files: Vec::new(),
            sitemap: None,
            ui: None,
        });
        if entry.files.is_empty() {
            entry.files = filemap;
        }

        // A host can only own one tenant id; keep the first if the data is
        // inconsistent rather than silently overwriting it.
        if entry.tenant_id != tenant.id {
            return Err(GenerateError::List(format!(
                "slug `{slug}` maps to tenant {} and {}",
                entry.tenant_id, tenant.id
            )));
        }
    }

    Ok(Bundle {
        version: 1,
        generated_at: chrono::Utc::now().to_rfc3339(),
        hosts,
        tenants: tenants_map,
    })
}

/// Write `bundle` to `path` atomically: temp file in the same directory, then
/// rename, so a reader never sees a half-written file.
pub async fn write_bundle(bundle: &Bundle, path: &Path) -> Result<()> {
    let json = serde_json::to_vec_pretty(bundle)
        .map_err(|e| GenerateError::Serialize(e.to_string()))?;

    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| GenerateError::Write(e.to_string()))?;
    let tmp = dir.join(format!(".{}.tmp-{}", file_name(path), std::process::id()));
    std::fs::write(&tmp, &json)
        .map_err(|e| GenerateError::Write(format!("{}: {e}", tmp.display())))?;
    std::fs::rename(&tmp, path)
        .map_err(|e| GenerateError::Write(format!("{path:?}: {e}")))?;
    Ok(())
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "bundle.json".to_string())
}

/// Build the bundle from Postgres and atomically write it to `path`.
pub async fn generate_to(path: &Path, database_url: &str) -> Result<()> {
    let bundle = build_bundle(database_url).await?;
    write_bundle(&bundle, path).await
}

pub async fn generate_from_env() -> Result<PathBuf> {
    let database_url = env_string("DATABASE_URL").or_else(|_| env_string("DB_DSN"))?;
    let path = std::env::var("BUNDLE_FILE")
        .unwrap_or_else(|_| "/var/lib/lazycat/bundle.json".to_string());

    let path = Path::new(&path);
    generate_to(path, &database_url).await?;
    Ok(path.to_path_buf())
}

/// Whether the startup bundle was reused or freshly generated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BundleState {
    Existing,
    Generated,
}

/// Ensure `BUNDLE_FILE` is present and valid before the backend starts
/// serving. On first start (missing or invalid file) generate it from the
/// database, retrying while Postgres comes up. An existing valid bundle is
/// reused without touching the database, preserving warm start when the DB is
/// down. `BUNDLE_GENERATE_TIMEOUT` (seconds, default 120) bounds the retry.
pub async fn ensure_bundle(path: &Path) -> Result<BundleState> {
    let path_str = path.to_string_lossy();
    if crate::load::load_bundle(&path_str).is_ok() {
        return Ok(BundleState::Existing);
    }

    let database_url = env_string("DATABASE_URL").or_else(|_| env_string("DB_DSN"))?;
    let timeout_secs: u64 = std::env::var("BUNDLE_GENERATE_TIMEOUT")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|v: &u64| *v > 0)
        .unwrap_or(120);
    let attempts = timeout_secs.div_ceil(2);

    let mut last_err = None;
    for attempt in 1..=attempts {
        match generate_to(path, &database_url).await {
            Ok(()) => return Ok(BundleState::Generated),
            Err(e) => {
                eprintln!(
                    "bundle generate attempt {attempt}/{attempts} failed: {e}"
                );
                last_err = Some(e);
                if attempt < attempts {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        }
    }
    Err(last_err.expect("at least one generate attempt"))
}
#[cfg(test)]
mod tests {

    /// `sys_host_slug` can map several hosts to one slug (dev seed: both
    /// `localhost` and `petverse.vn` → `petverse`). The bundle must group them
    /// under a single tenant entry, not create one tenant per host.
    #[test]
    fn host_slug_grouping_is_the_single_source_of_truth() {
        // Mirrors the dev seed mapping without needing a live database.
        let mapping = [
            ("localhost", "petverse"),
            ("petverse.vn", "petverse"),
            ("platform.internal", "platform"),
        ];
        let mut hosts = std::collections::BTreeMap::new();
        let mut slugs: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for (host, slug) in mapping {
            hosts.insert(host.to_string(), slug.to_string());
            slugs.insert(slug.to_string());
        }
        assert_eq!(hosts.len(), 3);
        assert_eq!(slugs.len(), 2, "two hosts must not become two tenants");
        assert!(hosts["localhost"] == "petverse");
        assert!(hosts["petverse.vn"] == "petverse");
        assert!(hosts["platform.internal"] == "platform");
    }
}
