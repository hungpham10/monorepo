//! Golden ranking regression (`docs/09 §11.2`): `(query, filter) → [id…]`
//! fixed before implementation; changing boosts/formula requires an
//! intentional golden diff in review.

use search::{Document, Index, SearchRequest};

fn doc(key: &str, name: &str, brand: &str, health: &[&str], desc: &str, price: f64) -> Document {
    Document {
        key: key.into(),
        name: name.into(),
        brand: brand.into(),
        health_needs: health.iter().map(|s| s.to_string()).collect(),
        description: desc.into(),
        product_type: "dry".into(),
        life_stage: "adult".into(),
        species: Some("cat".into()),
        price_value: Some(price),
    }
}

fn fixture() -> Index {
    Index::build(vec![
        doc(
            "rc-hair-skin",
            "Royal Canin Hair & Skin",
            "Royal Canin",
            &["skin"],
            "Thức ăn hạt hỗ trợ da và lông cho mèo",
            230_000.0,
        ),
        doc(
            "rc-indoor",
            "Royal Canin Indoor Adult",
            "Royal Canin",
            &[],
            "Hạt khô cho mèo trưởng thành nuôi trong nhà",
            210_000.0,
        ),
        doc(
            "purina-one",
            "Purina One Indoor",
            "Purina",
            &["weight"],
            "Dinh dưỡng cân bằng cho mèo trong nhà",
            180_000.0,
        ),
        doc(
            "kit-cat",
            "Kit Cat Pate Gà",
            "Kit Cat",
            &["appetite"],
            "Pâté gà mềm cho mèo kén ăn",
            25_000.0,
        ),
        doc(
            "meo-dinh-duong",
            "Mèo Dinh Dưỡng Toàn Diện",
            "Generic",
            &["immunity"],
            "Bổ sung vitamin cho mèo mọi lứa tuổi",
            90_000.0,
        ),
    ])
}

fn run(idx: &Index, q: &str) -> Vec<String> {
    idx.search(&SearchRequest {
        query: q.into(),
        limit: 50,
        ..Default::default()
    })
    .hits
    .into_iter()
    .map(|h| h.key)
    .collect()
}

#[test]
fn golden_queries() {
    let idx = fixture();

    // Name+brand hits dominate; BM25 length normalization puts the shorter
    // rc-indoor first (locked golden order).
    let hits = run(&idx, "royal canin");
    assert_eq!(hits[..2], ["rc-indoor", "rc-hair-skin"]);

    // Accent-less query matches accented document text.
    let hits = run(&idx, "meo");
    assert!(hits.contains(&"meo-dinh-duong".to_string()));
    assert!(hits.len() >= 3);

    // Prefix while typing.
    assert!(run(&idx, "puri").contains(&"purina-one".to_string()));

    // Brand filter narrows keyword recall.
    let r = idx.search(&SearchRequest {
        query: "indoor".into(),
        brands: vec!["Purina".into()],
        limit: 50,
        ..Default::default()
    });
    assert_eq!(
        r.hits.iter().map(|h| h.key.as_str()).collect::<Vec<_>>(),
        vec!["purina-one"]
    );

    // Price range excludes the expensive hit.
    let r = idx.search(&SearchRequest {
        query: "royal".into(),
        price_max: Some(220_000.0),
        limit: 50,
        ..Default::default()
    });
    assert_eq!(
        r.hits.iter().map(|h| h.key.as_str()).collect::<Vec<_>>(),
        vec!["rc-indoor"]
    );
}
