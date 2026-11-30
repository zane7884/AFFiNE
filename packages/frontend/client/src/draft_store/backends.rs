//! Storage backend implementations (`Memory`, `Disk`, `LocalDraftBackend`) and
//! namespace isolation validators for [`super::ComposerDraftStore`].

use std::collections::BTreeMap;

use super::{
    ContentHash, DraftStorageBackend, DraftStoreError, DraftStoreResult, DraftStoreSnapshot,
};

/// Deterministic in-memory backend (used on `wasm32` and in tests).
#[derive(Clone, Debug)]
pub struct MemoryDraftBackend {
    namespace: String,
    snapshot: Option<DraftStoreSnapshot>,
    blobs: BTreeMap<ContentHash, Vec<u8>>,
}

impl MemoryDraftBackend {
    pub fn new(namespace: impl Into<String>) -> DraftStoreResult<Self> {
        let namespace = namespace.into();
        validate_isolated_namespace(&namespace)?;
        Ok(Self {
            namespace,
            snapshot: None,
            blobs: BTreeMap::new(),
        })
    }

    /// Construct the default isolated in-memory draft backend (`local://affine-desktop-composer-drafts`).
    pub fn isolated_desktop_default() -> Self {
        Self {
            namespace: "local://affine-desktop-composer-drafts".to_string(),
            snapshot: None,
            blobs: BTreeMap::new(),
        }
    }

    pub fn blob_count(&self) -> usize {
        self.blobs.len()
    }
}

impl DraftStorageBackend for MemoryDraftBackend {
    fn namespace(&self) -> &str {
        &self.namespace
    }

    fn load_snapshot(&self) -> DraftStoreResult<Option<DraftStoreSnapshot>> {
        Ok(self.snapshot.clone())
    }

    fn save_snapshot(&mut self, snapshot: &DraftStoreSnapshot) -> DraftStoreResult<()> {
        self.snapshot = Some(snapshot.clone());
        Ok(())
    }

    fn put_blob(&mut self, hash: &ContentHash, bytes: &[u8]) -> DraftStoreResult<()> {
        if ContentHash::of_bytes(bytes) != *hash {
            return Err(DraftStoreError::InvalidContentHash(
                hash.as_str().to_string(),
            ));
        }
        self.blobs.insert(hash.clone(), bytes.to_vec());
        Ok(())
    }

    fn get_blob(&self, hash: &ContentHash) -> DraftStoreResult<Option<Vec<u8>>> {
        Ok(self
            .blobs
            .get(hash)
            .filter(|bytes| ContentHash::of_bytes(bytes) == *hash)
            .cloned())
    }

    fn delete_blob(&mut self, hash: &ContentHash) -> DraftStoreResult<bool> {
        Ok(self.blobs.remove(hash).is_some())
    }
}

#[cfg(not(target_family = "wasm"))]
fn write_synced_atomic(
    tmp: &std::path::Path,
    dest: &std::path::Path,
    bytes: &[u8],
) -> DraftStoreResult<()> {
    use std::io::Write as _;
    let write_res: std::io::Result<()> = (|| {
        let mut f = std::fs::File::create(tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(tmp, dest)
    })();
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(tmp);
        return Err(DraftStoreError::Backend(err.to_string()));
    }
    Ok(())
}

/// Native filesystem backend storing drafts in an isolated directory (`composer-drafts.json` + `blobs/<sha256>`).
#[cfg(not(target_family = "wasm"))]
#[derive(Clone, Debug)]
pub struct DiskDraftBackend {
    root_dir: std::path::PathBuf,
    namespace: String,
}

#[cfg(not(target_family = "wasm"))]
impl DiskDraftBackend {
    pub fn open(root_dir: impl Into<std::path::PathBuf>) -> DraftStoreResult<Self> {
        let root_dir = root_dir.into();
        let namespace = root_dir.to_string_lossy().into_owned();
        validate_isolated_namespace(&namespace)?;
        std::fs::create_dir_all(root_dir.join("blobs"))
            .map_err(|e| DraftStoreError::Backend(e.to_string()))?;
        Ok(Self {
            root_dir,
            namespace,
        })
    }

    pub fn root_dir(&self) -> &std::path::Path {
        &self.root_dir
    }

    fn snapshot_path(&self) -> std::path::PathBuf {
        self.root_dir.join("composer-drafts.json")
    }

    fn blob_path(&self, hash: &ContentHash) -> DraftStoreResult<std::path::PathBuf> {
        let raw = hash.as_str();
        if !ContentHash::is_valid_hex(raw)
            || raw.contains('/')
            || raw.contains('\\')
            || raw.contains("..")
        {
            return Err(DraftStoreError::InvalidContentHash(raw.to_string()));
        }
        Ok(self.root_dir.join("blobs").join(raw))
    }
}

#[cfg(not(target_family = "wasm"))]
impl DraftStorageBackend for DiskDraftBackend {
    fn namespace(&self) -> &str {
        &self.namespace
    }

    fn load_snapshot(&self) -> DraftStoreResult<Option<DraftStoreSnapshot>> {
        let path = self.snapshot_path();
        if !path.exists() {
            return Ok(None);
        }
        let raw =
            std::fs::read_to_string(&path).map_err(|e| DraftStoreError::Backend(e.to_string()))?;
        let parsed =
            serde_json::from_str(&raw).map_err(|e| DraftStoreError::Backend(e.to_string()))?;
        Ok(Some(parsed))
    }

    fn save_snapshot(&mut self, snapshot: &DraftStoreSnapshot) -> DraftStoreResult<()> {
        let tmp = self.root_dir.join("composer-drafts.json.tmp");
        let body = serde_json::to_string_pretty(snapshot)
            .map_err(|e| DraftStoreError::Backend(e.to_string()))?;
        write_synced_atomic(&tmp, &self.snapshot_path(), body.as_bytes())
    }

    fn put_blob(&mut self, hash: &ContentHash, bytes: &[u8]) -> DraftStoreResult<()> {
        if ContentHash::of_bytes(bytes) != *hash {
            return Err(DraftStoreError::InvalidContentHash(
                hash.as_str().to_string(),
            ));
        }
        let path = self.blob_path(hash)?;
        if path.exists()
            && let Ok(existing) = std::fs::read(&path)
            && ContentHash::of_bytes(&existing) == *hash
        {
            return Ok(());
        }
        let tmp = self
            .root_dir
            .join("blobs")
            .join(format!("{}.tmp", hash.as_str()));
        write_synced_atomic(&tmp, &path, bytes)
    }

    fn get_blob(&self, hash: &ContentHash) -> DraftStoreResult<Option<Vec<u8>>> {
        let path = self.blob_path(hash)?;
        if !path.exists() {
            return Ok(None);
        }
        let bytes = std::fs::read(&path).map_err(|e| DraftStoreError::Backend(e.to_string()))?;
        if ContentHash::of_bytes(&bytes) != *hash {
            let _ = std::fs::remove_file(&path);
            return Ok(None);
        }
        Ok(Some(bytes))
    }

    fn delete_blob(&mut self, hash: &ContentHash) -> DraftStoreResult<bool> {
        let path = self.blob_path(hash)?;
        if !path.exists() {
            return Ok(false);
        }
        std::fs::remove_file(&path).map_err(|e| DraftStoreError::Backend(e.to_string()))?;
        Ok(true)
    }
}

/// Unified draft backend supporting in-memory (`wasm32` / tests), native disk persistence,
/// and explicit fail-closed `Unavailable` state when disk initialization fails.
#[derive(Clone, Debug)]
pub enum LocalDraftBackend {
    Memory(MemoryDraftBackend),
    #[cfg(not(target_family = "wasm"))]
    Disk(DiskDraftBackend),
    /// Fail-closed backend mounted when disk draft directory initialization fails so writes
    /// truthfully return `Err` instead of silently falling back to ephemeral in-memory storage.
    Unavailable {
        namespace: String,
        reason: String,
    },
}

/// Alias preserved for desktop workbench callers.
pub type DesktopDraftBackend = LocalDraftBackend;

impl DraftStorageBackend for LocalDraftBackend {
    fn namespace(&self) -> &str {
        match self {
            Self::Memory(b) => b.namespace(),
            #[cfg(not(target_family = "wasm"))]
            Self::Disk(b) => b.namespace(),
            Self::Unavailable { namespace, .. } => namespace,
        }
    }

    fn load_snapshot(&self) -> DraftStoreResult<Option<DraftStoreSnapshot>> {
        match self {
            Self::Memory(b) => b.load_snapshot(),
            #[cfg(not(target_family = "wasm"))]
            Self::Disk(b) => b.load_snapshot(),
            Self::Unavailable { .. } => Ok(None),
        }
    }

    fn save_snapshot(&mut self, snapshot: &DraftStoreSnapshot) -> DraftStoreResult<()> {
        match self {
            Self::Memory(b) => b.save_snapshot(snapshot),
            #[cfg(not(target_family = "wasm"))]
            Self::Disk(b) => b.save_snapshot(snapshot),
            Self::Unavailable { reason, .. } => Err(DraftStoreError::Backend(reason.clone())),
        }
    }

    fn put_blob(&mut self, hash: &ContentHash, bytes: &[u8]) -> DraftStoreResult<()> {
        match self {
            Self::Memory(b) => b.put_blob(hash, bytes),
            #[cfg(not(target_family = "wasm"))]
            Self::Disk(b) => b.put_blob(hash, bytes),
            Self::Unavailable { reason, .. } => Err(DraftStoreError::Backend(reason.clone())),
        }
    }

    fn get_blob(&self, hash: &ContentHash) -> DraftStoreResult<Option<Vec<u8>>> {
        match self {
            Self::Memory(b) => b.get_blob(hash),
            #[cfg(not(target_family = "wasm"))]
            Self::Disk(b) => b.get_blob(hash),
            Self::Unavailable { reason, .. } => Err(DraftStoreError::Backend(reason.clone())),
        }
    }

    fn delete_blob(&mut self, hash: &ContentHash) -> DraftStoreResult<bool> {
        match self {
            Self::Memory(b) => b.delete_blob(hash),
            #[cfg(not(target_family = "wasm"))]
            Self::Disk(b) => b.delete_blob(hash),
            Self::Unavailable { reason, .. } => Err(DraftStoreError::Backend(reason.clone())),
        }
    }
}

/// Validates a single workspace directory segment (e.g. `space_id` from SQLite metadata)
/// before joining it under an isolated draft directory to prevent path traversal or DB collision.
pub fn validate_workspace_segment(segment: &str) -> DraftStoreResult<()> {
    let trimmed = segment.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('\0')
    {
        return Err(DraftStoreError::Backend(format!(
            "invalid workspace draft directory segment `{segment}`"
        )));
    }
    validate_isolated_namespace(trimmed)
}

/// Rejects any namespace or file path that targets or resides inside a collaborative workspace DB.
pub fn validate_isolated_namespace(namespace: &str) -> DraftStoreResult<()> {
    let trimmed = namespace.trim();
    if trimmed.is_empty() {
        return Err(DraftStoreError::WorkspaceDbCollision(
            "<empty namespace>".to_string(),
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    const FORBIDDEN_SUFFIXES: [&str; 6] = [
        ".db", ".affine", ".sqlite", ".sqlite3", ".db-wal", ".db-shm",
    ];
    let collides = FORBIDDEN_SUFFIXES.iter().any(|ext| {
        lower.ends_with(ext)
            || lower.contains(&format!("{ext}/"))
            || lower.contains(&format!("{ext}\\"))
    });
    if collides {
        return Err(DraftStoreError::WorkspaceDbCollision(trimmed.to_string()));
    }
    Ok(())
}
