//! Public-surface route modules (formerly the `api` crate).
//!
//! The library holds the route modules and the admin guard; the
//! `server` subcommand wires them into the public listener (UDS +
//! loopback TCP) at boot.

pub mod hmac;
pub mod image_map;
pub mod images;
pub mod ingest;
pub mod tenant_admin;
pub mod modules;
pub mod route_alias;
pub mod v1;
pub mod version;
pub mod webhook;

pub use ingest::ingest_configure;
pub use modules::tenant_module;
pub use webhook::webhook_configure;
