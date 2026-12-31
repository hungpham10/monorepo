//! Sheet → catalog normalization (`docs/08 §3`): aliasing, nutrition merge
//! (inline canonical + `nutrition` tab override), filters/navigation/site,
//! and detail-only columns (`ingredients`, `highlights`, `warnings` —
//! `docs/08 §3.1`: trim/split, over-length truncates with a warning).

use std::collections::{HashMap, HashSet};

use catalog::{
    FilterCategory, FilterOption, LifeStage, NavigationItem, NutritionProfile, Product,
    ProductType, SiteInfo, Species,
};

use crate::report::{RowError, SheetReport};
use crate::source::{RawSheets, Row};
use crate::validate::{
    HEALTH_NEEDS, is_sheet_error, parse_float, parse_price_value, valid_product_id,
    validate_nutrition,
};

/// Result of normalizing one [`RawSheets`] fetch.
#[derive(Debug, Clone, PartialEq)]
pub struct Normalized {
    pub products: Vec<Product>,
    pub filters: Vec<FilterCategory>,
    pub navigation: Vec<NavigationItem>,
    pub site_info: SiteInfo,
    /// All row problems (errors reject rows; warnings publish with truncation).
    pub errors: Vec<RowError>,
    /// Per-sheet `rows`/`rejected` (`site` counts valid key/value rows).
    pub counts: std::collections::BTreeMap<String, SheetReport>,
    /// Optional sheets with any error (`filters`/`navigation`/`site`).
    pub stale: Vec<&'static str>,
}

fn cell(row: &Row, key: &str) -> String {
    row.get(key).cloned().unwrap_or_default()
}

fn is_empty_row(row: &Row) -> bool {
    row.values().all(|v| v.trim().is_empty())
}

fn sheet_error_cell(row: &Row, sheet: &str, idx: usize, errors: &mut Vec<RowError>) -> bool {
    for (field, value) in row {
        if is_sheet_error(value) {
            errors.push(RowError::error(
                sheet,
                idx + 2,
                field,
                format!("spreadsheet error in {field}"),
            ));
            return true;
        }
    }
    false
}

fn collapse_spaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max).collect()
    }
}

fn parse_product_type(raw: &str) -> Option<ProductType> {
    match raw.trim().to_lowercase().as_str() {
        "dry" | "hạt" | "khô" | "hạt khô" | "kibble" => Some(ProductType::Dry),
        "wet" | "ướt" | "pate" | "súp" | "can" => Some(ProductType::Wet),
        "treat" | "snack" | "bánh thưởng" | "thưởng" => Some(ProductType::Treat),
        _ => None,
    }
}

fn parse_life_stage(raw: &str) -> Option<LifeStage> {
    match raw.trim().to_lowercase().as_str() {
        "kitten" | "mèo con" | "con" | "junior" => Some(LifeStage::Kitten),
        "adult" | "trưởng thành" => Some(LifeStage::Adult),
        "senior" | "lớn tuổi" | "già" => Some(LifeStage::Senior),
        "all" | "mọi lứa" | "all ages" => Some(LifeStage::All),
        _ => None,
    }
}

fn parse_species(raw: &str) -> Option<Species> {
    match raw.trim().to_lowercase().as_str() {
        "" => Some(Species::All),
        "cat" | "mèo" => Some(Species::Cat),
        "dog" | "chó" => Some(Species::Dog),
        "all" | "mọi loại" | "tất cả" => Some(Species::All),
        _ => None,
    }
}

fn split_list(raw: &str) -> Vec<String> {
    raw.split([',', ';'])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Detail list fields (`docs/08 §3.1`): split + trim; over-length items/count
/// truncate with a warning (row still publishes, §3.5).
fn parse_detail_list(
    raw: &str,
    max_items: usize,
    max_len: usize,
    field: &str,
    row_no: usize,
    errors: &mut Vec<RowError>,
) -> Vec<String> {
    let mut items = split_list(raw);
    if items.len() > max_items {
        errors.push(RowError::warn(
            "products",
            row_no,
            field,
            format!("{field} truncated to {max_items} items"),
        ));
        items.truncate(max_items);
    }
    items
        .into_iter()
        .map(|s| {
            if s.chars().count() > max_len {
                errors.push(RowError::warn(
                    "products",
                    row_no,
                    field,
                    format!("{field} item truncated to {max_len} chars"),
                ));
                truncate(&s, max_len)
            } else {
                s
            }
        })
        .collect()
}

fn parse_health_needs(
    raw: &str,
    sheet: &str,
    row_no: usize,
    errors: &mut Vec<RowError>,
) -> Result<Vec<String>, RowError> {
    let mut out = Vec::new();
    for item in split_list(&raw.to_lowercase()) {
        let canonical = match item.as_str() {
            "digestion" => "digestive".to_string(),
            "triệt sản" => "neutered".to_string(),
            other => other.to_string(),
        };
        if HEALTH_NEEDS.contains(&canonical.as_str()) {
            if !out.contains(&canonical) {
                out.push(canonical);
            }
        } else {
            errors.push(RowError::error(
                sheet,
                row_no,
                "health_needs",
                format!("unknown health_need \"{canonical}\""),
            ));
            return Err(RowError::error(sheet, row_no, "health_needs", "rejected"));
        }
    }
    Ok(out)
}

/// Read an inline nutrition float; blank → `None` (field absent).
fn opt_float(row: &Row, key: &str) -> Option<f64> {
    let raw = cell(row, key);
    if raw.trim().is_empty() {
        None
    } else {
        parse_float(&raw)
    }
}

fn build_nutrition(
    row: &Row,
    sheet: &str,
    row_no: usize,
    errors: &mut Vec<RowError>,
) -> Result<Option<NutritionProfile>, RowError> {
    let has_any = [
        "protein",
        "fat",
        "fiber",
        "moisture",
        "calcium",
        "phosphorus",
        "carb",
    ]
    .iter()
    .any(|k| !cell(row, k).trim().is_empty());
    if !has_any {
        return Ok(None);
    }
    // Present-but-unparsable nutrition is a row error, not a silent 0.
    for k in [
        "protein",
        "fat",
        "fiber",
        "moisture",
        "calcium",
        "phosphorus",
        "carb",
    ] {
        let raw = cell(row, k);
        if !raw.trim().is_empty() && parse_float(&raw).is_none() {
            return Err(RowError::error(
                sheet,
                row_no,
                k,
                format!("{k} \"{raw}\" is not a number"),
            ));
        }
    }
    let n = NutritionProfile {
        protein: opt_float(row, "protein").unwrap_or(0.0),
        fat: opt_float(row, "fat").unwrap_or(0.0),
        fiber: opt_float(row, "fiber").unwrap_or(0.0),
        // Missing moisture: `0.0` sentinel; `protein_pct`/`carb_pct` stay
        // `None` (dry matter suppressed, §3.6) — as-is values still compare.
        moisture: opt_float(row, "moisture").unwrap_or(0.0),
        calcium: opt_float(row, "calcium").unwrap_or(0.0),
        phosphorus: opt_float(row, "phosphorus").unwrap_or(0.0),
        carb: opt_float(row, "carb").unwrap_or(0.0),
    };
    validate_nutrition(sheet, row_no, &n)?;
    let _ = errors;
    Ok(Some(n))
}

/// Dry-matter percentage (§3.6); `None` when moisture is missing or ≥ 100.
fn dmb(value: f64, moisture: Option<f64>) -> Option<f64> {
    let m = moisture?;
    if !(0.0..100.0).contains(&m) {
        return None;
    }
    Some(value / (100.0 - m) * 100.0)
}

struct Counts {
    rows: usize,
    rejected: usize,
}

fn normalize_products(
    rows: &[Row],
    errors: &mut Vec<RowError>,
) -> (Vec<Product>, HashMap<String, Product>, Counts) {
    let mut products: Vec<Product> = Vec::new();
    let mut by_id: HashMap<String, Product> = HashMap::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut counts = Counts {
        rows: 0,
        rejected: 0,
    };

    for (idx, row) in rows.iter().enumerate() {
        if is_empty_row(row) {
            continue;
        }
        counts.rows += 1;
        let row_no = idx + 2;
        let mut reject = |errors: &mut Vec<RowError>, e: RowError| {
            errors.push(e);
            counts.rejected += 1;
        };

        if sheet_error_cell(row, "products", idx, errors) {
            counts.rejected += 1;
            continue;
        }

        let id = cell(row, "id").trim().to_string();
        if !valid_product_id(&id) {
            reject(
                errors,
                RowError::error("products", row_no, "id", format!("invalid id \"{id}\"")),
            );
            continue;
        }
        if !seen.insert(id.clone()) {
            reject(
                errors,
                RowError::error("products", row_no, "id", format!("duplicate id \"{id}\"")),
            );
            continue;
        }
        let name = collapse_spaces(&cell(row, "name"));
        if name.is_empty() || name.chars().count() > 200 {
            reject(
                errors,
                RowError::error("products", row_no, "name", "name must be 1–200 chars"),
            );
            continue;
        }
        let Some(product_type) = parse_product_type(&cell(row, "product_type")) else {
            reject(
                errors,
                RowError::error("products", row_no, "product_type", "unknown product_type"),
            );
            continue;
        };
        let Some(life_stage) = parse_life_stage(&cell(row, "life_stage")) else {
            reject(
                errors,
                RowError::error("products", row_no, "life_stage", "unknown life_stage"),
            );
            continue;
        };
        let Some(species) = parse_species(&cell(row, "species")) else {
            reject(
                errors,
                RowError::error("products", row_no, "species", "unknown species"),
            );
            continue;
        };

        let health_needs =
            match parse_health_needs(&cell(row, "health_needs"), "products", row_no, errors) {
                Ok(v) => v,
                Err(_) => {
                    counts.rejected += 1;
                    continue;
                }
            };

        let price = cell(row, "price").trim().to_string();
        if !price.is_empty() && parse_price_value(&price).is_none() {
            reject(
                errors,
                RowError::error(
                    "products",
                    row_no,
                    "price",
                    format!("unparsable price \"{price}\""),
                ),
            );
            continue;
        }

        let image_url = cell(row, "image_url").trim().to_string();
        if image_url.starts_with("http://") || image_url.starts_with("https://") {
            reject(
                errors,
                RowError::error(
                    "products",
                    row_no,
                    "image_url",
                    "image_url must be a source path, not a URL",
                ),
            );
            continue;
        }

        let nutrition = match build_nutrition(row, "products", row_no, errors) {
            Ok(n) => n,
            Err(e) => {
                reject(errors, e);
                continue;
            }
        };
        let moisture_present = !cell(row, "moisture").trim().is_empty();
        let (protein_pct, carb_pct) = match &nutrition {
            Some(n) if moisture_present => (
                dmb(n.protein, Some(n.moisture)),
                dmb(n.carb, Some(n.moisture)),
            ),
            _ => (None, None),
        };

        let raw_description = cell(row, "description");
        let description = if raw_description.chars().count() > 2000 {
            errors.push(RowError::warn(
                "products",
                row_no,
                "description",
                "description truncated to 2000 chars",
            ));
            truncate(&raw_description, 2000)
        } else {
            raw_description.trim().to_string()
        };

        // Detail-only fields (§3.1/§3.5): truncate + warn, never reject.
        let raw_ingredients = cell(row, "ingredients");
        let ingredients = if raw_ingredients.chars().count() > 2000 {
            errors.push(RowError::warn(
                "products",
                row_no,
                "ingredients",
                "ingredients truncated to 2000 chars",
            ));
            truncate(&raw_ingredients, 2000)
        } else {
            raw_ingredients.trim().to_string()
        };
        let highlights = parse_detail_list(
            &cell(row, "highlights"),
            5,
            200,
            "highlights",
            row_no,
            errors,
        );
        let warnings =
            parse_detail_list(&cell(row, "warnings"), 3, 500, "warnings", row_no, errors);

        let product = Product {
            id: id.clone(),
            name,
            image_url,
            price,
            brand: cell(row, "brand").trim().to_string(),
            product_type,
            life_stage,
            species,
            health_needs,
            protein_pct,
            carb_pct,
            nutrition,
            description,
            ingredients,
            highlights,
            warnings,
        };
        by_id.insert(id.clone(), product.clone());
        products.push(product);
    }
    (products, by_id, counts)
}

fn normalize_nutrition_overrides(
    rows: &[Row],
    by_id: &mut HashMap<String, Product>,
    products: &mut [Product],
    errors: &mut Vec<RowError>,
) -> Counts {
    let mut counts = Counts {
        rows: 0,
        rejected: 0,
    };
    let mut seen: HashSet<String> = HashSet::new();
    for (idx, row) in rows.iter().enumerate() {
        if is_empty_row(row) {
            continue;
        }
        counts.rows += 1;
        let row_no = idx + 2;
        let product_id = cell(row, "product_id").trim().to_string();
        if product_id.is_empty() || !by_id.contains_key(&product_id) {
            errors.push(RowError::error(
                "nutrition",
                row_no,
                "product_id",
                format!("unknown product_id \"{product_id}\""),
            ));
            counts.rejected += 1;
            continue;
        }
        if !seen.insert(product_id.clone()) {
            errors.push(RowError::error(
                "nutrition",
                row_no,
                "product_id",
                format!("duplicate product_id \"{product_id}\""),
            ));
            counts.rejected += 1;
            continue;
        }
        // Whole-profile override (no per-field merge, §3.2).
        match build_nutrition(row, "nutrition", row_no, errors) {
            Ok(Some(n)) => {
                let entry = by_id.get_mut(&product_id).expect("checked above");
                entry.protein_pct = dmb(n.protein, Some(n.moisture));
                entry.carb_pct = dmb(n.carb, Some(n.moisture));
                entry.nutrition = Some(n);
                if let Some(p) = products.iter_mut().find(|p| p.id == product_id) {
                    *p = entry.clone();
                }
            }
            Ok(None) => {
                errors.push(RowError::error(
                    "nutrition",
                    row_no,
                    "nutrition",
                    "override has no nutrition values",
                ));
                counts.rejected += 1;
            }
            Err(e) => {
                errors.push(e);
                counts.rejected += 1;
            }
        }
    }
    counts
}

const FILTER_CATEGORIES: &[&str] = &[
    "product_type",
    "life_stage",
    "species",
    "health_need",
    "price",
    "brand",
];

fn normalize_filters(rows: &[Row], errors: &mut Vec<RowError>) -> (Vec<FilterCategory>, Counts) {
    let mut counts = Counts {
        rows: 0,
        rejected: 0,
    };
    let mut groups: Vec<FilterCategory> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    // Sort keys travel with their option; sheet order wins ties.
    let mut sorts: Vec<Vec<Option<i64>>> = Vec::new();

    for (idx, row) in rows.iter().enumerate() {
        if is_empty_row(row) {
            continue;
        }
        counts.rows += 1;
        let row_no = idx + 2;
        let category = cell(row, "category").trim().to_lowercase();
        let label = cell(row, "label").trim().to_string();
        let value = cell(row, "value").trim().to_string();
        if !FILTER_CATEGORIES.contains(&category.as_str()) || label.is_empty() || value.is_empty() {
            errors.push(RowError::error(
                "filters",
                row_no,
                "category",
                "category/label/value required and valid",
            ));
            counts.rejected += 1;
            continue;
        }
        let valid_value = match category.as_str() {
            "product_type" => parse_product_type(&value).is_some(),
            "life_stage" => parse_life_stage(&value).is_some(),
            "species" => parse_species(&value).is_some(),
            "health_need" => HEALTH_NEEDS.contains(&value.as_str()),
            _ => true,
        };
        if !valid_value {
            errors.push(RowError::error(
                "filters",
                row_no,
                "value",
                format!("invalid {category} value \"{value}\""),
            ));
            counts.rejected += 1;
            continue;
        }
        let image_url = {
            let v = cell(row, "image_url").trim().to_string();
            if v.is_empty() { None } else { Some(v) }
        };
        // Metadata tùy chọn từ sheet: khoảng giá + tone chip từng option.
        let num_cell = |key: &str| -> Option<f64> {
            let raw = cell(row, key);
            let raw = raw.trim();
            if raw.is_empty() { None } else { raw.parse().ok() }
        };
        let txt_cell = |key: &str| -> Option<String> {
            let v = cell(row, key).trim().to_string();
            if v.is_empty() { None } else { Some(v) }
        };
        let (min, max, bg, fg) = (
            num_cell("min"),
            num_cell("max"),
            txt_cell("bg"),
            txt_cell("fg"),
        );
        let (param, control) = (txt_cell("param"), txt_cell("control"));
        let sort: Option<i64> = {
            let raw = cell(row, "sort");
            if raw.trim().is_empty() {
                None
            } else {
                raw.trim().parse().ok()
            }
        };
        let gi = *index.entry(category.clone()).or_insert_with(|| {
            groups.push(FilterCategory {
                category: category.clone(),
                title: {
                    let t = cell(row, "title").trim().to_string();
                    if t.is_empty() { None } else { Some(t) }
                },
                param,
                control,
                options: Vec::new(),
            });
            sorts.push(Vec::new());
            groups.len() - 1
        });
        groups[gi].options.push(FilterOption {
            label,
            value,
            image_url,
            min,
            max,
            bg,
            fg,
        });
        sorts[gi].push(sort);
    }

    // Apply `sort` where present (stable).
    for (gi, cat) in groups.iter_mut().enumerate() {
        let mut pairs: Vec<(usize, Option<i64>)> = sorts[gi].iter().copied().enumerate().collect();
        pairs.sort_by_key(|(_, s)| s.unwrap_or(i64::MAX));
        let old = cat.options.clone();
        cat.options = pairs.iter().map(|(i, _)| old[*i].clone()).collect();
    }
    (groups, counts)
}

fn normalize_navigation(rows: &[Row], errors: &mut Vec<RowError>) -> (Vec<NavigationItem>, Counts) {
    let mut counts = Counts {
        rows: 0,
        rejected: 0,
    };
    let mut items: Vec<(i64, usize, NavigationItem)> = Vec::new();
    for (idx, row) in rows.iter().enumerate() {
        if is_empty_row(row) {
            continue;
        }
        counts.rows += 1;
        let row_no = idx + 2;
        let label = cell(row, "label").trim().to_string();
        let url = cell(row, "url").trim().to_string();
        if label.is_empty() || label.chars().count() > 50 || !url.starts_with('/') {
            errors.push(RowError::error(
                "navigation",
                row_no,
                "label",
                "label 1–50 chars and url starting with '/' required",
            ));
            counts.rejected += 1;
            continue;
        }
        let sort: i64 = {
            let raw = cell(row, "sort");
            if raw.trim().is_empty() {
                idx as i64
            } else {
                raw.trim().parse().unwrap_or(idx as i64)
            }
        };
        items.push((sort, idx, NavigationItem { label, url }));
    }
    items.sort_by_key(|(s, i, _)| (*s, *i));
    (items.into_iter().map(|(_, _, n)| n).collect(), counts)
}

fn normalize_site(rows: &[Row], errors: &mut Vec<RowError>) -> (SiteInfo, Counts) {
    let mut counts = Counts {
        rows: 0,
        rejected: 0,
    };
    let mut info = SiteInfo {
        copyright: String::new(),
        announcement: String::new(),
    };
    for (idx, row) in rows.iter().enumerate() {
        if is_empty_row(row) {
            continue;
        }
        counts.rows += 1;
        let row_no = idx + 2;
        match cell(row, "key").trim().to_lowercase().as_str() {
            "copyright" => info.copyright = cell(row, "value"),
            "announcement" => info.announcement = cell(row, "value"),
            other => {
                errors.push(RowError::warn(
                    "site",
                    row_no,
                    "key",
                    format!("unknown site key \"{other}\" skipped"),
                ));
            }
        }
    }
    (info, counts)
}

/// Normalize a full [`RawSheets`] fetch into catalog structs + report data.
pub fn normalize(raw: &RawSheets) -> Normalized {
    let mut errors = Vec::new();
    let (mut products, mut by_id, pc) = normalize_products(&raw.products, &mut errors);
    let nc = normalize_nutrition_overrides(&raw.nutrition, &mut by_id, &mut products, &mut errors);
    let (filters, fc) = normalize_filters(&raw.filters, &mut errors);
    let (navigation, navc) = normalize_navigation(&raw.navigation, &mut errors);
    let (site_info, sc) = normalize_site(&raw.site, &mut errors);

    let mut counts = std::collections::BTreeMap::new();
    counts.insert("products".into(), SheetReport::new(pc.rows, pc.rejected));
    counts.insert("nutrition".into(), SheetReport::new(nc.rows, nc.rejected));
    counts.insert("filters".into(), SheetReport::new(fc.rows, fc.rejected));
    counts.insert(
        "navigation".into(),
        SheetReport::new(navc.rows, navc.rejected),
    );
    counts.insert("site".into(), SheetReport::new(sc.rows, sc.rejected));

    let mut stale = Vec::new();
    if fc.rejected > 0 {
        stale.push("filters");
    }
    if navc.rejected > 0 {
        stale.push("navigation");
    }
    if sc.rejected > 0 {
        stale.push("site");
    }

    Normalized {
        products,
        filters,
        navigation,
        site_info,
        errors,
        counts,
        stale,
    }
}
