//! Tenant bundle schema + validation (`docs/06`, X1.1).
//!
//! Serde-only: no DB, no HTTP, no async. This crate is the contract shared by
//! Rust (`data`, exporter, `api`) and TypeScript (`sites/bundle.ts`).

pub mod bundle;
pub mod rule;
pub mod ui;
pub mod validate;

pub use bundle::{
    Bundle, FileMode, FileRule, Oidc, Role, Rule, RuleMode, Secret, Secrets, Sitemap, SitemapEntry,
    Tenant, Theme,
};
pub use rule::{normalize_path, resolve_rule};
pub use ui::{Binding, DataSource, Hydration, Screen, Section, SectionProps, Style, UiDoc};
pub use validate::{
    BundleError, normalize_host, validate, validate_redirect_url,
    validate_redirect_url_with_allowlist, validate_ui,
};
