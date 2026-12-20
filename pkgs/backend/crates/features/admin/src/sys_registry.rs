//! Port của `Admin` (algorithm `models/src/entities/admin/mod.rs`), trừ
//! streams/sinks (`into_components`) và phần tenant/auth/token đã có ở
//! crate `tenant`/`auth`/`token`:
//!
//! - `sys_api_map`: CRUD schema + `perform_api_*` (gọi HTTP thật, áp
//!   `Vec<Operator>` jq lên JSON response). Bản gốc dùng crate
//!   `integration::Api` (reqwest + middleware per-host); ở đây dùng thẳng
//!   `reqwest::Client` dùng chung.
//! - `sys_table_map` + `sys_database_map`: schema bảng động theo tenant,
//!   đọc/ghi bảng RDBMS bên ngoài qua DSN đã seal trong `sys_token_map`.
//!   Sửa lỗi bản gốc: `setup_database_connection_for_table` truyền nhầm
//!   `(service=dsn, plaintext=token)` — ở đây `token` là tên service,
//!   `dsn` là plaintext.
//! - `sys_articlemap` / `sys_sitemap`: `insert_or_update_*` + `list_*`.
//!   Chú ý `insert_or_update_sites` ghi `hidden=false` để khỏi vi phạm
//!   CHECK của schema mono (`hidden` thì phải có `required_role_id`).

use std::collections::HashMap;
use std::fmt::{Display, Formatter};
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use sea_orm::sea_query::{Alias, Condition, Expr, OnConflict, Query};
use sea_orm::{ConnectionTrait, DatabaseBackend, StatementBuilder};
use sea_orm::{
    ColumnTrait, ConnectOptions, Database, DatabaseConnection, DbErr, EntityTrait,
    QueryFilter, QuerySelect, Set, TransactionTrait, Value as OrmValue,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map as JsonMap, Value as JsonValue};
use token::{TokenError, TokenStore};
use tokio::sync::RwLock;

use crate::entity::{api_map, article_map, database_map, sitemap, table_map};
use crate::entity::{ApiMap, ArticleMap, DatabaseMap, Sitemap, TableMap};
use crate::jq::{JsonQuery, Operator};

#[derive(Debug, thiserror::Error)]
pub enum SysError {
    #[error("database: {0}")]
    Db(#[from] DbErr),
    #[error("token: {0}")]
    Token(#[from] TokenError),
    #[error("http: {0}")]
    Http(String),
    #[error("invalid request: {0}")]
    Invalid(String),
    #[error("not found: {0}")]
    NotFound(String),
}

pub type SysResult<T> = std::result::Result<T, SysError>;

fn not_found(msg: impl Into<String>) -> SysError {
    SysError::NotFound(msg.into())
}

fn invalid(msg: impl Into<String>) -> SysError {
    SysError::Invalid(msg.into())
}

// ─── DTOs (giữ ngữ nghĩa/ánh xạ i32 như algorithm) ─────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum ApiType {
    Unknown = 0,
    Create = 1,
    Delete = 2,
    Update = 3,
    Read = 4,
}

impl From<i32> for ApiType {
    fn from(value: i32) -> Self {
        match value {
            1 => ApiType::Create,
            2 => ApiType::Delete,
            3 => ApiType::Update,
            4 => ApiType::Read,
            _ => ApiType::Unknown,
        }
    }
}

impl From<&str> for ApiType {
    fn from(value: &str) -> Self {
        match value {
            "create" => ApiType::Create,
            "read" => ApiType::Read,
            "update" => ApiType::Update,
            "delete" => ApiType::Delete,
            _ => ApiType::Unknown,
        }
    }
}

impl Display for ApiType {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ApiType::Unknown => "unknown",
            ApiType::Create => "create",
            ApiType::Read => "read",
            ApiType::Update => "update",
            ApiType::Delete => "delete",
        })
    }
}

impl Serialize for ApiType {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for ApiType {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        Ok(ApiType::from(String::deserialize(d)?.as_str()))
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Api {
    pub id: Option<i64>,
    pub name: Option<String>,
    pub mode: Option<ApiType>,
    pub url: Option<String>,
    pub parser: Option<Vec<Operator>>,
    pub ttl: Option<i32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum ColumnType {
    Unknown = 0,
    Int32 = 1,
    Int64 = 2,
    Text = 3,
    Real = 4,
}

impl From<i32> for ColumnType {
    fn from(value: i32) -> Self {
        match value {
            1 => ColumnType::Int32,
            2 => ColumnType::Int64,
            3 => ColumnType::Text,
            4 => ColumnType::Real,
            _ => ColumnType::Unknown,
        }
    }
}

impl From<&str> for ColumnType {
    fn from(value: &str) -> Self {
        match value {
            "i32" => ColumnType::Int32,
            "i64" => ColumnType::Int64,
            "string" | "text" => ColumnType::Text,
            "real" => ColumnType::Real,
            _ => ColumnType::Unknown,
        }
    }
}

impl Display for ColumnType {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ColumnType::Unknown => "unknown",
            ColumnType::Int32 => "i32",
            ColumnType::Int64 => "i64",
            ColumnType::Real => "real",
            ColumnType::Text => "string",
        })
    }
}

impl Serialize for ColumnType {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for ColumnType {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        Ok(ColumnType::from(String::deserialize(d)?.as_str()))
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ColumnDescription {
    pub name: Option<String>,
    pub kind: Option<ColumnType>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum BackendType {
    Unknown = 0,
    Rdbms = 1,
    Duckdb = 2,
}

impl From<i32> for BackendType {
    fn from(value: i32) -> Self {
        match value {
            1 => BackendType::Rdbms,
            2 => BackendType::Duckdb,
            _ => BackendType::Unknown,
        }
    }
}

impl From<&str> for BackendType {
    fn from(value: &str) -> Self {
        match value {
            "postgres" | "rdbms" => BackendType::Rdbms,
            "duckdb" => BackendType::Duckdb,
            _ => BackendType::Unknown,
        }
    }
}

impl Display for BackendType {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            BackendType::Unknown => "unknown",
            BackendType::Rdbms => "rdbms",
            BackendType::Duckdb => "duckdb",
        })
    }
}

impl Serialize for BackendType {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for BackendType {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        Ok(BackendType::from(String::deserialize(d)?.as_str()))
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Table {
    pub id: Option<i64>,
    pub table: Option<String>,
    pub backend: Option<BackendType>,
    pub columns: Option<Vec<ColumnDescription>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Article {
    pub title: String,
    pub loc: String,
    pub name: String,
    pub language: String,
    pub keywords: Option<String>,
    #[serde(default)]
    pub published_at: Option<DateTime<Utc>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Site {
    pub loc: String,
    pub freq: String,
    pub priority: f64,
    #[serde(default)]
    pub last_mod: Option<DateTime<Utc>>,
}

// ─── URL helpers (thuần, có test) ───────────────────────────────────────────

/// Chuẩn hoá URL khi tạo Api schema: gom các query param dạng `key={}`,
/// sắp xếp key tăng dần (như regex `(?P<key>[^?=&]+)=\{\}` của bản gốc).
/// Không có placeholder nào thì giữ nguyên URL.
pub fn normalize_api_url(url: &str) -> String {
    let Some((base, query)) = url.split_once('?') else {
        return url.to_string();
    };
    let mut keys: Vec<&str> = query
        .split('&')
        .filter_map(|part| part.split_once('='))
        .filter(|(_, v)| *v == "{}")
        .map(|(k, _)| k)
        .filter(|k| !k.is_empty())
        .collect();
    if keys.is_empty() {
        return url.to_string();
    }
    keys.sort_unstable();
    format!(
        "{base}?{}",
        keys.iter().map(|k| format!("{k}={{}}")).collect::<Vec<_>>().join("&")
    )
}

/// Thay `:0`, `:1`, ... bằng `paths[i]` và `{}` lần lượt bằng `args`.
pub fn substitute_url(url: &str, paths: &[String], args: &[String]) -> String {
    let mut out = url.to_string();
    for (i, path) in paths.iter().enumerate() {
        out = out.replacen(&format!(":{i}"), path, 1);
    }
    for arg in args {
        out = out.replacen("{}", arg, 1);
    }
    out
}

fn parse_operators(value: &serde_json::Value) -> SysResult<Vec<Operator>> {
    serde_json::from_value(value.clone())
        .map_err(|e| invalid(format!("parser không phải Vec<Operator> hợp lệ: {e}")))
}

fn parse_columns(value: &serde_json::Value) -> SysResult<Vec<ColumnDescription>> {
    #[derive(Deserialize)]
    struct Schema {
        columns: Vec<ColumnDescription>,
    }
    Ok(
        serde_json::from_value::<Schema>(value.clone())
            .map_err(|e| invalid(format!("schema không hợp lệ: {e}")))?
            .columns,
    )
}

fn api_from_model(m: api_map::Model) -> SysResult<Api> {
    Ok(Api {
        id: Some(m.id),
        name: Some(m.name),
        mode: Some(ApiType::from(m.mode)),
        url: Some(m.url),
        parser: Some(parse_operators(&m.parser)?),
        ttl: m.ttl,
    })
}

fn table_from_model(m: table_map::Model) -> SysResult<Table> {
    Ok(Table {
        id: Some(m.id),
        table: Some(m.name),
        backend: Some(BackendType::from(m.backend)),
        columns: Some(parse_columns(&m.schema)?),
    })
}

// ─── Service ─────────────────────────────────────────────────────────────────

pub struct SysRegistryService {
    db: DatabaseConnection,
    tokens: Arc<TokenStore>,
    http: reqwest::Client,
    api_by_name: RwLock<HashMap<String, Option<Api>>>,
    api_by_id: RwLock<HashMap<(i64, i64), Option<Api>>>,
    connections: RwLock<HashMap<(i64, String), DatabaseConnection>>,
}

impl SysRegistryService {
    pub fn new(db: DatabaseConnection, tokens: Arc<TokenStore>) -> Self {
        Self {
            db,
            tokens,
            http: reqwest::Client::new(),
            api_by_name: RwLock::new(HashMap::new()),
            api_by_id: RwLock::new(HashMap::new()),
            connections: RwLock::new(HashMap::new()),
        }
    }

    // ── sites / articles ────────────────────────────────────────────────────

    pub async fn insert_or_update_sites(&self, tenant_id: i64, sites: Vec<Site>) -> SysResult<()> {
        if sites.is_empty() {
            return Ok(());
        }
        sitemap::Entity::insert_many(sites.iter().map(|s| sitemap::ActiveModel {
            tenant_id: Set(tenant_id),
            loc: Set(s.loc.clone()),
            freq: Set(s.freq.clone()),
            priority: Set(s.priority),
            // Schema mono: hidden=true bắt buộc có required_role_id.
            hidden: Set(false),
            required_role_id: Set(None),
            ..Default::default()
        }))
        .on_conflict(
            OnConflict::columns([sitemap::Column::TenantId, sitemap::Column::Loc])
                .update_columns([
                    sitemap::Column::Freq,
                    sitemap::Column::Priority,
                    sitemap::Column::UpdatedAt,
                ])
                .to_owned(),
        )
        .exec(&self.db)
        .await?;
        Ok(())
    }

    pub async fn list_sites(&self, tenant_id: i64) -> SysResult<Vec<Site>> {
        Ok(Sitemap::find()
            .filter(sitemap::Column::TenantId.eq(tenant_id))
            .all(&self.db)
            .await?
            .into_iter()
            .map(|m| Site {
                loc: m.loc,
                freq: m.freq,
                priority: m.priority,
                last_mod: Some(m.created_at.into()),
            })
            .collect())
    }

    pub async fn insert_or_update_articles(
        &self,
        tenant_id: i64,
        articles: Vec<Article>,
    ) -> SysResult<()> {
        if articles.is_empty() {
            return Ok(());
        }
        article_map::Entity::insert_many(articles.into_iter().map(|a| article_map::ActiveModel {
            tenant_id: Set(tenant_id),
            loc: Set(a.loc),
            title: Set(a.title),
            name: Set(a.name),
            language: Set(a.language),
            keywords: Set(a.keywords),
            ..Default::default()
        }))
        .on_conflict(
            OnConflict::columns([article_map::Column::TenantId, article_map::Column::Loc])
                .update_columns([
                    article_map::Column::Title,
                    article_map::Column::Name,
                    article_map::Column::Language,
                    article_map::Column::Keywords,
                    article_map::Column::UpdatedAt,
                ])
                .to_owned(),
        )
        .exec(&self.db)
        .await?;
        Ok(())
    }

    /// Tên cũ của bản gốc (giữ để tương thích khi port caller).
    pub async fn insert_or_update_acticles(
        &self,
        tenant_id: i64,
        articles: Vec<Article>,
    ) -> SysResult<()> {
        self.insert_or_update_articles(tenant_id, articles).await
    }

    pub async fn list_articles(&self, tenant_id: i64) -> SysResult<Vec<Article>> {
        Ok(ArticleMap::find()
            .filter(article_map::Column::TenantId.eq(tenant_id))
            .all(&self.db)
            .await?
            .into_iter()
            .map(|m| Article {
                loc: m.loc,
                name: m.name,
                title: m.title,
                language: m.language,
                keywords: m.keywords,
                published_at: Some(m.created_at.into()),
            })
            .collect())
    }

    // ── api_map ─────────────────────────────────────────────────────────────

    pub async fn list_paginated_api_schema(
        &self,
        tenant_id: i64,
        after: i64,
        limit: u64,
    ) -> SysResult<Vec<Api>> {
        let rows = ApiMap::find()
            .filter(api_map::Column::TenantId.eq(tenant_id))
            .filter(api_map::Column::Id.gt(after))
            .limit(limit)
            .all(&self.db)
            .await?;
        rows.into_iter().map(api_from_model).collect()
    }

    pub async fn get_api_schema_by_name(
        &self,
        tenant_id: i64,
        name: &str,
        method: ApiType,
    ) -> SysResult<Api> {
        let key = format!("{tenant_id}:{name}:{method}");
        {
            let cache = self.api_by_name.read().await;
            match cache.get(&key) {
                Some(Some(api)) => return Ok(api.clone()),
                Some(None) => return Err(not_found(format!("api {name} ({method})"))),
                None => {}
            }
        }
        let row = ApiMap::find()
            .filter(api_map::Column::TenantId.eq(tenant_id))
            .filter(api_map::Column::Name.eq(name))
            .filter(api_map::Column::Mode.eq(method as i32))
            .one(&self.db)
            .await?;
        match row {
            Some(m) => {
                let api = api_from_model(m)?;
                self.api_by_name
                    .write()
                    .await
                    .insert(key, Some(api.clone()));
                Ok(api)
            }
            None => {
                self.api_by_name.write().await.insert(key, None);
                Err(not_found(format!("api {name} ({method})")))
            }
        }
    }

    pub async fn get_api_schema_by_id(&self, tenant_id: i64, id: i64) -> SysResult<Api> {
        {
            let cache = self.api_by_id.read().await;
            match cache.get(&(tenant_id, id)) {
                Some(Some(api)) => return Ok(api.clone()),
                Some(None) => return Err(not_found(format!("api schema id={id}"))),
                None => {}
            }
        }
        let row = ApiMap::find()
            .filter(api_map::Column::TenantId.eq(tenant_id))
            .filter(api_map::Column::Id.eq(id))
            .one(&self.db)
            .await?;
        match row {
            Some(m) => {
                let api = api_from_model(m)?;
                self.api_by_id.write().await.insert((tenant_id, id), Some(api.clone()));
                Ok(api)
            }
            None => {
                self.api_by_id.write().await.insert((tenant_id, id), None);
                Err(not_found(format!("api schema id={id}")))
            }
        }
    }

    pub async fn create_api_schemas(&self, tenant_id: i64, schemas: Vec<Api>) -> SysResult<Vec<Api>> {
        let mut models = Vec::with_capacity(schemas.len());
        for (i, schema) in schemas.iter().enumerate() {
            let field = |v: &Option<String>, name: &str| -> SysResult<String> {
                v.clone()
                    .ok_or_else(|| invalid(format!("`{name}` is missing in schema {i}")))
            };
            models.push(api_map::ActiveModel {
                tenant_id: Set(tenant_id),
                name: Set(field(&schema.name, "name")?),
                url: Set(normalize_api_url(&field(&schema.url, "url")?)),
                mode: Set(schema
                    .mode
                    .ok_or_else(|| invalid(format!("`mode` is missing in schema {i}")))?
                    as i32),
                parser: Set(
                    serde_json::to_value(
                        schema
                            .parser
                            .clone()
                            .ok_or_else(|| invalid(format!("`parser` is missing in schema {i}")))?,
                    )
                    .map_err(|e| {
                        invalid(format!("`parser` is not JSON-serializable in schema {i}: {e}"))
                    })?,
                ),
                ttl: Set(schema.ttl),
                ..Default::default()
            });
        }
        if !models.is_empty() {
            ApiMap::insert_many(models).exec(&self.db).await?;
        }
        // Xoá cache theo tên để lần đọc sau lấy schema mới.
        self.api_by_name.write().await.clear();
        self.api_by_id.write().await.clear();

        let names: Vec<String> = schemas.iter().filter_map(|s| s.name.clone()).collect();
        let rows = ApiMap::find()
            .filter(api_map::Column::TenantId.eq(tenant_id))
            .filter(api_map::Column::Name.is_in(names))
            .all(&self.db)
            .await?;
        rows.into_iter().map(api_from_model).collect()
    }

    pub async fn perform_api_by_api_id(
        &self,
        tenant_id: i64,
        query_id: i64,
        paths: Vec<String>,
        args: Vec<String>,
        headers: HashMap<String, String>,
        body: Option<JsonValue>,
    ) -> SysResult<(Vec<JsonValue>, Option<i32>)> {
        let api = self.get_api_schema_by_id(tenant_id, query_id).await?;
        self.perform_api_by_api_info(&api, paths, args, headers, body).await
    }

    pub async fn perform_api_by_api_name(
        &self,
        tenant_id: i64,
        name: &str,
        mode: ApiType,
        args: Vec<String>,
        headers: HashMap<String, String>,
        body: Option<JsonValue>,
    ) -> SysResult<(Vec<JsonValue>, Option<i32>)> {
        let api = self.get_api_schema_by_name(tenant_id, name, mode).await?;
        self.perform_api_by_api_info(&api, vec![], args, headers, body)
            .await
    }

    async fn perform_api_by_api_info(
        &self,
        api_info: &Api,
        paths: Vec<String>,
        args: Vec<String>,
        headers: HashMap<String, String>,
        body: Option<JsonValue>,
    ) -> SysResult<(Vec<JsonValue>, Option<i32>)> {
        let url = substitute_url(
            api_info
                .url
                .as_deref()
                .ok_or_else(|| invalid("Api is broken, missing `url`"))?,
            &paths,
            &args,
        );
        let api_type = api_info
            .mode
            .ok_or_else(|| invalid("Api is broken, missing `mode`"))?;
        let parser = api_info
            .parser
            .as_ref()
            .ok_or_else(|| invalid("Api is broken, missing `parser`"))?;
        if body.is_none() && matches!(api_type, ApiType::Create | ApiType::Update) {
            return Err(invalid(format!(
                "No body provided for create or update API type: {api_type}"
            )));
        }

        let mut req = match api_type {
            ApiType::Create => {
                self.http
                    .post(&url)
                    .json(&body.expect("checked above"))
            }
            ApiType::Read => self.http.get(&url),
            ApiType::Update => self
                .http
                .put(&url)
                .json(&body.expect("checked above")),
            ApiType::Delete => self.http.delete(&url),
            ApiType::Unknown => {
                return Err(invalid(format!("Unknown API type: {api_type}")));
            }
        };
        for (k, v) in &headers {
            req = req.header(k.as_str(), v.as_str());
        }

        let resp = req
            .send()
            .await
            .map_err(|e| SysError::Http(format!("request failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(SysError::Http(format!("HTTP Error: {}", resp.status())));
        }
        let json: JsonValue = resp
            .json()
            .await
            .map_err(|e| SysError::Http(format!("Failed to parse JSON: {e}")))?;
        Ok((JsonQuery::new(parser.clone()).execute(&json), api_info.ttl))
    }

    // ── table_map / database_map ────────────────────────────────────────────

    pub async fn list_paginated_table_schema(
        &self,
        tenant_id: i64,
        after: i64,
        limit: u64,
    ) -> SysResult<Vec<Table>> {
        let rows = TableMap::find()
            .filter(table_map::Column::TenantId.eq(tenant_id))
            .filter(table_map::Column::Id.gt(after))
            .limit(limit)
            .all(&self.db)
            .await?;
        rows.into_iter().map(table_from_model).collect()
    }

    pub async fn is_database_connection_setup(&self, tenant_id: i64) -> SysResult<bool> {
        Ok(DatabaseMap::find()
            .filter(database_map::Column::TenantId.eq(tenant_id))
            .one(&self.db)
            .await?
            .is_some())
    }

    pub async fn setup_database_connection(
        &self,
        tenant_id: i64,
        token: String,
        dsn: String,
    ) -> SysResult<()> {
        self.setup_database_connection_for_table(tenant_id, token, dsn, None)
            .await
    }

    /// `token` = tên service lưu DSN trong `sys_token_map`; `dsn` = DSN plaintext.
    pub async fn setup_database_connection_for_table(
        &self,
        tenant_id: i64,
        token: String,
        dsn: String,
        table_id: Option<i64>,
    ) -> SysResult<()> {
        self.tokens
            .put_service_token(tenant_id, &token, dsn.as_bytes())
            .await?;

        let txn = self.db.begin().await?;
        DatabaseMap::insert(database_map::ActiveModel {
            tenant_id: Set(tenant_id),
            token: Set(token.clone()),
            table_id: Set(table_id),
            ..Default::default()
        })
        .on_conflict(
            OnConflict::columns([
                database_map::Column::TenantId,
                database_map::Column::TableId,
            ])
            .update_columns([
                database_map::Column::Token,
                database_map::Column::UpdatedAt,
            ])
            .to_owned(),
        )
        .exec(&txn)
        .await?;
        txn.commit().await?;

        self.connections.write().await.remove(&(tenant_id, token));
        Ok(())
    }

    pub async fn create_table_schemas(
        &self,
        tenant_id: i64,
        tables: Vec<Table>,
    ) -> SysResult<Vec<Table>> {
        let mut models = Vec::with_capacity(tables.len());
        for table in &tables {
            let name = table
                .table
                .clone()
                .ok_or_else(|| invalid("`table` is missing in table schema"))?;
            let columns = table
                .columns
                .clone()
                .ok_or_else(|| invalid(format!("`columns` is missing for table '{name}'")))?;
            models.push(table_map::ActiveModel {
                tenant_id: Set(tenant_id),
                name: Set(name),
                backend: Set(table.backend.unwrap_or(BackendType::Unknown) as i32),
                schema: Set(serde_json::json!({ "columns": columns })),
                ..Default::default()
            });
        }
        if !models.is_empty() {
            TableMap::insert_many(models).exec(&self.db).await?;
        }
        let names: Vec<String> = tables.iter().filter_map(|t| t.table.clone()).collect();
        let rows = TableMap::find()
            .filter(table_map::Column::TenantId.eq(tenant_id))
            .filter(table_map::Column::Name.is_in(names))
            .all(&self.db)
            .await?;
        rows.into_iter().map(table_from_model).collect()
    }

    pub async fn get_table_info_by_id(&self, tenant_id: i64, table_id: i64) -> SysResult<Table> {
        match TableMap::find()
            .filter(table_map::Column::TenantId.eq(tenant_id))
            .filter(table_map::Column::Id.eq(table_id))
            .one(&self.db)
            .await?
        {
            Some(m) => table_from_model(m),
            None => Err(not_found(format!(
                "table id={table_id} for tenant_id {tenant_id}"
            ))),
        }
    }

    pub async fn get_connection_by_id(
        &self,
        tenant_id: i64,
        table_id: i64,
    ) -> SysResult<DatabaseConnection> {
        let token_name = match DatabaseMap::find()
            .filter(database_map::Column::TenantId.eq(tenant_id))
            .filter(database_map::Column::TableId.eq(table_id))
            .one(&self.db)
            .await?
        {
            Some(m) => m.token,
            None => {
                return Err(invalid(format!(
                    "No database connection setup for tenant {tenant_id}, table {table_id}"
                )));
            }
        };

        {
            let cache = self.connections.read().await;
            if let Some(conn) = cache.get(&(tenant_id, token_name.clone())) {
                return Ok(conn.clone());
            }
        }

        let dsn_bytes = self.tokens.get_service_token(tenant_id, &token_name).await?;
        let dsn = String::from_utf8(dsn_bytes)
            .map_err(|e| invalid(format!("DSN lưu trong token '{token_name}' không phải UTF-8: {e}")))?;

        let mut opt = ConnectOptions::new(dsn);
        opt.max_connections(100)
            .min_connections(5)
            .connect_timeout(Duration::from_secs(8))
            .idle_timeout(Duration::from_secs(8))
            .max_lifetime(Duration::from_secs(8));

        let conn = Database::connect(opt).await?;
        self.connections
            .write()
            .await
            .insert((tenant_id, token_name), conn.clone());
        Ok(conn)
    }

    pub async fn read_from_table_by_id(
        &self,
        tenant_id: i64,
        table_id: i64,
        after: i64,
        limit: u64,
        filters: Option<JsonMap<String, JsonValue>>,
    ) -> SysResult<HashMap<String, Vec<JsonValue>>> {
        let table_info = self.get_table_info_by_id(tenant_id, table_id).await?;
        match table_info.backend {
            Some(BackendType::Rdbms) => {
                self.read_from_rdbms_table(tenant_id, &table_info, after, limit, filters)
                    .await
            }
            Some(backend) => Err(invalid(format!("Not support `{backend}`"))),
            None => Err(invalid("field `backend` is required")),
        }
    }

    pub async fn write_to_table_by_id(
        &self,
        tenant_id: i64,
        table_id: i64,
        body: Option<JsonValue>,
        upsert_columns: Option<Vec<String>>,
    ) -> SysResult<usize> {
        let table_info = self.get_table_info_by_id(tenant_id, table_id).await?;
        match table_info.backend {
            Some(BackendType::Rdbms) => {
                self.write_to_rdbms_table(tenant_id, &table_info, body, upsert_columns)
                    .await
            }
            Some(backend) => Err(invalid(format!("Not support `{backend}`"))),
            None => Err(invalid("field `backend` is required")),
        }
    }

    pub async fn write_to_rdbms_table(
        &self,
        tenant_id: i64,
        table_info: &Table,
        body: Option<JsonValue>,
        upsert_columns: Option<Vec<String>>,
    ) -> SysResult<usize> {
        let body = match body {
            Some(JsonValue::Object(map)) => map,
            _ => return Err(invalid("Body must be a JSON object")),
        };
        let table_name = table_info
            .table
            .as_deref()
            .ok_or_else(|| invalid("Table name is required"))?;
        let table_id = table_info
            .id
            .ok_or_else(|| invalid("Table id is required"))?;
        let columns_schema = table_info
            .columns
            .as_ref()
            .ok_or_else(|| invalid("Table schema not found"))?;

        let mut stmt = Query::insert();
        stmt.into_table(Alias::new(table_name));
        let mut columns_to_insert = Vec::new();
        let mut values_to_insert = Vec::new();
        let mut col_names: Vec<String> = Vec::new();

        for col in columns_schema {
            let Some(col_name) = &col.name else { continue };
            let Some(value) = body.get(col_name) else {
                continue;
            };
            let kind = col.kind.unwrap_or(ColumnType::Unknown);
            let type_ok = match (kind, value) {
                (ColumnType::Int32 | ColumnType::Int64, JsonValue::Number(n)) => n.is_i64(),
                (ColumnType::Real, JsonValue::Number(_)) => true,
                (ColumnType::Text, JsonValue::String(_)) => true,
                _ => false,
            };
            if !type_ok {
                let type_str = match value {
                    JsonValue::Null => "null",
                    JsonValue::Bool(_) => "bool",
                    JsonValue::Number(_) => "number",
                    JsonValue::String(_) => "string",
                    JsonValue::Array(_) => "array",
                    JsonValue::Object(_) => "object",
                };
                return Err(invalid(format!(
                    "Column '{col_name}' (type {kind:?}) received `{type_str}`, expected matching type"
                )));
            }

            col_names.push(col_name.clone());
            columns_to_insert.push(Alias::new(col_name.as_str()));
            values_to_insert.push(
                match value {
                    JsonValue::String(s) => OrmValue::String(Some(Box::new(s.clone()))),
                    JsonValue::Number(n) => {
                        if kind == ColumnType::Real {
                            OrmValue::Double(n.as_f64())
                        } else if let Some(i) = n.as_i64() {
                            OrmValue::BigInt(Some(i))
                        } else {
                            OrmValue::Double(n.as_f64())
                        }
                    }
                    _ => OrmValue::String(Some(Box::new(value.to_string()))),
                }
                .into(),
            );
        }

        if columns_to_insert.is_empty() {
            return Err(invalid("No valid columns to insert"));
        }

        if let Some(conflict_cols) = upsert_columns.filter(|c| !c.is_empty()) {
            let update_cols: Vec<Alias> = col_names
                .iter()
                .filter(|n| !conflict_cols.contains(n))
                .map(|n| Alias::new(n.as_str()))
                .collect();
            if !update_cols.is_empty() {
                stmt.on_conflict(
                    OnConflict::columns(
                        conflict_cols
                            .iter()
                            .map(|c| Alias::new(c.as_str()))
                            .collect::<Vec<_>>(),
                    )
                    .update_columns(update_cols)
                    .to_owned(),
                );
            }
        }

        stmt.columns(columns_to_insert)
            .values_panic(values_to_insert);

        let statement = StatementBuilder::build(&stmt, &DatabaseBackend::Postgres);
        let result = self
            .get_connection_by_id(tenant_id, table_id)
            .await?
            .execute(statement)
            .await?;
        Ok(result.rows_affected() as usize)
    }

    pub async fn read_from_rdbms_table(
        &self,
        tenant_id: i64,
        table_info: &Table,
        after: i64,
        limit: u64,
        filters: Option<JsonMap<String, JsonValue>>,
    ) -> SysResult<HashMap<String, Vec<JsonValue>>> {
        let table_name = table_info
            .table
            .as_deref()
            .ok_or_else(|| invalid("Table name is required"))?;
        let table_id = table_info
            .id
            .ok_or_else(|| invalid("Table id is required"))?;
        let columns = table_info
            .columns
            .as_ref()
            .ok_or_else(|| invalid("Table schema not found"))?;
        let pkey = columns
            .first()
            .and_then(|c| c.name.as_deref())
            .unwrap_or("id");
        // Chỉ lọc `pkey > after` khi PK là số; PK text (vd bank) so sánh với bigint sẽ lỗi.
        let pkey_is_numeric = columns
            .first()
            .and_then(|c| c.kind)
            .is_some_and(|t| matches!(t, ColumnType::Int32 | ColumnType::Int64));

        let mut stmt = Query::select();
        for col in columns.iter().filter_map(|c| c.name.as_deref()) {
            stmt.column(Alias::new(col));
        }
        stmt.from(Alias::new(table_name));

        if pkey_is_numeric {
            stmt.cond_where(
                Condition::all().add(Expr::col(Alias::new(pkey)).gt(Expr::val(after))),
            );
        }
        if let Some(filter_map) = &filters {
            for (col_name, value) in filter_map {
                let orm_val: OrmValue = match value {
                    JsonValue::String(s) => OrmValue::String(Some(Box::new(s.clone()))),
                    JsonValue::Number(n) => {
                        if let Some(i) = n.as_i64() {
                            OrmValue::BigInt(Some(i))
                        } else {
                            OrmValue::Double(n.as_f64())
                        }
                    }
                    JsonValue::Bool(b) => OrmValue::Bool(Some(*b)),
                    _ => OrmValue::String(Some(Box::new(value.to_string()))),
                };
                stmt.cond_where(
                    Condition::all()
                        .add(Expr::col(Alias::new(col_name.as_str())).eq(orm_val)),
                );
            }
        }
        stmt.order_by(Alias::new(pkey), sea_orm::Order::Asc)
            .limit(limit);

        let statement = StatementBuilder::build(&stmt, &DatabaseBackend::Postgres);
        let rows = self
            .get_connection_by_id(tenant_id, table_id)
            .await?
            .query_all(statement)
            .await?;

        let col_names: Vec<String> = columns
            .iter()
            .filter_map(|c| c.name.clone())
            .collect();
        let mut result: HashMap<String, Vec<JsonValue>> = col_names
            .iter()
            .map(|c| (c.clone(), Vec::with_capacity(rows.len())))
            .collect();
        let col_type_map: HashMap<&str, ColumnType> = columns
            .iter()
            .filter_map(|c| {
                c.name
                    .as_deref()
                    .map(|n| (n, c.kind.unwrap_or(ColumnType::Text)))
            })
            .collect();

        for row in rows {
            for col_name in &col_names {
                let col_type = col_type_map
                    .get(col_name.as_str())
                    .copied()
                    .unwrap_or(ColumnType::Text);
                let val: JsonValue = match col_type {
                    ColumnType::Int32 => row
                        .try_get::<Option<i32>>("", col_name.as_str())
                        .ok()
                        .flatten()
                        .map(|v| serde_json::json!(v))
                        .unwrap_or(JsonValue::Null),
                    ColumnType::Int64 => row
                        .try_get::<Option<i64>>("", col_name.as_str())
                        .ok()
                        .flatten()
                        .map(|v| serde_json::json!(v))
                        .unwrap_or(JsonValue::Null),
                    ColumnType::Real => row
                        .try_get::<Option<f32>>("", col_name.as_str())
                        .ok()
                        .flatten()
                        .map(|v| serde_json::json!(v))
                        .unwrap_or(JsonValue::Null),
                    _ => row
                        .try_get::<Option<String>>("", col_name.as_str())
                        .ok()
                        .flatten()
                        .map(JsonValue::String)
                        .unwrap_or(JsonValue::Null),
                };
                if let Some(vec) = result.get_mut(col_name) {
                    vec.push(val);
                }
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_sorts_placeholder_keys() {
        assert_eq!(
            normalize_api_url("https://x.test/api?b={}&a={}&page=1"),
            "https://x.test/api?a={}&b={}"
        );
        assert_eq!(normalize_api_url("https://x.test/api"), "https://x.test/api");
        assert_eq!(
            normalize_api_url("https://x.test/api?page=1"),
            "https://x.test/api?page=1"
        );
    }

    #[test]
    fn substitute_paths_and_args_in_order() {
        assert_eq!(
            substitute_url("https://x.test/:0/kind/{}?q={}", &["v1".into()], &["EUR".into(), "2".into()]),
            "https://x.test/v1/kind/EUR?q=2"
        );
    }

    #[test]
    fn parser_roundtrip_operator_json() {
        let v = serde_json::json!([{"Match": "Data"}, "Iter", {"Select": ["currencyCode", "sell"]}]);
        let ops = parse_operators(&v).unwrap();
        let data = serde_json::json!({"Data": [{"currencyCode": "USD", "sell": "1", "cash": "2"}]});
        assert_eq!(
            JsonQuery::new(ops).execute(&data),
            vec![serde_json::json!({"currencyCode": "USD", "sell": "1"})]
        );
    }
}
