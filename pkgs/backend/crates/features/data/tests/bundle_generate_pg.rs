//! Integration test for `backend bundle generate` against a real Postgres.
//!
//! Skips cleanly when `DATABASE_URL` is unset or the schema is not applied,
//! matching the pattern of the other `store_pg` tests.

use std::time::Duration;

use data::bundle_generate::{build_bundle, write_bundle};

fn database_url() -> Option<String> {
    std::env::var("DATABASE_URL")
        .ok()
        .filter(|v| !v.trim().is_empty())
}

/// True when `sys_tenant` exists and the dev seed is present.
async fn schema_and_seed_ready(url: &str) -> bool {
    let Ok(db) = sea_orm::Database::connect(url).await else {
        return false;
    };
    use sea_orm::ConnectionTrait;
    let rows = db
        .query_all(sea_orm::Statement::from_sql_and_values(
            db.get_database_backend(),
            "SELECT host FROM sys_tenant WHERE host IN ('localhost', 'petverse.vn') LIMIT 2",
            vec![],
        ))
        .await;
    matches!(rows, Ok(rows) if rows.len() == 2)
}

#[tokio::test]
async fn generate_groups_hosts_by_slug_from_database() {
    let Some(url) = database_url() else {
        eprintln!("DATABASE_URL not set, skipping integration test");
        return;
    };

    if !tokio::time::timeout(Duration::from_secs(5), schema_and_seed_ready(&url))
        .await
        .unwrap_or(false)
    {
        eprintln!("sys_tenant seed not applied, skipping integration test");
        return;
    }

    let bundle = build_bundle(&url)
        .await
        .expect("build bundle from database");

    // The exporter only includes active tenants: dev seed maps localhost to
    // `petverse` and platform.internal to `platform` (petverse.vn is inactive).
    assert_eq!(
        bundle.hosts.get("localhost").map(String::as_str),
        Some("petverse")
    );
    assert!(
        !bundle.hosts.contains_key("petverse.vn"),
        "inactive tenant host must not be exported"
    );
    assert_eq!(
        bundle.hosts.get("platform.internal").map(String::as_str),
        Some("platform")
    );
    assert!(!bundle.tenants.contains_key("petverse.vn"));

    // Hosts must group under slugs that exist in `tenants`.
    for slug in bundle.hosts.values() {
        assert!(
            bundle.tenants.contains_key(slug),
            "host points to missing slug {slug}"
        );
    }

    let tmp = std::env::temp_dir().join(format!("bundle-generate-{}.json", std::process::id()));
    write_bundle(&bundle, &tmp).await.expect("write bundle");

    // The written file must be loadable by the same loader the backend uses.
    let loaded = data::load_bundle(tmp.to_str().unwrap()).expect("reload written bundle");
    assert_eq!(
        loaded.hosts.get("localhost").map(String::as_str),
        Some("petverse")
    );
    let _ = std::fs::remove_file(&tmp);
}
