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
//! library_typetag::define_registry!(dyn Input, InputEntry, parse_data, parse_query);
//!
//! #[derive(serde::Deserialize)]
//! struct CreateUser { name: String }
//!
//! #[typetag::serde]
//! #[library_typetag::register]
//! impl Input for CreateUser { ... }
//!
//! let input = parse_data("CreateUser", body)?;
//! ```

use std::error::Error as StdError;
use std::fmt;

#[doc(hidden)]
pub use inventory;
#[doc(hidden)]
pub use serde_json;
#[doc(hidden)]
pub use serde_urlencoded;
/// Adds the annotated impl to the config registry.
pub use typetag_macros::register;

/// Error type for config-based parsing.
#[derive(Debug)]
pub enum ParseError {
    UnknownType(String),
    SerdeJson(serde_json::Error),
    SerdeQuery(serde_urlencoded::de::Error),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::UnknownType(name) => write!(f, "unknown input type: {name}"),
            ParseError::SerdeJson(error) => write!(f, "{error}"),
            ParseError::SerdeQuery(error) => write!(f, "{error}"),
        }
    }
}

impl StdError for ParseError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            ParseError::SerdeJson(error) => Some(error),
            ParseError::SerdeQuery(error) => Some(error),
            ParseError::UnknownType(_) => None,
        }
    }
}

impl From<serde_json::Error> for ParseError {
    fn from(error: serde_json::Error) -> Self {
        ParseError::SerdeJson(error)
    }
}

impl From<serde_urlencoded::de::Error> for ParseError {
    fn from(error: serde_urlencoded::de::Error) -> Self {
        ParseError::SerdeQuery(error)
    }
}

/// Items the generated code references.
#[doc(hidden)]
pub mod __private {
    pub use crate::ParseError;
    pub use crate::inventory;
    pub use crate::serde_json;
    pub use crate::serde_urlencoded;

    /// Parse function stored in the registry.
    pub type Decode<T> = fn(&[u8]) -> Result<Box<T>, serde_json::Error>;
    /// Query-string parse function stored in the registry.
    pub type DecodeQuery<T> = fn(&[u8]) -> Result<Box<T>, serde_urlencoded::de::Error>;
}

/// Declare a config registry for the trait object type `$object`.
///
/// Generates in the calling module:
/// - `$entry`: a record type registered with `inventory`
/// - `$parse`: `fn(&str, &[u8]) -> Result<Box<$object>, ParseError>` (JSON body; callable name is whatever caller passes, e.g. `parse_data`)
/// - `$parse_query`: `fn(&str, &[u8]) -> Result<Box<$object>, ParseError>`
/// - an inherent `const fn typetag_register_input` on `impl dyn $object`
///
/// The inherent function is what `#[register]` calls, mirroring `typetag`'s
/// split between trait-level and impl-level macros: the impl side never has to
/// name `$entry`, so it expands cleanly from any module.
///
/// ```ignore
/// library_typetag::define_registry!(dyn Input, InputEntry, parse_data, parse_query);
/// ```
#[macro_export]
macro_rules! define_registry {
    ($object:ty, $entry:ident, $parse:ident, $parse_query:ident) => {
        #[doc(hidden)]
        pub struct $entry {
            pub name: &'static str,
            pub decode_data: $crate::__private::Decode<$object>,
            pub decode_query: $crate::__private::DecodeQuery<$object>,
        }

        $crate::inventory::collect!($entry);

        impl $object {
            #[doc(hidden)]
            #[allow(dead_code)]
            pub const fn typetag_register_input(
                name: &'static str,
                decode_data: $crate::__private::Decode<$object>,
                decode_query: $crate::__private::DecodeQuery<$object>,
            ) -> $entry {
                $entry {
                    name,
                    decode_data,
                    decode_query,
                }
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
                    map.insert(entry.name, entry.decode_data);
                }
                map
            });

            let decode_data = table
                .get(configured)
                .ok_or_else(|| $crate::ParseError::UnknownType(configured.to_owned()))?;

            decode_data(body).map_err($crate::ParseError::from)
        }

        #[doc(hidden)]
        pub fn $parse_query(
            configured: &str,
            query: &[u8],
        ) -> ::core::result::Result<::std::boxed::Box<$object>, $crate::ParseError> {
            static TABLE: ::std::sync::OnceLock<
                ::std::collections::HashMap<&'static str, $crate::__private::DecodeQuery<$object>>,
            > = ::std::sync::OnceLock::new();

            let table = TABLE.get_or_init(|| {
                let mut map = ::std::collections::HashMap::new();
                for entry in $crate::inventory::iter::<$entry> {
                    map.insert(entry.name, entry.decode_query);
                }
                map
            });

            let decode_data = table
                .get(configured)
                .ok_or_else(|| $crate::ParseError::UnknownType(configured.to_owned()))?;

            decode_data(query).map_err($crate::ParseError::from)
        }

        #[doc(hidden)]
        pub fn input_names() -> ::std::vec::Vec<&'static str> {
            let mut names: ::std::vec::Vec<&'static str> = $crate::inventory::iter::<$entry>()
                .map(|entry| entry.name)
                .collect();
            names.sort_unstable();
            names.dedup();
            names
        }

        #[doc(hidden)]
        pub fn input_contains(name: &str) -> bool {
            static TABLE: ::std::sync::OnceLock<::std::collections::HashSet<&'static str>> =
                ::std::sync::OnceLock::new();
            let table = TABLE.get_or_init(|| {
                $crate::inventory::iter::<$entry>()
                    .map(|entry| entry.name)
                    .collect()
            });
            table.contains(name)
        }

        #[doc(hidden)]
        pub fn input_name(name: &str) -> Option<&'static str> {
            $crate::inventory::iter::<$entry>()
                .find(|entry| entry.name == name)
                .map(|entry| entry.name)
        }
    };
}
