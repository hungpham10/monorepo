//! `lazycat-api` composition root.
//!
//! The library holds the route modules and the admin guard; `src/main.rs`
//! wires them into the public listener (UDS + loopback TCP) at boot.

pub mod admin;
pub mod modules;

pub use admin::admin_db_guard;
pub use modules::tenant_module;
