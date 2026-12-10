//! Bundle structural validation and host normalization.
//!
//! `validate` collects every problem instead of failing on the first one, so
//! an exporter bug report lists all broken invariants at once.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::bundle::{Bundle, RuleMode};

/// One validation problem. Never panics; the exporter/loader decides policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleError {
    pub field: String,
    pub message: String,
}

impl std::fmt::Display for BundleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.field, self.message)
    }
}

impl std::error::Error for BundleError {}

fn err(field: &str, message: impl Into<String>) -> BundleError {
    BundleError {
        field: field.into(),
        message: message.into(),
    }
}

/// Lowercase, drop any `:port`, drop a trailing dot.
/// `Petverse.VN:443.` → `petverse.vn`.
pub fn normalize_host(input: &str) -> String {
    let host = input.split(':').next().unwrap_or(input);
    host.trim_end_matches('.').to_ascii_lowercase()
}

/// Slugs that may not be tenant identifiers (reserved paths). `platform` is
/// deliberately absent: the platform tenant uses slug `platform`.
const RESERVED_SLUGS: &[&str] = &["admin", "webhook", "healthz", "metrics", "s", "img", "api"];

fn slug_error(slug: &str) -> Option<String> {
    if slug.is_empty() || slug.len() > 63 {
        return Some(format!("slug \"{slug}\" must be 1..=63 characters"));
    }
    if slug.starts_with('-') || slug.ends_with('-') {
        return Some(format!("slug \"{slug}\" must not start or end with '-'"));
    }
    if !slug
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Some(format!("slug \"{slug}\" must match ^[a-z0-9-]+$"));
    }
    if RESERVED_SLUGS.contains(&slug) {
        return Some(format!("slug \"{slug}\" is reserved"));
    }
    None
}

/// Validate a bundle against the `docs/06` invariants.
pub fn validate(bundle: &Bundle) -> Result<(), Vec<BundleError>> {
    let mut errors: Vec<BundleError> = Vec::new();

    if bundle.version == 0 {
        errors.push(err("version", "version must be > 0"));
    }

    // Hosts: normalized, unique after normalization, pointing at tenants.
    let mut seen_hosts: HashMap<String, String> = HashMap::new();
    for (host, slug) in &bundle.hosts {
        let normalized = normalize_host(host);
        if normalized != *host {
            errors.push(err(
                "hosts",
                format!("host \"{host}\" is not normalized (expected \"{normalized}\")"),
            ));
        }
        if let Some(prev) = seen_hosts.insert(normalized.clone(), host.clone()) {
            errors.push(err(
                "hosts",
                format!("hosts \"{prev}\" and \"{host}\" collide after normalization (\"{normalized}\")"),
            ));
        }
        if !bundle.tenants.contains_key(slug) {
            errors.push(err(
                "hosts",
                format!("host \"{host}\" points to unknown slug \"{slug}\""),
            ));
        }
    }

    // Tenants: slug shape, tenant_id > 0 and unique.
    let mut seen_ids: HashMap<i64, String> = HashMap::new();
    for (slug, tenant) in &bundle.tenants {
        if let Some(message) = slug_error(slug) {
            errors.push(err("tenants", message));
        }
        if tenant.tenant_id <= 0 {
            errors.push(err(
                "tenant_id",
                format!("tenant \"{slug}\" tenant_id must be > 0, got {}", tenant.tenant_id),
            ));
        } else if let Some(prev) = seen_ids.insert(tenant.tenant_id, slug.clone()) {
            errors.push(err(
                "tenant_id",
                format!("tenant_id {} used by both \"{prev}\" and \"{slug}\"", tenant.tenant_id),
            ));
        }

        for file in &tenant.files {
            if !file.src.starts_with('/') || !file.src.ends_with('/') {
                errors.push(err(
                    "files",
                    format!("tenant \"{slug}\" files[].src \"{}\" must start and end with '/'", file.src),
                ));
            }
        }

        for rule in &tenant.rules {
            if !rule.prefix.starts_with('/') {
                errors.push(err(
                    "rules",
                    format!("tenant \"{slug}\" rule prefix \"{}\" must start with '/'", rule.prefix),
                ));
            }
            if rule.mode == RuleMode::Protected && rule.required_roles.is_empty() {
                errors.push(err(
                    "rules",
                    format!(
                        "tenant \"{slug}\" protected rule \"{}\" needs required_roles",
                        rule.prefix
                    ),
                ));
            }
        }

        validate_role_closure(slug, &tenant.roles, &tenant.role_closure, &mut errors);
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn validate_role_closure(
    slug: &str,
    roles: &BTreeMap<String, crate::bundle::Role>,
    closure: &BTreeMap<String, Vec<String>>,
    errors: &mut Vec<BundleError>,
) {
    // Every role needs a closure entry; closure may only name known roles.
    for role in roles.keys() {
        if !closure.contains_key(role) {
            errors.push(err(
                "role_closure",
                format!("tenant \"{slug}\" role \"{role}\" has no role_closure entry"),
            ));
        }
    }
    for (role, members) in closure {
        for member in members {
            if !roles.contains_key(member) {
                errors.push(err(
                    "role_closure",
                    format!("tenant \"{slug}\" role \"{role}\" closure references unknown role \"{member}\""),
                ));
            }
        }
    }

    // Cycle + depth over the closure graph (self-edges ignored: a role
    // always contains itself).
    fn dfs(
        role: &str,
        closure: &BTreeMap<String, Vec<String>>,
        state: &mut HashMap<String, u8>, // 0=unvisited(absent) 1=visiting 2=done
        depth: usize,
        slug: &str,
        errors: &mut Vec<BundleError>,
    ) -> usize {
        match state.get(role).copied().unwrap_or(0) {
            1 => {
                errors.push(err(
                    "role_closure",
                    format!("tenant \"{slug}\" role_closure has a cycle through \"{role}\""),
                ));
                return depth;
            }
            2 => return depth,
            _ => {}
        }
        state.insert(role.to_string(), 1);
        let mut max_depth = depth;
        if let Some(members) = closure.get(role) {
            for member in members {
                if member == role {
                    continue;
                }
                let d = dfs(member, closure, state, depth + 1, slug, errors);
                max_depth = max_depth.max(d);
            }
        }
        state.insert(role.to_string(), 2);
        max_depth
    }

    let mut state: HashMap<String, u8> = HashMap::new();
    let mut reported: HashSet<String> = HashSet::new();
    for role in roles.keys() {
        if reported.contains(role) {
            continue;
        }
        let errors_before = errors.len();
        let max_depth = dfs(role, closure, &mut state, 0, slug, errors);
        if max_depth > 8 {
            errors.push(err(
                "role_closure",
                format!("tenant \"{slug}\" role \"{role}\" closure depth {max_depth} exceeds 8"),
            ));
        }
        // Mark every visited role in this component as reported so the
        // outer loop does not re-walk it.
        for name in state.keys() {
            reported.insert(name.clone());
        }
        let _ = errors_before;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_host_cases() {
        assert_eq!(normalize_host("Petverse.VN:443."), "petverse.vn");
        assert_eq!(normalize_host("petverse.vn"), "petverse.vn");
        assert_eq!(normalize_host("LOCALHOST:4321"), "localhost");
        assert_eq!(normalize_host("example.com."), "example.com");
    }
}
