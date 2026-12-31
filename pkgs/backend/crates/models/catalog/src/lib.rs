//! Catalog domain DTOs (serde only).
//!
//! No `Input`/`Output`/DB/HTTP code here: the data pipeline normalizes into
//! these types, and features project them to REST/GraphQL responses.

pub mod filter;
pub mod product;
pub mod site;

pub use filter::{
    canonical_control, canonical_param, enrich_filters, FilterCategory, FilterOption,
};
pub use product::{
    Comparison, ComparisonItem, FeedbackMessage, LifeStage, NutritionProfile, Product, ProductType,
    Species,
};
pub use site::{NavigationItem, SiteInfo};
