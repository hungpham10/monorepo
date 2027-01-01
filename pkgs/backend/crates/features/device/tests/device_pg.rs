//! PG integration test cho device auth. Bỏ qua khi không có `DATABASE_URL`.
//! Cần schema `sql/postgres/00,03,49,57` đã apply.

use chrono::{Duration, Utc};
use crypto::MasterKey;
use device::DeviceConfig;
use device::DeviceVerifyError;
use device::client::CredentialFile;
use device::envelope::{Envelope, derive_key};
use device::keys::{
    ClientKeyMaterial, b64, generate_client_keys, sign_bytes, unb64_32, verify_bytes,
};
use device::store::DeviceService;
use device::types::{EnrollPayload, PairPoll};
use device::verify::{DeviceHeaders, check_scope, check_tenant, random_nonce, verify_request};

const MASTER: &str = "0123456789abcdef0123456789abcdef";

async fn get_service() -> Option<(DeviceService, String)> {
    let url = std::env::var("DATABASE_URL").ok()?;
    let db = sea_orm::Database::connect(&url).await.ok()?;
    let cfg = DeviceConfig {
        ttl_secs: 3600,
        refresh_before_secs: 600,
        overlap_secs: 60,
        pair_ttl_secs: 600,
        ..DeviceConfig::default()
    };
    Some((
        DeviceService::new(db, MasterKey::parse(MASTER).unwrap(), cfg),
        url,
    ))
}

async fn enroll(service: &DeviceService, name: &str) -> (CredentialFile, ClientKeyMaterial) {
    let keys = generate_client_keys();
    let proof_msg = device::canonical::pair_proof_message(
        name,
        &b64(&keys.sign_public),
        &b64(&keys.enc_public),
    );
    let proof = sign_bytes(&keys.sign_secret, proof_msg.as_bytes());
    let (start, device_code) = service
        .start_pair(
            name,
            &b64(&keys.sign_public),
            &b64(&keys.enc_public),
            &b64(&proof),
            "/api/oauth/v1/device/pair",
        )
        .await
        .unwrap();
    let pair_id = start.pair_id.clone();
    let user_code = start.user_code.clone();
    service
        .approve_pair(
            &user_code,
            1,
            &["price:write".to_string()],
            Some(3600),
            Some(600),
            Some(60),
            "tester",
        )
        .await
        .unwrap();
    let poll = service.poll_pair(&pair_id, &device_code).await.unwrap();
    let PairPoll::Approved(resp) = poll else {
        panic!("expected approved, got {poll:?}");
    };
    let envelope = Envelope::from_b64(resp.envelope.as_deref().unwrap()).unwrap();
    let server_enc_pub = unb64_32(&start.server_enc_pub, "server_enc_pub").unwrap();
    let key = derive_key(&keys.enc_secret, &server_enc_pub, &pair_id);
    let plain =
        Envelope::open(&key, format!("enroll|{pair_id}").as_bytes(), &envelope.blob).unwrap();
    let payload: EnrollPayload = serde_json::from_slice(&plain).unwrap();
    let server_sign_pub =
        unb64_32(&payload.certificate.server_sign_pub, "server_sign_pub").unwrap();
    let sig = device::keys::unb64(&payload.server_signature).unwrap();
    assert!(
        verify_bytes(
            &server_sign_pub,
            &payload.certificate.signing_payload(),
            &sig
        )
        .unwrap()
    );
    let mut cred =
        CredentialFile::from_certificate(&payload.certificate, &keys.sign_secret, &keys.enc_secret);
    cred.server = Some("http://test".into());
    (cred, keys)
}

fn headers_for(
    cred: &CredentialFile,
    method: &str,
    path: &str,
    body: &[u8],
    ts: i64,
    nonce: &str,
) -> DeviceHeaders {
    let signed = device::client::sign_request(cred, method, path, body, ts, nonce).unwrap();
    DeviceHeaders {
        device_id: signed.device_id,
        key_version: signed.key_version,
        timestamp: signed.timestamp,
        nonce: signed.nonce,
        signature: device::keys::unb64(&signed.signature).unwrap(),
    }
}

#[tokio::test]
async fn enroll_verify_replay_rotate_revoke() {
    let Some((service, url)) = get_service().await else {
        eprintln!("DATABASE_URL not set, skipping device PG test");
        return;
    };
    // Cần tenant 1 tồn tại (seed 49) và bảng device.
    if service.get_device("__probe__").await.is_err() {
        eprintln!("device tables missing; skipping");
        return;
    }

    let unique = format!(
        "test-device-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let (cred, _keys) = enroll(&service, &unique).await;
    assert_eq!(cred.version, 1);
    assert_eq!(cred.tenant_id, 1);
    assert_eq!(cred.scopes, vec!["price:write".to_string()]);

    let now = Utc::now();
    let body = b"{\"buy\":1,\"sell\":2}";
    let path = "/api/findaily/v2/investing/stores/a/products/b/price";
    let nonce = random_nonce();
    let headers = headers_for(&cred, "POST", path, body, now.timestamp(), &nonce);
    let principal = verify_request(&service, &headers, "POST", path, body, now)
        .await
        .unwrap();
    check_tenant(&principal, 1).unwrap();
    check_scope(&principal, "price:write").unwrap();
    assert!(check_scope(&principal, "other:scope").is_err());

    // Replay cùng nonce → Replay.
    let err = verify_request(&service, &headers, "POST", path, body, now)
        .await
        .unwrap_err();
    assert!(matches!(err, DeviceVerifyError::Replay));

    // Sửa body → chữ ký không hợp lệ.
    let err = verify_request(&service, &headers, "POST", path, b"{\"x\":1}", now)
        .await
        .unwrap_err();
    assert!(matches!(err, DeviceVerifyError::Invalid));

    // Stale timestamp.
    let stale_ts = now.timestamp() - 3600;
    let h2 = headers_for(&cred, "POST", path, body, stale_ts, &random_nonce());
    let err = verify_request(&service, &h2, "POST", path, body, now)
        .await
        .unwrap_err();
    assert!(matches!(err, DeviceVerifyError::StaleTimestamp));

    // Rotate: key cũ vẫn dùng được trong overlap; key mới dùng được.
    let device = service.get_device(&cred.device_id).await.unwrap().unwrap();
    let current_key = service
        .get_key(&cred.device_id, cred.version)
        .await
        .unwrap()
        .unwrap();
    let new_keys = generate_client_keys();
    let outcome = service
        .rotate(
            &device,
            &current_key,
            &b64(&new_keys.sign_public),
            &b64(&new_keys.enc_public),
        )
        .await
        .unwrap();
    let env = Envelope::from_b64(&outcome.envelope_b64).unwrap();
    let server_enc_pub = unb64_32(
        &outcome.payload.certificate.server_enc_pub,
        "server_enc_pub",
    )
    .unwrap();
    let key = derive_key(&new_keys.enc_secret, &server_enc_pub, &cred.device_id);
    let version = outcome.payload.certificate.version;
    let plain = Envelope::open(
        &key,
        format!("rotate|{}|{version}", cred.device_id).as_bytes(),
        &env.blob,
    )
    .unwrap();
    let payload: EnrollPayload = serde_json::from_slice(&plain).unwrap();
    let server_sign_pub =
        unb64_32(&payload.certificate.server_sign_pub, "server_sign_pub").unwrap();
    let sig = device::keys::unb64(&payload.server_signature).unwrap();
    assert!(
        verify_bytes(
            &server_sign_pub,
            &payload.certificate.signing_payload(),
            &sig
        )
        .unwrap()
    );

    let new_cred = CredentialFile::from_certificate(
        &payload.certificate,
        &new_keys.sign_secret,
        &new_keys.enc_secret,
    );
    assert_eq!(new_cred.version, 2);

    // Key mới có not_before = thời điểm rotate, nên verify với thời gian hiện tại.
    let after = Utc::now();
    // Old key still valid inside overlap.
    let h_old = headers_for(
        &cred,
        "POST",
        path,
        body,
        after.timestamp(),
        &random_nonce(),
    );
    let p_old = verify_request(&service, &h_old, "POST", path, body, after)
        .await
        .unwrap();
    check_scope(&p_old, "price:write").unwrap();
    // New key valid.
    let h_new = headers_for(
        &new_cred,
        "POST",
        path,
        body,
        after.timestamp(),
        &random_nonce(),
    );
    let p_new = verify_request(&service, &h_new, "POST", path, body, after)
        .await
        .unwrap();
    assert_eq!(p_new.key.version, 2);

    // Device tenant mismatch.
    assert!(check_tenant(&p_new, 2).is_err());

    // Revoke → mọi key bị từ chối.
    service.revoke_device(&cred.device_id, None).await.unwrap();
    let h_revoked = headers_for(
        &new_cred,
        "POST",
        path,
        body,
        after.timestamp(),
        &random_nonce(),
    );
    let err = verify_request(&service, &h_revoked, "POST", path, body, after)
        .await
        .unwrap_err();
    assert!(matches!(err, DeviceVerifyError::Revoked));

    // Dọn dữ liệu test.
    let db = sea_orm::Database::connect(&url).await.unwrap();
    let _ = sea_orm::ConnectionTrait::execute(
        &db,
        sea_orm::Statement::from_sql_and_values(
            sea_orm::DatabaseBackend::Postgres,
            "DELETE FROM sys_device WHERE id = $1",
            vec![sea_orm::Value::String(Some(Box::new(
                new_cred.device_id.clone(),
            )))],
        ),
    )
    .await;
}

#[tokio::test]
async fn expired_key_is_rejected() {
    let Some((service, _url)) = get_service().await else {
        eprintln!("DATABASE_URL not set, skipping device PG test");
        return;
    };
    if service.get_device("__probe__").await.is_err() {
        return;
    }
    let unique = format!(
        "test-expire-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let (cred, _keys) = enroll(&service, &unique).await;
    let now = Utc::now();
    let later = now + Duration::seconds(7200);
    let path = "/api/x";
    let headers = headers_for(&cred, "GET", path, b"", later.timestamp(), &random_nonce());
    let err = verify_request(&service, &headers, "GET", path, b"", later)
        .await
        .unwrap_err();
    assert!(matches!(err, DeviceVerifyError::Expired), "got {err:?}");
}
