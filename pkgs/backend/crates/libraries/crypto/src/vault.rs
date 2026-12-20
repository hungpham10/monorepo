use crate::error::{CryptoError, Result};
use crate::master_key::MasterKey;
use aes_gcm::{
    Aes256Gcm, Nonce,
    aead::{Aead, AeadCore, KeyInit, OsRng},
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use hex::encode as hex_encode;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// Vault format v1 (binary, for DB storage):
/// `0x01 || nonce(12) || ciphertext+tag`
pub const VAULT_VERSION: u8 = 0x01;

/// Encrypt plaintext with AES-256-GCM using the master key and AAD.
/// Returns the vault blob: `version || nonce || ciphertext+tag`.
pub fn seal(master: &MasterKey, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>> {
    let cipher = Aes256Gcm::new_from_slice(master.as_bytes())
        .map_err(|e| CryptoError::Encrypt(e.to_string()))?;

    let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
    let ciphertext = cipher
        .encrypt(
            &nonce,
            aes_gcm::aead::Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|e| CryptoError::Encrypt(e.to_string()))?;

    let mut blob = Vec::with_capacity(1 + 12 + ciphertext.len());
    blob.push(VAULT_VERSION);
    blob.extend_from_slice(&nonce);
    blob.extend_from_slice(&ciphertext);

    Ok(blob)
}

/// Decrypt a vault blob with AES-256-GCM using the master key and AAD.
/// Returns the plaintext.
///
/// Accepts both our v1 format (`0x01 || nonce(12) || ciphertext`) and the
/// opsense CLI format (`nonce(12) || ciphertext`, no version byte), so tokens
/// seeded by `opsense token encrypt` remain readable. When the leading byte
/// is ambiguous (0x01) we try v1 first and fall back to the raw layout if the
/// GCM tag does not verify.
pub fn open(master: &MasterKey, aad: &[u8], blob: &[u8]) -> Result<Vec<u8>> {
    let cipher = Aes256Gcm::new_from_slice(master.as_bytes())
        .map_err(|e| CryptoError::Decrypt(e.to_string()))?;

    let try_decrypt = |nonce: &[u8], ciphertext: &[u8]| -> Option<Vec<u8>> {
        cipher
            .decrypt(
                Nonce::from_slice(nonce),
                aes_gcm::aead::Payload {
                    msg: ciphertext,
                    aad,
                },
            )
            .ok()
    };

    if blob.len() >= 1 + 12 + 16 && blob[0] == VAULT_VERSION {
        let nonce = &blob[1..13];
        let ciphertext = &blob[13..];
        if let Some(plaintext) = try_decrypt(nonce, ciphertext) {
            return Ok(plaintext);
        }
        // Leading byte was 0x01 but the tag failed: fall through to raw layout
        // in case this blob was written by the opsense CLI (no version byte).
    }

    if blob.len() >= 12 + 16 {
        let nonce = &blob[..12];
        let ciphertext = &blob[12..];
        if let Some(plaintext) = try_decrypt(nonce, ciphertext) {
            return Ok(plaintext);
        }
    }

    Err(CryptoError::InvalidTag)
}

/// Encrypt plaintext for bundle secret format (JSON/base64).
/// Returns JSON object: `{ "v": 1, "nonce": "base64...", "ct": "base64..." }`
pub fn seal_bundle(master: &MasterKey, aad: &[u8], plaintext: &[u8]) -> Result<serde_json::Value> {
    let cipher = Aes256Gcm::new_from_slice(master.as_bytes())
        .map_err(|e| CryptoError::Encrypt(e.to_string()))?;

    let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
    let ciphertext = cipher
        .encrypt(
            &nonce,
            aes_gcm::aead::Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|e| CryptoError::Encrypt(e.to_string()))?;

    Ok(serde_json::json!({
        "v": 1,
        "nonce": BASE64_STANDARD.encode(nonce),
        "ct": BASE64_STANDARD.encode(ciphertext)
    }))
}

/// Decrypt bundle secret format JSON.
/// Expects: `{ "v": 1, "nonce": "base64...", "ct": "base64..." }`
pub fn open_bundle(master: &MasterKey, aad: &[u8], secret: &serde_json::Value) -> Result<Vec<u8>> {
    let version = secret
        .get("v")
        .and_then(|v| v.as_u64())
        .ok_or(CryptoError::Decrypt("missing version".into()))?;
    if version != 1 {
        return Err(CryptoError::UnsupportedVersion(version as u8));
    }

    let nonce_b64 = secret
        .get("nonce")
        .and_then(|v| v.as_str())
        .ok_or(CryptoError::Decrypt("missing nonce".into()))?;
    let ct_b64 = secret
        .get("ct")
        .and_then(|v| v.as_str())
        .ok_or(CryptoError::Decrypt("missing ciphertext".into()))?;

    let nonce = BASE64_STANDARD
        .decode(nonce_b64)
        .map_err(CryptoError::Base64Decode)?;
    let ciphertext = BASE64_STANDARD
        .decode(ct_b64)
        .map_err(CryptoError::Base64Decode)?;

    if nonce.len() != 12 {
        return Err(CryptoError::Decrypt("invalid nonce length".into()));
    }

    let cipher = Aes256Gcm::new_from_slice(master.as_bytes())
        .map_err(|e| CryptoError::Decrypt(e.to_string()))?;

    let plaintext = cipher
        .decrypt(
            Nonce::from_slice(&nonce),
            aes_gcm::aead::Payload {
                msg: &ciphertext,
                aad,
            },
        )
        .map_err(|_| CryptoError::InvalidTag)?;

    Ok(plaintext)
}

/// Compute SHA-256 hash of input, return hex string.
pub fn sha256_hex(input: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input);
    let result = hasher.finalize();
    hex_encode(result)
}

/// Constant-time comparison of two byte slices.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.ct_eq(b).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_master_key() -> MasterKey {
        MasterKey::parse("0123456789abcdef0123456789abcdef").unwrap()
    }

    #[test]
    fn test_seal_open_roundtrip() {
        let master = test_master_key();
        let aad = b"test-tenant:test-service";
        let plaintext = b"secret-plaintext-value";

        let blob = seal(&master, aad, plaintext).unwrap();
        assert_eq!(blob[0], VAULT_VERSION);
        assert_eq!(blob.len(), 1 + 12 + plaintext.len() + 16); // version + nonce + ct+tag

        let decrypted = open(&master, aad, &blob).unwrap();
        assert_eq!(decrypted, plaintext);
    }

    #[test]
    fn test_open_accepts_opsense_raw_format_without_version_byte() {
        let master = test_master_key();
        let aad = b"test-tenant:test-service";
        let plaintext = b"opsense-seed-secret";

        // Reproduce the opsense CLI blob: nonce(12) || ciphertext||tag, no version.
        let cipher = Aes256Gcm::new_from_slice(master.as_bytes()).unwrap();
        let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
        let ciphertext = cipher
            .encrypt(
                &nonce,
                aes_gcm::aead::Payload {
                    msg: plaintext,
                    aad,
                },
            )
            .unwrap();
        let mut raw = Vec::new();
        raw.extend_from_slice(&nonce);
        raw.extend_from_slice(&ciphertext);

        let decrypted = open(&master, aad, &raw).unwrap();
        assert_eq!(decrypted, plaintext);
    }

    #[test]
    fn test_seal_open_different_aad_fails() {
        let master = test_master_key();
        let aad1 = b"tenant-1:service";
        let aad2 = b"tenant-2:service";
        let plaintext = b"same-plaintext";

        let blob = seal(&master, aad1, plaintext).unwrap();
        let result = open(&master, aad2, &blob);
        assert!(result.is_err());
        assert!(matches!(result, Err(CryptoError::InvalidTag)));
    }

    #[test]
    fn test_seal_open_tampered_ciphertext_fails() {
        let master = test_master_key();
        let aad = b"tenant:service";
        let plaintext = b"secret";

        let mut blob = seal(&master, aad, plaintext).unwrap();
        // Tamper with ciphertext
        if blob.len() > 13 {
            blob[13] ^= 0xFF;
        }
        let result = open(&master, aad, &blob);
        assert!(result.is_err());
        assert!(matches!(result, Err(CryptoError::InvalidTag)));
    }

    #[test]
    fn test_seal_open_wrong_key_fails() {
        let master1 = test_master_key();
        let master2 = MasterKey::parse("fedcba9876543210fedcba9876543210").unwrap();
        let aad = b"tenant:service";
        let plaintext = b"secret";

        let blob = seal(&master1, aad, plaintext).unwrap();
        let result = open(&master2, aad, &blob);
        assert!(result.is_err());
        assert!(matches!(result, Err(CryptoError::InvalidTag)));
    }

    #[test]
    fn test_seal_bundle_open_bundle_roundtrip() {
        let master = test_master_key();
        let aad = b"tenant:oidc:name:client_secret";
        let plaintext = b"oidc-client-secret-value";

        let secret = seal_bundle(&master, aad, plaintext).unwrap();
        assert_eq!(secret["v"], 1);
        assert!(secret["nonce"].is_string());
        assert!(secret["ct"].is_string());

        let decrypted = open_bundle(&master, aad, &secret).unwrap();
        assert_eq!(decrypted, plaintext);
    }

    #[test]
    fn test_seal_bundle_different_aad_fails() {
        let master = test_master_key();
        let aad1 = b"tenant:oidc:name:client_secret";
        let aad2 = b"tenant:oidc:name:session_secret";
        let plaintext = b"secret";

        let secret = seal_bundle(&master, aad1, plaintext).unwrap();
        let result = open_bundle(&master, aad2, &secret);
        assert!(result.is_err());
        assert!(matches!(result, Err(CryptoError::InvalidTag)));
    }

    #[test]
    fn test_seal_bundle_tampered_fails() {
        let master = test_master_key();
        let aad = b"tenant:oidc:name:client_secret";
        let plaintext = b"secret";

        let mut secret = seal_bundle(&master, aad, plaintext).unwrap();
        // Tamper with ciphertext
        if let Some(ct) = secret.get_mut("ct").and_then(|v| v.as_str()) {
            let mut bytes = BASE64_STANDARD.decode(ct).unwrap();
            bytes[0] ^= 0xFF;
            secret["ct"] = BASE64_STANDARD.encode(bytes).into();
        }
        let result = open_bundle(&master, aad, &secret);
        assert!(result.is_err());
        assert!(matches!(result, Err(CryptoError::InvalidTag)));
    }

    #[test]
    fn test_sha256_hex() {
        let hash = sha256_hex(b"test");
        assert_eq!(hash.len(), 64);
        assert_eq!(
            hash,
            "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"
        );
    }

    #[test]
    fn test_constant_time_eq() {
        assert!(constant_time_eq(b"same", b"same"));
        assert!(!constant_time_eq(b"diff", b"same"));
        assert!(!constant_time_eq(b"short", b"longer"));
    }

    #[test]
    fn test_master_key_from_env() {
        unsafe {
            std::env::set_var("MASTER_KEY", "0123456789abcdef0123456789abcdef");
        }
        let key = MasterKey::from_env().unwrap();
        assert_eq!(key.as_bytes().len(), 32);
        unsafe {
            std::env::remove_var("MASTER_KEY");
        }
    }
}
