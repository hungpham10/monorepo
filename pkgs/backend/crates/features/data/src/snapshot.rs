//! Immutable catalog snapshot (`docs/08 §4.1`).
//!
//! A `Snapshot` has no locks; it is swapped as one `Arc` by
//! [`crate::TenantRuntime::publish`], so readers always see one consistent
//! version. `by_id` and `search` are derived and rebuilt on load (never
//! persisted); the search index is built from the same products (`docs/09`).

use std::collections::HashMap;

use catalog::{FilterCategory, NavigationItem, Product, SiteInfo};
use chrono::{DateTime, Utc};

fn type_name(t: catalog::ProductType) -> &'static str {
    match t {
        catalog::ProductType::Dry => "dry",
        catalog::ProductType::Wet => "wet",
        catalog::ProductType::Treat => "treat",
    }
}

fn stage_name(s: catalog::LifeStage) -> &'static str {
    match s {
        catalog::LifeStage::Kitten => "kitten",
        catalog::LifeStage::Adult => "adult",
        catalog::LifeStage::Senior => "senior",
        catalog::LifeStage::All => "all",
    }
}

fn species_name(s: catalog::Species) -> &'static str {
    match s {
        catalog::Species::Cat => "cat",
        catalog::Species::Dog => "dog",
        catalog::Species::All => "all",
    }
}

/// Map a catalog product to its search document (price parsed here, once).
fn to_document(p: &Product) -> search::Document {
    search::Document {
        key: p.id.clone(),
        name: p.name.clone(),
        brand: p.brand.clone(),
        health_needs: p.health_needs.clone(),
        description: p.description.clone(),
        product_type: type_name(p.product_type).to_string(),
        life_stage: stage_name(p.life_stage).to_string(),
        species: Some(species_name(p.species).to_string()),
        price_value: crate::validate::parse_price_value(&p.price),
    }
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    /// SHA-256 hex content hash (`docs/08 §4.3`). Single source for
    /// `X-Data-Version` and `ETag`.
    pub data_version: String,
    pub generated_at: DateTime<Utc>,
    /// Stable order, sorted by `id` (enforced by [`Snapshot::new`]).
    pub products: Vec<Product>,
    /// Derived index `product_id → position` in `products`. Rebuilt on load.
    pub by_id: HashMap<String, usize>,
    pub filters: Vec<FilterCategory>,
    pub navigation: Vec<NavigationItem>,
    pub site_info: SiteInfo,
    /// Derived full-text index over `products` (same order). Rebuilt on load.
    pub search: search::Index,
}

impl Snapshot {
    pub fn new(
        data_version: String,
        generated_at: DateTime<Utc>,
        mut products: Vec<Product>,
        mut filters: Vec<FilterCategory>,
        navigation: Vec<NavigationItem>,
        site_info: SiteInfo,
    ) -> Self {
        // Backend là nguồn metadata filter duy nhất: điền param/control/min/max/tone còn thiếu.
        catalog::enrich_filters(&mut filters);
        products.sort_by(|a, b| a.id.cmp(&b.id));
        let by_id = products
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id.clone(), i))
            .collect();
        let docs: Vec<search::Document> = products.iter().map(to_document).collect();
        let search_index = search::Index::build(docs);
        Self {
            data_version,
            generated_at,
            products,
            by_id,
            filters,
            navigation,
            site_info,
            search: search_index,
        }
    }

    pub fn get(&self, id: &str) -> Option<&Product> {
        self.by_id.get(id).map(|&i| &self.products[i])
    }
}

/// Persisted form (`docs/08 §4.4`): `format: 1` + `data_version`. `by_id` is
/// derived and rebuilt on load, never persisted.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PersistedSnapshot {
    pub format: u32,
    pub data_version: String,
    pub generated_at: DateTime<Utc>,
    pub products: Vec<Product>,
    pub filters: Vec<FilterCategory>,
    pub navigation: Vec<NavigationItem>,
    pub site_info: SiteInfo,
}

impl From<&Snapshot> for PersistedSnapshot {
    fn from(s: &Snapshot) -> Self {
        Self {
            format: 1,
            data_version: s.data_version.clone(),
            generated_at: s.generated_at,
            products: s.products.clone(),
            filters: s.filters.clone(),
            navigation: s.navigation.clone(),
            site_info: s.site_info.clone(),
        }
    }
}

impl PersistedSnapshot {
    pub fn into_snapshot(self) -> Snapshot {
        Snapshot::new(
            self.data_version,
            self.generated_at,
            self.products,
            self.filters,
            self.navigation,
            self.site_info,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use catalog::{LifeStage, ProductType};

    fn product(id: &str) -> Product {
        Product {
            id: id.to_string(),
            name: id.to_string(),
            image_url: String::new(),
            price: String::new(),
            brand: String::new(),
            product_type: ProductType::Dry,
            life_stage: LifeStage::Adult,
            species: catalog::Species::Cat,
            health_needs: Vec::new(),
            protein_pct: None,
            carb_pct: None,
            nutrition: None,
            description: String::new(),
            ingredients: String::new(),
            highlights: Vec::new(),
            warnings: Vec::new(),
        }
    }

    #[test]
    fn sorts_products_and_builds_index() {
        let snap = Snapshot::new(
            "1-abc".to_string(),
            Utc::now(),
            vec![product("b"), product("a")],
            vec![],
            vec![],
            SiteInfo {
                copyright: String::new(),
                announcement: String::new(),
            },
        );
        assert_eq!(snap.products[0].id, "a");
        assert_eq!(snap.get("b").map(|p| p.id.as_str()), Some("b"));
        assert!(snap.get("missing").is_none());
    }
}
