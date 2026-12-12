use std::path::PathBuf;

use data::{CsvSource, Source, TenantDataConfig, TenantRuntime};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/sheets")
        .join(name)
}

fn runtime_in(dir: &std::path::Path) -> TenantRuntime {
    TenantRuntime::new(
        TenantDataConfig::new("petverse", 2, "Lazy Cat", dir.to_path_buf()),
        None,
        Default::default(),
        vec![],
    )
}

#[tokio::test]
async fn good_csv_publishes_with_nutrition_override() {
    let dir = std::env::temp_dir().join(format!("lc-pipe-good-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rt = runtime_in(&dir);
    let source = CsvSource::new(fixture("good"));
    let snap = data::refresh_with_guard(&rt, &source)
        .await
        .expect("refresh");
    assert_eq!(snap.products.len(), 2);
    let p2 = snap.get("prod_002").expect("p2");
    // nutrition tab overrides inline (protein 8 → 9).
    assert_eq!(p2.nutrition.map(|n| n.protein), Some(9.0));
    // Dry matter from inline moisture 10: 30 / 90 * 100.
    let p1 = snap.get("prod_001").expect("p1");
    assert!((p1.protein_pct.unwrap() - 33.3333).abs() < 0.01);
    assert_eq!(snap.site_info.copyright, "© 2026 LazyCatPetverse");
    let report: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("report.json")).unwrap()).unwrap();
    assert_eq!(report["ok"], true);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn bad_csv_fails_all_or_nothing() {
    let dir = std::env::temp_dir().join(format!("lc-pipe-bad-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rt = runtime_in(&dir);
    let source = CsvSource::new(fixture("bad"));
    assert!(data::refresh_with_guard(&rt, &source).await.is_err());
    assert!(rt.snapshot().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn partial_filters_publish_stale() {
    let dir = std::env::temp_dir().join(format!("lc-pipe-partial-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rt = runtime_in(&dir);
    let source = CsvSource::new(fixture("partial"));
    let snap = data::refresh_with_guard(&rt, &source)
        .await
        .expect("publishes");
    assert_eq!(snap.products.len(), 2);
    assert!(
        snap.filters.is_empty(),
        "broken filters keep previous (empty) values"
    );
    let report: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("report.json")).unwrap()).unwrap();
    assert_eq!(report["sheets"]["filters"]["stale"], true);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn csv_fetch_reads_tabs() {
    let source = CsvSource::new(fixture("good"));
    let raw = source.fetch().await.expect("fetch");
    assert_eq!(raw.products.len(), 2);
    assert_eq!(raw.site.len(), 2);
}
