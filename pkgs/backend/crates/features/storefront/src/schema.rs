//! Schema construction (per request: context = current tenant runtime).

use std::sync::Arc;

use async_graphql::dataloader::DataLoader;
use async_graphql::{EmptyMutation, EmptySubscription, Schema};

use data::TenantRuntime;

use crate::loader::NutritionLoader;
use crate::query::Query;

/// Convert dispatcher JSON variables to async-graphql variables.
pub fn variables_from_json(v: &serde_json::Value) -> async_graphql::Variables {
    let ag: async_graphql::Value = serde_json::from_value(v.clone()).unwrap_or_default();
    async_graphql::Variables::from_value(ag)
}

pub fn build_schema(
    runtime: Arc<TenantRuntime>,
    introspection: bool,
    investing: Option<Arc<investing::InvestingService>>,
) -> Schema<Query, EmptyMutation, EmptySubscription> {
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
    let mut builder = Schema::build(Query, EmptyMutation, EmptySubscription)
        .data(runtime)
        .data(loader)
        .data(investing);
    if !introspection {
        builder = builder.disable_introspection();
    }
    builder.finish()
}
