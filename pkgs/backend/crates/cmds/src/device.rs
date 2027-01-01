//! `backend device` — CLI cho device key auth.
//!
//! - `enroll`: sinh khóa cục bộ, gọi `/api/oauth/v1/device/pair`, in
//!   `user_code` cho admin duyệt (`POST /api/admin/v1/devices/pair/approve`),
//!   poll tới khi được cấp certificate, lưu credential mode 0600.
//! - `status`: in trạng thái credential (hạn, lần rotate kế tiếp).
//! - `rotate`: xoay khóa thủ công.
//! - `call`: gửi HTTP request đã ký device tới server.
//! - `sign`: in các header đã ký để script ngoài (curl/Python) dùng.
//! - `auto-rotate`: chạy nền, tự rotate khi tới `refresh_at`.

use std::path::PathBuf;
use std::time::Duration;

use chrono::Utc;

use device::client::{
    CredentialFile, DeviceClient, default_credential_path, load_credential, save_credential,
};

pub struct EnrollArgs {
    pub server: String,
    pub name: String,
    pub credential: Option<PathBuf>,
    pub interval_secs: u64,
}

pub async fn enroll(args: EnrollArgs) -> Result<(), Box<dyn std::error::Error>> {
    let path = args.credential.unwrap_or_else(default_credential_path);
    let client = DeviceClient::new(&args.server)?;
    let (info, device_code, keys) = client.start_pair(&args.name).await?;
    println!(
        "Open this URL and give the code to an admin to approve:\n  {}{}\n  user_code: {}  (pair_id: {}, expires_in: {}s)",
        client.server(),
        info.verification_uri,
        info.user_code,
        info.pair_id,
        info.expires_in
    );
    let cred = device::client::wait_for_approval(
        &client,
        &info.pair_id,
        &device_code,
        &info.server_enc_pub,
        &info.server_sign_pub,
        &keys,
        args.interval_secs.max(1),
    )
    .await?;
    save_credential(&path, &cred)?;
    println!(
        "Enrolled device {} (tenant {}, key version {}) -> {}",
        cred.device_id,
        cred.tenant_id,
        cred.version,
        path.display()
    );
    Ok(())
}

pub fn status(credential: Option<PathBuf>) -> Result<(), Box<dyn std::error::Error>> {
    let path = credential.unwrap_or_else(default_credential_path);
    let cred = load_credential(&path)?;
    let now = Utc::now();
    println!("device_id : {}", cred.device_id);
    println!("tenant_id : {}", cred.tenant_id);
    println!("version   : {}", cred.version);
    println!("scopes    : {}", cred.scopes.join(", "));
    println!("refresh_at: {}", cred.refresh_at);
    println!("expires_at: {}", cred.expires_at);
    println!(
        "state     : {}",
        if device::client::is_expired(&cred, now) {
            "EXPIRED (re-enroll required)"
        } else if device::client::should_rotate(&cred, now) {
            "ROTATE DUE"
        } else {
            "active"
        }
    );
    Ok(())
}

pub async fn rotate(credential: Option<PathBuf>) -> Result<(), Box<dyn std::error::Error>> {
    let path = credential.unwrap_or_else(default_credential_path);
    let cred = load_credential(&path)?;
    let server = cred
        .server
        .clone()
        .ok_or("credential has no server URL; re-enroll with `backend device enroll`")?;
    let client = DeviceClient::new(&server)?;
    let next = client.rotate(&cred).await?;
    save_credential(&path, &next)?;
    println!(
        "Rotated device {} to key version {} (expires {})",
        next.device_id, next.version, next.expires_at
    );
    Ok(())
}

pub async fn auto_rotate(
    credential: Option<PathBuf>,
    check_interval_secs: u64,
) -> Result<(), Box<dyn std::error::Error>> {
    let path = credential.unwrap_or_else(default_credential_path);
    loop {
        let mut cred = load_credential(&path)?;
        let server = cred
            .server
            .clone()
            .ok_or("credential has no server URL; re-enroll first")?;
        let client = DeviceClient::new(&server)?;
        match client.maybe_rotate(&path, &mut cred).await {
            Ok(true) => eprintln!(
                "rotated device {} to key version {}",
                cred.device_id, cred.version
            ),
            Ok(false) => {}
            Err(e) => eprintln!("auto-rotate: {e}"),
        }
        tokio::time::sleep(Duration::from_secs(check_interval_secs.max(1))).await;
    }
}

pub async fn call(
    credential: Option<PathBuf>,
    method: &str,
    path_and_query: &str,
    body: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let path = credential.unwrap_or_else(default_credential_path);
    let cred = load_credential(&path)?;
    let server = cred
        .server
        .clone()
        .ok_or("credential has no server URL; re-enroll first")?;
    let client = DeviceClient::new(&server)?;
    let (status, bytes) = client.call(&cred, method, path_and_query, body).await?;
    println!("{}", status);
    println!("{}", String::from_utf8_lossy(&bytes));
    Ok(())
}

pub fn sign(
    credential: Option<PathBuf>,
    method: &str,
    path_and_query: &str,
    body: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let path = credential.unwrap_or_else(default_credential_path);
    let cred: CredentialFile = load_credential(&path)?;
    let ts = Utc::now().timestamp();
    let nonce = device::verify::random_nonce();
    let headers = device::client::sign_request(&cred, method, path_and_query, body, ts, &nonce)?;
    for (name, value) in headers.to_pairs() {
        println!("{name}: {value}");
    }
    Ok(())
}
