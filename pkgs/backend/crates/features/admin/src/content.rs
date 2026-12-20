//! `sys_articlemap` / `sys_sitemap`: article metadata and public sitemap rows.
//!
//! `insert_or_update_sites` writes `hidden=false` because the mono schema
//! requires `required_role_id` when `hidden` is true.

use chrono::{DateTime, Utc};
use sea_orm::sea_query::OnConflict;
use sea_orm::{ColumnTrait, DatabaseConnection, DbErr, EntityTrait, QueryFilter, Set};
use serde::{Deserialize, Serialize};

use crate::entity::{ArticleMap, Sitemap, article_map, sitemap};

#[derive(Debug, thiserror::Error)]
pub enum ContentError {
    #[error("database: {0}")]
    Db(#[from] DbErr),
}

pub type ContentResult<T> = std::result::Result<T, ContentError>;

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

pub struct ContentService {
    db: DatabaseConnection,
}

impl ContentService {
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }

    pub async fn insert_or_update_sites(
        &self,
        tenant_id: i64,
        sites: Vec<Site>,
    ) -> ContentResult<()> {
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

    pub async fn list_sites(&self, tenant_id: i64) -> ContentResult<Vec<Site>> {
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
    ) -> ContentResult<()> {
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
    ) -> ContentResult<()> {
        self.insert_or_update_articles(tenant_id, articles).await
    }

    pub async fn list_articles(&self, tenant_id: i64) -> ContentResult<Vec<Article>> {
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
}
