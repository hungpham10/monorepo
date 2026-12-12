//! Read-only GraphQL (`docs/architecture.md §4.2` data surface + `docs/10`
//! render surface) on the single endpoint `POST /api/<slug>/graphql`.
//!
//! One schema, query-only. Context is the current tenant's runtime
//! (Snapshot + `ui` document) — a query cannot select another tenant.

pub mod input;
pub mod loader;
pub mod query;
pub mod resolve;
pub mod schema;
pub mod types;

pub use input::{GraphqlOutput, GraphqlRequest};
pub use schema::build_schema;

use std::sync::Arc;

use data::TenantRuntime;

/// Build the per-request schema for one tenant (public listener mounts it
/// in the tenant module; context = that tenant's runtime only).
pub fn schema_for(
    runtime: Arc<TenantRuntime>,
    introspection: bool,
) -> async_graphql::Schema<
    query::Query,
    async_graphql::EmptyMutation,
    async_graphql::EmptySubscription,
> {
    schema::build_schema(runtime, introspection)
}
