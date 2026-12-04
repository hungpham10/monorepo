use std::fmt;
use std::io::{Error, ErrorKind};
use std::sync::Arc;
use std::time::Duration;

use amqprs::connection::{Connection as StreamClient, OpenConnectionArguments};
use aws_config::{
    BehaviorVersion, Region, meta::region::RegionProviderChain, timeout::TimeoutConfig,
};
use aws_sdk_s3::Client as S3Client;
use redis::Client as CacheClient;
use redis::aio::MultiplexedConnection;
use sea_orm::{ConnectOptions, Database, DatabaseConnection as DbClient};
use secret::Secret;
use url::Url;

/// Không derive `Clone`: SeaORM tắt `Clone` cho `DatabaseConnection` khi một
/// crate trong workspace bật feature `mock` (dev-dependency). Chia sẻ resolver
/// qua `Arc` thay vì clone.
pub struct Resolver {
    streams: Vec<Arc<StreamClient>>,
    caches: Vec<MultiplexedConnection>,
    dbs: Vec<DbClient>,
    s3_client: Arc<S3Client>,
}

impl fmt::Debug for Resolver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Resolver")
            .field("streams_count", &self.streams.len())
            .field("caches_count", &self.caches.len())
            .field("dbs_count", &self.dbs.len())
            .finish()
    }
}

/// Chọn shard theo `tenant_id`, an toàn với `len == 0` và `tenant_id` âm.
///
/// `tenant_id.rem_euclid(len)` luôn nằm trong `[0, len)` nên index hợp lệ.
fn shard_index(len: usize, tenant_id: i64, what: &str) -> usize {
    assert!(len > 0, "resolver: no {what} configured");
    tenant_id.rem_euclid(len as i64) as usize
}

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_default()
}

/// Log SQLx chỉ khi bật tường minh (`SQLX_LOGGING=1`), tránh log query ở production.
fn sqlx_logging() -> bool {
    matches!(
        env("SQLX_LOGGING").to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

impl Resolver {
    pub async fn new(secret: Arc<Secret>) -> Result<Self, Error> {
        if !sqlx_logging() {
            log::debug!("resolver: SQLx logging disabled (set SQLX_LOGGING=1 to enable)");
        }

        let mut streams = Vec::new();
        let mut caches = Vec::new();
        let mut dbs = Vec::new();

        let mysql_host = env("MYSQL_HOST");
        let mysql_port = env("MYSQL_PORT");
        let mysql_password = env("MYSQL_PASSWORD");
        let mysql_user = env("MYSQL_USER");
        let mysql_db = env("MYSQL_DATABASE");

        let db_dsn = secret.get("DB_DSN", "/").await.ok().unwrap_or_else(|| {
            if mysql_host.is_empty() || mysql_db.is_empty() {
                String::new()
            } else {
                format!(
                    "mysql://{}:{}@{}:{}/{}",
                    mysql_user, mysql_password, mysql_host, mysql_port, mysql_db,
                )
            }
        });

        for dsn in db_dsn
            .split(',')
            .map(str::trim)
            .filter(|dsn| !dsn.is_empty())
        {
            let mut opt = ConnectOptions::new(dsn.to_string());

            opt.max_connections(10)
                .min_connections(1)
                .connect_timeout(Duration::from_secs(300))
                .acquire_timeout(Duration::from_secs(30))
                .idle_timeout(Duration::from_secs(30))
                .max_lifetime(Duration::from_secs(120))
                .sqlx_logging(sqlx_logging())
                .sqlx_logging_level(log::LevelFilter::Info);

            let conn = Database::connect(opt).await.map_err(|error| {
                Error::other(format!("Connect to database {dsn} failed: {error}"))
            })?;

            dbs.push(conn);
        }

        if dbs.is_empty() {
            return Err(Error::new(
                ErrorKind::NotFound,
                "resolver: no database configured (DB_DSN or MYSQL_* is empty)",
            ));
        }

        let s3_endpoint = secret
            .get("S3_ENDPOINT", "/")
            .await
            .ok()
            .unwrap_or_default();
        let s3_region = secret.get("S3_REGION", "/").await.ok().unwrap_or_default();
        let s3_client = Arc::new(S3Client::new(
            &(aws_config::defaults(BehaviorVersion::latest())
                .timeout_config(
                    TimeoutConfig::builder()
                        .operation_timeout(Duration::from_secs(30))
                        .operation_attempt_timeout(Duration::from_millis(10000))
                        .build(),
                )
                .region(
                    RegionProviderChain::first_try(Region::new(s3_region.clone()))
                        .or_default_provider(),
                )
                .endpoint_url(s3_endpoint)
                .load()
                .await),
        ));

        let redis_host = env("REDIS_HOST");
        let redis_port = env("REDIS_PORT");
        let redis_password = env("REDIS_PASSWORD");
        let redis_username = env("REDIS_USERNAME");

        let redis_dsn = secret.get("REDIS_DSN", "/").await.ok().unwrap_or_else(|| {
            if redis_host.is_empty() || redis_port.is_empty() {
                String::new()
            } else {
                format!("redis://{redis_username}:{redis_password}@{redis_host}:{redis_port}")
            }
        });

        for dsn in redis_dsn
            .split(',')
            .map(str::trim)
            .filter(|dsn| !dsn.is_empty())
        {
            let client = CacheClient::open(dsn).map_err(|error| {
                Error::other(format!("New redis client to {dsn} failed: {error}"))
            })?;

            let conn = client
                .get_multiplexed_async_connection()
                .await
                .map_err(|error| Error::other(format!("Connect to {dsn} failed: {error}")))?;

            caches.push(conn);
        }

        // MQ là optional: thiếu `LAVINMQ_DSN` thì bỏ qua, không làm hỏng resolver.
        let mq_dsn = secret
            .get("LAVINMQ_DSN", "/")
            .await
            .ok()
            .unwrap_or_default();
        for dsn in mq_dsn
            .split(',')
            .map(str::trim)
            .filter(|dsn| !dsn.is_empty())
        {
            let parsed = Url::parse(dsn).map_err(|error| {
                Error::new(
                    ErrorKind::InvalidInput,
                    format!("Invalid LAVINMQ_DSN: {error}"),
                )
            })?;

            let host = parsed
                .host_str()
                .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "Invalid LAVINMQ_DSN: host"))?;
            let password = parsed.password().ok_or_else(|| {
                Error::new(ErrorKind::InvalidInput, "Invalid LAVINMQ_DSN: password")
            })?;

            let mut args = OpenConnectionArguments::new(
                host,
                parsed.port().unwrap_or(5672),
                parsed.username(),
                password,
            );

            args.virtual_host(parsed.path().trim_start_matches('/'));
            streams.push(Arc::new(StreamClient::open(&args).await.map_err(
                |error| {
                    Error::new(
                        ErrorKind::InvalidInput,
                        format!("Failed to connect to AMQP server: {error}"),
                    )
                },
            )?));
        }

        Ok(Self {
            caches,
            streams,
            dbs,
            s3_client,
        })
    }

    pub fn cache(&self, tenant_id: i64) -> MultiplexedConnection {
        self.caches[shard_index(self.caches.len(), tenant_id, "cache")].clone()
    }

    pub fn database(&self, tenant_id: i64) -> &DbClient {
        &self.dbs[shard_index(self.dbs.len(), tenant_id, "database")]
    }

    pub fn databases(&self) -> &[DbClient] {
        &self.dbs
    }

    pub fn stream(&self, tenant_id: i64) -> (usize, &Arc<StreamClient>) {
        let sharding_id = shard_index(self.streams.len(), tenant_id, "stream");

        (sharding_id, &self.streams[sharding_id])
    }

    pub fn streams(&self) -> &[Arc<StreamClient>] {
        &self.streams
    }

    pub fn s3(&self) -> Arc<S3Client> {
        self.s3_client.clone()
    }
}
