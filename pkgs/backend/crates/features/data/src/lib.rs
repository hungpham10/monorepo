//! Tenant runtime data: bundle loading + per-tenant runtime state.
//!
//! Đợt 2 scope is metadata + readiness only; the catalog `Snapshot` (from the
//! Google Sheet) joins `TenantRuntime` in Đợt 3. No DB access here — the
//! bundle is the only input.

pub mod load;
pub mod tenant;

pub use load::{DataError, load_bundle, runtimes_from_bundle};
pub use tenant::{TenantRuntime, TenantStatus};
