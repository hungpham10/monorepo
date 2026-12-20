//! Per-tenant public routes, composed per API version
//! (`docs/architecture.md §4`).
//!
//! [`tenant_module`] is the composition root: it merges the route table of
//! every supported version (see [`crate::api::version`]) into one `Module`.
//! Handlers are built per slug and capture the slug + `TenantRuntime`
//! directly — the slug never comes from the request body or path params, so
//! a crafted request cannot cross tenants. No snapshot yet → 503 +
//! `Retry-After: 5` (module still mounted, `docs/08 §2`).

use std::path::PathBuf;
use std::sync::Arc;

use library_restapi::Module;

use data::TenantRuntime;

/// Build the per-tenant public module: health, feedback, GraphQL
/// (data + render), REST read-only (`filters`/`products`/`compare`), and
/// the catalog ingest surface — all under `/api/<slug>/<version>/…`.
/// `introspection` toggles GraphQL introspection (`GRAPHQL_INTROSPECTION`,
/// dev-only).
pub fn tenant_module(
    slug: &str,
    runtime: Arc<TenantRuntime>,
    data_dir: PathBuf,
    introspection: bool,
    investing: Option<Arc<investing::InvestingService>>,
) -> Module {
    let mut composed = Module::new(format!("tenant-{slug}"));
    let routes = crate::api::v1::module_v1(
        slug,
        runtime.clone(),
        data_dir.clone(),
        introspection,
        investing,
    )
    .routes;
    for route in routes {
        composed = composed.route(route);
    }
    composed
}
