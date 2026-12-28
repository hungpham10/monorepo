//! S3 object access shared by the public image route (`/img/<src>`) and the
//! admin file endpoints.
//!
//! The bucket is private: the public edge only ever sees `/img/<src>`, and the
//! backend is the component that resolves `src` → S3 key through the tenant
//! filemap (`bundle::FileRule`). Nothing here accepts a bucket, a key or a
//! prefix from the request.

use std::time::Duration;

use aws_config::timeout::TimeoutConfig;
use aws_sdk_s3::Client as S3Client;
use aws_sdk_s3::primitives::ByteStream;
use secret::Secret;

/// A single streamed object.
pub struct Object {
    pub body: ByteStream,
    pub content_type: String,
}

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("object storage is not configured")]
    NotConfigured,
    #[error("object storage error: {0}")]
    Aws(String),
}

/// Object storage contract used by the image and admin routes. Mocked in
/// tests so resolution/security logic is tested without AWS.
#[async_trait::async_trait]
pub trait ObjectStore: Send + Sync {
    /// Fetch `key`; `None` when the bucket does not hold it.
    async fn get(&self, key: &str) -> Option<Object>;

    /// Create or overwrite `key` with `body` and `content_type`.
    async fn put(&self, key: &str, body: Vec<u8>, content_type: &str) -> Result<(), StorageError>;

    /// Remove `key` (idempotent when the object does not exist).
    async fn delete(&self, key: &str) -> Result<(), StorageError>;

    /// List keys under `prefix` (all pages, sorted).
    async fn list(&self, prefix: &str) -> Result<Vec<String>, StorageError>;
}

pub struct S3Store {
    client: S3Client,
    bucket: String,
}

/// Resolve an S3 setting: env first (non-empty), then Infisical path `/`.
///
/// `Secret::force` also caches the value into process env, so later code
/// sees the same value. Returns `None` when neither source has it.
async fn secret_value(secret: &Secret, keys: &[&str]) -> Option<String> {
    // Env wins for any alias; only then try Infisical for the same aliases.
    for key in keys {
        if let Ok(value) = std::env::var(key) {
            let value = value.trim().to_string();
            if !value.is_empty() {
                return Some(value);
            }
        }
    }
    for key in keys {
        if let Ok(value) = secret.force(key, "/").await {
            let value = value.trim().to_string();
            if !value.is_empty() {
                return Some(value);
            }
        }
    }
    None
}

fn truthy(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

impl S3Store {
    pub fn new(client: S3Client, bucket: String) -> Self {
        Self { client, bucket }
    }

    /// Build a store from environment + optional Infisical lazy lookup.
    ///
    /// Supported variables:
    /// - bucket: `S3_BUCKET` (aliases `CDN_BUCKET`, `AWS_S3_BUCKET`)
    /// - region: `S3_REGION` (aliases `AWS_REGION`, `AWS_DEFAULT_REGION`),
    ///   defaults to `us-east-1`
    /// - endpoint: `S3_ENDPOINT` (aliases `AWS_ENDPOINT_URL_S3`,
    ///   `AWS_ENDPOINT_URL`) for S3-compatible services (MinIO, R2, …).
    ///   A custom endpoint defaults to path-style addressing.
    /// - credentials: `S3_ACCESS_KEY_ID` / `S3_SECRET_KEY` (aliases
    ///   `S3_ACCESS_KEY`, `S3_SECRET_ACCESS_KEY`) or the standard AWS
    ///   credential provider chain (`AWS_ACCESS_KEY_ID`, IAM role, …).
    /// - path style: `S3_FORCE_PATH_STYLE` (`1`/`true`/`yes`/`on`).
    ///
    /// Env wins for every key. Missing keys are fetched from Infisical path
    /// `/` via `Secret::force` and cached into env. Returns `None` when no
    /// bucket is configured; callers then keep the image route mounted and
    /// serve the default image instead of 404.
    pub async fn from_env_with_secret(secret: &Secret) -> Option<S3Store> {
        let bucket = secret_value(secret, &["S3_BUCKET", "CDN_BUCKET", "AWS_S3_BUCKET"]).await?;
        let region = secret_value(secret, &["S3_REGION", "AWS_REGION", "AWS_DEFAULT_REGION"])
            .await
            .unwrap_or_else(|| "us-east-1".to_string());
        let endpoint = secret_value(
            secret,
            &["S3_ENDPOINT", "AWS_ENDPOINT_URL_S3", "AWS_ENDPOINT_URL"],
        )
        .await;

        let timeouts = TimeoutConfig::builder()
            .operation_timeout(Duration::from_secs(30))
            .operation_attempt_timeout(Duration::from_secs(10))
            .build();

        let mut loader = aws_config::defaults(aws_config::BehaviorVersion::latest())
            .region(aws_sdk_s3::config::Region::new(region));
        loader = loader.timeout_config(timeouts);

        if let Some(endpoint) = endpoint.as_deref() {
            loader = loader.endpoint_url(endpoint);
        }

        let access_key = secret_value(secret, &["S3_ACCESS_KEY_ID", "S3_ACCESS_KEY"]).await;
        let secret_key = secret_value(
            secret,
            &["S3_SECRET_KEY", "S3_SECRET_ACCESS_KEY", "S3_SECRET"],
        )
        .await;
        if let (Some(access_key), Some(secret_key)) = (access_key, secret_key) {
            let session_token =
                secret_value(secret, &["S3_SESSION_TOKEN", "AWS_SESSION_TOKEN"]).await;
            loader = loader.credentials_provider(aws_sdk_s3::config::Credentials::new(
                access_key,
                secret_key,
                session_token,
                None,
                "env",
            ));
        }

        let shared = loader.load().await;
        let mut config = aws_sdk_s3::config::Builder::from(&shared);
        let force_path_style = secret_value(secret, &["S3_FORCE_PATH_STYLE"])
            .await
            .map(|v| truthy(&v))
            .unwrap_or_else(|| endpoint.is_some());
        if force_path_style {
            config = config.force_path_style(true);
        }
        let client = S3Client::from_conf(config.build());
        Some(S3Store::new(client, bucket))
    }

    /// Build a store from environment only (no Infisical lookup).
    ///
    /// Retained for tests/local tools and callers that intentionally want
    /// env-only behavior. Use [`S3Store::from_env_with_secret`] in the
    /// server/admin so S3 settings can come from Infisical lazily.
    pub async fn from_env() -> Option<S3Store> {
        let stateless = Secret::stateless();
        Self::from_env_with_secret(&stateless).await
    }
}

#[async_trait::async_trait]
impl ObjectStore for S3Store {
    async fn get(&self, key: &str) -> Option<Object> {
        let out = match self
            .client
            .get_object()
            .bucket(&self.bucket)
            .key(key)
            .send()
            .await
        {
            Ok(out) => out,
            Err(err) => {
                eprintln!("image: S3 get_object failed for key {key} ({err})");
                return None;
            }
        };
        let content_type = out
            .content_type
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| guess_content_type(key));
        Some(Object {
            body: out.body,
            content_type,
        })
    }

    async fn put(&self, key: &str, body: Vec<u8>, content_type: &str) -> Result<(), StorageError> {
        self.client
            .put_object()
            .bucket(&self.bucket)
            .key(key)
            .content_type(content_type)
            .body(ByteStream::from(body))
            .send()
            .await
            .map_err(|err| StorageError::Aws(err.to_string()))?;
        Ok(())
    }

    async fn delete(&self, key: &str) -> Result<(), StorageError> {
        self.client
            .delete_object()
            .bucket(&self.bucket)
            .key(key)
            .send()
            .await
            .map_err(|err| StorageError::Aws(err.to_string()))?;
        Ok(())
    }

    async fn list(&self, prefix: &str) -> Result<Vec<String>, StorageError> {
        let mut keys = Vec::new();
        let mut continuation_token: Option<String> = None;
        loop {
            let mut req = self
                .client
                .list_objects_v2()
                .bucket(&self.bucket)
                .prefix(prefix);
            if let Some(token) = continuation_token.as_deref() {
                req = req.continuation_token(token);
            }
            let out = req
                .send()
                .await
                .map_err(|err| StorageError::Aws(err.to_string()))?;
            for obj in out.contents() {
                if let Some(key) = obj.key() {
                    keys.push(key.to_string());
                }
            }
            if out.is_truncated() == Some(true) {
                continuation_token = out.next_continuation_token().map(str::to_string);
                if continuation_token.is_none() {
                    break;
                }
            } else {
                break;
            }
        }
        keys.sort();
        Ok(keys)
    }
}

/// Content-Type by extension, with `application/octet-stream` as fallback so a
/// wrong guess is never served as HTML/text.
pub fn guess_content_type(key: &str) -> String {
    let ext = key
        .rsplit_once('.')
        .map(|(_, ext)| ext)
        .unwrap_or("")
        .to_ascii_lowercase();
    let mime = match ext.as_str() {
        "avif" => "image/avif",
        "webp" => "image/webp",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webm" => "video/webm",
        "mp4" => "video/mp4",
        _ => "application/octet-stream",
    };
    mime.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guesses_image_content_types() {
        assert_eq!(guess_content_type("a.webp"), "image/webp");
        assert_eq!(guess_content_type("a.JPEG"), "image/jpeg");
        assert_eq!(guess_content_type("a.avif"), "image/avif");
        assert_eq!(guess_content_type("a.svg"), "image/svg+xml");
        assert_eq!(guess_content_type("noext"), "application/octet-stream");
    }
}
