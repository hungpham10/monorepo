use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq)]
#[sea_orm(table_name = "sys_tenant")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub host: String,
    pub id: i64,
    pub brand: String,
    pub theme: serde_json::Value,
    pub active: bool,
    pub static_cache_ttl_secs: i32,
    pub jwt_mode: Option<String>,
    pub jwt_secret: Option<i64>,
    pub oidc_jwks_url: Option<String>,
    pub oidc_issuer: Option<String>,
    pub oidc_client_id: Option<String>,
    pub oidc_client_secret: Option<i64>,
    pub oidc_expected_alg: Option<String>,
    pub session_secret: Option<i64>,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
