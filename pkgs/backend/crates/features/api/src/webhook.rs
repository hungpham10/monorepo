//! Webhook refresh (`POST /api/webhook/<slug>`, M1.7).
//!
//! Registered as a raw Actix resource (not a `Module` route) because the
//! restapi dispatcher hands handlers only parsed input — the signature
//! headers and raw body never reach them. Everything else (health,
//! feedback, GraphQL, REST) stays on the dispatcher.
//!
//! Auth: `X-Signature: sha256=<hex>`, `X-Timestamp: <unix>`; HMAC-SHA256
//! over the raw body with `REFRESH_SECRET_<SLUG>` (rotation: also try
//! `_NEXT`). Timestamp skew > 300 s → 401. Body/secret are never logged.

use std::sync::Arc;

use actix_web::{HttpRequest, HttpResponse, web};
use hmac::{Hmac, Mac};
use sha2::Sha256;

use library_restapi::Configure;

type HmacSha256 = Hmac<Sha256>;

#[derive(Clone)]
struct HookState {
    slug: String,
    runtime: Arc<data::TenantRuntime>,
    source: Arc<dyn data::Source>,
    cfg: data::DataConfig,
}

fn json_error(status: u16, message: &str) -> HttpResponse {
    HttpResponse::build(actix_web::http::StatusCode::from_u16(status).unwrap())
        .content_type("application/json")
        .body(serde_json::json!({ "error": message }).to_string())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Verify `sha256=<hex>` against any of the candidate secrets.
fn verify(secret_candidates: &[String], body: &[u8], signature: &str) -> bool {
    let Some(hex_sig) = signature.strip_prefix("sha256=") else {
        return false;
    };
    let given = hex_sig.to_ascii_lowercase();
    for secret in secret_candidates {
        let mut mac =
            HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key length");
        mac.update(body);
        let expected = hex::encode(mac.finalize().into_bytes());
        if constant_time_eq(expected.as_bytes(), given.as_bytes()) {
            return true;
        }
    }
    false
}

async fn handle(req: HttpRequest, body: web::Bytes, state: web::Data<HookState>) -> HttpResponse {
    let slug = &state.slug;
    let mut candidates: Vec<String> = Vec::new();
    if let Some(s) = state.cfg.refresh_secret(slug) {
        candidates.push(s);
    }
    if let Some(s) = state.cfg.refresh_secret_next(slug) {
        candidates.push(s);
    }
    if candidates.is_empty() {
        return json_error(503, "webhook not configured for tenant");
    }

    let ts_raw = req
        .headers()
        .get("x-timestamp")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let Ok(ts) = ts_raw.trim().parse::<i64>() else {
        return json_error(401, "invalid timestamp");
    };
    let now = chrono::Utc::now().timestamp();
    if (now - ts).abs() > 300 {
        return json_error(401, "stale timestamp");
    }

    let signature = req
        .headers()
        .get("x-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !verify(&candidates, &body, signature) {
        return json_error(401, "invalid signature");
    }

    eprintln!("webhook slug={slug} accepted; refresh triggered");
    let runtime = state.runtime.clone();
    let source = state.source.clone();
    let slug = slug.clone();
    actix_web::rt::spawn(async move {
        match data::run_refresh(&runtime, source.as_ref()).await {
            Ok(snap) => eprintln!(
                "webhook refresh slug={} version={}",
                slug, snap.data_version
            ),
            Err(e) => eprintln!("webhook refresh slug={slug} failed: {e}"),
        }
    });
    HttpResponse::Accepted()
        .content_type("application/json")
        .body(serde_json::json!({ "status": "accepted" }).to_string())
}

/// `Configure` registering `POST /api/webhook/<slug>` for one tenant.
pub fn webhook_configure(
    slug: String,
    runtime: Arc<data::TenantRuntime>,
    source: Arc<dyn data::Source>,
    cfg: data::DataConfig,
) -> Configure {
    let path = format!("/api/webhook/{slug}");
    let state = HookState {
        slug,
        runtime,
        source,
        cfg,
    };
    Arc::new(move |config: &mut web::ServiceConfig| {
        config.service(
            web::resource(path.clone())
                .app_data(web::Data::new(state.clone()))
                .route(web::post().to(handle)),
        );
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sign(secret: &str, body: &[u8]) -> String {
        let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(body);
        format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
    }

    #[test]
    fn verifies_current_and_next_secrets() {
        let body = br#"{"ping":1}"#;
        let candidates = vec!["s1".to_string(), "s2".to_string()];
        assert!(verify(&candidates, body, &sign("s1", body)));
        assert!(verify(&candidates, body, &sign("s2", body)));
        assert!(!verify(&candidates, body, &sign("other", body)));
        assert!(!verify(&candidates, body, "s1"));
        assert!(!verify(&candidates, b"tampered", &sign("s1", body)));
    }
}
