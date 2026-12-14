//! Catalog ingest (`POST /api/<slug>/v1/ingest/…`, `docs/08 §3.8`).
//!
//! The DB is the source of truth: Google Sheet is only a staging view and
//! a producer script (AppSheet/Apps Script) pushes values grids here.
//! Chunked staging protocol:
//!
//! 1. `POST batches` — open a batch → `{batch_id, expires_at}`
//! 2. `PUT batches/{id}/tabs/{tab}` — one values-grid chunk per call
//!    (`{chunk, values}`, header row first, repeated in every chunk)
//! 3. `POST batches/{id}/validate` — Rust-side normalize report (no publish)
//! 4. `POST batches/{id}/publish` — validate + persist + flip active
//! 5. `DELETE batches/{id}` — abort
//!
//! Raw Actix resource like the webhook: HMAC needs the raw body and the
//! signature headers, which the restapi dispatcher never exposes.
//! Auth: `X-Signature: sha256=<hex>` + `X-Timestamp` over the raw body
//! with `INGEST_SECRET_<SLUG>` (falling back to `REFRESH_SECRET_<SLUG>`),
//! `_NEXT` rotation candidates included, skew > 300 s → 401.

use std::sync::Arc;
use std::time::Duration;

use actix_web::{HttpRequest, HttpResponse, web};
use chrono::Utc;
use serde::Deserialize;

use data::report::{RefreshReport, SheetReport, write_report};
use data::store::{CatalogStore, StoreError};
use library_restapi::Configure;

use crate::api::hmac::verify_signature;
use crate::api::version::{V1, tenant_path};

/// Staging batch lifetime (a full push must finish within the hour;
/// expired batches are GC'd on the next create for that tenant).
const BATCH_TTL: Duration = Duration::from_secs(3600);
/// Max single request body (nginx `client_max_body_size 16m` mirrors it).
const MAX_BODY: usize = 16 << 20;

#[derive(Clone)]
struct IngestState {
    slug: String,
    runtime: Arc<data::TenantRuntime>,
    store: Arc<dyn CatalogStore>,
    cfg: data::DataConfig,
}

fn json_error(status: u16, message: &str) -> HttpResponse {
    HttpResponse::build(actix_web::http::StatusCode::from_u16(status).unwrap())
        .content_type("application/json")
        .body(serde_json::json!({ "error": message }).to_string())
}

fn json_response(status: u16, value: serde_json::Value) -> HttpResponse {
    HttpResponse::build(actix_web::http::StatusCode::from_u16(status).unwrap())
        .content_type("application/json")
        .body(value.to_string())
}

fn store_error(e: &StoreError) -> HttpResponse {
    match e {
        StoreError::BatchNotFound => json_error(404, "batch not found or expired"),
        StoreError::UnknownTab(tab) => json_error(400, &format!("unknown tab {tab}")),
        StoreError::EmptyChunk { tab } => json_error(400, &format!("empty chunk for tab {tab}")),
        StoreError::DuplicateChunk { tab, chunk_idx } => {
            json_error(409, &format!("duplicate chunk {chunk_idx} for tab {tab}"))
        }
        StoreError::HeaderMismatch { tab } => {
            json_error(400, &format!("header mismatch for tab {tab}"))
        }
        StoreError::Db(_) | StoreError::Corrupt(_) => json_error(500, "catalog store unavailable"),
    }
}

/// Ingest secret candidates (primary, rotation, shared refresh secret).
#[allow(clippy::result_large_err)]
fn authorize(req: &HttpRequest, state: &IngestState, body: &[u8]) -> Result<(), HttpResponse> {
    let slug = &state.slug;
    let mut candidates: Vec<String> = Vec::new();
    for s in [
        state.cfg.ingest_secret(slug),
        state.cfg.ingest_secret_next(slug),
        state.cfg.refresh_secret(slug),
        state.cfg.refresh_secret_next(slug),
    ]
    .into_iter()
    .flatten()
    {
        candidates.push(s);
    }
    if candidates.is_empty() {
        return Err(json_error(503, "ingest not configured for tenant"));
    }

    let ts_raw = req
        .headers()
        .get("x-timestamp")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let Ok(ts) = ts_raw.trim().parse::<i64>() else {
        return Err(json_error(401, "invalid timestamp"));
    };
    if (Utc::now().timestamp() - ts).abs() > 300 {
        return Err(json_error(401, "stale timestamp"));
    }

    let signature = req
        .headers()
        .get("x-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !verify_signature(&candidates, body, signature) {
        return Err(json_error(401, "invalid signature"));
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
struct CreateBody {
    #[serde(default)]
    source_label: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AppendBody {
    chunk: i32,
    values: Vec<Vec<String>>,
}

fn report_json(normalized: &data::normalize::Normalized, ok: bool) -> serde_json::Value {
    serde_json::json!({
        "ok": ok,
        "counts": normalized.counts,
        "errors": normalized.errors,
        "stale": normalized.stale,
    })
}

fn sheets_with_stale(
    normalized: &data::normalize::Normalized,
) -> std::collections::BTreeMap<String, SheetReport> {
    let mut sheets = normalized.counts.clone();
    for name in &normalized.stale {
        if let Some(s) = sheets.get_mut(*name) {
            s.stale = true;
        }
    }
    sheets
}

fn critical_rejected(normalized: &data::normalize::Normalized) -> usize {
    normalized
        .counts
        .get("products")
        .map(|s| s.rejected)
        .unwrap_or(0)
        + normalized
            .counts
            .get("nutrition")
            .map(|s| s.rejected)
            .unwrap_or(0)
}

async fn create_batch(
    req: HttpRequest,
    body: web::Bytes,
    state: web::Data<IngestState>,
) -> HttpResponse {
    if let Err(resp) = authorize(&req, &state, &body) {
        return resp;
    }
    let parsed: CreateBody = if body.is_empty() {
        CreateBody { source_label: None }
    } else {
        match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(_) => return json_error(400, "invalid JSON body"),
        }
    };
    let tenant_id = state.runtime.tenant_id;
    // Opportunistic GC so abandoned staging batches don't accumulate.
    if let Err(e) = state.store.gc_expired(tenant_id).await {
        eprintln!("ingest slug={} gc failed: {e}", state.slug);
    }
    let label = parsed.source_label.as_deref().unwrap_or("apps-script");
    match state.store.create_batch(tenant_id, label, BATCH_TTL).await {
        Ok(handle) => json_response(
            201,
            serde_json::json!({
                "batch_id": handle.batch_token,
                "expires_at": handle.expires_at.to_rfc3339(),
            }),
        ),
        Err(e) => store_error(&e),
    }
}

async fn append_chunk(
    req: HttpRequest,
    path: web::Path<(String, String)>,
    body: web::Bytes,
    state: web::Data<IngestState>,
) -> HttpResponse {
    if let Err(resp) = authorize(&req, &state, &body) {
        return resp;
    }
    let (batch_id, tab) = path.into_inner();
    let parsed: AppendBody = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => return json_error(400, "invalid JSON body (expected {chunk, values})"),
    };
    match state
        .store
        .append_chunk(&batch_id, &tab, parsed.chunk, parsed.values)
        .await
    {
        Ok(rows) => json_response(
            200,
            serde_json::json!({ "tab": tab, "chunk": parsed.chunk, "rows": rows }),
        ),
        Err(e) => store_error(&e),
    }
}

async fn validate_batch(
    req: HttpRequest,
    path: web::Path<String>,
    body: web::Bytes,
    state: web::Data<IngestState>,
) -> HttpResponse {
    if let Err(resp) = authorize(&req, &state, &body) {
        return resp;
    }
    let batch_id = path.into_inner();
    let raw = match state.store.load_batch(&batch_id).await {
        Ok(r) => r,
        Err(e) => return store_error(&e),
    };
    let normalized = data::normalize(&raw);
    let ok = critical_rejected(&normalized) == 0;
    if ok && let Err(e) = state.store.mark_validated(&batch_id).await {
        return store_error(&e);
    }
    json_response(200, report_json(&normalized, ok))
}

async fn publish_batch(
    req: HttpRequest,
    path: web::Path<String>,
    body: web::Bytes,
    state: web::Data<IngestState>,
) -> HttpResponse {
    if let Err(resp) = authorize(&req, &state, &body) {
        return resp;
    }
    let batch_id = path.into_inner();
    // Serialize with the refresh loop/webhook so RAM publish order matches
    // DB publish order.
    let _guard = state.runtime.refresh_lock().lock().await;

    let raw = match state.store.load_batch(&batch_id).await {
        Ok(r) => r,
        Err(e) => return store_error(&e),
    };
    let normalized = data::normalize(&raw);
    let snapshot = match data::build_snapshot(&state.runtime, &normalized) {
        Ok(s) => s,
        Err(msg) => {
            let mut report = report_json(&normalized, false);
            report["error"] = serde_json::Value::String(msg);
            return json_response(422, report);
        }
    };

    let outcome = match state
        .store
        .publish_batch(state.runtime.tenant_id, &batch_id, &snapshot)
        .await
    {
        Ok(o) => o,
        Err(e) => return store_error(&e),
    };

    // DB is the source of truth and already committed; the snapshot file
    // is only a boot fallback, so a persist failure must not fail the push.
    let data_dir = state.runtime.cfg().data_dir.clone();
    if let Err(e) = data::save_snapshot(&data_dir, &snapshot) {
        eprintln!(
            "ingest slug={} snapshot persist failed ({e}); DB active version={}",
            state.slug, outcome.data_version
        );
    }
    let now = Utc::now();
    state.runtime.publish_at(snapshot.clone(), now, Some(now));
    let report = RefreshReport::new(
        true,
        true,
        Some(snapshot.data_version.clone()),
        sheets_with_stale(&normalized),
        normalized.errors.clone(),
    );
    write_report(&data_dir, &report);
    eprintln!(
        "ingest slug={} published version={} (id {})",
        state.slug, outcome.data_version, outcome.version_id
    );
    json_response(
        200,
        serde_json::json!({
            "data_version": outcome.data_version,
            "version_id": outcome.version_id,
        }),
    )
}

async fn abort_batch(
    req: HttpRequest,
    path: web::Path<String>,
    body: web::Bytes,
    state: web::Data<IngestState>,
) -> HttpResponse {
    if let Err(resp) = authorize(&req, &state, &body) {
        return resp;
    }
    let batch_id = path.into_inner();
    match state.store.abort_batch(&batch_id).await {
        Ok(_) => HttpResponse::NoContent().finish(),
        Err(e) => store_error(&e),
    }
}

/// `Configure` registering the chunked ingest surface for one tenant:
/// `/api/<slug>/v1/ingest/batches{,/<id>[/validate|/publish|/tabs/<tab>]}`.
pub fn ingest_configure(
    slug: String,
    runtime: Arc<data::TenantRuntime>,
    store: Arc<dyn CatalogStore>,
    cfg: data::DataConfig,
) -> Configure {
    let base = tenant_path(&slug, V1, "ingest");
    let state = IngestState {
        slug,
        runtime,
        store,
        cfg,
    };
    Arc::new(move |config: &mut web::ServiceConfig| {
        config.service(
            web::scope(base.as_str())
                .app_data(web::Data::new(state.clone()))
                .app_data(web::PayloadConfig::new(MAX_BODY))
                .route("/batches", web::post().to(create_batch))
                .route(
                    "/batches/{batch_id}/tabs/{tab}",
                    web::put().to(append_chunk),
                )
                .route(
                    "/batches/{batch_id}/validate",
                    web::post().to(validate_batch),
                )
                .route("/batches/{batch_id}/publish", web::post().to(publish_batch))
                .route("/batches/{batch_id}", web::delete().to(abort_batch)),
        );
    })
}
