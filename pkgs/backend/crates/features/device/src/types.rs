//! Kiểu dữ liệu trao đổi giữa server, admin và client device.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub const CERT_PREFIX: &[u8] = b"cert-v1\n";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DeviceCertificate {
    pub v: u8,
    pub device_id: String,
    pub tenant_id: i64,
    pub version: i64,
    pub client_sign_pub: String,
    pub client_enc_pub: String,
    pub server_sign_pub: String,
    pub server_enc_pub: String,
    pub scopes: Vec<String>,
    pub not_before: DateTime<Utc>,
    pub refresh_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

impl DeviceCertificate {
    /// Bytes được ký bởi `server_sign_secret`.
    pub fn signing_payload(&self) -> Vec<u8> {
        let mut out = CERT_PREFIX.to_vec();
        out.extend_from_slice(&serde_json::to_vec(self).expect("certificate serializes"));
        out
    }
}

#[derive(Serialize, Deserialize, Debug)]
pub struct PairStartRequest {
    pub device_name: String,
    pub client_sign_pub: String,
    pub client_enc_pub: String,
    pub proof: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct PairStartResponse {
    pub pair_id: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: i64,
    pub interval: i64,
    pub server_sign_pub: String,
    pub server_enc_pub: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct PairTokenRequest {
    pub pair_id: String,
    pub device_code: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PairTokenResponse {
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub envelope: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certificate: Option<DeviceCertificate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_signature: Option<String>,
}

/// Kết quả poll pairing.
#[derive(Clone, Debug)]
pub enum PairPoll {
    Pending,
    Expired,
    Approved(Box<PairTokenResponse>),
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct EnrollPayload {
    pub certificate: DeviceCertificate,
    pub server_signature: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct RotateRequest {
    pub new_client_sign_pub: String,
    pub new_client_enc_pub: String,
}

#[derive(Deserialize, Debug)]
pub struct ApprovePairRequest {
    pub user_code: String,
    pub tenant_id: i64,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default)]
    pub ttl_secs: Option<i64>,
    #[serde(default)]
    pub refresh_before_secs: Option<i64>,
    #[serde(default)]
    pub overlap_secs: Option<i64>,
}

#[derive(Deserialize, Debug)]
pub struct PatchDeviceRequest {
    #[serde(default)]
    pub ttl_secs: Option<i64>,
    #[serde(default)]
    pub refresh_before_secs: Option<i64>,
    #[serde(default)]
    pub overlap_secs: Option<i64>,
}

#[derive(Serialize, Debug)]
pub struct DeviceSummary {
    pub id: String,
    pub tenant_id: i64,
    pub name: String,
    pub status: String,
    pub scopes: Vec<String>,
    pub approved_by: Option<String>,
    pub current_key_version: i64,
    pub ttl_secs: Option<i64>,
    pub refresh_before_secs: Option<i64>,
    pub overlap_secs: Option<i64>,
    pub refresh_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}
