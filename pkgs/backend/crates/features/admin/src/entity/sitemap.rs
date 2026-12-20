use sea_orm::entity::prelude::*;

/// `sys_sitemap` theo schema mono hiện hành (`sql/*/04`):
/// khác bản algorithm ở `hidden` + `required_role_id`.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "sys_sitemap")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub tenant_id: i64,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
    pub loc: String,
    pub freq: String,
    pub priority: f64,
    pub hidden: bool,
    pub required_role_id: Option<i64>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
