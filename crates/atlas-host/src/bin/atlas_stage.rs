//! One private stage call. Python has claimed this attempt and selected a checkpoint.
use atlas_gis::{map_files::MapFiles, postgres_maps::PostgresMaps};
use atlas_host::{
    hosted_jobs::ClaimedStage,
    store_fs::FsByteStore,
    store_s3::{rds_tls_connector, S3AssetStore, S3ByteStore},
};
use std::{env, io, sync::Arc};

fn required(key: &str) -> io::Result<String> {
    env::var(key).map_err(|_| io::Error::other(format!("Missing {key}")))
}

fn main() -> io::Result<()> {
    let mut request = String::new();
    io::stdin().read_line(&mut request)?;
    let stage: ClaimedStage = serde_json::from_str(&request)?;
    if env::args().nth(1).as_deref() == Some("local") {
        let mut db = PostgresMaps::connect(&required("ATLAS_MAP_DATABASE_URL")?)?;
        let files = MapFiles::new(required("ATLAS_MAP_ASSETS")?);
        let store = Arc::new(FsByteStore::new(required("ATLAS_PACK_ROOT")?));
        return stage.run(&mut db, &files, store);
    }
    let _ = rustls::crypto::ring::default_provider().install_default();
    let rt = tokio::runtime::Runtime::new()?;
    let config = rt.block_on(aws_config::load_defaults(
        aws_config::BehaviorVersion::latest(),
    ));
    let client = aws_sdk_s3::Client::new(&config);
    let bucket = required("STORAGE_BUCKET")?;
    let files = MapFiles::from_store(Arc::new(S3AssetStore::new(
        client.clone(),
        bucket.clone(),
        required("ASSETS_PREFIX")?,
        rt.handle().clone(),
    )));
    let store = Arc::new(S3ByteStore::new(
        client,
        bucket,
        required("GENERATION_PREFIX")?,
        rt.handle().clone(),
    ));
    let mut cfg = postgres::Config::new();
    cfg.host(&required("DB_HOST")?)
        .port(required("DB_PORT")?.parse().map_err(io::Error::other)?)
        .user(&required("DB_USERNAME")?)
        .password(required("DB_PASSWORD")?)
        .dbname(&required("DB_NAME")?)
        .ssl_mode(postgres::config::SslMode::Require);
    let mut db = PostgresMaps::connect_config(cfg, rds_tls_connector()?)?;
    stage.run(&mut db, &files, store)
}
