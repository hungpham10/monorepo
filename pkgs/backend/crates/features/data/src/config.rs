//! Runtime configuration (`docs/08 §2`).
//!
//! `DataConfig::from_env()` is read once at boot. Fail fast only on an
//! unusable `DATA_DIR` or a malformed `REFRESH_INTERVAL`/`SHEET_SOURCE`
//! (operator error). A missing bundle, `SHEET_ID_*`, or service-account
//! JSON degrades instead: the public listener still starts so the image
//! can boot before secrets are wired (`docs/08 §2`).

use std::path::PathBuf;
use std::time::Duration;

use thiserror::Error;

/// Where catalog rows come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetSource {
    /// Google Sheets API (one-off import; no longer polled in Db mode).
    Google,
    /// CSV files under `SHEETS_DIR` (dev/test/smoke).
    Csv,
    /// Postgres is the source of truth: rows arrive via the chunked
    /// ingest API (`docs/08 §3.8`), warm start reads the active version.
    Db,
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("DATA_DIR is not set (required)")]
    MissingDataDir,
    #[error("DATA_DIR {0:?} is not creatable/writable: {1}")]
    UnusableDataDir(PathBuf, std::io::Error),
    #[error("invalid REFRESH_INTERVAL {0:?}: {1}")]
    InvalidRefreshInterval(String, String),
    #[error("invalid SHEET_SOURCE {0:?}: expected 'google', 'csv' or 'db'")]
    InvalidSheetSource(String),
}

pub type Result<T> = std::result::Result<T, ConfigError>;

// ---------------------------------------------------------------------------
// Per-tenant config
// ---------------------------------------------------------------------------

/// Static per-tenant settings captured by a [`crate::TenantRuntime`].
#[derive(Debug, Clone)]
pub struct TenantDataConfig {
    pub slug: String,
    pub tenant_id: i64,
    pub brand: String,
    /// `SHEET_ID_<SLUG_UPPER>`; `None` in CSV mode (or degraded Google mode).
    pub sheet_id: Option<String>,
    /// `DATA_DIR/<slug>` — snapshot, report and runtime files live here.
    pub data_dir: PathBuf,
}

impl TenantDataConfig {
    /// Build with an explicit data dir (tests, CSV fixtures).
    pub fn new(
        slug: impl Into<String>,
        tenant_id: i64,
        brand: impl Into<String>,
        data_dir: PathBuf,
    ) -> Self {
        Self {
            slug: slug.into(),
            tenant_id,
            brand: brand.into(),
            sheet_id: None,
            data_dir,
        }
    }

    pub fn with_sheet_id(mut self, sheet_id: Option<String>) -> Self {
        self.sheet_id = sheet_id;
        self
    }
}

// ---------------------------------------------------------------------------
// Process config
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct DataConfig {
    pub data_dir: PathBuf,
    pub bundle_file: String,
    pub sheet_source: SheetSource,
    pub refresh_interval: Duration,
    pub graphql_introspection: bool,
}

fn env(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.is_empty())
}

/// `petverse` → `PETVERSE`, `my-shop` → `MY_SHOP` (`SHEET_ID_<SLUG_UPPER>`).
pub fn slug_upper(slug: &str) -> String {
    slug.replace('-', "_").to_uppercase()
}

/// Parse `REFRESH_INTERVAL`: `Ns` / `Nm` / `Nh`, minimum 60 s (`docs/08 §2`).
pub fn parse_refresh_interval(raw: &str) -> Result<Duration> {
    let raw = raw.trim();
    let (num, mult) = match raw.strip_suffix('s') {
        Some(n) => (n, 1u64),
        None => match raw.strip_suffix('m') {
            Some(n) => (n, 60),
            None => match raw.strip_suffix('h') {
                Some(n) => (n, 3600),
                None => {
                    return Err(ConfigError::InvalidRefreshInterval(
                        raw.to_string(),
                        "expected Ns, Nm or Nh (e.g. 15m)".to_string(),
                    ));
                }
            },
        },
    };
    let secs: u64 = num.trim().parse().map_err(|_| {
        ConfigError::InvalidRefreshInterval(
            raw.to_string(),
            "the numeric part is not a non-negative integer".to_string(),
        )
    })?;
    let secs = secs.checked_mul(mult).ok_or_else(|| {
        ConfigError::InvalidRefreshInterval(raw.to_string(), "overflow".to_string())
    })?;
    if secs < 60 {
        return Err(ConfigError::InvalidRefreshInterval(
            raw.to_string(),
            "minimum is 60s".to_string(),
        ));
    }
    Ok(Duration::from_secs(secs))
}

impl DataConfig {
    /// Read once at boot; fail fast on unusable `DATA_DIR`.
    pub fn from_env() -> Result<Self> {
        let data_dir_raw = env("DATA_DIR").ok_or(ConfigError::MissingDataDir)?;
        let data_dir = PathBuf::from(data_dir_raw);
        std::fs::create_dir_all(&data_dir)
            .map_err(|e| ConfigError::UnusableDataDir(data_dir.clone(), e))?;
        // Writability probe: a read-only volume must fail fast, not at the
        // first snapshot persist.
        let probe = data_dir.join(".data-write-probe");
        match std::fs::write(&probe, b"ok") {
            Ok(()) => {
                let _ = std::fs::remove_file(&probe);
            }
            Err(e) => return Err(ConfigError::UnusableDataDir(data_dir, e)),
        }

        let sheet_source = match env("SHEET_SOURCE").as_deref() {
            None | Some("google") => SheetSource::Google,
            Some("csv") => SheetSource::Csv,
            Some("db") => SheetSource::Db,
            Some(other) => return Err(ConfigError::InvalidSheetSource(other.to_string())),
        };
        let refresh_interval =
            parse_refresh_interval(env("REFRESH_INTERVAL").as_deref().unwrap_or("15m"))?;

        Ok(Self {
            data_dir,
            bundle_file: env("BUNDLE_FILE")
                .unwrap_or_else(|| "/var/lib/lazycat/bundle.json".to_string()),
            sheet_source,
            refresh_interval,
            graphql_introspection: env("GRAPHQL_INTROSPECTION").as_deref() == Some("true"),
        })
    }

    /// Test/dev constructor without touching the process env.
    pub fn with_data_dir(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            bundle_file: "/var/lib/lazycat/bundle.json".to_string(),
            sheet_source: SheetSource::Csv,
            refresh_interval: Duration::from_secs(900),
            graphql_introspection: false,
        }
    }

    /// `SHEET_ID_<SLUG_UPPER>` from the process env (Q1).
    pub fn sheet_id_for(&self, slug: &str) -> Option<String> {
        env(&format!("SHEET_ID_{}", slug_upper(slug)))
    }

    /// Webhook HMAC secret (`REFRESH_SECRET_<SLUG_UPPER>`, `_NEXT` for
    /// rotation). Read by the webhook route (M1.7), not at boot.
    pub fn refresh_secret(&self, slug: &str) -> Option<String> {
        env(&format!("REFRESH_SECRET_{}", slug_upper(slug)))
    }

    pub fn refresh_secret_next(&self, slug: &str) -> Option<String> {
        env(&format!("REFRESH_SECRET_{}_NEXT", slug_upper(slug)))
    }

    /// Ingest HMAC secret (`INGEST_SECRET_<SLUG_UPPER>`, `_NEXT` for
    /// rotation). The ingest handler falls back to the refresh secret
    /// when this is unset (`docs/08 §3.8`).
    pub fn ingest_secret(&self, slug: &str) -> Option<String> {
        env(&format!("INGEST_SECRET_{}", slug_upper(slug)))
    }

    pub fn ingest_secret_next(&self, slug: &str) -> Option<String> {
        env(&format!("INGEST_SECRET_{}_NEXT", slug_upper(slug)))
    }

    /// Google service-account JSON path (`GOOGLE_SA_JSON_PATH`).
    pub fn google_sa_path(&self) -> Option<String> {
        env("GOOGLE_SA_JSON_PATH")
    }

    /// CSV sheets dir: `SHEETS_DIR` env or `$DATA_DIR/sheets/<slug>`.
    pub fn sheets_dir(&self, slug: &str) -> PathBuf {
        env("SHEETS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| self.data_dir.join("sheets").join(slug))
    }

    pub fn tenant_config(&self, slug: &str, tenant_id: i64, brand: &str) -> TenantDataConfig {
        TenantDataConfig {
            slug: slug.to_string(),
            tenant_id,
            brand: brand.to_string(),
            sheet_id: self.sheet_id_for(slug),
            data_dir: self.data_dir.join(slug),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_refresh_intervals() {
        assert_eq!(
            parse_refresh_interval("60s").unwrap(),
            Duration::from_secs(60)
        );
        assert_eq!(
            parse_refresh_interval("15m").unwrap(),
            Duration::from_secs(900)
        );
        assert_eq!(
            parse_refresh_interval("2h").unwrap(),
            Duration::from_secs(7200)
        );
        assert!(
            parse_refresh_interval("30s").is_err(),
            "below the 60s minimum"
        );
        assert!(parse_refresh_interval("15").is_err(), "missing suffix");
        assert!(parse_refresh_interval("xm").is_err());
    }

    #[test]
    fn slug_upper_maps_dashes_and_case() {
        assert_eq!(slug_upper("petverse"), "PETVERSE");
        assert_eq!(slug_upper("my-shop-2"), "MY_SHOP_2");
    }
}
