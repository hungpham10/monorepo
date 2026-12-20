use crate::entity::host_slug;
use crate::entity::tenant::{self, Model as TenantModel};
use crate::error::Result;
use crate::validation::{normalize_host, validate_host, validate_slug};
use sea_orm::ColumnTrait;
use sea_orm::entity::prelude::EntityTrait;
use sea_orm::sea_query::OnConflict;
use sea_orm::{
    ActiveModelTrait, ConnectionTrait, DatabaseConnection, IntoActiveModel, QueryFilter, Set,
    TransactionTrait,
};

pub struct TenantStore {
    db: DatabaseConnection,
}

impl TenantStore {
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }

    pub fn db(&self) -> &DatabaseConnection {
        &self.db
    }

    // ============================================================
    // Tenant / Host / Slug
    // ============================================================

    pub async fn tenant_by_host(&self, host: &str) -> Result<Option<TenantModel>> {
        let host = normalize_host(host);
        Ok(tenant::Entity::find()
            .filter(tenant::Column::Host.eq(host))
            .one(&self.db)
            .await?)
    }

    pub async fn tenant_id_by_host(&self, host: &str) -> Result<Option<i64>> {
        Ok(self.tenant_by_host(host).await?.map(|t| t.id))
    }

    pub async fn list_tenants(&self) -> Result<Vec<TenantModel>> {
        Ok(tenant::Entity::find()
            .filter(tenant::Column::Active.eq(true))
            .all(&self.db)
            .await?)
    }

    pub async fn upsert_tenant(
        &self,
        host: &str,
        id: i64,
        brand: String,
        theme: serde_json::Value,
        active: bool,
    ) -> Result<TenantModel> {
        validate_host(host)?;
        validate_slug(host)?; // slug is derived from host in MVP

        let txn = self.db.begin().await?;

        let existing = tenant::Entity::find()
            .filter(tenant::Column::Host.eq(host))
            .one(&txn)
            .await?;

        let model = if let Some(existing) = existing {
            let mut active_model = existing.into_active_model();
            active_model.id = Set(id);
            active_model.brand = Set(brand);
            active_model.theme = Set(theme);
            active_model.active = Set(active);
            active_model.update(&txn).await?
        } else {
            tenant::ActiveModel {
                host: Set(host.to_string()),
                id: Set(id),
                brand: Set(brand),
                theme: Set(theme),
                active: Set(active),
                ..Default::default()
            }
            .insert(&txn)
            .await?
        };

        // Upsert host_slug
        let slug = host.to_string(); // MVP: slug = host
        host_slug::Entity::insert(host_slug::ActiveModel {
            host: Set(host.to_string()),
            slug: Set(slug),
            ..Default::default()
        })
        .on_conflict(
            OnConflict::columns([host_slug::Column::Host, host_slug::Column::Slug])
                .do_nothing()
                .to_owned(),
        )
        .exec(&txn)
        .await?;

        txn.commit().await?;
        Ok(model)
    }

    // ============================================================
    // Health check
    // ============================================================

    pub async fn slug_by_host(&self, host: &str) -> Result<Option<String>> {
        Ok(host_slug::Entity::find()
            .filter(host_slug::Column::Host.eq(normalize_host(host)))
            .one(&self.db)
            .await?
            .map(|row| row.slug))
    }

    pub async fn ping(&self) -> Result<()> {
        self.db
            .query_all(sea_orm::Statement::from_string(
                sea_orm::DatabaseBackend::Postgres,
                "SELECT 1".to_string(),
            ))
            .await?;
        Ok(())
    }
}
