//! Catalog DTO serde contract (mirrors the TypeScript shapes).

use catalog::{LifeStage, Product, ProductType};

#[test]
fn product_round_trips() {
    let json = r#"{
      "id": "prod_001",
      "name": "Royal Canin Hair & Skin",
      "image_url": "/images/royal-canin.jpg",
      "price": "450.000đ",
      "brand": "Royal Canin",
      "product_type": "dry",
      "life_stage": "adult",
      "health_needs": ["skin_coat"],
      "description": "Dry food for adult cats."
    }"#;
    let product: Product = serde_json::from_str(json).expect("parse");
    assert_eq!(product.product_type, ProductType::Dry);
    assert_eq!(product.life_stage, LifeStage::Adult);
    assert_eq!(product.health_needs, vec!["skin_coat".to_string()]);
    let out = serde_json::to_string(&product).unwrap();
    assert!(out.contains("\"product_type\":\"dry\""), "{out}");
}

#[test]
fn invalid_enum_values_are_rejected_at_parse() {
    let bad_type = r#"{"id":"p1","name":"X","product_type":"frozen","life_stage":"adult"}"#;
    assert!(serde_json::from_str::<Product>(bad_type).is_err());
    let bad_stage = r#"{"id":"p1","name":"X","product_type":"dry","life_stage":"puppy"}"#;
    assert!(serde_json::from_str::<Product>(bad_stage).is_err());
}

#[test]
fn minimal_product_gets_defaults() {
    let minimal = r#"{"id":"p1","name":"X","product_type":"wet","life_stage":"kitten"}"#;
    let product: Product = serde_json::from_str(minimal).expect("parse");
    assert!(product.health_needs.is_empty());
    assert_eq!(product.description, "");
    assert!(product.nutrition.is_none());
}
