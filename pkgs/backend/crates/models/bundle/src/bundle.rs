//! Tenant bundle schema (`docs/06 §2`, X1.1).
//!
//! The bundle is the only runtime configuration artifact shared by the
//! backend, Astro, and the nginx edge. Plaintext secrets never appear here;
//! `secrets` carry the encrypted form (X1.6).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Whole bundle file. `version` is monotonically increasing; consumers must
/// reject a schema version they do not understand.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bundle {
    pub version: u64,
    pub generated_at: String,
    #[serde(default)]
    pub hosts: BTreeMap<String, String>,
    pub tenants: BTreeMap<String, Tenant>,
}

pub const DEFAULT_STATIC_CACHE_TTL_SECS: u64 = 60;
pub const MAX_STATIC_CACHE_TTL_SECS: u64 = 604_800;

fn default_static_cache_ttl_secs() -> u64 {
    DEFAULT_STATIC_CACHE_TTL_SECS
}

/// One tenant's runtime payload, keyed by slug in [`Bundle::tenants`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tenant {
    pub tenant_id: i64,
    pub brand: String,
    /// TTL (giây) cho HTML/static data cache phía nginx/Astro. 0 = no-store.
    #[serde(default = "default_static_cache_ttl_secs")]
    pub static_cache_ttl_secs: u64,
    #[serde(default)]
    pub theme: Theme,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oidc: Option<Oidc>,
    #[serde(default)]
    pub rules: Vec<Rule>,
    #[serde(default)]
    pub roles: BTreeMap<String, Role>,
    #[serde(default)]
    pub role_closure: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub files: Vec<FileRule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sitemap: Option<Sitemap>,
    /// UI render document (`docs/06 §2.4`, `docs/10 §2`). Absent means render
    /// GraphQL returns `null` and Astro uses static pages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui: Option<crate::ui::UiDoc>,
}

/// CSS custom properties (`--lc-*` keys), rendered by the frontend.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Theme {
    #[serde(default)]
    pub tokens: BTreeMap<String, String>,
}

/// Edge OIDC configuration for one tenant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Oidc {
    pub name: String,
    pub issuer: String,
    pub jwks_url: String,
    pub client_id: String,
    #[serde(default = "default_expected_alg")]
    pub expected_alg: String,
    pub secrets: Secrets,
}

fn default_expected_alg() -> String {
    "RS256".into()
}

/// Encrypted OIDC/session secrets in bundle format (never plaintext).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Secrets {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<Secret>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_secret: Option<Secret>,
}

/// One encrypted secret: `{v, nonce, ct}` (base64 fields).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Secret {
    pub v: u8,
    pub nonce: String,
    pub ct: String,
}

/// Protected/public path rule (`docs/06 §3`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub prefix: String,
    pub mode: RuleMode,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_roles: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleMode {
    Protected,
    Public,
}

/// Role with its direct permissions (runtime gating uses `role_closure`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Role {
    #[serde(default)]
    pub permissions: Vec<String>,
}

/// Filemap entry: URL prefix → S3 key prefix, or a single URL path → S3 key /
/// external redirect (`docs/06 §4`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileRule {
    pub src: String,
    pub dest: String,
    #[serde(default)]
    pub mode: FileMode,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_roles: Vec<String>,
}

/// How a filemap entry is served: from S3 or as a redirect to an external URL.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileMode {
    #[default]
    S3,
    Redirect,
}

/// Explicit sitemap overrides merged with Astro/Snapshot URLs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sitemap {
    #[serde(default)]
    pub entries: Vec<SitemapEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SitemapEntry {
    pub loc: String,
    pub freq: String,
    pub priority: f64,
}
