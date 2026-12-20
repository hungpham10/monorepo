use tenant::{
    TenantStore, host_slug, normalize_host, validate_host, validate_path_prefix, validate_slug,
};
// Keep `tenant::` paths pointing at the crate root (importing
// `entity::tenant` would shadow the crate name inside this test).
use crypto::MasterKey;
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter};
use std::env;
use std::sync::Arc;

async fn get_test_db() -> Option<DatabaseConnection> {
    let database_url = env::var("DATABASE_URL").ok()?;
    tenant::connect(&database_url).await.ok()
}

#[tokio::test]
async fn test_normalize_host() {
    assert_eq!(normalize_host("Example.VN:443."), "example.vn");
    assert_eq!(normalize_host("localhost:4321"), "localhost");
    assert_eq!(normalize_host("127.0.0.1"), "127.0.0.1");
    assert_eq!(normalize_host("Example.COM"), "example.com");
    assert_eq!(normalize_host("test."), "test");
    assert_eq!(normalize_host("HOST:8080"), "host");
}

#[tokio::test]
async fn test_validate_slug() {
    assert!(validate_slug("example").is_ok());
    assert!(validate_slug("example-verse-123").is_ok());
    assert!(validate_slug("Example").is_err());
    assert!(validate_slug("example_verse").is_err());
    assert!(validate_slug("admin").is_err());
    assert!(validate_slug("webhook").is_err());
    assert!(validate_slug("healthz").is_err());
    assert!(validate_slug("metrics").is_err());
    assert!(validate_slug("s").is_err());
    assert!(validate_slug("img").is_err());
    assert!(validate_slug("api").is_err());
    assert!(validate_slug("").is_err());
    assert!(validate_slug(&"a".repeat(64)).is_err());
}

#[tokio::test]
async fn test_validate_host() {
    assert!(validate_host("example.vn").is_ok());
    assert!(validate_host("localhost").is_ok());
    assert!(validate_host("Example.VN").is_err());
    assert!(validate_host("example.vn:443").is_err());
    assert!(validate_host("").is_err());
}

#[tokio::test]
async fn test_validate_path_prefix() {
    assert!(validate_path_prefix("/products/").is_ok());
    assert!(validate_path_prefix("/").is_err());
    assert!(validate_path_prefix("products/").is_err());
    assert!(validate_path_prefix("/products").is_err());
}

#[tokio::test]
#[ignore]
async fn test_tenant_crud() {
    let Some(db) = get_test_db().await else {
        eprintln!("DATABASE_URL not set, skipping integration test");
        return;
    };

    let store = TenantStore::new(db.clone());

    // Test ping
    store.ping().await.unwrap();

    // Test upsert tenant
    let host = "test.tenant.local";
    let model = store
        .upsert_tenant(host, 9999, "Test Brand".into(), serde_json::json!({}), true)
        .await
        .unwrap();
    assert_eq!(model.host, host);
    assert_eq!(model.id, 9999);
    assert_eq!(model.brand, "Test Brand");
    assert!(model.active);

    // Test tenant_by_host
    let found = store.tenant_by_host(host).await.unwrap().unwrap();
    assert_eq!(found.id, 9999);

    // Test list_tenants
    let tenants = store.list_tenants().await.unwrap();
    assert!(tenants.iter().any(|t| t.id == 9999));

    // Test tenant_id_by_host
    let id = store.tenant_id_by_host(host).await.unwrap().unwrap();
    assert_eq!(id, 9999);

    // Test upsert again (update)
    let updated = store
        .upsert_tenant(
            host,
            9999,
            "Updated Brand".into(),
            serde_json::json!({}),
            true,
        )
        .await
        .unwrap();
    assert_eq!(updated.brand, "Updated Brand");

    // Test host_slug
    let slugs = host_slug::Entity::find()
        .filter(host_slug::Column::Host.eq(host))
        .all(&db)
        .await
        .unwrap();
    assert_eq!(slugs.len(), 1);
    assert_eq!(slugs[0].slug, host);
}

#[tokio::test]
#[ignore]
async fn test_token_vault() {
    let Some(db) = get_test_db().await else {
        eprintln!("DATABASE_URL not set, skipping integration test");
        return;
    };

    let _store = TenantStore::new(db.clone());
    let master_key = MasterKey::parse("0123456789abcdef0123456789abcdef").unwrap();

    let tenant_id = 9999;
    let service = "test-service";
    let plaintext = b"secret-plaintext";

    // Put token - use token store
    let token_store = Arc::new(token::TokenStore::new(db.clone(), master_key, 60));
    token_store
        .put_service_token(tenant_id, service, plaintext)
        .await
        .unwrap();

    // Get token
    let decrypted = token_store
        .get_service_token(tenant_id, service)
        .await
        .unwrap();
    assert_eq!(decrypted, plaintext);

    // List services
    let services = token_store.list_service_tokens(tenant_id).await.unwrap();
    assert!(services.contains(&service.to_string()));

    // Delete token
    token_store
        .delete_service_token(tenant_id, service)
        .await
        .unwrap();
    let services = token_store.list_service_tokens(tenant_id).await.unwrap();
    assert!(!services.contains(&service.to_string()));
}

// NOTE: RBAC tests moved to auth crate - these methods were moved to AuthStore
// #[tokio::test]
// #[ignore]
// async fn test_rbac() {
//     let Some(db) = get_test_db().await else {
//         eprintln!("DATABASE_URL not set, skipping integration test");
//         return;
//     };
//
//     let store = TenantStore::new(db.clone());
//     let tenant_id = 9999;
//
//     // Create role
//     let role = store.upsert_role(
//         tenant_id,
//         "test_role".into(),
//         None,
//         serde_json::json!(["perm:read", "perm:write"]),
//     ).await.unwrap();
//     assert_eq!(role.name, "test_role");
//
//     // Create child role
//     let child_role = store.upsert_role(
//         tenant_id,
//         "child_role".into(),
//         Some(role.id),
//         serde_json::json!(["perm:child"]),
//     ).await.unwrap();
//     assert_eq!(child_role.parent_id, Some(role.id));
//
//     // Try to create cycle (should fail)
//     let cycle_result = store.upsert_role(
//         tenant_id,
//         "cycle_role".into(),
//         Some(child_role.id),
//         serde_json::json!([]),
//     ).await;
//     // This should be fine - child -> parent
//     assert!(cycle_result.is_ok());
//
//     // Try to set child as parent of parent (cycle)
//     let cycle_result2 = store.upsert_role(
//         tenant_id,
//         "test_role".into(),
//         Some(child_role.id),
//         serde_json::json!(["perm:read", "perm:write"]),
//     ).await;
//     assert!(cycle_result2.is_err());
//
//     // Test role closure
//     let closure = store.role_closure(tenant_id).await.unwrap();
//     assert!(closure.contains_key("test_role"));
//     assert!(closure.contains_key("child_role"));
//
//     // Test role map
//     let role_map = store.upsert_role_map(
//         tenant_id,
//         "roles".into(),
//         "admin".into(),
//         role.id,
//     ).await.unwrap();
//     assert_eq!(role_map.role_id, role.id);
//
//     let role_maps = store.list_role_maps(tenant_id).await.unwrap();
//     assert!(role_maps.iter().any(|rm| rm.role_id == role.id));
// }
