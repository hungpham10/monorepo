//! UI render document (`docs/10-render-graphql.md §2`, `docs/06 §2.4`).
//!
//! `Tenant.ui` is optional. A bundle without `ui` stays valid; GraphQL
//! `screen` queries then return `null` and the frontend falls back to
//! static pages. The shape is mirrored in `pkgs/frontend/src/sites/bundle.ts`;
//! a JSON Schema is generated into `pkgs/frontend/src/sites/render/ui-schema.json`
//! (`cargo run -p bundle --features schema --example ui_schema`).
//!
//! Serde-only: no DB, no HTTP. Structural checks live in
//! [`crate::validate::validate_ui`] against [`registry`].

pub mod registry;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Whole UI document for one tenant. `version` increments independently of
/// the bundle `version`; GraphQL exposes it as `Screen.version`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct UiDoc {
    pub version: u32,
    #[serde(default)]
    pub screens: BTreeMap<String, Screen>,
}

/// One screen: route + named data sources + section tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Screen {
    pub id: String,
    pub route: String,
    #[serde(default)]
    pub title: String,
    /// Named sources the resolver must load (`products|filters|navigation|siteInfo`).
    #[serde(default)]
    pub data: Vec<DataSource>,
    /// Screen-level `--lc-*` token overrides (merged over tenant theme).
    #[serde(default)]
    pub tokens: BTreeMap<String, String>,
    #[serde(default)]
    pub sections: Vec<Section>,
}

/// One section: a component key + resolved props + optional nested slots.
/// Nesting depth is at most 2 (enforced by `validate_ui`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Section {
    pub id: String,
    pub component: String,
    #[serde(default = "default_hydration")]
    pub hydration: Hydration,
    pub props: SectionProps,
    /// Server-internal data bindings (`content[key] = source[path]`).
    /// Present only in the UI document; never serialized to the wire (§4).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bindings: BTreeMap<String, Binding>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub slots: BTreeMap<String, Vec<Section>>,
}

fn default_hydration() -> Hydration {
    Hydration::None
}

/// Fully-resolved props for one section (`content/style/layout`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SectionProps {
    #[serde(default)]
    pub content: Value,
    #[serde(default)]
    pub style: Style,
    #[serde(default)]
    pub layout: Value,
}

/// Styling surface: variant/size/tokens only (§6). Raw CSS is a non-goal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Style {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<u32>,
    #[serde(default)]
    pub tokens: BTreeMap<String, String>,
}

/// Where a section hydrates (`none|visible|idle|load`, docs/10 §7).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Hydration {
    #[default]
    None,
    Visible,
    Idle,
    Load,
}

impl Hydration {
    pub fn as_str(&self) -> &'static str {
        match self {
            Hydration::None => "none",
            Hydration::Visible => "visible",
            Hydration::Idle => "idle",
            Hydration::Load => "load",
        }
    }
}

/// Closed set of named data sources a screen may declare (§2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum DataSource {
    #[serde(rename = "products")]
    Products,
    #[serde(rename = "filters")]
    Filters,
    #[serde(rename = "navigation")]
    Navigation,
    #[serde(rename = "siteInfo")]
    SiteInfo,
}

impl DataSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            DataSource::Products => "products",
            DataSource::Filters => "filters",
            DataSource::Navigation => "navigation",
            DataSource::SiteInfo => "siteInfo",
        }
    }
}

/// Which named source fills which `content` key. `path` is a dotted lookup
/// into the source value; `None` means the whole source value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Binding {
    pub source: DataSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}
