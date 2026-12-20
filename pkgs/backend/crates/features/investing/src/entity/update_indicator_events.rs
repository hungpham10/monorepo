//! `SeaORM` Entity for tracking indicator state transitions
//!
//! Maps to the `ohcl_update_indicator_events` table.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq)]
#[sea_orm(table_name = "ohcl_update_indicator_events")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub created_at: Option<DateTimeUtc>,
    pub updated_at: Option<DateTimeUtc>,
    pub tenant_id: i64,
    pub indicator: i64,
    pub previous_state: i32,
    pub current_state: i32,
    pub source: String,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::indicators::Entity",
        from = "Column::Indicator",
        to = "super::indicators::Column::Id"
    )]
    Indicator,
}

impl ActiveModelBehavior for ActiveModel {}
