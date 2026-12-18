//! Tenant runtime data: configuration, bundle loading, per-tenant runtime
//! state, and the in-RAM catalog `Snapshot`.
//!
//! Đợt 3 pipeline (`docs/08`, `docs/09`): Sheet/CSV → normalize → Snapshot
//! (persisted to `snapshot.json` + Postgres search store) → RAM. This crate
//! owns all I/O; `api` handlers only read `runtime.snapshot()`.

pub use tokio;

pub mod bundle_generate;
pub mod config;
pub mod csv;
pub mod google;
pub mod load;
pub mod normalize;
pub mod refresh;
pub mod reload;
pub mod report;
pub mod snapshot;
pub mod source;
pub mod store;
pub mod tenant;
pub mod validate;

pub use config::{
    ConfigError, DataConfig, SheetSource, TenantDataConfig, parse_refresh_interval, slug_upper,
};
pub use csv::CsvSource;
pub use google::GoogleSource;
pub use load::{DataError, load_bundle, runtimes_from_bundle};
pub use normalize::normalize;
pub use refresh::{
    build_snapshot, load_snapshot, make_data_version, refresh_with_guard, run_refresh,
    save_snapshot, spawn_refresh_loop, warm_start,
};
pub use snapshot::Snapshot;
pub use source::{RawSheets, Source, SourceError};
pub use store::{
    ActiveCatalog, BatchHandle, CatalogStore, MemoryCatalogStore, PgCatalogStore, PublishOutcome,
    StoreError, StoreResult, TABS,
};
pub use tenant::{TenantRuntime, TenantStatus};
pub use validate::parse_price_value;
