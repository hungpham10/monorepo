//! UI document helpers shared by the admin publish/rollback routes and the
//! exporter (`docs/10 §2`, `§9`, RG4).
//!
//! Validation reuses `bundle::validate_ui` so the admin publish gate and the
//! exporter agree on every invariant. `data_version` is the SHA-256 hex of
//! the canonical (key-sorted) screen JSON, matching the catalog publish
//! content-hash discipline.

use std::collections::BTreeMap;

use bundle::{BundleError, Screen, UiDoc};
use serde_json::Value;

/// Canonicalize a JSON value by sorting object keys recursively.
pub fn canonical_json(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            let mut out = serde_json::Map::new();
            for (k, v) in entries {
                out.insert(k.clone(), canonical_json(v));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical_json).collect()),
        other => other.clone(),
    }
}

/// Canonical string form used for content hashes.
pub fn canonical_doc_string(value: &Value) -> String {
    serde_json::to_string(&canonical_json(value)).unwrap_or_else(|_| "null".to_string())
}

/// `data_version` of a UI screen document (`sys_ui_screen.data_version`).
pub fn doc_data_version(doc: &Value) -> String {
    crypto::sha256_hex(canonical_doc_string(doc).as_bytes())
}

/// Validate one screen document for `screen_key`.
///
/// Accepts the raw `Screen` JSON object. On failure returns every
/// `validate_ui` problem (plus serde / key-mismatch errors) as a field list
/// suitable for a `422` response.
pub fn validate_screen_doc(screen_key: &str, doc: &Value) -> Result<Screen, Vec<BundleError>> {
    if screen_key.is_empty() || screen_key.len() > 64 {
        return Err(vec![BundleError {
            field: "screen_key".into(),
            message: "screen_key must be 1..=64 characters".into(),
        }]);
    }

    let screen: Screen = match serde_json::from_value(doc.clone()) {
        Ok(screen) => screen,
        Err(err) => {
            return Err(vec![BundleError {
                field: "ui".into(),
                message: format!("screen document: {err}"),
            }]);
        }
    };

    let mut errors = Vec::new();
    if screen.id != screen_key {
        errors.push(BundleError {
            field: "ui".into(),
            message: format!(
                "screen_key \"{screen_key}\" must equal doc.id \"{}\"",
                screen.id
            ),
        });
    }
    if !screen.route.starts_with('/') {
        errors.push(BundleError {
            field: "ui".into(),
            message: format!("screen route \"{}\" must start with '/'", screen.route),
        });
    }

    let mut screens = BTreeMap::new();
    screens.insert(screen_key.to_string(), screen.clone());
    let ui = UiDoc {
        version: 1,
        screens,
    };
    bundle::validate_ui("", &ui, &mut errors);

    if errors.is_empty() {
        Ok(screen)
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_doc() -> Value {
        serde_json::json!({
            "id": "home",
            "route": "/",
            "title": "Trang chủ",
            "data": [],
            "sections": [{
                "id": "search",
                "component": "SearchHero",
                "hydration": "load",
                "props": {
                    "content": {},
                    "style": { "variant": "default", "tokens": {} },
                    "layout": {}
                },
                "bindings": {}
            }]
        })
    }

    #[test]
    fn data_version_is_stable_across_key_order() {
        let a = serde_json::json!({"id":"home","route":"/","sections":[]});
        let b = serde_json::json!({"route":"/","sections":[],"id":"home"});
        assert_eq!(doc_data_version(&a), doc_data_version(&b));
        assert_eq!(doc_data_version(&a).len(), 64);
    }

    #[test]
    fn valid_screen_passes() {
        let screen = validate_screen_doc("home", &valid_doc()).expect("valid screen");
        assert_eq!(screen.id, "home");
    }

    #[test]
    fn unknown_component_is_collected() {
        let mut doc = valid_doc();
        doc["sections"][0]["component"] = Value::String("NoSuchComponent".into());
        let errors = validate_screen_doc("home", &doc).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains("unknown component"))
        );
    }

    #[test]
    fn screen_key_mismatch_is_rejected() {
        let errors = validate_screen_doc("other", &valid_doc()).unwrap_err();
        assert!(errors.iter().any(|e| e.message.contains("screen_key")));
    }
}
