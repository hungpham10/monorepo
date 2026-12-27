use sea_orm::entity::prelude::*;

/// `sys_api_map` — `parser` lưu `Vec<jq::Operator>` dạng JSONB.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq)]
#[sea_orm(table_name = "sys_api_map")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub tenant_id: i64,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
    pub mode: i32,
    pub name: String,
    pub url: String,
    pub parser: serde_json::Value,
    pub ttl: Option<i32>,
    /// WebSocket→SSE configuration (`{"send":[...]}`); NULL for HTTP rows.
    pub stream: Option<serde_json::Value>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
