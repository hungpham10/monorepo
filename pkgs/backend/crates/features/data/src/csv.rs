//! CSV source (`SHEET_SOURCE=csv`): `products.csv`, `nutrition.csv`,
//! `filters.csv`, `navigation.csv`, `site.csv` under one directory.
//! Missing optional tabs read as empty; missing `products.csv` is an error.

use std::path::PathBuf;

use async_trait::async_trait;

use crate::source::{RawSheets, Result, Source, SourceError, rows_from_values};

/// CSV files under `dir`.
#[derive(Debug, Clone)]
pub struct CsvSource {
    pub dir: PathBuf,
}

impl CsvSource {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn read_tab(&self, name: &str, required: bool) -> Result<Vec<Vec<String>>> {
        let path = self.dir.join(format!("{name}.csv"));
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !required => {
                return Ok(Vec::new());
            }
            Err(source) => {
                return Err(SourceError::Io {
                    path: path.display().to_string(),
                    source,
                });
            }
        };
        let mut rdr = csv::ReaderBuilder::new()
            .flexible(true)
            .trim(csv::Trim::All)
            .from_reader(text.as_bytes());
        let mut values: Vec<Vec<String>> = Vec::new();
        let headers = rdr
            .headers()
            .map_err(|e| SourceError::Parse {
                path: path.display().to_string(),
                detail: e.to_string(),
            })?
            .iter()
            .map(|h| h.to_string())
            .collect::<Vec<_>>();
        values.push(headers);
        for rec in rdr.records() {
            let rec = rec.map_err(|e| SourceError::Parse {
                path: path.display().to_string(),
                detail: e.to_string(),
            })?;
            values.push(rec.iter().map(|c| c.to_string()).collect());
        }
        Ok(values)
    }
}

#[async_trait]
impl Source for CsvSource {
    async fn fetch(&self) -> Result<RawSheets> {
        Ok(RawSheets {
            products: rows_from_values(&self.read_tab("products", true)?),
            nutrition: rows_from_values(&self.read_tab("nutrition", false)?),
            filters: rows_from_values(&self.read_tab("filters", false)?),
            navigation: rows_from_values(&self.read_tab("navigation", false)?),
            site: rows_from_values(&self.read_tab("site", false)?),
        })
    }
}
