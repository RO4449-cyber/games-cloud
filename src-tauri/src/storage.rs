//! Storage providers for snapshots. Keys are `/`-separated relative paths such as
//! `games/<game_id>/<snapshot_id>/meta.json`.
//!
//! Phase 3 ships the Local/NAS provider; Google Drive (Phase 4), Dropbox and
//! OneDrive (v1.1) implement the same trait.

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{AppError, AppResult};
use crate::settings::{Settings, StorageKind};

pub trait CloudProvider: Send + Sync {
    /// Short id stored with each snapshot (`local`, `gdrive`, …).
    fn id(&self) -> &'static str;
    /// Human-readable location for the UI.
    fn describe(&self) -> String;
    /// Upload a file. Must not leave a partial object behind on failure.
    fn put_file(&self, key: &str, src: &Path) -> AppResult<()>;
    fn put_bytes(&self, key: &str, bytes: &[u8]) -> AppResult<()>;
    /// Download an object to `dst`.
    fn get_file(&self, key: &str, dst: &Path) -> AppResult<()>;
    fn get_bytes(&self, key: &str) -> AppResult<Vec<u8>>;
    #[allow(dead_code)] // used by Phase 4 sync
    fn exists(&self, key: &str) -> AppResult<bool>;
    /// Delete one object, or everything under a `prefix/`.
    fn delete(&self, key: &str) -> AppResult<()>;
    /// Keys directly or indirectly under `prefix`.
    #[allow(dead_code)] // used by Phase 4 sync
    fn list(&self, prefix: &str) -> AppResult<Vec<String>>;
}

/// Plain directory: local disk, external drive or a mounted NAS share.
pub struct LocalProvider {
    root: PathBuf,
}

impl LocalProvider {
    pub fn new(root: impl Into<PathBuf>) -> AppResult<Self> {
        let root = root.into();
        fs::create_dir_all(&root).map_err(|e| AppError::Msg(format!("Storage folder {} isn't writable: {e}", root.display())))?;
        Ok(Self { root })
    }

    /// Resolve a key safely inside the root (rejects `..`, absolute keys, etc.).
    fn path(&self, key: &str) -> AppResult<PathBuf> {
        let mut p = self.root.clone();
        for part in key.split('/') {
            if part.is_empty() || part == "." || part == ".." || part.contains('\\') || part.contains(':') {
                return Err(AppError::Msg(format!("Invalid storage key '{key}'")));
            }
            p.push(part);
        }
        Ok(p)
    }

    /// Write via a temp file + rename so a crash never leaves a half-written object.
    fn atomic_write(&self, dst: &Path, write: impl FnOnce(&Path) -> std::io::Result<()>) -> AppResult<()> {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = dst.with_extension(format!("partial-{}", uuid::Uuid::new_v4().simple()));
        if let Err(e) = write(&tmp).and_then(|_| fs::rename(&tmp, dst)) {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
        Ok(())
    }
}

impl CloudProvider for LocalProvider {
    fn id(&self) -> &'static str {
        "local"
    }

    fn describe(&self) -> String {
        self.root.to_string_lossy().into_owned()
    }

    fn put_file(&self, key: &str, src: &Path) -> AppResult<()> {
        let dst = self.path(key)?;
        self.atomic_write(&dst, |tmp| fs::copy(src, tmp).map(|_| ()))
    }

    fn put_bytes(&self, key: &str, bytes: &[u8]) -> AppResult<()> {
        let dst = self.path(key)?;
        self.atomic_write(&dst, |tmp| fs::write(tmp, bytes))
    }

    fn get_file(&self, key: &str, dst: &Path) -> AppResult<()> {
        let src = self.path(key)?;
        if !src.is_file() {
            return Err(AppError::Msg(format!("Snapshot file missing from storage: {key}")));
        }
        fs::copy(src, dst)?;
        Ok(())
    }

    fn get_bytes(&self, key: &str) -> AppResult<Vec<u8>> {
        let src = self.path(key)?;
        fs::read(&src).map_err(|e| AppError::Msg(format!("Can't read {key} from storage: {e}")))
    }

    fn exists(&self, key: &str) -> AppResult<bool> {
        Ok(self.path(key)?.exists())
    }

    fn delete(&self, key: &str) -> AppResult<()> {
        let p = self.path(key.trim_end_matches('/'))?;
        if p.is_dir() {
            fs::remove_dir_all(&p)?;
        } else if p.exists() {
            fs::remove_file(&p)?;
        }
        Ok(())
    }

    fn list(&self, prefix: &str) -> AppResult<Vec<String>> {
        let base = self.path(prefix.trim_end_matches('/'))?;
        if !base.exists() {
            return Ok(vec![]);
        }
        let mut out = Vec::new();
        for e in walkdir::WalkDir::new(&base).into_iter().flatten().filter(|e| e.file_type().is_file()) {
            if let Ok(rel) = e.path().strip_prefix(&self.root) {
                let key = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
                if !key.contains(".partial-") {
                    out.push(key);
                }
            }
        }
        out.sort();
        Ok(out)
    }
}

/// Build the provider configured in Settings → Account & Cloud.
pub fn from_settings(s: &Settings, data_dir: &Path) -> AppResult<Box<dyn CloudProvider>> {
    match s.storage.kind {
        StorageKind::Local => {
            let root = s
                .storage
                .location
                .as_deref()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| data_dir.join("vault"));
            Ok(Box::new(LocalProvider::new(root)?))
        }
        StorageKind::DriveAppData | StorageKind::DriveFolder => {
            Err(AppError::Msg("Google Drive storage arrives in Phase 4 — switch to Local / NAS in Settings".into()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_roundtrip_and_key_safety() {
        let dir = tempfile::tempdir().unwrap();
        let p = LocalProvider::new(dir.path().join("vault")).unwrap();
        p.put_bytes("games/g1/s1/meta.json", b"{}").unwrap();
        let src = dir.path().join("a.bin");
        fs::write(&src, b"data").unwrap();
        p.put_file("games/g1/s1/data.tar.zst", &src).unwrap();
        assert_eq!(p.get_bytes("games/g1/s1/meta.json").unwrap(), b"{}");
        assert_eq!(p.list("games/g1").unwrap(), vec!["games/g1/s1/data.tar.zst", "games/g1/s1/meta.json"]);
        let out = dir.path().join("out.bin");
        p.get_file("games/g1/s1/data.tar.zst", &out).unwrap();
        assert_eq!(fs::read(out).unwrap(), b"data");
        for bad in ["../x", "/abs", "a//b", "a/../b", r"a\b", "C:/x"] {
            assert!(p.put_bytes(bad, b"x").is_err(), "{bad} should be rejected");
        }
        p.delete("games/g1/s1/").unwrap();
        assert!(p.list("games/g1").unwrap().is_empty());
        assert!(!p.exists("games/g1/s1/meta.json").unwrap());
    }
}
