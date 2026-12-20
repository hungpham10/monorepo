//! Prefix-rule matching (`docs/06 §3`).

use crate::bundle::{Rule, RuleMode};

/// Normalize a request path: collapse repeated `/`, strip a trailing slash
/// except for the root `/`. Case is kept.
pub fn normalize_path(path: &str) -> String {
    let mut segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if segments.is_empty() {
        return "/".into();
    }
    let last = segments.pop().expect("non-empty checked");
    segments.push(last);
    format!("/{}", segments.join("/"))
}

fn normalized_prefix(prefix: &str) -> String {
    let trimmed = prefix.trim_end_matches('/');
    if trimmed.is_empty() {
        "/".into()
    } else {
        trimmed.to_string()
    }
}

/// Resolve the winning rule for `path`: longest matching prefix wins, ties
/// go to `Protected` (fail closed). No match → `None` (public).
pub fn resolve_rule<'a>(rules: &'a [Rule], path: &str) -> Option<&'a Rule> {
    let path = normalize_path(path);
    let mut best: Option<(&Rule, usize)> = None;

    for rule in rules {
        let prefix = normalized_prefix(&rule.prefix);
        let matches = if prefix == "/" {
            path.starts_with('/')
        } else {
            path == prefix || path.starts_with(&format!("{prefix}/"))
        };
        if !matches {
            continue;
        }
        let len = prefix.len();
        match best {
            None => best = Some((rule, len)),
            Some((current, current_len)) => {
                if len > current_len
                    || (len == current_len
                        && current.mode == RuleMode::Public
                        && rule.mode == RuleMode::Protected)
                {
                    best = Some((rule, len));
                }
            }
        }
    }

    best.map(|(rule, _)| rule)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(prefix: &str, mode: RuleMode) -> Rule {
        Rule {
            prefix: prefix.into(),
            mode,
            required_roles: vec![],
        }
    }

    #[test]
    fn longest_prefix_wins() {
        let rules = vec![
            rule("/blog", RuleMode::Protected),
            rule("/blog/public", RuleMode::Public),
        ];
        assert_eq!(
            resolve_rule(&rules, "/blog").unwrap().mode,
            RuleMode::Protected
        );
        assert_eq!(
            resolve_rule(&rules, "/blog/").unwrap().mode,
            RuleMode::Protected
        );
        assert_eq!(
            resolve_rule(&rules, "/blog/a").unwrap().mode,
            RuleMode::Protected
        );
        assert_eq!(
            resolve_rule(&rules, "/blog/public").unwrap().mode,
            RuleMode::Public
        );
        assert_eq!(
            resolve_rule(&rules, "/blog/public/x").unwrap().mode,
            RuleMode::Public
        );
        assert!(resolve_rule(&rules, "/other").is_none());
    }

    #[test]
    fn protected_wins_ties_and_slashes_collapse() {
        let rules = vec![
            rule("/staff", RuleMode::Public),
            rule("/staff", RuleMode::Protected),
        ];
        assert_eq!(
            resolve_rule(&rules, "//staff//x").unwrap().mode,
            RuleMode::Protected
        );
    }

    #[test]
    fn trailing_slash_prefix_and_root() {
        let rules = vec![rule("/products/", RuleMode::Protected)];
        assert!(resolve_rule(&rules, "/products/x").is_some());
        assert!(resolve_rule(&rules, "/products").is_some());
        assert!(resolve_rule(&rules, "/product").is_none());

        let root = vec![rule("/", RuleMode::Public)];
        assert!(resolve_rule(&root, "/anything").is_some());
    }

    #[test]
    fn normalize_path_cases() {
        assert_eq!(normalize_path("/a//b/"), "/a/b");
        assert_eq!(normalize_path("/"), "/");
        assert_eq!(normalize_path(""), "/");
    }
}
