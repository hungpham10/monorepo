//! HTTP handlers cho device auth.
//!
//! Public (edge): `POST /api/oauth/v1/device/pair`, `/pair/token`,
//! `/rotate` — backend tự xác thực (proof / chữ ký device), nginx không cần
//! Bearer.
//! Admin (socket riêng, sau `admin_scope`): approve/list/revoke/patch.

use std::sync::Arc;

use actix_web::{HttpRequest, HttpResponse, web};
use chrono::Utc;

use crate::types::{
    ApprovePairRequest, PairPoll, PairStartRequest, PairTokenRequest, PatchDeviceRequest,
    RotateRequest,
};
use crate::verify::{
    DeviceHeaders, H_SERVER_NONCE, H_SERVER_SIGNATURE, H_SERVER_TIMESTAMP, sign_response,
    verify_request_allow_grace,
};
use crate::{DeviceError, DeviceService};

/// Mount các route device trên public listener (backend tự xác thực).
pub fn configure(
    service: Arc<DeviceService>,
) -> impl Fn(&mut web::ServiceConfig) + Send + Sync + 'static {
    move |cfg: &mut web::ServiceConfig| {
        cfg.app_data(web::Data::new(service.clone()));
        cfg.service(
            web::scope("/api/oauth/v1/device")
                .route("/pair", web::post().to(pair_start))
                .route("/pair/token", web::post().to(pair_token))
                .route("/rotate", web::post().to(rotate)),
        );
    }
}

fn json_error(status: u16, error: &str) -> HttpResponse {
    HttpResponse::build(actix_web::http::StatusCode::from_u16(status).unwrap())
        .json(serde_json::json!({ "error": error }))
}

fn map_error(err: DeviceError) -> HttpResponse {
    match err {
        DeviceError::InvalidRequest(m) => json_error(400, &m),
        DeviceError::InvalidKey(m) => json_error(400, &m),
        DeviceError::Unauthorized(m) => json_error(401, &m),
        DeviceError::Forbidden(m) => json_error(403, &m),
        DeviceError::NotFound(m) => json_error(404, &m),
        DeviceError::Conflict(m) => json_error(409, &m),
        DeviceError::Expired(m) => json_error(410, &m),
        DeviceError::Replay => json_error(401, "nonce replay"),
        DeviceError::RateLimited(m) => json_error(429, &m),
        DeviceError::Database(e) => json_error(500, &format!("database: {e}")),
        DeviceError::Crypto(e) => json_error(500, &format!("crypto: {e}")),
    }
}

/// `POST /api/oauth/v1/device/pair`
pub async fn pair_start(
    service: web::Data<Arc<DeviceService>>,
    body: web::Json<PairStartRequest>,
) -> HttpResponse {
    let verification_uri = std::env::var("DEVICE_VERIFICATION_URI")
        .unwrap_or_else(|_| "/api/oauth/v1/device/pair".to_string());
    let body = body.into_inner();
    match service
        .start_pair(
            &body.device_name,
            &body.client_sign_pub,
            &body.client_enc_pub,
            &body.proof,
            &verification_uri,
        )
        .await
    {
        Ok((resp, device_code)) => {
            let mut value = serde_json::to_value(resp).unwrap_or_default();
            if let Some(obj) = value.as_object_mut() {
                obj.insert("device_code".into(), serde_json::Value::String(device_code));
            }
            HttpResponse::Ok().json(value)
        }
        Err(e) => map_error(e),
    }
}

/// `POST /api/oauth/v1/device/pair/token`
pub async fn pair_token(
    service: web::Data<Arc<DeviceService>>,
    body: web::Json<PairTokenRequest>,
) -> HttpResponse {
    let body = body.into_inner();
    match service.poll_pair(&body.pair_id, &body.device_code).await {
        Ok(PairPoll::Pending) => {
            HttpResponse::Accepted().json(serde_json::json!({ "status": "pending" }))
        }
        Ok(PairPoll::Expired) => HttpResponse::Gone()
            .json(serde_json::json!({ "error": "expired", "status": "expired" })),
        Ok(PairPoll::Approved(resp)) => HttpResponse::Ok().json(*resp),
        Err(e) => map_error(e),
    }
}

/// `POST /api/oauth/v1/device/rotate` — device ký bằng key hiện tại.
pub async fn rotate(
    req: HttpRequest,
    service: web::Data<Arc<DeviceService>>,
    raw_body: web::Bytes,
) -> HttpResponse {
    let headers = match DeviceHeaders::from_request(&req) {
        Ok(Some(h)) => h,
        Ok(None) => return json_error(401, "missing device signature"),
        Err(e) => return json_error(400, &e.to_string()),
    };
    let now = Utc::now();
    let path_and_query = req
        .uri()
        .path_and_query()
        .map(|p| p.as_str())
        .unwrap_or_else(|| req.path());
    let principal = match verify_request_allow_grace(
        service.get_ref(),
        &headers,
        req.method().as_str(),
        path_and_query,
        &raw_body,
        now,
    )
    .await
    {
        Ok(p) => p,
        Err(e) => return verify_error_response(e),
    };
    let body: RotateRequest = match serde_json::from_slice(&raw_body) {
        Ok(b) => b,
        Err(e) => return json_error(400, &format!("invalid body: {e}")),
    };
    match service
        .rotate(
            &principal.device,
            &principal.key,
            &body.new_client_sign_pub,
            &body.new_client_enc_pub,
        )
        .await
    {
        Ok(outcome) => {
            let body_bytes = serde_json::to_vec(&serde_json::json!({
                "status": "rotated",
                "device_id": outcome.device.id,
                "key_version": outcome.device.current_key_version,
                "server_sign_pub": outcome.payload.certificate.server_sign_pub,
                "server_enc_pub": outcome.payload.certificate.server_enc_pub,
                "envelope": outcome.envelope_b64,
            }))
            .unwrap_or_default();
            let response_nonce = crate::verify::random_nonce();
            let status = 200u16;
            let mut resp = HttpResponse::Ok()
                .content_type("application/json")
                .body(body_bytes.clone());
            if let Ok((ts, nonce, sig)) = sign_response(
                service.get_ref(),
                &principal,
                status,
                &body_bytes,
                now,
                &response_nonce,
            ) {
                resp.headers_mut().insert(
                    actix_web::http::header::HeaderName::from_static(H_SERVER_TIMESTAMP),
                    actix_web::http::header::HeaderValue::from_str(&ts)
                        .unwrap_or_else(|_| actix_web::http::header::HeaderValue::from_static("0")),
                );
                resp.headers_mut().insert(
                    actix_web::http::header::HeaderName::from_static(H_SERVER_NONCE),
                    actix_web::http::header::HeaderValue::from_str(&nonce)
                        .unwrap_or_else(|_| actix_web::http::header::HeaderValue::from_static("")),
                );
                resp.headers_mut().insert(
                    actix_web::http::header::HeaderName::from_static(H_SERVER_SIGNATURE),
                    actix_web::http::header::HeaderValue::from_str(&sig)
                        .unwrap_or_else(|_| actix_web::http::header::HeaderValue::from_static("")),
                );
            }
            resp
        }
        Err(e) => map_error(e),
    }
}

fn verify_error_response(err: crate::DeviceVerifyError) -> HttpResponse {
    use crate::DeviceVerifyError as E;
    match err {
        E::Missing => json_error(401, "missing device signature"),
        E::Malformed(m) => json_error(400, &m),
        E::Invalid => json_error(401, "invalid device signature"),
        E::StaleTimestamp => json_error(401, "stale timestamp"),
        E::Replay => json_error(401, "replayed nonce"),
        E::Expired => json_error(401, "device key expired"),
        E::Revoked => json_error(401, "device revoked or unknown"),
        E::TenantMismatch => json_error(403, "device tenant mismatch"),
        E::MissingScope(s) => json_error(403, &format!("missing scope: {s}")),
        E::Unavailable(m) => json_error(503, &format!("verification unavailable: {m}")),
    }
}

// ------------------------------------------------------------------
// Admin operations (gọi từ admin crate sau admin_scope)
// ------------------------------------------------------------------

pub async fn admin_approve(
    service: &DeviceService,
    user: &str,
    req: &ApprovePairRequest,
) -> Result<String, DeviceError> {
    service
        .approve_pair(
            &req.user_code,
            req.tenant_id,
            &req.scopes,
            req.ttl_secs,
            req.refresh_before_secs,
            req.overlap_secs,
            user,
        )
        .await
}

pub async fn admin_list(
    service: &DeviceService,
    tenant_id: Option<i64>,
) -> Result<Vec<crate::types::DeviceSummary>, DeviceError> {
    service.list_devices(tenant_id).await
}

pub async fn admin_revoke(
    service: &DeviceService,
    tenant_id: Option<i64>,
    device_id: &str,
) -> Result<(), DeviceError> {
    service.revoke_device(device_id, tenant_id).await
}

pub async fn admin_patch(
    service: &DeviceService,
    tenant_id: Option<i64>,
    device_id: &str,
    patch: &PatchDeviceRequest,
) -> Result<(), DeviceError> {
    service.patch_device(device_id, tenant_id, patch).await
}
