//! Schema construction (per request: context = current tenant runtime).

use std::sync::Arc;

use async_graphql::dataloader::DataLoader;
use async_graphql::{EmptySubscription, MergedObject, Schema};

use data::TenantRuntime;
use investing::{InvestingMutation, InvestingQuery};

use crate::loader::NutritionLoader;
use crate::query::Query;

/// Storefront + investing merged query root (single GraphQL surface for
/// Astro SSR and legacy investing clients).
#[derive(MergedObject, Default)]
pub struct QueryRoot(Query, InvestingQuery);

/// Investing mutations (e.g. `upsertStoreProduct`).
#[derive(MergedObject, Default)]
pub struct MutationRoot(InvestingMutation);

/// Convert dispatcher JSON variables to async-graphql variables.
pub fn variables_from_json(v: &serde_json::Value) -> async_graphql::Variables {
    let ag: async_graphql::Value = serde_json::from_value(v.clone()).unwrap_or_default();
    async_graphql::Variables::from_value(ag)
}

pub fn build_schema(
    runtime: Arc<TenantRuntime>,
    introspection: bool,
    investing: Option<Arc<investing::InvestingService>>,
) -> Schema<QueryRoot, MutationRoot, EmptySubscription> {
    let loader = match runtime.snapshot() {
        Some(snap) => DataLoader::new(NutritionLoader(snap), tokio::spawn),
        None => {
            // No snapshot yet: empty loader (fields resolve to null).
            let empty = std::sync::Arc::new(data::Snapshot::new(
                String::new(),
                chrono::Utc::now(),
                vec![],
                vec![],
                vec![],
                catalog::SiteInfo {
                    copyright: String::new(),
                    announcement: String::new(),
                },
            ));
            DataLoader::new(NutritionLoader(empty), tokio::spawn)
        }
    };
    let tenant_id = runtime.tenant_id;
    let mut builder = Schema::build(
        QueryRoot::default(),
        MutationRoot::default(),
        EmptySubscription,
    )
    .data(runtime)
    .data(loader)
    .data(investing.clone())
    .data(tenant_id);
    if let Some(svc) = investing {
        builder = builder.data(svc);
    }
    if !introspection {
        builder = builder.disable_introspection();
    }
    builder.finish()
}
