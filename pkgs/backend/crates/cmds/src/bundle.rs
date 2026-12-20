//! `backend bundle generate` — write `BUNDLE_FILE` from Postgres.
//!
//! Manual/on-demand equivalent of the first-start generation `backend server`
//! performs in [`data::bundle_generate::ensure_bundle`]. Prints one line to
//! stdout for log grepping and exits non-zero (writing nothing) when the
//! database is unreachable.

use std::path::PathBuf;

use data::bundle_generate::{build_bundle, write_bundle};

pub async fn run(out: Option<&PathBuf>) -> Result<(), String> {
    let database_url = std::env::var("DATABASE_URL")
        .or_else(|_| std::env::var("DB_DSN"))
        .map_err(|_| "DATABASE_URL (or DB_DSN) must be set".to_string())?;

    let path = out
        .cloned()
        .or_else(|| {
            std::env::var("BUNDLE_FILE")
                .ok()
                .filter(|v| !v.trim().is_empty())
                .map(PathBuf::from)
        })
        .unwrap_or_else(|| PathBuf::from("/var/lib/lazycat/bundle.json"));

    let bundle = build_bundle(&database_url)
        .await
        .map_err(|e| format!("read tenants from database: {e}"))?;

    write_bundle(&bundle, &path)
        .await
        .map_err(|e| format!("write {}: {e}", path.display()))?;

    println!(
        "bundle generated: {} tenant(s), {} host(s) -> {}",
        bundle.tenants.len(),
        bundle.hosts.len(),
        path.display()
    );
    Ok(())
}
