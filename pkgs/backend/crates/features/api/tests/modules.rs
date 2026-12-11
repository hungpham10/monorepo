//! Integration tests for the per-tenant public module (health + feedback).

use std::path::Path;
use std::sync::Arc;

use actix_web::{App, http::StatusCode, test, web};
use data::{TenantDataConfig, TenantRuntime};
use library_restapi::{AppState, Configure};

fn runtime() -> Arc<TenantRuntime> {
    Arc::new(TenantRuntime::new(TenantDataConfig::new(
        "petverse",
        2,
        "Lazy Cat Petverse",
        std::path::PathBuf::from("/tmp/lazycat-test"),
    )))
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
    api::tenant_module("petverse", rt, dir.to_path_buf()).configure()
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
    let text =
        std::fs::read_to_string(dir.path().join("feedback/petverse.jsonl")).expect("jsonl");
    assert_eq!(text.lines().count(), 1);
    let value: serde_json::Value = serde_json::from_str(&text).expect("json line");
    assert_eq!(value["slug"], "petverse");
    assert_eq!(value["message"], "sản phẩm tốt");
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
