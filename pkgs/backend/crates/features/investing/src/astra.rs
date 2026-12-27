//! GraphQL `astra-render` (port từ algorithm `api/investing/v2.rs`).
//!
//! Giữ nguyên contract query/mutation mà finpathvn `render.ts` và workflow
//! `gold.py` gọi (`goldMarketList`, `storeList`, `storeDetail`,
//! `storeStatusList`, `locationList`, `upsertStoreProduct`). Tenant lấy từ
//! route slug (`/api/<slug>/v2/investing/astra-render`) qua `Ctx`, không đọc
//! header `X-Tenant-Id`.

use std::collections::HashMap;
use std::sync::Arc;

use async_graphql::{Context, EmptySubscription, InputObject, Object, Schema, SimpleObject};
use chrono::Utc;

use crate::InvestingService;
use crate::service::{Filter, Location, Price, Product, Store, Symbol};

type AstraSchema = Schema<QueryRoot, MutationRoot, EmptySubscription>;

/// Convert JSON `variables` (body GraphQL) sang async-graphql variables.
pub fn variables_from_json(v: &serde_json::Value) -> async_graphql::Variables {
    let ag: async_graphql::Value = serde_json::from_value(v.clone()).unwrap_or_default();
    async_graphql::Variables::from_value(ag)
}

/// Schema per-request: context data giữ tenant + shared service.
pub fn build_schema(tenant_id: i64, svc: Arc<InvestingService>) -> AstraSchema {
    base_schema().data(tenant_id).data(svc).finish()
}

fn base_schema() -> async_graphql::SchemaBuilder<QueryRoot, MutationRoot, EmptySubscription> {
    Schema::build(QueryRoot, MutationRoot, EmptySubscription)
}

fn investing<'a>(ctx: &'a Context<'_>) -> async_graphql::Result<(&'a Arc<InvestingService>, i64)> {
    let svc = ctx.data::<Arc<InvestingService>>()?;
    let tenant_id = *ctx.data::<i64>()?;
    Ok((svc, tenant_id))
}

fn broker_env() -> String {
    std::env::var("BROKER").unwrap_or_else(|_| "gold".to_string())
}

/// Pendant `get_latest_price` của bản gốc: ưu tiên `ohcl_price_current`,
/// fallback sang `sys_api_map` (`get_price_of_{symbol}_in_{broker}`).
async fn get_latest_price(
    svc: &InvestingService,
    tenant_id: i64,
    broker: &str,
    symbol_name: &str,
    symbol_id: i32,
) -> Option<Price> {
    if symbol_id > 0
        && let Ok(prices_map) = svc.model.get_price(tenant_id, &[symbol_id], None).await
        && let Some(price) = prices_map.get(&symbol_id)
    {
        return Some(price.clone());
    }

    let func = format!("get_price_of_{symbol_name}_in_{broker}");
    let api_name = svc.api_mapping.get(&func)?;
    let mut headers = HashMap::new();
    if let Ok(token) = svc.tokens.get_service_token(tenant_id, broker).await
        && let Ok(token) = String::from_utf8(token)
    {
        headers.insert("Authorization".to_string(), format!("Bearer {token}"));
    }

    let (data, _) = svc
        .registry
        .perform_api_by_api_name(
            tenant_id,
            api_name,
            dynapi::ApiType::Read,
            vec![],
            headers,
            None,
        )
        .await
        .ok()?;
    let first = data.first()?;
    let buy = first.get("buy")?.as_f64()? as f32;
    let sell = first.get("sell")?.as_f64()? as f32;
    Some(Price {
        buy,
        sell,
        ..Default::default()
    })
}

fn location_gql(l: Location) -> LocationGql {
    LocationGql {
        address: l.address,
        district: l.district,
        province: l.province,
        latitude: l.latitude,
        longitude: l.longitude,
    }
}

// ── Output types ────────────────────────────────────────────────────────────

#[derive(SimpleObject)]
#[graphql(name = "Location")]
struct LocationGql {
    address: Option<String>,
    district: Option<String>,
    province: Option<String>,
    latitude: Option<f32>,
    longitude: Option<f32>,
}

/// `Store` phía GraphQL giống bản gốc: `price`/`products` bị skip, chỉ còn
/// id/name/locations.
#[derive(SimpleObject)]
#[graphql(name = "Store")]
struct StoreGql {
    id: Option<i32>,
    name: Option<String>,
    locations: Option<Vec<LocationGql>>,
}

#[derive(SimpleObject)]
#[graphql(name = "PriceEntryGQL")]
struct PriceEntryGql {
    /// Mapping id (`ohcl_mapping_product_in_store_to_symbol.id`). Legacy
    /// clients only request `name/buy/sell`; added for SSR product polling.
    id: Option<i32>,
    name: String,
    buy: f32,
    sell: f32,
    /// Milliseconds since epoch, same unit as the REST product timestamp.
    timestamp: Option<i64>,
}

#[derive(SimpleObject)]
#[graphql(name = "DetailAndPricesGQL")]
struct DetailAndPricesGql {
    name: Option<String>,
    locations: Option<Vec<LocationGql>>,
    prices: Option<Vec<PriceEntryGql>>,
}

#[derive(SimpleObject)]
struct StoreStatus {
    id: i32,
    name: String,
    /// RFC3339 (UTC), null nếu tiệm chưa có giá.
    #[graphql(name = "lastUpdated")]
    last_updated: Option<String>,
}

#[derive(SimpleObject)]
struct RenderGraphQL {
    symbol: Option<i32>,
    product: Option<i32>,
    #[graphql(name = "type")]
    kind: Option<String>,
    description: Option<String>,
    #[graphql(name = "livePrice")]
    live_price: Option<String>,
    buy: Option<String>,
    sell: Option<String>,
    #[graphql(name = "diffBuy")]
    diff_buy: Option<String>,
    #[graphql(name = "diffSell")]
    diff_sell: Option<String>,
    #[graphql(name = "yesterdayBuy")]
    yesterday_buy: Option<String>,
    #[graphql(name = "yesterdaySell")]
    yesterday_sell: Option<String>,
    trend: String,
    #[graphql(name = "trendData")]
    trend_data: Vec<f32>,
}

#[derive(InputObject)]
struct StoreProductInput {
    #[graphql(name = "storeName")]
    store_name: String,
    #[graphql(name = "productName")]
    product_name: String,
    buy: f64,
    sell: f64,
}

#[derive(SimpleObject)]
struct UpsertResult {
    success: bool,
    #[graphql(name = "productId")]
    product_id: Option<i32>,
}

fn render_item(
    symbol: Symbol,
    degree: f32,
    product: Option<i32>,
    history: Vec<Price>,
    current: Option<Price>,
    yesterday: Option<Price>,
) -> RenderGraphQL {
    let buy = current.as_ref().map(|p| format!("{:.2}", p.buy / degree));
    let sell = current.as_ref().map(|p| format!("{:.2}", p.sell / degree));
    let diff_buy = current.as_ref().and_then(|c| {
        let y = yesterday.as_ref()?;
        Some(format_diff(c.buy - y.buy, degree))
    });
    let diff_sell = current.as_ref().and_then(|c| {
        let y = yesterday.as_ref()?;
        Some(format_diff(c.sell - y.sell, degree))
    });
    let yesterday_buy = yesterday.as_ref().map(|p| format!("{:.2}", p.buy / degree));
    let yesterday_sell = yesterday
        .as_ref()
        .map(|p| format!("{:.2}", p.sell / degree));

    let first_price = history.first().map(|c| c.buy / degree);
    let last_price = history.last().map(|c| c.buy / degree);
    let trend = match (first_price, last_price) {
        (Some(start), Some(end)) if start != 0.0 => {
            let change = ((end - start) / start) * 100.0;
            format!("{change:+1.1}%")
        }
        _ => "0%".to_string(),
    };
    let trend_data = history.iter().map(|it| it.buy / degree).collect();

    RenderGraphQL {
        symbol: symbol.id,
        product,
        kind: symbol.name,
        description: symbol.description,
        live_price: product.map(|id| format!("/api/investing/v2/prices/{id}")),
        buy,
        sell,
        diff_buy,
        diff_sell,
        yesterday_buy,
        yesterday_sell,
        trend,
        trend_data,
    }
}

fn format_diff(diff: f32, degree: f32) -> String {
    let icon = if diff > 0.0 {
        "▲"
    } else if diff < 0.0 {
        "▼"
    } else {
        "●"
    };
    format!("{icon} {:.2}", diff.abs() / degree)
}

// ── Query ───────────────────────────────────────────────────────────────────

pub struct QueryRoot;

#[Object]
impl QueryRoot {
    #[graphql(name = "locationList")]
    async fn location_list(&self, ctx: &Context<'_>) -> async_graphql::Result<Vec<String>> {
        let (svc, tenant_id) = investing(ctx)?;
        svc.model
            .list_provinces(tenant_id)
            .await
            .map_err(|e| async_graphql::Error::new(format!("BROKER not set: {e}")))
    }

    #[graphql(name = "goldMarketList")]
    async fn gold_market_list(
        &self,
        ctx: &Context<'_>,
        #[graphql(default)] scopes: Vec<i32>,
        #[graphql(default = 0)] after: i32,
        #[graphql(default = 10)] limit: u64,
        #[graphql(default = 7)] lookback: i64,
        #[graphql(default = 1.0)] degree: f64,
    ) -> async_graphql::Result<Vec<RenderGraphQL>> {
        let (svc, tenant_id) = investing(ctx)?;
        let lookahead = ctx.look_ahead();

        let broker = svc
            .model
            .convert_to_real_broker(tenant_id, &broker_env())
            .await
            .map_err(|e| async_graphql::Error::new(format!("Broker validation failed: {e}")))?;

        let needs_history =
            lookahead.field("trendData").exists() || lookahead.field("trend").exists();
        let needs_diff = lookahead.field("diffBuy").exists()
            || lookahead.field("diffSell").exists()
            || lookahead.field("yesterdayBuy").exists()
            || lookahead.field("yesterdaySell").exists();
        let needs_current = lookahead.field("buy").exists() || lookahead.field("sell").exists();

        let all_symbols = svc
            .model
            .list_paginated_symbols(tenant_id, &broker, after, limit, true, Some(scopes.clone()))
            .await
            .map_err(|e| async_graphql::Error::new(e.to_string()))?;

        let mut current_map = HashMap::new();
        let mut yesterday_map = HashMap::new();
        let mut history_map = HashMap::new();
        let mut product_id_map = HashMap::new();

        if needs_history || needs_diff {
            let from = Utc::now().timestamp() - (lookback * 24 * 60 * 60);
            let to = Utc::now().timestamp();

            let history_res = svc
                .model
                .list_history_price_of_symbols(
                    tenant_id,
                    &broker,
                    Filter {
                        from,
                        to,
                        after,
                        limit,
                        scopes: scopes.clone(),
                        interval: 24 * 60 * 60,
                    },
                )
                .await
                .map_err(|e| async_graphql::Error::new(e.to_string()))?;

            for (s_id, products_map) in history_res {
                if let Some((p_id, prices)) = products_map.into_iter().next() {
                    product_id_map.insert(s_id, p_id);
                    if let Some(latest) = prices.last() {
                        current_map.insert(s_id, latest.clone());
                        if prices.len() >= 2 {
                            yesterday_map.insert(s_id, prices[prices.len() - 2].clone());
                        }
                    }
                    if needs_history {
                        history_map.insert(s_id, prices);
                    }
                }
            }
        } else if needs_current {
            let current_res = svc
                .model
                .list_current_price_of_symbols(
                    tenant_id,
                    &broker,
                    Filter {
                        after,
                        limit,
                        scopes: scopes.clone(),
                        ..Default::default()
                    },
                )
                .await
                .map_err(|e| async_graphql::Error::new(e.to_string()))?;

            for (s_id, products_map) in current_res {
                if let Some((p_id, price)) = products_map.into_iter().next() {
                    product_id_map.insert(s_id, p_id);
                    current_map.insert(s_id, price);
                }
            }
        }

        let mut results = Vec::new();
        for symbol in all_symbols {
            let id = symbol.id.unwrap_or(0);
            let current = match current_map.remove(&id) {
                Some(curr) => Some(curr),
                None => {
                    if needs_current {
                        get_latest_price(
                            svc,
                            tenant_id,
                            &broker,
                            &symbol.symbol.clone().unwrap_or_default(),
                            0,
                        )
                        .await
                    } else {
                        None
                    }
                }
            };
            results.push(render_item(
                symbol,
                degree as f32,
                product_id_map.remove(&id),
                history_map.remove(&id).unwrap_or_default(),
                current,
                yesterday_map.remove(&id),
            ));
        }
        Ok(results)
    }

    #[graphql(name = "storeList")]
    async fn store_list(
        &self,
        ctx: &Context<'_>,
        #[graphql(default = 0)] after: i32,
        #[graphql(default = 100)] limit: u64,
    ) -> async_graphql::Result<Vec<StoreGql>> {
        let (svc, tenant_id) = investing(ctx)?;
        let stores = svc
            .model
            .list_paginated_stores(tenant_id, after, limit, false)
            .await
            .map_err(|e| async_graphql::Error::new(e.to_string()))?;
        Ok(stores.into_iter().map(store_gql).collect())
    }

    #[graphql(name = "storeDetail")]
    async fn store_detail(
        &self,
        ctx: &Context<'_>,
        name: String,
    ) -> async_graphql::Result<DetailAndPricesGql> {
        let (svc, tenant_id) = investing(ctx)?;
        let lookahead = ctx.look_ahead();
        let needs_prices = lookahead.field("prices").exists();

        let store = svc
            .model
            .get_store_detail(tenant_id, &name, 0, 100, true)
            .await
            .map_err(|e| async_graphql::Error::new(e.to_string()))?;

        let locations = store
            .locations
            .map(|locs| locs.into_iter().map(location_gql).collect::<Vec<_>>());

        let prices = if needs_prices {
            let store_id = store
                .id
                .ok_or_else(|| async_graphql::Error::new("Store has no id".to_string()))?;
            // Metadata (mapping id + timestamp) comes from the detailed store
            // already loaded above; values keep legacy `list_current_price_of_store`
            // semantics (only products with a current price row are returned).
            let meta: HashMap<String, (Option<i32>, Option<i64>)> = store
                .products
                .as_ref()
                .map(|list| {
                    list.data
                        .iter()
                        .map(|p| {
                            (
                                p.name.clone().unwrap_or_default(),
                                (
                                    p.id,
                                    p.price
                                        .as_ref()
                                        .and_then(|pr| pr.timestamp)
                                        .map(|t| t as i64),
                                ),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            let price_map = svc
                .model
                .list_current_price_of_store(tenant_id, store_id)
                .await
                .map_err(|e| async_graphql::Error::new(e.to_string()))?;
            Some(
                price_map
                    .into_iter()
                    .map(|(name, price)| {
                        let (id, timestamp) = meta.get(&name).cloned().unwrap_or((None, None));
                        PriceEntryGql {
                            id,
                            name,
                            buy: price.buy,
                            sell: price.sell,
                            timestamp,
                        }
                    })
                    .collect(),
            )
        } else {
            None
        };

        Ok(DetailAndPricesGql {
            name: store.name,
            locations,
            prices,
        })
    }

    #[graphql(name = "storeStatusList")]
    async fn store_status_list(
        &self,
        ctx: &Context<'_>,
    ) -> async_graphql::Result<Vec<StoreStatus>> {
        let (svc, tenant_id) = investing(ctx)?;
        let stores = svc
            .model
            .list_paginated_stores(tenant_id, 0, 1000, false)
            .await
            .map_err(|e| async_graphql::Error::new(e.to_string()))?;
        let updated = svc
            .model
            .list_store_last_updated(tenant_id)
            .await
            .map_err(|e| async_graphql::Error::new(e.to_string()))?;

        Ok(stores
            .into_iter()
            .map(|s| {
                let id = s.id.unwrap_or(0);
                StoreStatus {
                    id,
                    name: s.name.clone().unwrap_or_default(),
                    last_updated: updated.get(&id).map(|d| d.to_rfc3339()),
                }
            })
            .collect())
    }
}

fn store_gql(s: Store) -> StoreGql {
    StoreGql {
        id: s.id,
        name: s.name,
        locations: s
            .locations
            .map(|locs| locs.into_iter().map(location_gql).collect()),
    }
}

// ── Mutation ────────────────────────────────────────────────────────────────

pub struct MutationRoot;

#[Object]
impl MutationRoot {
    /// Tự động tạo product nếu chưa có, sau đó upsert giá.
    #[graphql(name = "upsertStoreProduct")]
    async fn upsert_store_product(
        &self,
        ctx: &Context<'_>,
        input: StoreProductInput,
    ) -> async_graphql::Result<UpsertResult> {
        let (svc, tenant_id) = investing(ctx)?;
        let broker = broker_env();
        let broker_id = svc
            .model
            .get_broker_id(tenant_id, &broker)
            .await
            .map_err(|e| async_graphql::Error::new(format!("Broker lookup failed: {e}")))?;

        let product_id = match svc
            .model
            .get_product_id_from_website(tenant_id, &input.store_name, &input.product_name)
            .await
        {
            Ok(pid) => pid,
            Err(lookup_err) => {
                let new_product = Product {
                    id: None,
                    name: Some(input.product_name.clone()),
                    price: None,
                    symbol: Some("UNK".to_string()),
                };
                if let Err(create_err) = svc
                    .model
                    .create_products(tenant_id, broker_id, &input.store_name, vec![new_product])
                    .await
                {
                    eprintln!(
                        "create_products failed ({create_err}), retrying lookup (was: {lookup_err})"
                    );
                }
                svc.model
                    .get_product_id_from_website(tenant_id, &input.store_name, &input.product_name)
                    .await
                    .map_err(|e| {
                        async_graphql::Error::new(format!("Product not found after creation: {e}"))
                    })?
            }
        };

        let price = Price {
            buy: input.buy as f32,
            sell: input.sell as f32,
            diff: None,
            timestamp: None,
        };
        svc.model
            .update_price(product_id, &price)
            .await
            .map_err(|e| async_graphql::Error::new(format!("Update price failed: {e}")))?;

        Ok(UpsertResult {
            success: true,
            product_id: Some(product_id),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_preserves_legacy_contract() {
        let sdl = base_schema().finish().sdl();
        for needle in [
            "goldMarketList(",
            "storeList(",
            "storeDetail(name: String!)",
            "storeStatusList",
            "locationList",
            "upsertStoreProduct(input: StoreProductInput!)",
            "input StoreProductInput",
            "storeName: String!",
            "productName: String!",
            "lastUpdated",
            "trendData",
            "yesterdayBuy",
            "yesterdaySell",
            "diffBuy",
            "diffSell",
            "livePrice",
        ] {
            assert!(
                sdl.contains(needle),
                "SDL missing legacy contract: {needle}\n{sdl}"
            );
        }
    }

    #[tokio::test]
    async fn graphql_errors_serialize_without_data() {
        let schema = base_schema().finish();
        let response = schema.execute("{ storeList { id name } }").await;
        assert!(!response.errors.is_empty());
        let value = serde_json::to_value(&response).expect("serialize response");
        assert!(value.get("errors").is_some());
    }
}
