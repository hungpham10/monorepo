//! Field-level validation helpers (`docs/08 §3.4–§3.5`).
//! Used by [`crate::normalize`]; each returns `Err(RowError)` on rejection.

use crate::report::RowError;

pub const HEALTH_NEEDS: &[&str] = &[
    "skin",
    "digestive",
    "urinary",
    "kidney",
    "hairball",
    "dental",
    "joint",
    "weight",
    "heart",
    "immunity",
    "appetite",
    "sensitive",
    "neutered",
];

/// Spreadsheet error cells (`#N/A`, `#REF!`, …) are row errors (§3).
pub fn is_sheet_error(cell: &str) -> bool {
    let t = cell.trim();
    t.starts_with('#')
        && (t.to_ascii_uppercase().starts_with("#N/A")
            || t.to_ascii_uppercase().starts_with("#REF")
            || t.to_ascii_uppercase().starts_with("#VALUE")
            || t.to_ascii_uppercase().starts_with("#DIV")
            || t.to_ascii_uppercase().starts_with("#NAME"))
}

/// `^[a-zA-Z0-9_-]{1,64}$`
pub fn valid_product_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Parse a sheet float: `,` is the decimal separator (`71,4` → 71.4).
pub fn parse_float(raw: &str) -> Option<f64> {
    let t = raw.trim().replace(' ', "");
    if t.is_empty() {
        return None;
    }
    let v: f64 = t.replace(',', ".").parse().ok()?;
    if v.is_finite() { Some(v) } else { None }
}

/// Parse the numeric value behind a display price (`~ 230.000đ/1kg`, `230k`).
/// Display keeps the original string; this drives the `price` filter (§3.5).
pub fn parse_price_value(raw: &str) -> Option<f64> {
    let t = raw.trim().to_lowercase();
    if t.is_empty() {
        return None;
    }
    // First numeric run, allowing vi thousands separators.
    let start = t.find(|c: char| c.is_ascii_digit())?;
    let mut end = start;
    for (i, c) in t[start..].char_indices() {
        if c.is_ascii_digit() || c == '.' || c == ',' {
            end = start + i + c.len_utf8();
        } else {
            break;
        }
    }
    let num = &t[start..end];
    let has_k = t[end..].trim_start().starts_with('k');
    let value = if looks_like_vi_thousands(num) {
        num.replace('.', "").replace(',', ".").parse::<f64>().ok()?
    } else {
        num.replace(',', ".").parse::<f64>().ok()?
    };
    Some(if has_k { value * 1000.0 } else { value })
}

fn looks_like_vi_thousands(num: &str) -> bool {
    // `1.234.000` / `230.000`: groups of exactly 3 digits after a dot.
    let parts: Vec<&str> = num.split('.').collect();
    parts.len() >= 2
        && !parts[0].is_empty()
        && parts[0].len() <= 3
        && parts[0].chars().all(|c| c.is_ascii_digit())
        && parts[1..]
            .iter()
            .all(|p| p.len() == 3 && p.chars().all(|c| c.is_ascii_digit()) && !p.contains(','))
        && !num.contains(',')
}

/// Nutrition range + sum rule (§3.5). `carb` is always present post-normalize.
pub fn validate_nutrition(
    sheet: &str,
    row: usize,
    n: &catalog::NutritionProfile,
) -> Result<(), RowError> {
    for (field, v) in [
        ("protein", n.protein),
        ("fat", n.fat),
        ("fiber", n.fiber),
        ("moisture", n.moisture),
        ("calcium", n.calcium),
        ("phosphorus", n.phosphorus),
        ("carb", n.carb),
    ] {
        if !(0.0..=100.0).contains(&v) {
            return Err(RowError::error(
                sheet,
                row,
                field,
                format!("{field} {v} out of range 0–100"),
            ));
        }
    }
    if n.protein + n.fat + n.fiber + n.carb > 101.0 {
        return Err(RowError::error(
            sheet,
            row,
            "nutrition",
            "protein+fat+fiber+carb exceeds 100",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn price_parsing() {
        assert_eq!(parse_price_value("~ 230.000đ/1kg"), Some(230_000.0));
        assert_eq!(parse_price_value("230k"), Some(230_000.0));
        assert_eq!(parse_price_value("1.234.000"), Some(1_234_000.0));
        assert_eq!(parse_price_value("41.000đ"), Some(41_000.0));
        assert_eq!(parse_price_value(""), None);
    }

    #[test]
    fn ids_and_floats() {
        assert!(valid_product_id("prod_001"));
        assert!(!valid_product_id("bad id"));
        assert_eq!(parse_float("71,4"), Some(71.4));
        assert!(is_sheet_error("#N/A"));
        assert!(!is_sheet_error("#tag"));
    }
}
