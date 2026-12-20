//! Fixture-driven bundle tests. `fixtures/bundle.json` is the exact file
//! 1E.3 (TypeScript loader) consumes, so Rust and TS round-trip one shape.

use std::path::PathBuf;

use bundle::{Bundle, RuleMode, normalize_host, validate};

fn load_fixture() -> Bundle {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/bundle.json");
    let text = std::fs::read_to_string(&path).expect("fixture readable");
    serde_json::from_str(&text).expect("fixture parses")
}

fn fields(bundle: &Bundle) -> Vec<String> {
    validate(bundle)
        .err()
        .unwrap_or_default()
        .into_iter()
        .map(|e| e.field)
        .collect()
}

#[test]
fn fixture_parses_and_validates() {
    let bundle = load_fixture();
    assert_eq!(bundle.version, 3);
    assert_eq!(bundle.tenants["petverse"].brand, "Lazy Cat Petverse");
    validate(&bundle).expect("fixture must be valid");
}

#[test]
fn zero_version_is_rejected() {
    let mut bundle = load_fixture();
    bundle.version = 0;
    assert!(fields(&bundle).contains(&"version".to_string()));
}

#[test]
fn unnormalized_and_unknown_hosts_are_rejected() {
    let mut bundle = load_fixture();
    bundle.hosts.insert("PETVERSE.VN".into(), "petverse".into());
    bundle.hosts.insert("ghost.vn".into(), "nope".into());
    let f = fields(&bundle);
    assert!(f.contains(&"hosts".to_string()), "{f:?}");
}

#[test]
fn duplicate_normalized_host_is_rejected() {
    let mut bundle = load_fixture();
    // BTreeMap keys differ raw ("Petverse.vn" vs "petverse.vn") but collide
    // after normalization.
    bundle.hosts.insert("Petverse.vn".into(), "petverse".into());
    let f = fields(&bundle);
    assert!(f.contains(&"hosts".to_string()), "{f:?}");
}

#[test]
fn reserved_and_invalid_slugs_are_rejected() {
    let mut bundle = load_fixture();
    let mut tenant = bundle.tenants.get("petverse").unwrap().clone();
    bundle.tenants.remove("petverse");
    bundle.tenants.insert("admin".into(), tenant.clone());
    let f = fields(&bundle);
    assert!(f.contains(&"tenants".to_string()), "{f:?}");

    tenant.tenant_id = 0;
    bundle.tenants.insert("petverse".into(), tenant);
    let f = fields(&bundle);
    assert!(f.contains(&"tenant_id".to_string()), "{f:?}");
}

#[test]
fn protected_rule_without_roles_is_rejected() {
    let mut bundle = load_fixture();
    bundle.tenants.get_mut("petverse").unwrap().rules[0]
        .required_roles
        .clear();
    let f = fields(&bundle);
    assert!(f.contains(&"rules".to_string()), "{f:?}");
}

#[test]
fn bad_filemap_src_is_rejected() {
    let mut bundle = load_fixture();
    bundle.tenants.get_mut("petverse").unwrap().files[0].src = "products".into();
    let f = fields(&bundle);
    assert!(f.contains(&"files".to_string()), "{f:?}");
}

#[test]
fn role_closure_gaps_cycles_and_unknown_roles_are_rejected() {
    // Missing entry.
    let mut bundle = load_fixture();
    bundle
        .tenants
        .get_mut("petverse")
        .unwrap()
        .role_closure
        .remove("staff");
    assert!(fields(&bundle).contains(&"role_closure".to_string()));

    // Unknown member.
    let mut bundle = load_fixture();
    bundle
        .tenants
        .get_mut("petverse")
        .unwrap()
        .role_closure
        .get_mut("staff")
        .unwrap()
        .push("ghost".into());
    assert!(fields(&bundle).contains(&"role_closure".to_string()));

    // Cycle: staff <-> viewer (other than self edges).
    let mut bundle = load_fixture();
    let t = bundle.tenants.get_mut("petverse").unwrap();
    t.role_closure
        .insert("viewer".into(), vec!["viewer".into(), "staff".into()]);
    assert!(fields(&bundle).contains(&"role_closure".to_string()));
}

#[test]
fn normalize_host_is_shared_with_frontend_contract() {
    assert_eq!(normalize_host("Petverse.VN:443."), "petverse.vn");
    assert_eq!(normalize_host("petverse.vn"), "petverse.vn");
}

#[test]
fn rule_modes_round_trip() {
    // Ensure the lowercase wire values stay stable for the TS mirror.
    let bundle = load_fixture();
    let tenant = &bundle.tenants["petverse"];
    assert_eq!(tenant.rules[0].mode, RuleMode::Protected);
    assert_eq!(tenant.rules[1].mode, RuleMode::Public);
    let json = serde_json::to_string(&tenant.rules[0]).unwrap();
    assert!(json.contains("\"protected\""), "{json}");
}
