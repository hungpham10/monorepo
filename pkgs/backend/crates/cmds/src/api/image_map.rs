//! Filemap resolution for `/img/<src>` (`docs/06 §4`, `plans/dot-5-edge.md`
//! S3.1).
//!
//! Pure, no I/O: given the tenant filemap and a request path, return the
//! object key to fetch or the external redirect URL — or `None` when there is
//! no valid mapping. The route layer owns the S3 call and the default image.

use bundle::{FileMode, FileRule};

/// A resolved filemap target plus the rule it came from (for auditing/tests).
#[derive(Debug, Clone, PartialEq)]
pub enum ImageTarget {
    Object { key: String, src: String },
    Redirect { url: String, src: String },
}

/// Resolve `path` (the part after `/img/`) with the tenant filemap.
///
/// Rules:
/// - An exact `src` (no trailing `/`) wins over every prefix rule.
/// - Otherwise the longest matching prefix `src` wins.
/// - `mode = redirect` is only valid for an exact path; its `dest` is the URL.
/// - The remainder must be non-empty and must not contain `..` or a backslash;
///   a leading `/` or `//` in the remainder would let the key escape `dest`.
/// - The built key must start with `dest` (defence in depth against a bad
///   bundle row).
pub fn resolve(files: &[FileRule], path: &str) -> Option<ImageTarget> {
    let path = path.trim_start_matches('/');
    if path.is_empty() {
        return None;
    }
    // Reject traversal and percent-encoded separators before any match.
    if path.split('/').any(|seg| seg == ".." || seg == ".") {
        return None;
    }
    let lower = path.to_ascii_lowercase();
    if path.contains('\\')
        || path.contains('\0')
        || lower.contains("%2e")
        || lower.contains("%2f")
        || lower.contains("%5c")
    {
        return None;
    }

    // Exact rules first: they describe one concrete file and always win over a
    // prefix that happens to cover the same path.
    for rule in files {
        let src = rule.src.trim_start_matches('/');
        if src.is_empty() || src.ends_with('/') {
            continue;
        }
        if src != path {
            continue;
        }
        return match rule.mode {
            FileMode::S3 => {
                if rule.dest.is_empty() || rule.dest.starts_with('/') || rule.dest.contains("..") {
                    return None;
                }
                Some(ImageTarget::Object {
                    key: rule.dest.clone(),
                    src: rule.src.clone(),
                })
            }
            FileMode::Redirect => {
                if bundle::validate_redirect_url(&rule.dest).is_err() {
                    return None;
                }
                Some(ImageTarget::Redirect {
                    url: rule.dest.clone(),
                    src: rule.src.clone(),
                })
            }
        };
    }

    // Longest prefix `src` first, as docs/06 §4. Redirect rules are never
    // prefixes; ignore them defensively if a hand-edited bundle has one.
    let mut best: Option<&FileRule> = None;
    for rule in files {
        if rule.mode == FileMode::Redirect || !rule.src.ends_with('/') {
            continue;
        }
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
    if dest.is_empty() || dest.starts_with('/') || dest.contains("..") {
        return None;
    }

    let prefix = src.trim_start_matches('/');
    let rest = &path[prefix.len()..];
    if rest.is_empty() || rest.starts_with('/') {
        return None;
    }
    let key = format!("{dest}{rest}");
    if !key.starts_with(dest.as_str()) {
        return None;
    }
    Some(ImageTarget::Object { key, src })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(src: &str, dest: &str) -> FileRule {
        FileRule {
            src: src.to_string(),
            dest: dest.to_string(),
            mode: FileMode::S3,
            required_roles: vec![],
        }
    }

    fn redirect(src: &str, url: &str) -> FileRule {
        FileRule {
            src: src.to_string(),
            dest: url.to_string(),
            mode: FileMode::Redirect,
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
        match t {
            ImageTarget::Object { key, src } => {
                assert_eq!(key, "petverse/catalog/a.webp");
                assert_eq!(src, "/products/");
            }
            other => panic!("expected object, got {other:?}"),
        }

        let t = resolve(&files, "chips/x.png").unwrap();
        match t {
            ImageTarget::Object { key, .. } => assert_eq!(key, "petverse/chips/x.png"),
            other => panic!("expected object, got {other:?}"),
        }
    }

    #[test]
    fn exact_s3_uses_full_key_and_beats_prefix() {
        let files = vec![
            rule("/products/", "petverse/catalog/"),
            rule("/products/featured.webp", "other/featured-v2.webp"),
        ];
        match resolve(&files, "products/featured.webp").unwrap() {
            ImageTarget::Object { key, src } => {
                assert_eq!(key, "other/featured-v2.webp");
                assert_eq!(src, "/products/featured.webp");
            }
            other => panic!("expected object, got {other:?}"),
        }
    }

    #[test]
    fn redirect_exact_returns_url() {
        let files = vec![
            rule("/products/", "petverse/catalog/"),
            redirect("/products/promo.webp", "https://cdn.example.com/promo.webp"),
        ];
        match resolve(&files, "products/promo.webp").unwrap() {
            ImageTarget::Redirect { url, src } => {
                assert_eq!(url, "https://cdn.example.com/promo.webp");
                assert_eq!(src, "/products/promo.webp");
            }
            other => panic!("expected redirect, got {other:?}"),
        }
    }

    #[test]
    fn unsafe_redirect_url_is_ignored() {
        let files = vec![
            rule("/products/", "petverse/catalog/"),
            redirect("/products/promo.webp", "http://127.0.0.1/secret"),
            redirect("/products/file.pem", "file:///etc/passwd"),
        ];
        assert!(resolve(&files, "products/other.webp").is_some());
        assert!(resolve(&files, "products/promo.webp").is_none());
        assert!(resolve(&files, "products/file.pem").is_none());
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
        assert!(resolve(&files(), "products//a.webp").is_none());
    }

    #[test]
    fn accepts_nested_paths() {
        let t = resolve(&files(), "products/cat/dog/a.webp").unwrap();
        match t {
            ImageTarget::Object { key, .. } => {
                assert_eq!(key, "petverse/catalog/cat/dog/a.webp")
            }
            other => panic!("expected object, got {other:?}"),
        }
    }
}
