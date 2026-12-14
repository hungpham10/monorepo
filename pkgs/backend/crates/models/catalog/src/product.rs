//! Product domain DTOs.
//!
//! Field names mirror the TypeScript contract in
//! `pkgs/frontend/src/lib/mocks/` (`Product`, `NutritionProfile`,
//! `CompareProduct`) and the GraphQL schema in `docs/architecture.md §4.2`.

use serde::{Deserialize, Serialize};

/// Food form. Invalid values fail at serde parse time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProductType {
    Dry,
    Wet,
    Treat,
}

/// Target life stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LifeStage {
    Kitten,
    Adult,
    Senior,
    All,
}

/// Nutrient percentages (as-is values from the source sheet).
///
/// `carb` is an as-is sheet value (`docs/08 §3.1`); missing → `0.0`
/// (filled at normalize time). Dry-matter percentages (`protein_pct`,
/// `carb_pct`) are computed lazily at projection and never stored here.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NutritionProfile {
    pub protein: f64,
    pub fat: f64,
    pub fiber: f64,
    pub moisture: f64,
    pub calcium: f64,
    pub phosphorus: f64,
    #[serde(default)]
    pub carb: f64,
}

/// Pet species (`docs/08 §3.1`, D5 in `docs/09 §13`). Drives
/// `/category/meo|cho` and the `species` filter; `All` = unfiltered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Species {
    Cat,
    Dog,
    #[default]
    All,
}

/// One catalog product. `price` is the display string kept from the source
/// (numeric parsing happens in the data pipeline, not here).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Product {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub image_url: String,
    #[serde(default)]
    pub price: String,
    #[serde(default)]
    pub brand: String,
    pub product_type: ProductType,
    pub life_stage: LifeStage,
    #[serde(default)]
    pub species: Species,
    #[serde(default)]
    pub health_needs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protein_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carb_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nutrition: Option<NutritionProfile>,
    #[serde(default)]
    pub description: String,
    /// Detail-only (`docs/08 §3.1`); list responses omit all four detail
    /// fields (`description` + these three). `ingredients` ≤ 2000 chars.
    #[serde(default)]
    pub ingredients: String,
    /// ≤ 5 items, each ≤ 200 chars (detail tab "Nổi bật", callout xanh).
    #[serde(default)]
    pub highlights: Vec<String>,
    /// ≤ 3 items, each ≤ 500 chars (detail tab "Nổi bật", callout cam).
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// One pair in a comparison response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComparisonItem {
    pub product: Product,
    pub nutrition: NutritionProfile,
}

/// Comparison payload (items keep the order of the requested ids).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Comparison {
    pub items: Vec<ComparisonItem>,
    pub updated_at: String,
}

/// Feedback payload (the restapi `Input` wrapper lives in `features/feedback`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeedbackMessage {
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product_name: Option<String>,
}
