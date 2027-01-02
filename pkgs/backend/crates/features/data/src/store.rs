//! Catalog persistence — the DB is the source of truth (`docs/08 §3.8`,
//! `docs/09 §7.1` decision B-lite).
//!
//! Two stores behind one trait:
//! - [`PgCatalogStore`]: production Postgres (`sys_catalog_batch*` staging,
//!   `sys_catalog_version`/`sys_catalog_doc`/`sys_catalog_meta` published).
//!   Raw SQL on purpose — JSONB payloads, the per-tenant advisory lock and
//!   bulk staging inserts fit poorly in entities (precedent:
//!   `tenant::store`Statement ping`). JSON is bound as text and cast
//!   (`$n::jsonb`) / read back with `::text`, so no `with-json` sea-orm
//!   feature is needed.
//! - [`MemoryCatalogStore`]: same semantics in RAM, for tests and for
//!   running without `DB_DSN` (legacy `DATABASE_URL` fallback; ingest routes
//!   then stay unmounted).
//!
//! Publish is serialized per tenant (`pg_advisory_xact_lock(tenant_id)`)
//! and flips `active` in one transaction: readers never see a torn state,
//! and rollback is flipping `active` back.

use std::collections::HashMap;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use rand::RngCore;
use sea_orm::sea_query::Value;
use sea_orm::{
    ConnectionTrait, Database, DatabaseBackend, DatabaseConnection, ExecResult, QueryResult,
    Statement, TransactionTrait,
};
use tokio::sync::Mutex;

use crate::snapshot::Snapshot;
use crate::source::{RawSheets, normalize_header, rows_from_values};

/// The five ingest tabs (fixed, `docs/08 §3`).
pub const TABS: [&str; 5] = ["products", "nutrition", "filters", "navigation", "site"];

/// One pushed chunk: a values grid, header row first. Every chunk repeats
/// the header; the store verifies later chunks agree with the first.
pub type Chunk = Vec<Vec<String>>;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("batch not found or expired")]
    BatchNotFound,
    #[error("unknown tab {0}")]
    UnknownTab(String),
    #[error("empty chunk for tab {tab}")]
    EmptyChunk { tab: String },
    #[error("duplicate chunk {chunk_idx} for tab {tab} with different content")]
    DuplicateChunk { tab: String, chunk_idx: i32 },
    #[error("header mismatch for tab {tab}")]
    HeaderMismatch { tab: String },
    #[error("database error: {0}")]
    Db(String),
    #[error("corrupt stored catalog: {0}")]
    Corrupt(String),
}

pub type StoreResult<T> = Result<T, StoreError>;

fn db_err(e: sea_orm::DbErr) -> StoreError {
    StoreError::Db(e.to_string())
}

/// Handle returned by `create_batch`: the client-facing batch token
/// (unguessable; every ingest call is still HMAC-signed).
#[derive(Debug, Clone)]
pub struct BatchHandle {
    pub batch_token: String,
    pub expires_at: DateTime<Utc>,
}

/// Result of a successful publish.
#[derive(Debug, Clone)]
pub struct PublishOutcome {
    pub version_id: i64,
    pub data_version: String,
    pub generated_at: DateTime<Utc>,
}

/// The active published catalog, as stored (enough to rebuild a
/// [`Snapshot`]).
#[derive(Debug, Clone)]
pub struct ActiveCatalog {
    pub version_id: i64,
    pub data_version: String,
    pub generated_at: DateTime<Utc>,
    pub products: Vec<catalog::Product>,
    pub filters: Vec<catalog::FilterCategory>,
    pub navigation: Vec<catalog::NavigationItem>,
    pub site_info: catalog::SiteInfo,
}

impl ActiveCatalog {
    pub fn into_snapshot(self) -> Snapshot {
        Snapshot::new(
            self.data_version,
            self.generated_at,
            self.products,
            self.filters,
            self.navigation,
            self.site_info,
        )
    }
}

/// Normalized header cells of a chunk (trim + lowercase, as
/// [`rows_from_values`] applies), for cross-chunk comparison.
fn normalized_header(values: &Chunk) -> Vec<String> {
    values
        .first()
        .map(|row| row.iter().map(|h| normalize_header(h)).collect())
        .unwrap_or_default()
}

fn validate_tab(tab: &str) -> StoreResult<()> {
    if TABS.contains(&tab) {
        Ok(())
    } else {
        Err(StoreError::UnknownTab(tab.to_string()))
    }
}

/// Rebuild the five tab sets from staged chunks: per tab, chunk 0's grid
/// (header + rows) followed by later chunks' data rows (their repeated
/// headers were verified at append time and are dropped here).
pub fn raw_sheets_from_chunks(chunks: &[(String, i32, Chunk)]) -> RawSheets {
    let mut out = RawSheets::default();
    for tab in TABS {
        let mut mine: Vec<&(String, i32, Chunk)> = chunks.iter().filter(|c| c.0 == tab).collect();
        mine.sort_by_key(|c| c.1);
        let mut grid: Vec<Vec<String>> = Vec::new();
        for (i, (_, _, values)) in mine.iter().enumerate() {
            if i == 0 {
                grid.extend(values.iter().cloned());
            } else {
                grid.extend(values.iter().skip(1).cloned());
            }
        }
        let rows = rows_from_values(&grid);
        match tab {
            "products" => out.products = rows,
            "nutrition" => out.nutrition = rows,
            "filters" => out.filters = rows,
            "navigation" => out.navigation = rows,
            "site" => out.site = rows,
            _ => unreachable!("TABS is exhaustive"),
        }
    }
    out
}

fn new_batch_token() -> String {
    let mut bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut bytes);
    let mut token = String::with_capacity(32);
    for b in bytes {
        token.push_str(&format!("{b:02x}"));
    }
    token
}

/// Catalog staging + publish surface. Implementations must give
/// `append_chunk` its idempotency guarantee (same chunk index + same
/// content → success, no duplicate rows) so Apps Script retries are safe.
#[async_trait]
pub trait CatalogStore: Send + Sync {
    /// Open a staging batch expiring after `ttl`.
    async fn create_batch(
        &self,
        tenant_id: i64,
        source_label: &str,
        ttl: Duration,
    ) -> StoreResult<BatchHandle>;
    /// Append one chunk; returns the tab's total data-row count afterwards.
    async fn append_chunk(
        &self,
        batch_token: &str,
        tab: &str,
        chunk_idx: i32,
        values: Chunk,
    ) -> StoreResult<usize>;
    /// Rebuild the staged tab sets. `BatchNotFound` when unknown/expired.
    async fn load_batch(&self, batch_token: &str) -> StoreResult<RawSheets>;
    /// Mark a staging batch validated (does not publish anything).
    async fn mark_validated(&self, batch_token: &str) -> StoreResult<()>;
    /// Atomically publish: insert version/docs/meta (idempotent on the
    /// content hash), flip `active`, drop the staging batch. `snapshot`
    /// is already normalized + versioned by the caller.
    async fn publish_batch(
        &self,
        tenant_id: i64,
        batch_token: &str,
        snapshot: &Snapshot,
    ) -> StoreResult<PublishOutcome>;
    /// Abort + drop a staging batch. `false` when it did not exist.
    async fn abort_batch(&self, batch_token: &str) -> StoreResult<bool>;
    /// The tenant's active published catalog, if any.
    async fn load_active(&self, tenant_id: i64) -> StoreResult<Option<ActiveCatalog>>;
    /// Drop expired staging batches for one tenant; returns the count.
    async fn gc_expired(&self, tenant_id: i64) -> StoreResult<usize>;
}

// ---------------------------------------------------------------------------
// Postgres
// ---------------------------------------------------------------------------

pub struct PgCatalogStore {
    db: DatabaseConnection,
}

impl PgCatalogStore {
    pub async fn connect(url: &str) -> StoreResult<Self> {
        // Bounded pool for the low connection ceiling on production Postgres.
        let mut opt = sea_orm::ConnectOptions::new(url.to_string());
        opt.max_connections(4)
            .min_connections(0)
            .connect_timeout(Duration::from_secs(10))
            .acquire_timeout(Duration::from_secs(10))
            .idle_timeout(Duration::from_secs(30))
            .max_lifetime(Duration::from_secs(300));
        let db = Database::connect(opt).await.map_err(db_err)?;
        Ok(Self { db })
    }

    pub fn db(&self) -> &DatabaseConnection {
        &self.db
    }

    /// Reuse an existing connection pool (e.g. the admin service pool)
    /// instead of opening a second pool to the same database.
    pub fn from_db(db: DatabaseConnection) -> Self {
        Self { db }
    }
}

fn pg(sql: &str, values: Vec<Value>) -> Statement {
    Statement::from_sql_and_values(DatabaseBackend::Postgres, sql.to_string(), values)
}

async fn pg_exec<C: ConnectionTrait>(
    conn: &C,
    sql: &str,
    values: Vec<Value>,
) -> StoreResult<ExecResult> {
    conn.execute(pg(sql, values)).await.map_err(db_err)
}

async fn pg_one<C: ConnectionTrait>(
    conn: &C,
    sql: &str,
    values: Vec<Value>,
) -> StoreResult<Option<QueryResult>> {
    conn.query_one(pg(sql, values)).await.map_err(db_err)
}

fn cell_json(row: &[String]) -> String {
    serde_json::to_string(row).unwrap_or_else(|_| "[]".to_string())
}

fn parse_cells(text: &str) -> StoreResult<Vec<String>> {
    serde_json::from_str(text).map_err(|e| StoreError::Corrupt(e.to_string()))
}

/// `(id, status, expires_at)` for a batch token; expired counts as gone.
async fn batch_row(
    conn: &DatabaseConnection,
    batch_token: &str,
) -> StoreResult<Option<(i64, String, DateTime<Utc>)>> {
    let row = pg_one(
        conn,
        "SELECT id, status, expires_at FROM sys_catalog_batch WHERE batch_token = $1",
        vec![batch_token.into()],
    )
    .await?;
    match row {
        None => Ok(None),
        Some(row) => {
            let id: i64 = row.try_get("", "id").map_err(db_err)?;
            let status: String = row.try_get("", "status").map_err(db_err)?;
            let expires_at: DateTime<Utc> = row.try_get("", "expires_at").map_err(db_err)?;
            if expires_at <= Utc::now() || status == "published" || status == "aborted" {
                return Ok(None);
            }
            Ok(Some((id, status, expires_at)))
        }
    }
}

#[async_trait]
impl CatalogStore for PgCatalogStore {
    async fn create_batch(
        &self,
        tenant_id: i64,
        source_label: &str,
        ttl: Duration,
    ) -> StoreResult<BatchHandle> {
        let token = new_batch_token();
        let expires_at = Utc::now() + chrono::Duration::from_std(ttl).unwrap_or_default();
        pg_exec(
            &self.db,
            "INSERT INTO sys_catalog_batch (tenant_id, batch_token, status, source_label, expires_at) \
             VALUES ($1, $2, 'staging', $3, $4)",
            vec![tenant_id.into(), token.clone().into(), source_label.into(), expires_at.into()],
        )
        .await?;
        Ok(BatchHandle {
            batch_token: token,
            expires_at,
        })
    }

    async fn append_chunk(
        &self,
        batch_token: &str,
        tab: &str,
        chunk_idx: i32,
        values: Chunk,
    ) -> StoreResult<usize> {
        validate_tab(tab)?;
        if values.is_empty() || values[0].is_empty() {
            return Err(StoreError::EmptyChunk {
                tab: tab.to_string(),
            });
        }
        let Some((batch_id, _, _)) = batch_row(&self.db, batch_token).await? else {
            return Err(StoreError::BatchNotFound);
        };

        // Idempotent retry: same chunk index already staged.
        let existing = self
            .db
            .query_all(pg(
                "SELECT cells::text AS cells FROM sys_catalog_batch_row \
                 WHERE batch_id = $1 AND tab = $2 AND chunk_idx = $3 ORDER BY row_idx",
                vec![batch_id.into(), tab.into(), chunk_idx.into()],
            ))
            .await
            .map_err(db_err)?;
        if !existing.is_empty() {
            let mut prior: Chunk = Vec::with_capacity(existing.len());
            for row in &existing {
                let text: String = row.try_get("", "cells").map_err(db_err)?;
                prior.push(parse_cells(&text)?);
            }
            if prior == values {
                return self.tab_row_count(batch_id, tab).await;
            }
            return Err(StoreError::DuplicateChunk {
                tab: tab.to_string(),
                chunk_idx,
            });
        }

        // Header must agree with the tab's first chunk.
        let first_header = self
            .db
            .query_one(pg(
                "SELECT cells::text AS cells FROM sys_catalog_batch_row \
                 WHERE batch_id = $1 AND tab = $2 AND row_idx = 0 ORDER BY chunk_idx LIMIT 1",
                vec![batch_id.into(), tab.into()],
            ))
            .await
            .map_err(db_err)?;
        if let Some(row) = first_header {
            let text: String = row.try_get("", "cells").map_err(db_err)?;
            let expected = parse_cells(&text)?
                .iter()
                .map(|h| normalize_header(h))
                .collect::<Vec<_>>();
            if expected != normalized_header(&values) {
                return Err(StoreError::HeaderMismatch {
                    tab: tab.to_string(),
                });
            }
        }

        let txn = self.db.begin().await.map_err(db_err)?;
        for (row_idx, row) in values.iter().enumerate() {
            pg_exec(
                &txn,
                "INSERT INTO sys_catalog_batch_row (batch_id, tab, chunk_idx, row_idx, cells) \
                 VALUES ($1, $2, $3, $4, $5::jsonb)",
                vec![
                    batch_id.into(),
                    tab.into(),
                    chunk_idx.into(),
                    (row_idx as i32).into(),
                    cell_json(row).into(),
                ],
            )
            .await?;
        }
        txn.commit().await.map_err(db_err)?;
        self.tab_row_count(batch_id, tab).await
    }

    async fn load_batch(&self, batch_token: &str) -> StoreResult<RawSheets> {
        let Some((batch_id, _, _)) = batch_row(&self.db, batch_token).await? else {
            return Err(StoreError::BatchNotFound);
        };
        let rows = self
            .db
            .query_all(pg(
                "SELECT tab, chunk_idx, row_idx, cells::text AS cells FROM sys_catalog_batch_row \
                 WHERE batch_id = $1 ORDER BY tab, chunk_idx, row_idx",
                vec![batch_id.into()],
            ))
            .await
            .map_err(db_err)?;
        let mut chunks: Vec<(String, i32, Chunk)> = Vec::new();
        for row in &rows {
            let tab: String = row.try_get("", "tab").map_err(db_err)?;
            let chunk_idx: i32 = row.try_get("", "chunk_idx").map_err(db_err)?;
            let text: String = row.try_get("", "cells").map_err(db_err)?;
            let cells = parse_cells(&text)?;
            match chunks.last_mut() {
                Some((t, c, values)) if *t == tab && *c == chunk_idx => values.push(cells),
                _ => chunks.push((tab, chunk_idx, vec![cells])),
            }
        }
        Ok(raw_sheets_from_chunks(&chunks))
    }

    async fn mark_validated(&self, batch_token: &str) -> StoreResult<()> {
        let res = pg_exec(
            &self.db,
            "UPDATE sys_catalog_batch SET status = 'validated' \
             WHERE batch_token = $1 AND status IN ('staging', 'validated')",
            vec![batch_token.into()],
        )
        .await?;
        if res.rows_affected() == 0 {
            return Err(StoreError::BatchNotFound);
        }
        Ok(())
    }

    async fn publish_batch(
        &self,
        tenant_id: i64,
        batch_token: &str,
        snapshot: &Snapshot,
    ) -> StoreResult<PublishOutcome> {
        let Some((batch_id, _, _)) = batch_row(&self.db, batch_token).await? else {
            return Err(StoreError::BatchNotFound);
        };
        let txn = self.db.begin().await.map_err(db_err)?;
        // Serialize publishers per tenant for the whole flip.
        pg_exec(
            &txn,
            "SELECT pg_advisory_xact_lock($1)",
            vec![tenant_id.into()],
        )
        .await?;

        let inserted = pg_one(
            &txn,
            "INSERT INTO sys_catalog_version \
                 (tenant_id, data_version, generated_at, doc_count, avg_doc_len, index_format, active) \
             VALUES ($1, $2, $3, $4, $5, $6, NULL) \
             ON CONFLICT (tenant_id, data_version) DO NOTHING RETURNING id",
            vec![
                tenant_id.into(),
                snapshot.data_version.clone().into(),
                snapshot.generated_at.into(),
                (snapshot.products.len() as i32).into(),
                Value::Float(Some(snapshot.search.avg_dl())),
                (search::INDEX_FORMAT as i32).into(),
            ],
        )
        .await?;
        let (version_id, is_new) = match inserted {
            Some(row) => (row.try_get::<i64>("", "id").map_err(db_err)?, true),
            None => {
                let row = pg_one(
                    &txn,
                    "SELECT id FROM sys_catalog_version \
                     WHERE tenant_id = $1 AND data_version = $2",
                    vec![tenant_id.into(), snapshot.data_version.clone().into()],
                )
                .await?
                .ok_or_else(|| StoreError::Corrupt("version vanished during publish".into()))?;
                (row.try_get::<i64>("", "id").map_err(db_err)?, false)
            }
        };

        if is_new {
            for (doc_idx, product) in snapshot.products.iter().enumerate() {
                let payload = serde_json::to_string(product)
                    .map_err(|e| StoreError::Corrupt(e.to_string()))?;
                // DB5 backfill (docs/09 §7.2/§8.2): parsed price + the same
                // normalized text the RAM index was built from.
                let price_value = crate::validate::parse_price_value(&product.price);
                let search_text = search::normalize_text(&format!(
                    "{} {} {} {}",
                    product.name,
                    product.brand,
                    product.health_needs.join(" "),
                    product.description
                ));
                pg_exec(
                    &txn,
                    "INSERT INTO sys_catalog_doc \
                         (version_id, doc_idx, product_id, price_value, payload, search_text) \
                     VALUES ($1, $2, $3, $4, $5::jsonb, $6)",
                    vec![
                        version_id.into(),
                        (doc_idx as i32).into(),
                        product.id.clone().into(),
                        Value::Float(price_value.map(|v| v as f32)),
                        payload.into(),
                        search_text.into(),
                    ],
                )
                .await?;
            }
            // Vocabulary + postings for warm-start rebuild / inspection.
            for (term, df, postings) in snapshot.search.terms_postings() {
                let postings_json = serde_json::Value::Array(
                    postings
                        .into_iter()
                        .map(|(doc, mask, tf)| serde_json::json!([doc, mask, tf]))
                        .collect(),
                )
                .to_string();
                pg_exec(
                    &txn,
                    "INSERT INTO sys_search_term \
                         (version_id, term, df, postings) \
                     VALUES ($1, $2, $3, $4::jsonb) \
                     ON CONFLICT (version_id, term) DO NOTHING",
                    vec![
                        version_id.into(),
                        term.into(),
                        (df as i32).into(),
                        postings_json.into(),
                    ],
                )
                .await?;
            }
            for (kind, payload) in [
                ("filters", serde_json::to_string(&snapshot.filters)),
                ("navigation", serde_json::to_string(&snapshot.navigation)),
                ("site", serde_json::to_string(&snapshot.site_info)),
            ] {
                let payload = payload.map_err(|e| StoreError::Corrupt(e.to_string()))?;
                pg_exec(
                    &txn,
                    "INSERT INTO sys_catalog_meta (version_id, kind, payload) \
                     VALUES ($1, $2, $3::jsonb) ON CONFLICT (version_id, kind) DO NOTHING",
                    vec![version_id.into(), kind.into(), payload.into()],
                )
                .await?;
            }
        }

        pg_exec(
            &txn,
            "UPDATE sys_catalog_version SET active = NULL \
             WHERE tenant_id = $1 AND active = 1 AND id <> $2",
            vec![tenant_id.into(), version_id.into()],
        )
        .await?;
        pg_exec(
            &txn,
            "UPDATE sys_catalog_version SET active = 1 WHERE id = $1",
            vec![version_id.into()],
        )
        .await?;
        // Staging is consumed by the publish (cascade drops the rows).
        pg_exec(
            &txn,
            "DELETE FROM sys_catalog_batch WHERE id = $1",
            vec![batch_id.into()],
        )
        .await?;
        txn.commit().await.map_err(db_err)?;

        Ok(PublishOutcome {
            version_id,
            data_version: snapshot.data_version.clone(),
            generated_at: snapshot.generated_at,
        })
    }

    async fn abort_batch(&self, batch_token: &str) -> StoreResult<bool> {
        let res = pg_exec(
            &self.db,
            "DELETE FROM sys_catalog_batch WHERE batch_token = $1",
            vec![batch_token.into()],
        )
        .await?;
        Ok(res.rows_affected() > 0)
    }

    async fn load_active(&self, tenant_id: i64) -> StoreResult<Option<ActiveCatalog>> {
        let head = pg_one(
            &self.db,
            "SELECT id, data_version, generated_at FROM sys_catalog_version \
             WHERE tenant_id = $1 AND active = 1",
            vec![tenant_id.into()],
        )
        .await?;
        let Some(head) = head else {
            return Ok(None);
        };
        let version_id: i64 = head.try_get("", "id").map_err(db_err)?;
        let data_version: String = head.try_get("", "data_version").map_err(db_err)?;
        let generated_at: DateTime<Utc> = head.try_get("", "generated_at").map_err(db_err)?;

        let doc_rows = self
            .db
            .query_all(pg(
                "SELECT payload::text AS payload FROM sys_catalog_doc \
                 WHERE version_id = $1 ORDER BY doc_idx",
                vec![version_id.into()],
            ))
            .await
            .map_err(db_err)?;
        let mut products = Vec::with_capacity(doc_rows.len());
        for row in &doc_rows {
            let text: String = row.try_get("", "payload").map_err(db_err)?;
            products.push(
                serde_json::from_str::<catalog::Product>(&text)
                    .map_err(|e| StoreError::Corrupt(e.to_string()))?,
            );
        }

        let meta_rows = self
            .db
            .query_all(pg(
                "SELECT kind, payload::text AS payload FROM sys_catalog_meta WHERE version_id = $1",
                vec![version_id.into()],
            ))
            .await
            .map_err(db_err)?;
        let (mut filters, mut navigation, mut site_info) = (Vec::new(), Vec::new(), None);
        for row in &meta_rows {
            let kind: String = row.try_get("", "kind").map_err(db_err)?;
            let text: String = row.try_get("", "payload").map_err(db_err)?;
            match kind.as_str() {
                "filters" => {
                    filters = serde_json::from_str(&text)
                        .map_err(|e| StoreError::Corrupt(e.to_string()))?;
                }
                "navigation" => {
                    navigation = serde_json::from_str(&text)
                        .map_err(|e| StoreError::Corrupt(e.to_string()))?;
                }
                "site" => {
                    site_info = Some(
                        serde_json::from_str(&text)
                            .map_err(|e| StoreError::Corrupt(e.to_string()))?,
                    );
                }
                _ => {}
            }
        }

        Ok(Some(ActiveCatalog {
            version_id,
            data_version,
            generated_at,
            products,
            filters,
            navigation,
            site_info: site_info.unwrap_or(catalog::SiteInfo {
                copyright: String::new(),
                announcement: String::new(),
            }),
        }))
    }

    async fn gc_expired(&self, tenant_id: i64) -> StoreResult<usize> {
        let res = pg_exec(
            &self.db,
            "DELETE FROM sys_catalog_batch \
             WHERE tenant_id = $1 AND status IN ('staging', 'validated') AND expires_at < now()",
            vec![tenant_id.into()],
        )
        .await?;
        Ok(res.rows_affected() as usize)
    }
}

impl PgCatalogStore {
    async fn tab_row_count(&self, batch_id: i64, tab: &str) -> StoreResult<usize> {
        let row = pg_one(
            &self.db,
            "SELECT COUNT(*) AS n FROM sys_catalog_batch_row \
             WHERE batch_id = $1 AND tab = $2 AND row_idx > 0",
            vec![batch_id.into(), tab.into()],
        )
        .await?
        .ok_or_else(|| StoreError::Corrupt("count query returned nothing".into()))?;
        let n: i64 = row.try_get("", "n").map_err(db_err)?;
        Ok(n.max(0) as usize)
    }
}

// ---------------------------------------------------------------------------
// In-memory (tests / no-DB_DSN dev)
// ---------------------------------------------------------------------------

struct MemBatch {
    tenant_id: i64,
    status: &'static str,
    expires_at: DateTime<Utc>,
    chunks: Vec<(String, i32, Chunk)>,
}

#[derive(Default)]
struct MemState {
    batches: HashMap<String, MemBatch>,
    active: HashMap<i64, ActiveCatalog>,
    next_version_id: i64,
}

pub struct MemoryCatalogStore {
    state: Mutex<MemState>,
}

impl Default for MemoryCatalogStore {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryCatalogStore {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(MemState::default()),
        }
    }

    fn live<'a>(state: &'a MemState, token: &str) -> StoreResult<&'a MemBatch> {
        let batch = state.batches.get(token).ok_or(StoreError::BatchNotFound)?;
        if batch.expires_at <= Utc::now() || batch.status == "published" {
            return Err(StoreError::BatchNotFound);
        }
        Ok(batch)
    }
}

#[async_trait]
impl CatalogStore for MemoryCatalogStore {
    async fn create_batch(
        &self,
        tenant_id: i64,
        _source_label: &str,
        ttl: Duration,
    ) -> StoreResult<BatchHandle> {
        let token = new_batch_token();
        let expires_at = Utc::now() + chrono::Duration::from_std(ttl).unwrap_or_default();
        let mut state = self.state.lock().await;
        state.batches.insert(
            token.clone(),
            MemBatch {
                tenant_id,
                status: "staging",
                expires_at,
                chunks: Vec::new(),
            },
        );
        Ok(BatchHandle {
            batch_token: token,
            expires_at,
        })
    }

    async fn append_chunk(
        &self,
        batch_token: &str,
        tab: &str,
        chunk_idx: i32,
        values: Chunk,
    ) -> StoreResult<usize> {
        validate_tab(tab)?;
        if values.is_empty() || values[0].is_empty() {
            return Err(StoreError::EmptyChunk {
                tab: tab.to_string(),
            });
        }
        let mut state = self.state.lock().await;
        let batch = state
            .batches
            .get_mut(batch_token)
            .ok_or(StoreError::BatchNotFound)?;
        if batch.expires_at <= Utc::now() || batch.status == "published" {
            return Err(StoreError::BatchNotFound);
        }
        // Idempotent retry.
        if let Some((_, _, prior)) = batch
            .chunks
            .iter()
            .find(|(t, c, _)| t == tab && *c == chunk_idx)
        {
            if *prior == values {
                let n = batch
                    .chunks
                    .iter()
                    .filter(|(t, _, _)| t == tab)
                    .map(|(_, _, v)| v.len().saturating_sub(1))
                    .sum();
                return Ok(n);
            }
            return Err(StoreError::DuplicateChunk {
                tab: tab.to_string(),
                chunk_idx,
            });
        }
        // Header must agree with the tab's first chunk.
        let first = batch
            .chunks
            .iter()
            .filter(|(t, _, _)| t == tab)
            .min_by_key(|(_, c, _)| *c)
            .map(|(_, _, v)| v.clone());
        if let Some(first_values) = first
            && normalized_header(&first_values) != normalized_header(&values)
        {
            return Err(StoreError::HeaderMismatch {
                tab: tab.to_string(),
            });
        }
        batch.chunks.push((tab.to_string(), chunk_idx, values));
        let n = batch
            .chunks
            .iter()
            .filter(|(t, _, _)| t == tab)
            .map(|(_, _, v)| v.len().saturating_sub(1))
            .sum();
        Ok(n)
    }

    async fn load_batch(&self, batch_token: &str) -> StoreResult<RawSheets> {
        let state = self.state.lock().await;
        let batch = Self::live(&state, batch_token)?;
        Ok(raw_sheets_from_chunks(&batch.chunks))
    }

    async fn mark_validated(&self, batch_token: &str) -> StoreResult<()> {
        let mut state = self.state.lock().await;
        let batch = state
            .batches
            .get_mut(batch_token)
            .ok_or(StoreError::BatchNotFound)?;
        if batch.expires_at <= Utc::now() || batch.status == "published" {
            return Err(StoreError::BatchNotFound);
        }
        batch.status = "validated";
        Ok(())
    }

    async fn publish_batch(
        &self,
        tenant_id: i64,
        batch_token: &str,
        snapshot: &Snapshot,
    ) -> StoreResult<PublishOutcome> {
        let mut state = self.state.lock().await;
        let batch_tenant = Self::live(&state, batch_token)?.tenant_id;
        if batch_tenant != tenant_id {
            return Err(StoreError::BatchNotFound);
        }
        state.batches.remove(batch_token);
        if let Some(active) = state.active.get(&tenant_id)
            && active.data_version == snapshot.data_version
        {
            return Ok(PublishOutcome {
                version_id: active.version_id,
                data_version: active.data_version.clone(),
                generated_at: active.generated_at,
            });
        }
        state.next_version_id += 1;
        let version_id = state.next_version_id;
        state.active.insert(
            tenant_id,
            ActiveCatalog {
                version_id,
                data_version: snapshot.data_version.clone(),
                generated_at: snapshot.generated_at,
                products: snapshot.products.clone(),
                filters: snapshot.filters.clone(),
                navigation: snapshot.navigation.clone(),
                site_info: snapshot.site_info.clone(),
            },
        );
        Ok(PublishOutcome {
            version_id,
            data_version: snapshot.data_version.clone(),
            generated_at: snapshot.generated_at,
        })
    }

    async fn abort_batch(&self, batch_token: &str) -> StoreResult<bool> {
        let mut state = self.state.lock().await;
        Ok(state.batches.remove(batch_token).is_some())
    }

    async fn load_active(&self, tenant_id: i64) -> StoreResult<Option<ActiveCatalog>> {
        let state = self.state.lock().await;
        Ok(state.active.get(&tenant_id).cloned())
    }

    async fn gc_expired(&self, tenant_id: i64) -> StoreResult<usize> {
        let mut state = self.state.lock().await;
        let now = Utc::now();
        let before = state.batches.len();
        state.batches.retain(|_, b| {
            !(b.tenant_id == tenant_id
                && b.expires_at <= now
                && (b.status == "staging" || b.status == "validated"))
        });
        Ok(before - state.batches.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use catalog::{LifeStage, Product, ProductType, Species};

    fn grid(rows: &[&[&str]]) -> Chunk {
        rows.iter()
            .map(|r| r.iter().map(|s| s.to_string()).collect())
            .collect()
    }

    fn sample_snapshot(version: &str) -> Snapshot {
        Snapshot::new(
            version.to_string(),
            Utc::now(),
            vec![Product {
                id: "p1".into(),
                name: "Cat Food".into(),
                image_url: String::new(),
                price: "100.000đ".into(),
                brand: "LazyCat".into(),
                product_type: ProductType::Dry,
                life_stage: LifeStage::Adult,
                species: Species::Cat,
                health_needs: vec![],
                protein_pct: None,
                carb_pct: None,
                nutrition: None,
                description: String::new(),
                ingredients: String::new(),
                highlights: Vec::new(),
                warnings: Vec::new(),
            }],
            vec![],
            vec![],
            catalog::SiteInfo {
                copyright: "© test".into(),
                announcement: String::new(),
            },
        )
    }

    #[test]
    fn raw_sheets_drops_repeated_headers() {
        let chunks = vec![
            (
                "products".to_string(),
                0,
                grid(&[&["id", "name"], &["p1", "A"]]),
            ),
            (
                "products".to_string(),
                1,
                grid(&[&["id", "name"], &["p2", "B"]]),
            ),
        ];
        let raw = raw_sheets_from_chunks(&chunks);
        assert_eq!(raw.products.len(), 2);
        assert_eq!(raw.products[1]["id"], "p2");
    }

    #[tokio::test]
    async fn memory_lifecycle_create_append_publish_load() {
        let store = MemoryCatalogStore::new();
        let handle = store
            .create_batch(7, "test", Duration::from_secs(3600))
            .await
            .unwrap();
        let token = handle.batch_token;

        let n = store
            .append_chunk(
                &token,
                "products",
                0,
                grid(&[&["id", "name"], &["p1", "A"], &["p2", "B"]]),
            )
            .await
            .unwrap();
        assert_eq!(n, 2);
        // Idempotent retry of chunk 1.
        let chunk1 = grid(&[&["id", "name"], &["p3", "C"]]);
        assert_eq!(
            store
                .append_chunk(&token, "products", 1, chunk1.clone())
                .await
                .unwrap(),
            3
        );
        assert_eq!(
            store
                .append_chunk(&token, "products", 1, chunk1)
                .await
                .unwrap(),
            3
        );
        // Different content at same index → conflict.
        assert!(matches!(
            store
                .append_chunk(
                    &token,
                    "products",
                    1,
                    grid(&[&["id", "name"], &["px", "X"]])
                )
                .await,
            Err(StoreError::DuplicateChunk { .. })
        ));
        // Header mismatch on a later chunk.
        assert!(matches!(
            store
                .append_chunk(
                    &token,
                    "products",
                    2,
                    grid(&[&["sku", "name"], &["p4", "D"]])
                )
                .await,
            Err(StoreError::HeaderMismatch { .. })
        ));

        let raw = store.load_batch(&token).await.unwrap();
        assert_eq!(raw.products.len(), 3);

        store.mark_validated(&token).await.unwrap();

        let snap = sample_snapshot("hash-v1");
        let outcome = store.publish_batch(7, &token, &snap).await.unwrap();
        assert_eq!(outcome.data_version, "hash-v1");
        // Batch consumed by publish.
        assert!(matches!(
            store.load_batch(&token).await,
            Err(StoreError::BatchNotFound)
        ));

        let active = store.load_active(7).await.unwrap().expect("active");
        assert_eq!(active.products.len(), 1);
        assert_eq!(active.site_info.copyright, "© test");

        // Re-publish identical content under a new batch → same version id.
        let handle2 = store
            .create_batch(7, "test", Duration::from_secs(3600))
            .await
            .unwrap();
        let outcome2 = store
            .publish_batch(7, &handle2.batch_token, &snap)
            .await
            .unwrap();
        assert_eq!(outcome2.version_id, outcome.version_id);
    }

    #[tokio::test]
    async fn memory_expiry_and_gc() {
        let store = MemoryCatalogStore::new();
        let handle = store.create_batch(7, "test", Duration::ZERO).await.unwrap();
        assert!(matches!(
            store
                .append_chunk(&handle.batch_token, "site", 0, grid(&[&["key", "value"]]))
                .await,
            Err(StoreError::BatchNotFound)
        ));
        assert_eq!(store.gc_expired(7).await.unwrap(), 1);
        assert!(!store.abort_batch(&handle.batch_token).await.unwrap());
    }
}
