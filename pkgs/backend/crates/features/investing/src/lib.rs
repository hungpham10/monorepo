//! Investing feature: OHCL candles (v1) + gold stores/prices (v2),
//! port từ algorithm (`services/src/api/investing`, `models/.../investing`).
//!
//! Wiring: `cmds::serve` build [`InvestingService`] khi `DB_DSN` +
//! `MASTER_KEY` có mặt (DATABASE_URL là fallback cũ), mount [`routes::configure`] theo slug của từng
//! tenant trong bundle. Chưa port: pine compile/compute, heatmap/RRG,
//! SSE last-price, WS v3, store search (xem routes.rs).

mod entity;
mod graphql;
mod ohcl;
mod routes;
mod service;

use std::collections::HashMap;
use std::sync::Arc;

use dynapi::DynApiService;
use token::TokenStore;

pub use dynapi::ApiType;
pub use graphql::{MutationRoot as InvestingMutation, QueryRoot as InvestingQuery};
pub use ohcl::QueryCandleSticks;
pub use routes::configure;
pub use service::{Investing, Price, Product, Store, Symbol};

/// Service dùng chung cho mọi tenant (DB + registry + token store dùng
/// chung một pool; tenant_id đi theo lúc mount route).
pub struct InvestingService {
    pub model: Investing,
    pub candles: QueryCandleSticks,
    pub registry: Arc<DynApiService>,
    pub tokens: Arc<TokenStore>,
    /// Device key auth cho các route ghi (vd. cập nhật giá). `None` = không
    /// kiểm tra chữ ký (chế độ cũ).
    pub devices: Option<Arc<device::DeviceService>>,
    /// `MAP_INVESTING_API` env: JSON `name → sys_api_map.name` như bản gốc.
    pub api_mapping: HashMap<String, String>,
}

impl InvestingService {
    pub fn new(
        db: sea_orm::DatabaseConnection,
        registry: Arc<DynApiService>,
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
            devices: None,
            api_mapping,
        })
    }

    pub fn with_devices(mut self, devices: Arc<device::DeviceService>) -> Self {
        self.devices = Some(devices);
        self
    }
}
