//! Catalog source abstraction (`docs/08 §3`): one tab set per tenant.
//!
//! Tabs are fixed lowercase: `products`, `nutrition`, `filters`,
//! `navigation`, `site`. Row 1 is the header in every source.

use std::collections::HashMap;

use async_trait::async_trait;

/// One sheet row: normalized header (`lowercase`, trimmed) → cell (trimmed).
pub type Row = HashMap<String, String>;

/// The five tabs of one tenant's catalog, fetched in one shot.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RawSheets {
    pub products: Vec<Row>,
    pub nutrition: Vec<Row>,
    pub filters: Vec<Row>,
    pub navigation: Vec<Row>,
    /// `site` tab (`key`/`value` rows), not `siteinfo`.
    pub site: Vec<Row>,
}

impl RawSheets {
    pub fn rows_for(&self, sheet: &str) -> &[Row] {
        match sheet {
            "products" => &self.products,
            "nutrition" => &self.nutrition,
            "filters" => &self.filters,
            "navigation" => &self.navigation,
            "site" => &self.site,
            _ => &[],
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    #[error("read {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("parse {path}: {detail}")]
    Parse { path: String, detail: String },
    #[error("source request failed: {0}")]
    Request(String),
    #[error("not configured: {0}")]
    NotConfigured(String),
}

pub type Result<T> = std::result::Result<T, SourceError>;

/// Fetch the five tabs. Implementations: [`crate::csv::CsvSource`] (dev/test)
/// and [`crate::google::GoogleSource`] (production).
#[async_trait]
pub trait Source: Send + Sync {
    async fn fetch(&self) -> Result<RawSheets>;
}

/// Normalize a header cell: trim + lowercase (docs/08 §3 common rules).
pub fn normalize_header(h: &str) -> String {
    h.trim().to_ascii_lowercase()
}

/// Build rows from a values grid (header row first). Cells are trimmed;
/// short rows are padded with empty strings; fully empty rows are kept
/// (normalize skips them without counting them as rejected).
pub fn rows_from_values(values: &[Vec<String>]) -> Vec<Row> {
    let Some(header) = values.first() else {
        return Vec::new();
    };
    let headers: Vec<String> = header.iter().map(|h| normalize_header(h)).collect();
    values[1..]
        .iter()
        .map(|cells| {
            let mut row = HashMap::new();
            for (i, h) in headers.iter().enumerate() {
                let cell = cells.get(i).cloned().unwrap_or_default();
                row.insert(h.clone(), cell.trim().to_string());
            }
            row
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_from_values_normalizes_headers() {
        let grid = vec![
            vec![" ID ".into(), "Name".into()],
            vec![" p1 ".into(), " Cat food ".into()],
        ];
        let rows = rows_from_values(&grid);
        assert_eq!(rows[0]["id"], "p1");
        assert_eq!(rows[0]["name"], "Cat food");
    }
}
