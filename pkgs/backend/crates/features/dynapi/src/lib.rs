//! `sys_api_map`: dynamic HTTP API schemas + jq-style response parsers.
//!
//! Port of the API half of algorithm's `models/src/entities/admin/mod.rs`.
//! The row owns the URL template (`{}`/`:0` placeholders), HTTP mode, jq
//! parser, and TTL; [`DynApiService`] performs it and applies the parser.
//!
//! The original used `integration::Api` (reqwest + per-host middleware);
//! this port uses a plain shared `reqwest::Client`.

mod entity;

use std::collections::HashMap;
use std::fmt::{Display, Formatter};

use jq::{JsonQuery, Operator};
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QuerySelect, Set};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use tokio::sync::RwLock;

use crate::entity::{ApiMap, api_map};

#[derive(Debug, thiserror::Error)]
pub enum DynApiError {
    #[error("database: {0}")]
    Db(#[from] sea_orm::DbErr),
    #[error("http: {0}")]
    Http(String),
    #[error("invalid request: {0}")]
    Invalid(String),
    #[error("not found: {0}")]
    NotFound(String),
}

pub type DynApiResult<T> = std::result::Result<T, DynApiError>;

fn not_found(msg: impl Into<String>) -> DynApiError {
    DynApiError::NotFound(msg.into())
}

fn invalid(msg: impl Into<String>) -> DynApiError {
    DynApiError::Invalid(msg.into())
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
        keys.iter()
            .map(|k| format!("{k}={{}}"))
            .collect::<Vec<_>>()
            .join("&")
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

fn parse_operators(value: &JsonValue) -> DynApiResult<Vec<Operator>> {
    serde_json::from_value(value.clone())
        .map_err(|e| invalid(format!("parser không phải Vec<Operator> hợp lệ: {e}")))
}

fn api_from_model(m: api_map::Model) -> DynApiResult<Api> {
    Ok(Api {
        id: Some(m.id),
        name: Some(m.name),
        mode: Some(ApiType::from(m.mode)),
        url: Some(m.url),
        parser: Some(parse_operators(&m.parser)?),
        ttl: m.ttl,
    })
}

// ─── Service ────────────────────────────────────────────────────────────────

pub struct DynApiService {
    db: DatabaseConnection,
    http: reqwest::Client,
    api_by_name: RwLock<HashMap<String, Option<Api>>>,
    api_by_id: RwLock<HashMap<(i64, i64), Option<Api>>>,
}

impl DynApiService {
    pub fn new(db: DatabaseConnection) -> Self {
        Self {
            db,
            http: reqwest::Client::new(),
            api_by_name: RwLock::new(HashMap::new()),
            api_by_id: RwLock::new(HashMap::new()),
        }
    }

    pub async fn list_paginated_api_schema(
        &self,
        tenant_id: i64,
        after: i64,
        limit: u64,
    ) -> DynApiResult<Vec<Api>> {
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
    ) -> DynApiResult<Api> {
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

    pub async fn get_api_schema_by_id(&self, tenant_id: i64, id: i64) -> DynApiResult<Api> {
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
                self.api_by_id
                    .write()
                    .await
                    .insert((tenant_id, id), Some(api.clone()));
                Ok(api)
            }
            None => {
                self.api_by_id.write().await.insert((tenant_id, id), None);
                Err(not_found(format!("api schema id={id}")))
            }
        }
    }

    pub async fn create_api_schemas(
        &self,
        tenant_id: i64,
        schemas: Vec<Api>,
    ) -> DynApiResult<Vec<Api>> {
        let mut models = Vec::with_capacity(schemas.len());
        for (i, schema) in schemas.iter().enumerate() {
            let field = |v: &Option<String>, name: &str| -> DynApiResult<String> {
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
                parser: Set(serde_json::to_value(
                    schema
                        .parser
                        .clone()
                        .ok_or_else(|| invalid(format!("`parser` is missing in schema {i}")))?,
                )
                .map_err(|e| {
                    invalid(format!(
                        "`parser` is not JSON-serializable in schema {i}: {e}"
                    ))
                })?),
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
    ) -> DynApiResult<(Vec<JsonValue>, Option<i32>)> {
        let api = self.get_api_schema_by_id(tenant_id, query_id).await?;
        self.perform_api_by_api_info(&api, paths, args, headers, body)
            .await
    }

    pub async fn perform_api_by_api_name(
        &self,
        tenant_id: i64,
        name: &str,
        mode: ApiType,
        args: Vec<String>,
        headers: HashMap<String, String>,
        body: Option<JsonValue>,
    ) -> DynApiResult<(Vec<JsonValue>, Option<i32>)> {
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
    ) -> DynApiResult<(Vec<JsonValue>, Option<i32>)> {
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
            ApiType::Create => self.http.post(&url).json(&body.expect("checked above")),
            ApiType::Read => self.http.get(&url),
            ApiType::Update => self.http.put(&url).json(&body.expect("checked above")),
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
            .map_err(|e| DynApiError::Http(format!("request failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(DynApiError::Http(format!("HTTP Error: {}", resp.status())));
        }
        let json: JsonValue = resp
            .json()
            .await
            .map_err(|e| DynApiError::Http(format!("Failed to parse JSON: {e}")))?;
        Ok((JsonQuery::new(parser.clone()).execute(&json), api_info.ttl))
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
        assert_eq!(
            normalize_api_url("https://x.test/api"),
            "https://x.test/api"
        );
        assert_eq!(
            normalize_api_url("https://x.test/api?page=1"),
            "https://x.test/api?page=1"
        );
    }

    #[test]
    fn substitute_paths_and_args_in_order() {
        assert_eq!(
            substitute_url(
                "https://x.test/:0/kind/{}?q={}",
                &["v1".into()],
                &["EUR".into(), "2".into()]
            ),
            "https://x.test/v1/kind/EUR?q=2"
        );
    }

    #[test]
    fn parser_roundtrip_operator_json() {
        let v =
            serde_json::json!([{"Match": "Data"}, "Iter", {"Select": ["currencyCode", "sell"]}]);
        let ops = parse_operators(&v).unwrap();
        let data = serde_json::json!({"Data": [{"currencyCode": "USD", "sell": "1", "cash": "2"}]});
        assert_eq!(
            JsonQuery::new(ops).execute(&data),
            vec![serde_json::json!({"currencyCode": "USD", "sell": "1"})]
        );
    }
}
