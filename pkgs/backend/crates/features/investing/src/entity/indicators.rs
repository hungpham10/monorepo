//! `SeaORM` Entity for storing indicator metadata
//!
//! Maps to the `ohcl_indicators` table.

use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq)]
#[sea_orm(table_name = "ohcl_indicators")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub created_at: Option<DateTimeUtc>,
    pub updated_at: Option<DateTimeUtc>,
    pub tenant_id: i64,
    pub name: String,
    pub stable_state: i64,
    pub current_state: i64,
    pub description: Option<String>,
    pub source: Option<String>,
    pub context: Option<Json>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

/// Lifecycle state of an indicator.
///
/// Stored as `i32` in the database so adding new states
/// between existing ones is always safe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IndicatorState {
    #[default]
    Unknown = 0,
    /// Initial draft — source can still be edited.
    Draft = 1,
    /// Compiled, IR stored, ready for compute.
    Committed = 2,
}

impl From<IndicatorState> for i32 {
    fn from(s: IndicatorState) -> Self {
        s as i32
    }
}

impl TryFrom<i32> for IndicatorState {
    type Error = i32;

    fn try_from(v: i32) -> Result<Self, Self::Error> {
        match v {
            0 => Ok(Self::Unknown),
            1 => Ok(Self::Draft),
            2 => Ok(Self::Committed),
            _ => Err(v),
        }
    }
}
