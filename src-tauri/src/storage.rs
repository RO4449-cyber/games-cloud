//! Storage providers for snapshots. Keys are `/`-separated relative paths such as
//! `games/<game_id>/<snapshot_id>/meta.json`.
//!
//! Local/NAS writes straight to its folder. Google Drive is tiered: backups land
//! in a local outbox at once (so they work offline) and the sync queue uploads
//! them; reads try the outbox first, then Drive. Dropbox and OneDrive (v1.1)
//! implement the same trait.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sha2::{Digest, Sha256};

use crate::drive::{DriveProvider, DriveRoot};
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
    fn exists(&self, key: &str) -> AppResult<bool>;
    /// Delete one object, or everything under a `prefix/`.
    fn delete(&self, key: &str) -> AppResult<()>;
    /// Keys directly or indirectly under `prefix`.
    fn list(&self, prefix: &str) -> AppResult<Vec<String>>;

    /// Writes land locally and reach the cloud later through the sync queue.
    fn deferred(&self) -> bool {
        false
    }

    /// Read an object with a version tag for `put_if_version` (None if absent).
    fn get_versioned(&self, key: &str) -> AppResult<Option<(Vec<u8>, String)>> {
        if !self.exists(key)? {
            return Ok(None);
        }
        let bytes = self.get_bytes(key)?;
        let v = hex::encode(Sha256::digest(&bytes));
        Ok(Some((bytes, v)))
    }

    /// Compare-and-swap: write only if the object is still at `expected` (None =
    /// must not exist). Returns false when someone else changed it first. Neither
    /// a folder nor Drive offers a true conditional write, so this re-checks before
    /// writing and reads back after; the window for a lost update is tiny and the
    /// caller retries.
    fn put_if_version(&self, key: &str, bytes: &[u8], expected: Option<&str>) -> AppResult<bool> {
        let now = self.get_versioned(key)?.map(|(_, v)| v);
        if now.as_deref() != expected {
            return Ok(false);
        }
        self.put_bytes(key, bytes)?;
        Ok(self.get_bytes(key)? == bytes)
    }
}

/// Outbox + remote: the pieces the sync worker needs.
#[derive(Clone)]
pub struct Cloud {
    pub remote: Arc<dyn CloudProvider>,
    pub outbox: Arc<LocalProvider>,
}

/// Writes go to the outbox; reads come from the outbox, else the remote.
pub struct TieredProvider(pub Cloud);

impl CloudProvider for TieredProvider {
    fn id(&self) -> &'static str {
        self.0.remote.id()
    }
    fn describe(&self) -> String {
        self.0.remote.describe()
    }
    fn put_file(&self, key: &str, src: &Path) -> AppResult<()> {
        self.0.outbox.put_file(key, src)
    }
    fn put_bytes(&self, key: &str, bytes: &[u8]) -> AppResult<()> {
        self.0.outbox.put_bytes(key, bytes)
    }
    fn get_file(&self, key: &str, dst: &Path) -> AppResult<()> {
        if self.0.outbox.exists(key)? {
            return self.0.outbox.get_file(key, dst);
        }
        self.0.remote.get_file(key, dst)
    }
    fn get_bytes(&self, key: &str) -> AppResult<Vec<u8>> {
        if self.0.outbox.exists(key)? {
            return self.0.outbox.get_bytes(key);
        }
        self.0.remote.get_bytes(key)
    }
    fn exists(&self, key: &str) -> AppResult<bool> {
        Ok(self.0.outbox.exists(key)? || self.0.remote.exists(key)?)
    }
    fn delete(&self, key: &str) -> AppResult<()> {
        self.0.outbox.delete(key)?;
        // Offline: the cloud copy stays until a later prune; never block a local delete on it.
        if let Err(e) = self.0.remote.delete(key) {
            log::warn!("cloud delete of {key} deferred: {e}");
        }
        Ok(())
    }
    fn list(&self, prefix: &str) -> AppResult<Vec<String>> {
        let mut v = self.0.outbox.list(prefix)?;
        v.extend(self.0.remote.list(prefix)?);
        v.sort();
        v.dedup();
        Ok(v)
    }
    fn deferred(&self) -> bool {
        true
    }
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

pub const DEFAULT_DRIVE_FOLDER: &str = "Games Cloud";

/// The Drive provider for these settings (signed-in Google account required).
pub fn drive(s: &Settings) -> AppResult<Arc<DriveProvider>> {
    let client = crate::oauth::OAuthClient::load()?;
    if crate::secrets::get("google_refresh_token")?.is_none() {
        return Err(AppError::Msg("Sign in to Google in Settings → Account & Cloud to use Google Drive".into()));
    }
    let auth = Arc::new(crate::oauth::GoogleAuth::new(client, Box::new(crate::oauth::KeyringStore)));
    let root = match s.storage.kind {
        StorageKind::DriveFolder => DriveRoot::Folder(
            s.storage.location.as_deref().map(str::trim).filter(|l| !l.is_empty()).unwrap_or(DEFAULT_DRIVE_FOLDER).to_string(),
        ),
        _ => DriveRoot::AppData,
    };
    Ok(Arc::new(DriveProvider::new(auth, root)))
}

fn local_root(s: &Settings, data_dir: &Path) -> PathBuf {
    s.storage.location.as_deref().map(str::trim).filter(|l| !l.is_empty()).map(PathBuf::from).unwrap_or_else(|| data_dir.join("vault"))
}

/// The configured store, plus the outbox/remote pair when it is a cloud.
pub struct Stores {
    pub primary: Box<dyn CloudProvider>,
    pub cloud: Option<Cloud>,
}

/// Build the stores configured in Settings → Account & Cloud.
pub fn open(s: &Settings, data_dir: &Path) -> AppResult<Stores> {
    match s.storage.kind {
        StorageKind::Local => Ok(Stores { primary: Box::new(LocalProvider::new(local_root(s, data_dir))?), cloud: None }),
        StorageKind::DriveAppData | StorageKind::DriveFolder => {
            let cloud = Cloud { remote: drive(s)?, outbox: Arc::new(LocalProvider::new(data_dir.join("outbox"))?) };
            Ok(Stores { primary: Box::new(TieredProvider(cloud.clone())), cloud: Some(cloud) })
        }
    }
}

/// Stores holding snapshots made under an earlier storage choice, so they stay
/// restorable after switching (best effort: unavailable ones are skipped).
pub fn readers(s: &Settings, data_dir: &Path) -> Vec<Box<dyn CloudProvider>> {
    let mut out: Vec<Box<dyn CloudProvider>> = vec![];
    match s.storage.kind {
        StorageKind::Local => {
            let outbox = data_dir.join("outbox");
            let remote: Option<Arc<dyn CloudProvider>> = drive(s).ok().map(|d| d as Arc<dyn CloudProvider>);
            if let (Some(remote), Ok(outbox)) = (remote, LocalProvider::new(outbox)) {
                out.push(Box::new(TieredProvider(Cloud { remote, outbox: Arc::new(outbox) })));
            }
        }
        _ => {
            if let Ok(local) = LocalProvider::new(local_root(&Settings { storage: crate::settings::StorageSettings { location: None, ..s.storage.clone() }, ..s.clone() }, data_dir)) {
                out.push(Box::new(local));
            }
        }
    }
    out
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
