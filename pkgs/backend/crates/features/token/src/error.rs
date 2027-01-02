use tenant::TenantError;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum TokenError {
    #[error("service token not found: tenant={tenant_id}, service={service}")]
    ServiceTokenNotFound { tenant_id: i64, service: String },

    #[error("user token not found or invalid")]
    UserTokenNotFound,

    #[error("user token expired")]
    TokenExpired,

    #[error("user token revoked")]
    TokenRevoked,

    #[error("token scope or usage limit exceeded")]
    TokenScopeDenied,

    #[error("crypto error: {0}")]
    Crypto(#[from] crypto::CryptoError),

    #[error("database error: {0}")]
    Database(#[from] sea_orm::DbErr),

    #[error("tenant error: {0}")]
    Tenant(#[from] TenantError),

    #[error("invalid token format")]
    InvalidTokenFormat,

    #[error("base64 decode error: {0}")]
    Base64Decode(#[from] base64::DecodeError),
}

pub type Result<T> = std::result::Result<T, TokenError>;
