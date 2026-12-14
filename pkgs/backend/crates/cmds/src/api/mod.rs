//! Public-surface route modules (formerly the `api` crate).
//!
//! The library holds the route modules and the admin guard; the
//! `server` subcommand wires them into the public listener (UDS +
//! loopback TCP) at boot.

pub mod admin;
pub mod hmac;
pub mod ingest;
pub mod modules;
pub mod v1;
pub mod version;
pub mod webhook;

pub use admin::admin_db_guard;
pub use ingest::ingest_configure;
pub use modules::tenant_module;
pub use webhook::webhook_configure;
