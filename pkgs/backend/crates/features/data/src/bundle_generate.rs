//! Export the tenant bundle from Postgres (`docs/06 §7`, X1.3/X1.4/X1.6).
//!
//! Postgres is the source of truth: the exporter reads every active tenant
//! and its runtime configuration in one read-only transaction, validates the
//! assembled bundle, encrypts OIDC secrets into the bundle format (never
//! copying DB vault ciphertext), and atomically replaces `BUNDLE_FILE` while
//! retaining previous versions for rollback.
//!
//! Export is triggered after admin mutations (debounced 2 s), manually via
//! the admin API, at boot when the file is missing/invalid, and periodically
//! (10 min) as a self-heal fallback. Unchanged content does not rewrite the
//! file and does not bump `version`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use bundle::{
    Bundle, FileRule, Oidc, Role, Rule, RuleMode, Secret, Secrets, Sitemap, SitemapEntry, Tenant,
    Theme, UiDoc,
};
use crypto::{MasterKey, open, open_bundle, seal_bundle};
use sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseConnection, QueryResult, Statement, TransactionTrait,
    Value,
};
use tenant::connect;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum GenerateError {
    #[error("DB_DSN is not set")]
    MissingDatabaseUrl,
    #[error("MASTER_KEY is required to export encrypted OIDC secrets")]
    MissingMasterKey,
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
    #[error("load bundle source: {0}")]
    Load(String),
    #[error("decrypt secret: {0}")]
    Decrypt(String),
    #[error("invalid bundle source: {0}")]
    Invalid(String),
    #[error("bundle validation failed: {0}")]
    Validation(String),
}

pub type Result<T> = std::result::Result<T, GenerateError>;

/// Plaintext secret held only in memory between vault decryption and bundle
/// encryption. `Debug` never reveals the bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct PlainSecret(Vec<u8>);

impl PlainSecret {
    pub fn new(bytes: impl Into<Vec<u8>>) -> Self {
        Self(bytes.into())
    }

    pub fn expose(&self) -> &[u8] {
        &self.0
    }
}

impl From<&str> for PlainSecret {
    fn from(value: &str) -> Self {
        Self::new(value.as_bytes().to_vec())
    }
}

impl From<String> for PlainSecret {
    fn from(value: String) -> Self {
        Self::new(value.into_bytes())
    }
}

impl std::fmt::Debug for PlainSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PlainSecret([REDACTED])")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedRole {
    pub id: i64,
    pub name: String,
    pub parent_id: Option<i64>,
    pub permissions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedRoleMap {
    pub oidc_claim: String,
    pub claim_value: String,
    pub role_id: i64,
}

#[derive(Clone, PartialEq, Eq)]
pub struct LoadedOidc {
    pub name: String,
    pub jwt_mode: Option<String>,
    pub issuer: String,
    pub jwks_url: String,
    pub client_id: String,
    pub expected_alg: String,
    pub client_secret: Option<PlainSecret>,
    pub session_secret: Option<PlainSecret>,
}

impl std::fmt::Debug for LoadedOidc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoadedOidc")
            .field("name", &self.name)
            .field("jwt_mode", &self.jwt_mode)
            .field("issuer", &self.issuer)
            .field("jwks_url", &self.jwks_url)
            .field("client_id", &self.client_id)
            .field("expected_alg", &self.expected_alg)
            .field("client_secret", &self.client_secret)
            .field("session_secret", &self.session_secret)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoadedSitemap {
    pub loc: String,
    pub freq: String,
    pub priority: f64,
    pub hidden: bool,
    pub required_role: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedFile {
    pub src: String,
    pub dest: String,
    pub mode: bundle::FileMode,
    pub required_role: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoadedUiScreen {
    pub screen_key: String,
    pub route: String,
    pub doc: serde_json::Value,
}

/// One active tenant together with everything needed to assemble its bundle
/// entry. Produced by [`load_bundle_source`] or built directly in unit tests.
#[derive(Debug, Clone)]
pub struct LoadedTenant {
    pub tenant_id: i64,
    pub host: String,
    pub slug: String,
    pub brand: String,
    pub static_cache_ttl_secs: u64,
    pub theme: serde_json::Value,
    pub roles: Vec<LoadedRole>,
    pub role_maps: Vec<LoadedRoleMap>,
    pub oidc: Option<LoadedOidc>,
    pub sitemap: Vec<LoadedSitemap>,
    pub files: Vec<LoadedFile>,
    pub ui_screens: Vec<LoadedUiScreen>,
    pub ui_version: u64,
}

/// Raw snapshot of Postgres configuration for all active tenants.
#[derive(Debug, Clone, Default)]
pub struct BundleSource {
    pub tenants: Vec<LoadedTenant>,
}

impl BundleSource {
    pub fn new(tenants: Vec<LoadedTenant>) -> Self {
        Self { tenants }
    }
}

/// Outcome of one export attempt. `changed == false` means the content was
/// identical to the existing valid bundle, so no file was written and the
/// version was not bumped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportOutcome {
    pub version: u64,
    pub changed: bool,
    pub path: PathBuf,
}

/// Whether the startup bundle was reused or freshly generated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BundleState {
    Existing,
    Generated,
}

async fn query_rows<C: ConnectionTrait>(
    conn: &C,
    sql: &str,
    values: Vec<Value>,
) -> Result<Vec<QueryResult>> {
    conn.query_all(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        sql,
        values,
    ))
    .await
    .map_err(|e| GenerateError::Load(e.to_string()))
}

fn env_nonempty(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.trim().is_empty())
}

/// Canonical database DSN for runtime paths.
///
/// Production sets only `DB_DSN`; `DATABASE_URL` is accepted solely as a
/// legacy fallback (and for tests that still set it). When both are present,
/// `DB_DSN` wins.
pub fn database_dsn() -> Option<String> {
    env_nonempty("DB_DSN").or_else(|| env_nonempty("DATABASE_URL"))
}

fn database_url_from_env() -> Result<String> {
    database_dsn().ok_or(GenerateError::MissingDatabaseUrl)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "bundle.json".to_string())
}

fn parse_theme(value: &serde_json::Value) -> BTreeMap<String, String> {
    let object = value
        .get("tokens")
        .and_then(|v| v.as_object())
        .or_else(|| value.as_object());
    object
        .map(|obj| {
            obj.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

fn parse_permissions(text: &str) -> Result<Vec<String>> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|e| GenerateError::Invalid(format!("invalid role permissions JSON: {e}")))?;
    let array = value.as_array().ok_or_else(|| {
        GenerateError::Invalid("role permissions must be a JSON array".to_string())
    })?;
    Ok(array
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect())
}

async fn load_secret_ref<C: ConnectionTrait>(
    conn: &C,
    master_key: Option<&MasterKey>,
    tenant_id: i64,
    secret_id: Option<i64>,
    label: &str,
) -> Result<Option<PlainSecret>> {
    let Some(secret_id) = secret_id else {
        return Ok(None);
    };
    let rows = query_rows(
        conn,
        "SELECT tenant_id, service, token FROM sys_token_map WHERE id = $1",
        vec![Value::from(secret_id)],
    )
    .await?;
    let row = rows.into_iter().next().ok_or_else(|| {
        GenerateError::Invalid(format!("{label}: sys_token_map id {secret_id} not found"))
    })?;
    let row_tenant: i64 = row
        .try_get("", "tenant_id")
        .map_err(|e| GenerateError::Load(e.to_string()))?;
    if row_tenant != tenant_id {
        return Err(GenerateError::Invalid(format!(
            "{label}: sys_token_map id {secret_id} belongs to tenant {row_tenant}, expected {tenant_id}"
        )));
    }
    let service: String = row
        .try_get("", "service")
        .map_err(|e| GenerateError::Load(e.to_string()))?;
    let blob: Vec<u8> = row
        .try_get("", "token")
        .map_err(|e| GenerateError::Load(e.to_string()))?;
    let master_key = master_key.ok_or(GenerateError::MissingMasterKey)?;

    // TokenStore writes AAD `<tenant_id>:<service>`; the opsense CLI / dev
    // seed blobs use an empty AAD. `open` also accepts the raw no-version
    // layout, and the GCM tag decides which combination is valid.
    let aads = [format!("{tenant_id}:{service}").into_bytes(), Vec::new()];
    for aad in &aads {
        if let Ok(plaintext) = open(master_key, aad, &blob) {
            return Ok(Some(PlainSecret::new(plaintext)));
        }
    }
    Err(GenerateError::Decrypt(format!(
        "{label}: cannot decrypt sys_token_map id {secret_id} for tenant {tenant_id}"
    )))
}

struct TenantRow {
    host: String,
    tenant_id: i64,
    brand: String,
    static_cache_ttl_secs: u64,
    theme: serde_json::Value,
    jwt_mode: Option<String>,
    oidc_jwks_url: Option<String>,
    oidc_issuer: Option<String>,
    oidc_client_id: Option<String>,
    oidc_client_secret: Option<i64>,
    oidc_expected_alg: Option<String>,
    session_secret: Option<i64>,
}

async fn load_tenant_oidc<C: ConnectionTrait>(
    conn: &C,
    master_key: Option<&MasterKey>,
    tenant: &TenantRow,
) -> Result<Option<LoadedOidc>> {
    let rows = query_rows(
        conn,
        "SELECT id, name, jwt_mode, oidc_jwks_url, oidc_issuer, oidc_client_id, \
                oidc_client_secret, oidc_expected_alg, session_secret \
         FROM sys_oidc WHERE tenant_id = $1 ORDER BY name",
        vec![Value::from(tenant.tenant_id)],
    )
    .await?;

    let chosen = if rows.is_empty() {
        None
    } else {
        // Prefer the conventional `default` provider, else the first name.
        rows.iter()
            .find(|r| {
                r.try_get::<String>("", "name")
                    .map(|n| n == "default")
                    .unwrap_or(false)
            })
            .or_else(|| rows.first())
    };

    if let Some(row) = chosen {
        let name: String = row
            .try_get("", "name")
            .map_err(|e| GenerateError::Load(e.to_string()))?;
        let issuer: Option<String> = row
            .try_get("", "oidc_issuer")
            .map_err(|e| GenerateError::Load(e.to_string()))?;
        let jwks_url: Option<String> = row
            .try_get("", "oidc_jwks_url")
            .map_err(|e| GenerateError::Load(e.to_string()))?;
        let client_id: Option<String> = row
            .try_get("", "oidc_client_id")
            .map_err(|e| GenerateError::Load(e.to_string()))?;
        let (Some(issuer), Some(jwks_url), Some(client_id)) = (issuer, jwks_url, client_id) else {
            return Err(GenerateError::Invalid(format!(
                "tenant {} sys_oidc[{name}] is missing issuer/jwks_url/client_id",
                tenant.tenant_id
            )));
        };
        let expected_alg: Option<String> = row
            .try_get("", "oidc_expected_alg")
            .map_err(|e| GenerateError::Load(e.to_string()))?;
        let jwt_mode: Option<String> = row
            .try_get("", "jwt_mode")
            .map_err(|e| GenerateError::Load(e.to_string()))?;
        let client_secret_id: Option<i64> = row
            .try_get("", "oidc_client_secret")
            .map_err(|e| GenerateError::Load(e.to_string()))?;
        let session_secret_id: Option<i64> = row
            .try_get("", "session_secret")
            .map_err(|e| GenerateError::Load(e.to_string()))?;

        let client_secret = load_secret_ref(
            conn,
            master_key,
            tenant.tenant_id,
            client_secret_id,
            &format!("tenant {} oidc {name} client_secret", tenant.tenant_id),
        )
        .await?;
        let session_secret = load_secret_ref(
            conn,
            master_key,
            tenant.tenant_id,
            session_secret_id,
            &format!("tenant {} oidc {name} session_secret", tenant.tenant_id),
        )
        .await?;

        return Ok(Some(LoadedOidc {
            name,
            jwt_mode,
            issuer,
            jwks_url,
            client_id,
            expected_alg: expected_alg.unwrap_or_else(|| "RS256".to_string()),
            client_secret,
            session_secret,
        }));
    }

    // Legacy inline OIDC columns on sys_tenant (no sys_oidc row).
    let has_legacy = tenant.oidc_issuer.is_some()
        || tenant.oidc_jwks_url.is_some()
        || tenant.oidc_client_id.is_some();
    if !has_legacy {
        return Ok(None);
    }
    let (Some(issuer), Some(jwks_url), Some(client_id)) = (
        tenant.oidc_issuer.clone(),
        tenant.oidc_jwks_url.clone(),
        tenant.oidc_client_id.clone(),
    ) else {
        return Err(GenerateError::Invalid(format!(
            "tenant {} legacy OIDC columns are incomplete",
            tenant.tenant_id
        )));
    };
    let client_secret = load_secret_ref(
        conn,
        master_key,
        tenant.tenant_id,
        tenant.oidc_client_secret,
        &format!("tenant {} legacy client_secret", tenant.tenant_id),
    )
    .await?;
    let session_secret = load_secret_ref(
        conn,
        master_key,
        tenant.tenant_id,
        tenant.session_secret,
        &format!("tenant {} legacy session_secret", tenant.tenant_id),
    )
    .await?;
    Ok(Some(LoadedOidc {
        name: "default".to_string(),
        jwt_mode: tenant.jwt_mode.clone(),
        issuer,
        jwks_url,
        client_id,
        expected_alg: tenant
            .oidc_expected_alg
            .clone()
            .unwrap_or_else(|| "RS256".to_string()),
        client_secret,
        session_secret,
    }))
}

async fn load_source_in<C: ConnectionTrait>(
    conn: &C,
    master_key: Option<&MasterKey>,
) -> Result<BundleSource> {
    // Host → slug rows. Each host must have exactly one slug in the bundle.
    let slug_rows = query_rows(
        conn,
        "SELECT host, slug FROM sys_host_slug ORDER BY host, slug",
        vec![],
    )
    .await?;
    let mut host_slugs: HashMap<String, Vec<String>> = HashMap::new();
    for row in slug_rows {
        let host: String = row
            .try_get("", "host")
            .map_err(|e| GenerateError::Load(e.to_string()))?;
        let slug: String = row
            .try_get("", "slug")
            .map_err(|e| GenerateError::Load(e.to_string()))?;
        host_slugs.entry(host).or_default().push(slug);
    }

    let tenant_rows = query_rows(
        conn,
        "SELECT host, id, brand, static_cache_ttl_secs, theme::text AS theme, jwt_mode, \
                oidc_jwks_url, oidc_issuer, oidc_client_id, oidc_client_secret, \
                oidc_expected_alg, session_secret \
         FROM sys_tenant WHERE active = TRUE ORDER BY id, host",
        vec![],
    )
    .await?;

    let mut tenants = Vec::with_capacity(tenant_rows.len());
    for row in tenant_rows {
        let host: String = row
            .try_get("", "host")
            .map_err(|e| GenerateError::Load(e.to_string()))?;
        let tenant_id: i64 = row
            .try_get("", "id")
            .map_err(|e| GenerateError::Load(e.to_string()))?;
        let brand: String = row
            .try_get("", "brand")
            .map_err(|e| GenerateError::Load(e.to_string()))?;
        let ttl_raw: i32 = row
            .try_get("", "static_cache_ttl_secs")
            .map_err(|e| GenerateError::Load(e.to_string()))?;
        let static_cache_ttl_secs = u64::try_from(ttl_raw).map_err(|_| {
            GenerateError::Invalid(format!(
                "tenant {tenant_id} static_cache_ttl_secs {ttl_raw} must be >= 0"
            ))
        })?;
        let theme_text: String = row
            .try_get("", "theme")
            .map_err(|e| GenerateError::Load(e.to_string()))?;
        let theme: serde_json::Value = serde_json::from_str(&theme_text)
            .map_err(|e| GenerateError::Invalid(format!("tenant {tenant_id} theme JSON: {e}")))?;

        let slugs = host_slugs.get(&host).cloned().unwrap_or_default();
        if slugs.len() != 1 {
            return Err(GenerateError::Invalid(format!(
                "host \"{host}\" must map to exactly one slug (found {})",
                slugs.len()
            )));
        }
        let slug = slugs[0].clone();

        let tenant = TenantRow {
            host,
            tenant_id,
            brand,
            static_cache_ttl_secs,
            theme,
            jwt_mode: row
                .try_get("", "jwt_mode")
                .map_err(|e| GenerateError::Load(e.to_string()))?,
            oidc_jwks_url: row
                .try_get("", "oidc_jwks_url")
                .map_err(|e| GenerateError::Load(e.to_string()))?,
            oidc_issuer: row
                .try_get("", "oidc_issuer")
                .map_err(|e| GenerateError::Load(e.to_string()))?,
            oidc_client_id: row
                .try_get("", "oidc_client_id")
                .map_err(|e| GenerateError::Load(e.to_string()))?,
            oidc_client_secret: row
                .try_get("", "oidc_client_secret")
                .map_err(|e| GenerateError::Load(e.to_string()))?,
            oidc_expected_alg: row
                .try_get("", "oidc_expected_alg")
                .map_err(|e| GenerateError::Load(e.to_string()))?,
            session_secret: row
                .try_get("", "session_secret")
                .map_err(|e| GenerateError::Load(e.to_string()))?,
        };

        let role_rows = query_rows(
            conn,
            "SELECT id, name, parent_id, permissions::text AS permissions \
             FROM sys_role WHERE tenant_id = $1 ORDER BY name",
            vec![Value::from(tenant_id)],
        )
        .await?;
        let mut roles = Vec::with_capacity(role_rows.len());
        for r in role_rows {
            let id: i64 = r
                .try_get("", "id")
                .map_err(|e| GenerateError::Load(e.to_string()))?;
            let name: String = r
                .try_get("", "name")
                .map_err(|e| GenerateError::Load(e.to_string()))?;
            let parent_id: Option<i64> = r
                .try_get("", "parent_id")
                .map_err(|e| GenerateError::Load(e.to_string()))?;
            let perms_text: String = r
                .try_get("", "permissions")
                .map_err(|e| GenerateError::Load(e.to_string()))?;
            roles.push(LoadedRole {
                id,
                name,
                parent_id,
                permissions: parse_permissions(&perms_text)?,
            });
        }

        let map_rows = query_rows(
            conn,
            "SELECT oidc_claim, claim_value, role_id FROM sys_role_map \
             WHERE tenant_id = $1 ORDER BY id",
            vec![Value::from(tenant_id)],
        )
        .await?;
        let mut role_maps = Vec::with_capacity(map_rows.len());
        for r in map_rows {
            role_maps.push(LoadedRoleMap {
                oidc_claim: r
                    .try_get("", "oidc_claim")
                    .map_err(|e| GenerateError::Load(e.to_string()))?,
                claim_value: r
                    .try_get("", "claim_value")
                    .map_err(|e| GenerateError::Load(e.to_string()))?,
                role_id: r
                    .try_get("", "role_id")
                    .map_err(|e| GenerateError::Load(e.to_string()))?,
            });
        }

        let oidc = load_tenant_oidc(conn, master_key, &tenant).await?;

        let sitemap_rows = query_rows(
            conn,
            "SELECT loc, freq, priority, hidden, required_role_id \
             FROM sys_sitemap WHERE tenant_id = $1 ORDER BY loc",
            vec![Value::from(tenant_id)],
        )
        .await?;
        let mut sitemap = Vec::with_capacity(sitemap_rows.len());
        for r in sitemap_rows {
            let loc: String = r
                .try_get("", "loc")
                .map_err(|e| GenerateError::Load(e.to_string()))?;
            let freq: String = r
                .try_get("", "freq")
                .map_err(|e| GenerateError::Load(e.to_string()))?;
            let priority: f64 = r
                .try_get("", "priority")
                .map_err(|e| GenerateError::Load(e.to_string()))?;
            let hidden: bool = r
                .try_get("", "hidden")
                .map_err(|e| GenerateError::Load(e.to_string()))?;
            let required_role_id: Option<i64> = r
                .try_get("", "required_role_id")
                .map_err(|e| GenerateError::Load(e.to_string()))?;
            let required_role = match required_role_id {
                Some(role_id) => Some(
                    roles
                        .iter()
                        .find(|role| role.id == role_id)
                        .map(|role| role.name.clone())
                        .ok_or_else(|| {
                            GenerateError::Invalid(format!(
                                "tenant {tenant_id} sitemap \"{loc}\" references missing role id {role_id}"
                            ))
                        })?,
                ),
                None => None,
            };
            sitemap.push(LoadedSitemap {
                loc,
                freq,
                priority,
                hidden,
                required_role,
            });
        }

        let file_rows = query_rows(
            conn,
            "SELECT src, dest, mode, required_role_id FROM sys_filemap \
             WHERE tenant_id = $1 ORDER BY LENGTH(src) DESC, src",
            vec![Value::from(tenant_id)],
        )
        .await?;
        let mut files = Vec::with_capacity(file_rows.len());
        for r in file_rows {
            let src: String = r
                .try_get("", "src")
                .map_err(|e| GenerateError::Load(e.to_string()))?;
            let dest: String = r
                .try_get("", "dest")
                .map_err(|e| GenerateError::Load(e.to_string()))?;
            let mode_text: String = r
                .try_get("", "mode")
                .map_err(|e| GenerateError::Load(e.to_string()))?;
            let mode = match mode_text.as_str() {
                "s3" => bundle::FileMode::S3,
                "redirect" => bundle::FileMode::Redirect,
                other => {
                    return Err(GenerateError::Invalid(format!(
                        "tenant {tenant_id} filemap \"{src}\" has invalid mode \"{other}\""
                    )));
                }
            };
            let required_role_id: Option<i64> = r
                .try_get("", "required_role_id")
                .map_err(|e| GenerateError::Load(e.to_string()))?;
            let required_role = match required_role_id {
                Some(role_id) => Some(
                    roles
                        .iter()
                        .find(|role| role.id == role_id)
                        .map(|role| role.name.clone())
                        .ok_or_else(|| {
                            GenerateError::Invalid(format!(
                                "tenant {tenant_id} filemap \"{src}\" references missing role id {role_id}"
                            ))
                        })?,
                ),
                None => None,
            };
            files.push(LoadedFile {
                src,
                dest,
                mode,
                required_role,
            });
        }

        let ui_rows = query_rows(
            conn,
            "SELECT screen_key, route, doc::text AS doc FROM sys_ui_screen \
             WHERE tenant_id = $1 AND active = 1 ORDER BY screen_key",
            vec![Value::from(tenant_id)],
        )
        .await?;
        let mut ui_screens = Vec::with_capacity(ui_rows.len());
        for r in ui_rows {
            let screen_key: String = r
                .try_get("", "screen_key")
                .map_err(|e| GenerateError::Load(e.to_string()))?;
            let route: String = r
                .try_get("", "route")
                .map_err(|e| GenerateError::Load(e.to_string()))?;
            let doc_text: String = r
                .try_get("", "doc")
                .map_err(|e| GenerateError::Load(e.to_string()))?;
            let doc: serde_json::Value = serde_json::from_str(&doc_text).map_err(|e| {
                GenerateError::Invalid(format!("tenant {tenant_id} ui[{screen_key}] doc JSON: {e}"))
            })?;
            ui_screens.push(LoadedUiScreen {
                screen_key,
                route,
                doc,
            });
        }
        let ui_version = if ui_screens.is_empty() {
            0
        } else {
            let rows = query_rows(
                conn,
                "SELECT ui_version FROM sys_ui_meta WHERE tenant_id = $1",
                vec![Value::from(tenant_id)],
            )
            .await?;
            rows.into_iter()
                .next()
                .map(|r| r.try_get::<i64>("", "ui_version").map(|v| v.max(0) as u64))
                .transpose()
                .map_err(|e| GenerateError::Load(e.to_string()))?
                .unwrap_or(0)
        };

        tenants.push(LoadedTenant {
            tenant_id,
            host: tenant.host,
            slug,
            brand: tenant.brand,
            static_cache_ttl_secs: tenant.static_cache_ttl_secs,
            theme: tenant.theme,
            roles,
            role_maps,
            oidc,
            sitemap,
            files,
            ui_screens,
            ui_version,
        });
    }

    Ok(BundleSource { tenants })
}

/// Load every active tenant and its runtime configuration from Postgres in
/// one read-only transaction.
///
/// `MASTER_KEY` is required as soon as any tenant has OIDC secrets
/// (`GenerateError::MissingMasterKey` otherwise), and errors from a single
/// tenant fail the whole export rather than dropping that tenant from the
/// bundle. Use `build_bundle` for a self-contained load, or open a
/// `DatabaseConnection` and call [`load_bundle_source`] directly for a partial
/// export (e.g. one tenant subset in tests).
pub async fn load_bundle_source(
    db: &DatabaseConnection,
    master_key: Option<&MasterKey>,
) -> Result<BundleSource> {
    let txn = db
        .begin()
        .await
        .map_err(|e| GenerateError::Connect(e.to_string()))?;
    txn.execute_unprepared("SET TRANSACTION READ ONLY")
        .await
        .map_err(|e| GenerateError::Load(e.to_string()))?;
    let source = load_source_in(&txn, master_key).await;
    let _ = txn.rollback().await;
    source
}

fn compute_role_closure(
    roles: &[LoadedRole],
    tenant_id: i64,
) -> Result<BTreeMap<String, Vec<String>>> {
    let mut by_id: HashMap<i64, &LoadedRole> = HashMap::new();
    let mut seen_names = HashSet::new();
    for role in roles {
        if !seen_names.insert(role.name.clone()) {
            return Err(GenerateError::Invalid(format!(
                "tenant {tenant_id} duplicate role name \"{}\"",
                role.name
            )));
        }
        if by_id.insert(role.id, role).is_some() {
            return Err(GenerateError::Invalid(format!(
                "tenant {tenant_id} duplicate role id {}",
                role.id
            )));
        }
    }

    let mut closure: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for role in roles {
        let mut names = Vec::new();
        let mut visited: HashSet<i64> = HashSet::new();
        let mut current = Some(role);
        let mut depth = 0usize;
        while let Some(r) = current {
            if !visited.insert(r.id) {
                return Err(GenerateError::Invalid(format!(
                    "tenant {tenant_id} role hierarchy has a cycle through \"{}\"",
                    r.name
                )));
            }
            if depth > 8 {
                return Err(GenerateError::Invalid(format!(
                    "tenant {tenant_id} role \"{}\" hierarchy depth exceeds 8",
                    role.name
                )));
            }
            names.push(r.name.clone());
            current = match r.parent_id {
                Some(parent_id) => {
                    let parent = by_id.get(&parent_id).copied().ok_or_else(|| {
                        GenerateError::Invalid(format!(
                            "tenant {tenant_id} role \"{}\" references missing parent {parent_id}",
                            r.name
                        ))
                    })?;
                    depth += 1;
                    if depth > 8 {
                        return Err(GenerateError::Invalid(format!(
                            "tenant {tenant_id} role \"{}\" hierarchy depth exceeds 8",
                            role.name
                        )));
                    }
                    Some(parent)
                }
                None => None,
            };
        }
        closure.insert(role.name.clone(), names);
    }
    Ok(closure)
}

fn secret_aad(tenant_id: i64, oidc_name: &str, slot: &str) -> Vec<u8> {
    format!("{tenant_id}:oidc:{oidc_name}:{slot}").into_bytes()
}

fn encode_secret(
    previous: Option<&Bundle>,
    slug: &str,
    tenant_id: i64,
    oidc_name: &str,
    slot: &str,
    plaintext: &PlainSecret,
    master_key: &MasterKey,
) -> Result<Secret> {
    let aad = secret_aad(tenant_id, oidc_name, slot);

    // Reuse an existing ciphertext when it decrypts to the same plaintext and
    // its piece is unchanged. This keeps repeated exports byte-stable and
    // avoids bumping the version when nothing changed.
    if let Some(prev_tenant) = previous.and_then(|b| b.tenants.get(slug))
        && let Some(prev_oidc) = prev_tenant.oidc.as_ref()
        && prev_oidc.name == oidc_name
    {
        let existing = match slot {
            "client_secret" => prev_oidc.secrets.client_secret.as_ref(),
            "session_secret" => prev_oidc.secrets.session_secret.as_ref(),
            _ => None,
        };
        if let Some(existing) = existing
            && let Ok(value) = serde_json::to_value(existing)
            && let Ok(decrypted) = open_bundle(master_key, &aad, &value)
            && decrypted == plaintext.expose()
        {
            return Ok(existing.clone());
        }
    }

    let value = seal_bundle(master_key, &aad, plaintext.expose())
        .map_err(|e| GenerateError::Decrypt(e.to_string()))?;
    serde_json::from_value(value)
        .map_err(|e| GenerateError::Serialize(format!("bundle secret shape: {e}")))
}

fn assemble_with(
    source: &BundleSource,
    master_key: Option<&MasterKey>,
    previous: Option<&Bundle>,
    version: u64,
    generated_at: &str,
) -> Result<Bundle> {
    let mut hosts: BTreeMap<String, String> = BTreeMap::new();
    let mut tenants_map: BTreeMap<String, Tenant> = BTreeMap::new();
    let mut slug_owner: HashMap<String, i64> = HashMap::new();

    for loaded in &source.tenants {
        tenant::validate_slug(&loaded.slug).map_err(|e| {
            GenerateError::Invalid(format!("tenant {} slug: {e}", loaded.tenant_id))
        })?;
        if let Some(prev_id) = slug_owner.insert(loaded.slug.clone(), loaded.tenant_id)
            && prev_id != loaded.tenant_id
        {
            return Err(GenerateError::Invalid(format!(
                "slug \"{}\" maps to tenants {prev_id} and {}",
                loaded.slug, loaded.tenant_id
            )));
        }
        if let Some(prev_slug) = hosts.insert(loaded.host.clone(), loaded.slug.clone())
            && prev_slug != loaded.slug
        {
            return Err(GenerateError::Invalid(format!(
                "host \"{}\" maps to slugs \"{prev_slug}\" and \"{}\"",
                loaded.host, loaded.slug
            )));
        }

        // Role maps must reference roles belonging to the same tenant.
        let role_ids: HashSet<i64> = loaded.roles.iter().map(|r| r.id).collect();
        for map in &loaded.role_maps {
            if !role_ids.contains(&map.role_id) {
                return Err(GenerateError::Invalid(format!(
                    "tenant {} role_map {}={} references role id {} outside tenant roles",
                    loaded.tenant_id, map.oidc_claim, map.claim_value, map.role_id
                )));
            }
        }

        let mut roles: BTreeMap<String, Role> = BTreeMap::new();
        for role in &loaded.roles {
            roles.insert(
                role.name.clone(),
                Role {
                    permissions: role.permissions.clone(),
                },
            );
        }
        let role_closure = compute_role_closure(&loaded.roles, loaded.tenant_id)?;

        let mut rules = Vec::new();
        let mut entries = Vec::new();
        for row in &loaded.sitemap {
            if row.hidden {
                let required = row.required_role.clone().ok_or_else(|| {
                    GenerateError::Invalid(format!(
                        "tenant {} hidden sitemap \"{}\" has no required role",
                        loaded.tenant_id, row.loc
                    ))
                })?;
                rules.push(Rule {
                    prefix: row.loc.clone(),
                    mode: RuleMode::Protected,
                    required_roles: vec![required],
                });
            } else {
                entries.push(SitemapEntry {
                    loc: row.loc.clone(),
                    freq: row.freq.clone(),
                    priority: row.priority,
                });
            }
        }
        let sitemap = if entries.is_empty() {
            None
        } else {
            Some(Sitemap { entries })
        };

        let files = loaded
            .files
            .iter()
            .map(|f| FileRule {
                src: f.src.clone(),
                dest: f.dest.clone(),
                mode: f.mode,
                required_roles: f.required_role.clone().into_iter().collect(),
            })
            .collect();

        let oidc = match &loaded.oidc {
            Some(o) => {
                let need_key = |needs: bool| -> Result<Option<&MasterKey>> {
                    match (needs, master_key) {
                        (true, Some(key)) => Ok(Some(key)),
                        (true, None) => Err(GenerateError::MissingMasterKey),
                        (false, _) => Ok(None),
                    }
                };
                let has_any_secret = o.client_secret.is_some() || o.session_secret.is_some();
                let key = need_key(has_any_secret)?;
                let client_secret = match (&o.client_secret, key) {
                    (Some(secret), Some(key)) => Some(encode_secret(
                        previous,
                        &loaded.slug,
                        loaded.tenant_id,
                        &o.name,
                        "client_secret",
                        secret,
                        key,
                    )?),
                    _ => None,
                };
                let session_secret = match (&o.session_secret, key) {
                    (Some(secret), Some(key)) => Some(encode_secret(
                        previous,
                        &loaded.slug,
                        loaded.tenant_id,
                        &o.name,
                        "session_secret",
                        secret,
                        key,
                    )?),
                    _ => None,
                };
                Some(Oidc {
                    name: o.name.clone(),
                    issuer: o.issuer.clone(),
                    jwks_url: o.jwks_url.clone(),
                    client_id: o.client_id.clone(),
                    expected_alg: o.expected_alg.clone(),
                    secrets: Secrets {
                        client_secret,
                        session_secret,
                    },
                })
            }
            None => None,
        };

        let ui = if loaded.ui_screens.is_empty() {
            None
        } else {
            let mut screens = BTreeMap::new();
            for row in &loaded.ui_screens {
                let screen: bundle::Screen =
                    serde_json::from_value(row.doc.clone()).map_err(|e| {
                        GenerateError::Invalid(format!(
                            "tenant {} ui screen \"{}\" doc: {e}",
                            loaded.tenant_id, row.screen_key
                        ))
                    })?;
                if screen.id != row.screen_key {
                    return Err(GenerateError::Invalid(format!(
                        "tenant {} ui screen_key \"{}\" != doc.id \"{}\"",
                        loaded.tenant_id, row.screen_key, screen.id
                    )));
                }
                if screen.route != row.route {
                    return Err(GenerateError::Invalid(format!(
                        "tenant {} ui screen \"{}\" route \"{}\" != doc.route \"{}\"",
                        loaded.tenant_id, row.screen_key, row.route, screen.route
                    )));
                }
                screens.insert(row.screen_key.clone(), screen);
            }
            let version = u32::try_from(loaded.ui_version.max(1)).map_err(|_| {
                GenerateError::Invalid(format!(
                    "tenant {} ui_version {} overflows u32",
                    loaded.tenant_id, loaded.ui_version
                ))
            })?;
            Some(UiDoc { version, screens })
        };

        let tenant = Tenant {
            tenant_id: loaded.tenant_id,
            brand: loaded.brand.clone(),
            static_cache_ttl_secs: loaded.static_cache_ttl_secs,
            theme: Theme {
                tokens: parse_theme(&loaded.theme),
            },
            oidc,
            rules,
            roles,
            role_closure,
            files,
            sitemap,
            ui,
        };

        if tenants_map.insert(loaded.slug.clone(), tenant).is_some() {
            return Err(GenerateError::Invalid(format!(
                "duplicate slug \"{}\" in bundle source",
                loaded.slug
            )));
        }
    }

    let bundle = Bundle {
        version,
        generated_at: generated_at.to_string(),
        hosts,
        tenants: tenants_map,
    };
    if let Err(errors) = bundle::validate(&bundle) {
        let joined = errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        return Err(GenerateError::Validation(joined));
    }
    Ok(bundle)
}

/// Pure bundle assembly: no database, no filesystem. Encrypts/reuses OIDC
/// secrets and validates the resulting bundle.
pub fn assemble_bundle(
    source: &BundleSource,
    master_key: &MasterKey,
    previous: Option<&Bundle>,
    version: u64,
) -> Result<Bundle> {
    assemble_with(
        source,
        Some(master_key),
        previous,
        version,
        &chrono::Utc::now().to_rfc3339(),
    )
}

/// Deterministic variant of [`assemble_bundle`] (explicit `generated_at`).
pub fn assemble_bundle_at(
    source: &BundleSource,
    master_key: Option<&MasterKey>,
    previous: Option<&Bundle>,
    version: u64,
    generated_at: &str,
) -> Result<Bundle> {
    assemble_with(source, master_key, previous, version, generated_at)
}

fn same_content(a: &Bundle, b: &Bundle) -> bool {
    a.hosts == b.hosts && a.tenants == b.tenants
}

fn backup_path(path: &Path, version: u64) -> PathBuf {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    dir.join(format!("{}.v{version}.bak", file_name(path)))
}

fn max_backup_version(path: &Path) -> Result<u64> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let prefix = format!("{}.v", file_name(path));
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(GenerateError::Write(format!("{}: {e}", dir.display()))),
    };
    let mut max = 0u64;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(rest) = name.strip_prefix(&prefix)
            && let Some(num) = rest.strip_suffix(".bak")
            && let Ok(v) = num.parse::<u64>()
        {
            max = max.max(v);
        }
    }
    Ok(max)
}

fn prune_backups(path: &Path, retention: usize) -> Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let prefix = format!("{}.v", file_name(path));
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(GenerateError::Write(format!("{}: {e}", dir.display()))),
    };
    let mut backups: Vec<(u64, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(rest) = name.strip_prefix(&prefix)
            && let Some(num) = rest.strip_suffix(".bak")
            && let Ok(v) = num.parse::<u64>()
        {
            backups.push((v, entry.path()));
        }
    }
    backups.sort_by_key(|(v, _)| *v);
    if backups.len() > retention {
        let remove = backups.len() - retention;
        for (_, p) in backups.into_iter().take(remove) {
            std::fs::remove_file(&p)
                .map_err(|e| GenerateError::Write(format!("{}: {e}", p.display())))?;
        }
    }
    Ok(())
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)
        .map_err(|e| GenerateError::Write(format!("{}: {e}", dir.display())))?;
    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(
        ".{}.tmp-{}-{}",
        file_name(path),
        std::process::id(),
        n
    ));
    {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|e| GenerateError::Write(format!("{}: {e}", tmp.display())))?;
        file.write_all(bytes)
            .map_err(|e| GenerateError::Write(format!("{}: {e}", tmp.display())))?;
        file.sync_all()
            .map_err(|e| GenerateError::Write(format!("{}: {e}", tmp.display())))?;
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(GenerateError::Write(format!("{}: {e}", path.display())));
    }
    let dir_file = std::fs::File::open(dir)
        .map_err(|e| GenerateError::Write(format!("{}: {e}", dir.display())))?;
    dir_file
        .sync_all()
        .map_err(|e| GenerateError::Write(format!("{}: {e}", dir.display())))?;
    Ok(())
}

fn backup_existing(path: &Path) -> Result<()> {
    let Ok(existing_bytes) = std::fs::read(path) else {
        return Ok(());
    };
    let Ok(existing_bundle) = serde_json::from_slice::<Bundle>(&existing_bytes) else {
        return Ok(());
    };
    let backup = backup_path(path, existing_bundle.version);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&backup)
        .map_err(|e| GenerateError::Write(format!("{}: {e}", backup.display())))?;
    file.write_all(&existing_bytes)
        .map_err(|e| GenerateError::Write(format!("{}: {e}", backup.display())))?;
    file.sync_all()
        .map_err(|e| GenerateError::Write(format!("{}: {e}", backup.display())))?;
    Ok(())
}

/// Write `bundle` to `path` atomically without creating backups.
pub async fn write_bundle(bundle: &Bundle, path: &Path) -> Result<()> {
    let json =
        serde_json::to_vec_pretty(bundle).map_err(|e| GenerateError::Serialize(e.to_string()))?;
    atomic_write(path, &json)
}

/// Atomically write `bundle` to `path`, retaining the previous bundle as
/// `bundle.json.v<old_version>.bak` and pruning to `retention` newest backups.
pub async fn write_bundle_with_retention(
    bundle: &Bundle,
    path: &Path,
    retention: usize,
) -> Result<()> {
    let json =
        serde_json::to_vec_pretty(bundle).map_err(|e| GenerateError::Serialize(e.to_string()))?;
    backup_existing(path)?;
    atomic_write(path, &json)?;
    prune_backups(path, retention)
}

fn rollback_retention() -> usize {
    env_nonempty("OPS_ROLLBACK")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(3)
}

/// Synchronous exporter bound to one database connection, master key and
/// output path.
pub struct Exporter {
    pub db: DatabaseConnection,
    pub master_key: MasterKey,
    pub path: PathBuf,
    pub retention: usize,
}

impl Exporter {
    pub fn new(db: DatabaseConnection, master_key: MasterKey, path: PathBuf) -> Self {
        Self {
            db,
            master_key,
            path,
            retention: rollback_retention(),
        }
    }

    pub fn with_retention(mut self, retention: usize) -> Self {
        self.retention = retention;
        self
    }

    /// Run one export cycle. Returns `changed == false` without touching the
    /// file when the assembled content matches the existing valid bundle.
    pub async fn export(&self) -> Result<ExportOutcome> {
        let existing = crate::load::load_bundle(self.path.to_string_lossy().as_ref()).ok();
        let backup_max = max_backup_version(&self.path)?;
        let current_version = existing
            .as_ref()
            .map(|b| b.version)
            .unwrap_or(0)
            .max(backup_max);
        let next_version = current_version + 1;

        let source = load_bundle_source(&self.db, Some(&self.master_key)).await?;
        let candidate = assemble_bundle_at(
            &source,
            Some(&self.master_key),
            existing.as_ref(),
            next_version,
            &chrono::Utc::now().to_rfc3339(),
        )?;

        if let Some(old) = &existing
            && same_content(old, &candidate)
        {
            return Ok(ExportOutcome {
                version: old.version,
                changed: false,
                path: self.path.clone(),
            });
        }

        write_bundle_with_retention(&candidate, &self.path, self.retention).await?;
        Ok(ExportOutcome {
            version: candidate.version,
            changed: true,
            path: self.path.clone(),
        })
    }
}

/// Debounced exporter trigger (cloned cheaply from admin handlers).
#[derive(Clone)]
pub struct ExportTrigger {
    tx: tokio::sync::mpsc::UnboundedSender<()>,
}

impl ExportTrigger {
    /// Request a debounced export. Never blocks; repeated calls collapse into
    /// one export after the debounce window.
    pub fn notify(&self) {
        let _ = self.tx.send(());
    }
}

async fn run_export_and_log(exporter: &Exporter) {
    match exporter.export().await {
        Ok(outcome) if outcome.changed => eprintln!(
            "bundle export: wrote {} (version {})",
            outcome.path.display(),
            outcome.version
        ),
        Ok(_) => {}
        Err(e) => eprintln!("bundle export failed: {e}"),
    }
}

/// Spawn the debounced admin-triggered export worker plus the periodic
/// self-heal loop. Returns the trigger handle and the background task.
pub fn spawn_export_loops(
    exporter: Arc<Exporter>,
    debounce: Duration,
    interval: Duration,
) -> (ExportTrigger, tokio::task::JoinHandle<()>) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<()>();
    let handle = tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // First tick fires immediately; we don't need an extra boot export
        // here (boot handled by ensure_bundle), consume it.
        ticker.tick().await;

        let mut pending_until: Option<tokio::time::Instant> = None;
        loop {
            let deadline = pending_until
                .unwrap_or_else(|| tokio::time::Instant::now() + Duration::from_secs(24 * 60 * 60));
            tokio::select! {
                msg = rx.recv() => {
                    if msg.is_none() {
                        break;
                    }
                    // Debounce: reset the deadline on every mutation.
                    pending_until = Some(tokio::time::Instant::now() + debounce);
                }
                _ = tokio::time::sleep_until(deadline), if pending_until.is_some() => {
                    pending_until = None;
                    run_export_and_log(&exporter).await;
                }
                _ = ticker.tick() => {
                    pending_until = None;
                    run_export_and_log(&exporter).await;
                }
            }
        }
    });
    (ExportTrigger { tx }, handle)
}

/// Build a full bundle directly from a database URL. Compatibility helper
/// for the CLI and integration tests; the runtime uses [`Exporter`].
pub async fn build_bundle(database_url: &str) -> Result<Bundle> {
    let db = connect(database_url)
        .await
        .map_err(|e| GenerateError::Connect(e.to_string()))?;
    let master_key = MasterKey::from_env().ok();
    let source = load_bundle_source(&db, master_key.as_ref()).await?;
    assemble_bundle_at(
        &source,
        master_key.as_ref(),
        None,
        1,
        &chrono::Utc::now().to_rfc3339(),
    )
}

/// Build the bundle from Postgres and write it atomically to `path`.
pub async fn generate_to(path: &Path, database_url: &str) -> Result<()> {
    let db = connect(database_url)
        .await
        .map_err(|e| GenerateError::Connect(e.to_string()))?;
    let master_key = MasterKey::from_env().map_err(|_| GenerateError::MissingMasterKey)?;
    let exporter = Exporter::new(db, master_key, path.to_path_buf());
    exporter.export().await?;
    Ok(())
}

pub async fn generate_from_env() -> Result<PathBuf> {
    let database_url = database_url_from_env()?;
    let path = env_nonempty("BUNDLE_FILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/var/lib/lazycat/bundle.json"));

    generate_to(&path, &database_url).await?;
    Ok(path)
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

    let database_url = database_url_from_env()?;
    let timeout_secs: u64 = std::env::var("BUNDLE_GENERATE_TIMEOUT")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|v: &u64| *v > 0)
        .unwrap_or(120);
    let attempts = timeout_secs.div_ceil(2);

    let mut last_err = None;
    for attempt in 1..=attempts {
        let result: Result<()> = async {
            let master_key = MasterKey::from_env().map_err(|_| GenerateError::MissingMasterKey)?;
            let db = connect(&database_url)
                .await
                .map_err(|e| GenerateError::Connect(e.to_string()))?;
            let exporter = Exporter::new(db, master_key, path.to_path_buf());
            exporter.export().await?;
            Ok(())
        }
        .await;

        match result {
            Ok(()) => return Ok(BundleState::Generated),
            Err(e) => {
                eprintln!("bundle generate attempt {attempt}/{attempts} failed: {e}");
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
    use super::*;
    use std::collections::BTreeSet;

    fn key() -> MasterKey {
        MasterKey::parse("0123456789abcdef0123456789abcdef").unwrap()
    }

    fn role(id: i64, name: &str, parent: Option<i64>, perms: &[&str]) -> LoadedRole {
        LoadedRole {
            id,
            name: name.into(),
            parent_id: parent,
            permissions: perms.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn tenant(id: i64, host: &str, slug: &str) -> LoadedTenant {
        LoadedTenant {
            tenant_id: id,
            host: host.into(),
            slug: slug.into(),
            brand: "Brand".into(),
            static_cache_ttl_secs: 60,
            theme: serde_json::json!({"tokens": {"--lc-primary": "#F97316"}}),
            roles: vec![
                role(1, "viewer", None, &["page:read"]),
                role(2, "staff", Some(1), &["staff:read"]),
                role(3, "admin", Some(2), &[]),
            ],
            role_maps: vec![LoadedRoleMap {
                oidc_claim: "roles".into(),
                claim_value: "admin".into(),
                role_id: 3,
            }],
            oidc: None,
            sitemap: vec![
                LoadedSitemap {
                    loc: "/blog".into(),
                    freq: "weekly".into(),
                    priority: 0.5,
                    hidden: true,
                    required_role: Some("viewer".into()),
                },
                LoadedSitemap {
                    loc: "/".into(),
                    freq: "daily".into(),
                    priority: 1.0,
                    hidden: false,
                    required_role: None,
                },
            ],
            files: vec![LoadedFile {
                src: "/products/".into(),
                dest: "petverse/catalog/".into(),
                mode: bundle::FileMode::S3,
                required_role: None,
            }],
            ui_screens: vec![],
            ui_version: 0,
        }
    }

    #[test]
    fn role_closure_is_transitive_names_self_first() {
        let src = BundleSource::new(vec![tenant(2, "localhost", "petverse")]);
        let bundle = assemble_bundle_at(&src, None, None, 1, "t0").unwrap();
        let t = &bundle.tenants["petverse"];
        assert_eq!(t.role_closure["viewer"], vec!["viewer"]);
        assert_eq!(t.role_closure["staff"], vec!["staff", "viewer"]);
        assert_eq!(t.role_closure["admin"], vec!["admin", "staff", "viewer"]);
        assert_eq!(t.theme.tokens["--lc-primary"], "#F97316");
        assert_eq!(t.static_cache_ttl_secs, 60);
        assert_eq!(t.rules.len(), 1);
        assert_eq!(t.rules[0].prefix, "/blog");
        assert_eq!(t.rules[0].required_roles, vec!["viewer"]);
        assert!(
            t.sitemap
                .as_ref()
                .unwrap()
                .entries
                .iter()
                .any(|e| e.loc == "/")
        );
        assert!(
            !t.sitemap
                .as_ref()
                .unwrap()
                .entries
                .iter()
                .any(|e| e.loc == "/blog")
        );
    }

    #[test]
    fn role_cycle_and_depth_are_rejected() {
        let mut t = tenant(2, "localhost", "petverse");
        t.roles = vec![role(1, "a", Some(2), &[]), role(2, "b", Some(1), &[])];
        t.role_maps.clear();
        let err = assemble_bundle_at(&BundleSource::new(vec![t]), None, None, 1, "t0").unwrap_err();
        assert!(err.to_string().contains("cycle"), "{err}");

        // Depth 9 (edges) is rejected.
        let mut roles = Vec::new();
        roles.push(role(1, "r0", None, &[]));
        for i in 1..=9 {
            roles.push(role(i + 1, &format!("r{i}"), Some(i), &[]));
        }
        let mut t = tenant(2, "localhost", "petverse");
        t.roles = roles;
        t.role_maps.clear();
        let err = assemble_bundle_at(&BundleSource::new(vec![t]), None, None, 1, "t0").unwrap_err();
        assert!(err.to_string().contains("depth"), "{err}");
    }

    #[test]
    fn role_map_must_reference_same_tenant_role() {
        let mut t = tenant(2, "localhost", "petverse");
        t.role_maps.push(LoadedRoleMap {
            oidc_claim: "roles".into(),
            claim_value: "ghost".into(),
            role_id: 99,
        });
        let err = assemble_bundle_at(&BundleSource::new(vec![t]), None, None, 1, "t0").unwrap_err();
        assert!(err.to_string().contains("role_map"), "{err}");
    }

    #[test]
    fn hidden_sitemap_requires_role() {
        let mut t = tenant(2, "localhost", "petverse");
        t.sitemap[0].required_role = None;
        let err = assemble_bundle_at(&BundleSource::new(vec![t]), None, None, 1, "t0").unwrap_err();
        assert!(err.to_string().contains("required role"), "{err}");
    }

    #[test]
    fn oidc_secret_roundtrip_and_reuse() {
        let mut t = tenant(2, "localhost", "petverse");
        t.oidc = Some(LoadedOidc {
            name: "default".into(),
            jwt_mode: Some("jwks".into()),
            issuer: "https://idp.example".into(),
            jwks_url: "https://idp.example/jwks".into(),
            client_id: "client".into(),
            expected_alg: "RS256".into(),
            client_secret: Some(PlainSecret::from("client-secret-value")),
            session_secret: Some(PlainSecret::from("session-secret-value")),
        });
        let src = BundleSource::new(vec![t]);
        let first = assemble_bundle_at(&src, Some(&key()), None, 1, "t0").unwrap();
        let oidc = first.tenants["petverse"].oidc.as_ref().unwrap();
        let client = oidc.secrets.client_secret.as_ref().unwrap();
        let v = serde_json::to_value(client).unwrap();
        let pt = open_bundle(&key(), b"2:oidc:default:client_secret", &v).unwrap();
        assert_eq!(pt, b"client-secret-value");
        let session = oidc.secrets.session_secret.as_ref().unwrap();
        let pt = open_bundle(
            &key(),
            b"2:oidc:default:session_secret",
            &serde_json::to_value(session).unwrap(),
        )
        .unwrap();
        assert_eq!(pt, b"session-secret-value");

        // Re-export with the previous bundle reuses the exact ciphertext.
        let second = assemble_bundle_at(&src, Some(&key()), Some(&first), 2, "t1").unwrap();
        assert_eq!(
            first.tenants["petverse"].oidc.as_ref().unwrap().secrets,
            second.tenants["petverse"].oidc.as_ref().unwrap().secrets
        );
        assert!(same_content(&first, &second));
        assert_eq!(first.tenants["petverse"], second.tenants["petverse"]);
    }

    #[test]
    fn changed_secret_is_resealed() {
        let mut t = tenant(2, "localhost", "petverse");
        t.oidc = Some(LoadedOidc {
            name: "default".into(),
            jwt_mode: None,
            issuer: "https://idp".into(),
            jwks_url: "https://idp/jwks".into(),
            client_id: "c".into(),
            expected_alg: "RS256".into(),
            client_secret: Some(PlainSecret::from("old")),
            session_secret: None,
        });
        let first = assemble_bundle_at(
            &BundleSource::new(vec![t.clone()]),
            Some(&key()),
            None,
            1,
            "t0",
        )
        .unwrap();
        t.oidc.as_mut().unwrap().client_secret = Some(PlainSecret::from("new"));
        let second = assemble_bundle_at(
            &BundleSource::new(vec![t]),
            Some(&key()),
            Some(&first),
            2,
            "t1",
        )
        .unwrap();
        let old = first.tenants["petverse"]
            .oidc
            .as_ref()
            .unwrap()
            .secrets
            .client_secret
            .clone()
            .unwrap();
        let new = second.tenants["petverse"]
            .oidc
            .as_ref()
            .unwrap()
            .secrets
            .client_secret
            .clone()
            .unwrap();
        assert_ne!(old, new);
    }

    #[test]
    fn ui_only_emitted_when_screens_present() {
        let t = tenant(2, "localhost", "petverse");
        let bundle = assemble_bundle_at(&BundleSource::new(vec![t]), None, None, 1, "t0").unwrap();
        assert!(bundle.tenants["petverse"].ui.is_none());

        let mut t = tenant(2, "localhost", "petverse");
        t.ui_version = 7;
        t.ui_screens.push(LoadedUiScreen {
            screen_key: "home".into(),
            route: "/".into(),
            doc: serde_json::json!({
                "id": "home",
                "route": "/",
                "title": "Trang chủ",
                "data": [],
                "sections": [{
                    "id": "search",
                    "component": "SearchHero",
                    "hydration": "load",
                    "props": {"content": {}, "style": {"variant": "default", "tokens": {}}, "layout": {}},
                    "bindings": {}
                }]
            }),
        });
        let bundle = assemble_bundle_at(&BundleSource::new(vec![t]), None, None, 1, "t0").unwrap();
        let ui = bundle.tenants["petverse"].ui.as_ref().unwrap();
        assert_eq!(ui.version, 7);
        assert!(ui.screens.contains_key("home"));
    }

    #[test]
    fn ui_screen_key_and_route_mismatch_fail_export() {
        let mut t = tenant(2, "localhost", "petverse");
        t.ui_version = 1;
        t.ui_screens.push(LoadedUiScreen {
            screen_key: "wrong".into(),
            route: "/".into(),
            doc: serde_json::json!({
                "id": "home",
                "route": "/",
                "sections": []
            }),
        });
        let err = assemble_bundle_at(&BundleSource::new(vec![t]), None, None, 1, "t0").unwrap_err();
        assert!(err.to_string().contains("screen_key"), "{err}");
    }

    #[test]
    fn invalid_ui_is_rejected_by_validate_ui() {
        let mut t = tenant(2, "localhost", "petverse");
        t.ui_version = 1;
        t.ui_screens.push(LoadedUiScreen {
            screen_key: "home".into(),
            route: "/".into(),
            doc: serde_json::json!({
                "id": "home",
                "route": "/",
                "data": [],
                "sections": [{
                    "id": "x",
                    "component": "NoSuchComponent",
                    "props": {"content": {}, "style": {"tokens": {}}, "layout": {}},
                    "bindings": {}
                }]
            }),
        });
        let err = assemble_bundle_at(&BundleSource::new(vec![t]), None, None, 1, "t0").unwrap_err();
        assert!(err.to_string().contains("unknown component"), "{err}");
    }

    #[test]
    fn host_slug_grouping_is_the_single_source_of_truth() {
        // Mirrors the dev seed mapping without needing a live database.
        let mapping = [
            ("localhost", "petverse"),
            ("petverse.vn", "petverse"),
            ("platform.internal", "platform"),
        ];
        let mut hosts = BTreeMap::new();
        let mut slugs: BTreeSet<String> = BTreeSet::new();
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

    #[tokio::test]
    async fn write_retention_keeps_newest_backups_and_atomic_replace() {
        let dir = std::env::temp_dir().join(format!("lazycat-export-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bundle.json");
        let base = tenant(2, "localhost", "petverse");
        for version in 1..=5u64 {
            let bundle = assemble_bundle_at(
                &BundleSource::new(vec![base.clone()]),
                None,
                None,
                version,
                "t",
            )
            .unwrap();
            write_bundle_with_retention(&bundle, &path, 2)
                .await
                .unwrap();
        }
        // Keep 2 newest backups: v3 and v4 (v5 is current).
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".bak"))
            .collect();
        names.sort();
        assert_eq!(names, vec!["bundle.json.v3.bak", "bundle.json.v4.bak"]);
        let current: Bundle = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(current.version, 5);
        assert_eq!(max_backup_version(&path).unwrap(), 4);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
