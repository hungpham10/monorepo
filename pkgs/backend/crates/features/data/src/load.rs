//! Bundle loading: read `BUNDLE_FILE`, validate with the `bundle` crate, and
//! build one [`TenantRuntime`] per slug.

use std::sync::Arc;

use bundle::Bundle;

use crate::config::DataConfig;
use crate::tenant::TenantRuntime;

#[derive(Debug, thiserror::Error)]
pub enum DataError {
    #[error("read bundle {path}: {source}")]
    Read {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("parse bundle {path}: {source}")]
    Parse {
        path: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("invalid bundle: {0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, DataError>;

/// Read + parse + validate the bundle at `path`. Validation reuses
/// `bundle::validate` so the loader and exporter agree on every invariant.
pub fn load_bundle(path: &str) -> Result<Bundle> {
    let text = std::fs::read_to_string(path).map_err(|source| DataError::Read {
        path: path.to_string(),
        source,
    })?;
    let bundle: Bundle = serde_json::from_str(&text).map_err(|source| DataError::Parse {
        path: path.to_string(),
        source,
    })?;
    bundle::validate(&bundle).map_err(|errors| {
        DataError::Invalid(
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; "),
        )
    })?;
    Ok(bundle)
}

/// One `TenantRuntime` (status `NotReady`) per tenant in the bundle, with
/// its per-tenant [`crate::config::TenantDataConfig`] derived from `cfg`.
pub fn runtimes_from_bundle(bundle: &Bundle, cfg: &DataConfig) -> Vec<Arc<TenantRuntime>> {
    bundle
        .tenants
        .iter()
        .map(|(slug, tenant)| {
            Arc::new(TenantRuntime::from_bundle(
                cfg.tenant_config(slug, tenant.tenant_id, &tenant.brand),
                tenant,
                tenant.ui.clone().map(Arc::new),
                tenant.theme.tokens.clone(),
                tenant.files.clone(),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../models/bundle/tests/fixtures/bundle.json")
    }

    #[test]
    fn loads_rust_fixture_and_builds_runtimes() {
        let bundle = load_bundle(fixture_path().to_str().expect("utf8 path")).expect("load");
        assert_eq!(bundle.version, 3);

        let cfg = DataConfig::with_data_dir(PathBuf::from("/tmp/lazycat-test"));
        let runtimes = runtimes_from_bundle(&bundle, &cfg);
        assert_eq!(
            runtimes.len(),
            bundle.tenants.len(),
            "one runtime per tenant in the fixture"
        );
        let petverse = runtimes
            .iter()
            .find(|runtime| runtime.slug == "petverse")
            .expect("petverse runtime");
        assert_eq!(petverse.tenant_id, 2);
        assert_eq!(petverse.brand, "Lazy Cat Petverse");
        assert_eq!(petverse.status(), crate::tenant::TenantStatus::NotReady);
    }

    #[test]
    fn missing_file_and_invalid_content_are_errors() {
        assert!(matches!(
            load_bundle("/nonexistent/bundle.json"),
            Err(DataError::Read { .. })
        ));

        let dir = std::env::temp_dir().join(format!("lazycat-data-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let bad = dir.join("bundle.json");
        std::fs::write(
            &bad,
            r#"{"version":0,"generated_at":"x","hosts":{},"tenants":{}}"#,
        )
        .expect("write bad bundle");

        let result = load_bundle(bad.to_str().expect("utf8 path"));
        assert!(
            matches!(result, Err(DataError::Invalid(_))),
            "version 0 must fail validation: {result:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
