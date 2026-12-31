//! Integration tests for the per-tenant public module (health + feedback).

use std::path::Path;
use std::sync::Arc;

use actix_web::{App, http::StatusCode, test, web};
use data::{TenantDataConfig, TenantRuntime};
use library_restapi::{AppState, Configure};

fn runtime() -> Arc<TenantRuntime> {
    Arc::new(TenantRuntime::new(
        TenantDataConfig::new(
            "petverse",
            2,
            "Lazy Cat Petverse",
            std::path::PathBuf::from("/tmp/lazycat-test"),
        ),
        None,
        Default::default(),
        vec![],
    ))
}

fn ready_snapshot(version: &str) -> Arc<data::Snapshot> {
    Arc::new(data::Snapshot::new(
        version.to_string(),
        chrono::Utc::now(),
        vec![],
        vec![],
        vec![],
        catalog::SiteInfo {
            copyright: String::new(),
            announcement: String::new(),
        },
    ))
}

fn configure_for(rt: Arc<TenantRuntime>, dir: &Path) -> Configure {
    cmds::api::tenant_module("petverse", rt, dir.to_path_buf(), true, None).configure()
}

macro_rules! make_app {
    ($rt:expr, $dir:expr) => {{
        let configure = configure_for($rt, $dir);
        test::init_service(
            App::new()
                .app_data(web::Data::new(AppState::stateless()))
                .configure(move |cfg| configure(cfg)),
        )
        .await
    }};
}

#[actix_web::test]
async fn health_not_ready_is_503_with_retry_after() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = make_app!(runtime(), dir.path());

    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/health")
        .to_request();
    let resp = test::call_service(&app, req).await;

    assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        resp.headers()
            .get("retry-after")
            .expect("retry-after header"),
        "5"
    );
}

#[actix_web::test]
async fn health_ready_is_200_with_data_version() {
    let dir = tempfile::tempdir().expect("tempdir");
    let rt = runtime();
    rt.publish(ready_snapshot("2026-12-10-v3"));

    let app = make_app!(rt, dir.path());

    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/health")
        .to_request();
    let resp = test::call_service(&app, req).await;

    assert_eq!(resp.status(), StatusCode::OK);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(body["status"], "ok");
    assert_eq!(body["data_version"], "2026-12-10-v3");
}

#[actix_web::test]
async fn unknown_slug_has_no_route() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = make_app!(runtime(), dir.path());

    let req = test::TestRequest::get()
        .uri("/api/nope/v1/health")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

#[actix_web::test]
async fn feedback_valid_is_202_and_writes_jsonl() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = make_app!(runtime(), dir.path());

    let req = test::TestRequest::post()
        .uri("/api/petverse/v1/feedback")
        .set_json(serde_json::json!({
            "message": "sản phẩm tốt",
            "product_name": "Royal Canin"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;

    assert_eq!(resp.status(), StatusCode::ACCEPTED);
    let text = std::fs::read_to_string(dir.path().join("feedback/petverse.jsonl")).expect("jsonl");
    assert_eq!(text.lines().count(), 1);
    let value: serde_json::Value = serde_json::from_str(&text).expect("json line");
    assert_eq!(value["slug"], "petverse");
    assert_eq!(value["message"], "sản phẩm tốt");
}

fn product(id: &str, needs: &[&str]) -> catalog::Product {
    catalog::Product {
        id: id.into(),
        name: format!("Food {id}"),
        image_url: "/images/x.svg".into(),
        price: "~ 100.000đ".into(),
        brand: "royal-canin".into(),
        product_type: catalog::ProductType::Dry,
        life_stage: catalog::LifeStage::Adult,
        species: catalog::Species::Cat,
        health_needs: needs.iter().map(|s| s.to_string()).collect(),
        protein_pct: Some(30.0),
        carb_pct: Some(20.0),
        nutrition: Some(catalog::NutritionProfile {
            protein: 30.0,
            fat: 15.0,
            fiber: 5.0,
            moisture: 10.0,
            calcium: 1.0,
            phosphorus: 1.0,
            carb: 20.0,
        }),
        description: "mô tả chi tiết".into(),
        ingredients: "thịt gà, gạo".into(),
        highlights: vec!["tăng cân".into()],
        warnings: vec!["bảo quản khô".into()],
    }
}

fn runtime_with_data() -> Arc<TenantRuntime> {
    let rt = runtime();
    let snap = data::Snapshot::new(
        "2026-12-10-v3".into(),
        chrono::Utc::now(),
        vec![product("prod_001", &["kidney"]), product("prod_002", &[])],
        vec![catalog::FilterCategory {
            category: "health_need".into(),
            title: Some("Sức khỏe".into()),
            param: None,
            control: None,
            options: vec![catalog::FilterOption {
                label: "Thận".into(),
                value: "kidney".into(),
                image_url: None,
                min: None,
                max: None,
                bg: None,
                fg: None,
            }],
        }],
        vec![],
        catalog::SiteInfo {
            copyright: "© test".into(),
            announcement: "n".into(),
        },
    );
    rt.publish(Arc::new(snap));
    rt
}

#[actix_web::test]
async fn products_filters_compare_and_version_headers() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = make_app!(runtime_with_data(), dir.path());

    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/products?health_need=kidney")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get("x-data-version")
            .expect("version header"),
        "2026-12-10-v3"
    );
    assert_eq!(
        resp.headers().get("cache-control").expect("cache header"),
        "no-store"
    );
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(body["total"], 1);
    assert_eq!(body["items"][0]["id"], "prod_001");
    assert!(
        body["items"][0].get("description").is_none(),
        "list omits detail"
    );

    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/products?limit=99")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/filters")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(body["categories"][0]["category"], "health_need");

    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/compare?ids=prod_002,prod_001")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(body[0]["id"], "prod_002", "request order preserved");
    assert_eq!(body[1]["id"], "prod_001");

    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/compare?ids=a,a")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[actix_web::test]
async fn product_detail_full_shape_and_404() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = make_app!(runtime_with_data(), dir.path());

    // Detail carries description + the three detail-only fields.
    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/product?id=prod_001")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get("x-data-version")
            .expect("version header"),
        "2026-12-10-v3"
    );
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(body["id"], "prod_001");
    assert_eq!(body["description"], "mô tả chi tiết");
    assert_eq!(body["ingredients"], "thịt gà, gạo");
    assert_eq!(body["highlights"][0], "tăng cân");
    assert_eq!(body["warnings"][0], "bảo quản khô");

    // Unknown id → 404 (not 500/empty).
    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/product?id=nope")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);

    // Missing id → 400 at parse; empty id → 422 from check().
    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/product")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/product?id=")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // Compare also carries the detail fields (docs/08 §3.5).
    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/compare?ids=prod_001")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(body[0]["ingredients"], "thịt gà, gạo");
    assert_eq!(body[0]["highlights"][0], "tăng cân");
}

#[actix_web::test]
async fn search_ranked_filtered_and_validated() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = make_app!(runtime_with_data(), dir.path());

    // Both fixture products are named "Food prod_00X" by the `product()`
    // helper (brand royal-canin); q=prod matches both via name.
    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/search?q=prod")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get("x-data-version")
            .expect("version header"),
        "2026-12-10-v3"
    );
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(body["total"], 2);
    assert!(body["items"][0]["score"].is_number());
    assert!(
        body["items"][0].get("description").is_none(),
        "search list omits detail"
    );

    // health_need facet narrows to prod_001.
    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/search?q=prod&health_need=kidney")
        .to_request();
    let resp = test::call_service(&app, req).await;
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(body["total"], 1);
    assert_eq!(body["items"][0]["id"], "prod_001");

    // No match → 200 empty (never 404).
    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/search?q=zzzznotfound")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(body["total"], 0);

    // q validation: empty → 422; limit → 422.
    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/search?q=")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/search?q=prod&limit=99")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[actix_web::test]
async fn etag_304_and_stale_200() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = make_app!(runtime_with_data(), dir.path());

    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/products")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let etag = resp
        .headers()
        .get("etag")
        .expect("etag header")
        .to_str()
        .unwrap()
        .to_string();

    // Matching If-None-Match → 304 with no body.
    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/products")
        .insert_header(("if-none-match", etag.as_str()))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::NOT_MODIFIED);
    assert!(test::read_body(resp).await.is_empty());

    // Weak validator form also matches.
    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/products")
        .insert_header(("if-none-match", format!("W/{etag}")))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::NOT_MODIFIED);

    // Stale tag → full 200 again.
    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/products")
        .insert_header(("if-none-match", "\"stale-version\""))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(!test::read_body(resp).await.is_empty());

    // Health ready carries X-Data-Version too (M2.2 step 3).
    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/health")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get("x-data-version")
            .expect("health version header"),
        "2026-12-10-v3"
    );
}

#[actix_web::test]
async fn graphql_endpoint_and_not_ready_503() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = make_app!(runtime_with_data(), dir.path());

    let req = test::TestRequest::post()
        .uri("/api/petverse/v1/graphql")
        .set_json(serde_json::json!({
            "query": "{ siteInfo { copyright } products(limit: 1) { total } }"
        }))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp.headers().get("x-data-version").is_some());
    assert_eq!(
        resp.headers()
            .get("x-api-version")
            .expect("x-api-version header")
            .to_str()
            .unwrap(),
        cmds::api::version::V1
    );
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert_eq!(body["data"]["siteInfo"]["copyright"], "© test");
    assert_eq!(body["data"]["products"]["total"], 2);

    // NotReady → 503 for GraphQL too.
    let app2 = make_app!(runtime(), dir.path());
    let req = test::TestRequest::post()
        .uri("/api/petverse/v1/graphql")
        .set_json(serde_json::json!({ "query": "{ siteInfo { copyright } }" }))
        .to_request();
    let resp = test::call_service(&app2, req).await;
    assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[actix_web::test]
async fn webhook_signature_and_replay_guards() {
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    type H = Hmac<Sha256>;

    // SAFETY: only this test reads/writes this key; tests run in one process
    // but no other test uses REFRESH_SECRET_PETVERSE.
    unsafe { std::env::set_var("REFRESH_SECRET_PETVERSE", "test-secret") };
    let dir = tempfile::tempdir().expect("tempdir");
    let rt = runtime_with_data();
    let goods = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../data/tests/fixtures/sheets/good");
    let source: Arc<dyn data::Source> = Arc::new(data::CsvSource::new(goods));
    let cfg = data::DataConfig::with_data_dir(dir.path().to_path_buf());
    let configure = cmds::api::webhook_configure("petverse".into(), rt, source, cfg);
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(AppState::stateless()))
            .configure(move |c| configure(c)),
    )
    .await;

    let body = br#"{"ping":1}"#;
    let sign = |secret: &str, ts: i64| {
        let mut mac = H::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(body);
        let _ = ts;
        format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
    };
    let now = chrono::Utc::now().timestamp();

    // Valid signature → 202.
    let req = test::TestRequest::post()
        .uri("/api/webhook/petverse")
        .insert_header(("x-signature", sign("test-secret", now)))
        .insert_header(("x-timestamp", now.to_string()))
        .set_payload(body.to_vec())
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::ACCEPTED);

    // Wrong secret → 401.
    let req = test::TestRequest::post()
        .uri("/api/webhook/petverse")
        .insert_header(("x-signature", sign("wrong", now)))
        .insert_header(("x-timestamp", now.to_string()))
        .set_payload(body.to_vec())
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // Stale timestamp → 401 even with valid signature.
    let req = test::TestRequest::post()
        .uri("/api/webhook/petverse")
        .insert_header(("x-signature", sign("test-secret", now - 1000)))
        .insert_header(("x-timestamp", (now - 1000).to_string()))
        .set_payload(body.to_vec())
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    // SAFETY: see set_var above.
    unsafe { std::env::remove_var("REFRESH_SECRET_PETVERSE") };
}

#[actix_web::test]
async fn feedback_blank_message_is_422() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = make_app!(runtime(), dir.path());

    let req = test::TestRequest::post()
        .uri("/api/petverse/v1/feedback")
        .set_json(serde_json::json!({ "message": "   " }))
        .to_request();
    let resp = test::call_service(&app, req).await;

    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(!dir.path().join("feedback/petverse.jsonl").exists());
}

/// Versioning guard (`docs/architecture.md §4`): every tenant route must
/// live under `/api/<slug>/<version>/…` with a supported version — a new
/// route registered outside the shape fails here instead of shipping.
#[actix_web::test]
async fn every_tenant_route_is_versioned() {
    let module = cmds::api::tenant_module(
        "petverse",
        runtime(),
        std::path::PathBuf::from("/tmp/lazycat-test"),
        true,
        None,
    );
    assert!(!module.routes.is_empty());
    for route in &module.routes {
        let supported = cmds::api::version::SUPPORTED_VERSIONS
            .iter()
            .any(|v| route.path.starts_with(&format!("/api/petverse/{v}/")));
        assert!(
            supported,
            "route not under a supported version: {} {}",
            route.method, route.path
        );
    }
}

#[actix_web::test]
async fn unknown_version_has_no_route() {
    let module = cmds::api::tenant_module(
        "petverse",
        runtime(),
        std::path::PathBuf::from("/tmp/lazycat-test"),
        true,
        None,
    );
    assert!(
        module
            .routes
            .iter()
            .all(|r| !r.path.starts_with("/api/petverse/v99/"))
    );
    assert!(cmds::api::version::SUPPORTED_VERSIONS.contains(&cmds::api::version::V1));
}

fn ingest_headers(secret: &str, body: &[u8]) -> (String, String) {
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    type H = Hmac<Sha256>;
    let mut mac = H::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body);
    let sig = format!("sha256={}", hex::encode(mac.finalize().into_bytes()));
    let ts = chrono::Utc::now().timestamp();
    (sig, ts.to_string())
}

/// Full chunked-ingest flow against the memory store (`docs/08 §3.8`):
/// create → append chunks → validate → publish → health reflects it.
#[actix_web::test]
async fn ingest_happy_path_publishes_and_health_shows_ingest() {
    // SAFETY: only this test uses INGEST_SECRET_PETVERSE (distinct key from
    // the webhook test's REFRESH_SECRET_PETVERSE).
    unsafe { std::env::set_var("INGEST_SECRET_PETVERSE", "ingest-secret") };
    let dir = tempfile::tempdir().expect("tempdir");
    let rt = runtime();
    let store: Arc<dyn data::CatalogStore> = Arc::new(data::MemoryCatalogStore::new());
    let cfg = data::DataConfig::with_data_dir(dir.path().to_path_buf());
    let ingest = cmds::api::ingest_configure("petverse".into(), rt.clone(), store, cfg);
    let tenant =
        cmds::api::tenant_module("petverse", rt, dir.path().to_path_buf(), true, None).configure();
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(AppState::stateless()))
            .configure(move |c| tenant(c))
            .configure(move |c| ingest(c)),
    )
    .await;

    // Open batch.
    let body = serde_json::json!({ "source_label": "test-script" }).to_string();
    let (sig, ts) = ingest_headers("ingest-secret", body.as_bytes());
    let req = test::TestRequest::post()
        .uri("/api/petverse/v1/ingest/batches")
        .insert_header(("x-signature", sig))
        .insert_header(("x-timestamp", ts))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::CREATED);
    let created: serde_json::Value = test::read_body_json(resp).await;
    let batch_id = created["batch_id"].as_str().expect("batch_id").to_string();

    // Push products + site chunks.
    for (tab, payload) in [
        (
            "products",
            serde_json::json!({
                "chunk": 0,
                "values": [
                    ["id", "name", "product_type", "life_stage", "price", "protein", "moisture", "carb"],
                    ["p1", "Cat Food", "dry", "adult", "~ 100.000đ", "30", "10", "20"]
                ]
            }),
        ),
        (
            "site",
            serde_json::json!({
                "chunk": 0,
                "values": [["key", "value"], ["copyright", "© test"]]
            }),
        ),
    ] {
        let body = payload.to_string();
        let (sig, ts) = ingest_headers("ingest-secret", body.as_bytes());
        let req = test::TestRequest::put()
            .uri(&format!(
                "/api/petverse/v1/ingest/batches/{batch_id}/tabs/{tab}"
            ))
            .insert_header(("x-signature", sig))
            .insert_header(("x-timestamp", ts))
            .set_payload(body)
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), StatusCode::OK, "append {tab}");
    }

    // Validate → publish.
    for action in ["validate", "publish"] {
        let (sig, ts) = ingest_headers("ingest-secret", b"");
        let req = test::TestRequest::post()
            .uri(&format!(
                "/api/petverse/v1/ingest/batches/{batch_id}/{action}"
            ))
            .insert_header(("x-signature", sig))
            .insert_header(("x-timestamp", ts))
            .set_payload(Vec::<u8>::new())
            .to_request();
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), StatusCode::OK, "{action}");
        if action == "publish" {
            let published: serde_json::Value = test::read_body_json(resp).await;
            let version = published["data_version"].as_str().expect("data_version");
            assert_eq!(version.len(), 64, "pure SHA-256 hex content hash");
        }
    }

    // Health reflects the ingest.
    let req = test::TestRequest::get()
        .uri("/api/petverse/v1/health")
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body: serde_json::Value = test::read_body_json(resp).await;
    assert!(body["last_ingest_at"].is_string(), "health: {body}");
    assert_eq!(body["data_version"].as_str().unwrap().len(), 64);

    // Second batch: duplicate product id → critical reject at publish (422),
    // abort still 204. (Same test: the ingest secret is process-global, so
    // the two ingest scenarios must not run as parallel tests.)
    let (sig, ts) = ingest_headers("ingest-secret", b"");
    let req = test::TestRequest::post()
        .uri("/api/petverse/v1/ingest/batches")
        .insert_header(("x-signature", sig))
        .insert_header(("x-timestamp", ts))
        .set_payload(Vec::<u8>::new())
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::CREATED);
    let created: serde_json::Value = test::read_body_json(resp).await;
    let batch_id = created["batch_id"].as_str().expect("batch_id").to_string();

    // Duplicate product id → critical reject at publish.
    let body = serde_json::json!({
        "chunk": 0,
        "values": [
            ["id", "name", "product_type", "life_stage"],
            ["p1", "A", "dry", "adult"],
            ["p1", "B", "dry", "adult"]
        ]
    })
    .to_string();
    let (sig, ts) = ingest_headers("ingest-secret", body.as_bytes());
    let req = test::TestRequest::put()
        .uri(&format!(
            "/api/petverse/v1/ingest/batches/{batch_id}/tabs/products"
        ))
        .insert_header(("x-signature", sig))
        .insert_header(("x-timestamp", ts))
        .set_payload(body)
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::OK);

    let (sig, ts) = ingest_headers("ingest-secret", b"");
    let req = test::TestRequest::post()
        .uri(&format!(
            "/api/petverse/v1/ingest/batches/{batch_id}/publish"
        ))
        .insert_header(("x-signature", sig))
        .insert_header(("x-timestamp", ts))
        .set_payload(Vec::<u8>::new())
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // Abort cleans up; second abort still 204 (idempotent).
    let (sig, ts) = ingest_headers("ingest-secret", b"");
    let req = test::TestRequest::delete()
        .uri(&format!("/api/petverse/v1/ingest/batches/{batch_id}"))
        .insert_header(("x-signature", sig))
        .insert_header(("x-timestamp", ts))
        .to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), StatusCode::NO_CONTENT);

    // SAFETY: see set_var above.
    unsafe { std::env::remove_var("INGEST_SECRET_PETVERSE") };
}
