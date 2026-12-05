use std::any::Any;

use library_typetag::define_registry;
use typetag::Deserialize;

#[derive(Debug)]
pub struct FieldError {
    pub field: &'static str,
    pub message: &'static str,
}

/// Trait for validated input. Each route declares its concrete type in config.
pub trait Input: Send + Sync + Deserialize {
    /// Validate fields after deserialization. Return `Err(vec)` for invalid data.
    fn check(&self) -> Result<(), Vec<FieldError>> {
        Ok(())
    }

    /// Return self as `&dyn Any` for downcasting.
    fn as_any(&self) -> &dyn Any;
}

/// Downcast a boxed Input to a concrete type.
pub fn downcast<T: 'static>(input: &dyn Input) -> Result<&T, crate::ApiError> {
    input
        .as_any()
        .downcast_ref::<T>()
        .ok_or_else(|| crate::ApiError::bad_request("input type mismatch"))
}

define_registry!(dyn Input, InputEntry, parse);

pub use library_typetag::ParseError;
