//! `sys_api_map`: dynamic HTTP API schemas + jq-style response parsers.
//!
//! Port of the API half of algorithm's `models/src/entities/admin/mod.rs`.
//! The row owns the URL template (`{}`/`:0` placeholders), HTTP mode, jq
//! parser, and TTL; [`DynApiService`] performs it and applies the parser.
//!
//! WebSocket rows (`ws://`/`wss://`) are bridged to SSE by
//! [`DynApiService::open_stream_by_api_name`]: the optional `stream` JSON
//! config lists frames sent after connect (with `{}` args substituted), and
//! every parsed incoming frame becomes an SSE `data:` event.
//!
//! The original used `integration::Api` (reqwest + per-host middleware);
//! this port uses a plain shared `reqwest::Client`.

mod entity;

use std::collections::HashMap;
use std::fmt::{Display, Formatter};
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use bytes::Bytes;
use futures_util::stream::{self, Stream};
use futures_util::{SinkExt, StreamExt};
use jq::{JsonQuery, Operator};
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QuerySelect, Set};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use tokio::sync::{RwLock, mpsc};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::{HeaderName, HeaderValue};
use tokio_tungstenite::tungstenite::protocol::Message;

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

/// WebSocket→SSE config stored in `sys_api_map.stream`.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct StreamConfig {
    /// JSON frames sent in order once the WebSocket connects. String values
    /// may contain `{}` placeholders filled from the query args.
    #[serde(default)]
    pub send: Vec<JsonValue>,
    /// SSE comment keepalive period (seconds). Defaults to 15.
    #[serde(default)]
    pub keepalive_secs: Option<u64>,
    /// Delay before reconnecting after close/error (seconds). Defaults to 3.
    #[serde(default)]
    pub reconnect_secs: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Api {
    pub id: Option<i64>,
    pub name: Option<String>,
    pub mode: Option<ApiType>,
    pub url: Option<String>,
    pub parser: Option<Vec<Operator>>,
    pub ttl: Option<i32>,
    #[serde(default)]
    pub stream: Option<StreamConfig>,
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

/// True for absolute WebSocket URLs handled by the SSE bridge.
pub fn is_websocket_url(url: &str) -> bool {
    let url = url.trim();
    url.starts_with("ws://") || url.starts_with("wss://")
}

/// Replace `{}` placeholders in every string value of a JSON frame, in order.
/// Each frame is substituted independently, so e.g. both a list request and a
/// subscribe request can use `["{}"]` with the same query arg.
fn substitute_json_args(value: &JsonValue, args: &[String]) -> JsonValue {
    match value {
        JsonValue::String(s) => {
            let mut out = s.clone();
            for arg in args {
                out = out.replacen("{}", arg, 1);
            }
            JsonValue::String(out)
        }
        JsonValue::Array(items) => JsonValue::Array(
            items
                .iter()
                .map(|item| substitute_json_args(item, args))
                .collect(),
        ),
        JsonValue::Object(map) => JsonValue::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), substitute_json_args(v, args)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn render_stream_frames(
    config: Option<&StreamConfig>,
    args: &[String],
) -> DynApiResult<Vec<String>> {
    let Some(config) = config else {
        return Ok(Vec::new());
    };
    config
        .send
        .iter()
        .map(|frame| {
            serde_json::to_string(&substitute_json_args(frame, args))
                .map_err(|e| invalid(format!("stream frame is not JSON-serializable: {e}")))
        })
        .collect()
}

fn sse_data_chunk(value: &JsonValue) -> Option<Bytes> {
    serde_json::to_string(value)
        .ok()
        .map(|json| Bytes::from(format!("data: {json}\n\n")))
}

/// Apply the row parser to one upstream WebSocket frame and format every
/// parsed value as an SSE `data:` event. Non-JSON frames are ignored.
fn parse_stream_chunks(parser: &JsonQuery, frame: &str) -> Vec<Bytes> {
    let Ok(json) = serde_json::from_str::<JsonValue>(frame) else {
        return Vec::new();
    };
    parser
        .execute(&json)
        .iter()
        .filter_map(sse_data_chunk)
        .collect()
}

fn prepare_ws_headers(
    headers: &HashMap<String, String>,
) -> DynApiResult<Vec<(HeaderName, HeaderValue)>> {
    headers
        .iter()
        .map(|(k, v)| {
            let name = HeaderName::from_bytes(k.as_bytes())
                .map_err(|e| invalid(format!("invalid WebSocket header name `{k}`: {e}")))?;
            let value = HeaderValue::from_str(v)
                .map_err(|e| invalid(format!("invalid WebSocket header `{k}`: {e}")))?;
            Ok((name, value))
        })
        .collect()
}

/// SSE-formatted chunk stream produced by [`DynApiService::open_stream_by_api_name`].
pub struct ApiStream {
    inner: Pin<Box<dyn Stream<Item = std::result::Result<Bytes, std::io::Error>> + Send>>,
}

impl Stream for ApiStream {
    type Item = std::result::Result<Bytes, std::io::Error>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.get_mut().inner.as_mut().poll_next(cx)
    }
}

async fn forward_parsed_frame(
    tx: &mpsc::Sender<std::result::Result<Bytes, std::io::Error>>,
    parser: &JsonQuery,
    frame: &str,
) -> bool {
    for chunk in parse_stream_chunks(parser, frame) {
        if tx.send(Ok(chunk)).await.is_err() {
            return false;
        }
    }
    true
}

fn spawn_ws_stream(
    url: String,
    frames: Vec<String>,
    parser: JsonQuery,
    headers: Vec<(HeaderName, HeaderValue)>,
    config: StreamConfig,
) -> ApiStream {
    // The workspace links rustls with both `aws-lc-rs` and `ring` features
    // (AWS SDK + reqwest); install one explicit provider before tungstenite
    // performs a TLS handshake or rustls panics on auto-selection.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let (tx, rx) = mpsc::channel::<std::result::Result<Bytes, std::io::Error>>(64);
    tokio::spawn(async move {
        let keepalive_secs = config.keepalive_secs.unwrap_or(15).max(1);
        let reconnect_secs = config.reconnect_secs.unwrap_or(3).max(1);
        loop {
            if tx.is_closed() {
                return;
            }
            let mut request = match url.as_str().into_client_request() {
                Ok(request) => request,
                Err(_) => return,
            };
            for (name, value) in &headers {
                request.headers_mut().insert(name.clone(), value.clone());
            }
            let connected =
                tokio::time::timeout(Duration::from_secs(10), connect_async(request)).await;
            let Ok(Ok((ws, _))) = connected else {
                tokio::time::sleep(Duration::from_secs(reconnect_secs)).await;
                continue;
            };
            let (mut write, mut read) = ws.split();
            let mut sent = true;
            for frame in &frames {
                if write.send(Message::text(frame.clone())).await.is_err() {
                    sent = false;
                    break;
                }
            }
            if !sent {
                tokio::time::sleep(Duration::from_secs(reconnect_secs)).await;
                continue;
            }
            let mut keepalive = tokio::time::interval(Duration::from_secs(keepalive_secs));
            keepalive.tick().await;
            let mut should_reconnect = false;
            loop {
                tokio::select! {
                    _ = tx.closed() => return,
                    _ = keepalive.tick() => {
                        if tx
                            .send(Ok(Bytes::from_static(b": keepalive\n\n")))
                            .await
                            .is_err()
                        {
                            return;
                        }
                    }
                    msg = read.next() => match msg {
                        Some(Ok(Message::Text(text))) => {
                            if !forward_parsed_frame(&tx, &parser, text.as_str()).await {
                                return;
                            }
                        }
                        Some(Ok(Message::Binary(data))) => {
                            let text = String::from_utf8_lossy(&data);
                            if !forward_parsed_frame(&tx, &parser, &text).await {
                                return;
                            }
                        }
                        Some(Ok(Message::Ping(payload))) => {
                            if write.send(Message::Pong(payload)).await.is_err() {
                                should_reconnect = true;
                            }
                        }
                        Some(Ok(Message::Close(_))) | None | Some(Err(_)) => {
                            should_reconnect = true;
                        }
                        _ => {}
                    },
                }
                if should_reconnect {
                    break;
                }
            }
            tokio::time::sleep(Duration::from_secs(reconnect_secs)).await;
        }
    });

    ApiStream {
        inner: Box::pin(stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|item| (item, rx))
        })),
    }
}

fn api_from_model(m: api_map::Model) -> DynApiResult<Api> {
    let stream = match m.stream {
        Some(value) if !value.is_null() => Some(
            serde_json::from_value(value)
                .map_err(|e| invalid(format!("stream không phải StreamConfig hợp lệ: {e}")))?,
        ),
        _ => None,
    };
    Ok(Api {
        id: Some(m.id),
        name: Some(m.name),
        mode: Some(ApiType::from(m.mode)),
        url: Some(m.url),
        parser: Some(parse_operators(&m.parser)?),
        ttl: m.ttl,
        stream,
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
                stream: Set(match &schema.stream {
                    Some(stream) => Some(serde_json::to_value(stream).map_err(|e| {
                        invalid(format!(
                            "`stream` is not JSON-serializable in schema {i}: {e}"
                        ))
                    })?),
                    None => None,
                }),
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

    /// Open a WebSocket→SSE stream for a `sys_api_map` row. Returns `Ok(None)`
    /// when the row URL is HTTP(S) so callers can keep the JSON path untouched.
    pub async fn open_stream_by_api_name(
        &self,
        tenant_id: i64,
        name: &str,
        args: Vec<String>,
        headers: HashMap<String, String>,
    ) -> DynApiResult<Option<ApiStream>> {
        let api = self
            .get_api_schema_by_name(tenant_id, name, ApiType::Read)
            .await?;
        self.open_stream_for_api(api, args, headers)
    }

    /// Same as [`Self::open_stream_by_api_name`] but addressed by the numeric
    /// `sys_api_map.id` row (scoped to `tenant_id`).
    pub async fn open_stream_by_api_id(
        &self,
        tenant_id: i64,
        query_id: i64,
        args: Vec<String>,
        headers: HashMap<String, String>,
    ) -> DynApiResult<Option<ApiStream>> {
        let api = self.get_api_schema_by_id(tenant_id, query_id).await?;
        self.open_stream_for_api(api, args, headers)
    }

    fn open_stream_for_api(
        &self,
        api: Api,
        args: Vec<String>,
        headers: HashMap<String, String>,
    ) -> DynApiResult<Option<ApiStream>> {
        let url = substitute_url(
            api.url
                .as_deref()
                .ok_or_else(|| invalid("Api is broken, missing `url`"))?,
            &[],
            &args,
        );
        if !is_websocket_url(&url) {
            return Ok(None);
        }
        let parser = JsonQuery::new(
            api.parser
                .as_ref()
                .ok_or_else(|| invalid("Api is broken, missing `parser`"))?
                .clone(),
        );
        let config = api.stream.unwrap_or_default();
        let frames = render_stream_frames(Some(&config), &args)?;
        let request_headers = prepare_ws_headers(&headers)?;
        Ok(Some(spawn_ws_stream(
            url,
            frames,
            parser,
            request_headers,
            config,
        )))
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

    #[test]
    fn websocket_url_detection() {
        assert!(is_websocket_url("ws://example.test/quotes"));
        assert!(is_websocket_url("wss://example.test/quotes"));
        assert!(!is_websocket_url("https://example.test/quotes"));
    }

    #[test]
    fn stream_frames_substitute_args_per_frame() {
        let config: StreamConfig = serde_json::from_value(serde_json::json!({
            "send": [
                {"p": "/lastprices/list", "i": 1, "d": ["{}"]},
                {"p": "/subscribe/addList", "i": 2, "d": ["{}"]}
            ]
        }))
        .unwrap();
        let frames = render_stream_frames(Some(&config), &["XAUUSD".into()]).unwrap();
        let parsed: Vec<JsonValue> = frames
            .iter()
            .map(|frame| serde_json::from_str(frame).unwrap())
            .collect();
        assert_eq!(
            parsed,
            vec![
                serde_json::json!({"p": "/lastprices/list", "i": 1, "d": ["XAUUSD"]}),
                serde_json::json!({"p": "/subscribe/addList", "i": 2, "d": ["XAUUSD"]}),
            ]
        );
    }

    #[test]
    fn stream_parser_emits_sse_per_item_and_ignores_acks() {
        let ops = parse_operators(&serde_json::json!([{"Match": "d"}, "Iter"])).unwrap();
        let parser = JsonQuery::new(ops);
        let chunks = parse_stream_chunks(
            &parser,
            r#"{"p":"/lastprices/list","i":1,"d":[{"s":"XAUUSD","b":1.5}]}"#,
        );
        assert_eq!(chunks.len(), 1);
        let text = std::str::from_utf8(&chunks[0]).unwrap();
        assert!(text.starts_with("data: "));
        assert!(text.ends_with("\n\n"));
        let payload: JsonValue = serde_json::from_str(&text[6..text.len() - 2]).unwrap();
        assert_eq!(payload, serde_json::json!({"s": "XAUUSD", "b": 1.5}));
        assert!(parse_stream_chunks(&parser, r#"{"p":"/subscribe/addList","i":2}"#).is_empty());
        assert!(parse_stream_chunks(&parser, "not-json").is_empty());
    }

    #[test]
    fn stream_config_roundtrips_via_api_model() {
        let cfg: StreamConfig =
            serde_json::from_value(serde_json::json!({"send": [{"p": "/x"}]})).unwrap();
        assert_eq!(cfg.send.len(), 1);
        assert_eq!(cfg.keepalive_secs, None);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn ws_stream_sends_frames_and_bridges_parsed_updates_to_sse() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(socket).await.unwrap();
            for _ in 0..2 {
                let message = ws.next().await.unwrap().unwrap();
                let text = message.into_text().unwrap();
                let value: JsonValue = serde_json::from_str(text.as_str()).unwrap();
                assert_eq!(value["d"][0], "XAUUSD");
            }
            ws.send(Message::text(
                r#"{"p":"/lastprices/list","i":1,"d":[{"s":"XAUUSD","b":3632.72,"a":3633.03}]}"#,
            ))
            .await
            .unwrap();
            ws.send(Message::text(r#"{"p":"/subscribe/addList","i":2}"#))
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_millis(500)).await;
        });

        let config = StreamConfig {
            send: vec![
                serde_json::json!({"p": "/lastprices/list", "i": 1, "d": ["{}"]}),
                serde_json::json!({"p": "/subscribe/addList", "i": 2, "d": ["{}"]}),
            ],
            keepalive_secs: Some(1),
            reconnect_secs: Some(1),
        };
        let frames = render_stream_frames(Some(&config), &["XAUUSD".into()]).unwrap();
        let parser = JsonQuery::new(vec![Operator::Match("d".into()), Operator::Iter]);
        let mut stream = spawn_ws_stream(
            format!("ws://{addr}/quotes"),
            frames,
            parser,
            Vec::new(),
            config,
        );

        let chunk = tokio::time::timeout(Duration::from_secs(2), stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let text = std::str::from_utf8(&chunk).unwrap();
        assert!(text.starts_with("data: "));
        assert!(text.ends_with("\n\n"));
        let payload: JsonValue = serde_json::from_str(&text[6..text.len() - 2]).unwrap();
        assert_eq!(payload["s"], "XAUUSD");
        assert_eq!(payload["b"], 3632.72);

        server.abort();
    }
}
