//! Filemap resolution for `/img/<src>` (`docs/06 §4`, `plans/dot-5-edge.md`
//! S3.1).
//!
//! Pure, no I/O: given the tenant filemap and a request path, return the S3
//! key to fetch — or `None` when there is no mapping. The route layer owns the
//! S3 call and the default image.

use bundle::FileRule;

/// A resolved key plus the rule it came from (for auditing/tests).
#[derive(Debug, Clone, PartialEq)]
pub struct ImageTarget {
    pub key: String,
    pub src: String,
}

/// Resolve `path` (the part after `/img/`) with the tenant filemap.
///
/// Rules:
/// - Longest matching `src` wins.
/// - The remainder must be non-empty and must not contain `..` or a backslash;
///   a leading `/` or `//` in the remainder would let the key escape `dest`.
/// - The built key must start with `dest` (defence in depth against a bad
///   bundle row).
pub fn resolve(files: &[FileRule], path: &str) -> Option<ImageTarget> {
    let path = path.trim_start_matches('/');
    if path.is_empty() {
        return None;
    }
    // Reject traversal and percent-encoded separators before any prefix match.
    if path.split('/').any(|seg| seg == ".." || seg == ".") {
        return None;
    }
    // Percent-encoded separators/dots must not be decoded later by a proxy:
    // treat them as traversal here and refuse the whole request.
    let lower = path.to_ascii_lowercase();
    if path.contains('\\')
        || path.contains('\0')
        || lower.contains("%2e")
        || lower.contains("%2f")
        || lower.contains("%5c")
    {
        return None;
    }

    // Longest `src` first, as docs/06 §4 step 1. The caller passes the path
    // after `/img/`, so rules are matched without their leading slash.
    let mut best: Option<&FileRule> = None;
    for rule in files {
        let prefix = rule.src.trim_start_matches('/');
        if path.starts_with(prefix)
            && best.is_none_or(|b| prefix.len() > b.src.trim_start_matches('/').len())
        {
            best = Some(rule);
        }
    }
    let rule = best?;
    let src = rule.src.clone();
    let dest = rule.dest.clone();

    let prefix = src.trim_start_matches('/');
    let rest = &path[prefix.len()..];
    if rest.is_empty() || rest.starts_with('/') {
        return None;
    }
    let key = format!("{dest}{rest}");
    if !key.starts_with(dest.as_str()) {
        return None;
    }
    Some(ImageTarget { key, src })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(src: &str, dest: &str) -> FileRule {
        FileRule {
            src: src.to_string(),
            dest: dest.to_string(),
            required_roles: vec![],
        }
    }

    fn files() -> Vec<FileRule> {
        vec![
            rule("/products/", "petverse/catalog/"),
            rule("/chips/", "petverse/chips/"),
        ]
    }

    #[test]
    fn maps_with_longest_prefix() {
        let files = files();
        let t = resolve(&files, "products/a.webp").unwrap();
        assert_eq!(t.key, "petverse/catalog/a.webp");
        assert_eq!(t.src, "/products/");

        let t = resolve(&files, "chips/x.png").unwrap();
        assert_eq!(t.key, "petverse/chips/x.png");
    }

    #[test]
    fn no_mapping_is_none() {
        assert!(resolve(&files(), "other/a.webp").is_none());
        assert!(resolve(&files(), "").is_none());
        assert!(resolve(&files(), "/").is_none());
    }

    #[test]
    fn rejects_traversal() {
        let files = files();
        assert!(resolve(&files, "products/../../secret.key").is_none());
        assert!(resolve(&files, "products/%2e%2e/secret").is_none());
        assert!(resolve(&files, "products/..%2fsecret").is_none());
        assert!(resolve(&files, "products\\..\\secret").is_none());
        assert!(resolve(&files, "/products/a.webp").is_some());
    }

    #[test]
    fn rejects_empty_segment_after_prefix() {
        // "products//a.webp" would resolve the remainder starting with "/",
        // which is not a valid continuation of the prefix — refuse it rather
        // than let the key contain a doubled slash.
        assert!(resolve(&files(), "products//a.webp").is_none());
    }

    #[test]
    fn accepts_nested_paths() {
        let t = resolve(&files(), "products/cat/dog/a.webp").unwrap();
        assert_eq!(t.key, "petverse/catalog/cat/dog/a.webp");
    }
}
