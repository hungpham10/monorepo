//! `backend` binary library: CLI subcommand implementations.
//!
//! `src/main.rs` is a thin clap dispatch (same shape as
//! `opsense-rs/crates/opsense`): each subcommand delegates to a module
//! here — [`serve`] boots the public listener, [`token`] encrypts/decrypts
//! `sys_token_map` blobs offline, and [`api`] holds the route modules the
//! server mounts.

pub mod api;
pub mod bundle;
pub mod device;
pub mod serve;
pub mod token;
