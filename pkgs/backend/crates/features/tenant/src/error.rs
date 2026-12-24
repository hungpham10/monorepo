use thiserror::Error;

#[derive(Error, Debug)]
pub enum TenantError {
    #[error("tenant not found: {0}")]
    NotFound(String),

    #[error("host already exists: {0}")]
    HostExists(String),

    #[error("slug already exists for host: {0}")]
    SlugExists(String),

    #[error("invalid slug: {0} (must match ^[a-z0-9-]+$, max 63 chars)")]
    InvalidSlug(String),

    #[error("invalid host: {0} (must be lowercase, no port, no trailing dot)")]
    InvalidHost(String),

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

    #[error("invalid path prefix: {0} (must start and end with /)")]
    InvalidPathPrefix(String),

    #[error("invalid image path: {0}")]
    InvalidImagePath(String),

    #[error("reserved slug: {0}")]
    ReservedSlug(String),

    #[error("invalid argument: {0}")]
    InvalidArgument(String),

    #[error("OIDC config not found: tenant={tenant_id}, name={name}")]
    OidcNotFound { tenant_id: i64, name: String },

    #[error("token service not found: tenant={tenant_id}, service={service}")]
    TokenServiceNotFound { tenant_id: i64, service: String },

    #[error("crypto error: {0}")]
    Crypto(#[from] crypto::CryptoError),
}

pub type Result<T, E = TenantError> = std::result::Result<T, E>;
