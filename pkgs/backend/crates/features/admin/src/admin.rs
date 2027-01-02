//! Admin tenant lookup endpoints.
//!
//! Served on the public unix socket (`/var/run/backend.sock`) under
//! `/api/admin/v1/tenant/...`. nginx (`conf/nginx/vhost/04-api.conf`) calls
//! these to resolve a host to its tenant id and OIDC/JWT auth config before
//! proxying the request, mirroring `opsense-rs/crates/opsense/src/api/admin/v1.rs`.
//!
//! - `/tenant/{host}/id` returns a bare tenant id string.
//! - `/tenant/{host}/auth-config?name=...` returns
//!   `{ "auth": { ... } }` with decrypted secrets.
//!
//! Both are sensitive: they must stay on the internal unix socket and never
//! be exposed on the public TCP listener.

use std::collections::HashMap;
use std::sync::Arc;

use actix_web::{HttpResponse, web};
use auth::{Oidc, OidcColumn, OidcModel};
use crypto::{MasterKey, open};
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter};
use tenant::TenantStore;
use token::token_map;

/// `auth-config` response shape, matching what the nginx Lua expects:
/// it reads `tenant_config.auth.id` and the `*_secret` / `oidc_*` fields.
#[derive(serde::Serialize, Debug, Default)]
pub struct AuthConfig {
    pub id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jwt_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jwt_secret: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_secret: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oidc_issuer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oidc_client_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oidc_client_secret: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oidc_jwks_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oidc_expected_alg: Option<String>,
}

#[derive(serde::Serialize, Debug, Default)]
pub struct AdminResponse {
    pub auth: Option<AuthConfig>,
}

fn internal_error(message: &str) -> HttpResponse {
    HttpResponse::InternalServerError().json(serde_json::json!({ "error": message }))
}

fn not_found(message: &str) -> HttpResponse {
    HttpResponse::NotFound().json(serde_json::json!({ "error": message }))
}

/// Resolve a host to its tenant id (bare id string, as the Lua stores it).
pub async fn tenant_id(path: web::Path<String>, db: web::Data<DatabaseConnection>) -> HttpResponse {
    let host = path.into_inner();
    match TenantStore::new(db.get_ref().clone())
        .tenant_id_by_host(&host)
        .await
    {
        Ok(Some(id)) => HttpResponse::Ok().body(id.to_string()),
        Ok(None) => not_found(&format!("not found host {host}")),
        Err(error) => internal_error(&format!("get tenant id: {error}")),
    }
}

#[derive(serde::Deserialize)]
pub struct HostPath {
    pub host: String,
}

/// Querystring for `auth-config`: `?name=<oidc_name>`.
#[derive(serde::Deserialize)]
pub struct AuthConfigQuery {
    pub name: String,
}

/// Non-secret fields of the auth config for nginx. `id` is the tenant id the
/// edge injects as `X-Tenant-Id`, so it must not be the `sys_oidc` row id.
fn auth_config_from_row(tenant_id: i64, row: &OidcModel) -> AuthConfig {
    AuthConfig {
        id: tenant_id,
        jwt_mode: row.jwt_mode.clone(),
        oidc_issuer: row.oidc_issuer.clone(),
        oidc_client_id: row.oidc_client_id.clone(),
        oidc_jwks_url: row.oidc_jwks_url.clone(),
        oidc_expected_alg: row.oidc_expected_alg.clone(),
        ..Default::default()
    }
}

/// Return the decrypted OIDC/JWT auth config for one host + oidc name.
pub async fn tenant_auth_config(
    path: web::Path<HostPath>,
    query: web::Query<AuthConfigQuery>,
    db: web::Data<DatabaseConnection>,
) -> HttpResponse {
    let host = path.into_inner().host;
    let name = query.name.clone();
    let master_key = match MasterKey::from_env() {
        Ok(key) => key,
        Err(error) => return internal_error(&format!("MASTER_KEY unavailable: {error}")),
    };
    let store = TenantStore::new(db.get_ref().clone());

    let tenant_id = match store.tenant_id_by_host(&host).await {
        Ok(Some(id)) => id,
        Ok(None) => return not_found(&format!("not found host {host}")),
        Err(error) => return internal_error(&format!("get tenant id: {error}")),
    };

    let row = match Oidc::find()
        .filter(OidcColumn::TenantId.eq(tenant_id))
        .filter(OidcColumn::Name.eq(&name))
        .one(store.db())
        .await
    {
        Ok(row) => row,
        Err(error) => return internal_error(&format!("query sys_oidc: {error}")),
    };

    let Some(row) = row else {
        return not_found(&format!("not found host {host} for oidc {name}"));
    };

    let mut auth = auth_config_from_row(tenant_id, &row);
    auth.jwt_secret = decrypt_optional(store.db(), &master_key, tenant_id, row.jwt_secret).await;
    auth.session_secret =
        decrypt_optional(store.db(), &master_key, tenant_id, row.session_secret).await;
    auth.oidc_client_secret =
        decrypt_optional(store.db(), &master_key, tenant_id, row.oidc_client_secret).await;

    HttpResponse::Ok().json(AdminResponse { auth: Some(auth) })
}

/// Decrypt a `sys_token_map` row (referenced by id) for `tenant_id`.
///
/// The vault AAD is `{tenant_id}:{service}`; we read the stored `service` to
/// rebuild it, matching how `TokenStore::put_service_token` seals.
async fn decrypt_optional(
    db: &DatabaseConnection,
    master_key: &MasterKey,
    tenant_id: i64,
    token_id: Option<i64>,
) -> Option<String> {
    let token_id = token_id?;
    let record = token_map::Entity::find_by_id(token_id)
        .one(db)
        .await
        .ok()
        .flatten()?;
    if record.tenant_id != tenant_id {
        return None;
    }

    // Try the layouts in use by the two producers: our `TokenStore` seals with
    // AAD `{tenant_id}:{service}` and a version byte; the opsense CLI (and the
    // dev seed) seals with an empty AAD and no version byte. Try both AADs
    // against both layouts; the GCM tag decides.
    let aads: [Vec<u8>; 2] = [
        format!("{}:{}", tenant_id, record.service).into_bytes(),
        Vec::new(),
    ];
    for aad in aads {
        if let Ok(bytes) = open(master_key, &aad, &record.token) {
            return Some(String::from_utf8_lossy(&bytes).into_owned());
        }
    }
    None
}

/// Body of the internal base-token introspection endpoint.
#[derive(serde::Deserialize)]
pub struct IntrospectBody {
    pub token: String,
}

/// Resolve an `abt_*` user token for nginx (`conf/nginx/vhost/04-api.conf`).
///
/// Served on the public backend socket; nginx calls it with `X-Tenant-Id` and
/// `{ "token": "abt_..." }`. Fail-closed: any parsing/DB/validation error
/// returns `{ "active": false }` so the edge denies the request. Plaintext
/// tokens are never logged.
pub async fn token_introspect(
    req: actix_web::HttpRequest,
    body: web::Json<IntrospectBody>,
    db: web::Data<DatabaseConnection>,
) -> HttpResponse {
    let inactive = || HttpResponse::Ok().json(serde_json::json!({ "active": false }));
    let token = body.token.trim();
    if token.is_empty() {
        return inactive();
    }
    let Some(tenant_id) = req
        .headers()
        .get("X-Tenant-Id")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<i64>().ok())
    else {
        return inactive();
    };
    let Ok(master_key) = MasterKey::from_env() else {
        return inactive();
    };
    let store = token::TokenStore::new(db.get_ref().clone(), master_key, 0);
    match store.resolve_user_token(tenant_id, token).await {
        Ok(user_id) => HttpResponse::Ok().json(serde_json::json!({
            "active": true,
            "tenant_id": tenant_id,
            "user_id": user_id,
        })),
        Err(_) => inactive(),
    }
}

fn api_map_error(error: dynapi::DynApiError) -> HttpResponse {
    match error {
        dynapi::DynApiError::NotFound(message) => not_found(&message),
        other => HttpResponse::BadGateway()
            .json(serde_json::json!({ "error": format!("api-map failed: {other}") })),
    }
}

/// Generic `sys_api_map` executor: `GET /api/admin/v1/api-map/{id}`.
///
/// The tenant is resolved from `Host` (the same host nginx forwards from the
/// public request), so a row can only be read by its owning tenant. HTTP rows
/// return `{ "query": ... }`; rows with a `ws://`/`wss://` URL stream SSE.
async fn api_map(
    req: actix_web::HttpRequest,
    path: web::Path<i64>,
    query: web::Query<HashMap<String, String>>,
    db: web::Data<DatabaseConnection>,
    api: web::Data<Arc<dynapi::DynApiService>>,
) -> HttpResponse {
    let id = path.into_inner();
    let host = match req
        .headers()
        .get(actix_web::http::header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
    {
        Some(host) => host,
        None => return not_found("missing Host"),
    };
    let tenant_id = match TenantStore::new(db.get_ref().clone())
        .tenant_id_by_host(&host)
        .await
    {
        Ok(Some(id)) => id,
        Ok(None) => return not_found(&format!("not found host {host}")),
        Err(error) => return internal_error(&format!("get tenant id: {error}")),
    };

    let mut keys: Vec<&String> = query.keys().collect();
    keys.sort();
    let args: Vec<String> = keys.iter().filter_map(|k| query.get(*k).cloned()).collect();

    match api
        .open_stream_by_api_id(tenant_id, id, args.clone(), HashMap::new())
        .await
    {
        Ok(Some(stream)) => {
            return HttpResponse::Ok()
                .content_type("text/event-stream")
                .insert_header(("Cache-Control", "no-cache"))
                .insert_header(("X-Accel-Buffering", "no"))
                .streaming(stream);
        }
        Ok(None) => {}
        Err(error) => return api_map_error(error),
    }

    match api
        .perform_api_by_api_id(tenant_id, id, vec![], args, HashMap::new(), None)
        .await
    {
        Ok((data, _)) => HttpResponse::Ok().json(serde_json::json!({ "query": data })),
        Err(error) => api_map_error(error),
    }
}

/// Register the admin tenant/helper routes on the public app.
///
/// When `api_map` is `Some((db, registry))`, the generic
/// `GET /api/admin/v1/api-map/{id}` executor is mounted too.
pub fn configure(
    api_map_ctx: Option<(DatabaseConnection, Arc<dynapi::DynApiService>)>,
) -> impl Fn(&mut web::ServiceConfig) + Send + Sync + 'static {
    move |cfg: &mut web::ServiceConfig| {
        let mut scope = web::scope("/api/admin/v1")
            .route("/tenant/{host}/id", web::get().to(tenant_id))
            .route(
                "/tenant/{host}/auth-config",
                web::get().to(tenant_auth_config),
            )
            .route("/token/introspect", web::post().to(token_introspect));
        if let Some((db, api)) = api_map_ctx.clone() {
            scope = scope
                .app_data(web::Data::new(db))
                .app_data(web::Data::new(api))
                .route("/api-map/{id}", web::get().to(api_map));
        }
        cfg.service(scope);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_orm::prelude::DateTimeWithTimeZone;

    #[test]
    fn auth_config_omits_none_secrets() {
        let config = AuthConfig {
            id: 7,
            jwt_mode: Some("jwt".to_string()),
            ..Default::default()
        };
        let json = serde_json::to_value(&config).expect("serialize");
        assert_eq!(json["id"], 7);
        assert_eq!(json["jwt_mode"], "jwt");
        assert!(
            json.get("jwt_secret").is_none(),
            "None secrets must be omitted"
        );
    }

    #[test]
    fn auth_config_id_is_tenant_id_not_oidc_row_id() {
        let at: DateTimeWithTimeZone = Default::default();
        let row = OidcModel {
            id: 2,
            tenant_id: 1,
            name: "m2m".to_string(),
            jwt_mode: Some("jwks".to_string()),
            jwt_secret: None,
            oidc_jwks_url: None,
            oidc_issuer: None,
            oidc_client_id: None,
            oidc_client_secret: None,
            oidc_expected_alg: None,
            session_secret: None,
            created_at: at,
            updated_at: at,
        };
        let config = auth_config_from_row(1, &row);
        assert_eq!(
            config.id, 1,
            "nginx injects auth.id as X-Tenant-Id; it must be the tenant id"
        );
        assert_eq!(config.jwt_mode.as_deref(), Some("jwks"));
    }
}
