//! Config-name driven deserialization for `typetag`-style trait objects.
//!
//! `typetag`'s registry is private to its own macro expansion, so a config name
//! cannot select a concrete deserializer without a tag in the payload. This crate
//! adds that mapping: a registry keyed by config name that parses the body
//! straight into the concrete type and boxes it as the trait object.
//!
//! Usage:
//!
//! ```ignore
//! pub trait Input: Send + Sync + typetag::Deserialize {
//!     fn check(&self) -> Result<(), Vec<FieldError>>;
//! }
//!
//! library_typetag::define_registry!(dyn Input, InputEntry, parse);
//!
//! #[derive(serde::Deserialize)]
//! struct CreateUser { name: String }
//!
//! #[typetag::serde]
//! #[library_typetag::register]
//! impl Input for CreateUser { ... }
//!
//! let input = parse("CreateUser", body)?;
//! ```

use std::error::Error as StdError;
use std::fmt;

#[doc(hidden)]
pub use inventory;
#[doc(hidden)]
pub use serde_json;
/// Adds the annotated impl to the config registry.
pub use typetag_macros::register;

/// Error type for config-based parsing.
#[derive(Debug)]
pub enum ParseError {
    UnknownType(String),
    SerdeJson(serde_json::Error),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::UnknownType(name) => write!(f, "unknown input type: {name}"),
            ParseError::SerdeJson(error) => write!(f, "{error}"),
        }
    }
}

impl StdError for ParseError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            ParseError::SerdeJson(error) => Some(error),
            ParseError::UnknownType(_) => None,
        }
    }
}

impl From<serde_json::Error> for ParseError {
    fn from(error: serde_json::Error) -> Self {
        ParseError::SerdeJson(error)
    }
}

/// Items the generated code references.
#[doc(hidden)]
pub mod __private {
    pub use crate::ParseError;
    pub use crate::inventory;
    pub use crate::serde_json;

    /// Parse function stored in the registry.
    pub type Decode<T> = fn(&[u8]) -> Result<Box<T>, serde_json::Error>;
}

/// Declare a config registry for the trait object type `$object`.
///
/// Generates in the calling module:
/// - `$entry`: a record type registered with `inventory`
/// - `$parse`: `fn(&str, &[u8]) -> Result<Box<$object>, ParseError>`
/// - an inherent `const fn typetag_register_input` on `impl dyn $object`
///
/// The inherent function is what `#[register]` calls, mirroring `typetag`'s
/// split between trait-level and impl-level macros: the impl side never has to
/// name `$entry`, so it expands cleanly from any module.
///
/// ```ignore
/// library_typetag::define_registry!(dyn Input, InputEntry, parse);
/// ```
#[macro_export]
macro_rules! define_registry {
    ($object:ty, $entry:ident, $parse:ident) => {
        #[doc(hidden)]
        pub struct $entry {
            pub name: &'static str,
            pub decode: $crate::__private::Decode<$object>,
        }

        $crate::inventory::collect!($entry);

        impl $object {
            #[doc(hidden)]
            #[allow(dead_code)]
            pub const fn typetag_register_input(
                name: &'static str,
                decode: $crate::__private::Decode<$object>,
            ) -> $entry {
                $entry { name, decode }
            }
        }

        #[doc(hidden)]
        pub fn $parse(
            configured: &str,
            body: &[u8],
        ) -> ::core::result::Result<::std::boxed::Box<$object>, $crate::ParseError> {
            static TABLE: ::std::sync::OnceLock<
                ::std::collections::HashMap<&'static str, $crate::__private::Decode<$object>>,
            > = ::std::sync::OnceLock::new();

            let table = TABLE.get_or_init(|| {
                let mut map = ::std::collections::HashMap::new();
                for entry in $crate::inventory::iter::<$entry> {
                    map.insert(entry.name, entry.decode);
                }
                map
            });

            let decode = table
                .get(configured)
                .ok_or_else(|| $crate::ParseError::UnknownType(configured.to_owned()))?;

            decode(body).map_err($crate::ParseError::from)
        }
    };
}
