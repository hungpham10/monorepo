use crate::error::AuthError;
use crate::rbac::AdminRbac;
use crate::verify::JwtVerifier;
use actix_web::body::MessageBody;
use actix_web::http::header::{HeaderValue, AUTHORIZATION, WWW_AUTHENTICATE};
use actix_web::http::StatusCode;
use actix_web::{
    dev::{Payload, ServiceRequest, ServiceResponse},
    web, Error, FromRequest, HttpMessage, HttpRequest, HttpResponse, ResponseError,
};
use std::collections::BTreeSet;
use std::future::{ready, Ready};
use std::sync::Arc;

/// Everything the HTTP layer needs to authenticate one admin request.
#[derive(Clone)]
pub struct AuthState {
    pub verifier: Arc<JwtVerifier>,
    pub rbac: Arc<AdminRbac>,
}

/// Authenticated admin principal.
#[derive(Debug, Clone)]
pub struct AdminUser {
    pub sub: String,
    pub roles: Vec<String>,
    pub permissions: BTreeSet<String>,
}

impl AdminUser {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.contains(permission)
    }

    /// 403 unless the principal holds `permission`.
    pub fn require(&self, permission: &str) -> Result<(), Error> {
        if self.has(permission) {
            Ok(())
        } else {
            Err(AuthHttpError::forbidden(format!(
                "missing permission {permission}"
            ))
            .into())
        }
    }
}

/// HTTP shape of an auth failure: status, optional `WWW-Authenticate`, message.
#[derive(Debug)]
pub struct AuthHttpError {
    status: StatusCode,
    message: String,
    bearer: bool,
}

impl AuthHttpError {
    fn unauthorized(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            message: message.into(),
            bearer: true,
        }
    }

    fn forbidden(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            message: message.into(),
            bearer: false,
        }
    }

    fn unavailable(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            message: message.into(),
            bearer: false,
        }
    }

    fn from_auth(err: AuthError) -> Self {
        match err {
            AuthError::AuthUnavailable(msg) | AuthError::JwksFetchFailed(msg) => {
                Self::unavailable(msg)
            }
            AuthError::NoMatchingRole | AuthError::InsufficientPermissions { .. } => {
                Self::forbidden(err.to_string())
            }
            other => Self::unauthorized(other.to_string()),
        }
    }
}

impl std::fmt::Display for AuthHttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl ResponseError for AuthHttpError {
    fn status_code(&self) -> StatusCode {
        self.status
    }

    fn error_response(&self) -> HttpResponse {
        let mut res = HttpResponse::build(self.status);
        if self.bearer {
            res.insert_header((WWW_AUTHENTICATE, HeaderValue::from_static("Bearer")));
        }
        res.body(self.message.clone())
    }
}

impl FromRequest for AdminUser {
    type Error = AuthHttpError;
    type Future = Ready<Result<Self, Self::Error>>;

    fn from_request(req: &HttpRequest, _payload: &mut Payload) -> Self::Future {
        // Actix gives no async context here; the JWT is verified by the
        // `admin_scope` wrapper, which then inserts `AdminUser`.
        let user = req.extensions().get::<AdminUser>().cloned();
        ready(user.ok_or_else(|| {
            AuthHttpError::unauthorized("request was not authenticated by admin_scope")
        }))
    }
}

/// Verify the bearer token and resolve its permissions.
pub async fn authenticate(state: &AuthState, token: &str) -> Result<AdminUser, AuthHttpError> {
    let claims = state
        .verifier
        .verify(token)
        .await
        .map_err(AuthHttpError::from_auth)?;

    let permissions = state
        .rbac
        .map_roles_to_permissions(&claims.roles)
        .map_err(AuthHttpError::from_auth)?;

    Ok(AdminUser {
        sub: claims.sub,
        roles: claims.roles,
        permissions,
    })
}

fn bearer_token(req: &HttpRequest) -> Result<&str, AuthHttpError> {
    let raw = req
        .headers()
        .get(AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .ok_or_else(|| AuthHttpError::unauthorized("missing Authorization header"))?;

    raw.strip_prefix("Bearer ")
        .ok_or_else(|| AuthHttpError::unauthorized("expected 'Bearer <token>'"))
}

/// Middleware guard for the admin scope. Verifies the JWT, inserts
/// `AdminUser` into request extensions, then continues.
pub async fn admin_scope<S, B>(req: ServiceRequest, svc: S) -> Result<ServiceResponse<B>, Error>
where
    S: actix_web::dev::Service<ServiceRequest, Response = ServiceResponse<B>, Error = Error>,
    B: MessageBody,
{
    let state = req
        .app_data::<web::Data<AuthState>>()
        .cloned()
        .ok_or_else(|| Error::from(AuthHttpError::unavailable("auth state not configured")))?;

    let token = bearer_token(req.request())?;
    let user = authenticate(state.get_ref(), token)
        .await
        .map_err(Error::from)?;

    req.extensions_mut().insert(user);
    svc.call(req).await
}