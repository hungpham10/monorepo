//! Investing feature: OHCL candles (v1) + gold stores/prices (v2),
//! port từ algorithm (`services/src/api/investing`, `models/.../investing`).
//!
//! Wiring: `cmds::serve` build [`InvestingService`] khi `DATABASE_URL` +
//! `MASTER_KEY` có mặt, mount [`routes::configure`] theo slug của từng
//! tenant trong bundle. Chưa port: pine compile/compute, heatmap/RRG,
//! SSE last-price, WS v3, astra-render, store search (xem routes.rs).

pub mod entity;
pub mod ohcl;
pub mod routes;
pub mod service;

use std::collections::HashMap;
use std::sync::Arc;

use admin::SysRegistryService;
use service::Investing;
use token::TokenStore;

pub use admin::sys_registry::ApiType;
pub use ohcl::QueryCandleSticks;
pub use service::{Indicator, Price, Product, Store, Symbol};

/// Service dùng chung cho mọi tenant (DB + registry + token store dùng
/// chung một pool; tenant_id đi theo lúc mount route).
pub struct InvestingService {
    pub model: Investing,
    pub candles: QueryCandleSticks,
    pub registry: Arc<SysRegistryService>,
    pub tokens: Arc<TokenStore>,
    /// `MAP_INVESTING_API` env: JSON `name → sys_api_map.name` như bản gốc.
    pub api_mapping: HashMap<String, String>,
}

impl InvestingService {
    pub fn new(
        db: sea_orm::DatabaseConnection,
        registry: Arc<SysRegistryService>,
        tokens: Arc<TokenStore>,
    ) -> Result<Self, std::io::Error> {
        let api_mapping: HashMap<String, String> = serde_json::from_str(
            &std::env::var("MAP_INVESTING_API").unwrap_or_else(|_| "{}".to_string()),
        )
        .unwrap_or_default();
        Ok(Self {
            model: Investing::new(db),
            candles: QueryCandleSticks::new(reqwest::Client::new())?,
            registry,
            tokens,
            api_mapping,
        })
    }
}
