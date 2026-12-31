//! GraphQL object/input types. Every object type renames fields to
//! camelCase (`imageUrl`, `proteinPct`, …) — missing renames silently
//! null SSR fields (M1.4 lesson).

use async_graphql::{ComplexObject, Context, ID, SimpleObject};
use catalog::{LifeStage, Product, ProductType, Species};
use serde_json::Value;

use crate::loader::NutritionLoader;

#[derive(SimpleObject, Clone, Debug)]
pub struct NutritionGql {
    pub protein: f64,
    pub fat: f64,
    pub fiber: f64,
    pub moisture: f64,
    pub calcium: f64,
    pub phosphorus: f64,
    pub carb: f64,
}

impl From<catalog::NutritionProfile> for NutritionGql {
    fn from(n: catalog::NutritionProfile) -> Self {
        Self {
            protein: n.protein,
            fat: n.fat,
            fiber: n.fiber,
            moisture: n.moisture,
            calcium: n.calcium,
            phosphorus: n.phosphorus,
            carb: n.carb,
        }
    }
}

fn type_str(t: ProductType) -> &'static str {
    match t {
        ProductType::Dry => "dry",
        ProductType::Wet => "wet",
        ProductType::Treat => "treat",
    }
}

fn stage_str(s: LifeStage) -> &'static str {
    match s {
        LifeStage::Kitten => "kitten",
        LifeStage::Adult => "adult",
        LifeStage::Senior => "senior",
        LifeStage::All => "all",
    }
}

fn species_str(s: Species) -> &'static str {
    match s {
        Species::Cat => "cat",
        Species::Dog => "dog",
        Species::All => "all",
    }
}

/// Summary shape for list connections (no `description` — M1.4 shape rule).
#[derive(SimpleObject, Clone, Debug)]
#[graphql(rename_fields = "camelCase")]
pub struct ProductSummaryGql {
    pub id: ID,
    pub name: String,
    pub image_url: String,
    pub price: String,
    pub brand: String,
    pub product_type: String,
    pub life_stage: String,
    pub species: String,
    pub health_needs: Vec<String>,
    pub protein_pct: Option<f64>,
    pub carb_pct: Option<f64>,
}

impl From<&Product> for ProductSummaryGql {
    fn from(p: &Product) -> Self {
        Self {
            id: ID(p.id.clone()),
            name: p.name.clone(),
            image_url: p.image_url.clone(),
            price: p.price.clone(),
            brand: p.brand.clone(),
            product_type: type_str(p.product_type).into(),
            life_stage: stage_str(p.life_stage).into(),
            species: species_str(p.species).into(),
            health_needs: p.health_needs.clone(),
            protein_pct: p.protein_pct,
            carb_pct: p.carb_pct,
        }
    }
}

/// Full shape for `product(id)`: carries the detail-only fields
/// (`description`, `ingredients`, `highlights`, `warnings` — `docs/08 §3.1`);
/// list connections use [`ProductSummaryGql`] and omit them.
#[derive(SimpleObject, Clone, Debug)]
#[graphql(complex, rename_fields = "camelCase")]
pub struct ProductGql {
    pub id: ID,
    pub name: String,
    pub description: String,
    pub ingredients: String,
    pub highlights: Vec<String>,
    pub warnings: Vec<String>,
    pub image_url: String,
    pub price: String,
    pub brand: String,
    pub product_type: String,
    pub life_stage: String,
    pub species: String,
    pub health_needs: Vec<String>,
    pub protein_pct: Option<f64>,
    pub carb_pct: Option<f64>,
    #[graphql(skip)]
    pub idx: usize,
}

#[ComplexObject]
impl ProductGql {
    async fn nutrition(&self, ctx: &Context<'_>) -> Option<NutritionGql> {
        let loader = ctx.data_unchecked::<async_graphql::dataloader::DataLoader<NutritionLoader>>();
        let value: Option<catalog::NutritionProfile> =
            loader.load_one(self.idx).await.ok().flatten().flatten();
        value.map(NutritionGql::from)
    }
}

impl ProductGql {
    pub fn new(p: &Product, idx: usize) -> Self {
        Self {
            id: ID(p.id.clone()),
            name: p.name.clone(),
            description: p.description.clone(),
            ingredients: p.ingredients.clone(),
            highlights: p.highlights.clone(),
            warnings: p.warnings.clone(),
            image_url: p.image_url.clone(),
            price: p.price.clone(),
            brand: p.brand.clone(),
            product_type: type_str(p.product_type).into(),
            life_stage: stage_str(p.life_stage).into(),
            species: species_str(p.species).into(),
            health_needs: p.health_needs.clone(),
            protein_pct: p.protein_pct,
            carb_pct: p.carb_pct,
            idx,
        }
    }
}

#[derive(SimpleObject, Clone, Debug)]
#[graphql(rename_fields = "camelCase")]
pub struct ProductConnectionGql {
    pub items: Vec<ProductSummaryGql>,
    pub total: i32,
    pub limit: i32,
    pub offset: i32,
}

#[derive(SimpleObject, Clone, Debug)]
#[graphql(rename_fields = "camelCase")]
pub struct FilterOptionGql {
    pub label: String,
    pub value: String,
    pub image_url: Option<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub bg: Option<String>,
    pub fg: Option<String>,
}

#[derive(SimpleObject, Clone, Debug)]
#[graphql(rename_fields = "camelCase")]
pub struct FilterCategoryGql {
    pub category: String,
    pub title: Option<String>,
    pub param: Option<String>,
    pub control: Option<String>,
    pub options: Vec<FilterOptionGql>,
}

#[derive(SimpleObject, Clone, Debug)]
pub struct NavigationItemGql {
    pub label: String,
    pub url: String,
}

#[derive(SimpleObject, Clone, Debug)]
pub struct SiteInfoGql {
    pub copyright: String,
    pub announcement: String,
}

/// Render-surface section (docs/10 §4). `props` is the fully-resolved JSON.
#[derive(SimpleObject, Clone, Debug)]
#[graphql(rename_fields = "camelCase")]
pub struct SectionGql {
    pub id: ID,
    #[graphql(name = "screenId")]
    pub screen_id: ID,
    pub component: String,
    pub hydration: String,
    pub props: async_graphql::types::Json<Value>,
    pub slots: Vec<SlotGql>,
}

#[derive(SimpleObject, Clone, Debug)]
pub struct SlotGql {
    pub name: String,
    pub sections: Vec<SectionGql>,
}

#[derive(SimpleObject, Clone, Debug)]
pub struct ScreenGql {
    pub id: ID,
    pub route: String,
    pub title: String,
    pub version: i32,
    pub tokens: async_graphql::types::Json<Value>,
    pub sections: Vec<SectionGql>,
}

/// Filter input for `products` (data surface). Field names stay snake_case
/// to match the existing SSR variable names.
#[derive(async_graphql::InputObject, Clone, Debug, Default)]
pub struct ProductFilterInput {
    pub r#type: Option<Vec<String>>,
    pub life_stage: Option<Vec<String>>,
    pub health_need: Option<Vec<String>>,
    pub species: Option<Vec<String>>,
    pub brand: Option<Vec<String>>,
    pub price_min: Option<f64>,
    pub price_max: Option<f64>,
}

/// Render params (`screen(id, params)`), docs/10 §4.
#[derive(async_graphql::InputObject, Clone, Debug, Default)]
pub struct ScreenParams {
    pub q: Option<String>,
    pub r#type: Option<Vec<String>>,
    pub life_stage: Option<Vec<String>>,
    pub health_need: Option<Vec<String>>,
    pub species: Option<Vec<String>>,
    pub brand: Option<Vec<String>>,
    pub price_min: Option<f64>,
    pub price_max: Option<f64>,
    pub limit: Option<i32>,
    pub offset: Option<i32>,
}

// -- Investing data surface (findaily): gold stores/prices, bank rates,
//    candles, exchange rates. Resolvers sống ở query.rs; context là
//    `Option<Arc<investing::InvestingService>>` (None → rỗng/null).

#[derive(SimpleObject, Clone, Debug)]
pub struct GoldPriceGql {
    pub buy: f64,
    pub sell: f64,
    pub timestamp: Option<i64>,
}

#[derive(SimpleObject, Clone, Debug)]
pub struct GoldProductGql {
    pub id: Option<i32>,
    pub name: Option<String>,
    pub symbol: Option<String>,
    pub price: Option<GoldPriceGql>,
}

#[derive(SimpleObject, Clone, Debug)]
pub struct GoldLocationGql {
    pub address: Option<String>,
    pub district: Option<String>,
    pub province: Option<String>,
}

#[derive(SimpleObject, Clone, Debug)]
pub struct GoldStoreGql {
    pub id: Option<i32>,
    pub name: Option<String>,
    pub products: Vec<GoldProductGql>,
    pub locations: Vec<GoldLocationGql>,
}

#[derive(SimpleObject, Clone, Debug)]
pub struct BankRateGql {
    pub bank: String,
    pub channel: i32,
    pub rate_1: Option<f32>,
    pub rate_3: Option<f32>,
    pub rate_6: Option<f32>,
    pub rate_9: Option<f32>,
    pub rate_12: Option<f32>,
}

#[derive(SimpleObject, Clone, Debug)]
pub struct CandleGql {
    pub t: i64,
    pub o: f64,
    pub h: f64,
    pub l: f64,
    pub c: f64,
    pub v: f64,
}

#[derive(SimpleObject, Clone, Debug)]
pub struct ExchangeRateGql {
    pub currency_code: String,
    pub cash: Option<f64>,
    pub sell: Option<f64>,
}

#[derive(SimpleObject, Clone, Debug)]
pub struct GoldPricePointGql {
    pub t: i64,
    pub buy: f64,
    pub sell: f64,
}

#[derive(SimpleObject, Clone, Debug)]
pub struct GoldProductHistoryGql {
    pub product: i32,
    pub points: Vec<GoldPricePointGql>,
}
