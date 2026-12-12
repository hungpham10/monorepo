//! Refresh report (`docs/08 §3.7`): `DATA_DIR/<slug>/report.json`, atomic.
//! Cell contents are never logged — only sheet/row/field/message.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::{DateTime, Utc};
use serde::Serialize;

/// One row problem. `row` is the sheet row number (header = row 1).
/// Warnings (truncation) publish; errors reject the row.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RowError {
    pub sheet: String,
    pub row: usize,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub field: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub warning: bool,
}

impl RowError {
    pub fn error(sheet: &str, row: usize, field: &str, message: impl Into<String>) -> Self {
        Self {
            sheet: sheet.into(),
            row,
            field: field.into(),
            message: message.into(),
            warning: false,
        }
    }

    pub fn warn(sheet: &str, row: usize, field: &str, message: impl Into<String>) -> Self {
        Self {
            sheet: sheet.into(),
            row,
            field: field.into(),
            message: message.into(),
            warning: true,
        }
    }
}

/// Per-sheet counts.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SheetReport {
    pub rows: usize,
    pub rejected: usize,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stale: bool,
}

impl SheetReport {
    pub fn new(rows: usize, rejected: usize) -> Self {
        Self {
            rows,
            rejected,
            stale: false,
        }
    }
}

/// Whole-refresh report.
#[derive(Debug, Clone, Serialize)]
pub struct RefreshReport {
    pub generated_at: DateTime<Utc>,
    pub ok: bool,
    pub published: bool,
    pub data_version: Option<String>,
    pub sheets: BTreeMap<String, SheetReport>,
    pub errors: Vec<RowError>,
}

impl RefreshReport {
    pub fn new(
        ok: bool,
        published: bool,
        data_version: Option<String>,
        sheets: BTreeMap<String, SheetReport>,
        errors: Vec<RowError>,
    ) -> Self {
        Self {
            generated_at: Utc::now(),
            ok,
            published,
            data_version,
            sheets,
            errors,
        }
    }
}

/// Write `report.json` atomically (tmp → rename). Best-effort: a failed
/// report write never fails the refresh itself.
pub fn write_report(data_dir: &Path, report: &RefreshReport) {
    let file = data_dir.join("report.json");
    let tmp = data_dir.join("report.json.tmp");
    let Ok(text) = serde_json::to_string_pretty(report) else {
        return;
    };
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, &file);
    }
}
