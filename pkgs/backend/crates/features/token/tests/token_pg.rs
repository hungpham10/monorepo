use crypto::MasterKey;
use sea_orm::DatabaseConnection;
use std::env;
use std::sync::Arc;
use tenant::connect;
use token::{TokenError, TokenServices, TokenStore};

async fn get_test_db() -> Option<DatabaseConnection> {
    let database_url = env::var("DATABASE_URL").ok()?;
    connect(&database_url).await.ok()
}

#[tokio::test]
async fn test_token_services() {
    let Some(db) = get_test_db().await else {
        eprintln!("DATABASE_URL not set, skipping integration test");
        return;
    };

    let master_key = MasterKey::parse("0123456789abcdef0123456789abcdef").unwrap();
    let token_store = Arc::new(TokenStore::new(db.clone(), master_key, 60));
    let services = TokenServices::new(token_store);

    let tenant_id = 9999;
    let service = "test-service-token";
    let plaintext = b"secret-plaintext";

    // Put token
    services
        .store
        .put_service_token(tenant_id, service, plaintext)
        .await
        .unwrap();

    // Get token (should decrypt from DB)
    let decrypted = services
        .store
        .get_service_token(tenant_id, service)
        .await
        .unwrap();
    assert_eq!(decrypted, plaintext);

    // Get token again (should come from cache)
    let cached = services
        .store
        .get_service_token(tenant_id, service)
        .await
        .unwrap();
    assert_eq!(cached, plaintext);

    // List services
    let services_list = services.store.list_service_tokens(tenant_id).await.unwrap();
    assert!(services_list.contains(&service.to_string()));

    // Metadata check
    let exists = services
        .store
        .get_service_token(tenant_id, service)
        .await
        .is_ok();
    assert!(exists);

    // Wrong service should fail
    let result = services
        .store
        .get_service_token(tenant_id, "non-existent")
        .await;
    assert!(matches!(
        result,
        Err(TokenError::Tenant(
            tenant::TenantError::TokenServiceNotFound { .. }
        ))
    ));

    // Delete token
    services
        .store
        .delete_service_token(tenant_id, service)
        .await
        .unwrap();
    let services_list = services.store.list_service_tokens(tenant_id).await.unwrap();
    assert!(!services_list.contains(&service.to_string()));
}

#[tokio::test]
async fn test_service_token_cache_invalidation() {
    let Some(db) = get_test_db().await else {
        eprintln!("DATABASE_URL not set, skipping integration test");
        return;
    };

    let master_key = MasterKey::parse("0123456789abcdef0123456789abcdef").unwrap();
    let token_store = Arc::new(TokenStore::new(db.clone(), master_key, 60));
    let services = TokenServices::new(token_store);

    let tenant_id = 9999;
    let service = "cache-test-service";
    let plaintext = b"cache-plaintext";

    // Put token
    services
        .store
        .put_service_token(tenant_id, service, plaintext)
        .await
        .unwrap();

    // Get token (populates cache)
    let _ = services
        .store
        .get_service_token(tenant_id, service)
        .await
        .unwrap();

    // Update token (should invalidate cache)
    let new_plaintext = b"new-plaintext";
    services
        .store
        .put_service_token(tenant_id, service, new_plaintext)
        .await
        .unwrap();

    // Get token (should be new value)
    let decrypted = services
        .store
        .get_service_token(tenant_id, service)
        .await
        .unwrap();
    assert_eq!(decrypted, new_plaintext);

    // Delete token (should invalidate cache)
    services
        .store
        .delete_service_token(tenant_id, service)
        .await
        .unwrap();

    // Get should fail
    let result = services.store.get_service_token(tenant_id, service).await;
    assert!(result.is_err());
}

#[tokio::test]
async fn test_user_token_manager() {
    let Some(db) = get_test_db().await else {
        eprintln!("DATABASE_URL not set, skipping integration test");
        return;
    };

    let master_key = MasterKey::parse("0123456789abcdef0123456789abcdef").unwrap();
    let token_store = Arc::new(token::TokenStore::new(db.clone(), master_key, 60));
    let services = TokenServices::new(token_store);

    let tenant_id = 9999;
    let user_id = "test-user-token";

    // Issue token
    let (plaintext_token, token_hash, _expires) = services
        .store
        .issue_user_token(tenant_id, user_id, None)
        .await
        .unwrap();

    // Check format
    assert!(plaintext_token.starts_with("abt_"));
    assert_eq!(token_hash.len(), 64); // SHA-256 hex

    // Resolve token
    let resolved_user_id = services
        .store
        .resolve_user_token(tenant_id, &plaintext_token)
        .await
        .unwrap();
    assert_eq!(resolved_user_id, user_id);

    // Resolve again (should update last_used_at)
    let resolved_user_id2 = services
        .store
        .resolve_user_token(tenant_id, &plaintext_token)
        .await
        .unwrap();
    assert_eq!(resolved_user_id2, user_id);

    // Wrong token should fail
    let result = services
        .store
        .resolve_user_token(tenant_id, "abt_wrongtoken")
        .await;
    assert!(matches!(result, Err(TokenError::UserTokenNotFound)));

    // Revoke token
    services
        .store
        .revoke_user_token(tenant_id, &plaintext_token)
        .await
        .unwrap();

    // Revoked token should fail
    let result = services
        .store
        .resolve_user_token(tenant_id, &plaintext_token)
        .await;
    assert!(matches!(result, Err(TokenError::TokenRevoked)));
}

#[tokio::test]
async fn test_user_token_expiration() {
    let Some(db) = get_test_db().await else {
        eprintln!("DATABASE_URL not set, skipping integration test");
        return;
    };

    let master_key = MasterKey::parse("0123456789abcdef0123456789abcdef").unwrap();
    let token_store = Arc::new(token::TokenStore::new(db.clone(), master_key, 60));
    let services = TokenServices::new(token_store);

    let tenant_id = 9999;
    let user_id = "expired-user";

    // Issue token that expires in the past
    let past = chrono::Utc::now() - chrono::Duration::hours(1);
    let (plaintext_token, _, _) = services
        .store
        .issue_user_token(tenant_id, user_id, Some(past))
        .await
        .unwrap();

    // Resolve should fail with expired
    let result = services
        .store
        .resolve_user_token(tenant_id, &plaintext_token)
        .await;
    assert!(matches!(result, Err(TokenError::TokenExpired)));
}

#[tokio::test]
async fn test_token_services_facade() {
    let Some(db) = get_test_db().await else {
        eprintln!("DATABASE_URL not set, skipping integration test");
        return;
    };

    let master_key = MasterKey::parse("0123456789abcdef0123456789abcdef").unwrap();
    let token_store = Arc::new(token::TokenStore::new(db.clone(), master_key, 60));
    let services = TokenServices::new(token_store);

    let tenant_id = 9999;

    // Service token
    services
        .store
        .put_service_token(tenant_id, "facade-service", b"facade-secret")
        .await
        .unwrap();
    let secret = services
        .store
        .get_service_token(tenant_id, "facade-service")
        .await
        .unwrap();
    assert_eq!(secret, b"facade-secret");

    // User token
    let (token, _, _) = services
        .store
        .issue_user_token(tenant_id, "facade-user", None)
        .await
        .unwrap();
    let user_id = services
        .store
        .resolve_user_token(tenant_id, &token)
        .await
        .unwrap();
    assert_eq!(user_id, "facade-user");
}
