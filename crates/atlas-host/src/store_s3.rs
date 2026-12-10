//! S3-backed published asset storage (`AssetStore`) with range-reading `Read + Seek` for
//! server-side `MapRasters`, plus verified TLS connectors for AWS RDS PostgreSQL.
#![cfg(not(target_arch = "wasm32"))]

use atlas_gis::map_files::{validate_location, AssetStore, ReadSeek};
use aws_sdk_s3::{presigning::PresigningConfig, primitives::ByteStream, Client as S3Client};
use std::{
    collections::BTreeMap,
    io::{self, Read, Seek, SeekFrom},
    sync::{Arc, RwLock},
    time::Duration,
};
use tokio::runtime::Handle;

/// Embedded AWS RDS global CA bundle for verified TLS connections to shared RDS PostgreSQL.
const RDS_CA_BUNDLE: &[u8] = include_bytes!("../certs/rds-global-bundle.pem");

/// Size of each read-ahead block fetched by [`BufferedRangeReader`] over S3 `GetObject(Range)`.
const RANGE_BLOCK_SIZE: u64 = 64 * 1024;

/// Build a `rustls` TLS connector trusting the AWS RDS global CA bundle.
pub fn rds_tls_connector() -> io::Result<tokio_postgres_rustls::MakeRustlsConnect> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut root_store = rustls::RootCertStore::empty();
    let mut cursor = RDS_CA_BUNDLE;
    let certs: Vec<_> = rustls_pemfile::certs(&mut cursor)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| io::Error::other(format!("Invalid RDS CA bundle: {e}")))?;
    for cert in certs {
        root_store
            .add(cert)
            .map_err(|e| io::Error::other(format!("Failed to load RDS CA cert: {e}")))?;
    }
    let config = rustls::ClientConfig::builder()
        .with_root_certificates(root_store)
        .with_no_client_auth();
    Ok(tokio_postgres_rustls::MakeRustlsConnect::new(config))
}

/// Published GIS asset store backed by a private S3 bucket prefix (`assets/`).
///
/// IAM permissions for the API Lambda are scoped strictly to this prefix, keeping private
/// V2 generation packs (`generation/`) isolated from published map reads.
#[derive(Clone)]
pub struct S3AssetStore {
    client: S3Client,
    bucket: String,
    prefix: String,
    runtime: Handle,
}

impl S3AssetStore {
    pub fn new(client: S3Client, bucket: String, prefix: String, runtime: Handle) -> Self {
        Self {
            client,
            bucket,
            prefix: prefix.trim_matches('/').to_owned(),
            runtime,
        }
    }

    fn key(&self, location: &str) -> io::Result<String> {
        validate_location(location)?;
        if self.prefix.is_empty() {
            Ok(location.to_owned())
        } else {
            Ok(format!("{}/{location}", self.prefix))
        }
    }

    fn block_on<F, T>(&self, fut: F) -> io::Result<T>
    where
        F: std::future::Future<Output = io::Result<T>>,
    {
        self.runtime.block_on(fut)
    }
}

impl AssetStore for S3AssetStore {
    fn read(&self, location: &str) -> io::Result<Vec<u8>> {
        let key = self.key(location)?;
        self.block_on(async {
            let out = self
                .client
                .get_object()
                .bucket(&self.bucket)
                .key(&key)
                .send()
                .await
                .map_err(|e| io::Error::other(format!("S3 get_object {key}: {e}")))?;
            let data = out
                .body
                .collect()
                .await
                .map_err(|e| io::Error::other(format!("S3 read body {key}: {e}")))?;
            Ok(data.into_bytes().to_vec())
        })
    }

    fn read_range(&self, location: &str, start: u64, end_inclusive: u64) -> io::Result<Vec<u8>> {
        if end_inclusive < start {
            return Ok(Vec::new());
        }
        let key = self.key(location)?;
        let range = format!("bytes={start}-{end_inclusive}");
        self.block_on(async {
            let out = self
                .client
                .get_object()
                .bucket(&self.bucket)
                .key(&key)
                .range(range)
                .send()
                .await
                .map_err(|e| io::Error::other(format!("S3 range read {key}: {e}")))?;
            let data = out
                .body
                .collect()
                .await
                .map_err(|e| io::Error::other(format!("S3 range body {key}: {e}")))?;
            Ok(data.into_bytes().to_vec())
        })
    }

    fn byte_length(&self, location: &str) -> io::Result<u64> {
        let key = self.key(location)?;
        self.block_on(async {
            let out = self
                .client
                .head_object()
                .bucket(&self.bucket)
                .key(&key)
                .send()
                .await
                .map_err(|e| io::Error::other(format!("S3 head_object {key}: {e}")))?;
            let len = out.content_length().unwrap_or(0);
            u64::try_from(len).map_err(|_| io::Error::other("Negative S3 object length"))
        })
    }

    fn open_reader(&self, location: &str) -> io::Result<Box<dyn ReadSeek>> {
        let size = self.byte_length(location)?;
        Ok(Box::new(BufferedRangeReader::new(
            Arc::new(self.clone()),
            location.to_owned(),
            size,
        )))
    }

    fn write(&self, location: &str, bytes: &[u8]) -> io::Result<()> {
        let key = self.key(location)?;
        let content_type = media_type_for(location);
        let payload = bytes.to_vec();
        self.block_on(async {
            self.client
                .put_object()
                .bucket(&self.bucket)
                .key(&key)
                .content_type(content_type)
                .body(ByteStream::from(payload))
                .send()
                .await
                .map_err(|e| io::Error::other(format!("S3 put_object {key}: {e}")))?;
            Ok(())
        })
    }

    fn locations(&self) -> io::Result<Vec<String>> {
        let prefix = if self.prefix.is_empty() {
            String::new()
        } else {
            format!("{}/", self.prefix)
        };
        self.block_on(async {
            let mut out = Vec::new();
            let mut token: Option<String> = None;
            loop {
                let mut req = self
                    .client
                    .list_objects_v2()
                    .bucket(&self.bucket)
                    .prefix(&prefix);
                if let Some(t) = token.take() {
                    req = req.continuation_token(t);
                }
                let page = req
                    .send()
                    .await
                    .map_err(|e| io::Error::other(format!("S3 list_objects_v2: {e}")))?;
                for obj in page.contents() {
                    if let Some(key) = obj.key() {
                        let name = key.strip_prefix(&prefix).unwrap_or(key);
                        if !name.is_empty() && !name.contains('/') {
                            out.push(name.to_owned());
                        }
                    }
                }
                if page.is_truncated() == Some(true) {
                    token = page.next_continuation_token().map(str::to_owned);
                } else {
                    break;
                }
            }
            Ok(out)
        })
    }

    fn remove(&self, location: &str) -> io::Result<()> {
        let key = self.key(location)?;
        self.block_on(async {
            self.client
                .delete_object()
                .bucket(&self.bucket)
                .key(&key)
                .send()
                .await
                .map_err(|e| io::Error::other(format!("S3 delete_object {key}: {e}")))?;
            Ok(())
        })
    }

    fn presign_get(&self, location: &str, expires_secs: u64) -> io::Result<Option<String>> {
        let key = self.key(location)?;
        let config = PresigningConfig::expires_in(Duration::from_secs(expires_secs))
            .map_err(|e| io::Error::other(format!("Presigning config: {e}")))?;
        self.block_on(async {
            let presigned = self
                .client
                .get_object()
                .bucket(&self.bucket)
                .key(&key)
                .presigned(config)
                .await
                .map_err(|e| io::Error::other(format!("S3 presign {key}: {e}")))?;
            Ok(Some(presigned.uri().to_owned()))
        })
    }
}

fn media_type_for(location: &str) -> &'static str {
    if location.ends_with(".tiff") || location.ends_with(".tif") {
        "image/tiff"
    } else if location.ends_with(".geojson") {
        "application/geo+json"
    } else {
        "application/octet-stream"
    }
}

/// Seekable, block-cached byte-range reader over any [`AssetStore`].
///
/// Backed by 64 KiB read-ahead blocks so `tiff::Decoder` reads only the GeoTIFF header,
/// IFD, and the tile(s) intersecting queried coordinates rather than downloading the full raster.
pub struct BufferedRangeReader {
    store: Arc<dyn AssetStore>,
    location: String,
    size: u64,
    pos: u64,
    blocks: BTreeMap<u64, Vec<u8>>,
}

impl BufferedRangeReader {
    pub fn new(store: Arc<dyn AssetStore>, location: String, size: u64) -> Self {
        Self {
            store,
            location,
            size,
            pos: 0,
            blocks: BTreeMap::new(),
        }
    }

    fn load_block(&mut self, block_index: u64) -> io::Result<&[u8]> {
        if !self.blocks.contains_key(&block_index) {
            let start = block_index.saturating_mul(RANGE_BLOCK_SIZE);
            let end = (start + RANGE_BLOCK_SIZE - 1).min(self.size.saturating_sub(1));
            let bytes = self.store.read_range(&self.location, start, end)?;
            self.blocks.insert(block_index, bytes);
        }
        Ok(self.blocks[&block_index].as_slice())
    }
}

impl Read for BufferedRangeReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || self.pos >= self.size {
            return Ok(0);
        }
        let block_index = self.pos / RANGE_BLOCK_SIZE;
        let offset = (self.pos % RANGE_BLOCK_SIZE) as usize;
        let block = self.load_block(block_index)?;
        if offset >= block.len() {
            return Ok(0);
        }
        let avail = &block[offset..];
        let n = avail.len().min(buf.len());
        buf[..n].copy_from_slice(&avail[..n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for BufferedRangeReader {
    fn seek(&mut self, style: SeekFrom) -> io::Result<u64> {
        let next = match style {
            SeekFrom::Start(offset) => i128::from(offset),
            SeekFrom::End(delta) => i128::from(self.size) + i128::from(delta),
            SeekFrom::Current(delta) => i128::from(self.pos) + i128::from(delta),
        };
        if next < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Seek before start of asset",
            ));
        }
        self.pos = u64::try_from(next).map_err(io::Error::other)?;
        Ok(self.pos)
    }
}

/// In-memory [`AssetStore`] with range-read counters for fast unit and integration tests.
#[derive(Default)]
pub struct MemoryAssetStore {
    files: RwLock<BTreeMap<String, Vec<u8>>>,
    range_bytes: RwLock<u64>,
    presign_base: Option<String>,
}

impl MemoryAssetStore {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn with_presign_base(base: impl Into<String>) -> Arc<Self> {
        Arc::new(Self {
            presign_base: Some(base.into()),
            ..Self::default()
        })
    }

    pub fn range_bytes_read(&self) -> u64 {
        *self.range_bytes.read().unwrap()
    }
}

impl AssetStore for MemoryAssetStore {
    fn read(&self, location: &str) -> io::Result<Vec<u8>> {
        self.files
            .read()
            .unwrap()
            .get(location)
            .cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("Missing {location}")))
    }

    fn read_range(&self, location: &str, start: u64, end_inclusive: u64) -> io::Result<Vec<u8>> {
        let bytes = self.read(location)?;
        if end_inclusive < start || start >= bytes.len() as u64 {
            return Ok(Vec::new());
        }
        let s = start as usize;
        let e = (end_inclusive as usize).min(bytes.len() - 1);
        let slice = bytes[s..=e].to_vec();
        *self.range_bytes.write().unwrap() += slice.len() as u64;
        Ok(slice)
    }

    fn byte_length(&self, location: &str) -> io::Result<u64> {
        Ok(self.read(location)?.len() as u64)
    }

    fn open_reader(&self, location: &str) -> io::Result<Box<dyn ReadSeek>> {
        let size = self.byte_length(location)?;
        // Wrap a lightweight view referencing the same stored bytes.
        let snapshot = self.read(location)?;
        let backing = Arc::new(Self {
            files: RwLock::new(BTreeMap::from([(location.to_owned(), snapshot)])),
            range_bytes: RwLock::new(0),
            presign_base: None,
        });
        Ok(Box::new(BufferedRangeReader::new(
            backing,
            location.to_owned(),
            size,
        )))
    }

    fn write(&self, location: &str, bytes: &[u8]) -> io::Result<()> {
        self.files
            .write()
            .unwrap()
            .insert(location.to_owned(), bytes.to_vec());
        Ok(())
    }

    fn locations(&self) -> io::Result<Vec<String>> {
        Ok(self.files.read().unwrap().keys().cloned().collect())
    }

    fn remove(&self, location: &str) -> io::Result<()> {
        self.files.write().unwrap().remove(location);
        Ok(())
    }

    fn presign_get(&self, location: &str, _expires_secs: u64) -> io::Result<Option<String>> {
        Ok(self
            .presign_base
            .as_ref()
            .map(|base| format!("{base}/{location}?signed=1")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_gis::map_files::MapFiles;
    use atlas_gis::raster_values::Raster;
    use atlas_map::Bounds;
    use atlas_publication::geotiff::Seam;
    use atlas_publication::heightmap::encode_with;
    use atlas_publication::raster::RasterGrid;

    #[test]
    fn buffered_range_reader_samples_tiled_geotiff_without_reading_entire_file() {
        // 512 x 512 tiled GeoTIFF (~1+ MB uncompressed, > 64 KiB compressed)
        let width = 512u32;
        let height = 512u32;
        let grid = RasterGrid {
            width,
            height,
            bounds: Bounds(0.0, 0.0, 5120.0, 5120.0),
        };
        let heights: Vec<f32> = (0..(width * height) as usize)
            .map(|i| ((i % width as usize) as f32 * 3.0) + ((i / width as usize) as f32 * 5.0))
            .collect();
        let encoded = encode_with(grid, &heights, None, Seam::Open).unwrap();
        let total_size = encoded.bytes.len() as u64;

        let store = MemoryAssetStore::new();
        let files = MapFiles::from_store(store.clone());
        files.write("terrain.tiff", &encoded.bytes).unwrap();

        let reader = BufferedRangeReader::new(store.clone(), "terrain.tiff".into(), total_size);
        let mut raster = Raster::new(reader).unwrap();
        let sample = raster.sample(1, (10, 20)).unwrap();
        assert!((sample - (10.0 * 3.0 + 20.0 * 5.0)).abs() < 1e-2);
        assert!(
            store.range_bytes_read() < total_size,
            "Expected partial range reads ({} < {total_size})",
            store.range_bytes_read()
        );
    }

    #[test]
    fn rds_ca_bundle_parses_cleanly_into_rustls_root_store() {
        assert!(rds_tls_connector().is_ok());
    }
}
