//! Feedback sink: appends one JSON line per submission to
//! `DATA_DIR/feedback/<slug>.jsonl`. The slug comes from the route module
//! capture (never from the request body/path), so a crafted request cannot
//! traverse outside `DATA_DIR/feedback/`.

pub mod input;

pub use input::FeedbackInput;

use std::io::Write;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum FeedbackError {
    #[error("invalid slug: {0}")]
    InvalidSlug(String),
    #[error("feedback io: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, FeedbackError>;

/// Defense in depth: module capture already guarantees a known slug, but the
/// slug becomes a filename, so validate it as a path component too.
fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 63
        && slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Append one feedback line for `slug` under `data_dir/feedback/`.
///
/// Never logs the message content — only slug + length.
pub fn append(data_dir: &Path, slug: &str, input: &FeedbackInput) -> Result<()> {
    if !valid_slug(slug) {
        return Err(FeedbackError::InvalidSlug(slug.to_string()));
    }

    let dir = data_dir.join("feedback");
    std::fs::create_dir_all(&dir)?;

    let line = serde_json::json!({
        "ts": chrono::Utc::now().to_rfc3339(),
        "slug": slug,
        "message": input.message,
        "product_name": input.product_name,
    });
    let mut text = serde_json::to_string(&line).map_err(|e| {
        FeedbackError::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    })?;
    text.push('\n');

    let path = dir.join(format!("{slug}.jsonl"));
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    file.write_all(text.as_bytes())?;

    log::info!("feedback appended slug={slug} len={}", input.message.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> FeedbackInput {
        FeedbackInput {
            message: "thức ăn tốt".to_string(),
            product_name: Some("Royal Canin".to_string()),
        }
    }

    #[test]
    fn appends_one_jsonl_line_per_submission() {
        let dir = tempfile::tempdir().expect("tempdir");
        append(dir.path(), "petverse", &sample()).expect("append");

        let text = std::fs::read_to_string(dir.path().join("feedback/petverse.jsonl"))
            .expect("read jsonl");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 1);
        let value: serde_json::Value = serde_json::from_str(lines[0]).expect("json line");
        assert_eq!(value["slug"], "petverse");
        assert_eq!(value["message"], "thức ăn tốt");
        assert_eq!(value["product_name"], "Royal Canin");
        assert!(value["ts"].is_string());

        append(dir.path(), "petverse", &sample()).expect("append 2");
        let text = std::fs::read_to_string(dir.path().join("feedback/petverse.jsonl"))
            .expect("read jsonl 2");
        assert_eq!(text.lines().count(), 2);
    }

    #[test]
    fn rejects_path_traversal_slugs() {
        let dir = tempfile::tempdir().expect("tempdir");
        for slug in ["../evil", "a/b", "..", "UPPER", ""] {
            assert!(
                matches!(
                    append(dir.path(), slug, &sample()),
                    Err(FeedbackError::InvalidSlug(_))
                ),
                "slug {slug:?} must be rejected"
            );
        }
        assert!(!dir.path().join("feedback").exists());
    }
}
