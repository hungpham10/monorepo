//! Xác thực request có chữ ký device và ký response trả lại.

use actix_web::HttpRequest;
use chrono::{DateTime, Utc};

use crate::canonical::{request_canonical, response_canonical};
use crate::keys::{b64, sign_bytes, unb64, verify_bytes};
use crate::store::{DeviceKeyRow, DeviceRow};
use crate::{DeviceError, DeviceService, Result};

pub const H_DEVICE_ID: &str = "x-device-id";
pub const H_KEY_VERSION: &str = "x-device-key-version";
pub const H_TIMESTAMP: &str = "x-timestamp";
pub const H_NONCE: &str = "x-nonce";
pub const H_SIGNATURE: &str = "x-signature";
pub const H_SERVER_TIMESTAMP: &str = "x-server-timestamp";
pub const H_SERVER_NONCE: &str = "x-server-nonce";
pub const H_SERVER_SIGNATURE: &str = "x-server-signature";
pub const H_ENCRYPTED: &str = "x-device-encrypted";

#[derive(Clone, Debug)]
pub struct DeviceHeaders {
    pub device_id: String,
    pub key_version: i64,
    pub timestamp: i64,
    pub nonce: String,
    pub signature: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct DevicePrincipal {
    pub device: DeviceRow,
    pub key: DeviceKeyRow,
    pub nonce: String,
}

#[derive(Debug, thiserror::Error)]
pub enum DeviceVerifyError {
    #[error("missing device signature")]
    Missing,
    #[error("malformed device headers: {0}")]
    Malformed(String),
    #[error("invalid device signature")]
    Invalid,
    #[error("stale timestamp")]
    StaleTimestamp,
    #[error("replayed nonce")]
    Replay,
    #[error("device or key expired")]
    Expired,
    #[error("device revoked or unknown")]
    Revoked,
    #[error("device tenant mismatch")]
    TenantMismatch,
    #[error("missing scope: {0}")]
    MissingScope(String),
    #[error("verification unavailable: {0}")]
    Unavailable(String),
}

impl From<DeviceError> for DeviceVerifyError {
    fn from(e: DeviceError) -> Self {
        match e {
            DeviceError::Expired(_) => DeviceVerifyError::Expired,
            DeviceError::Replay => DeviceVerifyError::Replay,
            DeviceError::NotFound(_) => DeviceVerifyError::Revoked,
            DeviceError::Database(m) => DeviceVerifyError::Unavailable(m.to_string()),
            other => DeviceVerifyError::Unavailable(other.to_string()),
        }
    }
}

impl DeviceHeaders {
    /// Trả `Ok(None)` nếu request không có header device nào (dùng cho chế độ
    /// chuyển đổi `enforce=false`); lỗi nếu có nhưng thiếu/sai.
    pub fn from_request(req: &HttpRequest) -> std::result::Result<Option<Self>, DeviceVerifyError> {
        let get = |name: &str| {
            req.headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };
        let device_id = get(H_DEVICE_ID);
        let signature = get(H_SIGNATURE);
        let version = get(H_KEY_VERSION);
        let timestamp = get(H_TIMESTAMP);
        let nonce = get(H_NONCE);
        if device_id.is_none()
            && signature.is_none()
            && version.is_none()
            && timestamp.is_none()
            && nonce.is_none()
        {
            return Ok(None);
        }
        let device_id =
            device_id.ok_or_else(|| DeviceVerifyError::Malformed("missing x-device-id".into()))?;
        let version: i64 = version
            .ok_or_else(|| DeviceVerifyError::Malformed("missing x-device-key-version".into()))?
            .parse()
            .map_err(|_| DeviceVerifyError::Malformed("invalid x-device-key-version".into()))?;
        let timestamp: i64 = timestamp
            .ok_or_else(|| DeviceVerifyError::Malformed("missing x-timestamp".into()))?
            .parse()
            .map_err(|_| DeviceVerifyError::Malformed("invalid x-timestamp".into()))?;
        let nonce = nonce.ok_or_else(|| DeviceVerifyError::Malformed("missing x-nonce".into()))?;
        if nonce.len() > 128 || nonce.len() < 8 {
            return Err(DeviceVerifyError::Malformed(
                "x-nonce must be 8..=128 chars".into(),
            ));
        }
        let signature =
            signature.ok_or_else(|| DeviceVerifyError::Malformed("missing x-signature".into()))?;
        let signature = unb64(&signature)
            .map_err(|e| DeviceVerifyError::Malformed(format!("x-signature: {e}")))?;
        if signature.len() != 64 {
            return Err(DeviceVerifyError::Invalid);
        }
        Ok(Some(Self {
            device_id,
            key_version: version,
            timestamp,
            nonce,
            signature,
        }))
    }
}

/// Xác thực một request thường (không áp dụng grace sau khi hết hạn).
pub async fn verify_request(
    service: &DeviceService,
    headers: &DeviceHeaders,
    method: &str,
    path_and_query: &str,
    body: &[u8],
    now: DateTime<Utc>,
) -> std::result::Result<DevicePrincipal, DeviceVerifyError> {
    verify_inner(service, headers, method, path_and_query, body, now, false).await
}

/// Như `verify_request` nhưng cho phép key vừa quá `expires_at` trong
/// `DEVICE_EXPIRED_GRACE_SECS` — dùng riêng cho route rotate.
pub async fn verify_request_allow_grace(
    service: &DeviceService,
    headers: &DeviceHeaders,
    method: &str,
    path_and_query: &str,
    body: &[u8],
    now: DateTime<Utc>,
) -> std::result::Result<DevicePrincipal, DeviceVerifyError> {
    verify_inner(service, headers, method, path_and_query, body, now, true).await
}

async fn verify_inner(
    service: &DeviceService,
    headers: &DeviceHeaders,
    method: &str,
    path_and_query: &str,
    body: &[u8],
    now: DateTime<Utc>,
    allow_expired_grace: bool,
) -> std::result::Result<DevicePrincipal, DeviceVerifyError> {
    let cfg = service.config();
    let now_ts = now.timestamp();
    if (now_ts - headers.timestamp).abs() > cfg.clock_skew_secs {
        return Err(DeviceVerifyError::StaleTimestamp);
    }

    let device = service
        .get_device(&headers.device_id)
        .await?
        .ok_or(DeviceVerifyError::Revoked)?;
    if device.status != "active" {
        return Err(DeviceVerifyError::Revoked);
    }
    let key = service
        .get_key(&headers.device_id, headers.key_version)
        .await?
        .ok_or(DeviceVerifyError::Invalid)?;
    if key.status != "active" {
        return Err(DeviceVerifyError::Invalid);
    }
    if now < key.not_before {
        return Err(DeviceVerifyError::Invalid);
    }
    let overlap_expired = key.overlap_until.map(|until| now > until).unwrap_or(false);
    let ttl_expired = now > key.expires_at;
    if overlap_expired || ttl_expired {
        // Grace chỉ mở cho key vừa quá TTL (không phải key đã hết overlap)
        // và chỉ khi route cho phép (rotate).
        let grace_ok = allow_expired_grace
            && !overlap_expired
            && cfg.expired_grace_secs > 0
            && now <= key.expires_at + chrono::Duration::seconds(cfg.expired_grace_secs);
        if !grace_ok {
            return Err(DeviceVerifyError::Expired);
        }
    }

    let message = request_canonical(
        method,
        path_and_query,
        body,
        headers.timestamp,
        &headers.nonce,
        &headers.device_id,
        headers.key_version,
    );
    let ok = verify_bytes(&key.client_sign_pub, message.as_bytes(), &headers.signature)
        .map_err(|e| DeviceVerifyError::Unavailable(e.to_string()))?;
    if !ok {
        return Err(DeviceVerifyError::Invalid);
    }

    // Ghi nonce sau khi chữ ký hợp lệ để request giả mạo không thể chiếm nonce.
    // Replay cache nằm ở Postgres (sys_device_nonce) nên có hiệu lực qua mọi
    // process/replica và qua restart trong cửa sổ nonce.
    if service
        .record_nonce(&headers.device_id, &headers.nonce, now)
        .await?
    {
        return Err(DeviceVerifyError::Replay);
    }

    service.touch_last_used(&headers.device_id).await;
    service.sweep_retired_keys(&headers.device_id).await;

    Ok(DevicePrincipal {
        device,
        key,
        nonce: headers.nonce.clone(),
    })
}

pub fn check_tenant(
    principal: &DevicePrincipal,
    tenant_id: i64,
) -> std::result::Result<(), DeviceVerifyError> {
    if principal.device.tenant_id != tenant_id {
        return Err(DeviceVerifyError::TenantMismatch);
    }
    Ok(())
}

pub fn check_scope(
    principal: &DevicePrincipal,
    scope: &str,
) -> std::result::Result<(), DeviceVerifyError> {
    if principal.device.scopes.iter().any(|s| s == scope) {
        Ok(())
    } else {
        Err(DeviceVerifyError::MissingScope(scope.to_string()))
    }
}

/// Ký response bằng server sign key của key version đang dùng.
pub fn sign_response(
    service: &DeviceService,
    principal: &DevicePrincipal,
    status: u16,
    body: &[u8],
    now: DateTime<Utc>,
    response_nonce: &str,
) -> Result<(String, String, String)> {
    let secret = service.server_secret_from_key(&principal.key)?;
    let ts = now.timestamp();
    let message = response_canonical(status, body, ts, response_nonce, &principal.nonce);
    let sig = sign_bytes(&secret, message.as_bytes());
    Ok((ts.to_string(), response_nonce.to_string(), b64(&sig)))
}

/// Client verify chữ ký response của server.
pub fn verify_response(
    server_sign_public: &[u8; 32],
    status: u16,
    body: &[u8],
    timestamp: i64,
    nonce: &str,
    request_nonce: &str,
    signature_b64: &str,
) -> Result<bool> {
    let sig = unb64(signature_b64)?;
    let message = response_canonical(status, body, timestamp, nonce, request_nonce);
    verify_bytes(server_sign_public, message.as_bytes(), &sig)
}

pub fn random_nonce() -> String {
    b64(&{
        let mut b = [0u8; 16];
        use rand::RngCore;
        rand::rngs::OsRng.fill_bytes(&mut b);
        b
    })
}
