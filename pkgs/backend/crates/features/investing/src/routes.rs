//! Actix routes port từ `services/src/api/investing/{v1,v2}.rs` (axum).
//!
//! Khác bản gốc:
//! - Tenant lấy từ slug lúc mount (`/api/<slug>/v{1,2}/investing/...`), không
//!   đọc header `X-Tenant-Id` (chuẩn mono: slug không bao giờ từ request).
//! - Bỏ Redis response-cache (`models::cache`) — gọi thẳng model.
//! - `heatmap`, `rrg`, SSE `last-price` và `stores/search` (Redis index)
//!   chưa port: trả 501 `error` rõ ràng thay vì 404. Investing GraphQL
//!   (`goldMarketList`/`storeList`/...) được merge vào
//!   `POST /api/<slug>/v1/graphql` (xem [`crate::graphql`]).
//! - `MAP_INVESTING_API` env (JSON name→sys_api_map name) thay cho secret
//!   store của algorithm; `BROKER` env cho v2 như bản gốc.

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use actix_web::dev::Payload;
use actix_web::{FromRequest, HttpRequest, HttpResponse, web};
use serde::Deserialize;

use dynapi::ApiType;
use sea_orm::DbErr;

use crate::InvestingService;
use crate::service::{Investing, Price};

type Resp = HttpResponse;

fn json_resp(
    status: actix_web::http::StatusCode,
    mut obj: serde_json::Map<String, serde_json::Value>,
) -> Resp {
    obj.retain(|_, v| !v.is_null());
    HttpResponse::build(status).json(serde_json::Value::Object(obj))
}

fn ok(fields: Vec<(&str, serde_json::Value)>) -> Resp {
    let mut m = serde_json::Map::new();
    for (k, v) in fields {
        m.insert(k.to_string(), v);
    }
    json_resp(actix_web::http::StatusCode::OK, m)
}

fn err(status: actix_web::http::StatusCode, msg: impl std::fmt::Display) -> Resp {
    json_resp(
        status,
        serde_json::Map::from_iter([("error".to_string(), serde_json::json!(msg.to_string()))]),
    )
}

fn not_implemented(what: &str) -> Resp {
    err(
        actix_web::http::StatusCode::NOT_IMPLEMENTED,
        format!("{what} not ported yet (needs schemas/pine/analysis)"),
    )
}

fn db_err(e: DbErr) -> Resp {
    err(actix_web::http::StatusCode::INTERNAL_SERVER_ERROR, e)
}

#[derive(Deserialize, Default)]
pub struct Paging {
    pub after: Option<i64>,
    pub limit: Option<u64>,
    pub detail: Option<bool>,
}

#[derive(Deserialize)]
pub struct CandlesQuery {
    pub resolution: String,
    pub from: i64,
    pub to: i64,
    pub limit: Option<usize>,
}

#[derive(Clone)]
pub struct Ctx {
    tenant_id: i64,
    svc: Arc<InvestingService>,
}

impl Ctx {
    fn inv(&self) -> &Investing {
        &self.svc.model
    }
}

// Per-request context: the tenant is resolved from the request slug and the
// global slug→tenant map, not from a shared `web::Data<Ctx>`. A single shared
// Ctx would make every tenant's routes resolve to the last-mounted tenant.
impl FromRequest for Ctx {
    type Error = actix_web::Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self, Self::Error>> + Send>>;

    fn from_request(req: &HttpRequest, _payload: &mut Payload) -> Self::Future {
        // Extract synchronously so the boxed future is Send (the `&HttpRequest`
        // borrow is not).
        let slug = req
            .path()
            .strip_prefix("/api/")
            .and_then(|rest| rest.split('/').next())
            .map(|slug| slug.to_string());
        let tenants: Option<HashMap<String, i64>> = req
            .app_data::<web::Data<HashMap<String, i64>>>()
            .map(|data| data.get_ref().clone());
        let svc: Option<Arc<InvestingService>> = req
            .app_data::<web::Data<Arc<InvestingService>>>()
            .map(|data| data.get_ref().clone());
        Box::pin(async move {
            let Some(slug) = slug else {
                return Err(actix_web::error::ErrorInternalServerError(
                    "missing tenant slug",
                ));
            };
            let Some(tenants) = tenants else {
                return Err(actix_web::error::ErrorInternalServerError(
                    "missing tenant map",
                ));
            };
            let Some(svc) = svc else {
                return Err(actix_web::error::ErrorInternalServerError(
                    "missing investing service",
                ));
            };
            let tenant_id = tenants
                .get(&slug)
                .copied()
                .ok_or_else(|| actix_web::error::ErrorInternalServerError("unknown tenant slug"))?;
            Ok(Ctx { tenant_id, svc })
        })
    }
}

// ─── v1: ohcl ────────────────────────────────────────────────────────────────

async fn get_candles(
    ctx: Ctx,
    path: web::Path<(String, String)>,
    q: web::Query<CandlesQuery>,
) -> Resp {
    let (broker, symbol) = path.into_inner();
    let broker = broker.to_lowercase();
    let real = match ctx
        .inv()
        .convert_to_real_broker(ctx.tenant_id, &broker)
        .await
    {
        Ok(b) => b,
        Err(e) => {
            return err(
                actix_web::http::StatusCode::NOT_FOUND,
                format!("Failed to calculate OHCL: {e}"),
            );
        }
    };
    if let Err(e) = ctx
        .inv()
        .validate_broker_candlesticks_limit(ctx.tenant_id, &real, &None, q.from)
        .await
    {
        return err(
            actix_web::http::StatusCode::NOT_FOUND,
            format!("Limit data access: {e}"),
        );
    }
    let resolution = match ctx
        .inv()
        .convert_to_broker_resolution(ctx.tenant_id, &real, &q.resolution)
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return err(
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to convert resolution: {e}"),
            );
        }
    };
    match ctx
        .svc
        .candles
        .get_candlesticks(
            &real,
            &symbol.to_uppercase(),
            &resolution,
            q.from,
            q.to,
            q.limit.unwrap_or(0),
        )
        .await
    {
        Ok(candles) => ok(vec![("ohcl", serde_json::json!(candles))]),
        Err(e) => err(
            if e.kind() == std::io::ErrorKind::NotFound {
                actix_web::http::StatusCode::NOT_FOUND
            } else {
                actix_web::http::StatusCode::INTERNAL_SERVER_ERROR
            },
            format!("Failed to fetch OHLC: {e}"),
        ),
    }
}

async fn get_resolutions(ctx: web::Data<Ctx>) -> Resp {
    match ctx.inv().list_resolutions(ctx.tenant_id).await {
        Ok(v) => ok(vec![("resolutions", serde_json::json!(v))]),
        Err(e) => db_err(e),
    }
}

async fn get_brokers(ctx: Ctx, q: web::Query<Paging>) -> Resp {
    let after = q.after.unwrap_or(0) as i32;
    let limit = q.limit.unwrap_or(100);
    match ctx
        .inv()
        .list_brokers(ctx.tenant_id, after, limit, &None)
        .await
    {
        Ok((brokers, _)) => ok(vec![("brokers", serde_json::json!(brokers))]),
        Err(e) => db_err(e),
    }
}

async fn get_products(ctx: Ctx, path: web::Path<String>) -> Resp {
    let broker = path.into_inner().to_lowercase();
    if let Err(e) = ctx
        .inv()
        .validate_broker_listing_limit(ctx.tenant_id, &broker, &None)
        .await
    {
        return db_err(e);
    }
    match ctx.inv().list_products(ctx.tenant_id, &broker).await {
        Ok(v) => ok(vec![("products", serde_json::json!(v))]),
        Err(e) => db_err(e),
    }
}

async fn get_symbols_all(ctx: Ctx, path: web::Path<String>, q: web::Query<Paging>) -> Resp {
    let broker = path.into_inner();
    let after = q.after.unwrap_or(0);
    let limit = q.limit.unwrap_or(100);
    if let Err(e) = ctx
        .inv()
        .validate_broker_listing_limit(ctx.tenant_id, &broker, &None)
        .await
    {
        return err(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to get list of products: {e}"),
        );
    }
    match ctx.inv().is_broker_enabled(ctx.tenant_id, &broker).await {
        Ok(true) => {}
        Ok(false) => {
            return err(
                actix_web::http::StatusCode::FORBIDDEN,
                format!("Broker {broker} is blocked"),
            );
        }
        Err(e) => return db_err(e),
    }
    let broker_id = match ctx.inv().get_broker_id(ctx.tenant_id, &broker).await {
        Ok(id) => id,
        Err(e) => return err(actix_web::http::StatusCode::NOT_FOUND, e),
    };
    let local = ctx
        .inv()
        .list_symbols_by_broker(ctx.tenant_id, broker_id)
        .await
        .unwrap_or_default();
    if !local.is_empty() {
        return ok(vec![("symbols", serde_json::json!(local))]);
    }
    // Fallback ngoài: sys_api_map qua MAP_INVESTING_API (như bản gốc).
    let Some(mapping_name) = ctx.svc.api_mapping.get("get_list_of_symbols") else {
        return err(
            actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
            "API mapping configuration missing",
        );
    };
    let api_name = format!("{mapping_name}:{broker}");
    let mut headers = HashMap::new();
    if let Ok(token) = ctx
        .svc
        .tokens
        .get_service_token(ctx.tenant_id, &broker)
        .await
        && let Ok(s) = String::from_utf8(token)
    {
        headers.insert("Authorization".to_string(), format!("Bearer {s}"));
    }
    match ctx
        .svc
        .registry
        .perform_api_by_api_name(
            ctx.tenant_id,
            &api_name,
            ApiType::Read,
            vec![after.to_string(), limit.to_string()],
            headers,
            None,
        )
        .await
    {
        Ok((data, _ttl)) => {
            let symbols: Vec<String> = data
                .into_iter()
                .map(|v| {
                    v.as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| v.to_string())
                })
                .collect();
            ok(vec![("symbols", serde_json::json!(symbols))])
        }
        Err(e) => err(
            actix_web::http::StatusCode::BAD_GATEWAY,
            format!("Broker query failed: {e}"),
        ),
    }
}

async fn get_symbols_by_product(ctx: Ctx, path: web::Path<(String, String)>) -> Resp {
    let (broker, product) = path.into_inner();
    let broker_id = match ctx.inv().get_broker_id(ctx.tenant_id, &broker).await {
        Ok(id) => id,
        Err(e) => return err(actix_web::http::StatusCode::NOT_FOUND, e),
    };
    let product_id = match ctx.inv().get_product_id(ctx.tenant_id, &product).await {
        Ok(id) => id,
        Err(e) => return err(actix_web::http::StatusCode::NOT_FOUND, e),
    };
    match ctx
        .inv()
        .list_symbols_by_product(ctx.tenant_id, broker_id, product_id)
        .await
    {
        Ok(v) => ok(vec![("symbols", serde_json::json!(v))]),
        Err(e) => db_err(e),
    }
}

async fn upsert_symbol(ctx: Ctx, path: web::Path<(String, String, String)>) -> Resp {
    let (broker, product, symbol_code) = path.into_inner();
    let broker_id = match ctx.inv().get_broker_id(ctx.tenant_id, &broker).await {
        Ok(id) => id,
        Err(e) => return db_err(e),
    };
    let product_id = match ctx.inv().get_product_id(ctx.tenant_id, &product).await {
        Ok(id) => id,
        Err(e) => return db_err(e),
    };
    if let Err(e) = ctx
        .inv()
        .upsert_symbol(ctx.tenant_id, broker_id, product_id, &symbol_code)
        .await
    {
        return db_err(e);
    }
    match ctx
        .inv()
        .get_symbol_id(ctx.tenant_id, broker_id, None, &symbol_code)
        .await
    {
        Ok(id) => ok(vec![(
            "symbol",
            serde_json::json!({ "id": id, "name": symbol_code }),
        )]),
        Err(e) => db_err(e),
    }
}

async fn latest_price(ctx: &Ctx, broker: &str, symbol: &str, product: &str) -> Option<Price> {
    let storing = ctx
        .inv()
        .is_product_storing_data(ctx.tenant_id, &product.to_string(), &broker.to_string())
        .await
        .unwrap_or(false);
    let symbol_id = if storing {
        let broker_id = ctx
            .inv()
            .get_broker_id(ctx.tenant_id, &broker.to_string())
            .await
            .ok()?;
        ctx.inv()
            .get_symbol_id(ctx.tenant_id, broker_id, None, &symbol.to_string())
            .await
            .ok()?
    } else {
        0
    };
    if symbol_id > 0
        && let Ok(map) = ctx.inv().get_price(ctx.tenant_id, &[symbol_id], None).await
        && let Some(p) = map.get(&symbol_id)
    {
        return Some(p.clone());
    }
    // Fallback ngoài qua sys_api_map: get_price_of_{SYMBOL}_in_{broker}.
    let func = format!("get_price_of_{symbol}_in_{broker}");
    let api_name = ctx.svc.api_mapping.get(&func)?;
    let mut headers = HashMap::new();
    if let Ok(token) = ctx
        .svc
        .tokens
        .get_service_token(ctx.tenant_id, broker)
        .await
        && let Ok(s) = String::from_utf8(token)
    {
        headers.insert("Authorization".to_string(), format!("Bearer {s}"));
    }
    let (data, _) = ctx
        .svc
        .registry
        .perform_api_by_api_name(
            ctx.tenant_id,
            api_name,
            ApiType::Read,
            vec![],
            headers,
            None,
        )
        .await
        .ok()?;
    let first = data.first()?;
    Some(Price {
        buy: first.get("buy")?.as_f64()? as f32,
        sell: first.get("sell")?.as_f64()? as f32,
        ..Default::default()
    })
}

async fn get_symbol_price(ctx: Ctx, path: web::Path<(String, String, String)>) -> Resp {
    let (broker, product, symbol) = path.into_inner();
    match latest_price(&ctx, &broker, &symbol, &product).await {
        Some(price) => ok(vec![("price", serde_json::json!(price))]),
        None => err(
            actix_web::http::StatusCode::NOT_FOUND,
            format!("No price for {symbol}"),
        ),
    }
}

// ─── v2: stores / prices / symbols ───────────────────────────────────────────

fn broker_env() -> String {
    std::env::var("BROKER").unwrap_or_else(|_| "gold".to_string())
}

async fn list_symbols_v2(ctx: Ctx, q: web::Query<Paging>) -> Resp {
    let after = q.after.unwrap_or(0) as i32;
    let limit = q.limit.unwrap_or(10);
    let detail = q.detail.unwrap_or(false);
    match ctx
        .inv()
        .list_paginated_symbols(ctx.tenant_id, &broker_env(), after, limit, detail, None)
        .await
    {
        Ok(data) => {
            let next_after = if data.len() as u64 == limit {
                data.last().and_then(|s| s.id)
            } else {
                None
            };
            ok(vec![(
                "symbols",
                serde_json::json!({ "data": data, "next_after": next_after }),
            )])
        }
        Err(e) => db_err(e),
    }
}

async fn list_stores(ctx: Ctx, q: web::Query<Paging>) -> Resp {
    match ctx
        .inv()
        .list_paginated_stores(
            ctx.tenant_id,
            q.after.unwrap_or(0) as i32,
            q.limit.unwrap_or(100),
            q.detail.unwrap_or(false),
        )
        .await
    {
        Ok(data) => {
            let next_after = if data.len() as u64 == q.limit.unwrap_or(100) {
                data.last().and_then(|s| s.id)
            } else {
                None
            };
            ok(vec![(
                "stores",
                serde_json::json!({ "data": data, "next_after": next_after }),
            )])
        }
        Err(e) => db_err(e),
    }
}

async fn create_stores(ctx: Ctx, body: web::Json<Vec<crate::service::Store>>) -> Resp {
    match ctx
        .inv()
        .create_stores(ctx.tenant_id, body.into_inner())
        .await
    {
        Ok(stores) => ok(vec![("stores", serde_json::json!(stores))]),
        Err(e) => db_err(e),
    }
}

async fn list_price_of_store(ctx: Ctx, path: web::Path<String>) -> Resp {
    let store = path.into_inner();
    let store_id = match ctx
        .inv()
        .get_store_detail(ctx.tenant_id, &store, 0, 0, false)
        .await
    {
        Ok(s) => match s.id {
            Some(id) => id,
            None => {
                return err(
                    actix_web::http::StatusCode::NOT_FOUND,
                    format!("store '{store}' not found"),
                );
            }
        },
        Err(e) => return db_err(e),
    };
    match ctx
        .inv()
        .list_current_price_of_store(ctx.tenant_id, store_id)
        .await
    {
        Ok(map) => ok(vec![("prices", serde_json::json!({ "data": map }))]),
        Err(e) => db_err(e),
    }
}

#[derive(Deserialize, Default)]
pub struct PricePaging {
    pub after: Option<i32>,
    pub limit: Option<u64>,
    #[allow(dead_code)]
    pub degree: Option<f64>,
}

/// Optional scope filter carried over from algorithm's
/// `SCOPES_FOR_FILTERING_BY_PROVINCES`. Unset/empty means no anchor filter,
/// which keeps mono/dev databases without `ohcl_product_anchors` working.
fn province_scopes() -> Result<Vec<i32>, String> {
    match std::env::var("SCOPES_FOR_FILTERING_BY_PROVINCES") {
        Ok(raw) if !raw.trim().is_empty() => raw
            .split(',')
            .map(|s| {
                s.trim().parse::<i32>().map_err(|_| {
                    "SCOPES_FOR_FILTERING_BY_PROVINCES contains invalid number".to_string()
                })
            })
            .collect(),
        _ => Ok(Vec::new()),
    }
}

/// `GET /prices/by-province/{provinces}?limit=5&degree=10000000[&after=id]`
/// Trả về một mảng, mỗi tỉnh một `{ prices: { data, next_after } }`. `data`
/// key theo tên tiệm, mỗi tiệm một dòng là sản phẩm vàng chủ lực của tiệm
/// (`buy`/`sell` chia `degree`, kèm `product` để UI hiển thị). `next_after`
/// là `ohcl_stores.id` của tiệm cuối trang; trang sau truyền lại qua `after`.
async fn prices_by_province(ctx: Ctx, path: web::Path<String>, q: web::Query<PricePaging>) -> Resp {
    let mut provinces: Vec<String> = path
        .into_inner()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    provinces.sort();
    provinces.dedup();

    if provinces.is_empty() {
        return err(
            actix_web::http::StatusCode::BAD_REQUEST,
            "Empty provinces, please missing information",
        );
    }
    if provinces.len() > 5 {
        return err(
            actix_web::http::StatusCode::BAD_REQUEST,
            "Too much provinces, please reduce to be bellow 5",
        );
    }
    let limit = q.limit.unwrap_or(10);
    if limit == 0 || limit > 10 {
        return err(
            actix_web::http::StatusCode::BAD_REQUEST,
            "`limit` must be between 1 and 10",
        );
    }
    let scopes = match province_scopes() {
        Ok(scopes) => scopes,
        Err(message) => {
            return err(actix_web::http::StatusCode::INTERNAL_SERVER_ERROR, message);
        }
    };
    let after = q.after.unwrap_or(0);

    let data = match ctx
        .inv()
        .list_paginated_store_prices_by_provinces(ctx.tenant_id, &provinces, scopes, after, limit)
        .await
    {
        Ok(data) => data,
        Err(e) => return db_err(e),
    };

    let degree = q.degree.filter(|d| *d > 0.0).map(|d| d as f32);
    let response: Vec<serde_json::Value> = provinces
        .iter()
        .filter_map(|province| {
            let rows = data.province_prices_map.get(province)?;
            let mut localized: BTreeMap<String, serde_json::Value> = BTreeMap::new();
            for row in rows {
                let (buy, sell) = match degree {
                    Some(deg) => (row.buy / deg, row.sell / deg),
                    None => (row.buy, row.sell),
                };
                localized.insert(
                    row.store.clone(),
                    serde_json::json!({
                        "buy": buy,
                        "sell": sell,
                        "product": row.product,
                    }),
                );
            }
            Some(serde_json::json!({
                "prices": {
                    "data": localized,
                    "next_after": data.next_after,
                }
            }))
        })
        .collect();

    HttpResponse::Ok().json(response)
}

async fn prices_by_product_id(
    ctx: Ctx,
    path: web::Path<String>,
    q: web::Query<PricePaging>,
) -> Resp {
    let ids: Vec<i32> = path
        .into_inner()
        .split(',')
        .filter_map(|s| s.trim().parse().ok())
        .collect();
    match ctx.inv().get_price(ctx.tenant_id, &ids, None).await {
        Ok(map) => {
            // Poller của bảng quốc gia gửi `degree` để giá cập nhật cùng thang
            // với giá SSR (`degree=1000000` → triệu đồng/chỉ).
            let degree = q.degree.filter(|d| *d > 0.0).map(|d| d as f32);
            let data: serde_json::Map<String, serde_json::Value> = map
                .into_iter()
                .map(|(k, v)| {
                    let value = match degree {
                        Some(deg) => serde_json::json!({
                            "buy": v.buy / deg,
                            "sell": v.sell / deg,
                            "diff": v.diff.map(|(buy, sell)| (buy / deg, sell / deg)),
                            "timestamp": v.timestamp,
                        }),
                        None => serde_json::json!(v),
                    };
                    (k.to_string(), value)
                })
                .collect();
            let next_after = if data.len() as u64 == q.limit.unwrap_or(0) {
                ids.last().copied()
            } else {
                None
            };
            ok(vec![(
                "prices",
                serde_json::json!({ "data": data, "next_after": next_after }),
            )])
        }
        Err(e) => db_err(e),
    }
}

async fn list_store_products(ctx: Ctx, path: web::Path<String>, q: web::Query<Paging>) -> Resp {
    let store = path.into_inner();
    match ctx
        .inv()
        .get_store_detail(
            ctx.tenant_id,
            &store,
            q.after.unwrap_or(0) as i32,
            q.limit.unwrap_or(100),
            q.detail.unwrap_or(false),
        )
        .await
    {
        Ok(store) => ok(vec![("store", serde_json::json!(store))]),
        Err(e) => db_err(e),
    }
}

async fn create_store_products(
    ctx: Ctx,
    path: web::Path<String>,
    body: web::Json<Vec<crate::service::Product>>,
) -> Resp {
    let store = path.into_inner();
    let broker_id = match ctx.inv().get_broker_id(ctx.tenant_id, &broker_env()).await {
        Ok(id) => id,
        Err(e) => return db_err(e),
    };
    match ctx
        .inv()
        .create_products(ctx.tenant_id, broker_id, &store, body.into_inner())
        .await
    {
        Ok(products) => ok(vec![("products", serde_json::json!(products))]),
        Err(e) => db_err(e),
    }
}

async fn price_of_store_product(ctx: Ctx, path: web::Path<(String, String)>) -> Resp {
    let (store, product) = path.into_inner();
    let product_id = match ctx
        .inv()
        .get_product_id_from_website(ctx.tenant_id, &store, &product)
        .await
    {
        Ok(id) => id,
        Err(e) => return err(actix_web::http::StatusCode::NOT_FOUND, e),
    };
    match ctx
        .inv()
        .get_price(ctx.tenant_id, &[product_id], None)
        .await
    {
        Ok(map) => ok(vec![("price", serde_json::json!(map.get(&product_id)))]),
        Err(e) => db_err(e),
    }
}

/// Xác thực chữ ký device cho route ghi giá. Trả `Ok(principal)` nếu có
/// chữ ký hợp lệ; `Ok(None)` nếu request không kèm chữ ký và chế độ enforce
/// đang tắt; `Err(resp)` nếu bị từ chối. `Resp` được box để tránh
/// `clippy::result_large_err` (HttpResponse >= 128 bytes).
async fn device_guard(
    req: &HttpRequest,
    ctx: &Ctx,
    raw_body: &[u8],
    scope: &str,
) -> Result<Option<device::verify::DevicePrincipal>, Box<Resp>> {
    let Some(service) = ctx.svc.devices.as_ref() else {
        return Ok(None);
    };
    let headers = match device::verify::DeviceHeaders::from_request(req) {
        Ok(Some(h)) => h,
        Ok(None) => {
            if service.config().enforce {
                return Err(Box::new(err(
                    actix_web::http::StatusCode::UNAUTHORIZED,
                    "missing device signature",
                )));
            }
            return Ok(None);
        }
        Err(e) => {
            return Err(Box::new(err(
                actix_web::http::StatusCode::BAD_REQUEST,
                e.to_string(),
            )));
        }
    };
    let path_and_query = req
        .uri()
        .path_and_query()
        .map(|p| p.as_str())
        .unwrap_or_else(|| req.path());
    let principal = match device::verify::verify_request(
        service,
        &headers,
        req.method().as_str(),
        path_and_query,
        raw_body,
        chrono::Utc::now(),
    )
    .await
    {
        Ok(p) => p,
        Err(e) => {
            use device::DeviceVerifyError as E;
            let (status, msg) = match e {
                E::Malformed(m) => (actix_web::http::StatusCode::BAD_REQUEST, m),
                E::Missing => (
                    actix_web::http::StatusCode::UNAUTHORIZED,
                    "missing device signature".to_string(),
                ),
                E::Invalid => (
                    actix_web::http::StatusCode::UNAUTHORIZED,
                    "invalid device signature".to_string(),
                ),
                E::StaleTimestamp => (
                    actix_web::http::StatusCode::UNAUTHORIZED,
                    "stale timestamp".to_string(),
                ),
                E::Replay => (
                    actix_web::http::StatusCode::UNAUTHORIZED,
                    "replayed nonce".to_string(),
                ),
                E::Expired => (
                    actix_web::http::StatusCode::UNAUTHORIZED,
                    "device key expired".to_string(),
                ),
                E::Revoked => (
                    actix_web::http::StatusCode::UNAUTHORIZED,
                    "device revoked or unknown".to_string(),
                ),
                E::TenantMismatch => (
                    actix_web::http::StatusCode::FORBIDDEN,
                    "device tenant mismatch".to_string(),
                ),
                E::MissingScope(s) => (
                    actix_web::http::StatusCode::FORBIDDEN,
                    format!("missing scope: {s}"),
                ),
                E::Unavailable(m) => (
                    actix_web::http::StatusCode::SERVICE_UNAVAILABLE,
                    format!("verification unavailable: {m}"),
                ),
            };
            return Err(Box::new(err(status, msg)));
        }
    };
    if let Err(e) = device::verify::check_tenant(&principal, ctx.tenant_id) {
        return Err(Box::new(err(
            actix_web::http::StatusCode::FORBIDDEN,
            e.to_string(),
        )));
    }
    if let Err(e) = device::verify::check_scope(&principal, scope) {
        return Err(Box::new(err(
            actix_web::http::StatusCode::FORBIDDEN,
            e.to_string(),
        )));
    }
    Ok(Some(principal))
}

fn signed_json_response(
    service: &device::DeviceService,
    principal: &device::verify::DevicePrincipal,
    status: actix_web::http::StatusCode,
    body: &serde_json::Value,
) -> Resp {
    let bytes = serde_json::to_vec(body).unwrap_or_else(|_| b"{}".to_vec());
    let response_nonce = device::verify::random_nonce();
    let now = chrono::Utc::now();
    let mut builder = HttpResponse::build(status);
    builder.content_type("application/json");
    if let Ok((ts, nonce, sig)) = device::verify::sign_response(
        service,
        principal,
        status.as_u16(),
        &bytes,
        now,
        &response_nonce,
    ) {
        for (name, value) in [
            (device::verify::H_SERVER_TIMESTAMP, ts),
            (device::verify::H_SERVER_NONCE, nonce),
            (device::verify::H_SERVER_SIGNATURE, sig),
        ] {
            if let Ok(v) = actix_web::http::header::HeaderValue::from_str(&value) {
                builder.insert_header((actix_web::http::header::HeaderName::from_static(name), v));
            }
        }
    }
    builder.body(bytes)
}

async fn ingest_price(
    req: HttpRequest,
    ctx: Ctx,
    path: web::Path<(String, String)>,
    raw: web::Bytes,
) -> Resp {
    let (store, product) = path.into_inner();
    let principal = match device_guard(&req, &ctx, &raw, "price:write").await {
        Ok(p) => p,
        Err(resp) => return *resp,
    };
    let body: Price = match serde_json::from_slice(&raw) {
        Ok(b) => b,
        Err(e) => {
            return err(
                actix_web::http::StatusCode::BAD_REQUEST,
                format!("invalid body: {e}"),
            );
        }
    };
    let product_id = match ctx
        .inv()
        .get_product_id_from_website(ctx.tenant_id, &store, &product)
        .await
    {
        Ok(id) => id,
        Err(e) => return err(actix_web::http::StatusCode::NOT_FOUND, e),
    };
    match ctx.inv().update_price(product_id, &body).await {
        Ok(()) => {
            let body = serde_json::json!({});
            match (principal.as_ref(), ctx.svc.devices.as_ref()) {
                (Some(p), Some(service)) => {
                    signed_json_response(service, p, actix_web::http::StatusCode::OK, &body)
                }
                _ => HttpResponse::Ok().json(body),
            }
        }
        Err(e) => db_err(e),
    }
}

async fn symbol_of_store_product(ctx: Ctx, path: web::Path<(String, String)>) -> Resp {
    let (store, product) = path.into_inner();
    match ctx
        .inv()
        .store_product_name_to_symbol(ctx.tenant_id, &store, &product)
        .await
    {
        Ok(symbol) => ok(vec![("symbol", serde_json::json!(symbol))]),
        Err(e) => err(actix_web::http::StatusCode::NOT_FOUND, e),
    }
}

// ─── sys_api_map reads (algorithm `/seo/schemas/:id/query` contract) ────────

/// Perform a `sys_api_map` entry by name. Query params are sorted by key and
/// passed positionally into the configured URL template (`{}`), matching the
/// algorithm's schema-query proxy: the row owns URL/parser/ttl, so this route
/// carries no API-specific code.
async fn perform_api_map(
    ctx: Ctx,
    path: web::Path<String>,
    q: web::Query<HashMap<String, String>>,
) -> Resp {
    let name = path.into_inner();
    let mut keys: Vec<&String> = q.keys().collect();
    keys.sort();
    let args: Vec<String> = keys.iter().filter_map(|k| q.get(*k).cloned()).collect();
    // WebSocket rows (ws://|wss://) are bridged to SSE; HTTP rows keep JSON.
    match ctx
        .svc
        .registry
        .open_stream_by_api_name(ctx.tenant_id, &name, args.clone(), HashMap::new())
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
        Err(e) => {
            return err(
                actix_web::http::StatusCode::BAD_GATEWAY,
                format!("api `{name}` failed: {e}"),
            );
        }
    }
    match ctx
        .svc
        .registry
        .perform_api_by_api_name(
            ctx.tenant_id,
            &name,
            ApiType::Read,
            args,
            HashMap::new(),
            None,
        )
        .await
    {
        Ok((data, _)) => ok(vec![("query", serde_json::json!(data))]),
        Err(e) => err(
            actix_web::http::StatusCode::BAD_GATEWAY,
            format!("api `{name}` failed: {e}"),
        ),
    }
}

/// Mount `/api/<slug>/v1/investing` (OHCL candles) and
/// `/api/<slug>/v2/investing` (stores/prices/symbols, sys_api_map reads),
/// matching the original `api/investing/{v1,v2}.rs` split.
pub fn configure(slug: &str) -> impl Fn(&mut web::ServiceConfig) + Send + Sync + 'static {
    let v1 = format!("/api/{slug}/v1/investing");
    let v2 = format!("/api/{slug}/v2/investing");
    move |cfg: &mut web::ServiceConfig| {
        cfg.service(
            web::scope(&v1)
                .route(
                    "/ohcl/candles/{broker}/{symbol}",
                    web::get().to(get_candles),
                )
                .route("/ohcl/resolution", web::get().to(get_resolutions))
                .route("/ohcl/brokers", web::get().to(get_brokers))
                .route("/ohcl/brokers/{broker}/all", web::get().to(get_symbols_all))
                .route("/ohcl/products/{broker}", web::get().to(get_products))
                .route(
                    "/ohcl/symbols/{broker}/{product}",
                    web::get().to(get_symbols_by_product),
                )
                .route(
                    "/ohcl/symbols/{broker}/{product}/{symbol}",
                    web::get().to(get_symbol_price),
                )
                .route(
                    "/ohcl/symbols/{broker}/{product}/{symbol}",
                    web::post().to(upsert_symbol),
                )
                .route(
                    "/ohcl/heatmap/{broker}/{symbol}",
                    web::get()
                        .to(|_: web::Path<(String, String)>| async { not_implemented("heatmap") }),
                )
                .route(
                    "/ohcl/rrg/{broker}/{symbol}",
                    web::get()
                        .to(|_: web::Path<(String, String)>| async { not_implemented("rrg") }),
                )
                .route(
                    "/ohcl/last-price/{broker}/{symbol}",
                    web::get().to(|_: web::Path<(String, String)>| async {
                        not_implemented("SSE last-price")
                    }),
                ),
        )
        .service(
            web::scope(&v2)
                .route("/symbols", web::get().to(list_symbols_v2))
                .route("/stores", web::get().to(list_stores))
                .route("/stores", web::post().to(create_stores))
                .route("/stores/{store}/price", web::get().to(list_price_of_store))
                .route(
                    "/stores/{store}/products",
                    web::get().to(list_store_products),
                )
                .route(
                    "/stores/{store}/products",
                    web::post().to(create_store_products),
                )
                .route(
                    "/stores/{store}/products/{product}/price",
                    web::get().to(price_of_store_product),
                )
                .route(
                    "/stores/{store}/products/{product}/price",
                    web::post().to(ingest_price),
                )
                .route(
                    "/stores/{store}/products/{product}/symbol",
                    web::get().to(symbol_of_store_product),
                )
                .route(
                    "/prices/by-province/{provinces}",
                    web::get().to(prices_by_province),
                )
                .route(
                    "/prices/by-products/{ids}",
                    web::get().to(prices_by_product_id),
                )
                .route("/api-map/{name}", web::get().to(perform_api_map))
                .route(
                    "/stores/search",
                    web::get().to(|_: web::Query<serde_json::Value>| async {
                        not_implemented("store search (Redis index)")
                    }),
                ),
        );
    }
}
