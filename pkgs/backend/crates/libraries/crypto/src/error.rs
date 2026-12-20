use thiserror::Error;

#[derive(Error, Debug)]
pub enum CryptoError {
    #[error("master key must be 32 bytes, got {len}")]
    InvalidMasterKeyLength { len: usize },

    #[error("master key must be raw 32 bytes, hex: prefix, or b64: prefix")]
    InvalidMasterKeyFormat,

    #[error("hex decode error: {0}")]
    HexDecode(#[from] hex::FromHexError),

    #[error("base64 decode error: {0}")]
    Base64Decode(#[from] base64::DecodeError),

    #[error("encrypt failed: {0}")]
    Encrypt(String),

    #[error("decrypt failed: {0}")]
    Decrypt(String),

    #[error("unsupported vault version: {0}")]
    UnsupportedVersion(u8),

    #[error("ciphertext too short for vault format")]
    CiphertextTooShort,

    #[error("authentication tag verification failed")]
    InvalidTag,

    #[error("key rotation not implemented")]
    RotationNotImplemented,
}

pub type Result<T> = std::result::Result<T, CryptoError>;
