//! Mã hóa chéo: X25519 ECDH giữa khóa công khai của bên kia và khóa riêng
//! của mình, derive khóa AES-256-GCM bằng HKDF-SHA256. Cả hai phía tự tính
//! ra cùng một khóa mà không truyền private key.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use hkdf::Hkdf;
use rand::RngCore;
use rand::rngs::OsRng;
use sha2::Sha256;
use x25519_dalek::{PublicKey, StaticSecret};

use crate::{DeviceError, Result};

const INFO: &[u8] = b"lazycat-device-envelope-v1";
const NONCE_LEN: usize = 12;

/// Derive khóa phiên từ private key X25519 của mình + public key X25519 của
/// bên kia. Cùng kết quả khi tính từ phía đối phương.
pub fn derive_key(
    my_enc_secret: &[u8; 32],
    peer_enc_public: &[u8; 32],
    device_id: &str,
) -> [u8; 32] {
    let secret = StaticSecret::from(*my_enc_secret);
    let peer = PublicKey::from(*peer_enc_public);
    let shared = secret.diffie_hellman(&peer);
    let hk = Hkdf::<Sha256>::new(Some(device_id.as_bytes()), shared.as_bytes());
    let mut key = [0u8; 32];
    // HKDF output length 32 is always valid.
    let _ = hk.expand(INFO, &mut key);
    key
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Envelope {
    pub blob: Vec<u8>,
}

impl Envelope {
    /// `nonce(12) || ciphertext+tag`
    pub fn seal(key: &[u8; 32], aad: &[u8], plaintext: &[u8]) -> Result<Self> {
        let cipher = Aes256Gcm::new_from_slice(key)
            .map_err(|e| DeviceError::Crypto(crypto::CryptoError::Encrypt(e.to_string())))?;
        let mut nonce = [0u8; NONCE_LEN];
        OsRng.fill_bytes(&mut nonce);
        let ciphertext = cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: plaintext,
                    aad,
                },
            )
            .map_err(|e| DeviceError::Crypto(crypto::CryptoError::Encrypt(e.to_string())))?;
        let mut blob = Vec::with_capacity(NONCE_LEN + ciphertext.len());
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ciphertext);
        Ok(Self { blob })
    }

    pub fn open(key: &[u8; 32], aad: &[u8], blob: &[u8]) -> Result<Vec<u8>> {
        if blob.len() < NONCE_LEN + 16 {
            return Err(DeviceError::Crypto(crypto::CryptoError::CiphertextTooShort));
        }
        let cipher = Aes256Gcm::new_from_slice(key)
            .map_err(|e| DeviceError::Crypto(crypto::CryptoError::Decrypt(e.to_string())))?;
        let nonce = &blob[..NONCE_LEN];
        let ciphertext = &blob[NONCE_LEN..];
        cipher
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: ciphertext,
                    aad,
                },
            )
            .map_err(|e| DeviceError::Crypto(crypto::CryptoError::Decrypt(e.to_string())))
    }

    pub fn to_b64(&self) -> String {
        crate::keys::b64(&self.blob)
    }

    pub fn from_b64(s: &str) -> Result<Self> {
        Ok(Self {
            blob: crate::keys::unb64(s)?,
        })
    }
}

/// AAD gắn metadata để chống cắt ghép giữa các request.
pub fn envelope_aad(direction: &str, key_version: i64, timestamp: i64, nonce: &str) -> String {
    format!("{direction}|{key_version}|{timestamp}|{nonce}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{generate_client_keys, generate_server_keys};

    #[test]
    fn both_sides_derive_the_same_key() {
        let c = generate_client_keys();
        let s = generate_server_keys();
        let kc = derive_key(&c.enc_secret, &s.enc_public, "dev-1");
        let ks = derive_key(&s.enc_secret, &c.enc_public, "dev-1");
        assert_eq!(kc, ks);
        let other = derive_key(&c.enc_secret, &s.enc_public, "dev-2");
        assert_ne!(kc, other);
    }

    #[test]
    fn seal_open_roundtrip_and_aad_binding() {
        let c = generate_client_keys();
        let s = generate_server_keys();
        let key = derive_key(&c.enc_secret, &s.enc_public, "dev-1");
        let aad = envelope_aad("response", 1, 100, "n1");
        let env = Envelope::seal(&key, aad.as_bytes(), b"secret").unwrap();
        assert_eq!(
            Envelope::open(&key, aad.as_bytes(), &env.blob).unwrap(),
            b"secret"
        );
        let other_aad = envelope_aad("request", 1, 100, "n1");
        assert!(Envelope::open(&key, other_aad.as_bytes(), &env.blob).is_err());
        assert!(Envelope::open(&key, aad.as_bytes(), &env.blob[..5]).is_err());
    }

    #[test]
    fn wrong_key_fails() {
        let c = generate_client_keys();
        let s = generate_server_keys();
        let k1 = derive_key(&c.enc_secret, &s.enc_public, "dev-1");
        let k2 = derive_key(&c.enc_secret, &s.enc_public, "dev-2");
        let env = Envelope::seal(&k1, b"a", b"x").unwrap();
        assert!(Envelope::open(&k2, b"a", &env.blob).is_err());
    }
}
