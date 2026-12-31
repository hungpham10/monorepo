//! Compile-time component allowlist (Rust mirror, `docs/10 §3`).
//!
//! The TypeScript registry (`pkgs/frontend/src/sites/render/registry.ts`)
//! must agree key-for-key; drift is a CI failure. Adding a component means
//! code in **both** registries — there is no data-only way to add one.

use serde::Deserialize;
use serde_json::Value;

use super::Hydration;

/// One allowlisted component. `content_fields` is the closed list of valid
/// `content` keys (also the list binding keys may target).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ComponentSpec {
    pub key: &'static str,
    pub default_hydration: Hydration,
    pub variants: &'static [&'static str],
    pub content_fields: &'static [&'static str],
}

/// All registered components (docs/10 §3).
pub static REGISTRY: &[ComponentSpec] = &[
    ComponentSpec {
        key: "SearchHero",
        default_hydration: Hydration::Load,
        variants: &["default", "compact"],
        content_fields: &["placeholder", "submit_to", "suggestions", "show_filter"],
    },
    ComponentSpec {
        key: "FilterChips",
        default_hydration: Hydration::Load,
        variants: &["default", "compact"],
        content_fields: &["items", "selected"],
    },
    ComponentSpec {
        key: "FeedbackForm",
        default_hydration: Hydration::Visible,
        variants: &["default"],
        content_fields: &["heading", "subtitle", "placeholder", "cta"],
    },
    ComponentSpec {
        key: "Header",
        default_hydration: Hydration::None,
        variants: &["default"],
        content_fields: &[],
    },
    ComponentSpec {
        key: "Footer",
        default_hydration: Hydration::None,
        variants: &["default"],
        content_fields: &[],
    },
    ComponentSpec {
        key: "ProductGrid",
        default_hydration: Hydration::Visible,
        variants: &["default", "compact"],
        content_fields: &["items", "total"],
    },
    ComponentSpec {
        key: "FilterPanel",
        default_hydration: Hydration::Load,
        variants: &["default"],
        content_fields: &[],
    },
    ComponentSpec {
        key: "CompareBar",
        default_hydration: Hydration::Idle,
        variants: &["default"],
        content_fields: &[],
    },
    ComponentSpec {
        key: "GoldStoreDirectory",
        default_hydration: Hydration::Visible,
        variants: &["default"],
        content_fields: &["stores", "provinces"],
    },
    ComponentSpec {
        key: "GoldCandleChart",
        default_hydration: Hydration::Load,
        variants: &["default"],
        content_fields: &["broker", "symbol", "resolution", "initial_candles"],
    },
    ComponentSpec {
        key: "ExchangeRateTable",
        default_hydration: Hydration::Visible,
        variants: &["default"],
        content_fields: &[],
    },
    ComponentSpec {
        key: "EmptyState",
        default_hydration: Hydration::None,
        variants: &["default"],
        content_fields: &["title", "message"],
    },
];

pub fn spec(key: &str) -> Option<&'static ComponentSpec> {
    REGISTRY.iter().find(|s| s.key == key)
}

pub fn all_keys() -> Vec<&'static str> {
    REGISTRY.iter().map(|s| s.key).collect()
}

// ---------------------------------------------------------------------------
// Content / layout shape validation (typed per component)
// ---------------------------------------------------------------------------

#[allow(dead_code)]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchHeroContent {
    #[serde(default)]
    placeholder: Option<String>,
    #[serde(default)]
    submit_to: Option<String>,
    #[serde(default)]
    suggestions: Vec<String>,
    #[serde(default)]
    show_filter: bool,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FeedbackFormContent {
    #[serde(default)]
    heading: Option<String>,
    #[serde(default)]
    subtitle: Option<String>,
    #[serde(default)]
    placeholder: Option<String>,
    #[serde(default)]
    cta: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyStateContent {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyContent {}

#[allow(dead_code)]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProductGridLayout {
    #[serde(default)]
    columns: Option<u32>,
    #[serde(default)]
    gap: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyLayout {}

fn de<T: for<'de> Deserialize<'de>>(v: &Value) -> Result<T, String> {
    serde_json::from_value(v.clone()).map_err(|e| e.to_string())
}

/// Validate a `content` value against the component's typed struct.
pub fn validate_content(key: &str, content: &Value) -> Result<(), String> {
    if content.is_null() {
        return Ok(());
    }
    match key {
        "SearchHero" => {
            de::<SearchHeroContent>(content)?;
        }
        "FeedbackForm" => {
            de::<FeedbackFormContent>(content)?;
        }
        "EmptyState" => {
            de::<EmptyStateContent>(content)?;
        }
        "Header" | "Footer" | "FilterPanel" | "CompareBar" | "ExchangeRateTable" => {
            de::<EmptyContent>(content)?;
        }
        "GoldStoreDirectory" => {
            let obj = content
                .as_object()
                .ok_or_else(|| "GoldStoreDirectory content must be an object".to_string())?;
            for k in obj.keys() {
                if k != "stores" && k != "provinces" {
                    return Err(format!(
                        "unknown content field \"{k}\" for GoldStoreDirectory"
                    ));
                }
            }
            if let Some(stores) = obj.get("stores") {
                let arr = stores
                    .as_array()
                    .ok_or_else(|| "GoldStoreDirectory stores must be an array".to_string())?;
                for s in arr {
                    let o = s
                        .as_object()
                        .ok_or_else(|| "GoldStoreDirectory store must be an object".to_string())?;
                    if let Some(n) = o.get("name")
                        && !n.is_string()
                    {
                        return Err("GoldStoreDirectory store.name must be a string".into());
                    }
                }
            }
            if let Some(provs) = obj.get("provinces")
                && !provs.is_array()
            {
                return Err("GoldStoreDirectory provinces must be an array".into());
            }
        }
        "GoldCandleChart" => {
            let obj = content
                .as_object()
                .ok_or_else(|| "GoldCandleChart content must be an object".to_string())?;
            for k in obj.keys() {
                if !["broker", "symbol", "resolution", "initial_candles"].contains(&k.as_str()) {
                    return Err(format!("unknown content field \"{k}\" for GoldCandleChart"));
                }
            }
            for f in ["broker", "symbol", "resolution"] {
                if let Some(v) = obj.get(f)
                    && !v.is_string()
                {
                    return Err(format!("GoldCandleChart {f} must be a string"));
                }
            }
            if let Some(c) = obj.get("initial_candles")
                && !c.is_array()
            {
                return Err("GoldCandleChart initial_candles must be an array".into());
            }
        }
        "FilterChips" => {
            let obj = content
                .as_object()
                .ok_or_else(|| "FilterChips content must be an object".to_string())?;
            for k in obj.keys() {
                let allowed = ["items", "selected"];
                if !allowed.contains(&k.as_str()) {
                    return Err(format!("unknown content field \"{k}\" for FilterChips"));
                }
            }
            if let Some(items) = obj.get("items") {
                let arr = items
                    .as_array()
                    .ok_or_else(|| "FilterChips items must be an array".to_string())?;
                for it in arr {
                    let o = it
                        .as_object()
                        .ok_or_else(|| "FilterChips item must be an object".to_string())?;
                    if !o.get("value").map(|v| v.is_string()).unwrap_or(false) {
                        return Err("FilterChips item.value must be a string".into());
                    }
                    if !o.get("label").map(|v| v.is_string()).unwrap_or(false) {
                        return Err("FilterChips item.label must be a string".into());
                    }
                    // `query` là đích điều hướng tường minh từ dữ liệu (vd "type=wet,treat");
                    // FE không suy diễn category từ value nữa.
                    for k in ["query", "image_url", "color", "bg", "fg"] {
                        if let Some(v) = o.get(k)
                            && !v.is_string()
                        {
                            return Err(format!("FilterChips item.{k} must be a string"));
                        }
                    }
                }
            }
            if let Some(sel) = obj.get("selected")
                && !sel.is_array()
            {
                return Err("FilterChips selected must be an array".into());
            }
        }
        "ProductGrid" => {
            let obj = content
                .as_object()
                .ok_or_else(|| "ProductGrid content must be an object".to_string())?;
            for k in obj.keys() {
                if k != "items" && k != "total" {
                    return Err(format!("unknown content field \"{k}\" for ProductGrid"));
                }
            }
            if let Some(items) = obj.get("items") {
                let arr = items
                    .as_array()
                    .ok_or_else(|| "ProductGrid items must be an array".to_string())?;
                for it in arr {
                    let o = it
                        .as_object()
                        .ok_or_else(|| "ProductGrid item must be an object".to_string())?;
                    if !o.get("id").map(|v| v.is_string()).unwrap_or(false) {
                        return Err("ProductGrid item.id must be a string".into());
                    }
                    if !o.get("name").map(|v| v.is_string()).unwrap_or(false) {
                        return Err("ProductGrid item.name must be a string".into());
                    }
                }
            }
            if let Some(total) = obj.get("total")
                && !total.is_number()
            {
                return Err("ProductGrid total must be a number".into());
            }
        }
        _ => return Err(format!("unknown component \"{key}\"")),
    }
    Ok(())
}

/// Validate a `layout` value against the component's layout struct.
pub fn validate_layout(key: &str, layout: &Value) -> Result<(), String> {
    if layout.is_null() {
        return Ok(());
    }
    match key {
        "ProductGrid" => {
            de::<ProductGridLayout>(layout)?;
        }
        "SearchHero" | "FilterChips" | "FeedbackForm" | "Header" | "Footer" | "FilterPanel"
        | "CompareBar" | "EmptyState" | "GoldStoreDirectory" | "GoldCandleChart"
        | "ExchangeRateTable" => {
            de::<EmptyLayout>(layout)?;
        }
        _ => return Err(format!("unknown component \"{key}\"")),
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Style token policy (docs/10 §6) — hand-rolled, no regex dependency.
// ---------------------------------------------------------------------------

/// `^--(lc|pc)-[a-z0-9-]+$`
pub fn is_valid_token_key(key: &str) -> bool {
    let rest = if let Some(r) = key.strip_prefix("--lc-") {
        r
    } else if let Some(r) = key.strip_prefix("--pc-") {
        r
    } else {
        return false;
    };
    !rest.is_empty()
        && rest
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Hex (`#rgb`/`#rrggbb`/`#rrggbbaa`), length (`<n>px|rem|em|%`), or `var(--…)`.
pub fn is_valid_token_value(value: &str) -> bool {
    if value.is_empty() {
        return false;
    }
    if let Some(hex) = value.strip_prefix('#') {
        return matches!(hex.len(), 3 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit());
    }
    if let Some(inner) = value.strip_prefix("var(").and_then(|v| v.strip_suffix(')')) {
        return inner.starts_with("--")
            && inner[2..]
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && inner.len() > 2;
    }
    for unit in ["px", "rem", "em", "%"] {
        if let Some(num) = value.strip_suffix(unit) {
            return is_number(num);
        }
    }
    false
}

fn is_number(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let mut seen_dot = false;
    let mut seen_digit = false;
    for c in s.chars() {
        match c {
            '0'..='9' => seen_digit = true,
            '.' if !seen_dot => seen_dot = true,
            _ => return false,
        }
    }
    seen_digit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_rules() {
        assert!(is_valid_token_key("--lc-primary"));
        assert!(is_valid_token_key("--pc-card-radius"));
        assert!(!is_valid_token_key("--xx-primary"));
        assert!(!is_valid_token_key("-lc-primary"));
        assert!(!is_valid_token_key("--lc-"));
        assert!(is_valid_token_value("#F97316"));
        assert!(is_valid_token_value("#fff"));
        assert!(is_valid_token_value("16px"));
        assert!(is_valid_token_value("1.5rem"));
        assert!(is_valid_token_value("50%"));
        assert!(is_valid_token_value("var(--lc-primary)"));
        assert!(!is_valid_token_value("url(http://x)"));
        assert!(!is_valid_token_value("red"));
        assert!(!is_valid_token_value("16px; color:red"));
    }
}
