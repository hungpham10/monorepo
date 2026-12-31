use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use async_graphql::Request;
use catalog::{LifeStage, NutritionProfile, Product, ProductType, SiteInfo, Species};
use data::{TenantDataConfig, TenantRuntime};

fn product(id: &str, treatment: &[&str]) -> Product {
    Product {
        id: id.into(),
        name: format!("Food {id}"),
        image_url: format!("/images/{id}.svg"),
        price: "~ 100.000đ".into(),
        brand: "royal-canin".into(),
        product_type: ProductType::Dry,
        life_stage: LifeStage::Adult,
        species: Species::Cat,
        health_needs: treatment.iter().map(|s| s.to_string()).collect(),
        protein_pct: Some(30.0),
        carb_pct: Some(20.0),
        nutrition: Some(NutritionProfile {
            protein: 30.0,
            fat: 15.0,
            fiber: 5.0,
            moisture: 10.0,
            calcium: 1.0,
            phosphorus: 1.0,
            carb: 20.0,
        }),
        description: "mô tả".into(),
        ingredients: "gạo, cá hồi".into(),
        highlights: vec!["da lông bóng mượt".into()],
        warnings: vec!["không dùng cho mèo con".into()],
    }
}

fn runtime_with(ui: Option<bundle::UiDoc>, theme: BTreeMap<String, String>) -> Arc<TenantRuntime> {
    let rt = TenantRuntime::new(
        TenantDataConfig::new(
            "petverse",
            2,
            "Lazy Cat Petverse",
            PathBuf::from("/tmp/lc-graphql-test"),
        ),
        ui.map(Arc::new),
        theme,
        vec![],
    );
    let snap = data::Snapshot::new(
        "1-abcdef01".into(),
        chrono::Utc::now(),
        vec![product("prod_001", &["kidney"]), product("prod_002", &[])],
        vec![],
        vec![catalog::NavigationItem {
            label: "Trang chủ".into(),
            url: "/".into(),
        }],
        SiteInfo {
            copyright: "© test".into(),
            announcement: "note".into(),
        },
    );
    rt.publish(Arc::new(snap));
    Arc::new(rt)
}

async fn exec(rt: Arc<TenantRuntime>, q: &str, vars: serde_json::Value) -> serde_json::Value {
    let schema = storefront::schema_for(rt, true, None);
    let resp = schema
        .execute(Request::new(q).variables(storefront::schema::variables_from_json(&vars)))
        .await;
    assert!(resp.errors.is_empty(), "graphql errors: {:?}", resp.errors);
    serde_json::to_value(&resp.data).unwrap()
}

fn demo_ui() -> bundle::UiDoc {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../models/bundle/tests/fixtures/bundle.json");
    let bundle = data::load_bundle(path.to_str().unwrap()).expect("load fixture");
    bundle.tenants["petverse"]
        .ui
        .clone()
        .expect("ui in fixture")
}

#[tokio::test]
async fn data_surface_shapes() {
    let rt = runtime_with(None, Default::default());
    let data = exec(
        rt.clone(),
        "{ siteInfo { copyright } products(limit: 1) { total items { id imageUrl productType } } }",
        serde_json::json!({}),
    )
    .await;
    assert_eq!(data["siteInfo"]["copyright"], "© test");
    assert_eq!(data["products"]["total"], 2);
    // camelCase field names (imageUrl/productType), summary only.
    assert_eq!(
        data["products"]["items"][0]["imageUrl"],
        "/images/prod_001.svg"
    );
    assert_eq!(data["products"]["items"][0]["productType"], "dry");
    assert!(data["products"]["items"][0].get("description").is_none());

    let missing = exec(
        rt.clone(),
        "query($id: ID!) { product(id: $id) { id } }",
        serde_json::json!({"id": "nope"}),
    )
    .await;
    assert!(missing["product"].is_null());

    // GraphQL search (SSR render thay REST /search): khớp search index.
    let found = exec(
        rt,
        "query($q: String!, $f: ProductFilterInput) { search(q: $q, filter: $f) { total items { id productType } } }",
        serde_json::json!({"q": "prod_001", "f": {}}),
    )
    .await;
    assert_eq!(found["search"]["total"], 1);
    assert_eq!(found["search"]["items"][0]["id"], "prod_001");
}

#[tokio::test]
async fn render_surface_resolves_home_and_search() {
    let mut theme = BTreeMap::new();
    theme.insert("--lc-primary".into(), "#F97316".into());
    let rt = runtime_with(Some(demo_ui()), theme);

    let data = exec(
        rt.clone(),
        "query($id: ID!) { screen(id: $id) { id version sections { id screenId component hydration props } } }",
        serde_json::json!({"id": "home"}),
    )
    .await;
    let sections = data["screen"]["sections"].as_array().expect("sections");
    assert_eq!(sections.len(), 3);
    assert_eq!(sections[0]["component"], "SearchHero");
    assert_eq!(sections[0]["screenId"], "home");
    assert_eq!(sections[0]["id"], "home/search");
    assert_eq!(sections[1]["component"], "FilterChips");
    assert_eq!(sections[1]["id"], "home/chips");
    assert_eq!(sections[2]["component"], "FeedbackForm");
    // Token merge: tenant theme reaches section style.
    assert_eq!(
        sections[0]["props"]["style"]["tokens"]["--lc-primary"],
        "#F97316"
    );

    let search = exec(
        rt.clone(),
        "query($id: ID!, $p: ScreenParams) { screen(id: $id, params: $p) { sections { component props } } }",
        serde_json::json!({"id": "search", "p": {"healthNeed": ["kidney"]}}),
    )
    .await;
    let grid = search["screen"]["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["component"] == "ProductGrid")
        .expect("grid");
    let items = grid["props"]["content"]["items"].as_array().expect("items");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], "prod_001");

    // With `q`, the products source resolves through the search index
    // (docs/10 §5): accent-less query matches accented description text.
    let by_q = exec(
        rt.clone(),
        "query($id: ID!, $p: ScreenParams) { screen(id: $id, params: $p) { sections { component props } } }",
        serde_json::json!({"id": "search", "p": {"q": "mo ta"}}),
    )
    .await;
    let grid = by_q["screen"]["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["component"] == "ProductGrid")
        .expect("grid");
    let items = grid["props"]["content"]["items"].as_array().expect("items");
    assert_eq!(items.len(), 2);

    let unknown = exec(
        rt.clone(),
        "query($id: ID!) { screen(id: $id) { id } }",
        serde_json::json!({"id": "nope"}),
    )
    .await;
    assert!(unknown["screen"].is_null());

    let screens = exec(rt, "{ screens { id route } }", serde_json::json!({})).await;
    assert_eq!(screens["screens"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn tenant_without_ui_gets_null_screen() {
    let rt = runtime_with(None, Default::default());
    let data = exec(
        rt,
        "query($id: ID!) { screen(id: $id) { id } }",
        serde_json::json!({"id": "home"}),
    )
    .await;
    assert!(data["screen"].is_null());
}

#[tokio::test]
async fn gold_price_history_without_service_is_empty() {
    // Không có InvestingService trong context → field goldPriceHistory
    // vẫn tồn tại (không panic) và trả danh sách rỗng.
    let rt = runtime_with(None, Default::default());
    let data = exec(
        rt,
        "{ goldPriceHistory(productIds: [1, 2], days: 7) { product points { t buy sell } } }",
        serde_json::json!({}),
    )
    .await;
    let arr = data["goldPriceHistory"].as_array().expect("field trả mảng");
    assert_eq!(arr.len(), 0);
}

#[test]
fn schema_merges_storefront_and_investing_graphql_roots() {
    let rt = runtime_with(None, Default::default());
    let schema = storefront::schema_for(rt, true, None);
    let sdl = schema.sdl();
    for needle in [
        "products(",
        "goldStores(",
        "goldMarketList(",
        "storeList(",
        "storeDetail(",
        "storeStatusList",
        "locationList",
        "upsertStoreProduct(",
    ] {
        assert!(sdl.contains(needle), "merged SDL missing {needle}\n{sdl}");
    }
}
