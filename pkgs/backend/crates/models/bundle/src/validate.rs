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
                format!(
                    "hosts \"{prev}\" and \"{host}\" collide after normalization (\"{normalized}\")"
                ),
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
                format!(
                    "tenant \"{slug}\" tenant_id must be > 0, got {}",
                    tenant.tenant_id
                ),
            ));
        } else if let Some(prev) = seen_ids.insert(tenant.tenant_id, slug.clone()) {
            errors.push(err(
                "tenant_id",
                format!(
                    "tenant_id {} used by both \"{prev}\" and \"{slug}\"",
                    tenant.tenant_id
                ),
            ));
        }

        for file in &tenant.files {
            if !file.src.starts_with('/') || !file.src.ends_with('/') {
                errors.push(err(
                    "files",
                    format!(
                        "tenant \"{slug}\" files[].src \"{}\" must start and end with '/'",
                        file.src
                    ),
                ));
            }
        }

        for rule in &tenant.rules {
            if !rule.prefix.starts_with('/') {
                errors.push(err(
                    "rules",
                    format!(
                        "tenant \"{slug}\" rule prefix \"{}\" must start with '/'",
                        rule.prefix
                    ),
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

        if let Some(ui) = &tenant.ui {
            validate_ui(slug, ui, &mut errors);
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Validate one tenant's UI document (`docs/10 §2`, `§6`). Collects all
/// errors; called from [`validate`] and directly by the exporter/admin.
pub fn validate_ui_doc(ui: &crate::ui::UiDoc, errors: &mut Vec<BundleError>) {
    validate_ui("", ui, errors);
}

/// Validate a UI document for tenant `slug`.
pub fn validate_ui(slug: &str, ui: &crate::ui::UiDoc, errors: &mut Vec<BundleError>) {
    use crate::ui::registry;

    let ctx = if slug.is_empty() {
        "ui".to_string()
    } else {
        format!("ui (tenant \"{slug}\")")
    };

    if ui.screens.is_empty() {
        errors.push(err(
            "ui",
            format!("{ctx}: screens must be non-empty when ui is present"),
        ));
        return;
    }

    for (key, screen) in &ui.screens {
        if key != &screen.id {
            errors.push(err(
                "ui",
                format!(
                    "{ctx}: screens key \"{key}\" must equal screen.id \"{}\"",
                    screen.id
                ),
            ));
        }
        if !screen.route.starts_with('/') {
            errors.push(err(
                "ui",
                format!(
                    "{ctx}: screen \"{}\" route \"{}\" must start with '/'",
                    screen.id, screen.route
                ),
            ));
        }
        for (tk, tv) in &screen.tokens {
            if !registry::is_valid_token_key(tk) {
                errors.push(err(
                    "ui.tokens",
                    format!(
                        "{ctx}: screen \"{}\" token key \"{tk}\" must match ^--(lc|pc)-[a-z0-9-]+$",
                        screen.id
                    ),
                ));
            }
            if !registry::is_valid_token_value(tv) {
                errors.push(err(
                    "ui.tokens",
                    format!(
                        "{ctx}: screen \"{}\" token \"{tk}\" value \"{tv}\" is not allowed",
                        screen.id
                    ),
                ));
            }
        }

        let mut seen_ids: HashSet<String> = HashSet::new();
        for section in &screen.sections {
            validate_section(
                slug,
                screen,
                section,
                1,
                &screen.data,
                &mut seen_ids,
                errors,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_section(
    slug: &str,
    screen: &crate::ui::Screen,
    section: &crate::ui::Section,
    depth: usize,
    screen_data: &[crate::ui::DataSource],
    seen_ids: &mut HashSet<String>,
    errors: &mut Vec<BundleError>,
) {
    use crate::ui::registry;

    if depth > 2 {
        errors.push(err(
            "ui.sections",
            format!(
                "tenant \"{slug}\" screen \"{}\" section \"{}\" exceeds nesting depth 2",
                screen.id, section.id
            ),
        ));
        return;
    }
    if !seen_ids.insert(section.id.clone()) {
        errors.push(err(
            "ui.sections",
            format!(
                "tenant \"{slug}\" screen \"{}\" duplicate section id \"{}\"",
                screen.id, section.id
            ),
        ));
    }

    let spec = match registry::spec(&section.component) {
        Some(s) => s,
        None => {
            errors.push(err(
                "ui.sections",
                format!(
                    "tenant \"{slug}\" screen \"{}\" section \"{}\" unknown component \"{}\"",
                    screen.id, section.id, section.component
                ),
            ));
            return;
        }
    };

    if let Err(m) = registry::validate_content(&section.component, &section.props.content) {
        errors.push(err(
            "ui.sections",
            format!(
                "tenant \"{slug}\" screen \"{}\" section \"{}\" content: {m}",
                screen.id, section.id
            ),
        ));
    }
    if let Err(m) = registry::validate_layout(&section.component, &section.props.layout) {
        errors.push(err(
            "ui.sections",
            format!(
                "tenant \"{slug}\" screen \"{}\" section \"{}\" layout: {m}",
                screen.id, section.id
            ),
        ));
    }

    if let Some(variant) = &section.props.style.variant
        && !spec.variants.contains(&variant.as_str())
    {
        {
            errors.push(err(
                "ui.sections",
                format!(
                    "tenant \"{slug}\" screen \"{}\" section \"{}\" variant \"{variant}\" not allowed for {} (allowed: {})",
                    screen.id,
                    section.id,
                    section.component,
                    spec.variants.join(", ")
                ),
            ));
        }
    }
    for (tk, tv) in &section.props.style.tokens {
        if !registry::is_valid_token_key(tk) {
            errors.push(err(
                "ui.tokens",
                format!(
                    "tenant \"{slug}\" screen \"{}\" section \"{}\" token key \"{tk}\" must match ^--(lc|pc)-[a-z0-9-]+$",
                    screen.id, section.id
                ),
            ));
        }
        if !registry::is_valid_token_value(tv) {
            errors.push(err(
                "ui.tokens",
                format!(
                    "tenant \"{slug}\" screen \"{}\" section \"{}\" token \"{tk}\" value \"{tv}\" is not allowed",
                    screen.id, section.id
                ),
            ));
        }
    }

    for (bkey, binding) in &section.bindings {
        if !spec.content_fields.contains(&bkey.as_str()) {
            errors.push(err(
                "ui.bindings",
                format!(
                    "tenant \"{slug}\" screen \"{}\" section \"{}\" binding key \"{bkey}\" is not a content field of {}",
                    screen.id, section.id, section.component
                ),
            ));
        }
        if !screen_data.contains(&binding.source) {
            errors.push(err(
                "ui.bindings",
                format!(
                    "tenant \"{slug}\" screen \"{}\" section \"{}\" binding \"{bkey}\" source \"{}\" not declared in screen.data",
                    screen.id,
                    section.id,
                    binding.source.as_str()
                ),
            ));
        }
    }

    for children in section.slots.values() {
        for child in children {
            validate_section(
                slug,
                screen,
                child,
                depth + 1,
                screen_data,
                seen_ids,
                errors,
            );
        }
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
