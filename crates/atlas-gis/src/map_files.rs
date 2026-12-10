//! Finished-map files are rooted separately from private generation resources.
use atlas_map::MapRef;
use std::{
    fs::{self, File},
    io::{self, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::Arc,
};

/// Seekable reader returned by [`AssetStore::open_reader`] for tiled GeoTIFF sampling.
pub trait ReadSeek: Read + Seek + Send {}
impl<T: Read + Seek + Send> ReadSeek for T {}

/// Host-agnostic storage backend for published GIS map assets (GeoTIFFs and GeoJSONs).
///
/// Local/LAN and browser/OPFS hosts use [`FsAssetStore`]; AWS Lambda mounts an S3 adapter
/// scoped strictly to the published `assets/` prefix.
pub trait AssetStore: Send + Sync {
    fn read(&self, location: &str) -> io::Result<Vec<u8>>;
    fn read_range(&self, location: &str, start: u64, end_inclusive: u64) -> io::Result<Vec<u8>>;
    fn byte_length(&self, location: &str) -> io::Result<u64>;
    fn open_reader(&self, location: &str) -> io::Result<Box<dyn ReadSeek>>;
    fn write(&self, location: &str, bytes: &[u8]) -> io::Result<()>;
    fn locations(&self) -> io::Result<Vec<String>>;
    fn remove(&self, location: &str) -> io::Result<()>;
    fn ensure_directory(&self) -> io::Result<()> {
        Ok(())
    }
    fn local_path(&self, _location: &str) -> io::Result<PathBuf> {
        Err(io::Error::other(
            "Published asset store is not backed by a local filesystem",
        ))
    }
    /// Optional short-lived presigned GET URL for direct client range reads (used on S3).
    fn presign_get(&self, _location: &str, _expires_secs: u64) -> io::Result<Option<String>> {
        Ok(None)
    }
}

/// Validate a published asset filename (`<safe-name>.<lowercase-ext>`, no path separators).
pub fn validate_location(location: &str) -> io::Result<()> {
    let (name, extension) = location
        .split_once('.')
        .ok_or_else(|| io::Error::other("Invalid map asset location"))?;
    if name.is_empty()
        || extension.is_empty()
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        || !extension.bytes().all(|c| c.is_ascii_lowercase())
    {
        return Err(io::Error::other("Invalid map asset location"));
    }
    Ok(())
}

struct FsAssetStore {
    directory: PathBuf,
}

impl FsAssetStore {
    fn resolve(&self, location: &str) -> io::Result<PathBuf> {
        validate_location(location)?;
        Ok(self.directory.join(location))
    }
}

impl AssetStore for FsAssetStore {
    fn read(&self, location: &str) -> io::Result<Vec<u8>> {
        fs::read(self.resolve(location)?)
    }
    fn read_range(&self, location: &str, start: u64, end_inclusive: u64) -> io::Result<Vec<u8>> {
        if end_inclusive < start {
            return Ok(Vec::new());
        }
        let mut file = File::open(self.resolve(location)?)?;
        let length = usize::try_from(end_inclusive - start + 1).map_err(io::Error::other)?;
        file.seek(SeekFrom::Start(start))?;
        let mut buf = vec![0u8; length];
        file.read_exact(&mut buf)?;
        Ok(buf)
    }
    fn byte_length(&self, location: &str) -> io::Result<u64> {
        Ok(fs::metadata(self.resolve(location)?)?.len())
    }
    fn open_reader(&self, location: &str) -> io::Result<Box<dyn ReadSeek>> {
        Ok(Box::new(BufReader::new(File::open(
            self.resolve(location)?,
        )?)))
    }
    fn write(&self, location: &str, bytes: &[u8]) -> io::Result<()> {
        self.ensure_directory()?;
        fs::write(self.resolve(location)?, bytes)
    }
    fn locations(&self) -> io::Result<Vec<String>> {
        self.ensure_directory()?;
        fs::read_dir(&self.directory)?
            .filter_map(|e| match e {
                Ok(e) if e.path().is_file() => {
                    Some(Ok(e.file_name().to_string_lossy().into_owned()))
                }
                Ok(_) => None,
                Err(e) => Some(Err(e)),
            })
            .collect()
    }
    fn remove(&self, location: &str) -> io::Result<()> {
        match fs::remove_file(self.resolve(location)?) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }
    fn ensure_directory(&self) -> io::Result<()> {
        fs::create_dir_all(&self.directory)
    }
    fn local_path(&self, location: &str) -> io::Result<PathBuf> {
        self.resolve(location)
    }
}

// Arconis: docs/architecture/subsystems.arconis#item=gis — published raster and vector map files.
#[derive(Clone)]
pub struct MapFiles {
    store: Arc<dyn AssetStore>,
}

impl MapFiles {
    pub fn new(directory: impl AsRef<Path>) -> Self {
        Self {
            store: Arc::new(FsAssetStore {
                directory: directory.as_ref().to_path_buf(),
            }),
        }
    }
    pub fn from_store(store: Arc<dyn AssetStore>) -> Self {
        Self { store }
    }
    pub fn validate_location(&self, location: &str) -> io::Result<()> {
        validate_location(location)
    }
    pub fn path(&self, location: &str) -> io::Result<PathBuf> {
        self.store.local_path(location)
    }
    pub fn open(&self, location: &str) -> io::Result<File> {
        File::open(self.path(location)?)
    }
    pub fn open_reader(&self, location: &str) -> io::Result<Box<dyn ReadSeek>> {
        validate_location(location)?;
        self.store.open_reader(location)
    }
    pub fn read(&self, location: &str) -> io::Result<Vec<u8>> {
        validate_location(location)?;
        self.store.read(location)
    }
    pub fn read_range(
        &self,
        location: &str,
        start: u64,
        end_inclusive: u64,
    ) -> io::Result<Vec<u8>> {
        validate_location(location)?;
        self.store.read_range(location, start, end_inclusive)
    }
    pub fn byte_length(&self, location: &str) -> io::Result<u64> {
        validate_location(location)?;
        self.store.byte_length(location)
    }
    pub fn write(&self, location: &str, bytes: &[u8]) -> io::Result<()> {
        validate_location(location)?;
        self.store.write(location, bytes)
    }
    pub fn presign_get(&self, location: &str, expires_secs: u64) -> io::Result<Option<String>> {
        validate_location(location)?;
        self.store.presign_get(location, expires_secs)
    }
    pub fn ensure_directory(&self) -> io::Result<()> {
        self.store.ensure_directory()
    }
    pub fn locations(&self) -> io::Result<Vec<String>> {
        self.store.locations()
    }
    pub fn remove(&self, location: &str) -> io::Result<()> {
        validate_location(location)?;
        self.store.remove(location)
    }
}

pub fn asset_path(reference: &MapRef, id: &str) -> String {
    let encode = |s: &str| {
        percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string()
    };
    format!(
        "/api/maps/{}/{}/assets/{}",
        reference.map_id,
        reference.revision,
        encode(id)
    )
}
