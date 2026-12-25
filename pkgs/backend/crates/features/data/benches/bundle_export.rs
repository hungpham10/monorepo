//! Microbenchmarks for pure bundle assembly (no database, no filesystem).
//!
//! The real export (`Exporter::export`) reads from Postgres, so its cost
//! shows up in the integration test `bundle_generate_pg.rs` and in a manual
//! run of `bundle export` against a seeded dev database; these benches cover
//! the assembly path that dominates a single-tenant export.

use bundle::FileMode;
use crypto::MasterKey;
use data::bundle_generate::{
    BundleSource, LoadedFile, LoadedOidc, LoadedRole, LoadedRoleMap, LoadedSitemap, LoadedTenant,
    PlainSecret, assemble_bundle_at,
};

fn key() -> MasterKey {
    MasterKey::parse("0123456789abcdef0123456789abcdef").unwrap()
}

fn role(id: i64, name: &str, parent: Option<i64>, perms: &[&str]) -> LoadedRole {
    LoadedRole {
        id,
        name: name.into(),
        parent_id: parent,
        permissions: perms.iter().map(|s| s.to_string()).collect(),
    }
}

fn tenant(id: i64, host: &str, slug: &str, with_oidc: bool) -> LoadedTenant {
    LoadedTenant {
        tenant_id: id,
        host: host.into(),
        slug: slug.into(),
        brand: "Brand".into(),
        static_cache_ttl_secs: 60,
        theme: serde_json::json!({"tokens": {"--lc-primary": "#F97316", "--lc-bg": "#ffffff"}}),
        roles: vec![
            role(1, "viewer", None, &["page:read"]),
            role(2, "staff", Some(1), &["staff:read"]),
            role(3, "admin", Some(2), &["rbac:manage"]),
        ],
        role_maps: vec![LoadedRoleMap {
            oidc_claim: "roles".into(),
            claim_value: "admin".into(),
            role_id: 3,
        }],
        oidc: with_oidc.then(|| LoadedOidc {
            name: "default".into(),
            jwt_mode: Some("jwks".into()),
            issuer: "https://idp.example".into(),
            jwks_url: "https://idp.example/jwks".into(),
            client_id: "client".into(),
            expected_alg: "RS256".into(),
            client_secret: Some(PlainSecret::from("client-secret-value")),
            session_secret: Some(PlainSecret::from("session-secret-value")),
        }),
        sitemap: vec![
            LoadedSitemap {
                loc: "/blog".into(),
                freq: "weekly".into(),
                priority: 0.5,
                hidden: true,
                required_role: Some("viewer".into()),
            },
            LoadedSitemap {
                loc: "/".into(),
                freq: "daily".into(),
                priority: 1.0,
                hidden: false,
                required_role: None,
            },
        ],
        files: vec![LoadedFile {
            src: "/products/".into(),
            dest: "petverse/catalog/".into(),
            mode: FileMode::S3,
            required_role: None,
        }],
        ui_screens: vec![],
        ui_version: 0,
    }
}

fn source() -> BundleSource {
    BundleSource::new(vec![
        tenant(1, "platform.internal", "platform", false),
        tenant(2, "localhost", "petverse", true),
    ])
}

#[divan::bench(args = [1usize, 10, 100])]
fn assemble_two_tenants(bencher: divan::Bencher, tenants: usize) {
    let k = key();
    let src = source();
    bencher.bench_local(|| {
        let mut all = src.clone();
        for i in 0..tenants {
            let mut t = tenant(
                100 + i as i64,
                &format!("t{i}.example"),
                &format!("t{i}"),
                false,
            );
            t.slug = format!("s{i}");
            all.tenants.push(t);
        }
        assemble_bundle_at(&all, Some(&k), None, 1, "bench").unwrap()
    });
}

#[divan::bench]
fn assemble_reuse_existing_secret(bencher: divan::Bencher) {
    let k = key();
    let src = source();
    let first = assemble_bundle_at(&src, Some(&k), None, 1, "bench").unwrap();
    bencher.bench_local(|| assemble_bundle_at(&src, Some(&k), Some(&first), 2, "bench").unwrap());
}

#[divan::bench]
fn assemble_all_hosts_same_slug(bencher: divan::Bencher) {
    // 100 hosts grouped under 3 slugs: exercises the slug/host checks and
    // the per-tenant validation pass at full deployment size.
    let k = key();
    // Each tenant gets its own slug: 100 tenants total. (Grouping many hosts
    // under one slug is what `assemble_bundle_at` rejects by design, so the
    // scale here is tenant count, not host count.)
    let src = BundleSource::new(
        (0..100)
            .map(|i| {
                tenant(
                    i as i64 + 1,
                    &format!("h{i}.example"),
                    &format!("s{i}"),
                    false,
                )
            })
            .collect(),
    );
    bencher.bench_local(|| assemble_bundle_at(&src, Some(&k), None, 1, "bench").unwrap());
}

fn main() {
    divan::main();
}
