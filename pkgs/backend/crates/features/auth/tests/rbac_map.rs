use auth::rbac::AdminRbac;
use auth::AuthError;
use std::collections::{BTreeMap, BTreeSet};

fn closure(entries: &[(&str, &[&str])]) -> BTreeMap<String, BTreeSet<String>> {
    entries
        .iter()
        .map(|(role, perms)| {
            (
                (*role).to_string(),
                perms.iter().map(|p| (*p).to_string()).collect(),
            )
        })
        .collect()
}

#[test]
fn child_role_permissions_are_independent_of_parent_row() {
    // `admin` already carries the inherited permissions computed by the
    // store, so mapping must not walk parents again.
    let rbac = AdminRbac::new(closure(&[
        ("staff", &["tenant:read"]),
        ("admin", &["tenant:read", "rbac:manage"]),
    ]));

    let staff = rbac
        .map_roles_to_permissions(&["staff".into()])
        .expect("staff exists");
    assert!(staff.contains("tenant:read"));
    assert!(!staff.contains("rbac:manage"));

    let admin = rbac
        .map_roles_to_permissions(&["admin".into()])
        .expect("admin exists");
    assert!(admin.contains("tenant:read"));
    assert!(admin.contains("rbac:manage"));
}

#[test]
fn unknown_role_falls_back_to_star() {
    let rbac = AdminRbac::new(closure(&[("*", &["page:read"])]));

    let perms = rbac
        .map_roles_to_permissions(&["unknown".into()])
        .expect("fallback to *");
    assert_eq!(perms.len(), 1);
    assert!(perms.contains("page:read"));
}

#[test]
fn no_match_without_star_is_rejected() {
    let rbac = AdminRbac::new(closure(&[("staff", &["tenant:read"])]));

    let err = rbac
        .map_roles_to_permissions(&["nobody".into()])
        .expect_err("no matching role");
    assert!(matches!(err, AuthError::NoMatchingRole));
}

#[test]
fn multiple_roles_union_permissions() {
    let rbac = AdminRbac::new(closure(&[("a", &["perm:a"]), ("b", &["perm:b"])]));

    let perms = rbac
        .map_roles_to_permissions(&["a".into(), "b".into()])
        .expect("both roles exist");
    assert!(perms.contains("perm:a"));
    assert!(perms.contains("perm:b"));
}

#[test]
fn known_roles_lists_closure_keys() {
    let rbac = AdminRbac::new(closure(&[("a", &["perm:a"]), ("b", &[])]));
    let mut roles = rbac.known_roles();
    roles.sort_unstable();
    assert_eq!(roles, vec!["a", "b"]);
}