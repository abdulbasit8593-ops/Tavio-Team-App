//! Sealing secrets with the master key: XChaCha20-Poly1305, a fresh random 24-byte nonce in front of the ciphertext.

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};

const NONCE_LEN: usize = 24;

/// `nonce (24 bytes) || ciphertext+tag`.
pub fn seal(key: &[u8; 32], plain: &[u8]) -> Vec<u8> {
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce).expect("the operating system's random numbers");
    let cipher = XChaCha20Poly1305::new(Key::from_slice(key));
    let body = cipher.encrypt(XNonce::from_slice(&nonce), plain).expect("sealing a small value cannot fail");
    let mut out = Vec::with_capacity(NONCE_LEN + body.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&body);
    out
}

/// The text back, or an error that says nothing about the contents (wrong key, cut or altered bytes).
pub fn open(key: &[u8; 32], sealed: &[u8]) -> Result<Vec<u8>, String> {
    if sealed.len() < NONCE_LEN + 16 {
        return Err("the sealed value is too short".to_string());
    }
    let (nonce, body) = sealed.split_at(NONCE_LEN);
    XChaCha20Poly1305::new(Key::from_slice(key))
        .decrypt(XNonce::from_slice(nonce), body)
        .map_err(|_| "the sealed value could not be opened with this master key".to_string())
}
