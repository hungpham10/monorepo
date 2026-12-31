//! Query root: data surface (M1.4) + render surface (docs/10 §4).
//! Every resolver reads the current tenant's in-RAM Snapshot / `ui` doc
//! from context; none touches the DB or a Sheet on the request path.

use std::sync::Arc;

use async_graphql::{Context, ID, Object};
use chrono::Utc;
use data::TenantRuntime;
use serde_json::Value;

use crate::resolve::{
    filter_from_input, resolve_all_screens, resolve_screen, resolve_screen_by_path,
    resolve_section_by_id,
};
use crate::types::{
    BankRateGql, CandleGql, ExchangeRateGql, FilterCategoryGql, FilterOptionGql, GoldLocationGql,
    GoldPriceGql, GoldPricePointGql, GoldProductGql, GoldProductHistoryGql, GoldStoreGql,
    NavigationItemGql, ProductConnectionGql, ProductFilterInput, ProductGql, ProductSummaryGql,
    ScreenGql, ScreenParams, SectionGql, SiteInfoGql, SlotGql,
};

#[derive(Default)]
pub struct Query;

fn runtime(ctx: &Context<'_>) -> Arc<TenantRuntime> {
    ctx.data_unchecked::<Arc<TenantRuntime>>().clone()
}

fn investing(ctx: &Context<'_>) -> Option<Arc<investing::InvestingService>> {
    ctx.data::<Option<Arc<investing::InvestingService>>>()
        .ok()
        .and_then(|o| o.clone())
}

fn gold_store_gql(s: investing::Store) -> GoldStoreGql {
    GoldStoreGql {
        id: s.id,
        name: s.name,
        products: s
            .products
            .map(|lp| {
                lp.data
                    .into_iter()
                    .map(|pr| GoldProductGql {
                        id: pr.id,
                        name: pr.name,
                        symbol: pr.symbol,
                        price: pr.price.map(|p| GoldPriceGql {
                            buy: p.buy as f64,
                            sell: p.sell as f64,
                            timestamp: p.timestamp.map(|v| v as i64),
                        }),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        locations: s
            .locations
            .map(|locs| {
                locs.into_iter()
                    .map(|l| GoldLocationGql {
                        address: l.address,
                        district: l.district,
                        province: l.province,
                    })
                    .collect()
            })
            .unwrap_or_default(),
    }
}

fn section_gql(s: &crate::resolve::ResolvedSection) -> SectionGql {
    SectionGql {
        id: ID(s.id.clone()),
        screen_id: ID(s.screen_id.clone()),
        component: s.component.clone(),
        hydration: s.hydration.clone(),
        props: async_graphql::types::Json(s.props.clone()),
        slots: s
            .slots
            .iter()
            .map(|slot| SlotGql {
                name: slot.name.clone(),
                sections: slot.sections.iter().map(section_gql).collect(),
            })
            .collect(),
    }
}

fn screen_gql(s: &crate::resolve::ResolvedScreen) -> ScreenGql {
    ScreenGql {
        id: ID(s.id.clone()),
        route: s.route.clone(),
        title: s.title.clone(),
        version: s.version,
        tokens: async_graphql::types::Json(s.tokens.clone()),
        sections: s.sections.iter().map(section_gql).collect(),
    }
}

#[Object]
impl Query {
    /// Paged product summaries (no `description` — M1.4 shape rule).
    async fn products(
        &self,
        ctx: &Context<'_>,
        filter: Option<ProductFilterInput>,
        limit: Option<i32>,
        offset: Option<i32>,
    ) -> ProductConnectionGql {
        let rt = runtime(ctx);
        let limit = limit.unwrap_or(20).clamp(0, 50);
        let offset = offset.unwrap_or(0).max(0);
        let empty = ProductFilterInput::default();
        let f = filter.as_ref().unwrap_or(&empty);
        let Some(snap) = rt.snapshot() else {
            return ProductConnectionGql {
                items: vec![],
                total: 0,
                limit,
                offset,
            };
        };
        let filtered = filter_from_input(&snap.products, f);
        let total = filtered.len() as i32;
        let items: Vec<ProductSummaryGql> = filtered
            .iter()
            .skip(offset as usize)
            .take(limit as usize)
            .map(|p| ProductSummaryGql::from(*p))
            .collect();
        ProductConnectionGql {
            items,
            total,
            limit,
            offset,
        }
    }

    /// Full-text search qua search index (cùng logic screen `products` source
    /// khi có `q`): SSR render dùng query này thay REST `/search`; CSR vẫn
    /// dùng REST trực tiếp.
    async fn search(
        &self,
        ctx: &Context<'_>,
        q: String,
        filter: Option<ProductFilterInput>,
        limit: Option<i32>,
        offset: Option<i32>,
    ) -> ProductConnectionGql {
        let rt = runtime(ctx);
        let limit = limit.unwrap_or(20).clamp(0, 50);
        let offset = offset.unwrap_or(0).max(0);
        let empty = ProductFilterInput::default();
        let f = filter.as_ref().unwrap_or(&empty);
        let Some(snap) = rt.snapshot() else {
            return ProductConnectionGql {
                items: vec![],
                total: 0,
                limit,
                offset,
            };
        };
        let result = snap.search.search(&search::SearchRequest {
            query: q,
            types: f.r#type.clone().unwrap_or_default(),
            life_stages: f.life_stage.clone().unwrap_or_default(),
            health_needs: f.health_need.clone().unwrap_or_default(),
            species: f.species.clone().unwrap_or_default(),
            brands: f.brand.clone().unwrap_or_default(),
            price_min: f.price_min,
            price_max: f.price_max,
            limit: usize::MAX,
            offset: 0,
        });
        let filtered: Vec<&catalog::Product> = result
            .hits
            .iter()
            .filter_map(|h| snap.get(&h.key))
            .collect();
        let total = filtered.len() as i32;
        let items: Vec<ProductSummaryGql> = filtered
            .iter()
            .skip(offset as usize)
            .take(limit as usize)
            .map(|p| ProductSummaryGql::from(*p))
            .collect();
        ProductConnectionGql {
            items,
            total,
            limit,
            offset,
        }
    }

    /// Full product by id; unknown id → `null` (never an error).
    async fn product(&self, ctx: &Context<'_>, id: ID) -> Option<ProductGql> {
        let rt = runtime(ctx);
        let snap = rt.snapshot()?;
        let idx = snap.products.iter().position(|p| p.id == id.as_str())?;
        Some(ProductGql::new(&snap.products[idx], idx))
    }

    async fn filters(&self, ctx: &Context<'_>) -> Vec<FilterCategoryGql> {
        let rt = runtime(ctx);
        let Some(snap) = rt.snapshot() else {
            return Vec::new();
        };
        snap.filters
            .iter()
            .map(|c| FilterCategoryGql {
                category: c.category.clone(),
                title: c.title.clone(),
                param: c.param.clone(),
                control: c.control.clone(),
                options: c
                    .options
                    .iter()
                    .map(|o| FilterOptionGql {
                        label: o.label.clone(),
                        value: o.value.clone(),
                        image_url: o.image_url.clone(),
                        min: o.min,
                        max: o.max,
                        bg: o.bg.clone(),
                        fg: o.fg.clone(),
                    })
                    .collect(),
            })
            .collect()
    }

    async fn navigation(&self, ctx: &Context<'_>) -> Vec<NavigationItemGql> {
        let rt = runtime(ctx);
        let Some(snap) = rt.snapshot() else {
            return Vec::new();
        };
        snap.navigation
            .iter()
            .map(|n| NavigationItemGql {
                label: n.label.clone(),
                url: n.url.clone(),
            })
            .collect()
    }

    async fn site_info(&self, ctx: &Context<'_>) -> SiteInfoGql {
        let rt = runtime(ctx);
        match rt.snapshot() {
            Some(snap) => SiteInfoGql {
                copyright: snap.site_info.copyright.clone(),
                announcement: snap.site_info.announcement.clone(),
            },
            None => SiteInfoGql {
                copyright: String::new(),
                announcement: String::new(),
            },
        }
    }

    // -- Render surface (docs/10 §4) -------------------------------------

    async fn screen(
        &self,
        ctx: &Context<'_>,
        id: ID,
        params: Option<ScreenParams>,
    ) -> Option<ScreenGql> {
        let rt = runtime(ctx);
        let params = params.unwrap_or_default();
        resolve_screen(&rt, id.as_str(), &params).map(|s| screen_gql(&s))
    }

    async fn screen_by_path(
        &self,
        ctx: &Context<'_>,
        path: String,
        params: Option<ScreenParams>,
    ) -> Option<ScreenGql> {
        let rt = runtime(ctx);
        let params = params.unwrap_or_default();
        resolve_screen_by_path(&rt, &path, &params).map(|s| screen_gql(&s))
    }

    async fn section(
        &self,
        ctx: &Context<'_>,
        screen_id: ID,
        section_id: ID,
    ) -> Option<SectionGql> {
        let rt = runtime(ctx);
        resolve_section_by_id(&rt, screen_id.as_str(), section_id.as_str()).map(|s| section_gql(&s))
    }

    async fn screens(&self, ctx: &Context<'_>) -> Vec<ScreenGql> {
        let rt = runtime(ctx);
        resolve_all_screens(&rt).iter().map(screen_gql).collect()
    }

    // -- Investing data surface (findaily) ----------------------------------
    // Không có InvestingService trong context (thiếu DATABASE_URL/MASTER_KEY
    // phía cmds) → rỗng/null như snapshot-less products.

    async fn gold_stores(&self, ctx: &Context<'_>, limit: Option<i32>) -> Vec<GoldStoreGql> {
        let (Some(svc), rt) = (investing(ctx), runtime(ctx)) else {
            return Vec::new();
        };
        let limit = limit.unwrap_or(100).clamp(0, 200);
        svc.model
            .list_paginated_stores(rt.tenant_id, 0, limit as u64, true)
            .await
            .map(|rows| rows.into_iter().map(gold_store_gql).collect())
            .unwrap_or_default()
    }

    async fn gold_store(&self, ctx: &Context<'_>, name: String) -> Option<GoldStoreGql> {
        let svc = investing(ctx)?;
        let rt = runtime(ctx);
        svc.model
            .get_store_detail(rt.tenant_id, &name, 0, 100, true)
            .await
            .ok()
            .map(gold_store_gql)
    }

    async fn bank_rates(
        &self,
        ctx: &Context<'_>,
        channel: Option<i32>,
        limit: Option<i32>,
    ) -> Vec<BankRateGql> {
        let Some(svc) = investing(ctx) else {
            return Vec::new();
        };
        svc.model
            .list_bank_rates(
                channel.unwrap_or(0),
                limit.unwrap_or(15).clamp(0, 200) as u64,
            )
            .await
            .map(|rows| {
                rows.into_iter()
                    .map(|r| BankRateGql {
                        bank: r.bank,
                        channel: r.channel,
                        rate_1: r.rate_1,
                        rate_3: r.rate_3,
                        rate_6: r.rate_6,
                        rate_9: r.rate_9,
                        rate_12: r.rate_12,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    #[allow(clippy::too_many_arguments)]
    async fn candles(
        &self,
        ctx: &Context<'_>,
        broker: String,
        symbol: String,
        resolution: String,
        from: i64,
        to: i64,
        limit: Option<i32>,
    ) -> Vec<CandleGql> {
        let (Some(svc), rt) = (investing(ctx), runtime(ctx)) else {
            return Vec::new();
        };
        let Ok(real) = svc
            .model
            .convert_to_real_broker(rt.tenant_id, &broker.to_lowercase())
            .await
        else {
            return Vec::new();
        };
        let Ok(resolution) = svc
            .model
            .convert_to_broker_resolution(rt.tenant_id, &real, &resolution)
            .await
        else {
            return Vec::new();
        };
        svc.candles
            .get_candlesticks(
                &real,
                &symbol.to_uppercase(),
                &resolution,
                from,
                to,
                limit.unwrap_or(0).max(0) as usize,
            )
            .await
            .map(|rows| {
                rows.into_iter()
                    .map(|c| CandleGql {
                        t: c.t,
                        o: c.o,
                        h: c.h,
                        l: c.l,
                        c: c.c,
                        v: c.v,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    async fn exchange_rate(&self, ctx: &Context<'_>, date: Option<String>) -> Vec<ExchangeRateGql> {
        let (Some(svc), rt) = (investing(ctx), runtime(ctx)) else {
            return Vec::new();
        };
        let Ok((data, _)) = svc
            .registry
            .perform_api_by_api_name(
                rt.tenant_id,
                "get-exchange-rate-from-vcb",
                investing::ApiType::Read,
                vec![date.unwrap_or_default()],
                std::collections::HashMap::new(),
                None,
            )
            .await
        else {
            return Vec::new();
        };
        data.into_iter()
            .map(|v| ExchangeRateGql {
                currency_code: v
                    .get("currencyCode")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .to_string(),
                cash: v
                    .get("cash")
                    .and_then(|x| x.as_str())
                    .and_then(|s| s.parse().ok()),
                sell: v
                    .get("sell")
                    .and_then(|x| x.as_str())
                    .and_then(|s| s.parse().ok()),
            })
            .collect()
    }

    /// Lịch sử giá của các mã vàng (trang chủ findaily): giá hôm qua + sparkline
    /// 7 ngày. Trả `[]` khi thiếu InvestingService hoặc không có lịch sử.
    async fn gold_price_history(
        &self,
        ctx: &Context<'_>,
        product_ids: Vec<i32>,
        days: Option<i32>,
    ) -> Vec<GoldProductHistoryGql> {
        let Some(svc) = investing(ctx) else {
            return Vec::new();
        };
        let rt = runtime(ctx);
        let days = days.unwrap_or(7).clamp(1, 30) as i64;
        let since = Utc::now() - chrono::Duration::days(days);
        match svc
            .model
            .list_price_history_since(rt.tenant_id, &product_ids, since)
            .await
        {
            Ok(map) => product_ids
                .iter()
                .map(|id| {
                    let points = map.get(id).cloned().unwrap_or_default();
                    GoldProductHistoryGql {
                        product: *id,
                        points: points
                            .into_iter()
                            .map(|(t, buy, sell)| GoldPricePointGql {
                                t,
                                buy: buy as f64,
                                sell: sell as f64,
                            })
                            .collect(),
                    }
                })
                .collect(),
            Err(_) => Vec::new(),
        }
    }
}

/// Unused-import guard for `Value` in JSON conversions above.
#[allow(dead_code)]
fn _value_marker(_: Value) {}
