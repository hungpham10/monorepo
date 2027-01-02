//! DB-backed inbound route aliases for legacy external paths.
//!
//! `sys_api_route_alias` maps a `(tenant_id, method, source_path)` to a
//! canonical tenant API path (`/api/<tenant-slug>/vN/...`). Active aliases are
//! loaded into an in-memory map and refreshed periodically; the public
//! listener rewrites the request URI before Actix matches routes, so no
//! dynamic/legacy route is registered in the compiled route table.
//!
//! Validation is deliberately strict: aliases only point inside the same
//! tenant's versioned API namespace, never to an absolute URL, admin scope,
//! or another alias. Invalid rows are skipped fail-closed.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use actix_web::dev::ServiceRequest;
use library_restapi::RouteRewrite;
use sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, QueryResult, Statement};

const MAX_PATH_LEN: usize = 512;
const MAX_METHOD_LEN: usize = 16;

type AliasKey = (i64, String, String);

/// Snapshot of active, validated aliases keyed by `(tenant_id, METHOD, path)`.
#[derive(Default)]
pub struct RouteAliasCache {
    entries: RwLock<HashMap<AliasKey, String>>,
}

impl RouteAliasCache {
    /// Empty cache used until the first successful DB load.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Load active aliases from Postgres and validate them against each
    /// tenant's configured slugs. DB/query errors return `Err` so callers can
    /// keep serving the previous snapshot.
    pub async fn load(db: &DatabaseConnection) -> Result<Self, String> {
        let rows = db
            .query_all(Statement::from_string(
                DatabaseBackend::Postgres,
                "SELECT tenant_id, method, source_path, target_path, active \
                 FROM sys_api_route_alias ORDER BY id"
                    .to_string(),
            ))
            .await
            .map_err(|e| format!("query sys_api_route_alias: {e}"))?;

        let slug_rows = db
            .query_all(Statement::from_string(
                DatabaseBackend::Postgres,
                "SELECT t.id AS tenant_id, hs.slug AS slug \
                 FROM sys_tenant t \
                 JOIN sys_host_slug hs ON hs.host = t.host \
                 WHERE t.active = true"
                    .to_string(),
            ))
            .await
            .map_err(|e| format!("query tenant slugs: {e}"))?;

        let mut slugs: HashMap<i64, HashSet<String>> = HashMap::new();
        for row in slug_rows {
            let tenant_id: i64 = row
                .try_get("", "tenant_id")
                .map_err(|e| format!("tenant slug row: {e}"))?;
            let slug: String = row
                .try_get("", "slug")
                .map_err(|e| format!("tenant slug row: {e}"))?;
            slugs.entry(tenant_id).or_default().insert(slug);
        }

        let mut parsed = Vec::with_capacity(rows.len());
        for row in rows {
            parsed.push(AliasRow::try_from_query(&row)?);
        }
        Ok(Self::from_rows(parsed, &slugs))
    }

    /// Build a snapshot from raw rows. Invalid rows and conflicting aliases
    /// are skipped fail-closed and logged.
    fn from_rows(
        rows: Vec<AliasRow>,
        slugs_by_tenant: &HashMap<i64, HashSet<String>>,
    ) -> Self {
        let (entries, warnings) = build_cache(rows, slugs_by_tenant);
        for warning in warnings {
            eprintln!("route-alias: {warning}");
        }
        Self {
            entries: RwLock::new(entries),
        }
    }

    fn replace(&self, next: HashMap<AliasKey, String>) {
        let mut guard = self.entries.write().unwrap_or_else(|e| e.into_inner());
        *guard = next;
    }

    /// Resolve `path` for a tenant/method. Trailing slashes are normalized.
    pub fn resolve(&self, tenant_id: i64, method: &str, path: &str) -> Option<String> {
        let method = normalize_method(method)?;
        let path = normalize_path(path)?;
        let guard = self.entries.read().unwrap_or_else(|e| e.into_inner());
        guard.get(&(tenant_id, method, path)).cloned()
    }
}

#[derive(Debug)]
struct AliasRow {
    tenant_id: i64,
    method: String,
    source_path: String,
    target_path: String,
    active: bool,
}

impl AliasRow {
    fn try_from_query(row: &QueryResult) -> Result<Self, String> {
        Ok(Self {
            tenant_id: row
                .try_get("", "tenant_id")
                .map_err(|e| format!("alias row tenant_id: {e}"))?,
            method: row
                .try_get("", "method")
                .map_err(|e| format!("alias row method: {e}"))?,
            source_path: row
                .try_get("", "source_path")
                .map_err(|e| format!("alias row source_path: {e}"))?,
            target_path: row
                .try_get("", "target_path")
                .map_err(|e| format!("alias row target_path: {e}"))?,
            active: row
                .try_get("", "active")
                .map_err(|e| format!("alias row active: {e}"))?,
        })
    }
}

fn build_cache(
    rows: Vec<AliasRow>,
    slugs_by_tenant: &HashMap<i64, HashSet<String>>,
) -> (HashMap<AliasKey, String>, Vec<String>) {
    let mut warnings = Vec::new();
    let mut source_keys: HashSet<(i64, String, String)> = HashSet::new();
    let mut candidates = Vec::new();
    // Every declared source/target path (normalized) regardless of whether the
    // row passes target validation. Used to keep aliases single-hop: a source
    // that another alias points at, or a target that is another alias's
    // source, is ambiguous because the middleware rewrites only once.
    let mut declared_sources: HashSet<(i64, String)> = HashSet::new();
    let mut declared_targets: HashSet<(i64, String)> = HashSet::new();

    for row in rows {
        if !row.active {
            continue;
        }
        let Some(method) = normalize_method(&row.method) else {
            warnings.push(format!(
                "skip alias id? tenant={} invalid method {:?}",
                row.tenant_id, row.method
            ));
            continue;
        };
        let Some(source) = normalize_source_path(&row.source_path) else {
            warnings.push(format!(
                "skip alias tenant={} invalid source {:?}",
                row.tenant_id, row.source_path
            ));
            continue;
        };
        declared_sources.insert((row.tenant_id, source.clone()));
        if let Some(target_path) = normalize_path(row.target_path.trim()) {
            declared_targets.insert((row.tenant_id, target_path));
        }
        let Some(slug) = tenant_slug_for_target(&row.target_path) else {
            warnings.push(format!(
                "skip alias tenant={} invalid target {:?}",
                row.tenant_id, row.target_path
            ));
            continue;
        };
        let Some(tenant_slugs) = slugs_by_tenant.get(&row.tenant_id) else {
            warnings.push(format!(
                "skip alias tenant={} has no active host slug",
                row.tenant_id
            ));
            continue;
        };
        if !tenant_slugs.contains(slug) {
            warnings.push(format!(
                "skip alias tenant={} target {} belongs to another tenant",
                row.tenant_id, row.target_path
            ));
            continue;
        }
        let Some(target) = normalize_target_path(&row.target_path) else {
            warnings.push(format!(
                "skip alias tenant={} invalid target {:?}",
                row.tenant_id, row.target_path
            ));
            continue;
        };
        if source == target {
            warnings.push(format!(
                "skip alias tenant={} {} points to itself",
                row.tenant_id, source
            ));
            continue;
        }

        let key = (row.tenant_id, method, source);
        if !source_keys.insert(key.clone()) {
            warnings.push(format!(
                "skip duplicate alias tenant={} {} {}",
                key.0, key.1, key.2
            ));
            continue;
        }
        candidates.push((key, target));
    }

    // Single-hop only: a target that is itself a source (or a source that
    // another alias points at) would be ambiguous because the middleware
    // rewrites once before route matching.
    let mut entries = HashMap::new();
    for (key, target) in candidates {
        let target_is_source = declared_sources.contains(&(key.0, target.clone()));
        let source_is_target = declared_targets.contains(&(key.0, key.2.clone()));
        if target_is_source || source_is_target {
            warnings.push(format!(
                "skip alias tenant={} {} {} target {} chains through another alias",
                key.0, key.1, key.2, target
            ));
            continue;
        }
        entries.insert(key, target);
    }

    (entries, warnings)
}

fn normalize_method(raw: &str) -> Option<String> {
    let method = raw.trim().to_ascii_uppercase();
    if method.is_empty()
        || method.len() > MAX_METHOD_LEN
        || !method.bytes().all(|b| b.is_ascii_uppercase())
    {
        return None;
    }
    Some(method)
}

/// Normalize a request path for lookup: collapse a trailing slash (except
/// root). Returns `None` for non-normalized input; the middleware only calls
/// this with the parsed URI path.
fn normalize_path(path: &str) -> Option<String> {
    if !path.starts_with('/') || has_unsafe_path_chars(path) {
        return None;
    }
    let mut out = path.to_string();
    while out.len() > 1 && out.ends_with('/') {
        out.pop();
    }
    Some(out)
}

fn normalize_source_path(raw: &str) -> Option<String> {
    let path = normalize_path(raw.trim())?;
    if !path.starts_with("/api/") || path.len() > MAX_PATH_LEN {
        return None;
    }
    let lower = path.to_ascii_lowercase();
    if lower.starts_with("/api/admin/")
        || lower.starts_with("/api/oauth/")
        || lower.starts_with("/api/webhook/")
        || path.contains("/admin/")
    {
        return None;
    }
    Some(path)
}

fn normalize_target_path(raw: &str) -> Option<String> {
    let path = normalize_path(raw.trim())?;
    if path.len() > MAX_PATH_LEN {
        return None;
    }
    let lower = path.to_ascii_lowercase();
    if lower.contains("/admin/") || lower.contains("/ai/") || lower.contains("/oauth/") {
        return None;
    }
    let _ = tenant_slug_for_target(&path)?;
    Some(path)
}

/// Extract and validate the `<slug>` in `/api/<slug>/v<digits>/...`.
fn tenant_slug_for_target(raw: &str) -> Option<&str> {
    let path = raw.trim();
    if !path.starts_with("/api/") || has_unsafe_path_chars(path) {
        return None;
    }
    let rest = &path["/api/".len()..];
    let mut parts = rest.split('/');
    let slug = parts.next()?;
    let version = parts.next()?;
    let feature = parts.next()?;
    if slug.is_empty() || feature.is_empty() {
        return None;
    }
    if slug == "admin" || slug == "oauth" || slug == "webhook" {
        return None;
    }
    if !slug
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return None;
    }
    let digits = version.strip_prefix('v')?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(slug)
}

fn has_unsafe_path_chars(path: &str) -> bool {
    if path.is_empty()
        || path.len() > MAX_PATH_LEN
        || path.contains('?')
        || path.contains('#')
        || path.contains('%')
        || path.contains('\\')
        || path.contains("//")
        || path.bytes().any(|b| b.is_ascii_control() || b == b' ')
    {
        return true;
    }
    path.split('/').any(|seg| seg == "." || seg == "..")
}

/// Build the pre-routing hook consumed by `library_restapi::Listener`.
pub fn route_rewrite_hook(cache: Arc<RouteAliasCache>) -> RouteRewrite {
    Arc::new(move |req: &ServiceRequest| {
        let tenant_id = req
            .headers()
            .get("x-tenant-id")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<i64>().ok())?;
        cache.resolve(tenant_id, req.method().as_str(), req.path())
    })
}

/// Refresh aliases on a background loop. Query failures keep the previous
/// snapshot; invalid rows are skipped fail-closed and logged once per refresh.
pub fn spawn_refresh(
    db: DatabaseConnection,
    cache: Arc<RouteAliasCache>,
    interval: Duration,
) {
    actix_web::rt::spawn(async move {
        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        ticker.tick().await; // initial load already happened at boot
        loop {
            ticker.tick().await;
            match RouteAliasCache::load(&db).await {
                Ok(next) => {
                    let guard = next.entries.read().unwrap_or_else(|e| e.into_inner());
                    cache.replace(guard.clone());
                }
                Err(e) => eprintln!("route-alias: refresh failed ({e}); keeping previous snapshot"),
            }
        }
    });
}

/// Load the initial cache, logging validation warnings. Returns an empty cache
/// on failure so the server still boots; the refresh loop retries.
pub async fn load_or_empty(db: &DatabaseConnection) -> Arc<RouteAliasCache> {
    match RouteAliasCache::load(db).await {
        Ok(cache) => Arc::new(cache),
        Err(e) => {
            eprintln!("route-alias: initial load failed ({e}); aliases disabled until refresh");
            Arc::new(RouteAliasCache::empty())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slugs() -> HashMap<i64, HashSet<String>> {
        let mut map = HashMap::new();
        map.insert(1, HashSet::from(["findaily".to_string()]));
        map.insert(
            2,
            HashSet::from(["lazycatpetverse".to_string()]),
        );
        map
    }

    fn row(tenant_id: i64, method: &str, source: &str, target: &str) -> AliasRow {
        AliasRow {
            tenant_id,
            method: method.to_string(),
            source_path: source.to_string(),
            target_path: target.to_string(),
            active: true,
        }
    }

    fn cache(rows: Vec<AliasRow>) -> RouteAliasCache {
        RouteAliasCache::from_rows(rows, &slugs())
    }

    #[test]
    fn resolves_seeded_legacy_paths_and_trailing_slash() {
        let cache = cache(vec![
            row(
                1,
                "post",
                "/api/investing/v2/astra-render",
                "/api/findaily/v1/graphql",
            ),
            row(
                1,
                "POST",
                "/api/findaily/v2/investing/astra-render",
                "/api/findaily/v1/graphql",
            ),
        ]);

        for path in [
            "/api/investing/v2/astra-render",
            "/api/investing/v2/astra-render/",
        ] {
            assert_eq!(
                cache.resolve(1, "POST", path).as_deref(),
                Some("/api/findaily/v1/graphql")
            );
            assert_eq!(cache.resolve(1, "GET", path), None);
            assert_eq!(cache.resolve(2, "POST", path), None);
        }
        assert_eq!(
            cache
                .resolve(1, "POST", "/api/findaily/v2/investing/astra-render")
                .as_deref(),
            Some("/api/findaily/v1/graphql")
        );
    }

    #[test]
    fn rejects_cross_tenant_and_unsafe_targets() {
        let cache = cache(vec![
            row(
                1,
                "POST",
                "/api/old",
                "/api/lazycatpetverse/v1/graphql",
            ),
            row(1, "POST", "/api/old2", "https://evil.example/x"),
            row(1, "POST", "/api/old3", "/api/findaily/v1/admin/users"),
            row(1, "POST", "/api/admin/v1/tenants", "/api/findaily/v1/graphql"),
            row(1, "POST", "/api/old4", "/api/findaily/v1/graphql?x=1"),
        ]);

        for path in ["/api/old", "/api/old2", "/api/old3", "/api/old4"] {
            assert_eq!(cache.resolve(1, "POST", path), None, "{path}");
        }
        assert_eq!(cache.resolve(1, "POST", "/api/admin/v1/tenants"), None);
    }

    #[test]
    fn rejects_alias_chains_and_duplicates() {
        let cache = cache(vec![
            row(1, "POST", "/api/a", "/api/b"),
            row(1, "POST", "/api/b", "/api/findaily/v1/graphql"),
            row(1, "POST", "/api/dup", "/api/findaily/v1/graphql"),
            row(1, "POST", "/api/dup/", "/api/findaily/v1/graphql"),
        ]);

        assert_eq!(cache.resolve(1, "POST", "/api/a"), None);
        assert_eq!(cache.resolve(1, "POST", "/api/b"), None);
        assert_eq!(
            cache.resolve(1, "POST", "/api/dup").as_deref(),
            Some("/api/findaily/v1/graphql")
        );
    }

    #[test]
    fn normalizes_only_safe_paths() {
        assert_eq!(
            normalize_path("/api/foo/").as_deref(),
            Some("/api/foo")
        );
        assert_eq!(normalize_path("/api/../admin"), None);
        assert_eq!(normalize_path("/api//admin"), None);
        assert_eq!(normalize_path("/api/%2e%2e/admin"), None);
    }
}
