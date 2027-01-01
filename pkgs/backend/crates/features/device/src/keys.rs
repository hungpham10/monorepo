//! Sinh khóa Ed25519 (ký) + X25519 (mã hóa) cho hai phía. Private key của
//! thiết bị sinh cục bộ trên máy client và không rời máy; phía server chỉ
//! giữ public key của thiết bị cùng private key server (mã hóa at-rest).

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rand::RngCore;
use rand::rngs::OsRng;
use x25519_dalek::{PublicKey, StaticSecret};

use crate::{DeviceError, Result};

#[derive(Clone)]
pub struct ClientKeyMaterial {
    pub sign_secret: [u8; 32],
    pub sign_public: [u8; 32],
    pub enc_secret: [u8; 32],
    pub enc_public: [u8; 32],
}

impl std::fmt::Debug for ClientKeyMaterial {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientKeyMaterial")
            .field("sign_public", &b64(&self.sign_public))
            .field("enc_public", &b64(&self.enc_public))
            .finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub struct ServerKeyMaterial {
    pub sign_secret: [u8; 32],
    pub sign_public: [u8; 32],
    pub enc_secret: [u8; 32],
    pub enc_public: [u8; 32],
}

impl std::fmt::Debug for ServerKeyMaterial {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerKeyMaterial")
            .field("sign_public", &b64(&self.sign_public))
            .field("enc_public", &b64(&self.enc_public))
            .finish_non_exhaustive()
    }
}

pub fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn unb64(s: &str) -> Result<Vec<u8>> {
    URL_SAFE_NO_PAD
        .decode(s.trim())
        .map_err(|e| DeviceError::InvalidKey(format!("base64 decode: {e}")))
}

pub fn unb64_32(s: &str, what: &str) -> Result<[u8; 32]> {
    let bytes = unb64(s)?;
    if bytes.len() != 32 {
        return Err(DeviceError::InvalidKey(format!(
            "{what} must decode to 32 bytes, got {}",
            bytes.len()
        )));
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    Ok(out)
}

fn random_32() -> [u8; 32] {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    bytes
}

fn ed25519_public(secret: &[u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(secret).verifying_key().to_bytes()
}

fn x25519_public(secret: &[u8; 32]) -> [u8; 32] {
    let sk = StaticSecret::from(*secret);
    PublicKey::from(&sk).to_bytes()
}

pub fn generate_client_keys() -> ClientKeyMaterial {
    let sign_secret = random_32();
    let enc_secret = random_32();
    ClientKeyMaterial {
        sign_public: ed25519_public(&sign_secret),
        sign_secret,
        enc_public: x25519_public(&enc_secret),
        enc_secret,
    }
}

impl ClientKeyMaterial {
    /// Dựng lại từ secret bytes đã lưu trên thiết bị.
    pub fn from_secrets(sign_secret: [u8; 32], enc_secret: [u8; 32]) -> Self {
        Self {
            sign_public: ed25519_public(&sign_secret),
            sign_secret,
            enc_public: x25519_public(&enc_secret),
            enc_secret,
        }
    }
}

pub fn generate_server_keys() -> ServerKeyMaterial {
    let sign_secret = random_32();
    let enc_secret = random_32();
    ServerKeyMaterial {
        sign_public: ed25519_public(&sign_secret),
        sign_secret,
        enc_public: x25519_public(&enc_secret),
        enc_secret,
    }
}

impl ServerKeyMaterial {
    pub fn from_secrets(sign_secret: [u8; 32], enc_secret: [u8; 32]) -> Self {
        Self {
            sign_public: ed25519_public(&sign_secret),
            sign_secret,
            enc_public: x25519_public(&enc_secret),
            enc_secret,
        }
    }
}

pub fn sign_bytes(secret: &[u8; 32], message: &[u8]) -> [u8; 64] {
    SigningKey::from_bytes(secret).sign(message).to_bytes()
}

pub fn verify_bytes(public: &[u8; 32], message: &[u8], signature: &[u8]) -> Result<bool> {
    if signature.len() != 64 {
        return Ok(false);
    }
    let Ok(pk) = VerifyingKey::from_bytes(public) else {
        return Ok(false);
    };
    let mut sig = [0u8; 64];
    sig.copy_from_slice(signature);
    let sig = Signature::from_bytes(&sig);
    Ok(pk.verify(message, &sig).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_and_verify_roundtrip() {
        let k = generate_client_keys();
        let msg = b"hello";
        let sig = sign_bytes(&k.sign_secret, msg);
        assert!(verify_bytes(&k.sign_public, msg, &sig).unwrap());
        assert!(!verify_bytes(&k.sign_public, b"other", &sig).unwrap());
    }

    #[test]
    fn client_and_server_keys_are_distinct() {
        let c = generate_client_keys();
        let s = generate_server_keys();
        assert_ne!(c.sign_public, s.sign_public);
        assert_ne!(c.enc_public, s.enc_public);
        // Deterministic derivation from secrets.
        let c2 = ClientKeyMaterial::from_secrets(c.sign_secret, c.enc_secret);
        assert_eq!(c.sign_public, c2.sign_public);
        assert_eq!(c.enc_public, c2.enc_public);
    }

    #[test]
    fn b64_roundtrip() {
        let k = generate_server_keys();
        assert_eq!(
            unb64_32(&b64(&k.sign_public), "sign").unwrap(),
            k.sign_public
        );
        assert!(unb64_32("not-base64!!", "x").is_err());
    }
}
