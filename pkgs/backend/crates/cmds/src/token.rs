//! `backend token` — encrypt/decrypt helpers cho `sys_token_map`.
//!
//! Cùng vai trò với `opsense token`: encrypt 1 lần với master key hiện
//! tại → in ra hex blob định dạng Postgres bytea literal (`\xHEXHEX...`)
//! để copy thẳng vào file SQL seed; decrypt ngược lại để verify seed đã
//! paste đúng.
//!
//! Blob được seal bằng đúng AAD mà `TokenStore` dùng khi đọc/ghi
//! (`"{tenant_id}:{service}"`, xem `crates/features/token/src/store.rs`),
//! nên blob sinh ra ở đây được server mở trực tiếp, và decrypt ở đây là
//! cách kiểm chứng seed trước khi deploy.
//!
//!   MASTER_KEY=0123456789abcdef0123456789abcdef \
//!     backend token encrypt --tenant-id 1 --service telegram "service-token-plaintext"
//!   → \x6247bda5…
//!
//!   MASTER_KEY=0123456789abcdef0123456789abcdef \
//!     backend token decrypt --tenant-id 1 --service telegram "\x6247bda5…"
//!   → service-token-plaintext
//!
//! `MASTER_KEY` phải là key 32 byte (raw, `hex:` hoặc `b64:` — xem
//! `crypto::MasterKey::parse`) lấy từ env. Blob sinh ra KHÁC nhau mỗi lần
//! gọi (nonce ngẫu nhiên), nên đừng so blob với bản cũ: so bằng `decrypt`
//! ngược lại xem có ra đúng plaintext.

use std::io::{Error, ErrorKind};

use crypto::{MasterKey, open, seal};

/// Chạy một lệnh `token` (encrypt hoặc decrypt) và in kết quả ra stdout.
pub fn run(
    master_key: &str,
    tenant_id: i64,
    service: &str,
    action: &str,
    payload: &str,
) -> std::io::Result<()> {
    let master = MasterKey::parse(master_key)
        .map_err(|e| Error::new(ErrorKind::InvalidInput, format!("Invalid MASTER_KEY: {e}")))?;
    let aad = format!("{tenant_id}:{service}");

    match action {
        "encrypt" => {
            let blob = seal(&master, aad.as_bytes(), payload.as_bytes())
                .map_err(|e| Error::new(ErrorKind::InvalidInput, e.to_string()))?;
            // Postgres bytea literal: '\\x' + lowercase hex.
            println!("\\x{}", hex::encode(blob));
            Ok(())
        }
        "decrypt" => {
            let trimmed = payload.strip_prefix("\\x").unwrap_or(payload);
            let trimmed = trimmed.strip_prefix("0x").unwrap_or(trimmed);
            let blob = hex::decode(trimmed).map_err(|error| {
                Error::new(
                    ErrorKind::InvalidInput,
                    format!("Decode hex failed: {error}"),
                )
            })?;
            let plaintext = open(&master, aad.as_bytes(), &blob)
                .map_err(|e| Error::new(ErrorKind::InvalidInput, e.to_string()))?;
            println!(
                "{}",
                String::from_utf8(plaintext)
                    .map_err(|e| Error::new(ErrorKind::InvalidInput, e.to_string()))?
            );
            Ok(())
        }
        _ => Err(Error::new(
            ErrorKind::InvalidInput,
            "Unknown action, only 'encrypt' or 'decrypt'",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 32 byte — đúng độ dài master key đòi.
    const KEY: &str = "0123456789abcdef0123456789abcdef";

    /// Lấy blob từ chính `run("encrypt")` bằng cách capture không được qua
    /// stdout, nên test roundtrip qua cặp seal/open trực tiếp với cùng AAD
    /// mà `run` dùng — invariant cần giữ là AAD/định dạng `\xHEX` khớp
    /// `TokenStore`.
    #[test]
    fn roundtrip_encrypt_then_decrypt() {
        let master = MasterKey::parse(KEY).expect("key hợp lệ");
        let aad = "1:telegram";
        let plain = "service-token-plaintext";

        let blob = seal(&master, aad.as_bytes(), plain.as_bytes()).expect("seal");
        // Định dạng in ra phải roundtrip qua đường strip prefix của decrypt.
        let rendered = format!("\\x{}", hex::encode(&blob));
        let stripped = rendered.strip_prefix("\\x").expect("blob có prefix \\x");
        let decoded = hex::decode(stripped).expect("hex hợp lệ");
        let back = open(&master, aad.as_bytes(), &decoded).expect("open");
        assert_eq!(back, plain.as_bytes());
    }

    #[test]
    fn wrong_aad_fails_authentication() {
        let master = MasterKey::parse(KEY).expect("key hợp lệ");
        let blob = seal(&master, b"1:telegram", b"x".as_slice()).expect("seal");
        // Sai tenant hoặc sai service → AAD khác → tag verification fail,
        // đúng hành vi TokenStore sẽ gặp nếu seed gắn nhầm cặp (tenant, service).
        assert!(open(&master, b"2:telegram", &blob).is_err());
        assert!(open(&master, b"1:other", &blob).is_err());
    }

    #[test]
    fn wrong_key_length_errors_instead_of_panicking() {
        for bad in ["", "short", "0123456789abcdef0123456789abcde"] {
            let err = run(bad, 1, "telegram", "encrypt", "x").expect_err("phải lỗi");
            assert!(
                err.to_string().contains("32 bytes"),
                "message phải nói rõ độ dài yêu cầu: {err}"
            );
        }
    }

    #[test]
    fn unknown_action_errors() {
        let err = run(KEY, 1, "telegram", "frobnicate", "x").expect_err("phải lỗi");
        assert!(err.to_string().contains("Unknown action"), "{err}");
    }

    #[test]
    fn garbage_blob_errors_not_panics() {
        let err = run(KEY, 1, "telegram", "decrypt", "not-hex-at-all!!").expect_err("phải lỗi");
        assert!(err.to_string().contains("Decode hex failed"), "{err}");

        let err = run(KEY, 1, "telegram", "decrypt", "\\xabcd").expect_err("phải lỗi");
        assert!(!err.to_string().is_empty(), "phải có message: {err}");
    }
}
