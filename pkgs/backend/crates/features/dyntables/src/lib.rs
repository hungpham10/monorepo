//! `sys_table_map` + `sys_database_map`: per-tenant dynamic table schemas and
//! RDBMS read/write through a DSN sealed in `sys_token_map`.
//!
//! Port of the table half of algorithm's `models/src/entities/admin/mod.rs`.
//! Fixes the original `setup_database_connection_for_table` argument swap:
//! `token` is the service name in `sys_token_map`, `dsn` is the plaintext.

mod entity;

use std::collections::HashMap;
use std::fmt::{Display, Formatter};
use std::sync::Arc;
use std::time::Duration;

use sea_orm::sea_query::{Alias, Condition, Expr, OnConflict, Query};
use sea_orm::{
    ColumnTrait, ConnectOptions, ConnectionTrait, Database, DatabaseBackend, DatabaseConnection,
    DbErr, EntityTrait, QueryFilter, QuerySelect, Set, StatementBuilder, TransactionTrait,
    Value as OrmValue,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map as JsonMap, Value as JsonValue};
use token::{TokenError, TokenStore};
use tokio::sync::RwLock;

use crate::entity::{DatabaseMap, TableMap, database_map, table_map};

#[derive(Debug, thiserror::Error)]
pub enum DynTableError {
    #[error("database: {0}")]
    Db(#[from] DbErr),
    #[error("token: {0}")]
    Token(#[from] TokenError),
    #[error("invalid request: {0}")]
    Invalid(String),
    #[error("not found: {0}")]
    NotFound(String),
}

pub type DynTableResult<T> = std::result::Result<T, DynTableError>;

fn not_found(msg: impl Into<String>) -> DynTableError {
    DynTableError::NotFound(msg.into())
}

fn invalid(msg: impl Into<String>) -> DynTableError {
    DynTableError::Invalid(msg.into())
}

// ─── DTOs (giữ ngữ nghĩa/ánh xạ i32 như algorithm) ─────────────────────────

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

fn parse_columns(value: &JsonValue) -> DynTableResult<Vec<ColumnDescription>> {
    #[derive(Deserialize)]
    struct Schema {
        columns: Vec<ColumnDescription>,
    }
    Ok(serde_json::from_value::<Schema>(value.clone())
        .map_err(|e| invalid(format!("schema không hợp lệ: {e}")))?
        .columns)
}

fn table_from_model(m: table_map::Model) -> DynTableResult<Table> {
    Ok(Table {
        id: Some(m.id),
        table: Some(m.name),
        backend: Some(BackendType::from(m.backend)),
        columns: Some(parse_columns(&m.schema)?),
    })
}

// ─── Service ────────────────────────────────────────────────────────────────

pub struct DynTableService {
    db: DatabaseConnection,
    tokens: Arc<TokenStore>,
    connections: RwLock<HashMap<(i64, String), DatabaseConnection>>,
}

impl DynTableService {
    pub fn new(db: DatabaseConnection, tokens: Arc<TokenStore>) -> Self {
        Self {
            db,
            tokens,
            connections: RwLock::new(HashMap::new()),
        }
    }

    pub async fn list_paginated_table_schema(
        &self,
        tenant_id: i64,
        after: i64,
        limit: u64,
    ) -> DynTableResult<Vec<Table>> {
        let rows = TableMap::find()
            .filter(table_map::Column::TenantId.eq(tenant_id))
            .filter(table_map::Column::Id.gt(after))
            .limit(limit)
            .all(&self.db)
            .await?;
        rows.into_iter().map(table_from_model).collect()
    }

    pub async fn is_database_connection_setup(&self, tenant_id: i64) -> DynTableResult<bool> {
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
    ) -> DynTableResult<()> {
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
    ) -> DynTableResult<()> {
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
            .update_columns([database_map::Column::Token, database_map::Column::UpdatedAt])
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
    ) -> DynTableResult<Vec<Table>> {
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

    pub async fn get_table_info_by_id(
        &self,
        tenant_id: i64,
        table_id: i64,
    ) -> DynTableResult<Table> {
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
    ) -> DynTableResult<DatabaseConnection> {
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

        let dsn_bytes = self
            .tokens
            .get_service_token(tenant_id, &token_name)
            .await?;
        let dsn = String::from_utf8(dsn_bytes).map_err(|e| {
            invalid(format!(
                "DSN lưu trong token '{token_name}' không phải UTF-8: {e}"
            ))
        })?;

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
    ) -> DynTableResult<HashMap<String, Vec<JsonValue>>> {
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
    ) -> DynTableResult<usize> {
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
    ) -> DynTableResult<usize> {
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
    ) -> DynTableResult<HashMap<String, Vec<JsonValue>>> {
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
            stmt.cond_where(Condition::all().add(Expr::col(Alias::new(pkey)).gt(Expr::val(after))));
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
                    Condition::all().add(Expr::col(Alias::new(col_name.as_str())).eq(orm_val)),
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

        let col_names: Vec<String> = columns.iter().filter_map(|c| c.name.clone()).collect();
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
