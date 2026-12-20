//! Tenant storefront read model: per-tenant catalog surface
//! (`docs/architecture.md §4.2` data surface) + render surface
//! (`docs/10` screen/section composition), exposed read-only over
//! GraphQL on the single endpoint `POST /api/<slug>/graphql`.
//!
//! The transport envelope (`GraphqlRequest`/`GraphqlOutput`) lives in
//! `library-restapi`; this crate owns only the schema, resolvers and
//! domain resolution (product filtering, UI render) on top of the
//! current tenant's runtime (Snapshot + `ui` document) — a query cannot
//! select another tenant.

pub mod loader;
pub mod query;
pub mod resolve;
pub mod schema;
pub mod types;

pub use resolve::filter_products;
pub use schema::{build_schema, variables_from_json};
pub use types::ProductFilterInput;

use std::sync::Arc;

use data::TenantRuntime;

/// Build the per-request schema for one tenant (public listener mounts it
/// in the tenant module; context = that tenant's runtime only).
pub fn schema_for(
    runtime: Arc<TenantRuntime>,
    introspection: bool,
    investing: Option<Arc<investing::InvestingService>>,
) -> async_graphql::Schema<
    query::Query,
    async_graphql::EmptyMutation,
    async_graphql::EmptySubscription,
> {
    schema::build_schema(runtime, introspection, investing)
}
