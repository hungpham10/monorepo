//! Render resolution + product filtering (docs/10 §5). Server-side mirror
//! of the TS bundle resolver: bindings into `content`, token merge
//! (`theme < screen < section`), image absolute-ify, section omission on
//! missing bound sources. Registry membership is already enforced at
//! export (`validate_ui`); unknown keys are dropped here with a log line.

use std::collections::{BTreeMap, HashMap};

use catalog::{Product, ProductType, Species};
use data::{TenantRuntime, parse_price_value};
use serde_json::{Value, json};

use crate::types::{ProductFilterInput, ScreenParams};

/// Shared facet filter (GraphQL `products` query + render `products`
/// source without `q`). Mirrors `filterDemoProducts` (TS): AND across
/// categories, OR within one; `q` tokens must all appear in
/// name/brand/health/description (lowercase). With a `q` the render
/// source goes through the search index instead — see [`sources_for`].
#[allow(clippy::too_many_arguments)] // one filter dimension per param, by design
pub fn filter_products<'a>(
    products: &'a [Product],
    q: Option<&str>,
    types: &[String],
    stages: &[String],
    healths: &[String],
    species: &[String],
    brands: &[String],
    price_min: Option<f64>,
    price_max: Option<f64>,
) -> Vec<&'a Product> {
    let tokens: Vec<String> = q
        .map(|s| s.to_lowercase())
        .map(|s| s.split_whitespace().map(|t| t.to_string()).collect())
        .unwrap_or_default();
    let has_price = price_min.is_some() || price_max.is_some();
    products
        .iter()
        .filter(|p| {
            if !tokens.is_empty() {
                let hay = format!(
                    "{} {} {} {}",
                    p.name,
                    p.brand,
                    p.health_needs.join(" "),
                    p.description
                )
                .to_lowercase();
                if !tokens.iter().all(|t| hay.contains(t.as_str())) {
                    return false;
                }
            }
            if !types.is_empty() && !types.contains(&type_name(p.product_type)) {
                return false;
            }
            if !stages.contains(&stage_name(p.life_stage).to_string()) && !stages.is_empty() {
                return false;
            }
            if !species.is_empty()
                && !species
                    .iter()
                    .any(|s| s == species_name(p.species) || p.species == Species::All)
            {
                return false;
            }
            if !brands.is_empty() && !brands.contains(&p.brand) {
                return false;
            }
            if !healths.is_empty() && !healths.iter().any(|h| p.health_needs.contains(h)) {
                return false;
            }
            if has_price {
                match parse_price_value(&p.price) {
                    Some(v) => {
                        if let Some(min) = price_min
                            && v < min
                        {
                            return false;
                        }
                        if let Some(max) = price_max
                            && v > max
                        {
                            return false;
                        }
                    }
                    None => return false,
                }
            }
            true
        })
        .collect()
}

fn type_name(t: ProductType) -> String {
    match t {
        ProductType::Dry => "dry".into(),
        ProductType::Wet => "wet".into(),
        ProductType::Treat => "treat".into(),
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

fn species_name(s: Species) -> &'static str {
    match s {
        Species::Cat => "cat",
        Species::Dog => "dog",
        Species::All => "all",
    }
}

pub fn filter_from_input<'a>(products: &'a [Product], f: &ProductFilterInput) -> Vec<&'a Product> {
    filter_products(
        products,
        None,
        f.r#type.as_deref().unwrap_or(&[]),
        f.life_stage.as_deref().unwrap_or(&[]),
        f.health_need.as_deref().unwrap_or(&[]),
        f.species.as_deref().unwrap_or(&[]),
        f.brand.as_deref().unwrap_or(&[]),
        f.price_min,
        f.price_max,
    )
}

/// Resolved render tree (converted to GraphQL types by `query`).
#[derive(Debug, Clone)]
pub struct ResolvedSection {
    pub id: String,
    pub screen_id: String,
    pub component: String,
    pub hydration: String,
    pub props: Value,
    pub slots: Vec<ResolvedSlot>,
}

#[derive(Debug, Clone)]
pub struct ResolvedSlot {
    pub name: String,
    pub sections: Vec<ResolvedSection>,
}

#[derive(Debug, Clone)]
pub struct ResolvedScreen {
    pub id: String,
    pub route: String,
    pub title: String,
    pub version: i32,
    pub tokens: Value,
    pub sections: Vec<ResolvedSection>,
}

fn lookup_path(source: &Value, path: Option<&str>) -> Option<Value> {
    let mut cur = source.clone();
    if let Some(p) = path {
        for part in p.split('.') {
            cur = cur.get(part)?.clone();
        }
    }
    Some(cur)
}

/// Absolute-ify image URLs that match a tenant file prefix (`/img…`, §5.4).
fn absolutify(value: &mut Value, files: &[bundle::FileRule]) {
    match value {
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                if (k == "image_url" || k == "imageUrl")
                    && let Value::String(s) = &v.clone()
                    && s.starts_with('/')
                    && files.iter().any(|f| s.starts_with(f.src.as_str()))
                {
                    *v = Value::String(format!("/img{s}"));
                    continue;
                }
                absolutify(v, files);
            }
        }
        Value::Array(arr) => {
            for v in arr.iter_mut() {
                absolutify(v, files);
            }
        }
        _ => {}
    }
}

fn sources_for(
    runtime: &TenantRuntime,
    screen: &bundle::Screen,
    params: &ScreenParams,
) -> HashMap<String, Value> {
    let mut sources: HashMap<String, Value> = HashMap::new();
    let snapshot = runtime.snapshot();
    for ds in &screen.data {
        let key = ds.as_str();
        let value = match ds {
            bundle::DataSource::Products => {
                let empty: Vec<Product> = Vec::new();
                // With `q`, resolve through the Snapshot search index (BM25,
                // accent folding, prefix recall — `docs/09 §8.3`, `docs/10 §5`)
                // so SSR screen results match `GET /v1/search`; without `q`
                // it is the plain facet filter.
                let has_q = params.q.as_deref().is_some_and(|q| !q.trim().is_empty());
                let mut filtered: Vec<&Product> = match (has_q, snapshot.as_ref()) {
                    (true, Some(snap)) => {
                        let result = snap.search.search(&search::SearchRequest {
                            query: params.q.clone().unwrap_or_default(),
                            types: params.r#type.clone().unwrap_or_default(),
                            life_stages: params.life_stage.clone().unwrap_or_default(),
                            health_needs: params.health_need.clone().unwrap_or_default(),
                            species: params.species.clone().unwrap_or_default(),
                            brands: params.brand.clone().unwrap_or_default(),
                            price_min: params.price_min,
                            price_max: params.price_max,
                            limit: usize::MAX,
                            offset: 0,
                        });
                        result
                            .hits
                            .iter()
                            .filter_map(|h| snap.get(&h.key))
                            .collect()
                    }
                    _ => {
                        let all: &[Product] = snapshot
                            .as_ref()
                            .map(|s| s.products.as_slice())
                            .unwrap_or(&empty);
                        filter_products(
                            all,
                            params.q.as_deref(),
                            params.r#type.as_deref().unwrap_or(&[]),
                            params.life_stage.as_deref().unwrap_or(&[]),
                            params.health_need.as_deref().unwrap_or(&[]),
                            params.species.as_deref().unwrap_or(&[]),
                            params.brand.as_deref().unwrap_or(&[]),
                            params.price_min,
                            params.price_max,
                        )
                    }
                };
                if params.limit.is_some() || params.offset.is_some() {
                    let offset = params.offset.unwrap_or(0).max(0) as usize;
                    let limit = params.limit.map(|l| l.max(0) as usize);
                    filtered = filtered
                        .into_iter()
                        .skip(offset)
                        .take(limit.unwrap_or(usize::MAX))
                        .collect();
                }
                serde_json::to_value(&filtered).unwrap_or(Value::Null)
            }
            bundle::DataSource::Filters => snapshot
                .as_ref()
                .map(|s| serde_json::to_value(&s.filters).unwrap_or(Value::Null))
                .unwrap_or(Value::Null),
            bundle::DataSource::Navigation => snapshot
                .as_ref()
                .map(|s| serde_json::to_value(&s.navigation).unwrap_or(Value::Null))
                .unwrap_or(Value::Null),
            bundle::DataSource::SiteInfo => snapshot
                .as_ref()
                .map(|s| serde_json::to_value(&s.site_info).unwrap_or(Value::Null))
                .unwrap_or(Value::Null),
        };
        sources.insert(key.to_string(), value);
    }
    sources
}

fn resolve_section(
    runtime: &TenantRuntime,
    screen: &bundle::Screen,
    section: &bundle::Section,
    sources: &HashMap<String, Value>,
    depth: usize,
) -> Option<ResolvedSection> {
    if depth > 2 {
        return None;
    }
    if bundle::ui::registry::spec(&section.component).is_none() {
        eprintln!(
            "[render] unknown component \"{}\" (section {}); dropped",
            section.component, section.id
        );
        return None;
    }

    let mut content = section
        .props
        .content
        .as_object()
        .cloned()
        .unwrap_or_default();
    for (key, binding) in &section.bindings {
        let source = sources.get(binding.source.as_str())?;
        let value = lookup_path(source, binding.path.as_deref())?;
        content.insert(key.clone(), value);
    }

    let mut tokens: BTreeMap<String, String> = BTreeMap::new();
    tokens.extend(
        runtime
            .theme_tokens()
            .iter()
            .map(|(k, v)| (k.clone(), v.clone())),
    );
    tokens.extend(screen.tokens.iter().map(|(k, v)| (k.clone(), v.clone())));
    tokens.extend(
        section
            .props
            .style
            .tokens
            .iter()
            .map(|(k, v)| (k.clone(), v.clone())),
    );

    let mut style = serde_json::to_value(&section.props.style).unwrap_or(Value::Null);
    if let Value::Object(map) = &mut style {
        map.insert("tokens".into(), json!(tokens));
    }

    let mut props = json!({
        "content": Value::Object(content),
        "style": style,
        "layout": section.props.layout.clone(),
    });
    absolutify(&mut props, runtime.files());

    let mut slots = Vec::new();
    for (name, children) in &section.slots {
        let resolved: Vec<ResolvedSection> = children
            .iter()
            .filter_map(|c| resolve_section(runtime, screen, c, sources, depth + 1))
            .collect();
        if !resolved.is_empty() {
            slots.push(ResolvedSlot {
                name: name.clone(),
                sections: resolved,
            });
        }
    }

    Some(ResolvedSection {
        id: format!("{}/{}", screen.id, section.id),
        screen_id: screen.id.clone(),
        component: section.component.clone(),
        hydration: section.hydration.as_str().to_string(),
        props,
        slots,
    })
}

fn resolve_screen_full(
    runtime: &TenantRuntime,
    screen: &bundle::Screen,
    params: &ScreenParams,
) -> ResolvedScreen {
    let ui = runtime.ui().expect("checked by caller");
    let sources = sources_for(runtime, screen, params);
    let sections = screen
        .sections
        .iter()
        .filter_map(|s| resolve_section(runtime, screen, s, &sources, 1))
        .collect();
    ResolvedScreen {
        id: screen.id.clone(),
        route: screen.route.clone(),
        title: screen.title.clone(),
        version: ui.version as i32,
        tokens: json!(screen.tokens),
        sections,
    }
}

/// `screen(id, params)` — `None` for unknown screens / tenants without `ui`.
pub fn resolve_screen(
    runtime: &TenantRuntime,
    screen_id: &str,
    params: &ScreenParams,
) -> Option<ResolvedScreen> {
    let ui = runtime.ui()?;
    let screen = ui.screens.get(screen_id)?;
    Some(resolve_screen_full(runtime, screen, params))
}

/// `screenByPath(path, params)` — first screen whose `route` matches.
pub fn resolve_screen_by_path(
    runtime: &TenantRuntime,
    path: &str,
    params: &ScreenParams,
) -> Option<ResolvedScreen> {
    let ui = runtime.ui()?;
    let screen = ui.screens.values().find(|s| s.route == path)?;
    Some(resolve_screen_full(runtime, screen, params))
}

/// `section(screenId, sectionId)` — one section, default params.
pub fn resolve_section_by_id(
    runtime: &TenantRuntime,
    screen_id: &str,
    section_id: &str,
) -> Option<ResolvedSection> {
    let ui = runtime.ui()?;
    let screen = ui.screens.get(screen_id)?;
    let params = ScreenParams::default();
    let sources = sources_for(runtime, screen, &params);
    fn find<'a>(sections: &'a [bundle::Section], id: &str) -> Option<&'a bundle::Section> {
        for s in sections {
            if s.id == id {
                return Some(s);
            }
            for children in s.slots.values() {
                if let Some(found) = find(children, id) {
                    return Some(found);
                }
            }
        }
        None
    }
    let section = find(&screen.sections, section_id)?;
    let depth = 1;
    resolve_section(runtime, screen, section, &sources, depth)
}

/// `screens` — resolved with default params (metadata + sections).
pub fn resolve_all_screens(runtime: &TenantRuntime) -> Vec<ResolvedScreen> {
    let Some(ui) = runtime.ui() else {
        return Vec::new();
    };
    let params = ScreenParams::default();
    ui.screens
        .values()
        .map(|s| resolve_screen_full(runtime, s, &params))
        .collect()
}
