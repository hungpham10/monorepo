//! API versioning (`docs/architecture.md §4`, `docs/07 §5`).
//!
//! Every API path is `/api/<scope>/<version>/<feature>`: `scope` is a
//! tenant slug or a reserved scope (`admin`, `staff`), `version` is
//! major-only (`v1`, `v2`, …). A version bumps only on a breaking change;
//! additive changes (new route, new optional field) stay in the current
//! version.
//!
//! The version is a compile-time constant on purpose — an env override
//! would let backend, nginx and the Astro image drift apart during a
//! rolling deploy. To serve `v2`, add a `v2` module and extend
//! [`SUPPORTED_VERSIONS`]; the `v1` module keeps serving untouched.

/// The current (and only) tenant API version.
pub const V1: &str = "v1";

/// All served tenant API versions, newest first.
pub const SUPPORTED_VERSIONS: &[&str] = &[V1];

/// `/api/<slug>/<version>/<feature>` for one tenant route.
pub fn tenant_path(slug: &str, version: &str, feature: &str) -> String {
    format!("/api/{slug}/{version}/{feature}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_versions_are_well_formed() {
        assert!(!SUPPORTED_VERSIONS.is_empty());
        for v in SUPPORTED_VERSIONS {
            assert!(
                v.starts_with('v') && v[1..].chars().all(|c| c.is_ascii_digit()),
                "{v}"
            );
        }
        assert!(SUPPORTED_VERSIONS.contains(&V1));
    }

    #[test]
    fn tenant_path_shape() {
        assert_eq!(
            tenant_path("petverse", V1, "health"),
            "/api/petverse/v1/health"
        );
        assert_eq!(
            tenant_path("petverse", V1, "graphql"),
            "/api/petverse/v1/graphql"
        );
    }
}
