use thiserror::Error;

#[derive(Error, Debug)]
pub enum AuthError {
    #[error("OIDC config not found: tenant={tenant_id}, name={name}")]
    OidcConfigNotFound { tenant_id: i64, name: String },

    #[error("role not found: {0}")]
    RoleNotFound(String),

    #[error("role cycle detected: {0} would become ancestor of itself")]
    RoleCycle(String),

    #[error("role depth exceeded: max depth is 8")]
    RoleDepthExceeded,

    #[error("parent role must be in same tenant")]
    CrossTenantParent,

    #[error("self-parent not allowed")]
    SelfParent,

    #[error("database error: {0}")]
    Database(#[from] sea_orm::DbErr),

    #[error("crypto error: {0}")]
    Crypto(#[from] crypto::CryptoError),

    #[error("tenant error: {0}")]
    Tenant(#[from] tenant::TenantError),

    #[error("invalid argument: {0}")]
    InvalidArgument(String),

    #[error("no matching role for claims")]
    NoMatchingRole,

    #[error("insufficient permissions: required {required:?}")]
    InsufficientPermissions { required: Vec<String> },

    #[error("auth unavailable: {0}")]
    AuthUnavailable(String),

    #[error("jwks fetch failed: {0}")]
    JwksFetchFailed(String),

    #[error("jwt verification failed: {0}")]
    JwtVerificationFailed(String),

    #[error("unsupported algorithm: {0}")]
    UnsupportedAlgorithm(String),

    #[error("issuer mismatch: expected {expected}, got {actual}")]
    IssuerMismatch { expected: String, actual: String },

    #[error("audience mismatch: expected {expected}, got {actual}")]
    AudienceMismatch { expected: String, actual: String },

    #[error("jwt error: {0}")]
    Jwt(#[from] jsonwebtoken::errors::Error),
}

pub type Result<T> = std::result::Result<T, AuthError>;
