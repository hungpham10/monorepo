//! Authenticated admin HTTP routes (`/api/admin/v1/*`) on the dedicated Unix
//! socket (`/var/run/lazycat-admin.sock`, `ADMIN_SOCK` override).
//!
//! Every route is wrapped by `auth::admin_scope` (OIDC JWT + RBAC) and then
//! checks the specific permission it needs. Configuration mutations schedule
//! a debounced bundle export via [`AdminState::trigger`]; the manual
//! `POST /bundle/export` endpoint runs an export synchronously.

use std::collections::HashMap;
use std::sync::Arc;

use actix_web::middleware::from_fn;
use actix_web::{HttpResponse, web};
use auth::{AdminUser, AuthState};
use bundle::BundleError;
use data::bundle_generate::{ExportTrigger, Exporter};
use sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseConnection, ExecResult, QueryResult, Statement,
    TransactionTrait, Value,
};
use serde::Deserialize;

use crate::AdminServices;
use crate::ui::{doc_data_version, validate_screen_doc};

/// Runtime state shared by public helpers and the admin listener. When
/// `state`/`auth_state` is absent the route fails closed with `503`.
#[derive(Clone, Default)]
pub struct AdminRuntime {
    pub state: Option<Arc<AdminState>>,
    pub auth_state: Option<AuthState>,
}

impl AdminRuntime {
    pub fn new(
        services: Arc<AdminServices>,
        exporter: Arc<Exporter>,
        trigger: ExportTrigger,
    ) -> Self {
        Self {
            state: Some(Arc::new(AdminState {
                services,
                exporter,
                trigger,
            })),
            auth_state: None,
        }
    }

    pub fn with_auth_state(mut self, auth_state: Option<AuthState>) -> Self {
        self.auth_state = auth_state;
        self
    }
}

pub struct AdminState {
    pub services: Arc<AdminServices>,
    pub exporter: Arc<Exporter>,
    pub trigger: ExportTrigger,
}

fn v_str(s: impl Into<String>) -> Value {
    Value::String(Some(Box::new(s.into())))
}

fn v_i64(v: i64) -> Value {
    Value::BigInt(Some(v))
}

fn v_opt_i64(v: Option<i64>) -> Value {
    Value::BigInt(v)
}

fn v_f64(v: f64) -> Value {
    Value::Double(Some(v))
}

fn v_bool(v: bool) -> Value {
    Value::Bool(Some(v))
}

fn db_err(e: impl std::fmt::Display) -> HttpResponse {
    HttpResponse::InternalServerError().json(serde_json::json!({ "error": e.to_string() }))
}

fn bad_request(msg: impl Into<String>) -> HttpResponse {
    HttpResponse::BadRequest().json(serde_json::json!({ "error": msg.into() }))
}

fn not_found(msg: impl Into<String>) -> HttpResponse {
    HttpResponse::NotFound().json(serde_json::json!({ "error": msg.into() }))
}

fn unavailable(msg: &str) -> HttpResponse {
    HttpResponse::ServiceUnavailable().json(serde_json::json!({ "error": msg }))
}

#[allow(clippy::result_large_err)]
fn context(rt: &web::Data<AdminRuntime>) -> Result<Arc<AdminState>, HttpResponse> {
    rt.state
        .clone()
        .ok_or_else(|| unavailable("admin services unavailable"))
}

#[allow(clippy::result_large_err)]
fn require(user: &AdminUser, permission: &str) -> Result<(), HttpResponse> {
    if user.has(permission) {
        Ok(())
    } else {
        Err(HttpResponse::Forbidden()
            .json(serde_json::json!({ "error": format!("missing permission {permission}") })))
    }
}

async fn pg_exec<C: ConnectionTrait>(
    conn: &C,
    sql: &str,
    values: Vec<Value>,
) -> Result<ExecResult, String> {
    conn.execute(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        sql.to_string(),
        values,
    ))
    .await
    .map_err(|e| e.to_string())
}

async fn pg_all<C: ConnectionTrait>(
    conn: &C,
    sql: &str,
    values: Vec<Value>,
) -> Result<Vec<QueryResult>, String> {
    conn.query_all(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        sql.to_string(),
        values,
    ))
    .await
    .map_err(|e| e.to_string())
}

async fn pg_one<C: ConnectionTrait>(
    conn: &C,
    sql: &str,
    values: Vec<Value>,
) -> Result<Option<QueryResult>, String> {
    conn.query_one(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        sql.to_string(),
        values,
    ))
    .await
    .map_err(|e| e.to_string())
}

fn get_str(row: &QueryResult, col: &str) -> Result<String, String> {
    row.try_get("", col).map_err(|e| e.to_string())
}

fn get_i64(row: &QueryResult, col: &str) -> Result<i64, String> {
    row.try_get("", col).map_err(|e| e.to_string())
}

fn get_opt_i64(row: &QueryResult, col: &str) -> Result<Option<i64>, String> {
    row.try_get("", col).map_err(|e| e.to_string())
}

fn get_f64(row: &QueryResult, col: &str) -> Result<f64, String> {
    row.try_get("", col).map_err(|e| e.to_string())
}

fn get_bool(row: &QueryResult, col: &str) -> Result<bool, String> {
    row.try_get("", col).map_err(|e| e.to_string())
}

fn parse_json(text: &str) -> Result<serde_json::Value, String> {
    serde_json::from_str(text).map_err(|e| e.to_string())
}

/// Resolve a tenant id from `sys_tenant`, rejecting unknown ids.
async fn tenant_exists<C: ConnectionTrait>(conn: &C, tenant_id: i64) -> Result<bool, String> {
    Ok(pg_one(
        conn,
        "SELECT 1 AS one FROM sys_tenant WHERE id = $1",
        vec![v_i64(tenant_id)],
    )
    .await?
    .is_some())
}

async fn tenant_roles<C: ConnectionTrait>(
    conn: &C,
    tenant_id: i64,
) -> Result<Vec<(i64, String)>, String> {
    let rows = pg_all(
        conn,
        "SELECT id, name FROM sys_role WHERE tenant_id = $1 ORDER BY name",
        vec![v_i64(tenant_id)],
    )
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        out.push((get_i64(&r, "id")?, get_str(&r, "name")?));
    }
    Ok(out)
}

/// Resolve either a role id or role name to a role id belonging to the tenant.
#[allow(clippy::result_large_err)]
async fn resolve_role<C: ConnectionTrait>(
    conn: &C,
    tenant_id: i64,
    role_id: Option<i64>,
    role_name: Option<&str>,
) -> Result<Option<i64>, HttpResponse> {
    if let Some(id) = role_id {
        let roles = tenant_roles(conn, tenant_id)
            .await
            .map_err(|e| db_err(format!("load roles: {e}")))?;
        if roles.iter().any(|(rid, _)| *rid == id) {
            return Ok(Some(id));
        }
        return Err(bad_request(format!(
            "role id {id} not found in tenant {tenant_id}"
        )));
    }
    if let Some(name) = role_name {
        let roles = tenant_roles(conn, tenant_id)
            .await
            .map_err(|e| db_err(format!("load roles: {e}")))?;
        let Some((id, _)) = roles.into_iter().find(|(_, n)| n == name) else {
            return Err(bad_request(format!(
                "role \"{name}\" not found in tenant {tenant_id}"
            )));
        };
        return Ok(Some(id));
    }
    Ok(None)
}

// ============================================================
// Bundle export
// ============================================================

async fn export_bundle(rt: web::Data<AdminRuntime>, user: AdminUser) -> HttpResponse {
    if let Err(resp) = require(&user, "bundle:export") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    match state.exporter.export().await {
        Ok(outcome) => HttpResponse::Ok().json(serde_json::json!({
            "version": outcome.version,
            "changed": outcome.changed,
            "path": outcome.path,
        })),
        Err(e) => db_err(format!("bundle export failed: {e}")),
    }
}

// ============================================================
// Tenants
// ============================================================

async fn list_tenants(rt: web::Data<AdminRuntime>, user: AdminUser) -> HttpResponse {
    if let Err(resp) = require(&user, "tenant:read") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let rows = match pg_all(
        &state.services.db,
        "SELECT t.host, t.id, t.brand, t.static_cache_ttl_secs::bigint AS static_cache_ttl_secs, \
                t.theme::text AS theme, t.active, \
                COALESCE((SELECT s.slug FROM sys_host_slug s WHERE s.host = t.host ORDER BY s.slug LIMIT 1), '') AS slug \
         FROM sys_tenant t ORDER BY t.id",
        vec![],
    )
    .await
    {
        Ok(r) => r,
        Err(e) => return db_err(e),
    };
    let mut tenants = Vec::with_capacity(rows.len());
    for row in rows {
        let theme = match parse_json(&get_str(&row, "theme").unwrap_or_default()) {
            Ok(v) => v,
            Err(_) => serde_json::json!({}),
        };
        tenants.push(serde_json::json!({
            "id": get_i64(&row, "id").unwrap_or_default(),
            "host": get_str(&row, "host").unwrap_or_default(),
            "slug": get_str(&row, "slug").unwrap_or_default(),
            "brand": get_str(&row, "brand").unwrap_or_default(),
            "static_cache_ttl_secs": get_i64(&row, "static_cache_ttl_secs").unwrap_or(60),
            "theme": theme,
            "active": get_bool(&row, "active").unwrap_or(false),
        }));
    }
    HttpResponse::Ok().json(serde_json::json!({ "tenants": tenants }))
}

async fn get_tenant(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<i64>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "tenant:read") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let tenant_id = path.into_inner();
    let row = match pg_one(
        &state.services.db,
        "SELECT t.host, t.id, t.brand, t.static_cache_ttl_secs::bigint AS static_cache_ttl_secs, \
                t.theme::text AS theme, t.active, \
                COALESCE((SELECT s.slug FROM sys_host_slug s WHERE s.host = t.host ORDER BY s.slug LIMIT 1), '') AS slug \
         FROM sys_tenant t WHERE t.id = $1",
        vec![v_i64(tenant_id)],
    )
    .await
    {
        Ok(Some(r)) => r,
        Ok(None) => return not_found(format!("tenant {tenant_id} not found")),
        Err(e) => return db_err(e),
    };
    let theme = parse_json(&get_str(&row, "theme").unwrap_or_default())
        .unwrap_or_else(|_| serde_json::json!({}));
    HttpResponse::Ok().json(serde_json::json!({
        "id": get_i64(&row, "id").unwrap_or_default(),
        "host": get_str(&row, "host").unwrap_or_default(),
        "slug": get_str(&row, "slug").unwrap_or_default(),
        "brand": get_str(&row, "brand").unwrap_or_default(),
        "static_cache_ttl_secs": get_i64(&row, "static_cache_ttl_secs").unwrap_or(60),
        "theme": theme,
        "active": get_bool(&row, "active").unwrap_or(false),
    }))
}

#[derive(Debug, Deserialize)]
struct TenantBody {
    host: String,
    slug: Option<String>,
    #[serde(default)]
    brand: String,
    #[serde(default)]
    theme: Option<serde_json::Value>,
    #[serde(default = "default_true")]
    active: bool,
    /// TTL HTML/static cache (giây) theo tenant; bỏ trống khi update = giữ nguyên.
    #[serde(default)]
    static_cache_ttl_secs: Option<i64>,
}

fn default_true() -> bool {
    true
}

async fn put_tenant(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<i64>,
    body: web::Json<TenantBody>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "tenant:write") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let tenant_id = path.into_inner();
    let body = body.into_inner();
    if tenant_id <= 0 {
        return bad_request("tenant id must be > 0");
    }
    if let Err(e) = tenant::validate_host(&body.host) {
        return HttpResponse::UnprocessableEntity()
            .json(serde_json::json!({ "error": e.to_string() }));
    }
    let slug = body.slug.clone().unwrap_or_else(|| body.host.clone());
    if slug.chars().count() > 63
        || !slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return bad_request(format!("invalid slug \"{slug}\""));
    }
    if let Err(e) = tenant::validate_slug(&slug) {
        return bad_request(e.to_string());
    }
    if let Some(ttl) = body.static_cache_ttl_secs
        && !(0..=604_800).contains(&ttl)
    {
        return bad_request("static_cache_ttl_secs must be between 0 and 604800");
    }
    let theme = body.theme.unwrap_or_else(|| serde_json::json!({}));
    let theme_text = match serde_json::to_string(&theme) {
        Ok(t) => t,
        Err(e) => return bad_request(format!("theme JSON: {e}")),
    };

    let txn = match state.services.db.begin().await {
        Ok(t) => t,
        Err(e) => return db_err(e),
    };
    if let Err(e) = pg_exec(
        &txn,
        "SELECT pg_advisory_xact_lock($1)",
        vec![v_i64(tenant_id)],
    )
    .await
    {
        return db_err(e);
    }
    let host_owner = match pg_one(
        &txn,
        "SELECT id FROM sys_tenant WHERE host = $1 AND id <> $2",
        vec![v_str(body.host.clone()), v_i64(tenant_id)],
    )
    .await
    {
        Ok(r) => r,
        Err(e) => return db_err(e),
    };
    if let Some(row) = host_owner {
        let row_id = get_i64(&row, "id").unwrap_or_default();
        return HttpResponse::Conflict()
            .json(serde_json::json!({ "error": format!("host {} already belongs to tenant {row_id}", body.host) }));
    }
    let existing = match pg_one(
        &txn,
        "SELECT host, id FROM sys_tenant WHERE id = $1",
        vec![v_i64(tenant_id)],
    )
    .await
    {
        Ok(r) => r,
        Err(e) => return db_err(e),
    };
    if let Some(row) = existing {
        let old_host = get_str(&row, "host").unwrap_or_default();
        if old_host != body.host {
            if let Err(e) = pg_exec(
                &txn,
                "DELETE FROM sys_host_slug WHERE host = $1",
                vec![v_str(old_host.clone())],
            )
            .await
            {
                return db_err(e);
            }
            if let Err(e) = pg_exec(
                &txn,
                "UPDATE sys_tenant SET host = $1, brand = $2, theme = $3::jsonb, active = $4, \
                 static_cache_ttl_secs = COALESCE($6::int, static_cache_ttl_secs) WHERE id = $5",
                vec![
                    v_str(body.host.clone()),
                    v_str(body.brand.clone()),
                    v_str(theme_text.clone()),
                    v_bool(body.active),
                    v_i64(tenant_id),
                    v_opt_i64(body.static_cache_ttl_secs),
                ],
            )
            .await
            {
                return db_err(e);
            }
        } else if let Err(e) = pg_exec(
            &txn,
            "UPDATE sys_tenant SET brand = $1, theme = $2::jsonb, active = $3, \
             static_cache_ttl_secs = COALESCE($4::int, static_cache_ttl_secs) WHERE id = $5",
            vec![
                v_str(body.brand.clone()),
                v_str(theme_text.clone()),
                v_bool(body.active),
                v_opt_i64(body.static_cache_ttl_secs),
                v_i64(tenant_id),
            ],
        )
        .await
        {
            return db_err(e);
        }
        if let Err(e) = pg_exec(
            &txn,
            "DELETE FROM sys_host_slug WHERE host = $1",
            vec![v_str(body.host.clone())],
        )
        .await
        {
            return db_err(e);
        }
    } else if let Err(e) = pg_exec(
        &txn,
        "INSERT INTO sys_tenant (host, id, brand, theme, active, static_cache_ttl_secs) \
         VALUES ($1, $2, $3, $4::jsonb, $5, $6)",
        vec![
            v_str(body.host.clone()),
            v_i64(tenant_id),
            v_str(body.brand.clone()),
            v_str(theme_text),
            v_bool(body.active),
            v_i64(body.static_cache_ttl_secs.unwrap_or(60)),
        ],
    )
    .await
    {
        return db_err(e);
    }
    if let Err(e) = pg_exec(
        &txn,
        "INSERT INTO sys_host_slug (host, slug) VALUES ($1, $2) ON CONFLICT (host, slug) DO NOTHING",
        vec![v_str(body.host.clone()), v_str(slug)],
    )
    .await
    {
        return db_err(e);
    }
    if let Err(e) = txn.commit().await {
        return db_err(e);
    }
    state.trigger.notify();
    let static_cache_ttl_secs = pg_one(
        &state.services.db,
        "SELECT static_cache_ttl_secs::bigint AS static_cache_ttl_secs FROM sys_tenant WHERE id = $1",
        vec![v_i64(tenant_id)],
    )
    .await
    .ok()
    .flatten()
    .and_then(|row| get_i64(&row, "static_cache_ttl_secs").ok())
    .unwrap_or_else(|| body.static_cache_ttl_secs.unwrap_or(60));
    HttpResponse::Ok().json(serde_json::json!({
        "id": tenant_id,
        "host": body.host,
        "brand": body.brand,
        "active": body.active,
        "static_cache_ttl_secs": static_cache_ttl_secs,
    }))
}

// ============================================================
// Roles / role maps
// ============================================================

async fn list_roles(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<i64>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "tenant:read") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let tenant_id = path.into_inner();
    let roles = match state.services.auth_store.list_roles(tenant_id).await {
        Ok(r) => r,
        Err(e) => return db_err(e),
    };
    let maps = match state.services.auth_store.list_role_maps(tenant_id).await {
        Ok(r) => r,
        Err(e) => return db_err(e),
    };
    HttpResponse::Ok().json(serde_json::json!({
        "roles": roles.iter().map(|r| serde_json::json!({
            "id": r.id,
            "name": r.name,
            "parent_id": r.parent_id,
            "permissions": r.permissions,
        })).collect::<Vec<_>>(),
        "role_maps": maps.iter().map(|m| serde_json::json!({
            "id": m.id,
            "oidc_claim": m.oidc_claim,
            "claim_value": m.claim_value,
            "role_id": m.role_id,
        })).collect::<Vec<_>>(),
    }))
}

#[derive(Debug, Deserialize)]
struct RoleBody {
    #[serde(default)]
    parent_id: Option<i64>,
    #[serde(default)]
    parent: Option<String>,
    #[serde(default)]
    permissions: Option<serde_json::Value>,
}

async fn put_role(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<(i64, String)>,
    body: web::Json<RoleBody>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "rbac:manage") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let (tenant_id, name) = path.into_inner();
    if name.trim().is_empty() {
        return bad_request("role name must not be empty");
    }
    let body = body.into_inner();
    let parent_id = if body.parent_id.is_some() || body.parent.is_some() {
        match resolve_role(
            &state.services.db,
            tenant_id,
            body.parent_id,
            body.parent.as_deref(),
        )
        .await
        {
            Ok(id) => id,
            Err(resp) => return resp,
        }
    } else {
        None
    };
    let permissions = body.permissions.unwrap_or_else(|| serde_json::json!([]));
    if !permissions.is_array()
        || permissions
            .as_array()
            .is_some_and(|arr| arr.iter().any(|v| !v.is_string()))
    {
        return HttpResponse::UnprocessableEntity()
            .json(serde_json::json!({ "error": "permissions must be an array of strings" }));
    }
    match state
        .services
        .auth_store
        .upsert_role(tenant_id, name.clone(), parent_id, permissions)
        .await
    {
        Ok(_) => {
            state.trigger.notify();
            HttpResponse::Ok().json(serde_json::json!({ "name": name, "parent_id": parent_id }))
        }
        Err(e) => {
            HttpResponse::UnprocessableEntity().json(serde_json::json!({ "error": e.to_string() }))
        }
    }
}

async fn delete_role(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<(i64, String)>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "rbac:manage") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let (tenant_id, name) = path.into_inner();
    match state
        .services
        .auth_store
        .delete_role(tenant_id, &name)
        .await
    {
        Ok(()) => {
            state.trigger.notify();
            HttpResponse::Ok().json(serde_json::json!({ "deleted": true }))
        }
        Err(e) => not_found(e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct RoleMapBody {
    #[serde(default)]
    role_id: Option<i64>,
    #[serde(default)]
    role: Option<String>,
}

async fn put_role_map(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<(i64, String, String)>,
    body: web::Json<RoleMapBody>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "rbac:manage") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let (tenant_id, claim, value) = path.into_inner();
    let body = body.into_inner();
    let role_id = match resolve_role(
        &state.services.db,
        tenant_id,
        body.role_id,
        body.role.as_deref(),
    )
    .await
    {
        Ok(Some(id)) => id,
        Ok(None) => return bad_request("role_id or role is required"),
        Err(resp) => return resp,
    };
    match state
        .services
        .auth_store
        .upsert_role_map(tenant_id, claim.clone(), value.clone(), role_id)
        .await
    {
        Ok(_) => {
            state.trigger.notify();
            HttpResponse::Ok().json(serde_json::json!({
                "oidc_claim": claim,
                "claim_value": value,
                "role_id": role_id,
            }))
        }
        Err(e) => {
            HttpResponse::UnprocessableEntity().json(serde_json::json!({ "error": e.to_string() }))
        }
    }
}

async fn delete_role_map(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<(i64, String, String)>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "rbac:manage") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let (tenant_id, claim, value) = path.into_inner();
    match pg_exec(
        &state.services.db,
        "DELETE FROM sys_role_map WHERE tenant_id = $1 AND oidc_claim = $2 AND claim_value = $3",
        vec![v_i64(tenant_id), v_str(claim), v_str(value)],
    )
    .await
    {
        Ok(_) => {
            state.trigger.notify();
            HttpResponse::Ok().json(serde_json::json!({ "deleted": true }))
        }
        Err(e) => db_err(e),
    }
}

// ============================================================
// OIDC
// ============================================================

async fn get_oidc(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<(i64, String)>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "tenant:read") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let (tenant_id, name) = path.into_inner();
    match state
        .services
        .auth_store
        .oidc_config(tenant_id, &name)
        .await
    {
        Ok(Some(row)) => HttpResponse::Ok().json(serde_json::json!({
            "id": row.id,
            "tenant_id": row.tenant_id,
            "name": row.name,
            "jwt_mode": row.jwt_mode,
            "jwt_secret": row.jwt_secret,
            "oidc_jwks_url": row.oidc_jwks_url,
            "oidc_issuer": row.oidc_issuer,
            "oidc_client_id": row.oidc_client_id,
            "oidc_client_secret": row.oidc_client_secret,
            "oidc_expected_alg": row.oidc_expected_alg,
            "session_secret": row.session_secret,
        })),
        Ok(None) => not_found(format!("oidc \"{name}\" not found for tenant {tenant_id}")),
        Err(e) => db_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct OidcBody {
    #[serde(default)]
    jwt_mode: Option<String>,
    #[serde(default)]
    jwt_secret: Option<serde_json::Value>,
    #[serde(default)]
    oidc_jwks_url: Option<String>,
    #[serde(default)]
    oidc_issuer: Option<String>,
    #[serde(default)]
    oidc_client_id: Option<String>,
    #[serde(default)]
    oidc_client_secret: Option<serde_json::Value>,
    #[serde(default)]
    oidc_expected_alg: Option<String>,
    #[serde(default)]
    session_secret: Option<serde_json::Value>,
    /// Plaintext secret convenience fields; sealed into the vault with
    /// `oidc:<name>:<slot>` service names.
    #[serde(default)]
    client_secret: Option<String>,
    #[serde(default)]
    session_secret_plaintext: Option<String>,
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::result_large_err)]
async fn resolve_oidc_secret(
    db: &DatabaseConnection,
    store: &token::TokenStore,
    tenant_id: i64,
    name: &str,
    slot: &str,
    field: Option<serde_json::Value>,
    plain: Option<String>,
    existing: Option<i64>,
) -> Result<Option<i64>, HttpResponse> {
    let service = format!("oidc:{name}:{slot}");
    if let Some(str_val) = field.as_ref().and_then(|v| v.as_str()) {
        store
            .put_service_token(tenant_id, &service, str_val.as_bytes())
            .await
            .map_err(|e| db_err(format!("seal {service}: {e}")))?;
        let row = pg_one(
            db,
            "SELECT id FROM sys_token_map WHERE tenant_id = $1 AND service = $2",
            vec![v_i64(tenant_id), v_str(service)],
        )
        .await
        .map_err(db_err)?
        .ok_or_else(|| db_err("sealed token row missing"))?;
        return Ok(Some(get_i64(&row, "id").map_err(db_err)?));
    }
    if let Some(plaintext) = plain {
        store
            .put_service_token(tenant_id, &service, plaintext.as_bytes())
            .await
            .map_err(|e| db_err(format!("seal {service}: {e}")))?;
        let row = pg_one(
            db,
            "SELECT id FROM sys_token_map WHERE tenant_id = $1 AND service = $2",
            vec![v_i64(tenant_id), v_str(service)],
        )
        .await
        .map_err(db_err)?
        .ok_or_else(|| db_err("sealed token row missing"))?;
        return Ok(Some(get_i64(&row, "id").map_err(db_err)?));
    }
    if let Some(v) = field {
        if v.is_null() {
            return Ok(None);
        }
        if let Some(id) = v.as_i64() {
            return Ok(Some(id));
        }
        return Err(bad_request(format!("{slot} must be a token id or string")));
    }
    Ok(existing)
}

async fn put_oidc(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<(i64, String)>,
    body: web::Json<OidcBody>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "tenant:write") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let (tenant_id, name) = path.into_inner();
    let body = body.into_inner();
    let existing = match state
        .services
        .auth_store
        .oidc_config(tenant_id, &name)
        .await
    {
        Ok(row) => row,
        Err(e) => return db_err(e),
    };

    let client_secret = match resolve_oidc_secret(
        &state.services.db,
        &state.services.tokens.store,
        tenant_id,
        &name,
        "client_secret",
        body.oidc_client_secret,
        body.client_secret,
        existing.as_ref().and_then(|r| r.oidc_client_secret),
    )
    .await
    {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let session_secret = match resolve_oidc_secret(
        &state.services.db,
        &state.services.tokens.store,
        tenant_id,
        &name,
        "session_secret",
        body.session_secret,
        body.session_secret_plaintext,
        existing.as_ref().and_then(|r| r.session_secret),
    )
    .await
    {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let jwt_secret = match body.jwt_secret {
        Some(v) if v.is_null() => None,
        Some(v) => v.as_i64(),
        None => existing.as_ref().and_then(|r| r.jwt_secret),
    };

    let jwks_url = body
        .oidc_jwks_url
        .or_else(|| existing.as_ref().and_then(|r| r.oidc_jwks_url.clone()));
    let issuer = body
        .oidc_issuer
        .or_else(|| existing.as_ref().and_then(|r| r.oidc_issuer.clone()));
    let client_id = body
        .oidc_client_id
        .or_else(|| existing.as_ref().and_then(|r| r.oidc_client_id.clone()));
    let expected_alg = body
        .oidc_expected_alg
        .or_else(|| existing.as_ref().and_then(|r| r.oidc_expected_alg.clone()))
        .or_else(|| Some("RS256".to_string()));
    let jwt_mode = body
        .jwt_mode
        .or_else(|| existing.as_ref().and_then(|r| r.jwt_mode.clone()));

    match state
        .services
        .auth_store
        .upsert_oidc(
            tenant_id,
            name.clone(),
            jwt_mode,
            jwt_secret,
            jwks_url,
            issuer,
            client_id,
            client_secret,
            expected_alg,
            session_secret,
        )
        .await
    {
        Ok(row) => {
            state.trigger.notify();
            HttpResponse::Ok().json(serde_json::json!({
                "id": row.id,
                "tenant_id": row.tenant_id,
                "name": row.name,
                "jwt_mode": row.jwt_mode,
                "oidc_jwks_url": row.oidc_jwks_url,
                "oidc_issuer": row.oidc_issuer,
                "oidc_client_id": row.oidc_client_id,
                "oidc_expected_alg": row.oidc_expected_alg,
                "oidc_client_secret": row.oidc_client_secret,
                "session_secret": row.session_secret,
            }))
        }
        Err(e) => {
            HttpResponse::UnprocessableEntity().json(serde_json::json!({ "error": e.to_string() }))
        }
    }
}

// ============================================================
// Service / user tokens
// ============================================================

async fn list_tokens(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<i64>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "token:read") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let tenant_id = path.into_inner();
    match state
        .services
        .tokens
        .store
        .list_service_tokens(tenant_id)
        .await
    {
        Ok(services) => HttpResponse::Ok().json(serde_json::json!({
            "tenant_id": tenant_id,
            "services": services,
            "tokens": services,
        })),
        Err(e) => db_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct ServiceTokenBody {
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    value: Option<String>,
    #[serde(default)]
    plaintext: Option<String>,
}

async fn put_token(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<(i64, String)>,
    body: web::Json<serde_json::Value>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "token:write") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let (tenant_id, service) = path.into_inner();
    let raw = body.into_inner();
    let plaintext = if let Some(s) = raw.as_str() {
        s.to_string()
    } else if let Ok(parsed) = serde_json::from_value::<ServiceTokenBody>(raw.clone()) {
        parsed
            .token
            .or(parsed.value)
            .or(parsed.plaintext)
            .unwrap_or_default()
    } else {
        String::new()
    };
    if plaintext.is_empty() {
        return bad_request("token plaintext is required");
    }
    match state
        .services
        .tokens
        .store
        .put_service_token(tenant_id, &service, plaintext.as_bytes())
        .await
    {
        Ok(()) => {
            state.trigger.notify();
            HttpResponse::Ok().json(serde_json::json!({ "ok": true, "service": service }))
        }
        Err(e) => db_err(e),
    }
}

async fn delete_token(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<(i64, String)>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "token:write") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let (tenant_id, service) = path.into_inner();
    match state
        .services
        .tokens
        .store
        .delete_service_token(tenant_id, &service)
        .await
    {
        Ok(()) => {
            state.trigger.notify();
            HttpResponse::Ok().json(serde_json::json!({ "deleted": true }))
        }
        Err(e) => db_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct IssueTokenBody {
    #[serde(default)]
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
}

async fn issue_user_token(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<(i64, String)>,
    body: web::Json<IssueTokenBody>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "token:write") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let (tenant_id, user_id) = path.into_inner();
    match state
        .services
        .tokens
        .store
        .issue_user_token(tenant_id, &user_id, body.expires_at)
        .await
    {
        Ok((token, token_hash, expires_at)) => HttpResponse::Ok().json(serde_json::json!({
            "token": token,
            "token_hash": token_hash,
            "expires_at": expires_at,
            "user_id": user_id,
        })),
        Err(e) => db_err(e),
    }
}

async fn revoke_user_token(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<i64>,
    body: web::Json<IntrospectTokenBody>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "token:write") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let tenant_id = path.into_inner();
    match state
        .services
        .tokens
        .store
        .revoke_user_token(tenant_id, &body.token)
        .await
    {
        Ok(()) => HttpResponse::Ok().json(serde_json::json!({ "revoked": true })),
        Err(e) => not_found(e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct IntrospectTokenBody {
    token: String,
}

// ============================================================
// Devices (key auth)
// ============================================================

fn device_error(e: device::DeviceError) -> HttpResponse {
    match e {
        device::DeviceError::InvalidRequest(m) | device::DeviceError::InvalidKey(m) => {
            bad_request(m)
        }
        device::DeviceError::Unauthorized(m) | device::DeviceError::Forbidden(m) => {
            HttpResponse::Forbidden().json(serde_json::json!({ "error": m }))
        }
        device::DeviceError::NotFound(m) => not_found(m),
        device::DeviceError::Conflict(m) => {
            HttpResponse::Conflict().json(serde_json::json!({ "error": m }))
        }
        device::DeviceError::Expired(m) => {
            HttpResponse::Gone().json(serde_json::json!({ "error": m }))
        }
        device::DeviceError::Replay => bad_request("nonce replay"),
        device::DeviceError::RateLimited(m) => {
            HttpResponse::TooManyRequests().json(serde_json::json!({ "error": m }))
        }
        device::DeviceError::Database(e) => db_err(format!("device database: {e}")),
        device::DeviceError::Crypto(e) => db_err(format!("device crypto: {e}")),
    }
}

async fn list_devices(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    query: web::Query<HashMap<String, String>>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "device:read") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let tenant_id = query.get("tenant_id").and_then(|v| v.parse::<i64>().ok());
    match state.services.devices.list_devices(tenant_id).await {
        Ok(devices) => HttpResponse::Ok().json(serde_json::json!({ "devices": devices })),
        Err(e) => device_error(e),
    }
}

async fn approve_device_pair(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    body: web::Json<device::types::ApprovePairRequest>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "device:write") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    match state
        .services
        .devices
        .approve_pair(
            &body.user_code,
            body.tenant_id,
            &body.scopes,
            body.ttl_secs,
            body.refresh_before_secs,
            body.overlap_secs,
            &user.sub,
        )
        .await
    {
        Ok(pair_id) => HttpResponse::Ok().json(serde_json::json!({
            "approved": true,
            "pair_id": pair_id,
            "tenant_id": body.tenant_id,
            "scopes": body.scopes,
        })),
        Err(e) => device_error(e),
    }
}

async fn revoke_device(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<String>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "device:write") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    match state.services.devices.revoke_device(&path, None).await {
        Ok(()) => HttpResponse::Ok().json(serde_json::json!({ "revoked": true })),
        Err(e) => device_error(e),
    }
}

async fn patch_device(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<String>,
    body: web::Json<device::types::PatchDeviceRequest>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "device:write") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    match state
        .services
        .devices
        .patch_device(&path, None, &body)
        .await
    {
        Ok(()) => HttpResponse::Ok().json(serde_json::json!({ "updated": true })),
        Err(e) => device_error(e),
    }
}

// ============================================================
// Sitemap
// ============================================================

#[derive(Debug, Deserialize)]
struct SitemapEntryBody {
    loc: String,
    #[serde(default = "default_freq")]
    freq: String,
    #[serde(default = "default_priority")]
    priority: f64,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    required_role_id: Option<i64>,
    #[serde(default)]
    required_role: Option<String>,
}

fn default_freq() -> String {
    "weekly".into()
}

fn default_priority() -> f64 {
    0.5
}

fn sitemap_list(body: &serde_json::Value) -> Result<Vec<SitemapEntryBody>, String> {
    let arr = if let Some(a) = body.as_array() {
        a
    } else if let Some(a) = body.get("entries").and_then(|v| v.as_array()) {
        a
    } else {
        return Err("body must be an array or { entries: [...] }".into());
    };
    arr.iter()
        .map(|v| serde_json::from_value::<SitemapEntryBody>(v.clone()).map_err(|e| e.to_string()))
        .collect()
}

async fn list_sitemap(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<i64>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "tenant:read") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let tenant_id = path.into_inner();
    let rows = match pg_all(
        &state.services.db,
        "SELECT loc, freq, priority, hidden, required_role_id FROM sys_sitemap WHERE tenant_id = $1 ORDER BY loc",
        vec![v_i64(tenant_id)],
    )
    .await
    {
        Ok(r) => r,
        Err(e) => return db_err(e),
    };
    let entries: Vec<_> = rows
        .iter()
        .map(|r| {
            serde_json::json!({
                "loc": get_str(r, "loc").unwrap_or_default(),
                "freq": get_str(r, "freq").unwrap_or_default(),
                "priority": get_f64(r, "priority").unwrap_or(0.5),
                "hidden": get_bool(r, "hidden").unwrap_or(false),
                "required_role_id": get_opt_i64(r, "required_role_id").unwrap_or(None),
            })
        })
        .collect();
    HttpResponse::Ok().json(serde_json::json!({ "entries": entries }))
}

async fn put_sitemap(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<i64>,
    body: web::Json<serde_json::Value>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "tenant:write") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let tenant_id = path.into_inner();
    let entries = match sitemap_list(&body) {
        Ok(e) => e,
        Err(e) => return bad_request(e),
    };
    let mut resolved = Vec::with_capacity(entries.len());
    for entry in entries {
        if !entry.loc.starts_with('/') {
            return HttpResponse::UnprocessableEntity()
                .json(serde_json::json!({ "error": format!("loc \"{}\" must start with '/'", entry.loc) }));
        }
        if !(0.0..=1.0).contains(&entry.priority) {
            return HttpResponse::UnprocessableEntity()
                .json(serde_json::json!({ "error": "priority must be in 0..=1" }));
        }
        let role_id = match resolve_role(
            &state.services.db,
            tenant_id,
            entry.required_role_id,
            entry.required_role.as_deref(),
        )
        .await
        {
            Ok(id) => id,
            Err(resp) => return resp,
        };
        if entry.hidden && role_id.is_none() {
            return HttpResponse::UnprocessableEntity().json(serde_json::json!({
                "error": "hidden sitemap entry requires a required_role_id or required_role"
            }));
        }
        resolved.push((entry, role_id));
    }

    let txn = match state.services.db.begin().await {
        Ok(t) => t,
        Err(e) => return db_err(e),
    };
    if let Err(e) = pg_exec(
        &txn,
        "SELECT pg_advisory_xact_lock($1)",
        vec![v_i64(tenant_id)],
    )
    .await
    {
        return db_err(e);
    }
    if let Err(e) = pg_exec(
        &txn,
        "DELETE FROM sys_sitemap WHERE tenant_id = $1",
        vec![v_i64(tenant_id)],
    )
    .await
    {
        return db_err(e);
    }
    for (entry, role_id) in &resolved {
        if let Err(e) = pg_exec(
            &txn,
            "INSERT INTO sys_sitemap (tenant_id, loc, freq, priority, hidden, required_role_id) \
             VALUES ($1, $2, $3, $4, $5, $6)",
            vec![
                v_i64(tenant_id),
                v_str(entry.loc.clone()),
                v_str(entry.freq.clone()),
                v_f64(entry.priority),
                v_bool(entry.hidden),
                v_opt_i64(*role_id),
            ],
        )
        .await
        {
            return db_err(e);
        }
    }
    if let Err(e) = txn.commit().await {
        return db_err(e);
    }
    state.trigger.notify();
    HttpResponse::Ok().json(serde_json::json!({
        "entries": resolved.iter().map(|(e, rid)| serde_json::json!({
            "loc": e.loc,
            "freq": e.freq,
            "priority": e.priority,
            "hidden": e.hidden,
            "required_role_id": rid,
        })).collect::<Vec<_>>(),
    }))
}

// ============================================================
// Filemap
// ============================================================

#[derive(Debug, Deserialize)]
struct FileRuleBody {
    src: String,
    dest: String,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    required_role_id: Option<i64>,
    #[serde(default)]
    required_role: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FileListQuery {
    #[serde(default)]
    prefix: Option<String>,
}

const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const IMAGE_UPDATE_CACHE: &str = "public, max-age=86400, immutable";
const IMAGE_REDIRECT_CACHE: &str = "public, max-age=300";

fn image_etag(key: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("W/\"{hash:x}\"")
}

fn redirect_allowlist() -> Vec<String> {
    std::env::var("IMAGE_REDIRECT_HOSTS")
        .ok()
        .map(|value| {
            value
                .split(',')
                .map(|host| host.trim().to_string())
                .filter(|host| !host.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn validate_redirect_target(url: &str) -> Result<(), String> {
    bundle::validate_redirect_url_with_allowlist(url, &redirect_allowlist())
}

fn parse_file_mode(raw: Option<&str>) -> Result<bundle::FileMode, String> {
    match raw.map(str::trim).unwrap_or("s3") {
        "" | "s3" => Ok(bundle::FileMode::S3),
        "redirect" => Ok(bundle::FileMode::Redirect),
        other => Err(format!(
            "invalid filemap mode \"{other}\": must be \"s3\" or \"redirect\""
        )),
    }
}

fn allowed_image_mime(content_type: &str) -> Option<&'static str> {
    let mime = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match mime.as_str() {
        "image/webp" => Some("image/webp"),
        "image/jpeg" => Some("image/jpeg"),
        "image/png" => Some("image/png"),
        "image/avif" => Some("image/avif"),
        "image/gif" => Some("image/gif"),
        _ => None,
    }
}

fn files_list(body: &serde_json::Value) -> Result<Vec<FileRuleBody>, String> {
    let arr = if let Some(a) = body.as_array() {
        a
    } else if let Some(a) = body.get("files").and_then(|v| v.as_array()) {
        a
    } else {
        return Err("body must be an array or { files: [...] }".into());
    };
    arr.iter()
        .map(|v| serde_json::from_value::<FileRuleBody>(v.clone()).map_err(|e| e.to_string()))
        .collect()
}

async fn list_files(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<i64>,
    query: web::Query<FileListQuery>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "file:read") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let tenant_id = path.into_inner();
    let prefix = query.prefix.clone().unwrap_or_default();
    if !prefix.is_empty() && !prefix.starts_with('/') {
        return bad_request("prefix must start with '/'");
    }
    let rows = match pg_all(
        &state.services.db,
        "SELECT src, dest, mode, required_role_id FROM sys_filemap \
         WHERE tenant_id = $1 AND ($2 = '' OR starts_with(src, $2)) \
         ORDER BY LENGTH(src) DESC, src",
        vec![v_i64(tenant_id), v_str(prefix)],
    )
    .await
    {
        Ok(r) => r,
        Err(e) => return db_err(e),
    };
    let files: Vec<_> = rows
        .iter()
        .map(|r| {
            serde_json::json!({
                "src": get_str(r, "src").unwrap_or_default(),
                "dest": get_str(r, "dest").unwrap_or_default(),
                "mode": get_str(r, "mode").unwrap_or_else(|_| "s3".to_string()),
                "required_role_id": get_opt_i64(r, "required_role_id").unwrap_or(None),
            })
        })
        .collect();
    HttpResponse::Ok().json(serde_json::json!({ "files": files }))
}

/// Validate one filemap entry. Prefix rules are S3-only; exact file rules may
/// be S3 (relative key) or redirect (public http/https URL).
fn validate_file_entry(src: &str, dest: &str, mode: bundle::FileMode) -> Result<(), String> {
    let is_prefix = src.ends_with('/');
    if is_prefix {
        if let Err(error) = tenant::validate_path_prefix(src) {
            return Err(error.to_string());
        }
        if mode == bundle::FileMode::Redirect {
            return Err(format!(
                "invalid filemap src \"{src}\": redirect requires an exact file path"
            ));
        }
    } else if let Err(error) = tenant::validate_image_path(src) {
        return Err(error.to_string());
    }
    if src.contains("..") {
        return Err(format!(
            "invalid filemap src \"{src}\": must not contain \"..\""
        ));
    }
    match mode {
        bundle::FileMode::S3 => {
            if dest.trim().is_empty() {
                return Err("invalid filemap dest: must not be empty".to_string());
            }
            if dest.contains("..") {
                return Err(format!(
                    "invalid filemap dest \"{dest}\": must not contain \"..\""
                ));
            }
            if dest.starts_with('/') {
                return Err(format!(
                    "invalid filemap dest \"{dest}\": must be a relative S3 key"
                ));
            }
        }
        bundle::FileMode::Redirect => validate_redirect_target(dest)?,
    }
    Ok(())
}

fn file_mode_text(mode: bundle::FileMode) -> &'static str {
    match mode {
        bundle::FileMode::S3 => "s3",
        bundle::FileMode::Redirect => "redirect",
    }
}

async fn put_files(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<i64>,
    body: web::Json<serde_json::Value>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "file:write") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let tenant_id = path.into_inner();
    let files = match files_list(&body) {
        Ok(f) => f,
        Err(e) => return bad_request(e),
    };
    let mut resolved = Vec::with_capacity(files.len());
    for file in files {
        let mode = match parse_file_mode(file.mode.as_deref()) {
            Ok(mode) => mode,
            Err(error) => {
                return HttpResponse::UnprocessableEntity()
                    .json(serde_json::json!({ "error": error }));
            }
        };
        if let Err(error) = validate_file_entry(&file.src, &file.dest, mode) {
            return HttpResponse::UnprocessableEntity().json(serde_json::json!({ "error": error }));
        }
        let role_id = match resolve_role(
            &state.services.db,
            tenant_id,
            file.required_role_id,
            file.required_role.as_deref(),
        )
        .await
        {
            Ok(id) => id,
            Err(resp) => return resp,
        };
        resolved.push((file, mode, role_id));
    }
    let txn = match state.services.db.begin().await {
        Ok(t) => t,
        Err(e) => return db_err(e),
    };
    if let Err(e) = pg_exec(
        &txn,
        "SELECT pg_advisory_xact_lock($1)",
        vec![v_i64(tenant_id)],
    )
    .await
    {
        return db_err(e);
    }
    if let Err(e) = pg_exec(
        &txn,
        "DELETE FROM sys_filemap WHERE tenant_id = $1",
        vec![v_i64(tenant_id)],
    )
    .await
    {
        return db_err(e);
    }
    for (file, mode, role_id) in &resolved {
        if let Err(e) = pg_exec(
            &txn,
            "INSERT INTO sys_filemap (tenant_id, src, dest, mode, required_role_id) \
             VALUES ($1, $2, $3, $4, $5)",
            vec![
                v_i64(tenant_id),
                v_str(file.src.clone()),
                v_str(file.dest.clone()),
                v_str(file_mode_text(*mode)),
                v_opt_i64(*role_id),
            ],
        )
        .await
        {
            return db_err(e);
        }
    }
    if let Err(e) = txn.commit().await {
        return db_err(e);
    }
    state.trigger.notify();
    HttpResponse::Ok().json(serde_json::json!({
        "files": resolved.iter().map(|(f, mode, rid)| serde_json::json!({
            "src": f.src,
            "dest": f.dest,
            "mode": file_mode_text(*mode),
            "required_role_id": rid,
        })).collect::<Vec<_>>(),
    }))
}

/// Resolve an exact image path through the S3 prefix rules and return the
/// object key. The key is always derived from `sys_filemap`, never from the
/// request.
async fn resolve_upload_key(
    db: &DatabaseConnection,
    tenant_id: i64,
    src: &str,
) -> Result<Option<String>, String> {
    let row = pg_one(
        db,
        "SELECT src, dest FROM sys_filemap \
         WHERE tenant_id = $1 AND mode = 's3' AND src LIKE '%/' AND starts_with($2, src) \
         ORDER BY LENGTH(src) DESC LIMIT 1",
        vec![v_i64(tenant_id), v_str(src.to_string())],
    )
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let prefix = get_str(&row, "src")?;
    let dest = get_str(&row, "dest")?;
    let rest = src.strip_prefix(&prefix).unwrap_or("");
    if rest.is_empty()
        || rest.starts_with('/')
        || rest
            .split('/')
            .any(|s| s.is_empty() || s == "." || s == "..")
    {
        return Ok(None);
    }
    if dest.is_empty() || dest.starts_with('/') || dest.contains("..") {
        return Ok(None);
    }
    let key = format!("{dest}{rest}");
    if !key.starts_with(&dest) {
        return Ok(None);
    }
    Ok(Some(key))
}

/// `PUT /tenants/{id}/files/{path:.*}`:
/// - `image/*` → upload bytes to S3 and upsert an exact `mode=s3` row.
/// - `application/json` `{ "mode": "redirect", "url": "https://…" }` → upsert
///   an exact `mode=redirect` row.
async fn put_file(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<(i64, String)>,
    req: actix_web::HttpRequest,
    body: web::Bytes,
) -> HttpResponse {
    if let Err(resp) = require(&user, "file:write") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let (tenant_id, raw_path) = path.into_inner();
    let raw_path = raw_path.trim_start_matches('/');
    if raw_path.is_empty() {
        return bad_request("file path is required");
    }
    let src = format!("/{raw_path}");
    if let Err(e) = tenant::validate_image_path(&src) {
        return HttpResponse::UnprocessableEntity()
            .json(serde_json::json!({ "error": e.to_string() }));
    }
    if !tenant_exists(&state.services.db, tenant_id)
        .await
        .unwrap_or(false)
    {
        return not_found(format!("tenant {tenant_id} not found"));
    }
    let content_type = req
        .headers()
        .get(actix_web::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_string();
    let mime_base = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();

    if mime_base == "application/json" {
        let value: serde_json::Value = match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(e) => return bad_request(format!("invalid JSON body: {e}")),
        };
        let mode = value.get("mode").and_then(|v| v.as_str()).unwrap_or("");
        if mode != "redirect" {
            return HttpResponse::UnprocessableEntity().json(serde_json::json!({
                "error": "JSON upload only supports {\"mode\":\"redirect\",\"url\":\"https://…\"}"
            }));
        }
        let Some(url) = value.get("url").and_then(|v| v.as_str()) else {
            return HttpResponse::UnprocessableEntity().json(serde_json::json!({
                "error": "redirect url is required"
            }));
        };
        if let Err(e) = validate_redirect_target(url) {
            return HttpResponse::UnprocessableEntity().json(serde_json::json!({ "error": e }));
        }
        if let Err(e) = pg_exec(
            &state.services.db,
            "INSERT INTO sys_filemap (tenant_id, src, dest, mode, required_role_id) \
             VALUES ($1, $2, $3, 'redirect', NULL) \
             ON CONFLICT (tenant_id, src) DO UPDATE \
             SET dest = EXCLUDED.dest, mode = 'redirect', required_role_id = NULL",
            vec![v_i64(tenant_id), v_str(src.clone()), v_str(url)],
        )
        .await
        {
            return db_err(e);
        }
        state.trigger.notify();
        return HttpResponse::Ok()
            .insert_header((actix_web::http::header::CACHE_CONTROL, IMAGE_REDIRECT_CACHE))
            .json(serde_json::json!({
                "url": format!("/img{src}"),
                "mode": "redirect",
                "dest": url,
                "etag": image_etag(&format!("redirect:{url}")),
            }));
    }

    let Some(mime) = allowed_image_mime(&content_type) else {
        return HttpResponse::UnsupportedMediaType().json(serde_json::json!({
            "error": "Content-Type must be image/webp, image/jpeg, image/png, image/avif, image/gif or application/json"
        }));
    };
    if body.len() > MAX_IMAGE_BYTES {
        return HttpResponse::PayloadTooLarge().json(serde_json::json!({
            "error": format!("image exceeds {MAX_IMAGE_BYTES} bytes")
        }));
    }
    if body.is_empty() {
        return HttpResponse::UnprocessableEntity()
            .json(serde_json::json!({ "error": "empty image body" }));
    }
    let Some(store) = state.services.storage.clone() else {
        return unavailable("object storage is not configured");
    };
    let key = match resolve_upload_key(&state.services.db, tenant_id, &src).await {
        Ok(Some(key)) => key,
        Ok(None) => {
            return HttpResponse::UnprocessableEntity().json(serde_json::json!({
                "error": format!("no s3 prefix rule matches \"{src}\"")
            }));
        }
        Err(e) => return db_err(e),
    };
    if let Err(e) = store.put(&key, body.to_vec(), mime).await {
        return db_err(format!("upload object: {e}"));
    }
    if let Err(e) = pg_exec(
        &state.services.db,
        "INSERT INTO sys_filemap (tenant_id, src, dest, mode, required_role_id) \
         VALUES ($1, $2, $3, 's3', NULL) \
         ON CONFLICT (tenant_id, src) DO UPDATE \
         SET dest = EXCLUDED.dest, mode = 's3', required_role_id = NULL",
        vec![v_i64(tenant_id), v_str(src.clone()), v_str(key.clone())],
    )
    .await
    {
        return db_err(e);
    }
    state.trigger.notify();
    HttpResponse::Ok()
        .insert_header((actix_web::http::header::CACHE_CONTROL, IMAGE_UPDATE_CACHE))
        .json(serde_json::json!({
            "url": format!("/img{src}"),
            "mode": "s3",
            "dest": key,
            "etag": image_etag(&key),
        }))
}

/// `DELETE /tenants/{id}/files/{path:.*}`: remove the filemap row and, for
/// `mode=s3`, the object it points at.
async fn delete_file(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<(i64, String)>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "file:write") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let (tenant_id, raw_path) = path.into_inner();
    let raw_path = raw_path.trim_start_matches('/');
    if raw_path.is_empty() {
        return bad_request("file path is required");
    }
    let src = format!("/{raw_path}");
    if let Err(e) = tenant::validate_image_path(&src) {
        return HttpResponse::UnprocessableEntity()
            .json(serde_json::json!({ "error": e.to_string() }));
    }
    let row = match pg_one(
        &state.services.db,
        "SELECT dest, mode FROM sys_filemap WHERE tenant_id = $1 AND src = $2",
        vec![v_i64(tenant_id), v_str(src.clone())],
    )
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return not_found(format!("file \"{src}\" not found")),
        Err(e) => return db_err(e),
    };
    let dest = get_str(&row, "dest").unwrap_or_default();
    let mode = get_str(&row, "mode").unwrap_or_else(|_| "s3".to_string());
    if mode == "s3" {
        let Some(store) = state.services.storage.clone() else {
            return unavailable("object storage is not configured");
        };
        if let Err(e) = store.delete(&dest).await {
            return db_err(format!("delete object: {e}"));
        }
    }
    if let Err(e) = pg_exec(
        &state.services.db,
        "DELETE FROM sys_filemap WHERE tenant_id = $1 AND src = $2",
        vec![v_i64(tenant_id), v_str(src.clone())],
    )
    .await
    {
        return db_err(e);
    }
    state.trigger.notify();
    HttpResponse::Ok().json(serde_json::json!({
        "deleted": true,
        "src": src,
        "dest": dest,
        "mode": mode,
    }))
}

// ============================================================
// UI publish / rollback (RG4)
// ============================================================

fn ui_validation_response(errors: &[BundleError]) -> HttpResponse {
    HttpResponse::UnprocessableEntity().json(serde_json::json!({
        "error": "UI validation failed",
        "errors": errors.iter().map(|e| serde_json::json!({
            "field": e.field,
            "message": e.message,
        })).collect::<Vec<_>>(),
    }))
}

async fn list_ui_screens(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<i64>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "tenant:read") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let tenant_id = path.into_inner();
    let rows = match pg_all(
        &state.services.db,
        "SELECT screen_key, route, doc::text AS doc, data_version, active \
         FROM sys_ui_screen WHERE tenant_id = $1 ORDER BY screen_key, created_at DESC",
        vec![v_i64(tenant_id)],
    )
    .await
    {
        Ok(r) => r,
        Err(e) => return db_err(e),
    };
    let screens: Vec<_> = rows
        .iter()
        .map(|r| {
            let active: Option<i16> = r.try_get("", "active").unwrap_or(None);
            serde_json::json!({
                "screen_key": get_str(r, "screen_key").unwrap_or_default(),
                "route": get_str(r, "route").unwrap_or_default(),
                "doc": parse_json(&get_str(r, "doc").unwrap_or_default()).unwrap_or(serde_json::Value::Null),
                "data_version": get_str(r, "data_version").unwrap_or_default(),
                "active": active == Some(1),
            })
        })
        .collect();
    HttpResponse::Ok().json(serde_json::json!({ "screens": screens }))
}

async fn get_ui_screen(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<(i64, String)>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "tenant:read") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let (tenant_id, screen_key) = path.into_inner();
    let row = match pg_one(
        &state.services.db,
        "SELECT screen_key, route, doc::text AS doc, data_version \
         FROM sys_ui_screen WHERE tenant_id = $1 AND screen_key = $2 AND active = 1",
        vec![v_i64(tenant_id), v_str(screen_key)],
    )
    .await
    {
        Ok(Some(r)) => r,
        Ok(None) => return not_found("screen not published"),
        Err(e) => return db_err(e),
    };
    HttpResponse::Ok().json(serde_json::json!({
        "screen_key": get_str(&row, "screen_key").unwrap_or_default(),
        "route": get_str(&row, "route").unwrap_or_default(),
        "doc": parse_json(&get_str(&row, "doc").unwrap_or_default()).unwrap_or(serde_json::Value::Null),
        "data_version": get_str(&row, "data_version").unwrap_or_default(),
    }))
}

fn extract_doc(body: &serde_json::Value) -> serde_json::Value {
    if let Some(doc) = body.get("doc").or_else(|| body.get("screen"))
        && !doc.is_null()
    {
        return doc.clone();
    }
    body.clone()
}

async fn save_ui_draft(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<(i64, String)>,
    body: web::Json<serde_json::Value>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "tenant:write") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let (tenant_id, screen_key) = path.into_inner();
    let doc = extract_doc(&body);
    let screen = match validate_screen_doc(&screen_key, &doc) {
        Ok(s) => s,
        Err(errors) => return ui_validation_response(&errors),
    };
    let data_version = doc_data_version(&doc);
    let doc_text = match serde_json::to_string(&doc) {
        Ok(t) => t,
        Err(e) => return bad_request(format!("doc JSON: {e}")),
    };
    match pg_exec(
        &state.services.db,
        "INSERT INTO sys_ui_screen (tenant_id, screen_key, route, doc, data_version, active) \
         VALUES ($1, $2, $3, $4::jsonb, $5, NULL) \
         ON CONFLICT (tenant_id, screen_key, data_version) DO UPDATE \
         SET route = EXCLUDED.route, doc = EXCLUDED.doc \
         WHERE sys_ui_screen.active IS NULL",
        vec![
            v_i64(tenant_id),
            v_str(screen_key.clone()),
            v_str(screen.route.clone()),
            v_str(doc_text),
            v_str(data_version.clone()),
        ],
    )
    .await
    {
        Ok(_) => HttpResponse::Ok().json(serde_json::json!({
            "screen_key": screen_key,
            "route": screen.route,
            "data_version": data_version,
            "active": false,
        })),
        Err(e) => db_err(e),
    }
}

struct UiPublishResult {
    ui_version: i64,
    changed: bool,
}

async fn bump_ui_version<C: ConnectionTrait>(txn: &C, tenant_id: i64) -> Result<i64, String> {
    let row = pg_one(
        txn,
        "INSERT INTO sys_ui_meta (tenant_id, ui_version) VALUES ($1, 1) \
         ON CONFLICT (tenant_id) DO UPDATE \
         SET ui_version = sys_ui_meta.ui_version + 1, updated_at = CURRENT_TIMESTAMP \
         RETURNING ui_version",
        vec![v_i64(tenant_id)],
    )
    .await?
    .ok_or_else(|| "bump sys_ui_meta returned nothing".to_string())?;
    get_i64(&row, "ui_version")
}

async fn current_ui_version<C: ConnectionTrait>(conn: &C, tenant_id: i64) -> Result<i64, String> {
    let row = pg_one(
        conn,
        "SELECT ui_version FROM sys_ui_meta WHERE tenant_id = $1",
        vec![v_i64(tenant_id)],
    )
    .await?;
    match row {
        Some(r) => get_i64(&r, "ui_version"),
        None => Ok(0),
    }
}

#[allow(clippy::result_large_err)]
async fn publish_screen_inner(
    state: &AdminState,
    tenant_id: i64,
    screen_key: &str,
    doc: &serde_json::Value,
) -> Result<(UiPublishResult, String, String), HttpResponse> {
    let screen = match validate_screen_doc(screen_key, doc) {
        Ok(s) => s,
        Err(errors) => return Err(ui_validation_response(&errors)),
    };
    let data_version = doc_data_version(doc);
    let doc_text = serde_json::to_string(doc).map_err(|e| bad_request(format!("doc JSON: {e}")))?;
    let db = &state.services.db;
    if !tenant_exists(db, tenant_id).await.map_err(db_err)? {
        return Err(not_found(format!("tenant {tenant_id} not found")));
    }

    let txn = db.begin().await.map_err(db_err)?;
    pg_exec(
        &txn,
        "SELECT pg_advisory_xact_lock($1)",
        vec![v_i64(tenant_id)],
    )
    .await
    .map_err(db_err)?;

    let active = pg_one(
        &txn,
        "SELECT data_version FROM sys_ui_screen \
         WHERE tenant_id = $1 AND screen_key = $2 AND active = 1",
        vec![v_i64(tenant_id), v_str(screen_key.to_string())],
    )
    .await
    .map_err(db_err)?;
    if let Some(row) = active {
        let current_version = get_str(&row, "data_version").map_err(db_err)?;
        if current_version == data_version {
            let ui_version = current_ui_version(&txn, tenant_id).await.map_err(db_err)?;
            txn.commit().await.map_err(db_err)?;
            return Ok((
                UiPublishResult {
                    ui_version,
                    changed: false,
                },
                screen.route,
                data_version,
            ));
        }
    }

    pg_exec(
        &txn,
        "UPDATE sys_ui_screen SET active = NULL \
         WHERE tenant_id = $1 AND screen_key = $2 AND active = 1",
        vec![v_i64(tenant_id), v_str(screen_key.to_string())],
    )
    .await
    .map_err(db_err)?;
    pg_exec(
        &txn,
        "INSERT INTO sys_ui_screen (tenant_id, screen_key, route, doc, data_version, active) \
         VALUES ($1, $2, $3, $4::jsonb, $5, 1) \
         ON CONFLICT (tenant_id, screen_key, data_version) DO UPDATE \
         SET route = EXCLUDED.route, doc = EXCLUDED.doc, active = 1",
        vec![
            v_i64(tenant_id),
            v_str(screen_key.to_string()),
            v_str(screen.route.clone()),
            v_str(doc_text),
            v_str(data_version.clone()),
        ],
    )
    .await
    .map_err(db_err)?;
    let ui_version = bump_ui_version(&txn, tenant_id).await.map_err(db_err)?;
    txn.commit().await.map_err(db_err)?;
    state.trigger.notify();
    Ok((
        UiPublishResult {
            ui_version,
            changed: true,
        },
        screen.route,
        data_version,
    ))
}

async fn publish_screen(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<(i64, String)>,
    body: web::Json<serde_json::Value>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "tenant:write") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let (tenant_id, screen_key) = path.into_inner();
    let doc = extract_doc(&body);
    match publish_screen_inner(&state, tenant_id, &screen_key, &doc).await {
        Ok((outcome, route, data_version)) => HttpResponse::Ok().json(serde_json::json!({
            "screen_key": screen_key,
            "route": route,
            "data_version": data_version,
            "version": outcome.ui_version,
            "ui_version": outcome.ui_version,
            "changed": outcome.changed,
        })),
        Err(resp) => resp,
    }
}

async fn publish_ui_alias(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<i64>,
    body: web::Json<serde_json::Value>,
) -> HttpResponse {
    let tenant_id = path.into_inner();
    let body = body.into_inner();
    let doc = extract_doc(&body);
    let screen_key = body
        .get("screen_key")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .or_else(|| body.get("key").and_then(|v| v.as_str()).map(str::to_string))
        .or_else(|| doc.get("id").and_then(|v| v.as_str()).map(str::to_string));
    let Some(screen_key) = screen_key else {
        return bad_request("screen_key (or doc.id) is required");
    };
    if let Err(resp) = require(&user, "tenant:write") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    match publish_screen_inner(&state, tenant_id, &screen_key, &doc).await {
        Ok((outcome, route, data_version)) => HttpResponse::Ok().json(serde_json::json!({
            "screen_key": screen_key,
            "route": route,
            "data_version": data_version,
            "version": outcome.ui_version,
            "ui_version": outcome.ui_version,
            "changed": outcome.changed,
        })),
        Err(resp) => resp,
    }
}

#[allow(clippy::result_large_err)]
async fn rollback_screen_inner(
    state: &AdminState,
    tenant_id: i64,
    screen_key: &str,
    data_version: &str,
) -> Result<UiPublishResult, HttpResponse> {
    if data_version.is_empty() {
        return Err(bad_request("data_version is required"));
    }
    let db = &state.services.db;
    let txn = db.begin().await.map_err(db_err)?;
    pg_exec(
        &txn,
        "SELECT pg_advisory_xact_lock($1)",
        vec![v_i64(tenant_id)],
    )
    .await
    .map_err(db_err)?;

    let target = pg_one(
        &txn,
        "SELECT data_version FROM sys_ui_screen \
         WHERE tenant_id = $1 AND screen_key = $2 AND data_version = $3 FOR UPDATE",
        vec![
            v_i64(tenant_id),
            v_str(screen_key.to_string()),
            v_str(data_version.to_string()),
        ],
    )
    .await
    .map_err(db_err)?;
    if target.is_none() {
        let _ = txn.rollback().await;
        return Err(not_found(format!(
            "screen {screen_key} version {data_version} not found"
        )));
    }

    let active = pg_one(
        &txn,
        "SELECT data_version FROM sys_ui_screen \
         WHERE tenant_id = $1 AND screen_key = $2 AND active = 1",
        vec![v_i64(tenant_id), v_str(screen_key.to_string())],
    )
    .await
    .map_err(db_err)?;
    if let Some(row) = active
        && get_str(&row, "data_version").map_err(db_err)? == data_version
    {
        let ui_version = current_ui_version(&txn, tenant_id).await.map_err(db_err)?;
        txn.commit().await.map_err(db_err)?;
        return Ok(UiPublishResult {
            ui_version,
            changed: false,
        });
    }

    pg_exec(
        &txn,
        "UPDATE sys_ui_screen SET active = NULL \
         WHERE tenant_id = $1 AND screen_key = $2 AND active = 1",
        vec![v_i64(tenant_id), v_str(screen_key.to_string())],
    )
    .await
    .map_err(db_err)?;
    pg_exec(
        &txn,
        "UPDATE sys_ui_screen SET active = 1 \
         WHERE tenant_id = $1 AND screen_key = $2 AND data_version = $3",
        vec![
            v_i64(tenant_id),
            v_str(screen_key.to_string()),
            v_str(data_version.to_string()),
        ],
    )
    .await
    .map_err(db_err)?;
    let ui_version = bump_ui_version(&txn, tenant_id).await.map_err(db_err)?;
    txn.commit().await.map_err(db_err)?;
    state.trigger.notify();
    Ok(UiPublishResult {
        ui_version,
        changed: true,
    })
}

#[derive(Debug, Deserialize)]
struct RollbackBody {
    #[serde(default)]
    data_version: Option<String>,
    #[serde(default)]
    screen_key: Option<String>,
}

async fn rollback_screen(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<(i64, String)>,
    req: actix_web::HttpRequest,
    body: Option<web::Json<RollbackBody>>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "tenant:write") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let (tenant_id, screen_key) = path.into_inner();
    let query = web::Query::<RollbackBody>::from_query(req.query_string()).ok();
    let data_version = body
        .as_ref()
        .and_then(|b| b.data_version.clone())
        .or_else(|| query.as_ref().and_then(|q| q.data_version.clone()));
    let Some(data_version) = data_version else {
        return bad_request("data_version query or body field is required");
    };
    match rollback_screen_inner(&state, tenant_id, &screen_key, &data_version).await {
        Ok(outcome) => HttpResponse::Ok().json(serde_json::json!({
            "screen_key": screen_key,
            "data_version": data_version,
            "version": outcome.ui_version,
            "ui_version": outcome.ui_version,
            "changed": outcome.changed,
        })),
        Err(resp) => resp,
    }
}

async fn rollback_ui_alias(
    rt: web::Data<AdminRuntime>,
    user: AdminUser,
    path: web::Path<i64>,
    body: web::Json<RollbackBody>,
) -> HttpResponse {
    if let Err(resp) = require(&user, "tenant:write") {
        return resp;
    }
    let state = match context(&rt) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    let tenant_id = path.into_inner();
    let (Some(screen_key), Some(data_version)) =
        (body.screen_key.clone(), body.data_version.clone())
    else {
        return bad_request("screen_key and data_version are required");
    };
    match rollback_screen_inner(&state, tenant_id, &screen_key, &data_version).await {
        Ok(outcome) => HttpResponse::Ok().json(serde_json::json!({
            "screen_key": screen_key,
            "data_version": data_version,
            "version": outcome.ui_version,
            "ui_version": outcome.ui_version,
            "changed": outcome.changed,
        })),
        Err(resp) => resp,
    }
}

// ============================================================
// Router wiring
// ============================================================

fn register(cfg: &mut web::ServiceConfig) {
    cfg.route("/bundle/export", web::post().to(export_bundle))
        // Devices (key auth)
        .service(web::resource("/devices").route(web::get().to(list_devices)))
        .service(web::resource("/devices/pair/approve").route(web::post().to(approve_device_pair)))
        .service(
            web::resource("/devices/{device_id}")
                .route(web::delete().to(revoke_device))
                .route(web::patch().to(patch_device)),
        )
        // Tenants
        .service(web::resource("/tenants").route(web::get().to(list_tenants)))
        .service(
            web::resource("/tenants/{tenant_id}")
                .route(web::get().to(get_tenant))
                .route(web::put().to(put_tenant)),
        )
        // Roles + maps
        .service(web::resource("/tenants/{tenant_id}/roles").route(web::get().to(list_roles)))
        .service(
            web::resource("/tenants/{tenant_id}/roles/{name}")
                .route(web::put().to(put_role))
                .route(web::delete().to(delete_role)),
        )
        .service(
            web::resource("/tenants/{tenant_id}/role-maps/{claim}/{value}")
                .route(web::put().to(put_role_map))
                .route(web::delete().to(delete_role_map)),
        )
        // OIDC
        .service(
            web::resource("/tenants/{tenant_id}/oidc/{name}")
                .route(web::get().to(get_oidc))
                .route(web::put().to(put_oidc)),
        )
        // Service tokens
        .service(web::resource("/tenants/{tenant_id}/tokens").route(web::get().to(list_tokens)))
        .service(
            web::resource("/tenants/{tenant_id}/tokens/{service}")
                .route(web::put().to(put_token))
                .route(web::delete().to(delete_token)),
        )
        .service(
            web::resource("/tenants/{tenant_id}/tokens/revoke")
                .route(web::post().to(revoke_user_token)),
        )
        .service(
            web::resource("/tenants/{tenant_id}/users/{user_id}/tokens")
                .route(web::post().to(issue_user_token)),
        )
        // Sitemap
        .service(
            web::resource("/tenants/{tenant_id}/sitemap")
                .route(web::get().to(list_sitemap))
                .route(web::put().to(put_sitemap)),
        )
        // Filemap
        .service(
            web::resource("/tenants/{tenant_id}/files")
                .route(web::get().to(list_files))
                .route(web::put().to(put_files)),
        )
        .service(
            web::resource("/tenants/{tenant_id}/files/{path:.*}")
                .app_data(web::PayloadConfig::new(MAX_IMAGE_BYTES + 1024 * 1024))
                .route(web::put().to(put_file))
                .route(web::delete().to(delete_file)),
        )
        // UI documents
        .service(
            web::resource("/tenants/{tenant_id}/ui/screens").route(web::get().to(list_ui_screens)),
        )
        .service(
            web::resource("/tenants/{tenant_id}/ui/screens/{screen_key}")
                .route(web::get().to(get_ui_screen))
                .route(web::put().to(save_ui_draft))
                .route(web::post().to(save_ui_draft)),
        )
        .service(
            web::resource("/tenants/{tenant_id}/ui/screens/{screen_key}/publish")
                .route(web::post().to(publish_screen)),
        )
        .service(
            web::resource("/tenants/{tenant_id}/ui/screens/{screen_key}/rollback")
                .route(web::post().to(rollback_screen)),
        )
        .service(
            web::resource("/tenants/{tenant_id}/ui/publish")
                .route(web::post().to(publish_ui_alias)),
        )
        .service(
            web::resource("/tenants/{tenant_id}/ui/rollback")
                .route(web::post().to(rollback_ui_alias)),
        );
}

/// Configure the authenticated admin listener (`/var/run/lazycat-admin.sock`).
pub fn configure(
    runtime: AdminRuntime,
) -> impl Fn(&mut web::ServiceConfig) + Send + Sync + 'static {
    move |cfg: &mut web::ServiceConfig| {
        cfg.app_data(web::Data::new(runtime.clone()));
        if let Some(auth_state) = runtime.auth_state.clone() {
            cfg.app_data(web::Data::new(auth_state));
        }
        cfg.service(
            web::scope("/api/admin/v1")
                .wrap(from_fn(auth::admin_scope))
                .configure(register),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    use actix_web::{App, http::StatusCode};

    fn auth_state() -> auth::AuthState {
        let config = Arc::new(auth::AdminOidcConfig {
            tenant_id: auth::PLATFORM_TENANT_ID,
            name: "admin".into(),
            issuer: "https://issuer.example".into(),
            jwks_url: "http://127.0.0.1:1/jwks.json".into(),
            client_id: "admin".into(),
            client_secret_ref: None,
            expected_alg: "RS256".into(),
            audience: "admin".into(),
            role_claim: "roles".into(),
        });
        let verifier = Arc::new(auth::JwtVerifier::new(
            Arc::new(auth::JwksCache::new(300)),
            config,
            60,
        ));
        auth::AuthState {
            verifier,
            rbac: Arc::new(auth::AdminRbac::new(BTreeMap::new())),
        }
    }

    #[actix_web::test]
    async fn admin_routes_return_503_without_auth_state() {
        let app =
            actix_web::test::init_service(App::new().configure(configure(AdminRuntime::default())))
                .await;
        let req = actix_web::test::TestRequest::get()
            .uri("/api/admin/v1/tenants")
            .to_request();
        let err = actix_web::test::try_call_service(&app, req)
            .await
            .expect_err("missing auth state must fail closed");
        let resp = actix_web::HttpResponse::from_error(err);
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[actix_web::test]
    async fn admin_routes_return_401_without_valid_bearer() {
        let runtime = AdminRuntime::default().with_auth_state(Some(auth_state()));
        let app = actix_web::test::init_service(App::new().configure(configure(runtime))).await;
        let req = actix_web::test::TestRequest::get()
            .uri("/api/admin/v1/tenants")
            .insert_header(("Authorization", "Bearer not-a-jwt"))
            .to_request();
        let err = actix_web::test::try_call_service(&app, req)
            .await
            .expect_err("invalid bearer must be rejected");
        let resp = actix_web::HttpResponse::from_error(err);
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
        assert!(
            resp.headers().get("WWW-Authenticate").is_some(),
            "401 must advertise Bearer auth"
        );
    }

    #[actix_web::test]
    async fn handler_returns_403_when_permission_missing() {
        let user = AdminUser {
            sub: "user-1".into(),
            roles: vec!["viewer".into()],
            permissions: BTreeSet::new(),
        };
        let resp = list_tenants(web::Data::new(AdminRuntime::default()), user).await;
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }

    #[test]
    fn extract_doc_prefers_doc_field() {
        let body = serde_json::json!({
            "screen_key": "home",
            "doc": { "id": "home", "route": "/" }
        });
        assert_eq!(
            extract_doc(&body),
            serde_json::json!({"id": "home", "route": "/"})
        );
        let bare = serde_json::json!({"id": "home", "route": "/"});
        assert_eq!(extract_doc(&bare), bare);
    }
}

#[cfg(test)]
mod filemap_validation_tests {
    use super::{
        allowed_image_mime, parse_file_mode, validate_file_entry, validate_redirect_target,
    };
    use bundle::FileMode;

    fn validate_file_entry_v2(src: &str, dest: &str) -> Result<(), String> {
        validate_file_entry(src, dest, FileMode::S3)
    }

    #[test]
    fn accepts_valid_entry() {
        assert!(validate_file_entry_v2("/products/", "petverse/catalog/").is_ok());
        assert!(validate_file_entry_v2("/staff/", "petverse/staff/").is_ok());
        assert!(
            validate_file_entry("/products/a.webp", "petverse/catalog/a.webp", FileMode::S3)
                .is_ok()
        );
    }

    #[test]
    fn rejects_src_not_anchored() {
        assert!(validate_file_entry_v2("products/", "petverse/catalog/").is_err());
        assert!(validate_file_entry_v2("/products", "petverse/catalog/").is_ok());
        assert!(validate_file_entry_v2("products/a.webp", "petverse/catalog/a.webp").is_err());
    }

    #[test]
    fn rejects_traversal() {
        assert!(validate_file_entry_v2("/products/../secret/", "petverse/catalog/").is_err());
        assert!(validate_file_entry_v2("/products/", "../etc/passwd").is_err());
        assert!(validate_file_entry("/products/%2e%2e/a.webp", "k", FileMode::S3).is_err());
        assert!(validate_file_entry("/products\\a.webp", "k", FileMode::S3).is_err());
    }

    #[test]
    fn rejects_empty_or_absolute_dest() {
        assert!(validate_file_entry_v2("/products/", "   ").is_err());
        assert!(validate_file_entry_v2("/products/", "/etc/passwd").is_err());
    }

    #[test]
    fn accepts_valid_redirect_only_for_exact_paths() {
        assert!(
            validate_file_entry(
                "/products/promo.webp",
                "https://cdn.example.com/promo.webp",
                FileMode::Redirect
            )
            .is_ok()
        );
        assert!(
            validate_file_entry(
                "/products/",
                "https://cdn.example.com/promo.webp",
                FileMode::Redirect
            )
            .is_err()
        );
    }

    #[test]
    fn redirect_url_rejects_bad_schemes_userinfo_and_private_hosts() {
        assert!(validate_redirect_target("https://cdn.example.com/a.webp").is_ok());
        assert!(validate_redirect_target("http://cdn.example.com/a.webp").is_ok());
        assert!(validate_redirect_target("ftp://cdn.example.com/a.webp").is_err());
        assert!(validate_redirect_target("https://user:pass@cdn.example.com/a.webp").is_err());
        assert!(validate_redirect_target("http://127.0.0.1/a.webp").is_err());
        assert!(validate_redirect_target("http://10.0.0.5/a.webp").is_err());
        assert!(validate_redirect_target("http://192.168.1.10/a.webp").is_err());
        assert!(validate_redirect_target("http://172.16.0.1/a.webp").is_err());
        assert!(validate_redirect_target("http://localhost/a.webp").is_err());
        assert!(validate_redirect_target("http://169.254.169.254/latest").is_err());
        assert!(validate_redirect_target("http://[::1]/a.webp").is_err());
    }

    #[test]
    fn parses_modes_and_mime_allowlist() {
        assert_eq!(parse_file_mode(None).unwrap(), FileMode::S3);
        assert_eq!(parse_file_mode(Some("s3")).unwrap(), FileMode::S3);
        assert_eq!(
            parse_file_mode(Some("redirect")).unwrap(),
            FileMode::Redirect
        );
        assert!(parse_file_mode(Some("other")).is_err());
        assert_eq!(
            allowed_image_mime("image/webp; charset=x"),
            Some("image/webp")
        );
        assert!(allowed_image_mime("image/svg+xml").is_none());
        assert!(allowed_image_mime("text/html").is_none());
    }
}
