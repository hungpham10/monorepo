//! Client phía thiết bị: sinh khóa cục bộ, ghép cặp, ký request, tự xoay khóa.
//!
//! Credential lưu ở file JSON mode 0600 (mặc định
//! `~/.config/lazycat/device.json`, hoặc env `LAZYCAT_DEVICE_FILE`).

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::Result;
use crate::canonical::{pair_proof_message, request_canonical};
use crate::envelope::{Envelope, derive_key};
use crate::keys::{
    ClientKeyMaterial, b64, generate_client_keys, sign_bytes, unb64_32, verify_bytes,
};
use crate::types::{
    DeviceCertificate, EnrollPayload, PairStartRequest, PairStartResponse, PairTokenRequest,
    PairTokenResponse, RotateRequest,
};
use crate::verify::{
    H_DEVICE_ID, H_KEY_VERSION, H_NONCE, H_SERVER_NONCE, H_SERVER_SIGNATURE, H_SERVER_TIMESTAMP,
    H_SIGNATURE, H_TIMESTAMP, random_nonce, verify_response,
};

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct CredentialFile {
    pub device_id: String,
    pub tenant_id: i64,
    pub version: i64,
    pub client_sign_secret: String,
    pub client_enc_secret: String,
    pub client_sign_pub: String,
    pub client_enc_pub: String,
    pub server_sign_pub: String,
    pub server_enc_pub: String,
    pub scopes: Vec<String>,
    pub refresh_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    /// Base URL của server dùng khi enroll (dùng cho `rotate`/`call`).
    #[serde(default)]
    pub server: Option<String>,
}

impl CredentialFile {
    fn to_keys(&self) -> Result<ClientKeyMaterial> {
        Ok(ClientKeyMaterial::from_secrets(
            unb64_32(&self.client_sign_secret, "client_sign_secret")?,
            unb64_32(&self.client_enc_secret, "client_enc_secret")?,
        ))
    }

    pub fn server_sign_key(&self) -> Result<[u8; 32]> {
        unb64_32(&self.server_sign_pub, "server_sign_pub")
    }

    pub fn server_enc_key(&self) -> Result<[u8; 32]> {
        unb64_32(&self.server_enc_pub, "server_enc_pub")
    }

    pub fn from_certificate(
        cert: &DeviceCertificate,
        sign_secret: &[u8; 32],
        enc_secret: &[u8; 32],
    ) -> Self {
        Self {
            device_id: cert.device_id.clone(),
            tenant_id: cert.tenant_id,
            version: cert.version,
            client_sign_secret: b64(sign_secret),
            client_enc_secret: b64(enc_secret),
            client_sign_pub: cert.client_sign_pub.clone(),
            client_enc_pub: cert.client_enc_pub.clone(),
            server_sign_pub: cert.server_sign_pub.clone(),
            server_enc_pub: cert.server_enc_pub.clone(),
            scopes: cert.scopes.clone(),
            refresh_at: cert.refresh_at,
            expires_at: cert.expires_at,
            server: None,
        }
    }
}

pub fn default_credential_path() -> PathBuf {
    if let Ok(p) = std::env::var("LAZYCAT_DEVICE_FILE")
        && !p.trim().is_empty()
    {
        return PathBuf::from(p);
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".config").join("lazycat").join("device.json")
}

pub fn save_credential(path: &Path, cred: &CredentialFile) -> Result<PathBuf> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| crate::DeviceError::InvalidRequest(format!("create dir: {e}")))?;
    }
    let body = serde_json::to_vec_pretty(cred)
        .map_err(|e| crate::DeviceError::InvalidRequest(format!("encode credential: {e}")))?;
    let tmp = path.with_extension("json.tmp");
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| crate::DeviceError::InvalidRequest(format!("open tmp credential: {e}")))?;
    f.write_all(&body)
        .map_err(|e| crate::DeviceError::InvalidRequest(format!("write credential: {e}")))?;
    f.sync_all().ok();
    std::fs::rename(&tmp, path)
        .map_err(|e| crate::DeviceError::InvalidRequest(format!("rename credential: {e}")))?;
    Ok(path.to_path_buf())
}

pub fn load_credential(path: &Path) -> Result<CredentialFile> {
    let body = std::fs::read(path).map_err(|e| {
        crate::DeviceError::NotFound(format!("read credential {}: {e}", path.display()))
    })?;
    serde_json::from_slice(&body)
        .map_err(|e| crate::DeviceError::InvalidRequest(format!("decode credential: {e}")))
}

/// Header request đã ký.
#[derive(Clone, Debug)]
pub struct SignedHeaders {
    pub device_id: String,
    pub key_version: i64,
    pub timestamp: i64,
    pub nonce: String,
    pub signature: String,
}

impl SignedHeaders {
    pub fn to_pairs(&self) -> Vec<(&'static str, String)> {
        vec![
            (H_DEVICE_ID, self.device_id.clone()),
            (H_KEY_VERSION, self.key_version.to_string()),
            (H_TIMESTAMP, self.timestamp.to_string()),
            (H_NONCE, self.nonce.clone()),
            (H_SIGNATURE, self.signature.clone()),
        ]
    }
}

pub fn sign_request(
    cred: &CredentialFile,
    method: &str,
    path_and_query: &str,
    body: &[u8],
    timestamp: i64,
    nonce: &str,
) -> Result<SignedHeaders> {
    let keys = cred.to_keys()?;
    let message = request_canonical(
        method,
        path_and_query,
        body,
        timestamp,
        nonce,
        &cred.device_id,
        cred.version,
    );
    let sig = sign_bytes(&keys.sign_secret, message.as_bytes());
    Ok(SignedHeaders {
        device_id: cred.device_id.clone(),
        key_version: cred.version,
        timestamp,
        nonce: nonce.to_string(),
        signature: b64(&sig),
    })
}

pub fn should_rotate(cred: &CredentialFile, now: DateTime<Utc>) -> bool {
    now >= cred.refresh_at
}

pub fn is_expired(cred: &CredentialFile, now: DateTime<Utc>) -> bool {
    now >= cred.expires_at
}

/// HTTP client tối giản dùng reqwest (async) cho enroll/poll/rotate.
pub struct DeviceClient {
    http: reqwest::Client,
    server: String,
}

impl DeviceClient {
    pub fn new(server: &str) -> Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| crate::DeviceError::InvalidRequest(format!("http client: {e}")))?;
        Ok(Self {
            http,
            server: server.trim_end_matches('/').to_string(),
        })
    }

    pub fn server(&self) -> &str {
        &self.server
    }

    /// Bắt đầu ghép cặp; trả về thông tin để user đưa `user_code` cho admin duyệt.
    pub async fn start_pair(
        &self,
        device_name: &str,
    ) -> Result<(PairStartResponse, String, ClientKeyMaterial)> {
        let keys = generate_client_keys();
        let msg = pair_proof_message(device_name, &b64(&keys.sign_public), &b64(&keys.enc_public));
        let proof = sign_bytes(&keys.sign_secret, msg.as_bytes());
        let req = PairStartRequest {
            device_name: device_name.to_string(),
            client_sign_pub: b64(&keys.sign_public),
            client_enc_pub: b64(&keys.enc_public),
            proof: b64(&proof),
        };
        let url = format!("{}/api/oauth/v1/device/pair", self.server);
        let resp = self
            .http
            .post(&url)
            .json(&req)
            .send()
            .await
            .map_err(|e| crate::DeviceError::InvalidRequest(format!("POST pair: {e}")))?;
        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let text = resp.text().await.unwrap_or_default();
            return Err(crate::DeviceError::InvalidRequest(format!(
                "pair start failed ({status}): {text}"
            )));
        }
        let value: serde_json::Value = resp.json().await.map_err(|e| {
            crate::DeviceError::InvalidRequest(format!("decode pair response: {e}"))
        })?;
        let device_code = value
            .get("device_code")
            .and_then(|v| v.as_str())
            .map(String::from)
            .ok_or_else(|| crate::DeviceError::InvalidRequest("missing device_code".into()))?;
        let info: PairStartResponse = serde_json::from_value(value)
            .map_err(|e| crate::DeviceError::InvalidRequest(format!("pair response: {e}")))?;
        Ok((info, device_code, keys))
    }

    /// Poll một lần; trả `Ok(None)` nếu còn pending.
    pub async fn poll_once(
        &self,
        pair_id: &str,
        device_code: &str,
    ) -> Result<Option<PairTokenResponse>> {
        let url = format!("{}/api/oauth/v1/device/pair/token", self.server);
        let resp = self
            .http
            .post(&url)
            .json(&PairTokenRequest {
                pair_id: pair_id.to_string(),
                device_code: device_code.to_string(),
            })
            .send()
            .await
            .map_err(|e| crate::DeviceError::InvalidRequest(format!("POST pair/token: {e}")))?;
        let status = resp.status().as_u16();
        if status == 202 {
            return Ok(None);
        }
        if status == 410 {
            return Err(crate::DeviceError::Expired("pairing expired".into()));
        }
        if !(200..300).contains(&status) {
            let text = resp.text().await.unwrap_or_default();
            return Err(crate::DeviceError::InvalidRequest(format!(
                "pair/token failed ({status}): {text}"
            )));
        }
        let body: PairTokenResponse = resp
            .json()
            .await
            .map_err(|e| crate::DeviceError::InvalidRequest(format!("decode pair/token: {e}")))?;
        Ok(Some(body))
    }

    async fn poll_once_with_retry(
        &self,
        pair_id: &str,
        device_code: &str,
    ) -> Result<Option<PairTokenResponse>> {
        let mut delay = 1u64;
        for _ in 0..5 {
            match self.poll_once(pair_id, device_code).await {
                Ok(v) => return Ok(v),
                Err(crate::DeviceError::InvalidRequest(m)) if m.contains("failed (5") => {
                    tokio_sleep(delay).await;
                    delay = (delay * 2).min(10);
                }
                Err(e) => return Err(e),
            }
        }
        self.poll_once(pair_id, device_code).await
    }

    /// Xoay khóa: sinh cặp khóa mới, ký request rotate bằng key hiện tại,
    /// giải mã envelope mới, trả credential mới (chưa ghi đĩa).
    pub async fn rotate(&self, cred: &CredentialFile) -> Result<CredentialFile> {
        let new_keys = generate_client_keys();
        let body = serde_json::to_vec(&RotateRequest {
            new_client_sign_pub: b64(&new_keys.sign_public),
            new_client_enc_pub: b64(&new_keys.enc_public),
        })
        .map_err(|e| crate::DeviceError::InvalidRequest(format!("encode rotate: {e}")))?;
        let path = "/api/oauth/v1/device/rotate";
        let ts = Utc::now().timestamp();
        let nonce = random_nonce();
        let headers = sign_request(cred, "POST", path, &body, ts, &nonce)?;
        let url = format!("{}{}", self.server, path);
        let mut req = self
            .http
            .post(&url)
            .header("content-type", "application/json");
        for (name, value) in headers.to_pairs() {
            req = req.header(name, value);
        }
        let resp = req
            .body(body)
            .send()
            .await
            .map_err(|e| crate::DeviceError::InvalidRequest(format!("POST rotate: {e}")))?;
        let status = resp.status().as_u16();
        let server_sig_headers = extract_server_headers(resp.headers())?;
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| crate::DeviceError::InvalidRequest(format!("read rotate: {e}")))?;
        if !(200..300).contains(&status) {
            let text = String::from_utf8_lossy(&bytes);
            return Err(crate::DeviceError::InvalidRequest(format!(
                "rotate failed ({status}): {text}"
            )));
        }
        // Fail-closed: rotate thành công bắt buộc có server signature hợp lệ
        // ký bằng server key hiện tại của credential.
        let (sts, snonce, ssig) = server_sig_headers.ok_or_else(|| {
            crate::DeviceError::Unauthorized("missing server response signature".into())
        })?;
        let old_server_pub = cred.server_sign_key()?;
        let ok = verify_response(&old_server_pub, status, &bytes, sts, &snonce, &nonce, &ssig)?;
        if !ok {
            return Err(crate::DeviceError::Unauthorized(
                "server response signature invalid".into(),
            ));
        }
        let value: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|e| crate::DeviceError::InvalidRequest(format!("decode rotate: {e}")))?;
        let version = value
            .get("key_version")
            .and_then(|v| v.as_i64())
            .ok_or_else(|| crate::DeviceError::InvalidRequest("missing key_version".into()))?;
        let envelope_b64 = value
            .get("envelope")
            .and_then(|v| v.as_str())
            .ok_or_else(|| crate::DeviceError::InvalidRequest("missing envelope".into()))?;
        let env = Envelope::from_b64(envelope_b64)?;
        let server_enc_pub = value
            .get("server_enc_pub")
            .and_then(|v| v.as_str())
            .ok_or_else(|| crate::DeviceError::InvalidRequest("missing server_enc_pub".into()))?;
        let top_sign_pub = value
            .get("server_sign_pub")
            .and_then(|v| v.as_str())
            .ok_or_else(|| crate::DeviceError::InvalidRequest("missing server_sign_pub".into()))?;
        let server_enc_arr = unb64_32(server_enc_pub, "server_enc_pub")?;
        let key = derive_key(&new_keys.enc_secret, &server_enc_arr, &cred.device_id);
        let plaintext = Envelope::open(
            &key,
            format!("rotate|{}|{version}", cred.device_id).as_bytes(),
            &env.blob,
        )?;
        let payload: EnrollPayload = serde_json::from_slice(&plaintext).map_err(|e| {
            crate::DeviceError::InvalidRequest(format!("decode rotate payload: {e}"))
        })?;
        // Pinning: certificate phải khớp đúng device, version ở top-level,
        // cặp khóa client mới sinh và server key ở top-level.
        if payload.certificate.device_id != cred.device_id
            || payload.certificate.version != version
            || payload.certificate.client_sign_pub != b64(&new_keys.sign_public)
            || payload.certificate.client_enc_pub != b64(&new_keys.enc_public)
            || payload.certificate.server_sign_pub != top_sign_pub
            || payload.certificate.server_enc_pub != server_enc_pub
        {
            return Err(crate::DeviceError::Unauthorized(
                "rotate certificate mismatch".into(),
            ));
        }
        let server_sign_pub = unb64_32(&payload.certificate.server_sign_pub, "server_sign_pub")?;
        let sig = crate::keys::unb64(&payload.server_signature)?;
        if !verify_bytes(
            &server_sign_pub,
            &payload.certificate.signing_payload(),
            &sig,
        )? {
            return Err(crate::DeviceError::Unauthorized(
                "rotate certificate signature invalid".into(),
            ));
        }
        let mut next = CredentialFile::from_certificate(
            &payload.certificate,
            &new_keys.sign_secret,
            &new_keys.enc_secret,
        );
        next.server = cred.server.clone();
        Ok(next)
    }

    /// Gửi một request đã ký device tới `path_and_query` (bắt đầu bằng `/`).
    /// Trả `(status, body)` sau khi (nếu có) verify chữ ký server.
    pub async fn call(
        &self,
        cred: &CredentialFile,
        method: &str,
        path_and_query: &str,
        body: &[u8],
    ) -> Result<(u16, Vec<u8>)> {
        let ts = Utc::now().timestamp();
        let nonce = random_nonce();
        let headers = sign_request(cred, method, path_and_query, body, ts, &nonce)?;
        let url = format!("{}{}", self.server, path_and_query);
        let method = reqwest::Method::from_bytes(method.to_ascii_uppercase().as_bytes())
            .map_err(|e| crate::DeviceError::InvalidRequest(format!("method: {e}")))?;
        let mut req = self.http.request(method, &url);
        for (name, value) in headers.to_pairs() {
            req = req.header(name, value);
        }
        if !body.is_empty() {
            req = req
                .header("content-type", "application/json")
                .body(body.to_vec());
        }
        let resp = req
            .send()
            .await
            .map_err(|e| crate::DeviceError::InvalidRequest(format!("{url}: {e}")))?;
        let status = resp.status().as_u16();
        let server_sig_headers = extract_server_headers(resp.headers())?;
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| crate::DeviceError::InvalidRequest(format!("read response: {e}")))?
            .to_vec();
        // 2xx từ route đã ký bắt buộc kèm server signature (fail-closed);
        // response lỗi kèm header chữ ký cũng phải hợp lệ nếu có.
        let sig_headers = match server_sig_headers {
            Some(h) => Some(h),
            None if (200..300).contains(&status) => {
                return Err(crate::DeviceError::Unauthorized(
                    "missing server response signature".into(),
                ));
            }
            None => None,
        };
        if let Some((sts, snonce, ssig)) = sig_headers {
            let server_pub = cred.server_sign_key()?;
            let ok = verify_response(&server_pub, status, &bytes, sts, &snonce, &nonce, &ssig)?;
            if !ok {
                return Err(crate::DeviceError::Unauthorized(
                    "server response signature invalid".into(),
                ));
            }
        }
        Ok((status, bytes))
    }

    /// Nếu credential tới `refresh_at` thì rotate và ghi file; trả `true` nếu đã rotate.
    pub async fn maybe_rotate(&self, path: &Path, cred: &mut CredentialFile) -> Result<bool> {
        let now = Utc::now();
        if is_expired(cred, now) {
            return Err(crate::DeviceError::Expired(
                "credential expired; re-enroll required".into(),
            ));
        }
        if !should_rotate(cred, now) {
            return Ok(false);
        }
        let new_cred = self.rotate(cred).await?;
        save_credential(path, &new_cred)?;
        *cred = new_cred;
        Ok(true)
    }
}

fn extract_server_headers(
    headers: &reqwest::header::HeaderMap,
) -> Result<Option<(i64, String, String)>> {
    let malformed =
        || crate::DeviceError::Unauthorized("malformed server signature headers".into());
    let present = [H_SERVER_TIMESTAMP, H_SERVER_NONCE, H_SERVER_SIGNATURE]
        .iter()
        .any(|name| headers.contains_key(*name));
    if !present {
        return Ok(None);
    }
    let ts = headers
        .get(H_SERVER_TIMESTAMP)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .ok_or_else(malformed)?;
    let nonce = headers
        .get(H_SERVER_NONCE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .ok_or_else(malformed)?;
    let sig = headers
        .get(H_SERVER_SIGNATURE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .ok_or_else(malformed)?;
    Ok(Some((ts, nonce, sig)))
}

/// Poll tới khi được duyệt, giải mã bằng `server_enc_pub` lấy từ pair start.
pub async fn wait_for_approval(
    client: &DeviceClient,
    pair_id: &str,
    device_code: &str,
    server_enc_pub_b64: &str,
    server_sign_pub_b64: &str,
    keys: &ClientKeyMaterial,
    interval_secs: u64,
) -> Result<CredentialFile> {
    let server_enc = unb64_32(server_enc_pub_b64, "server_enc_pub")?;
    // Pinning: certificate enrollment phải dùng đúng cặp server key đã công
    // bố ở pair-start (ký bởi server_sign_pub đó), không chấp nhận key lạ.
    let _ = unb64_32(server_sign_pub_b64, "server_sign_pub")?;
    loop {
        match client.poll_once_with_retry(pair_id, device_code).await? {
            Some(resp) => {
                let envelope_b64 = resp
                    .envelope
                    .clone()
                    .ok_or_else(|| crate::DeviceError::InvalidRequest("missing envelope".into()))?;
                let env = Envelope::from_b64(&envelope_b64)?;
                let key = derive_key(&keys.enc_secret, &server_enc, pair_id);
                let plaintext =
                    Envelope::open(&key, format!("enroll|{pair_id}").as_bytes(), &env.blob)?;
                let payload: EnrollPayload = serde_json::from_slice(&plaintext).map_err(|e| {
                    crate::DeviceError::InvalidRequest(format!("decode enroll payload: {e}"))
                })?;
                let server_sign_pub =
                    unb64_32(&payload.certificate.server_sign_pub, "server_sign_pub")?;
                let sig = crate::keys::unb64(&payload.server_signature)?;
                if !verify_bytes(
                    &server_sign_pub,
                    &payload.certificate.signing_payload(),
                    &sig,
                )? {
                    return Err(crate::DeviceError::Unauthorized(
                        "enrollment certificate signature invalid".into(),
                    ));
                }
                if payload.certificate.server_sign_pub != server_sign_pub_b64
                    || payload.certificate.server_enc_pub != server_enc_pub_b64
                    || payload.certificate.client_sign_pub != b64(&keys.sign_public)
                    || payload.certificate.client_enc_pub != b64(&keys.enc_public)
                {
                    return Err(crate::DeviceError::Unauthorized(
                        "enrollment certificate key mismatch".into(),
                    ));
                }
                let mut cred = CredentialFile::from_certificate(
                    &payload.certificate,
                    &keys.sign_secret,
                    &keys.enc_secret,
                );
                cred.server = Some(client.server().to_string());
                return Ok(cred);
            }
            None => tokio_sleep(interval_secs).await,
        }
    }
}

async fn tokio_sleep(secs: u64) {
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        // The CLI runs inside `#[tokio::main]`; the fallback only matters in
        // tests without a time driver.
        let fut = async {
            tokio::time::sleep(Duration::from_millis(secs.saturating_mul(1000))).await;
        };
        let _ = handle;
        fut.await;
    } else {
        std::thread::sleep(Duration::from_millis(secs.saturating_mul(1000)));
    }
}

pub fn encode_device_code(code: &str) -> String {
    URL_SAFE_NO_PAD.encode(code.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{generate_server_keys, sign_bytes, verify_bytes};
    use chrono::Duration as ChronoDuration;

    fn test_credential() -> (CredentialFile, crate::keys::ServerKeyMaterial) {
        let c = generate_client_keys();
        let s = generate_server_keys();
        let now = Utc::now();
        let cert = DeviceCertificate {
            v: 1,
            device_id: "dev-1".into(),
            tenant_id: 1,
            version: 1,
            client_sign_pub: b64(&c.sign_public),
            client_enc_pub: b64(&c.enc_public),
            server_sign_pub: b64(&s.sign_public),
            server_enc_pub: b64(&s.enc_public),
            scopes: vec!["price:write".into()],
            not_before: now,
            refresh_at: now + ChronoDuration::hours(1),
            expires_at: now + ChronoDuration::hours(2),
        };
        (
            CredentialFile::from_certificate(&cert, &c.sign_secret, &c.enc_secret),
            s,
        )
    }

    #[test]
    fn sign_request_matches_server_canonical() {
        let (cred, _) = test_credential();
        let ts = 1000;
        let nonce = "abcdefgh";
        let headers = sign_request(&cred, "POST", "/api/x?a=1", b"{}", ts, nonce).unwrap();
        let msg = request_canonical("POST", "/api/x?a=1", b"{}", ts, nonce, "dev-1", 1);
        let sig = crate::keys::unb64(&headers.signature).unwrap();
        let pubkey = unb64_32(&cred.client_sign_pub, "x").unwrap();
        assert!(verify_bytes(&pubkey, msg.as_bytes(), &sig).unwrap());
    }

    #[test]
    fn should_rotate_and_expired_flags() {
        let (cred, _) = test_credential();
        let now = Utc::now();
        assert!(!should_rotate(&cred, now));
        assert!(should_rotate(&cred, now + ChronoDuration::hours(2)));
        assert!(is_expired(&cred, now + ChronoDuration::hours(3)));
    }

    #[test]
    fn save_and_load_credential_mode_0600() {
        let dir = std::env::temp_dir().join(format!(
            "device-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("device.json");
        let (cred, _) = test_credential();
        save_credential(&path, &cred).unwrap();
        let mode = std::os::unix::fs::PermissionsExt::mode(
            &std::fs::metadata(&path).unwrap().permissions(),
        );
        assert_eq!(mode & 0o777, 0o600);
        let loaded = load_credential(&path).unwrap();
        assert_eq!(loaded.device_id, cred.device_id);
        assert_eq!(loaded.version, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn server_signature_roundtrip() {
        let (cred, s) = test_credential();
        let ts = 5;
        let nonce = "resp-nonce";
        let body = b"{\"ok\":true}";
        let msg = crate::canonical::response_canonical(200, body, ts, nonce, "req-nonce");
        let sig = b64(&sign_bytes(&s.sign_secret, msg.as_bytes()));
        let ok = verify_response(
            &cred.server_sign_key().unwrap(),
            200,
            body,
            ts,
            nonce,
            "req-nonce",
            &sig,
        )
        .unwrap();
        assert!(ok);
    }
}
