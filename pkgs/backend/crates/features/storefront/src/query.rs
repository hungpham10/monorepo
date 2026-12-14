//! Query root: data surface (M1.4) + render surface (docs/10 §4).
//! Every resolver reads the current tenant's in-RAM Snapshot / `ui` doc
//! from context; none touches the DB or a Sheet on the request path.

use std::sync::Arc;

use async_graphql::{Context, ID, Object};
use data::TenantRuntime;
use serde_json::Value;

use crate::resolve::{
    filter_from_input, resolve_all_screens, resolve_screen, resolve_screen_by_path,
    resolve_section_by_id,
};
use crate::types::{
    FilterCategoryGql, FilterOptionGql, NavigationItemGql, ProductConnectionGql,
    ProductFilterInput, ProductGql, ProductSummaryGql, ScreenGql, ScreenParams, SectionGql,
    SiteInfoGql, SlotGql,
};

pub struct Query;

fn runtime(ctx: &Context<'_>) -> Arc<TenantRuntime> {
    ctx.data_unchecked::<Arc<TenantRuntime>>().clone()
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
                options: c
                    .options
                    .iter()
                    .map(|o| FilterOptionGql {
                        label: o.label.clone(),
                        value: o.value.clone(),
                        image_url: o.image_url.clone(),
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
}

/// Unused-import guard for `Value` in JSON conversions above.
#[allow(dead_code)]
fn _value_marker(_: Value) {}
