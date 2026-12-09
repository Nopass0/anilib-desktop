//! Компактное шифрование JSON‑строк.
//!
//! Формат токена: `nonce(12) || ciphertext || tag(16)` → URL‑safe base64 без паддинга.
//! Это самый короткий практичный текстовый формат для AEAD (прирост ≈1.33× на бинарь).
//! Ключ пользователя превращается в 32‑байтный ключ ChaCha20‑Poly1305 через SHA‑256.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chacha20poly1305::{
    aead::{Aead, AeadCore, KeyInit, OsRng},
    ChaCha20Poly1305, Key, Nonce,
};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Ошибки модуля шифрования.
#[derive(Debug, Error)]
pub enum CryptoError {
    /// Внутренняя ошибка шифрования (на практике не возникает).
    #[error("encryption failed")]
    EncryptionFailed,
    /// Расшифровка не удалась: неверный ключ, повреждённые данные или тег.
    #[error("decryption failed: invalid data or wrong key")]
    DecryptionFailed,
    /// Строка не является корректным URL‑safe base64.
    #[error("invalid base64")]
    InvalidBase64,
    /// Декодированный токен короче nonce+tag.
    #[error("token too short")]
    TokenTooShort,
    /// Расшифрованные байты не являются валидным UTF‑8.
    #[error("invalid UTF-8")]
    InvalidUtf8,
}

/// Выводит 32‑байтный ключ ChaCha20‑Poly1305 из произвольной строки через SHA‑256.
///
/// # Аргументы
/// * `key: &str` — секретная строка любой длины.
///
/// # Возвращает
/// * `[u8; 32]` — производный симметричный ключ.
///
/// # Пример
/// ```rust,ignore
/// let k = derive_key("secret");
/// assert_eq!(k.len(), 32);
/// ```
pub fn derive_key(key: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(key.as_bytes());
    h.finalize().into()
}

/// Шифрует JSON‑строку ключом и возвращает максимально компактный URL‑safe base64.
///
/// # Аргументы
/// * `json: &str` — JSON‑текст (UTF‑8, содержимое не валидируется).
/// * `key: &str` — секретный ключ произвольной длины.
///
/// # Возвращает
/// * `Ok(String)` — компактный base64url‑токен без паддинга.
/// * `Err(CryptoError::EncryptionFailed)` — если AEAD‑шифрование не удалось.
///
/// # Пример
/// ```rust,ignore
/// use anilib_native::crypto::{encrypt_json, decrypt_json};
///
/// let token = encrypt_json(r#"{"a":1}"#, "secret").unwrap();
/// let back  = decrypt_json(&token, "secret").unwrap();
/// assert_eq!(back, r#"{"a":1}"#);
/// ```
pub fn encrypt_json(json: &str, key: &str) -> Result<String, CryptoError> {
    let key_bytes = derive_key(key);
    let cipher = ChaCha20Poly1305::new(Key::from_slice(&key_bytes));

    let nonce = ChaCha20Poly1305::generate_nonce(&mut OsRng);
    let ct = cipher
        .encrypt(&nonce, json.as_bytes())
        .map_err(|_| CryptoError::EncryptionFailed)?;

    let mut out = Vec::with_capacity(nonce.len() + ct.len());
    out.extend_from_slice(nonce.as_slice());
    out.extend_from_slice(&ct);

    Ok(URL_SAFE_NO_PAD.encode(out))
}

/// Расшифровывает токен, полученный из [`encrypt_json`], обратно в JSON‑строку.
///
/// # Аргументы
/// * `token: &str` — строка из `encrypt_json`.
/// * `key: &str` — тот же секретный ключ, что использовался при шифровании.
///
/// # Возвращает
/// * `Ok(String)` — исходная JSON‑строка.
/// * `Err(CryptoError::InvalidBase64)` — некорректный base64.
/// * `Err(CryptoError::TokenTooShort)` — данных меньше nonce+tag.
/// * `Err(CryptoError::DecryptionFailed)` — неверный ключ или повреждённые данные.
/// * `Err(CryptoError::InvalidUtf8)` — расшифровка не является UTF‑8.
///
/// # Пример
/// ```rust,ignore
/// use anilib_native::crypto::decrypt_json;
///
/// let json = decrypt_json("ВАШ_ТОКЕН", "secret").unwrap();
/// assert_eq!(json, r#"{"a":1}"#);
/// ```
pub fn decrypt_json(token: &str, key: &str) -> Result<String, CryptoError> {
    let raw = URL_SAFE_NO_PAD
        .decode(token.as_bytes())
        .map_err(|_| CryptoError::InvalidBase64)?;

    // nonce 12 байт + tag 16 байт — минимум
    if raw.len() < 12 + 16 {
        return Err(CryptoError::TokenTooShort);
    }

    let (nonce_bytes, ct) = raw.split_at(12);
    let nonce = Nonce::from_slice(nonce_bytes);

    let key_bytes = derive_key(key);
    let cipher = ChaCha20Poly1305::new(Key::from_slice(&key_bytes));

    let pt = cipher
        .decrypt(nonce, ct)
        .map_err(|_| CryptoError::DecryptionFailed)?;

    String::from_utf8(pt).map_err(|_| CryptoError::InvalidUtf8)
}

// -------------------- TESTS --------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_simple() {
        let json = r#"{"hello":"world"}"#;
        let token = encrypt_json(json, "secret").unwrap();
        assert_eq!(decrypt_json(&token, "secret").unwrap(), json);
    }

    #[test]
    fn token_is_url_safe_and_compact() {
        let token = encrypt_json(r#"{"a":1}"#, "k").unwrap();
        // Разрешённые символы base64url
        assert!(token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        // Без паддинга
        assert!(!token.contains('='));
        // ~4/3 от бинаря (12+plaintext+16)
        let expected_len = ((12 + 7 + 16) * 4 + 2) / 3;
        assert!(token.len() <= expected_len);
    }

    #[test]
    fn nonces_are_unique() {
        let a = encrypt_json(r#"{"x":1}"#, "k").unwrap();
        let b = encrypt_json(r#"{"x":1}"#, "k").unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn wrong_key_fails() {
        let token = encrypt_json(r#"{"a":1}"#, "k1").unwrap();
        assert!(matches!(
            decrypt_json(&token, "k2"),
            Err(CryptoError::DecryptionFailed)
        ));
    }

    #[test]
    fn tampered_ciphertext_fails() {
        let token = encrypt_json(r#"{"a":1}"#, "k").unwrap();
        let mut bytes = URL_SAFE_NO_PAD.decode(&token).unwrap();
        bytes[15] ^= 0xFF; // байт в области ciphertext
        let bad = URL_SAFE_NO_PAD.encode(bytes);
        assert!(matches!(
            decrypt_json(&bad, "k"),
            Err(CryptoError::DecryptionFailed)
        ));
    }

    #[test]
    fn tampered_nonce_fails() {
        let token = encrypt_json(r#"{"a":1}"#, "k").unwrap();
        let mut bytes = URL_SAFE_NO_PAD.decode(&token).unwrap();
        bytes[0] ^= 0x01;
        let bad = URL_SAFE_NO_PAD.encode(bytes);
        assert!(decrypt_json(&bad, "k").is_err());
    }

    #[test]
    fn invalid_base64_fails() {
        assert!(matches!(
            decrypt_json("!!!not base64!!!", "k"),
            Err(CryptoError::InvalidBase64)
        ));
    }

    #[test]
    fn too_short_token_fails() {
        // 10 байт < 28 минимальных
        let short = URL_SAFE_NO_PAD.encode([0u8; 10]);
        assert!(matches!(
            decrypt_json(&short, "k"),
            Err(CryptoError::TokenTooShort)
        ));
    }

    #[test]
    fn empty_plaintext_works() {
        let token = encrypt_json("", "k").unwrap();
        assert_eq!(decrypt_json(&token, "k").unwrap(), "");
    }

    #[test]
    fn unicode_roundtrip() {
        let json = r#"{"msg":"Привет, мир 🌍","n":42}"#;
        let token = encrypt_json(json, "ключ-пароль").unwrap();
        assert_eq!(decrypt_json(&token, "ключ-пароль").unwrap(), json);
    }

    #[test]
    fn long_json_roundtrip() {
        let json = format!(r#"{{"data":"{}"}}"#, "x".repeat(10_000));
        let token = encrypt_json(&json, "k").unwrap();
        assert_eq!(decrypt_json(&token, "k").unwrap(), json);
    }

    #[test]
    fn derive_key_is_deterministic() {
        assert_eq!(derive_key("abc"), derive_key("abc"));
        assert_ne!(derive_key("abc"), derive_key("abd"));
        assert_eq!(derive_key("abc").len(), 32);
    }
}
