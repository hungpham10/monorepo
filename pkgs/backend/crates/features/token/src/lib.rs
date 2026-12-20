mod entity;
mod error;
mod store;

pub use entity::{TokenMap, UserEntity, token_map};
pub use error::{Result, TokenError};
pub use store::{TokenStore, new_token_store};

use std::sync::Arc;

/// Combined token services facade
pub struct TokenServices {
    pub store: Arc<TokenStore>,
}

impl TokenServices {
    pub fn new(store: Arc<TokenStore>) -> Self {
        Self { store }
    }
}
