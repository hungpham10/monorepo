//! Tenant bundle schema + validation (`docs/06`, X1.1).
//!
//! Serde-only: no DB, no HTTP, no async. This crate is the contract shared by
//! Rust (`data`, exporter, `api`) and TypeScript (`sites/bundle.ts`).

pub mod bundle;
pub mod rule;
pub mod validate;

pub use bundle::{
    Bundle, FileRule, Oidc, Role, Rule, RuleMode, Secret, Secrets, Sitemap, SitemapEntry, Tenant,
    Theme,
};
pub use rule::{normalize_path, resolve_rule};
pub use validate::{normalize_host, validate, BundleError};
