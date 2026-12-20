mod error;
mod master_key;
mod vault;

pub use error::{CryptoError, Result};
pub use master_key::MasterKey;
pub use vault::{
    VAULT_VERSION, constant_time_eq, open, open_bundle, seal, seal_bundle, sha256_hex,
};
