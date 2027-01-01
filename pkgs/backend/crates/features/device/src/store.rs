//! Lưu trữ device/key/pair trên Postgres + thao tác enrollment, rotate, revoke.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Duration, Utc};
use crypto::{MasterKey, open, seal};
use rand::RngCore;
use sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseConnection, QueryResult, Statement, TransactionTrait,
    Value,
};

use crate::canonical::{pair_proof_message, sha256_hex};
use crate::config::DeviceConfig;
use crate::envelope::{Envelope, derive_key};
use crate::keys::{b64, generate_server_keys, sign_bytes, unb64_32, verify_bytes};
use crate::types::{
    DeviceCertificate, DeviceSummary, EnrollPayload, PairPoll, PairStartResponse,
    PairTokenResponse, PatchDeviceRequest,
};
use crate::{DeviceError, Result};

#[derive(Clone, Debug)]
pub struct DeviceRow {
    pub id: String,
    pub tenant_id: i64,
    pub name: String,
    pub status: String,
    pub scopes: Vec<String>,
    pub approved_by: Option<String>,
    pub current_key_version: i64,
    pub ttl_secs: Option<i64>,
    pub refresh_before_secs: Option<i64>,
    pub overlap_secs: Option<i64>,
    pub refresh_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug)]
pub struct DeviceKeyRow {
    pub device_id: String,
    pub version: i64,
    pub client_sign_pub: [u8; 32],
    pub client_enc_pub: [u8; 32],
    pub server_sign_pub: [u8; 32],
    pub server_enc_pub: [u8; 32],
    pub server_sign_priv_enc: Vec<u8>,
    pub server_enc_priv_enc: Vec<u8>,
    pub status: String,
    pub not_before: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub overlap_until: Option<DateTime<Utc>>,
}

/// Kết quả rotate: payload đã ký + envelope mã hóa bằng khóa ECDH mới.
#[derive(Clone, Debug)]
pub struct RotateOutcome {
    pub payload: EnrollPayload,
    pub envelope_b64: String,
    pub device: DeviceRow,
}

pub struct DeviceService {
    db: DatabaseConnection,
    master: MasterKey,
    cfg: DeviceConfig,
}

impl DeviceService {
    pub fn new(db: DatabaseConnection, master: MasterKey, cfg: DeviceConfig) -> Self {
        Self { db, master, cfg }
    }

    pub fn db(&self) -> &DatabaseConnection {
        &self.db
    }

    pub fn master(&self) -> &MasterKey {
        &self.master
    }

    pub fn config(&self) -> &DeviceConfig {
        &self.cfg
    }

    // ------------------------------------------------------------
    // Pairing (enrollment)
    // ------------------------------------------------------------

    /// Tạo pair pending. Trả `(PairStartResponse, device_code)` — `device_code`
    /// chỉ trả cho client một lần, DB chỉ lưu hash.
    pub async fn start_pair(
        &self,
        device_name: &str,
        client_sign_pub_b64: &str,
        client_enc_pub_b64: &str,
        proof_b64: &str,
        verification_uri: &str,
    ) -> Result<(PairStartResponse, String)> {
        let device_name = device_name.trim();
        if device_name.is_empty() || device_name.len() > 200 {
            return Err(DeviceError::InvalidRequest(
                "device_name must be 1..=200 chars".into(),
            ));
        }
        let client_sign_pub = unb64_32(client_sign_pub_b64, "client_sign_pub")?;
        let client_enc_pub = unb64_32(client_enc_pub_b64, "client_enc_pub")?;
        let proof = crate::keys::unb64(proof_b64)?;
        let msg = pair_proof_message(device_name, &b64(&client_sign_pub), &b64(&client_enc_pub));
        if !verify_bytes(&client_sign_pub, msg.as_bytes(), &proof)? {
            return Err(DeviceError::Unauthorized(
                "invalid proof of possession of client_sign_pub".into(),
            ));
        }

        let now = Utc::now();
        // Endpoint public: dọn pair đã hết hạn (giữ 1 ngày cho đối soát) và
        // chặn flood tạo pair bằng trần thô toàn cục theo số pair tạo gần đây.
        self.db
            .execute(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "DELETE FROM sys_device_pair WHERE expires_at < $1 AND status IN ('pending','approved','expired')",
                vec![v_dt(now - Duration::days(1))],
            ))
            .await?;
        let recent = self
            .db
            .query_one(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "SELECT COUNT(*)::bigint AS n FROM sys_device_pair WHERE created_at > $1",
                vec![v_dt(now - Duration::seconds(600))],
            ))
            .await?;
        let recent_n: i64 = recent.map(|r| r.try_get("", "n")).transpose()?.unwrap_or(0);
        if recent_n > 600 {
            return Err(DeviceError::RateLimited(
                "too many pairing attempts; retry later".into(),
            ));
        }

        let pair_id = random_b64(18);
        let device_code = random_b64(32);
        let device_code_hash = sha256_hex(device_code.as_bytes());
        let user_code = random_user_code();
        let server_keys = generate_server_keys();
        let pair_aad = format!("device-pair:{pair_id}");
        let server_sign_priv_enc = seal_secret(&self.master, &pair_aad, &server_keys.sign_secret)?;
        let server_enc_priv_enc = seal_secret(&self.master, &pair_aad, &server_keys.enc_secret)?;
        let expires_at = now + Duration::seconds(self.cfg.pair_ttl_secs);

        self.db
            .execute(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "INSERT INTO sys_device_pair \
                 (id, device_code_hash, user_code, device_name, client_sign_pub, client_enc_pub, \
                  server_sign_pub, server_enc_pub, server_sign_priv_enc, server_enc_priv_enc, \
                  status, expires_at) \
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,'pending',$11)",
                vec![
                    v_str(&pair_id),
                    v_str(&device_code_hash),
                    v_str(&user_code),
                    v_str(device_name),
                    v_bytes(&client_sign_pub),
                    v_bytes(&client_enc_pub),
                    v_bytes(&server_keys.sign_public),
                    v_bytes(&server_keys.enc_public),
                    v_bytes(&server_sign_priv_enc),
                    v_bytes(&server_enc_priv_enc),
                    v_dt(expires_at),
                ],
            ))
            .await?;

        Ok((
            PairStartResponse {
                pair_id,
                user_code,
                verification_uri: verification_uri.to_string(),
                expires_in: self.cfg.pair_ttl_secs,
                interval: 5,
                server_sign_pub: b64(&server_keys.sign_public),
                server_enc_pub: b64(&server_keys.enc_public),
            },
            device_code,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn approve_pair(
        &self,
        user_code: &str,
        tenant_id: i64,
        scopes: &[String],
        ttl_secs: Option<i64>,
        refresh_before_secs: Option<i64>,
        overlap_secs: Option<i64>,
        approved_by: &str,
    ) -> Result<String> {
        validate_overrides(&self.cfg, ttl_secs, refresh_before_secs, overlap_secs)?;
        let scopes = normalize_scopes(scopes);
        validate_scopes(&scopes)?;
        let tenant = self
            .db
            .query_one(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "SELECT id FROM sys_tenant WHERE id = $1",
                vec![v_i64(tenant_id)],
            ))
            .await?;
        if tenant.is_none() {
            return Err(DeviceError::NotFound("tenant not found".into()));
        }
        let user_code = user_code.trim();
        let now = Utc::now();
        let row = self
            .db
            .query_one(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "SELECT id, status, expires_at FROM sys_device_pair WHERE user_code = $1",
                vec![v_str(user_code)],
            ))
            .await?
            .ok_or_else(|| DeviceError::NotFound("pairing code not found".into()))?;
        let status: String = row.try_get("", "status")?;
        let expires_at: DateTime<Utc> = row.try_get("", "expires_at")?;
        if expires_at <= now {
            return Err(DeviceError::Expired("pairing code expired".into()));
        }
        match status.as_str() {
            "pending" => {}
            "approved" => {
                return Err(DeviceError::Conflict(
                    "pairing code already approved".into(),
                ));
            }
            other => return Err(DeviceError::Conflict(format!("pairing code is {other}"))),
        }
        let pair_id: String = row.try_get("", "id")?;
        let scopes_json = serde_json::to_string(&scopes).unwrap_or_else(|_| "[]".into());
        let approved = self
            .db
            .execute(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "UPDATE sys_device_pair SET status = 'approved', tenant_id = $1, \
                 scopes = $2::jsonb, ttl_secs = $3, refresh_before_secs = $4, overlap_secs = $5, \
                 approved_by = $6, approved_at = CURRENT_TIMESTAMP \
                 WHERE id = $7 AND status = 'pending'",
                vec![
                    v_i64(tenant_id),
                    v_str(&scopes_json),
                    v_opt_i64(ttl_secs),
                    v_opt_i64(refresh_before_secs),
                    v_opt_i64(overlap_secs),
                    v_str(approved_by),
                    v_str(&pair_id),
                ],
            ))
            .await?;
        if approved.rows_affected() == 0 {
            return Err(DeviceError::Conflict(
                "pairing code already approved or consumed".into(),
            ));
        }
        Ok(pair_id)
    }

    pub async fn poll_pair(&self, pair_id: &str, device_code: &str) -> Result<PairPoll> {
        let now = Utc::now();
        let code_hash = sha256_hex(device_code.as_bytes());
        let row = self
            .db
            .query_one(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "SELECT id, status, expires_at, tenant_id, scopes::text AS scopes, ttl_secs, \
                 refresh_before_secs, overlap_secs, device_name, client_sign_pub, client_enc_pub, \
                 server_sign_pub, server_enc_pub, server_sign_priv_enc, server_enc_priv_enc \
                 FROM sys_device_pair WHERE id = $1 AND device_code_hash = $2",
                vec![v_str(pair_id), v_str(&code_hash)],
            ))
            .await?
            .ok_or_else(|| DeviceError::NotFound("pair not found".into()))?;

        let status: String = row.try_get("", "status")?;
        let expires_at: DateTime<Utc> = row.try_get("", "expires_at")?;
        if expires_at <= now {
            return Ok(PairPoll::Expired);
        }
        match status.as_str() {
            "pending" => return Ok(PairPoll::Pending),
            "expired" => return Ok(PairPoll::Expired),
            "consumed" => return Err(DeviceError::Conflict("pair already consumed".into())),
            "approved" => {}
            other => return Err(DeviceError::Conflict(format!("pair is {other}"))),
        }

        let tenant_id = row
            .try_get::<Option<i64>>("", "tenant_id")?
            .ok_or_else(|| DeviceError::InvalidRequest("pair has no tenant".into()))?;
        let scopes: Vec<String> = row
            .try_get::<Option<String>>("", "scopes")
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let ttl_secs: Option<i64> = row.try_get("", "ttl_secs")?;
        let refresh_before_secs: Option<i64> = row.try_get("", "refresh_before_secs")?;
        let overlap_secs: Option<i64> = row.try_get("", "overlap_secs")?;
        let device_name: String = row.try_get("", "device_name")?;
        let client_sign_pub: Vec<u8> = row.try_get("", "client_sign_pub")?;
        let client_enc_pub: Vec<u8> = row.try_get("", "client_enc_pub")?;
        let server_sign_pub: Vec<u8> = row.try_get("", "server_sign_pub")?;
        let server_enc_pub: Vec<u8> = row.try_get("", "server_enc_pub")?;
        let server_sign_priv_enc: Vec<u8> = row.try_get("", "server_sign_priv_enc")?;
        let server_enc_priv_enc: Vec<u8> = row.try_get("", "server_enc_priv_enc")?;
        let pair_aad = format!("device-pair:{pair_id}");
        let server_sign_secret = open_secret(&self.master, &pair_aad, &server_sign_priv_enc)?;
        let server_enc_secret = open_secret(&self.master, &pair_aad, &server_enc_priv_enc)?;

        let device_id = random_b64(18);
        let version: i64 = 1;
        let ttl = self.cfg.effective_ttl(ttl_secs);
        let refresh_before = self.cfg.effective_refresh_before(refresh_before_secs, ttl);
        let expires_at = now + Duration::seconds(ttl);
        let refresh_at = expires_at - Duration::seconds(refresh_before);
        let key_aad = format!("device:{device_id}:{version}");
        let key_sign_priv_enc = seal_secret(&self.master, &key_aad, &server_sign_secret)?;
        let key_enc_priv_enc = seal_secret(&self.master, &key_aad, &server_enc_secret)?;

        let client_sign_arr = to_arr32(&client_sign_pub, "client_sign_pub")?;
        let client_enc_arr = to_arr32(&client_enc_pub, "client_enc_pub")?;
        let server_sign_arr = to_arr32(&server_sign_pub, "server_sign_pub")?;
        let server_enc_arr = to_arr32(&server_enc_pub, "server_enc_pub")?;

        let cert = DeviceCertificate {
            v: 1,
            device_id: device_id.clone(),
            tenant_id,
            version,
            client_sign_pub: b64(&client_sign_arr),
            client_enc_pub: b64(&client_enc_arr),
            server_sign_pub: b64(&server_sign_arr),
            server_enc_pub: b64(&server_enc_arr),
            scopes: scopes.clone(),
            not_before: now,
            refresh_at,
            expires_at,
        };
        let cert_sig = sign_bytes(&server_sign_secret, &cert.signing_payload());
        let payload = EnrollPayload {
            certificate: cert,
            server_signature: b64(&cert_sig),
        };
        let payload_bytes = serde_json::to_vec(&payload)
            .map_err(|e| DeviceError::InvalidRequest(format!("encode enroll payload: {e}")))?;
        // Enrollment envelope uses pair_id as KDF salt (device knows pair_id
        // before it learns its device_id).
        let enc_key = derive_key(&server_enc_secret, &client_enc_arr, pair_id);
        let envelope = Envelope::seal(
            &enc_key,
            format!("enroll|{pair_id}").as_bytes(),
            &payload_bytes,
        )?;

        let txn = self.db.begin().await?;
        let consumed = txn
            .execute(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "UPDATE sys_device_pair SET status = 'consumed', consumed_at = CURRENT_TIMESTAMP \
                 WHERE id = $1 AND status = 'approved'",
                vec![v_str(pair_id)],
            ))
            .await?;
        if consumed.rows_affected() == 0 {
            return Err(DeviceError::Conflict("pair already consumed".into()));
        }
        let scopes_json = serde_json::to_string(&scopes).unwrap_or_else(|_| "[]".into());
        txn.execute(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "INSERT INTO sys_device \
             (id, tenant_id, name, status, scopes, approved_by, current_key_version, \
              ttl_secs, refresh_before_secs, overlap_secs, refresh_at, expires_at) \
             SELECT $1,$2,$3,'active',$4::jsonb,p.approved_by,1,$5,$6,$7,$8,$9 \
             FROM sys_device_pair p WHERE p.id = $10",
            vec![
                v_str(&device_id),
                v_i64(tenant_id),
                v_str(&device_name),
                v_str(&scopes_json),
                v_opt_i64(ttl_secs),
                v_opt_i64(refresh_before_secs),
                v_opt_i64(overlap_secs),
                v_dt(refresh_at),
                v_dt(expires_at),
                v_str(pair_id),
            ],
        ))
        .await?;
        txn.execute(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "INSERT INTO sys_device_key \
             (device_id, version, client_sign_pub, client_enc_pub, server_sign_pub, server_enc_pub, \
              server_sign_priv_enc, server_enc_priv_enc, status, not_before, expires_at) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,'active',$9,$10)",
            vec![
                v_str(&device_id),
                v_i64(version),
                v_bytes(&client_sign_arr),
                v_bytes(&client_enc_arr),
                v_bytes(&server_sign_arr),
                v_bytes(&server_enc_arr),
                v_bytes(&key_sign_priv_enc),
                v_bytes(&key_enc_priv_enc),
                v_dt(now),
                v_dt(expires_at),
            ],
        ))
        .await?;
        txn.commit().await?;

        Ok(PairPoll::Approved(Box::new(PairTokenResponse {
            status: "approved".into(),
            device_id: Some(device_id),
            envelope: Some(envelope.to_b64()),
            certificate: None,
            server_signature: None,
        })))
    }

    // ------------------------------------------------------------
    // Device/key lookups
    // ------------------------------------------------------------

    pub async fn get_device(&self, device_id: &str) -> Result<Option<DeviceRow>> {
        let row = self
            .db
            .query_one(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "SELECT id, tenant_id, name, status, scopes::text AS scopes, approved_by, \
                 current_key_version::bigint AS current_key_version, ttl_secs, refresh_before_secs, overlap_secs, \
                 refresh_at, expires_at, last_used_at, created_at \
                 FROM sys_device WHERE id = $1",
                vec![v_str(device_id)],
            ))
            .await?;
        row.map(device_from_row).transpose()
    }

    pub async fn get_key(&self, device_id: &str, version: i64) -> Result<Option<DeviceKeyRow>> {
        let row = self
            .db
            .query_one(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "SELECT device_id, version::bigint AS version, client_sign_pub, client_enc_pub, server_sign_pub, \
                 server_enc_pub, server_sign_priv_enc, server_enc_priv_enc, status, not_before, \
                 expires_at, overlap_until \
                 FROM sys_device_key WHERE device_id = $1 AND version = $2",
                vec![v_str(device_id), v_i64(version)],
            ))
            .await?;
        row.map(key_from_row).transpose()
    }

    pub async fn touch_last_used(&self, device_id: &str) {
        let _ = self
            .db
            .execute(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "UPDATE sys_device SET last_used_at = CURRENT_TIMESTAMP WHERE id = $1",
                vec![v_str(device_id)],
            ))
            .await;
    }

    // ------------------------------------------------------------
    // Rotation
    // ------------------------------------------------------------

    /// Sinh key version mới (cặp khóa server mới + certificate mới), đánh dấu
    /// key cũ hết hạn sau `overlap_secs`. Trả payload kèm envelope mã hóa
    /// bằng khóa ECDH mới để client đổi khóa nguyên tử.
    pub async fn rotate(
        &self,
        device: &DeviceRow,
        current_key: &DeviceKeyRow,
        new_client_sign_pub_b64: &str,
        new_client_enc_pub_b64: &str,
    ) -> Result<RotateOutcome> {
        let new_client_sign = unb64_32(new_client_sign_pub_b64, "new_client_sign_pub")?;
        let new_client_enc = unb64_32(new_client_enc_pub_b64, "new_client_enc_pub")?;

        // Khóa row device trong transaction: hai rotate đồng thời không thể
        // cùng tạo một key version. Rotate thứ hai (ký bằng key cũ đã bị thay
        // bởi rotate đầu) bị từ chối — client nạp lại credential rồi thử lại.
        let txn = self.db.begin().await?;
        let fresh_row = txn
            .query_one(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "SELECT id, tenant_id, name, status, scopes::text AS scopes, approved_by, \
                 current_key_version::bigint AS current_key_version, ttl_secs, refresh_before_secs, overlap_secs, \
                 refresh_at, expires_at, last_used_at, created_at \
                 FROM sys_device WHERE id = $1 FOR UPDATE",
                vec![v_str(&device.id)],
            ))
            .await?
            .ok_or_else(|| DeviceError::Conflict("device no longer exists".into()))?;
        let fresh = device_from_row(fresh_row)?;
        if fresh.status != "active" {
            return Err(DeviceError::Unauthorized("device revoked".into()));
        }
        if fresh.current_key_version != device.current_key_version
            || current_key.version != fresh.current_key_version
        {
            return Err(DeviceError::Conflict(
                "device key version changed; reload credential and retry".into(),
            ));
        }
        let device = &fresh;
        let expected_version = fresh.current_key_version;
        let new_version = expected_version + 1;
        let server_keys = generate_server_keys();
        let now = Utc::now();
        let ttl = self.cfg.effective_ttl(device.ttl_secs);
        let refresh_before = self
            .cfg
            .effective_refresh_before(device.refresh_before_secs, ttl);
        let overlap = self.cfg.effective_overlap(device.overlap_secs);
        let expires_at = now + Duration::seconds(ttl);
        let refresh_at = expires_at - Duration::seconds(refresh_before);
        let overlap_until = now + Duration::seconds(overlap);

        let key_aad = format!("device:{}:{new_version}", device.id);
        let sign_priv_enc = seal_secret(&self.master, &key_aad, &server_keys.sign_secret)?;
        let enc_priv_enc = seal_secret(&self.master, &key_aad, &server_keys.enc_secret)?;

        let cert = DeviceCertificate {
            v: 1,
            device_id: device.id.clone(),
            tenant_id: device.tenant_id,
            version: new_version,
            client_sign_pub: b64(&new_client_sign),
            client_enc_pub: b64(&new_client_enc),
            server_sign_pub: b64(&server_keys.sign_public),
            server_enc_pub: b64(&server_keys.enc_public),
            scopes: device.scopes.clone(),
            not_before: now,
            refresh_at,
            expires_at,
        };
        let cert_sig = sign_bytes(&server_keys.sign_secret, &cert.signing_payload());
        let payload = EnrollPayload {
            certificate: cert,
            server_signature: b64(&cert_sig),
        };
        let payload_bytes = serde_json::to_vec(&payload)
            .map_err(|e| DeviceError::InvalidRequest(format!("encode rotate payload: {e}")))?;
        let enc_key = derive_key(&server_keys.enc_secret, &new_client_enc, &device.id);
        let envelope = Envelope::seal(
            &enc_key,
            format!("rotate|{}|{new_version}", device.id).as_bytes(),
            &payload_bytes,
        )?;

        // Key cũ còn verify được tới hết overlap; sau đó hết hạn.
        let overlap_updated = txn
            .execute(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "UPDATE sys_device_key SET overlap_until = $1 \
             WHERE device_id = $2 AND version = $3 AND status = 'active'",
                vec![
                    v_dt(overlap_until),
                    v_str(&device.id),
                    v_i64(current_key.version),
                ],
            ))
            .await?;
        if overlap_updated.rows_affected() == 0 {
            return Err(DeviceError::Conflict(
                "signing key is no longer active".into(),
            ));
        }
        txn.execute(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "INSERT INTO sys_device_key \
             (device_id, version, client_sign_pub, client_enc_pub, server_sign_pub, server_enc_pub, \
              server_sign_priv_enc, server_enc_priv_enc, status, not_before, expires_at) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,'active',$9,$10)",
            vec![
                v_str(&device.id),
                v_i64(new_version),
                v_bytes(&new_client_sign),
                v_bytes(&new_client_enc),
                v_bytes(&server_keys.sign_public),
                v_bytes(&server_keys.enc_public),
                v_bytes(&sign_priv_enc),
                v_bytes(&enc_priv_enc),
                v_dt(now),
                v_dt(expires_at),
            ],
        ))
        .await?;
        let device_updated = txn
            .execute(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "UPDATE sys_device SET current_key_version = $1, refresh_at = $2, expires_at = $3 \
                 WHERE id = $4 AND status = 'active' AND current_key_version = $5",
                vec![
                    v_i64(new_version),
                    v_dt(refresh_at),
                    v_dt(expires_at),
                    v_str(&device.id),
                    v_i64(expected_version),
                ],
            ))
            .await?;
        if device_updated.rows_affected() == 0 {
            return Err(DeviceError::Conflict(
                "device key version changed concurrently".into(),
            ));
        }
        txn.commit().await?;

        let mut updated = device.clone();
        updated.current_key_version = new_version;
        updated.refresh_at = Some(refresh_at);
        updated.expires_at = Some(expires_at);
        Ok(RotateOutcome {
            payload,
            envelope_b64: envelope.to_b64(),
            device: updated,
        })
    }

    /// Dọn key version cũ đã quá overlap (gọi lazy khi verify/list).
    pub async fn sweep_retired_keys(&self, device_id: &str) {
        let _ = self
            .db
            .execute(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "UPDATE sys_device_key SET status = 'retired' \
                 WHERE device_id = $1 AND status = 'active' AND overlap_until IS NOT NULL \
                   AND overlap_until < CURRENT_TIMESTAMP",
                vec![v_str(device_id)],
            ))
            .await;
    }

    // ------------------------------------------------------------
    // Admin operations
    // ------------------------------------------------------------

    pub async fn list_devices(&self, tenant_id: Option<i64>) -> Result<Vec<DeviceSummary>> {
        let rows = match tenant_id {
            Some(tid) => {
                self.db
                    .query_all(Statement::from_sql_and_values(
                        DatabaseBackend::Postgres,
                        "SELECT id, tenant_id, name, status, scopes::text AS scopes, approved_by, \
                         current_key_version::bigint AS current_key_version, ttl_secs, refresh_before_secs, overlap_secs, \
                         refresh_at, expires_at, last_used_at, created_at \
                         FROM sys_device WHERE tenant_id = $1 ORDER BY created_at DESC",
                        vec![v_i64(tid)],
                    ))
                    .await?
            }
            None => {
                self.db
                    .query_all(Statement::from_sql_and_values(
                        DatabaseBackend::Postgres,
                        "SELECT id, tenant_id, name, status, scopes::text AS scopes, approved_by, \
                         current_key_version::bigint AS current_key_version, ttl_secs, refresh_before_secs, overlap_secs, \
                         refresh_at, expires_at, last_used_at, created_at \
                         FROM sys_device ORDER BY created_at DESC",
                        vec![],
                    ))
                    .await?
            }
        };
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let d = device_from_row(row)?;
            out.push(DeviceSummary {
                id: d.id,
                tenant_id: d.tenant_id,
                name: d.name,
                status: d.status,
                scopes: d.scopes,
                approved_by: d.approved_by,
                current_key_version: d.current_key_version,
                ttl_secs: d.ttl_secs,
                refresh_before_secs: d.refresh_before_secs,
                overlap_secs: d.overlap_secs,
                refresh_at: d.refresh_at,
                expires_at: d.expires_at,
                last_used_at: d.last_used_at,
                created_at: d.created_at,
            });
        }
        Ok(out)
    }

    pub async fn revoke_device(&self, device_id: &str, tenant_id: Option<i64>) -> Result<()> {
        let device = self
            .get_device(device_id)
            .await?
            .ok_or_else(|| DeviceError::NotFound("device not found".into()))?;
        if let Some(tid) = tenant_id
            && device.tenant_id != tid
        {
            return Err(DeviceError::NotFound("device not found".into()));
        }
        let txn = self.db.begin().await?;
        txn.execute(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "UPDATE sys_device SET status = 'revoked' WHERE id = $1",
            vec![v_str(device_id)],
        ))
        .await?;
        txn.execute(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "UPDATE sys_device_key SET status = 'revoked' WHERE device_id = $1",
            vec![v_str(device_id)],
        ))
        .await?;
        txn.commit().await?;
        Ok(())
    }

    pub async fn patch_device(
        &self,
        device_id: &str,
        tenant_id: Option<i64>,
        patch: &PatchDeviceRequest,
    ) -> Result<()> {
        validate_overrides(
            &self.cfg,
            patch.ttl_secs,
            patch.refresh_before_secs,
            patch.overlap_secs,
        )?;
        let device = self
            .get_device(device_id)
            .await?
            .ok_or_else(|| DeviceError::NotFound("device not found".into()))?;
        if let Some(tid) = tenant_id
            && device.tenant_id != tid
        {
            return Err(DeviceError::NotFound("device not found".into()));
        }
        let ttl = patch.ttl_secs.or(device.ttl_secs);
        let refresh = patch.refresh_before_secs.or(device.refresh_before_secs);
        let overlap = patch.overlap_secs.or(device.overlap_secs);
        self.db
            .execute(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "UPDATE sys_device SET ttl_secs = $1, refresh_before_secs = $2, overlap_secs = $3 \
                 WHERE id = $4",
                vec![
                    v_opt_i64(ttl),
                    v_opt_i64(refresh),
                    v_opt_i64(overlap),
                    v_str(device_id),
                ],
            ))
            .await?;
        Ok(())
    }

    // ------------------------------------------------------------
    // Nonce replay cache
    // ------------------------------------------------------------

    /// Ghi nhận nonce vào Postgres (`sys_device_nonce`); trả `true` nếu nonce
    /// đã tồn tại trong cửa sổ (replay). MULTIPLE process/replica cùng thấy,
    /// và cache sống qua restart trong cửa sổ — khác cache RAM cũ.
    /// Chỉ gọi sau khi chữ ký hợp lệ (xem verify.rs) để kẻ giả mạo không thể
    /// chiếm nonce của thiết bị thật.
    pub async fn record_nonce(
        &self,
        device_id: &str,
        nonce: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        self.db
            .execute(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "DELETE FROM sys_device_nonce WHERE expires_at <= $1",
                vec![v_dt(now)],
            ))
            .await?;
        let expiry = now + Duration::seconds(self.cfg.nonce_window_secs);
        let inserted = self
            .db
            .execute(Statement::from_sql_and_values(
                DatabaseBackend::Postgres,
                "INSERT INTO sys_device_nonce (device_id, nonce, expires_at) VALUES ($1,$2,$3) \
                 ON CONFLICT (device_id, nonce) DO NOTHING",
                vec![v_str(device_id), v_str(nonce), v_dt(expiry)],
            ))
            .await?;
        Ok(inserted.rows_affected() == 0)
    }

    pub fn server_secret_from_key(&self, key: &DeviceKeyRow) -> Result<[u8; 32]> {
        let aad = format!("device:{}:{}", key.device_id, key.version);
        open_secret(&self.master, &aad, &key.server_sign_priv_enc)
    }

    pub fn server_enc_secret_from_key(&self, key: &DeviceKeyRow) -> Result<[u8; 32]> {
        let aad = format!("device:{}:{}", key.device_id, key.version);
        open_secret(&self.master, &aad, &key.server_enc_priv_enc)
    }
}

// ------------------------------------------------------------------
// helpers
// ------------------------------------------------------------------

fn validate_overrides(
    cfg: &DeviceConfig,
    ttl: Option<i64>,
    refresh: Option<i64>,
    overlap: Option<i64>,
) -> Result<()> {
    if let Some(t) = ttl
        && (t <= 0 || t > cfg.max_ttl_secs)
    {
        return Err(DeviceError::InvalidRequest(format!(
            "ttl_secs must be in 1..={}",
            cfg.max_ttl_secs
        )));
    }
    if let Some(r) = refresh
        && r < 0
    {
        return Err(DeviceError::InvalidRequest(
            "refresh_before_secs must be >= 0".into(),
        ));
    }
    if let Some(o) = overlap
        && o < 0
    {
        return Err(DeviceError::InvalidRequest(
            "overlap_secs must be >= 0".into(),
        ));
    }
    Ok(())
}

/// Scope được phép cấp cho device. Fail-closed: scope lạ bị từ chối ngay lúc
/// approve thay vì tạo device không dùng được scope nào.
const ALLOWED_DEVICE_SCOPES: &[&str] = &["price:write"];

fn validate_scopes(scopes: &[String]) -> Result<()> {
    if scopes.is_empty() {
        return Err(DeviceError::InvalidRequest(
            "at least one scope is required".into(),
        ));
    }
    for scope in scopes {
        if !ALLOWED_DEVICE_SCOPES.contains(&scope.as_str()) {
            return Err(DeviceError::InvalidRequest(format!(
                "unknown device scope: {scope}"
            )));
        }
    }
    Ok(())
}

fn normalize_scopes(scopes: &[String]) -> Vec<String> {
    let mut out: Vec<String> = scopes
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    out.sort();
    out.dedup();
    out
}

fn seal_secret(master: &MasterKey, aad: &str, secret: &[u8; 32]) -> Result<Vec<u8>> {
    Ok(seal(master, aad.as_bytes(), secret)?)
}

fn open_secret(master: &MasterKey, aad: &str, blob: &[u8]) -> Result<[u8; 32]> {
    let bytes = open(master, aad.as_bytes(), blob)?;
    to_arr32(&bytes, "sealed secret")
}

fn to_arr32(bytes: &[u8], what: &str) -> Result<[u8; 32]> {
    if bytes.len() != 32 {
        return Err(DeviceError::InvalidKey(format!(
            "{what} must be 32 bytes, got {}",
            bytes.len()
        )));
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(bytes);
    Ok(out)
}

fn random_b64(len: usize) -> String {
    let mut bytes = vec![0u8; len];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(&bytes)
}

fn random_user_code() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut bytes = [0u8; 8];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    bytes
        .iter()
        .map(|b| ALPHABET[(*b as usize) % ALPHABET.len()] as char)
        .collect()
}

fn device_from_row(row: QueryResult) -> Result<DeviceRow> {
    let scopes_text: String = row.try_get("", "scopes").unwrap_or_else(|_| "[]".into());
    let scopes: Vec<String> = serde_json::from_str(&scopes_text).unwrap_or_default();
    Ok(DeviceRow {
        id: row.try_get("", "id")?,
        tenant_id: row.try_get("", "tenant_id")?,
        name: row.try_get("", "name")?,
        status: row.try_get("", "status")?,
        scopes,
        approved_by: row.try_get("", "approved_by")?,
        current_key_version: row.try_get("", "current_key_version")?,
        ttl_secs: row.try_get("", "ttl_secs")?,
        refresh_before_secs: row.try_get("", "refresh_before_secs")?,
        overlap_secs: row.try_get("", "overlap_secs")?,
        refresh_at: row.try_get("", "refresh_at")?,
        expires_at: row.try_get("", "expires_at")?,
        last_used_at: row.try_get("", "last_used_at")?,
        created_at: row.try_get("", "created_at")?,
    })
}

fn key_from_row(row: QueryResult) -> Result<DeviceKeyRow> {
    let client_sign: Vec<u8> = row.try_get("", "client_sign_pub")?;
    let client_enc: Vec<u8> = row.try_get("", "client_enc_pub")?;
    let server_sign: Vec<u8> = row.try_get("", "server_sign_pub")?;
    let server_enc: Vec<u8> = row.try_get("", "server_enc_pub")?;
    Ok(DeviceKeyRow {
        device_id: row.try_get("", "device_id")?,
        version: row.try_get("", "version")?,
        client_sign_pub: to_arr32(&client_sign, "client_sign_pub")?,
        client_enc_pub: to_arr32(&client_enc, "client_enc_pub")?,
        server_sign_pub: to_arr32(&server_sign, "server_sign_pub")?,
        server_enc_pub: to_arr32(&server_enc, "server_enc_pub")?,
        server_sign_priv_enc: row.try_get("", "server_sign_priv_enc")?,
        server_enc_priv_enc: row.try_get("", "server_enc_priv_enc")?,
        status: row.try_get("", "status")?,
        not_before: row.try_get("", "not_before")?,
        expires_at: row.try_get("", "expires_at")?,
        overlap_until: row.try_get("", "overlap_until")?,
    })
}

fn v_str(s: &str) -> Value {
    Value::String(Some(Box::new(s.to_string())))
}

fn v_bytes(b: &[u8]) -> Value {
    Value::Bytes(Some(Box::new(b.to_vec())))
}

fn v_i64(v: i64) -> Value {
    Value::BigInt(Some(v))
}

fn v_opt_i64(v: Option<i64>) -> Value {
    Value::BigInt(v)
}

fn v_dt(dt: DateTime<Utc>) -> Value {
    Value::ChronoDateTimeUtc(Some(Box::new(dt)))
}
