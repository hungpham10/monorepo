//! Filter catalog DTOs — backend là nguồn metadata duy nhất cho frontend.
//!
//! `param`/`control` ở category và `min`/`max`/`bg`/`fg` ở option là dữ liệu
//! (sheet/DB cấp), không phải hằng FE. [`enrich_filters`] điền giá trị canonical
//! còn thiếu cho dữ liệu cũ (JSON/seed chưa có các field này) tại một chỗ duy
//! nhất phía backend; frontend đọc thẳng, không map cứng category↔param.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilterOption {
    pub label: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
    /// Cận dưới khoảng giá (VND) — chỉ dùng cho category giá (`price_min`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    /// Cận trên khoảng giá (VND, exclusive) — chỉ dùng cho category giá (`price_max`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// Màu nền chip hiển thị giá trị này (presentation data từ catalog).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg: Option<String>,
    /// Màu chữ chip hiển thị giá trị này.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fg: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilterCategory {
    pub category: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Tên tham số URL/API cho category này (vd `product_type` → `type`).
    /// Thiếu → [`enrich_filters`] điền theo canonical mapping.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub param: Option<String>,
    /// Kiểu control FE render: `multi` (checkbox) | `single` (chọn một) | `tiles` (lưới ô).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control: Option<String>,
    #[serde(default)]
    pub options: Vec<FilterOption>,
}

/// Canonical fallback khi dữ liệu catalog chưa khai `param`.
/// Chỉ `product_type` khác tên param API (`type`); còn lại param trùng category.
pub fn canonical_param(category: &str) -> &str {
    match category {
        "product_type" => "type",
        other => other,
    }
}

/// Canonical fallback khi dữ liệu catalog chưa khai `control`.
pub fn canonical_control(category: &str) -> &str {
    match category {
        "price" => "single",
        "brand" => "tiles",
        _ => "multi",
    }
}

/// Khoảng giá canonical cho bucket cũ chưa khai `min`/`max` trong dữ liệu.
fn canonical_price_range(value: &str) -> Option<(f64, Option<f64>)> {
    match value {
        "lt-50k" => Some((0.0, Some(50_000.0))),
        "50k-150k" => Some((50_000.0, Some(150_000.0))),
        "150k-350k" => Some((150_000.0, Some(350_000.0))),
        "350k-700k" => Some((350_000.0, Some(700_000.0))),
        _ => None,
    }
}

/// Tone chip canonical cho value cũ chưa khai `bg`/`fg` trong dữ liệu.
fn canonical_tone(value: &str) -> Option<(&'static str, &'static str)> {
    match value {
        "dry" => Some(("#E8F0FE", "#2456A6")),
        "wet" => Some(("#FCE8D5", "#9A4D16")),
        "treat" => Some(("#F9E2E7", "#A83252")),
        "kitten" => Some(("#E4F2E8", "#315D43")),
        "adult" => Some(("#EDF3EE", "#315D43")),
        "senior" => Some(("#E8EDE7", "#526357")),
        "all" => Some(("#F0F3F0", "#526357")),
        "kidney" => Some(("#F0ECF8", "#68518D")),
        "urinary" => Some(("#E8F0FE", "#2456A6")),
        "weight" => Some(("#FBF0DF", "#89652E")),
        "hairball" => Some(("#F7EBEF", "#92536A")),
        "digestive" => Some(("#EAF3EF", "#416B59")),
        "skin" => Some(("#FCE8D5", "#9A4D16")),
        "neutered" => Some(("#F9E2E7", "#A83252")),
        _ => None,
    }
}

/// Điền metadata canonical còn thiếu (`param`/`control`/`min`/`max`/`bg`/`fg`).
/// Giá trị dữ liệu đã khai luôn thắng canonical. Idempotent.
pub fn enrich_filters(filters: &mut [FilterCategory]) {
    for cat in filters.iter_mut() {
        if cat.param.is_none() {
            cat.param = Some(canonical_param(&cat.category).to_string());
        }
        if cat.control.is_none() {
            cat.control = Some(canonical_control(&cat.category).to_string());
        }
        for opt in cat.options.iter_mut() {
            if cat.category == "price" && opt.min.is_none() {
                if let Some((min, max)) = canonical_price_range(&opt.value) {
                    opt.min = Some(min);
                    if opt.max.is_none() {
                        opt.max = max;
                    }
                }
            }
            if opt.bg.is_none() || opt.fg.is_none() {
                if let Some((bg, fg)) = canonical_tone(&opt.value) {
                    if opt.bg.is_none() {
                        opt.bg = Some(bg.to_string());
                    }
                    if opt.fg.is_none() {
                        opt.fg = Some(fg.to_string());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opt(value: &str) -> FilterOption {
        FilterOption {
            label: value.into(),
            value: value.into(),
            image_url: None,
            min: None,
            max: None,
            bg: None,
            fg: None,
        }
    }

    #[test]
    fn enrich_fills_canonical_metadata() {
        let mut cats = vec![
            FilterCategory {
                category: "product_type".into(),
                title: None,
                param: None,
                control: None,
                options: vec![opt("dry")],
            },
            FilterCategory {
                category: "price".into(),
                title: None,
                param: None,
                control: None,
                options: vec![opt("lt-50k"), opt("custom")],
            },
            FilterCategory {
                category: "brand".into(),
                title: None,
                param: Some("brand".into()),
                control: Some("tiles".into()),
                options: vec![opt("Royal Canin")],
            },
        ];
        enrich_filters(&mut cats);
        assert_eq!(cats[0].param.as_deref(), Some("type"));
        assert_eq!(cats[0].control.as_deref(), Some("multi"));
        assert_eq!(cats[0].options[0].bg.as_deref(), Some("#E8F0FE"));
        assert_eq!(cats[1].param.as_deref(), Some("price"));
        assert_eq!(cats[1].control.as_deref(), Some("single"));
        assert_eq!(cats[1].options[0].min, Some(0.0));
        assert_eq!(cats[1].options[0].max, Some(50_000.0));
        assert_eq!(cats[1].options[1].min, None);
    }

    #[test]
    fn enrich_keeps_explicit_values() {
        let mut cats = vec![FilterCategory {
            category: "price".into(),
            title: None,
            param: Some("gia".into()),
            control: Some("multi".into()),
            options: vec![FilterOption {
                min: Some(1.0),
                max: Some(2.0),
                bg: Some("#000000".into()),
                fg: Some("#FFFFFF".into()),
                ..opt("lt-50k")
            }],
        }];
        enrich_filters(&mut cats);
        assert_eq!(cats[0].param.as_deref(), Some("gia"));
        assert_eq!(cats[0].options[0].min, Some(1.0));
        assert_eq!(cats[0].options[0].bg.as_deref(), Some("#000000"));
    }
}
