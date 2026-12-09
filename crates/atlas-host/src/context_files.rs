//! Reference-aware asset cleanup shared by the browser and native host adapters.
use crate::context_inventory::{Orphan, Target};
use atlas_gis::map_files::MapFiles;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
};

pub fn orphan_assets(assets: &MapFiles, used_assets: &[String]) -> io::Result<Vec<Orphan>> {
    let used: BTreeSet<_> = used_assets.iter().collect();
    Ok(assets
        .locations()?
        .into_iter()
        .filter(|id| !used.contains(id))
        .map(|id| Orphan {
            kind: "asset".into(),
            id,
            reference: None,
            problem: None,
        })
        .collect())
}
pub fn remove_asset(orphan: &Orphan, assets: &MapFiles) -> io::Result<()> {
    match orphan.kind.as_str() {
        "asset" => assets.remove(&orphan.id),
        _ => Err(io::Error::other("This entry is not a stored asset")),
    }
}

/// A small durable deletion intent keeps a failed cross-store cleanup visible and retryable.
#[derive(Serialize, Deserialize)]
pub struct Cleanup {
    pub target: Target,
    pub maps: BTreeSet<atlas_map::Id>,
}
pub struct CleanupFiles {
    pub directory: PathBuf,
}
impl CleanupFiles {
    pub fn new(root: &Path, id: &str) -> io::Result<Self> {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(io::Error::other("Invalid cleanup identifier"));
        }
        let directory = root.join(id);
        fs::create_dir_all(&directory)?;
        Ok(Self { directory })
    }
    pub fn write(&self, name: &str, value: &impl Serialize) -> io::Result<()> {
        let target = self.directory.join(name);
        let temporary = self
            .directory
            .join(format!("{name}.{}.tmp", uuid::Uuid::new_v4()));
        fs::write(&temporary, serde_json::to_vec(value)?)?;
        fs::rename(temporary, target)
    }
    pub fn read<T: DeserializeOwned>(&self, name: &str) -> io::Result<Option<T>> {
        match fs::read(self.directory.join(name)) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(io::Error::other),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
}
pub fn pending(root: &Path) -> io::Result<Vec<String>> {
    fs::create_dir_all(root)?;
    fs::read_dir(root)?
        .filter_map(|e| match e {
            Ok(e) if e.path().is_dir() => Some(Ok(e.file_name().to_string_lossy().into_owned())),
            Ok(_) => None,
            Err(e) => Some(Err(e)),
        })
        .collect()
}
