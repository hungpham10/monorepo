use crate::error::{CryptoError, Result};
use base64::Engine;
use std::fmt;

/// A 32-byte master key for AES-256-GCM.
/// Supports raw bytes, `hex:` prefix, or `b64:` prefix.
#[derive(Clone, PartialEq, Eq)]
pub struct MasterKey([u8; 32]);

impl MasterKey {
    /// Parse master key from environment variable or string.
    /// Accepts:
    /// - 32 raw bytes (UTF-8 string of exactly 32 chars)
    /// - `hex:` followed by 64 hex characters
    /// - `b64:` followed by base64-encoded 32 bytes
    pub fn parse(input: &str) -> Result<Self> {
        if let Some(hex_str) = input.strip_prefix("hex:") {
            if hex_str.len() != 64 {
                return Err(CryptoError::InvalidMasterKeyLength {
                    len: hex_str.len() / 2,
                });
            }
            let mut bytes = [0u8; 32];
            hex::decode_to_slice(hex_str, &mut bytes)?;
            return Ok(MasterKey(bytes));
        }

        if let Some(b64_str) = input.strip_prefix("b64:") {
            let bytes = base64::engine::general_purpose::STANDARD.decode(b64_str)?;
            if bytes.len() != 32 {
                return Err(CryptoError::InvalidMasterKeyLength { len: bytes.len() });
            }
            let mut arr = [0u8; 32];
            arr.copy_from_slice(&bytes);
            return Ok(MasterKey(arr));
        }

        // Raw string - must be exactly 32 bytes
        let bytes = input.as_bytes();
        if bytes.len() != 32 {
            return Err(CryptoError::InvalidMasterKeyLength { len: bytes.len() });
        }
        let mut arr = [0u8; 32];
        arr.copy_from_slice(bytes);
        Ok(MasterKey(arr))
    }

    /// Load master key from `MASTER_KEY` environment variable.
    pub fn from_env() -> Result<Self> {
        let env_val =
            std::env::var("MASTER_KEY").map_err(|_| CryptoError::InvalidMasterKeyFormat)?;
        Self::parse(&env_val)
    }

    /// Get the raw key bytes.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MasterKey")
            .field("key", &"[REDACTED 32 bytes]")
            .finish()
    }
}

impl fmt::Display for MasterKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MasterKey([REDACTED])")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_raw_32_bytes() {
        let key = MasterKey::parse("0123456789abcdef0123456789abcdef").unwrap();
        assert_eq!(key.as_bytes().len(), 32);
    }

    #[test]
    fn test_parse_hex_prefix() {
        let key = MasterKey::parse(
            "hex:3031323334353637383961626364656630313233343536373839616263646566",
        )
        .unwrap();
        assert_eq!(key.as_bytes().len(), 32);
    }

    #[test]
    fn test_parse_b64_prefix() {
        let b64 =
            base64::engine::general_purpose::STANDARD.encode("0123456789abcdef0123456789abcdef");
        let key = MasterKey::parse(&format!("b64:{b64}")).unwrap();
        assert_eq!(key.as_bytes().len(), 32);
    }

    #[test]
    fn test_parse_invalid_length() {
        assert!(MasterKey::parse("short").is_err());
        assert!(MasterKey::parse("hex:dead").is_err());
    }

    #[test]
    fn test_debug_redacted() {
        let key = MasterKey::parse("0123456789abcdef0123456789abcdef").unwrap();
        let debug_str = format!("{:?}", key);
        assert!(debug_str.contains("REDACTED"));
        assert!(!debug_str.contains("0123456789abcdef"));
    }
}
