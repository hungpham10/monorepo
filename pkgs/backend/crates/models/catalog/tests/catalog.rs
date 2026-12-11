//! Catalog DTO serde contract (mirrors the TypeScript shapes).

use catalog::{LifeStage, Product, ProductType, Species};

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
    assert_eq!(product.species, Species::All);
}

#[test]
fn species_and_carb_round_trip() {
    let json = r#"{
      "id": "p2", "name": "Y", "product_type": "dry", "life_stage": "adult",
      "species": "cat",
      "nutrition": {"protein":32.0,"fat":15.0,"fiber":4.5,"moisture":9.0,
                    "calcium":1.1,"phosphorus":0.9,"carb":35.0}
    }"#;
    let product: Product = serde_json::from_str(json).expect("parse");
    assert_eq!(product.species, Species::Cat);
    assert_eq!(product.nutrition.expect("nutrition").carb, 35.0);
    // `carb` missing in the payload → 0.0 (filled at normalize; serde default
    // keeps old payloads valid).
    let no_carb = r#"{
      "id": "p3", "name": "Z", "product_type": "dry", "life_stage": "adult",
      "nutrition": {"protein":30.0,"fat":12.0,"fiber":3.0,"moisture":10.0,
                    "calcium":1.0,"phosphorus":0.8}
    }"#;
    let legacy: Product = serde_json::from_str(no_carb).expect("parse legacy");
    assert_eq!(legacy.nutrition.expect("nutrition").carb, 0.0);
}
