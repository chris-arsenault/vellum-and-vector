//! Filesystem / OPFS [`ByteStore`] adapter for native LAN and browser WasmFS hosts.
use atlas_generation_v2::store::ByteStore;
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

/// Local filesystem / OPFS implementation of [`ByteStore`] rooted at a private generation directory.
#[derive(Clone, Debug)]
pub struct FsByteStore {
    root: PathBuf,
}

impl FsByteStore {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().to_path_buf(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn resolve(&self, key: &str) -> Result<PathBuf, String> {
        if key.is_empty() || key.starts_with('/') || key.contains("..") {
            return Err(format!("Invalid store key: {key}"));
        }
        Ok(self.root.join(key))
    }
}

impl ByteStore for FsByteStore {
    fn put(&self, key: &str, bytes: &[u8]) -> Result<(), String> {
        let path = self.resolve(key)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let tmp = path.with_extension(format!("tmp-{}", uuid::Uuid::new_v4()));
        let res = fs::write(&tmp, bytes).and_then(|()| fs::rename(&tmp, &path));
        if res.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        res.map_err(|e| e.to_string())
    }

    fn get(&self, key: &str) -> Result<Vec<u8>, String> {
        let path = self.resolve(key)?;
        fs::read(&path).map_err(|e| format!("{key}: {e}"))
    }

    fn get_range(&self, key: &str, offset: u64, len: usize) -> Result<Vec<u8>, String> {
        let path = self.resolve(key)?;
        let mut file = File::open(&path).map_err(|e| format!("{key}: {e}"))?;
        let file_len = file.metadata().map_err(|e| e.to_string())?.len();
        if offset >= file_len {
            return Ok(vec![]);
        }
        file.seek(SeekFrom::Start(offset))
            .map_err(|e| e.to_string())?;
        let to_read = (file_len - offset).min(len as u64) as usize;
        let mut buf = vec![0u8; to_read];
        file.read_exact(&mut buf).map_err(|e| e.to_string())?;
        Ok(buf)
    }

    fn exists(&self, key: &str) -> Result<bool, String> {
        let path = self.resolve(key)?;
        Ok(path.is_file())
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        let path = self.resolve(key)?;
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }

    fn delete_prefix(&self, prefix: &str) -> Result<(), String> {
        let path = self.resolve(prefix.trim_end_matches('/'))?;
        if path.is_dir() {
            fs::remove_dir_all(&path).map_err(|e| e.to_string())?;
        } else if path.is_file() {
            fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_generation_v2::store::{Document, PersistentProduct};
    use std::sync::Arc;

    #[test]
    fn fs_byte_store_round_trips_range_reads_and_prefix_delete() {
        let dir = std::env::temp_dir().join(format!("atlas-store-fs-{}", uuid::Uuid::new_v4()));
        let store = Arc::new(FsByteStore::new(&dir));
        let doc = Document::new(vec![1u32, 2, 3, 4, 5]);
        let key = "map-a/products/test/rev1.avpk";
        doc.write_to(store.as_ref(), key).unwrap();
        assert!(store.exists(key).unwrap());

        let opened = Document::<Vec<u32>>::open(store.clone(), key.into()).unwrap();
        assert!(!opened.is_loaded());
        assert_eq!(*opened.get().unwrap(), vec![1, 2, 3, 4, 5]);

        // Clamped range read past EOF succeeds cleanly.
        let prefix = store.get_range(key, 0, 64 * 1024).unwrap();
        assert_eq!(prefix.len(), store.get(key).unwrap().len());
        assert!(store.get_range(key, 10_000_000, 16).unwrap().is_empty());

        store.delete_prefix("map-a/").unwrap();
        assert!(!store.exists(key).unwrap());
        let _ = fs::remove_dir_all(&dir);
    }
}
