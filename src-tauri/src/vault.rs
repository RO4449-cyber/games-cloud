//! Optional client-side encryption. A 256-bit Vault Key lives in the OS keychain;
//! archives are encrypted with AES-256-GCM in 64 KiB chunks (the STREAM
//! construction, so large saves never need to fit in memory and chunks can't be
//! reordered or truncated undetected).
//!
//! File format: `GCENC1` | 7-byte nonce prefix | chunk* where each chunk is
//! ciphertext + 16-byte tag; the final chunk is sealed with `encrypt_last`.

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

use aes_gcm::aead::stream::{DecryptorBE32, EncryptorBE32};
use aes_gcm::{Aes256Gcm, KeyInit};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use rand::RngCore;
use sha2::{Digest, Sha256};

use crate::error::{AppError, AppResult};
use crate::secrets;

const MAGIC: &[u8; 6] = b"GCENC1";
const CHUNK: usize = 64 * 1024;
const TAG: usize = 16;
const EXPORT_PREFIX: &str = "GCVK1:";
const SECRET: &str = "vault_key";

pub type Key = [u8; 32];

pub fn fingerprint(key: &Key) -> String {
    hex::encode(&Sha256::digest(key)[..4])
}

pub fn load_key() -> AppResult<Option<Key>> {
    let Some(text) = secrets::get(SECRET)? else { return Ok(None) };
    decode(&text).map(Some)
}

pub fn require_key() -> AppResult<Key> {
    load_key()?.ok_or_else(|| AppError::Msg("No Vault Key in the keychain — generate or import one in Settings → Backups & Security".into()))
}

/// Create a new random key. Refuses to replace an existing one unless `replace`.
pub fn generate(replace: bool) -> AppResult<Key> {
    if !replace && load_key()?.is_some() {
        return Err(AppError::Msg("A Vault Key already exists — replacing it makes existing encrypted snapshots unreadable".into()));
    }
    let mut key = [0u8; 32];
    rand::rng().fill_bytes(&mut key);
    secrets::set(SECRET, &encode(&key))?;
    Ok(key)
}

pub fn import(text: &str, replace: bool) -> AppResult<Key> {
    let key = decode(text)?;
    if let Some(existing) = load_key()? {
        if existing != key && !replace {
            return Err(AppError::Msg("A different Vault Key already exists — confirm replacing it".into()));
        }
    }
    secrets::set(SECRET, &encode(&key))?;
    Ok(key)
}

pub fn encode(key: &Key) -> String {
    format!("{EXPORT_PREFIX}{}", B64.encode(key))
}

pub fn decode(text: &str) -> AppResult<Key> {
    let body = text.trim().strip_prefix(EXPORT_PREFIX).unwrap_or(text.trim());
    let bytes = B64.decode(body).map_err(|_| AppError::Msg("That isn't a valid Vault Key".into()))?;
    bytes.try_into().map_err(|_| AppError::Msg("Vault Key must be 32 bytes".into()))
}

/// Read up to CHUNK bytes, looping over short reads.
fn read_full(r: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

pub fn encrypt_file(key: &Key, src: &Path, dst: &Path) -> AppResult<()> {
    let mut nonce = [0u8; 7];
    rand::rng().fill_bytes(&mut nonce);
    let cipher = Aes256Gcm::new(key.into());
    let mut enc = EncryptorBE32::from_aead(cipher, nonce.as_slice().into());
    let mut r = BufReader::new(File::open(src)?);
    let mut w = BufWriter::new(File::create(dst)?);
    w.write_all(MAGIC)?;
    w.write_all(&nonce)?;

    let crypt_err = |_| AppError::Msg("encryption failed".into());
    let mut cur = vec![0u8; CHUNK];
    let mut next = vec![0u8; CHUNK];
    let mut cur_len = read_full(&mut r, &mut cur)?;
    loop {
        let next_len = if cur_len == CHUNK { read_full(&mut r, &mut next)? } else { 0 };
        if next_len == 0 {
            w.write_all(&enc.encrypt_last(&cur[..cur_len]).map_err(crypt_err)?)?;
            break;
        }
        w.write_all(&enc.encrypt_next(&cur[..cur_len]).map_err(crypt_err)?)?;
        std::mem::swap(&mut cur, &mut next);
        cur_len = next_len;
    }
    w.flush()?;
    Ok(())
}

pub fn decrypt_file(key: &Key, src: &Path, dst: &Path) -> AppResult<()> {
    let bad = || AppError::Msg("Decryption failed — wrong Vault Key or the snapshot is corrupted".into());
    let mut r = BufReader::new(File::open(src)?);
    let mut header = [0u8; 13];
    r.read_exact(&mut header).map_err(|_| bad())?;
    if &header[..6] != MAGIC {
        return Err(AppError::Msg("Not a Games Cloud encrypted archive".into()));
    }
    let cipher = Aes256Gcm::new(key.into());
    let mut dec = DecryptorBE32::from_aead(cipher, header[6..].into());
    let mut w = BufWriter::new(File::create(dst)?);

    let size = CHUNK + TAG;
    let mut cur = vec![0u8; size];
    let mut next = vec![0u8; size];
    let mut cur_len = read_full(&mut r, &mut cur)?;
    loop {
        let next_len = if cur_len == size { read_full(&mut r, &mut next)? } else { 0 };
        if next_len == 0 {
            w.write_all(&dec.decrypt_last(&cur[..cur_len]).map_err(|_| bad())?)?;
            break;
        }
        w.write_all(&dec.decrypt_next(&cur[..cur_len]).map_err(|_| bad())?)?;
        std::mem::swap(&mut cur, &mut next);
        cur_len = next_len;
    }
    w.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_various_sizes_and_tamper_detection() {
        let dir = tempfile::tempdir().unwrap();
        let mut key = [0u8; 32];
        rand::rng().fill_bytes(&mut key);
        for size in [0usize, 1, CHUNK - 1, CHUNK, CHUNK + 1, 3 * CHUNK] {
            let plain: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
            let (a, b, c) = (dir.path().join("a"), dir.path().join("b"), dir.path().join("c"));
            std::fs::write(&a, &plain).unwrap();
            encrypt_file(&key, &a, &b).unwrap();
            decrypt_file(&key, &b, &c).unwrap();
            assert_eq!(std::fs::read(&c).unwrap(), plain, "size {size}");

            // Wrong key fails.
            let mut other = key;
            other[0] ^= 1;
            assert!(decrypt_file(&other, &b, &c).is_err());
            // Truncation fails (drop the final chunk entirely when there are several).
            let enc = std::fs::read(&b).unwrap();
            if size > CHUNK {
                std::fs::write(&b, &enc[..13 + CHUNK + TAG]).unwrap();
                assert!(decrypt_file(&key, &b, &c).is_err(), "truncated {size}");
            }
        }
    }

    #[test]
    fn key_text_roundtrip() {
        let key = [7u8; 32];
        assert_eq!(decode(&encode(&key)).unwrap(), key);
        assert!(decode("GCVK1:abc").is_err());
        assert_eq!(fingerprint(&key).len(), 8);
    }
}
