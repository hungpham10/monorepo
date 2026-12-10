//! Site chrome DTOs (GraphQL `SiteInfo` / `NavigationItem`, `docs/architecture.md §4.2`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SiteInfo {
    pub copyright: String,
    pub announcement: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NavigationItem {
    pub label: String,
    pub url: String,
}
