//! Tenant runtime data: configuration, bundle loading, per-tenant runtime
//! state, and the in-RAM catalog `Snapshot`.
//!
//! Đợt 3 pipeline (`docs/08`, `docs/09`): Sheet/CSV → normalize → Snapshot
//! (persisted to `snapshot.json` + Postgres search store) → RAM. This crate
//! owns all I/O; `api` handlers only read `runtime.snapshot()`.

pub mod config;
pub mod load;
pub mod snapshot;
pub mod tenant;

pub use config::{
    ConfigError, DataConfig, SheetSource, TenantDataConfig, parse_refresh_interval, slug_upper,
};
pub use load::{DataError, load_bundle, runtimes_from_bundle};
pub use snapshot::Snapshot;
pub use tenant::{TenantRuntime, TenantStatus};
