//! Device key auth: mỗi thiết bị tự sinh khóa (Ed25519 ký + X25519 mã hóa),
//! đăng ký một lần qua admin, sau đó tự ký từng request và tự xoay khóa
//! trước khi hết hạn.

pub mod canonical;
pub mod client;
pub mod config;
pub mod envelope;
pub mod keys;
pub mod routes;
pub mod store;
pub mod types;
pub mod verify;

pub use config::DeviceConfig;
pub use envelope::{Envelope, derive_key};
pub use keys::{ClientKeyMaterial, ServerKeyMaterial, generate_client_keys, generate_server_keys};
pub use store::DeviceService;
pub use verify::{DeviceHeaders, DevicePrincipal, DeviceVerifyError};

pub type Result<T> = std::result::Result<T, DeviceError>;

#[derive(Debug, thiserror::Error)]
pub enum DeviceError {
    #[error("database error: {0}")]
    Database(#[from] sea_orm::DbErr),

    #[error("crypto error: {0}")]
    Crypto(#[from] crypto::CryptoError),

    #[error("invalid key: {0}")]
    InvalidKey(String),

    #[error("invalid request: {0}")]
    InvalidRequest(String),

    #[error("unauthorized: {0}")]
    Unauthorized(String),

    #[error("forbidden: {0}")]
    Forbidden(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("conflict: {0}")]
    Conflict(String),

    #[error("expired: {0}")]
    Expired(String),

    #[error("replay: nonce already used")]
    Replay,

    #[error("rate limited: {0}")]
    RateLimited(String),
}
