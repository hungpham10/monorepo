//! Tenant-scoped admin routes (`/api/<slug>/v1/admin/*`) for the Petverse
//! admin UI. These ride the public listener but require the same OIDC +
//! RBAC as `/api/admin/v1/*`. The AI ingest surface
//! (`/api/<slug>/v1/ai/*`) is separate: it authenticates with a scoped
//! `abt_*` AI token instead of a user session.

use std::sync::Arc;

use actix_web::body::MessageBody;
use actix_web::dev::{Service, ServiceRequest, ServiceResponse};
use actix_web::error::{ErrorForbidden, ErrorServiceUnavailable, ErrorUnauthorized};
use actix_web::middleware::from_fn;
use actix_web::{Error, HttpMessage, HttpRequest, HttpResponse, web};
use auth::{AdminUser, AuthState};
use chrono::Utc;
use data::store::{CatalogStore, PgCatalogStore};
use sea_orm::{ConnectionTrait, DatabaseBackend, QueryResult, Statement, TransactionTrait};

pub struct TenantAdminState {
    pub services: Arc<admin::AdminServices>,
    pub slug: String,
    pub tenant_id: i64,
    pub auth_state: Option<AuthState>,
}

// ---------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------

fn v_str(s: impl Into<String>) -> sea_orm::Value {
    sea_orm::Value::String(Some(Box::new(s.into())))
}

fn v_opt_str(s: Option<String>) -> sea_orm::Value {
    sea_orm::Value::String(s.map(Box::new))
}

fn v_i64(v: i64) -> sea_orm::Value {
    sea_orm::Value::BigInt(Some(v))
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

#[allow(clippy::result_large_err)]
fn require_permission(user: &AdminUser, permission: &str) -> Result<(), HttpResponse> {
    if user.has(permission) {
        Ok(())
    } else {
        Err(HttpResponse::Forbidden()
            .json(serde_json::json!({ "error": format!("missing permission {permission}") })))
    }
}

async fn pg_all<C: ConnectionTrait>(
    conn: &C,
    sql: &str,
    values: Vec<sea_orm::Value>,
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
    values: Vec<sea_orm::Value>,
) -> Result<Option<QueryResult>, String> {
    conn.query_one(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        sql.to_string(),
        values,
    ))
    .await
    .map_err(|e| e.to_string())
}

async fn pg_exec<C: ConnectionTrait>(
    conn: &C,
    sql: &str,
    values: Vec<sea_orm::Value>,
) -> Result<sea_orm::ExecResult, String> {
    conn.execute(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        sql.to_string(),
        values,
    ))
    .await
    .map_err(|e| e.to_string())
}

fn get_str(row: &QueryResult, col: &str) -> Result<String, String> {
    row.try_get::<String>("", col).map_err(|e| e.to_string())
}

fn get_i64(row: &QueryResult, col: &str) -> Result<i64, String> {
    row.try_get::<i64>("", col).map_err(|e| e.to_string())
}

fn parse_json_text(text: Option<String>) -> serde_json::Value {
    text.and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(serde_json::Value::Null)
}

fn bearer(req: &HttpRequest) -> Option<&str> {
    req.headers()
        .get(actix_web::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

// ---------------------------------------------------------------
// Tenant admin auth middleware: Bearer JWT (API) OR edge OIDC session
// headers (`X-Edge-User-Id` / `X-Edge-User-Roles`, set by nginx after
// lua-resty-openidc authenticated the browser session). The edge strips
// these headers on all public locations, so they cannot be spoofed.
// ---------------------------------------------------------------

async fn tenant_admin_scope<S, B>(req: ServiceRequest, svc: S) -> Result<ServiceResponse<B>, Error>
where
    S: Service<ServiceRequest, Response = ServiceResponse<B>, Error = Error>,
    B: MessageBody,
{
    let state = req
        .app_data::<web::Data<AuthState>>()
        .cloned()
        .ok_or_else(|| ErrorServiceUnavailable("auth state not configured"))?;

    let user = if let Some(token) = bearer(req.request()) {
        auth::authenticate(state.get_ref(), token)
            .await
            .map_err(Error::from)?
    } else {
        let headers = req.request().headers();
        let user_id = headers
            .get("x-edge-user-id")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .unwrap_or("");
        if user_id.is_empty() {
            return Err(ErrorUnauthorized("not authenticated"));
        }
        let roles: Vec<String> = headers
            .get("x-edge-user-roles")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .split(',')
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .map(str::to_string)
            .collect();
        let permissions = state
            .rbac
            .map_roles_to_permissions(&roles)
            .map_err(|e| ErrorForbidden(e.to_string()))?;
        AdminUser {
            sub: user_id.to_string(),
            roles,
            permissions,
        }
    };

    req.extensions_mut().insert(user);
    svc.call(req).await
}

// ---------------------------------------------------------------
// AI Token management
// ---------------------------------------------------------------

#[derive(serde::Deserialize)]
pub struct CreateAiTokenBody {
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    expires_hours: Option<f64>,
    #[serde(default)]
    max_uses: Option<i32>,
}

async fn create_ai_token(
    state: web::Data<TenantAdminState>,
    user: AdminUser,
    body: web::Json<CreateAiTokenBody>,
) -> HttpResponse {
    if let Err(resp) = require_permission(&user, "petverse:ai-token:write") {
        return resp;
    }
    let expires_hours = body.expires_hours.unwrap_or(1.0).clamp(0.25, 6.0);
    let expires_at =
        Utc::now() + chrono::Duration::seconds((expires_hours * 3600.0).round() as i64);
    let max_uses = body.max_uses.unwrap_or(30).clamp(1, 500);
    let scopes = vec!["catalog:write".to_string()];
    match state
        .services
        .tokens
        .store
        .issue_ai_token(
            state.tenant_id,
            body.label.clone(),
            &user.sub,
            Some(expires_at),
            Some(max_uses),
            scopes,
        )
        .await
    {
        Ok((token, user_id, exp)) => {
            let host = std::env::var("PETVERSE_PUBLIC_HOST")
                .unwrap_or_else(|_| "lazycatpetverse.dpdns.org".to_string());
            let example = r#"{"products":[{"id":"prod_007","name":"Sample","image_url":"/img/products/sample.png","price":"~ 50.000đ","brand":"Sample","product_type":"dry","life_stage":"adult","species":"cat","health_needs":[],"description":"Sample product"}]}"#;
            let curl = format!(
                "curl -X POST 'https://{host}/api/{slug}/v1/ai/catalog/products' \\\n  -H 'Authorization: Bearer {token}' \\\n  -H 'Content-Type: application/json' \\\n  -d '{example}'",
                slug = state.slug,
            );
            HttpResponse::Ok().json(serde_json::json!({
                "token": token,
                "user_id": user_id,
                "expires_at": exp.map(|e| e.to_rfc3339()),
                "max_uses": max_uses,
                "scopes": ["catalog:write"],
                "curl": curl,
            }))
        }
        Err(e) => db_err(e),
    }
}

async fn list_ai_tokens(state: web::Data<TenantAdminState>, user: AdminUser) -> HttpResponse {
    if let Err(resp) = require_permission(&user, "petverse:ai-token:write") {
        return resp;
    }
    match state
        .services
        .tokens
        .store
        .list_ai_tokens(state.tenant_id)
        .await
    {
        Ok(tokens) => {
            let list: Vec<_> = tokens
                .iter()
                .map(|t| {
                    serde_json::json!({
                        "user_id": t.user_id,
                        "label": t.label,
                        "scopes": t.scopes,
                        "max_uses": t.max_uses,
                        "used_count": t.used_count,
                        "expires_at": t.expires_at.map(|e| e.to_rfc3339()),
                        "revoked": t.revoked_at.is_some(),
                        "last_used_at": t.last_used_at.map(|e| e.to_rfc3339()),
                        "created_by": t.created_by,
                    })
                })
                .collect();
            HttpResponse::Ok().json(serde_json::json!({ "tokens": list }))
        }
        Err(e) => db_err(e),
    }
}

#[derive(serde::Deserialize)]
pub struct RevokeTokenBody {
    user_id: String,
}

async fn revoke_ai_token(
    state: web::Data<TenantAdminState>,
    user: AdminUser,
    body: web::Json<RevokeTokenBody>,
) -> HttpResponse {
    if let Err(resp) = require_permission(&user, "petverse:ai-token:write") {
        return resp;
    }
    match state
        .services
        .tokens
        .store
        .revoke_ai_token(state.tenant_id, &body.user_id)
        .await
    {
        Ok(true) => HttpResponse::Ok().json(serde_json::json!({ "revoked": true })),
        Ok(false) => not_found("token not found"),
        Err(e) => db_err(e),
    }
}

// ---------------------------------------------------------------
// Catalog draft management
// ---------------------------------------------------------------

fn pg_store(state: &TenantAdminState) -> PgCatalogStore {
    PgCatalogStore::from_db(state.services.db.clone())
}

async fn get_catalog_draft(state: web::Data<TenantAdminState>, user: AdminUser) -> HttpResponse {
    if let Err(resp) = require_permission(&user, "petverse:catalog:write") {
        return resp;
    }
    let row = match pg_one(
        &state.services.db,
        "SELECT products::text AS products, filters::text AS filters, base_version, \
         updated_by, CAST(updated_at AS TEXT) AS updated_at \
         FROM sys_catalog_draft WHERE tenant_id = $1",
        vec![v_i64(state.tenant_id)],
    )
    .await
    {
        Ok(r) => r,
        Err(e) => return db_err(e),
    };
    if let Some(row) = row {
        let products = parse_json_text(get_str(&row, "products").ok());
        let filters = parse_json_text(get_str(&row, "filters").ok());
        return HttpResponse::Ok().json(serde_json::json!({
            "products": products,
            "filters": filters,
            "base_version": row.try_get::<Option<String>>("", "base_version").ok().flatten(),
            "updated_by": row.try_get::<Option<String>>("", "updated_by").ok().flatten(),
            "updated_at": row.try_get::<Option<String>>("", "updated_at").ok().flatten(),
            "has_draft": true,
        }));
    }
    // No draft yet: surface the currently active catalog as the editing base.
    let store = pg_store(&state);
    match store.load_active(state.tenant_id).await {
        Ok(Some(active)) => HttpResponse::Ok().json(serde_json::json!({
            "products": active.products,
            "filters": active.filters,
            "base_version": active.data_version,
            "updated_by": null,
            "updated_at": null,
            "has_draft": false,
        })),
        Ok(None) => HttpResponse::Ok().json(serde_json::json!({
            "products": [],
            "filters": [],
            "base_version": null,
            "updated_by": null,
            "updated_at": null,
            "has_draft": false,
        })),
        Err(e) => db_err(e),
    }
}

#[derive(serde::Deserialize)]
pub struct SaveDraftBody {
    #[serde(default)]
    products: Option<serde_json::Value>,
    #[serde(default)]
    filters: Option<serde_json::Value>,
}

async fn save_catalog_draft(
    state: web::Data<TenantAdminState>,
    user: AdminUser,
    body: web::Json<SaveDraftBody>,
) -> HttpResponse {
    if let Err(resp) = require_permission(&user, "petverse:catalog:write") {
        return resp;
    }
    let products = body
        .products
        .as_ref()
        .map(|v| serde_json::to_string(v).unwrap_or_else(|_| "[]".into()));
    let filters = body
        .filters
        .as_ref()
        .map(|v| serde_json::to_string(v).unwrap_or_else(|_| "[]".into()));
    let base = match pg_one(
        &state.services.db,
        "SELECT data_version FROM sys_catalog_version WHERE tenant_id = $1 AND active = 1",
        vec![v_i64(state.tenant_id)],
    )
    .await
    {
        Ok(Some(r)) => get_str(&r, "data_version").ok(),
        _ => None,
    };
    let result = pg_exec(
        &state.services.db,
        "INSERT INTO sys_catalog_draft (tenant_id, products, filters, base_version, updated_by, updated_at) \
         VALUES ($1, COALESCE($2::jsonb, '[]'::jsonb), COALESCE($3::jsonb, '[]'::jsonb), $4, $5, CURRENT_TIMESTAMP) \
         ON CONFLICT (tenant_id) DO UPDATE SET \
         products = CASE WHEN $2::jsonb IS NOT NULL THEN $2::jsonb ELSE sys_catalog_draft.products END, \
         filters = CASE WHEN $3::jsonb IS NOT NULL THEN $3::jsonb ELSE sys_catalog_draft.filters END, \
         base_version = EXCLUDED.base_version, \
         updated_by = EXCLUDED.updated_by, \
         updated_at = CURRENT_TIMESTAMP",
        vec![
            v_i64(state.tenant_id),
            v_opt_str(products.clone()),
            v_opt_str(filters.clone()),
            v_opt_str(base),
            v_str(user.sub.clone()),
        ],
    )
    .await;
    match result {
        Ok(_) => HttpResponse::Ok().json(serde_json::json!({
            "saved": true,
            "products_saved": products.is_some(),
            "filters_saved": filters.is_some(),
        })),
        Err(e) => db_err(e),
    }
}

// ---------------------------------------------------------------
// AI Submissions review
// ---------------------------------------------------------------

async fn list_ai_submissions(state: web::Data<TenantAdminState>, user: AdminUser) -> HttpResponse {
    if let Err(resp) = require_permission(&user, "petverse:catalog:write") {
        return resp;
    }
    let rows = match pg_all(
        &state.services.db,
        "SELECT id, token_user_id, payload::text AS payload, validation_errors::text AS errors, status, \
         reviewed_by, CAST(reviewed_at AS TEXT) AS reviewed_at, CAST(created_at AS TEXT) AS created_at \
         FROM sys_ai_submission WHERE tenant_id = $1 ORDER BY created_at DESC LIMIT 200",
        vec![v_i64(state.tenant_id)],
    )
    .await
    {
        Ok(r) => r,
        Err(e) => return db_err(e),
    };
    let subs: Vec<_> = rows
        .iter()
        .map(|r| {
            serde_json::json!({
                "id": get_i64(r, "id").ok(),
                "token_user_id": get_str(r, "token_user_id").ok(),
                "payload": parse_json_text(get_str(r, "payload").ok()),
                "errors": parse_json_text(get_str(r, "errors").ok()),
                "status": get_str(r, "status").ok(),
                "reviewed_by": r.try_get::<Option<String>>("", "reviewed_by").ok().flatten(),
                "reviewed_at": r.try_get::<Option<String>>("", "reviewed_at").ok().flatten(),
                "created_at": r.try_get::<Option<String>>("", "created_at").ok().flatten(),
            })
        })
        .collect();
    HttpResponse::Ok().json(serde_json::json!({ "submissions": subs }))
}

#[derive(serde::Deserialize)]
pub struct ReviewSubmissionBody {
    id: i64,
    action: String,
}

/// Merge products coming from an approved AI submission into the tenant's
/// current draft (upsert by `id`, preserving existing order and appending
/// new products).
async fn merge_products_into_draft(
    state: &TenantAdminState,
    actor: &str,
    incoming: Vec<serde_json::Value>,
) -> Result<(), String> {
    let existing_row = pg_one(
        &state.services.db,
        "SELECT products::text AS products, filters::text AS filters \
         FROM sys_catalog_draft WHERE tenant_id = $1",
        vec![v_i64(state.tenant_id)],
    )
    .await?;
    let (mut existing, filters) = match existing_row {
        Some(row) => {
            let products: Vec<serde_json::Value> = parse_json_text(get_str(&row, "products").ok())
                .as_array()
                .cloned()
                .unwrap_or_default();
            let filters = parse_json_text(get_str(&row, "filters").ok());
            (products, filters)
        }
        None => {
            // Seed from active catalog so approving an AI submission does not
            // drop the existing products.
            let store = pg_store(state);
            match store.load_active(state.tenant_id).await {
                Ok(Some(active)) => (
                    active
                        .products
                        .into_iter()
                        .map(|p| serde_json::to_value(p).unwrap_or_default())
                        .collect(),
                    serde_json::to_value(active.filters).unwrap_or_else(|_| serde_json::json!([])),
                ),
                _ => (Vec::new(), serde_json::json!([])),
            }
        }
    };
    for product in incoming {
        let id = product
            .get("id")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        if let Some(id) = id
            && let Some(slot) = existing
                .iter_mut()
                .find(|p| p.get("id").and_then(|v| v.as_str()) == Some(id.as_str()))
        {
            *slot = product;
            continue;
        }
        existing.push(product);
    }
    let products_text = serde_json::to_string(&existing).map_err(|e| e.to_string())?;
    let filters_text = serde_json::to_string(&filters).map_err(|e| e.to_string())?;
    let base = pg_one(
        &state.services.db,
        "SELECT data_version FROM sys_catalog_version WHERE tenant_id = $1 AND active = 1",
        vec![v_i64(state.tenant_id)],
    )
    .await?
    .and_then(|r| get_str(&r, "data_version").ok());
    pg_exec(
        &state.services.db,
        "INSERT INTO sys_catalog_draft (tenant_id, products, filters, base_version, updated_by, updated_at) \
         VALUES ($1, $2::jsonb, $3::jsonb, $4, $5, CURRENT_TIMESTAMP) \
         ON CONFLICT (tenant_id) DO UPDATE SET \
         products = EXCLUDED.products, filters = EXCLUDED.filters, \
         base_version = EXCLUDED.base_version, updated_by = EXCLUDED.updated_by, \
         updated_at = CURRENT_TIMESTAMP",
        vec![
            v_i64(state.tenant_id),
            v_str(products_text),
            v_str(filters_text),
            v_opt_str(base),
            v_str(actor.to_string()),
        ],
    )
    .await?;
    Ok(())
}

async fn review_submission(
    state: web::Data<TenantAdminState>,
    user: AdminUser,
    body: web::Json<ReviewSubmissionBody>,
) -> HttpResponse {
    if let Err(resp) = require_permission(&user, "petverse:catalog:write") {
        return resp;
    }
    if body.action != "approve" && body.action != "reject" {
        return bad_request("action must be approve or reject");
    }
    let row = match pg_one(
        &state.services.db,
        "SELECT payload::text AS payload FROM sys_ai_submission \
         WHERE id = $1 AND tenant_id = $2 AND status = 'pending'",
        vec![v_i64(body.id), v_i64(state.tenant_id)],
    )
    .await
    {
        Ok(Some(r)) => r,
        Ok(None) => return not_found("submission not found or already reviewed"),
        Err(e) => return db_err(e),
    };
    if body.action == "reject" {
        if let Err(e) = pg_exec(
            &state.services.db,
            "UPDATE sys_ai_submission SET status = 'rejected', reviewed_by = $1, reviewed_at = CURRENT_TIMESTAMP \
             WHERE id = $2",
            vec![v_str(user.sub.clone()), v_i64(body.id)],
        )
        .await
        {
            return db_err(e);
        }
        return HttpResponse::Ok().json(serde_json::json!({ "status": "rejected" }));
    }
    let payload = parse_json_text(get_str(&row, "payload").ok());
    let products: Vec<serde_json::Value> = payload
        .get("products")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if let Err(e) = merge_products_into_draft(&state, &user.sub, products).await {
        return db_err(e);
    }
    if let Err(e) = pg_exec(
        &state.services.db,
        "UPDATE sys_ai_submission SET status = 'applied', reviewed_by = $1, reviewed_at = CURRENT_TIMESTAMP \
         WHERE id = $2",
        vec![v_str(user.sub.clone()), v_i64(body.id)],
    )
    .await
    {
        return db_err(e);
    }
    HttpResponse::Ok().json(serde_json::json!({ "status": "applied" }))
}

// ---------------------------------------------------------------
// Publish catalog draft
// ---------------------------------------------------------------

async fn publish_catalog(state: web::Data<TenantAdminState>, user: AdminUser) -> HttpResponse {
    if let Err(resp) = require_permission(&user, "petverse:publish") {
        return resp;
    }
    let row = match pg_one(
        &state.services.db,
        "SELECT products::text AS products, filters::text AS filters \
         FROM sys_catalog_draft WHERE tenant_id = $1",
        vec![v_i64(state.tenant_id)],
    )
    .await
    {
        Ok(Some(r)) => r,
        Ok(None) => return not_found("no draft to publish"),
        Err(e) => return db_err(e),
    };
    let products_text = get_str(&row, "products").unwrap_or_else(|_| "[]".into());
    let filters_text = get_str(&row, "filters").unwrap_or_else(|_| "[]".into());
    let products: Vec<catalog::Product> = match serde_json::from_str(&products_text) {
        Ok(v) => v,
        Err(e) => return bad_request(format!("draft products: {e}")),
    };
    let filters: Vec<catalog::FilterCategory> = match serde_json::from_str(&filters_text) {
        Ok(v) => v,
        Err(e) => return bad_request(format!("draft filters: {e}")),
    };
    let store = pg_store(&state);
    let active = match store.load_active(state.tenant_id).await {
        Ok(active) => active,
        Err(e) => return db_err(e),
    };
    let (navigation, site_info) = match &active {
        Some(active) => (active.navigation.clone(), active.site_info.clone()),
        None => (
            Vec::new(),
            catalog::SiteInfo {
                copyright: String::new(),
                announcement: String::new(),
            },
        ),
    };
    let data_version =
        data::refresh::make_data_version(&products, &filters, &navigation, &site_info);
    let snapshot = data::snapshot::Snapshot::new(
        data_version.clone(),
        Utc::now(),
        products,
        filters,
        navigation,
        site_info,
    );
    let batch = match store
        .create_batch(
            state.tenant_id,
            "tenant-admin",
            std::time::Duration::from_secs(60),
        )
        .await
    {
        Ok(b) => b,
        Err(e) => return db_err(format!("create batch: {e}")),
    };
    let outcome = match store
        .publish_batch(state.tenant_id, &batch.batch_token, &snapshot)
        .await
    {
        Ok(o) => o,
        Err(e) => {
            let _ = store.abort_batch(&batch.batch_token).await;
            return db_err(format!("publish: {e}"));
        }
    };
    let _ = pg_exec(
        &state.services.db,
        "DELETE FROM sys_catalog_draft WHERE tenant_id = $1",
        vec![v_i64(state.tenant_id)],
    )
    .await;
    HttpResponse::Ok().json(serde_json::json!({
        "published": true,
        "data_version": outcome.data_version,
        "version_id": outcome.version_id,
    }))
}

// ---------------------------------------------------------------
// UI Screen management (home)
// ---------------------------------------------------------------

async fn get_home_screen(state: web::Data<TenantAdminState>, user: AdminUser) -> HttpResponse {
    if let Err(resp) = require_permission(&user, "petverse:ui:write") {
        return resp;
    }
    let row = match pg_one(
        &state.services.db,
        "SELECT doc::text AS doc, data_version, route FROM sys_ui_screen \
         WHERE tenant_id = $1 AND screen_key = 'home' AND active = 1",
        vec![v_i64(state.tenant_id)],
    )
    .await
    {
        Ok(r) => r,
        Err(e) => return db_err(e),
    };
    let Some(row) = row else {
        return not_found("home screen not published");
    };
    HttpResponse::Ok().json(serde_json::json!({
        "doc": parse_json_text(get_str(&row, "doc").ok()),
        "data_version": get_str(&row, "data_version").ok(),
        "route": get_str(&row, "route").ok(),
    }))
}

fn ui_validation_response(errors: &[bundle::BundleError]) -> HttpResponse {
    HttpResponse::UnprocessableEntity().json(serde_json::json!({
        "error": "UI validation failed",
        "errors": errors.iter().map(|e| serde_json::json!({
            "field": e.field,
            "message": e.message,
        })).collect::<Vec<_>>(),
    }))
}

#[allow(clippy::result_large_err)]
async fn upsert_home_draft(
    state: &TenantAdminState,
    doc: &serde_json::Value,
) -> Result<(String, String), HttpResponse> {
    let screen =
        admin::ui::validate_screen_doc("home", doc).map_err(|e| ui_validation_response(&e))?;
    let data_version = admin::ui::doc_data_version(doc);
    let doc_text = serde_json::to_string(doc).map_err(|e| bad_request(format!("doc JSON: {e}")))?;
    pg_exec(
        &state.services.db,
        "INSERT INTO sys_ui_screen (tenant_id, screen_key, route, doc, data_version, active) \
         VALUES ($1, 'home', $2, $3::jsonb, $4, NULL) \
         ON CONFLICT (tenant_id, screen_key, data_version) DO UPDATE \
         SET route = EXCLUDED.route, doc = EXCLUDED.doc \
         WHERE sys_ui_screen.active IS NULL",
        vec![
            v_i64(state.tenant_id),
            v_str(screen.route.clone()),
            v_str(doc_text),
            v_str(data_version.clone()),
        ],
    )
    .await
    .map_err(db_err)?;
    Ok((screen.route, data_version))
}

async fn save_home_screen(
    state: web::Data<TenantAdminState>,
    user: AdminUser,
    body: web::Json<serde_json::Value>,
) -> HttpResponse {
    if let Err(resp) = require_permission(&user, "petverse:ui:write") {
        return resp;
    }
    let doc = body.get("doc").cloned().unwrap_or_else(|| body.clone());
    match upsert_home_draft(&state, &doc).await {
        Ok((route, data_version)) => HttpResponse::Ok().json(serde_json::json!({
            "saved": true,
            "route": route,
            "data_version": data_version,
        })),
        Err(resp) => resp,
    }
}

async fn publish_home_screen(
    state: web::Data<TenantAdminState>,
    user: AdminUser,
    body: web::Json<serde_json::Value>,
) -> HttpResponse {
    if let Err(resp) = require_permission(&user, "petverse:publish") {
        return resp;
    }
    let data_version = if let Some(doc) = body.get("doc") {
        match upsert_home_draft(&state, doc).await {
            Ok((_, dv)) => dv,
            Err(resp) => return resp,
        }
    } else {
        body.get("data_version")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string()
    };
    if data_version.is_empty() {
        return bad_request("data_version or doc is required");
    }
    let txn = match state.services.db.begin().await {
        Ok(t) => t,
        Err(e) => return db_err(e),
    };
    if let Err(e) = pg_exec(
        &txn,
        "SELECT pg_advisory_xact_lock($1)",
        vec![v_i64(state.tenant_id)],
    )
    .await
    {
        let _ = txn.rollback().await;
        return db_err(e);
    }
    if let Err(e) = pg_exec(
        &txn,
        "UPDATE sys_ui_screen SET active = NULL \
         WHERE tenant_id = $1 AND screen_key = 'home' AND active = 1",
        vec![v_i64(state.tenant_id)],
    )
    .await
    {
        let _ = txn.rollback().await;
        return db_err(e);
    }
    let activated = match pg_exec(
        &txn,
        "UPDATE sys_ui_screen SET active = 1 \
         WHERE tenant_id = $1 AND screen_key = 'home' AND data_version = $2",
        vec![v_i64(state.tenant_id), v_str(data_version.clone())],
    )
    .await
    {
        Ok(r) if r.rows_affected() > 0 => r,
        Ok(_) => {
            let _ = txn.rollback().await;
            return not_found("screen version not found");
        }
        Err(e) => {
            let _ = txn.rollback().await;
            return db_err(e);
        }
    };
    if activated.rows_affected() == 0 {
        return not_found("screen version not found");
    }
    if let Err(e) = pg_exec(
        &txn,
        "INSERT INTO sys_ui_meta (tenant_id, ui_version) VALUES ($1, 1) \
         ON CONFLICT (tenant_id) DO UPDATE \
         SET ui_version = sys_ui_meta.ui_version + 1, updated_at = CURRENT_TIMESTAMP",
        vec![v_i64(state.tenant_id)],
    )
    .await
    {
        let _ = txn.rollback().await;
        return db_err(e);
    }
    if let Err(e) = txn.commit().await {
        return db_err(e);
    }
    HttpResponse::Ok().json(serde_json::json!({
        "published": true,
        "data_version": data_version,
    }))
}

// ---------------------------------------------------------------
// AI Ingest endpoint (abt_* AI token, not user session)
// ---------------------------------------------------------------

async fn ai_ingest_products(
    state: web::Data<TenantAdminState>,
    req: HttpRequest,
    body: web::Json<serde_json::Value>,
) -> HttpResponse {
    let token = match bearer(&req) {
        Some(t) => t,
        None => {
            return HttpResponse::Unauthorized()
                .json(serde_json::json!({ "error": "missing bearer token" }));
        }
    };
    let token_user_id = match state
        .services
        .tokens
        .store
        .resolve_ai_token(state.tenant_id, token, "catalog:write")
        .await
    {
        Ok(u) => u,
        Err(e) => {
            return HttpResponse::Unauthorized()
                .json(serde_json::json!({ "error": e.to_string() }));
        }
    };
    let products = body.get("products").cloned().unwrap_or_default();
    let Some(items) = products.as_array() else {
        return bad_request("products must be a non-empty array");
    };
    if items.is_empty() {
        return bad_request("products must be a non-empty array");
    }
    // Validate the full product shape now so drafts never contain products
    // that would fail later at publish time.
    let parsed: Result<Vec<catalog::Product>, _> =
        serde_json::from_value(serde_json::Value::Array(items.clone()));
    let errors: Vec<serde_json::Value> = match parsed {
        Ok(_) => Vec::new(),
        Err(e) => vec![serde_json::json!({ "field": "products", "message": e.to_string() })],
    };
    if !errors.is_empty() {
        return HttpResponse::UnprocessableEntity().json(serde_json::json!({
            "error": "validation failed",
            "errors": errors,
        }));
    }
    let payload_text = serde_json::to_string(&body).unwrap_or_default();
    let id_row = match pg_one(
        &state.services.db,
        "INSERT INTO sys_ai_submission (tenant_id, token_user_id, payload, validation_errors, status) \
         VALUES ($1, $2, $3::jsonb, '[]'::jsonb, 'pending') RETURNING id",
        vec![
            v_i64(state.tenant_id),
            v_str(token_user_id),
            v_str(payload_text),
        ],
    )
    .await
    {
        Ok(r) => r,
        Err(e) => return db_err(e),
    };
    let id = id_row.as_ref().and_then(|r| get_i64(r, "id").ok());
    HttpResponse::Accepted().json(serde_json::json!({
        "id": id,
        "status": "pending",
        "message": "submission received; waiting for admin review",
    }))
}

async fn ai_submission_status(
    state: web::Data<TenantAdminState>,
    req: HttpRequest,
    path: web::Path<i64>,
) -> HttpResponse {
    let token = match bearer(&req) {
        Some(t) => t,
        None => {
            return HttpResponse::Unauthorized()
                .json(serde_json::json!({ "error": "missing bearer token" }));
        }
    };
    if let Err(e) = state
        .services
        .tokens
        .store
        .resolve_ai_token(state.tenant_id, token, "catalog:write")
        .await
    {
        return HttpResponse::Unauthorized().json(serde_json::json!({ "error": e.to_string() }));
    }
    let id = path.into_inner();
    let row = match pg_one(
        &state.services.db,
        "SELECT status, CAST(created_at AS TEXT) AS created_at \
         FROM sys_ai_submission WHERE id = $1 AND tenant_id = $2",
        vec![v_i64(id), v_i64(state.tenant_id)],
    )
    .await
    {
        Ok(r) => r,
        Err(e) => return db_err(e),
    };
    let Some(row) = row else {
        return not_found("submission not found");
    };
    HttpResponse::Ok().json(serde_json::json!({
        "id": id,
        "status": get_str(&row, "status").ok(),
        "created_at": row.try_get::<Option<String>>("", "created_at").ok().flatten(),
    }))
}

// ---------------------------------------------------------------
// Router wiring
// ---------------------------------------------------------------

fn register_admin(cfg: &mut web::ServiceConfig) {
    cfg.route("/ai-token", web::post().to(create_ai_token))
        .route("/ai-tokens", web::get().to(list_ai_tokens))
        .route("/ai-tokens/revoke", web::post().to(revoke_ai_token))
        .route("/catalog/draft", web::get().to(get_catalog_draft))
        .route("/catalog/draft", web::put().to(save_catalog_draft))
        .route("/catalog/publish", web::post().to(publish_catalog))
        .route("/submissions", web::get().to(list_ai_submissions))
        .route("/submissions/review", web::post().to(review_submission))
        .route("/ui/screens/home", web::get().to(get_home_screen))
        .route("/ui/screens/home", web::put().to(save_home_screen))
        .route(
            "/ui/screens/home/publish",
            web::post().to(publish_home_screen),
        );
}

fn register_ai(cfg: &mut web::ServiceConfig) {
    cfg.route("/catalog/products", web::post().to(ai_ingest_products))
        .route("/submissions/{id}", web::get().to(ai_submission_status));
}

pub fn tenant_admin_configure(state: Arc<TenantAdminState>) -> library_restapi::Configure {
    Arc::new(move |cfg: &mut web::ServiceConfig| {
        if let Some(auth_state) = state.auth_state.clone() {
            cfg.app_data(web::Data::new(auth_state));
        }
        cfg.app_data(web::Data::new(state.clone()))
            .service(
                web::scope(&format!("/api/{}/v1/admin", state.slug))
                    .wrap(from_fn(tenant_admin_scope))
                    .configure(register_admin),
            )
            .service(web::scope(&format!("/api/{}/v1/ai", state.slug)).configure(register_ai));
    }) as library_restapi::Configure
}
