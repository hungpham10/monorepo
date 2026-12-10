pub mod error;
pub mod store;
pub mod entity;

pub use error::{TokenError, Result};
pub use store::{TokenStore, new_token_store};
pub use entity::{TokenMap, UserEntity};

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