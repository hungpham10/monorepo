//! API v1 tenant routes: health, feedback, GraphQL (data + render), and
//! REST read-only (`filters`/`products`/`product`/`compare`/`search`).
//! Paths are `/api/<slug>/v1/<feature>`
//! (see [`crate::api::version`]); composed into the tenant module by
//! [`crate::api::modules::tenant_module`].
//!
//! Handlers are built per slug and capture the slug + `TenantRuntime`
//! directly — the slug never comes from the request body or path params, so
//! a crafted request cannot cross tenants. No snapshot yet → 503 +
//! `Retry-After: 5` (module still mounted, `docs/08 §2`).

use std::any::Any;
use std::path::PathBuf;
use std::sync::Arc;

use actix_web::http::Method;
use actix_web::http::header::{HeaderName, HeaderValue};
use library_restapi::{
    ApiError, FieldError, GraphqlOutput, GraphqlRequest, HandlerRef, Input, Module, Output, Route,
    downcast, handler_fn,
};
use serde::{Deserialize, Serialize};

use data::{TenantRuntime, TenantStatus};

use crate::api::version::{V1, tenant_path};

fn version_headers(v: &str) -> Vec<(HeaderName, HeaderValue)> {
    vec![
        (
            HeaderName::from_static("cache-control"),
            HeaderValue::from_static("no-store"),
        ),
        (
            HeaderName::from_static("x-data-version"),
            HeaderValue::from_str(v).unwrap_or_else(|_| HeaderValue::from_static("")),
        ),
        (
            HeaderName::from_static("etag"),
            HeaderValue::from_str(&format!("\"{v}\""))
                .unwrap_or_else(|_| HeaderValue::from_static("")),
        ),
        (
            HeaderName::from_static("x-api-version"),
            HeaderValue::from_static(V1),
        ),
    ]
}

fn snapshot_or_503(runtime: &TenantRuntime) -> Result<Arc<data::Snapshot>, ApiError> {
    runtime
        .snapshot()
        .ok_or_else(|| ApiError::service_unavailable("snapshot not ready").retry_after(5))
}

/// Health route input (no fields; registered as `"EmptyInput"`).
#[derive(Debug, Deserialize)]
pub struct EmptyInput {}

#[library_typetag::register(name = "EmptyInput")]
impl Input for EmptyInput {
    fn check(&self) -> Result<(), Vec<FieldError>> {
        Ok(())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug, Serialize)]
pub struct HealthOutput {
    pub status: &'static str,
    pub data_version: String,
    pub last_refresh: String,
    /// RFC 3339 of the last DB-truth ingest publish (`docs/08 §3.8`);
    /// `null` until the first ingest (Sheet/CSV refreshes don't set it).
    pub last_ingest_at: Option<String>,
}

impl Output for HealthOutput {
    fn extra_headers(&self) -> Vec<(HeaderName, HeaderValue)> {
        version_headers(&self.data_version)
    }
}

#[derive(Debug, Serialize)]
pub struct FeedbackAckOutput {
    pub status: &'static str,
    pub slug: String,
}

impl Output for FeedbackAckOutput {}

// ---------------------------------------------------------------------------
// REST read-only (M1.5a): filters / products / compare
// ---------------------------------------------------------------------------

/// `GET /api/<slug>/v1/products` query input. Multi-value filters arrive as one
/// comma-joined param (FE `URLSearchParams`); split in the handler.
#[derive(Debug, Deserialize)]
pub struct ProductsInput {
    #[serde(default)]
    pub r#type: Option<String>,
    #[serde(default)]
    pub life_stage: Option<String>,
    #[serde(default)]
    pub health_need: Option<String>,
    #[serde(default)]
    pub species: Option<String>,
    #[serde(default)]
    pub brand: Option<String>,
    #[serde(default)]
    pub price_min: Option<f64>,
    #[serde(default)]
    pub price_max: Option<f64>,
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub offset: Option<u32>,
}

#[library_typetag::register(name = "ProductsInput")]
impl Input for ProductsInput {
    fn check(&self) -> Result<(), Vec<FieldError>> {
        let mut errors = Vec::new();
        if let Some(limit) = self.limit
            && (limit == 0 || limit > 50)
        {
            errors.push(FieldError {
                field: "limit",
                message: "must be 1–50",
            });
        }
        if let (Some(min), Some(max)) = (self.price_min, self.price_max)
            && min > max
        {
            errors.push(FieldError {
                field: "price_min",
                message: "must be ≤ price_max",
            });
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// `GET /api/<slug>/v1/search?q=…` full-text input (M1.5b). Filters mirror
/// [`ProductsInput`]; scoring/prefix/AND semantics live in `search::Index`.
#[derive(Debug, Deserialize)]
pub struct SearchInput {
    pub q: String,
    #[serde(default)]
    pub r#type: Option<String>,
    #[serde(default)]
    pub life_stage: Option<String>,
    #[serde(default)]
    pub health_need: Option<String>,
    #[serde(default)]
    pub species: Option<String>,
    #[serde(default)]
    pub brand: Option<String>,
    #[serde(default)]
    pub price_min: Option<f64>,
    #[serde(default)]
    pub price_max: Option<f64>,
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub offset: Option<u32>,
}

#[library_typetag::register(name = "SearchInput")]
impl Input for SearchInput {
    fn check(&self) -> Result<(), Vec<FieldError>> {
        let mut errors = Vec::new();
        let q_len = self.q.trim().chars().count();
        if q_len == 0 || q_len > 100 {
            errors.push(FieldError {
                field: "q",
                message: "must be 1–100 chars",
            });
        }
        if let Some(limit) = self.limit
            && (limit == 0 || limit > 50)
        {
            errors.push(FieldError {
                field: "limit",
                message: "must be 1–50",
            });
        }
        if let (Some(min), Some(max)) = (self.price_min, self.price_max)
            && min > max
        {
            errors.push(FieldError {
                field: "price_min",
                message: "must be ≤ price_max",
            });
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// `GET /api/<slug>/v1/compare?ids=a,b` input (1–4 unique ids, order preserved).
#[derive(Debug, Deserialize)]
pub struct CompareInput {
    pub ids: String,
}

#[library_typetag::register(name = "CompareInput")]
impl Input for CompareInput {
    fn check(&self) -> Result<(), Vec<FieldError>> {
        let ids = split_ids(&self.ids);
        let mut errors = Vec::new();
        if ids.is_empty() || ids.len() > 4 {
            errors.push(FieldError {
                field: "ids",
                message: "must contain 1–4 ids",
            });
        }
        let mut seen = std::collections::HashSet::new();
        for id in &ids {
            if !seen.insert(id.as_str()) {
                errors.push(FieldError {
                    field: "ids",
                    message: "ids must be unique",
                });
                break;
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// `GET /api/<slug>/v1/product?id=<product_id>` input (id in query, §4.1).
#[derive(Debug, Deserialize)]
pub struct ProductInput {
    pub id: String,
}

#[library_typetag::register(name = "ProductInput")]
impl Input for ProductInput {
    fn check(&self) -> Result<(), Vec<FieldError>> {
        let id = self.id.trim();
        if id.is_empty() || id.len() > 64 {
            return Err(vec![FieldError {
                field: "id",
                message: "required, 1–64 chars",
            }]);
        }
        Ok(())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn split_ids(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn split_param(raw: Option<&String>) -> Vec<String> {
    match raw {
        None => Vec::new(),
        Some(s) => s
            .split(',')
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .collect(),
    }
}

/// List summary (no `description` — detail fields stay out of lists).
#[derive(Debug, Serialize)]
pub struct ProductSummaryOut {
    pub id: String,
    pub name: String,
    pub image_url: String,
    pub price: String,
    pub brand: String,
    pub species: catalog::Species,
    pub product_type: catalog::ProductType,
    pub life_stage: catalog::LifeStage,
    pub health_needs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protein_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub carb_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nutrition: Option<catalog::NutritionProfile>,
}

impl From<&catalog::Product> for ProductSummaryOut {
    fn from(p: &catalog::Product) -> Self {
        Self {
            id: p.id.clone(),
            name: p.name.clone(),
            image_url: p.image_url.clone(),
            price: p.price.clone(),
            brand: p.brand.clone(),
            species: p.species,
            product_type: p.product_type,
            life_stage: p.life_stage,
            health_needs: p.health_needs.clone(),
            protein_pct: p.protein_pct,
            carb_pct: p.carb_pct,
            nutrition: p.nutrition,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ProductListOutput {
    pub items: Vec<ProductSummaryOut>,
    pub total: usize,
    pub limit: u32,
    pub offset: u32,
    #[serde(skip)]
    pub data_version: String,
}

impl Output for ProductListOutput {
    fn extra_headers(&self) -> Vec<(HeaderName, HeaderValue)> {
        version_headers(&self.data_version)
    }
}

/// Search hit: list summary + BM25 `score` (score appears only here).
#[derive(Debug, Serialize)]
pub struct SearchItemOut {
    #[serde(flatten)]
    pub item: ProductSummaryOut,
    pub score: f64,
}

#[derive(Debug, Serialize)]
pub struct SearchOutput {
    pub items: Vec<SearchItemOut>,
    pub total: usize,
    pub limit: u32,
    pub offset: u32,
    #[serde(skip)]
    pub data_version: String,
}

impl Output for SearchOutput {
    fn extra_headers(&self) -> Vec<(HeaderName, HeaderValue)> {
        version_headers(&self.data_version)
    }
}

#[derive(Debug, Serialize)]
pub struct FiltersOutput {
    pub categories: Vec<catalog::FilterCategory>,
    #[serde(skip)]
    pub data_version: String,
}

impl Output for FiltersOutput {
    fn extra_headers(&self) -> Vec<(HeaderName, HeaderValue)> {
        version_headers(&self.data_version)
    }
}

/// Flat compare item (FE `CompareItem` shape). Carries the detail-only
/// fields (`docs/08 §3.5`: detail rides `/v1/product`, GraphQL `product`
/// and `compare` only — lists omit them).
#[derive(Debug, Serialize)]
pub struct CompareItemOut {
    pub id: String,
    pub name: String,
    pub image_url: String,
    pub price: String,
    pub product_type: catalog::ProductType,
    pub life_stage: catalog::LifeStage,
    pub health_needs: Vec<String>,
    pub nutrition: catalog::NutritionProfile,
    pub description: String,
    pub ingredients: String,
    pub highlights: Vec<String>,
    pub warnings: Vec<String>,
}

/// Transparent array output (FE expects a bare array for `/compare`).
/// Serialized manually below (bare array; version fields hidden).
#[derive(Debug)]
pub struct CompareOutput {
    pub items: Vec<CompareItemOut>,
    pub data_version: String,
    pub _private: (),
}

// `transparent` + skipped fields cannot coexist cleanly across serde
// versions; serialize manually instead (see `Serialize` impl below).

/// Build the v1 tenant routes. `introspection` toggles GraphQL
/// introspection (`GRAPHQL_INTROSPECTION`, dev-only).
pub fn module_v1(
    slug: &str,
    runtime: Arc<TenantRuntime>,
    data_dir: PathBuf,
    introspection: bool,
    investing: Option<std::sync::Arc<investing::InvestingService>>,
) -> Module {
    let health_runtime = runtime.clone();
    let health = handler_fn(move |_state, input| {
        let _ = downcast::<EmptyInput>(input.as_ref()).expect("input is EmptyInput");
        let runtime = health_runtime.clone();
        Box::pin(async move {
            match runtime.status() {
                TenantStatus::Ready {
                    data_version,
                    last_refresh,
                    last_ingest_at,
                } => Ok(Box::new(HealthOutput {
                    status: "ok",
                    data_version,
                    last_refresh,
                    last_ingest_at,
                }) as Box<dyn Output>),
                TenantStatus::NotReady => {
                    Err(ApiError::service_unavailable("snapshot not ready").retry_after(5))
                }
            }
        })
    });

    let feedback_slug = slug.to_string();
    let feedback_dir = data_dir.clone();
    let feedback = handler_fn(move |_state, input| {
        let input =
            downcast::<feedback::FeedbackInput>(input.as_ref()).expect("input is FeedbackInput");
        let value = feedback::FeedbackInput {
            message: input.message.clone(),
            product_name: input.product_name.clone(),
        };
        let slug = feedback_slug.clone();
        let dir = feedback_dir.clone();
        Box::pin(async move {
            feedback::append(&dir, &slug, &value).map_err(|e| ApiError::internal(e.to_string()))?;
            Ok(Box::new(FeedbackAckOutput {
                status: "accepted",
                slug,
            }) as Box<dyn Output>)
        })
    });

    // Storefront GraphQL (data + render) on the single endpoint.
    let storefront_runtime = runtime.clone();
    let graphql_investing = investing.clone();
    let graphql = handler_fn(move |_state, input| {
        let input = downcast::<GraphqlRequest>(input.as_ref()).expect("input is GraphqlRequest");
        let runtime = storefront_runtime.clone();
        let query = input.query.clone();
        let variables = input.variables.clone();
        let operation_name = input.operation_name.clone();
        let investing_for_req = graphql_investing.clone();
        Box::pin(async move {
            // Snapshot gate (503 khi chưa warm) giữ cho catalog queries;
            // query investing thuần (findaily không có catalog snapshot)
            // được qua gate vì resolver investing tự trả rỗng khi thiếu svc.
            let is_investing_query = [
                "goldStores",
                "goldStore",
                "bankRates",
                "goldPriceHistory",
                "candles",
                "exchangeRate",
                "goldMarketList",
                "storeList",
                "storeDetail",
                "storeStatusList",
                "locationList",
                "upsertStoreProduct",
            ]
            .iter()
            .any(|f| query.contains(f));
            let snap = match runtime.snapshot() {
                Some(s) => Some(s),
                None if is_investing_query && investing_for_req.is_some() => None,
                None => return Err(snapshot_or_503(&runtime).unwrap_err()),
            };
            let schema = storefront::schema_for(runtime.clone(), introspection, investing_for_req);
            let mut request = async_graphql::Request::new(query);
            if let Some(v) = &variables {
                request = request.variables(storefront::schema::variables_from_json(v));
            }
            if let Some(op) = operation_name {
                request = request.operation_name(op);
            }
            let response = schema.execute(request).await;
            let value =
                serde_json::to_value(&response).map_err(|e| ApiError::internal(e.to_string()))?;
            Ok(Box::new(GraphqlOutput {
                value,
                data_version: Some(
                    snap.as_ref()
                        .map(|s| s.data_version.clone())
                        .unwrap_or_default(),
                ),
                api_version: Some(V1.to_string()),
            }) as Box<dyn Output>)
        })
    });

    // REST: filters.
    let filters_runtime = runtime.clone();
    let filters = handler_fn(move |_state, input| {
        let _ = downcast::<EmptyInput>(input.as_ref()).expect("input is EmptyInput");
        let runtime = filters_runtime.clone();
        Box::pin(async move {
            let snap = snapshot_or_503(&runtime)?;
            Ok(Box::new(FiltersOutput {
                categories: snap.filters.clone(),
                data_version: snap.data_version.clone(),
            }) as Box<dyn Output>)
        })
    });

    // REST: products (filter-only; `q` full-text search lands in M1.5b).
    let products_runtime = runtime.clone();
    let products = handler_fn(move |_state, input| {
        let input = downcast::<ProductsInput>(input.as_ref()).expect("input is ProductsInput");
        let types = split_param(input.r#type.as_ref());
        let stages = split_param(input.life_stage.as_ref());
        let healths = split_param(input.health_need.as_ref());
        let species = split_param(input.species.as_ref());
        let brands = split_param(input.brand.as_ref());
        let (price_min, price_max) = (input.price_min, input.price_max);
        let limit = input.limit.unwrap_or(20);
        let offset = input.offset.unwrap_or(0);
        let runtime = products_runtime.clone();
        Box::pin(async move {
            let snap = snapshot_or_503(&runtime)?;
            let filtered = storefront::resolve::filter_products(
                &snap.products,
                None,
                &types,
                &stages,
                &healths,
                &species,
                &brands,
                price_min,
                price_max,
            );
            let total = filtered.len();
            let items: Vec<ProductSummaryOut> = filtered
                .iter()
                .skip(offset as usize)
                .take(limit as usize)
                .map(|p| ProductSummaryOut::from(*p))
                .collect();
            Ok(Box::new(ProductListOutput {
                items,
                total,
                limit,
                offset,
                data_version: snap.data_version.clone(),
            }) as Box<dyn Output>)
        })
    });

    // REST: full-text search (M1.5b) over the snapshot's derived index.
    let search_runtime = runtime.clone();
    let search = handler_fn(move |_state, input| {
        let input = downcast::<SearchInput>(input.as_ref()).expect("input is SearchInput");
        let runtime = search_runtime.clone();
        let request = search::SearchRequest {
            query: input.q.clone(),
            types: split_param(input.r#type.as_ref()),
            life_stages: split_param(input.life_stage.as_ref()),
            health_needs: split_param(input.health_need.as_ref()),
            species: split_param(input.species.as_ref()),
            brands: split_param(input.brand.as_ref()),
            price_min: input.price_min,
            price_max: input.price_max,
            limit: input.limit.unwrap_or(20) as usize,
            offset: input.offset.unwrap_or(0) as usize,
        };
        let limit = request.limit as u32;
        let offset = request.offset as u32;
        Box::pin(async move {
            let snap = snapshot_or_503(&runtime)?;
            let result = snap.search.search(&request);
            let items: Vec<SearchItemOut> = result
                .hits
                .iter()
                .filter_map(|hit| {
                    snap.get(&hit.key).map(|p| SearchItemOut {
                        item: ProductSummaryOut::from(p),
                        score: hit.score,
                    })
                })
                .collect();
            Ok(Box::new(SearchOutput {
                items,
                total: result.total,
                limit,
                offset,
                data_version: snap.data_version.clone(),
            }) as Box<dyn Output>)
        })
    });

    // REST: product detail (full shape incl. detail fields; 404 when unknown).
    let product_runtime = runtime.clone();
    let product_detail = handler_fn(move |_state, input| {
        let input = downcast::<ProductInput>(input.as_ref()).expect("input is ProductInput");
        let id = input.id.trim().to_string();
        let runtime = product_runtime.clone();
        Box::pin(async move {
            let snap = snapshot_or_503(&runtime)?;
            let product = snap
                .get(&id)
                .cloned()
                .ok_or_else(|| ApiError::not_found("product not found"))?;
            Ok(Box::new(ProductDetailOutput {
                product,
                data_version: snap.data_version.clone(),
            }) as Box<dyn Output>)
        })
    });

    // REST: compare (order preserved; unknown/no-nutrition ids skipped).
    let compare_runtime = runtime.clone();
    let compare = handler_fn(move |_state, input| {
        let input = downcast::<CompareInput>(input.as_ref()).expect("input is CompareInput");
        let ids = split_ids(&input.ids);
        let runtime = compare_runtime.clone();
        Box::pin(async move {
            let snap = snapshot_or_503(&runtime)?;
            let mut items = Vec::new();
            for id in &ids {
                if let Some(p) = snap.get(id)
                    && let Some(nutrition) = p.nutrition
                {
                    items.push(CompareItemOut {
                        id: p.id.clone(),
                        name: p.name.clone(),
                        image_url: p.image_url.clone(),
                        price: p.price.clone(),
                        product_type: p.product_type,
                        life_stage: p.life_stage,
                        health_needs: p.health_needs.clone(),
                        nutrition,
                        description: p.description.clone(),
                        ingredients: p.ingredients.clone(),
                        highlights: p.highlights.clone(),
                        warnings: p.warnings.clone(),
                    });
                }
            }
            Ok(Box::new(CompareOutput {
                items,
                data_version: snap.data_version.clone(),
                _private: (),
            }) as Box<dyn Output>)
        })
    });

    // Compatibility alias for the legacy investing GraphQL surface that
    // external callers (e.g. the gold.py workflow) still post to. The merged
    // schema on `/api/<slug>/v1/graphql` accepts the same `upsertStoreProduct`
    // mutation, so both the historical unslugged path and the old per-tenant
    // `/v2/investing/astra-render` path resolve to the same handler.
    let graphql_slug_alias = graphql.clone();
    let graphql_root_alias = graphql.clone();

    let mut module = Module::new(format!("tenant-{slug}-{V1}"))
        .route(
            Route::new(tenant_path(slug, V1, "health"), "EmptyInput", Method::GET)
                .default_branch(HandlerRef::Direct(health)),
        )
        .route(
            Route::new(
                tenant_path(slug, V1, "feedback"),
                "FeedbackInput",
                Method::POST,
            )
            .default_branch(HandlerRef::Direct(feedback))
            .success_status(202),
        )
        .route(
            Route::new(
                tenant_path(slug, V1, "graphql"),
                "GraphqlRequest",
                Method::POST,
            )
            .default_branch(HandlerRef::Direct(graphql)),
        )
        .route(
            Route::new(tenant_path(slug, V1, "filters"), "EmptyInput", Method::GET)
                .default_branch(HandlerRef::Direct(filters)),
        )
        .route(
            Route::new(
                tenant_path(slug, V1, "products"),
                "ProductsInput",
                Method::GET,
            )
            .default_branch(HandlerRef::Direct(products)),
        )
        .route(
            Route::new(
                tenant_path(slug, V1, "product"),
                "ProductInput",
                Method::GET,
            )
            .default_branch(HandlerRef::Direct(product_detail)),
        )
        .route(
            Route::new(tenant_path(slug, V1, "search"), "SearchInput", Method::GET)
                .default_branch(HandlerRef::Direct(search)),
        )
        .route(
            Route::new(
                tenant_path(slug, V1, "compare"),
                "CompareInput",
                Method::GET,
            )
            .default_branch(HandlerRef::Direct(compare)),
        )
        .route(
            Route::new(
                format!("/api/{slug}/v2/investing/astra-render"),
                "GraphqlRequest",
                Method::POST,
            )
            .default_branch(HandlerRef::Direct(graphql_slug_alias)),
        );
    // The unslugged legacy path belongs to the findaily tenant (gold.py uses
    // the production host findaily.vn). Mount it once instead of registering
    // duplicate paths for every tenant module.
    if slug == "findaily" {
        module = module.route(
            Route::new(
                "/api/investing/v2/astra-render",
                "GraphqlRequest",
                Method::POST,
            )
            .default_branch(HandlerRef::Direct(graphql_root_alias)),
        );
    }
    module
}

/// Full product detail (FE `Product` shape): serializes as the product
/// itself (detail fields included); version rides headers only.
#[derive(Debug)]
pub struct ProductDetailOutput {
    pub product: catalog::Product,
    pub data_version: String,
}

impl Serialize for ProductDetailOutput {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.product.serialize(serializer)
    }
}

impl Output for ProductDetailOutput {
    fn extra_headers(&self) -> Vec<(HeaderName, HeaderValue)> {
        version_headers(&self.data_version)
    }
}

// Manual Serialize for CompareOutput: bare array, version fields hidden.
impl Serialize for CompareOutput {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.items.serialize(serializer)
    }
}

impl Output for CompareOutput {
    fn extra_headers(&self) -> Vec<(HeaderName, HeaderValue)> {
        version_headers(&self.data_version)
    }
}
