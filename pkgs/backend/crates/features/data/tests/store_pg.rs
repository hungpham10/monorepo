//! Postgres integration test for [`data::PgCatalogStore`].
//!
//! Skips cleanly when `DATABASE_URL` is unset (same pattern as
//! `token_pg.rs`) or when the catalog tables from
//! `sql/postgres/06-create-search-storage.sql` are not applied yet.

use std::time::Duration;

use catalog::{LifeStage, Product, ProductType, Species};
use data::{CatalogStore, PgCatalogStore, Snapshot};

fn sample_snapshot(version: &str) -> Snapshot {
    Snapshot::new(
        version.to_string(),
        chrono::Utc::now(),
        vec![Product {
            id: "pg_p1".into(),
            name: "Cat Food".into(),
            image_url: String::new(),
            price: "~ 100.000đ".into(),
            brand: "LazyCat".into(),
            product_type: ProductType::Dry,
            life_stage: LifeStage::Adult,
            species: Species::Cat,
            health_needs: vec!["digestive".into()],
            protein_pct: Some(30.0),
            carb_pct: Some(20.0),
            nutrition: None,
            description: String::new(),
            ingredients: String::new(),
            highlights: Vec::new(),
            warnings: Vec::new(),
        }],
        vec![],
        vec![catalog::NavigationItem {
            label: "Trang chủ".into(),
            url: "/".into(),
        }],
        catalog::SiteInfo {
            copyright: "© pg-test".into(),
            announcement: String::new(),
        },
    )
}

#[tokio::test]
async fn pg_store_full_lifecycle() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL not set, skipping integration test");
        return;
    };
    let store = match PgCatalogStore::connect(&url).await {
        Ok(s) => s,
        Err(e) => {
            eprintln!("connect failed ({e}), skipping integration test");
            return;
        }
    };
    // Tables not applied → skip rather than fail (fresh dev databases).
    let tenant_id: i64 = 999_001;
    let handle = match store
        .create_batch(tenant_id, "pg-test", Duration::from_secs(3600))
        .await
    {
        Ok(h) => h,
        Err(e) => {
            eprintln!("staging tables unavailable ({e}), skipping integration test");
            return;
        }
    };
    let token = handle.batch_token;

    let n = store
        .append_chunk(
            &token,
            "products",
            0,
            vec![
                vec!["id".into(), "name".into()],
                vec!["pg_p1".into(), "Cat Food".into()],
            ],
        )
        .await
        .unwrap();
    assert_eq!(n, 1);

    // Idempotent retry.
    let n2 = store
        .append_chunk(
            &token,
            "products",
            0,
            vec![
                vec!["id".into(), "name".into()],
                vec!["pg_p1".into(), "Cat Food".into()],
            ],
        )
        .await
        .unwrap();
    assert_eq!(n2, 1);

    let raw = store.load_batch(&token).await.unwrap();
    assert_eq!(raw.products.len(), 1);
    assert_eq!(raw.products[0]["name"], "Cat Food");

    store.mark_validated(&token).await.unwrap();

    let snap = sample_snapshot(&format!("pgtest-{}-v1", std::process::id()));
    let outcome = store.publish_batch(tenant_id, &token, &snap).await.unwrap();
    assert!(outcome.version_id > 0);

    let active = store.load_active(tenant_id).await.unwrap().expect("active");
    assert_eq!(active.data_version, outcome.data_version);
    assert_eq!(active.products.len(), 1);
    assert_eq!(active.products[0].id, "pg_p1");
    assert_eq!(active.navigation.len(), 1);
    assert_eq!(active.site_info.copyright, "© pg-test");

    // Re-publish same content → same version id (content-hash idempotent).
    let handle2 = store
        .create_batch(tenant_id, "pg-test", Duration::from_secs(3600))
        .await
        .unwrap();
    let outcome2 = store
        .publish_batch(tenant_id, &handle2.batch_token, &snap)
        .await
        .unwrap();
    assert_eq!(outcome2.version_id, outcome.version_id);

    // Abort unknown batch is a no-op false.
    assert!(!store.abort_batch("never-existed").await.unwrap());
}
