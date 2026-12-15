//! Temporary private pipe for the Python hosts until generation and catalogues move.
//! The hosted process has no database handle or LAN workspace.
use atlas_gis::{map_files::MapFiles, postgres_maps::PostgresMaps};
use atlas_host::{
    catalogues::CatalogueCall,
    geology::{Action, Workspace},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    env,
    io::{self, Write},
};

#[derive(Deserialize)]
#[serde(tag = "operation", content = "payload", rename_all = "camelCase")]
enum Request {
    Ready,
    Catalogue(CatalogueCall),
    Draft(Action),
}

struct Local {
    db: PostgresMaps,
    workspace: Workspace,
    assets: MapFiles,
    root: Option<std::path::PathBuf>,
}

impl Local {
    fn open() -> io::Result<Self> {
        let database_url = env::var("ATLAS_MAP_DATABASE_URL").map_err(io::Error::other)?;
        let db = PostgresMaps::connect(&database_url)?;
        db.initialize()?;
        let assets = MapFiles::new(env::var("ATLAS_MAP_ASSETS").map_err(io::Error::other)?);
        let root = env::var_os("ATLAS_GENERATION_RESOURCES")
            .map(|p| std::path::PathBuf::from(p).join(".geology"));
        if let Some(dir) = &root {
            std::fs::create_dir_all(dir)?;
        }
        Ok(Self {
            db,
            assets,
            root,
            workspace: Workspace::new(atlas_host::planning::geology),
        })
    }
}

fn answer(line: &str, host: Option<&mut Local>) -> io::Result<Value> {
    let request = serde_json::from_str(line)?;
    match request {
        Request::Ready => Ok(json!(true)),
        Request::Catalogue(call) => call.answer().map_err(io::Error::other),
        Request::Draft(call) => {
            let local = host.ok_or_else(|| io::Error::other("Expected LAN host"))?;
            let root = local
                .root
                .as_ref()
                .ok_or_else(|| io::Error::other("Generation is not configured on this server"))?;
            local
                .workspace
                .execute(call, &mut local.db, &local.assets, root)
        }
    }
}

fn main() -> io::Result<()> {
    let mut host = (env::args().nth(1).as_deref() == Some("lan"))
        .then(Local::open)
        .transpose()?;
    loop {
        let mut line = String::new();
        if io::stdin().read_line(&mut line)? == 0 {
            break;
        }
        let reply = match answer(&line, host.as_mut()) {
            Ok(value) => json!({"result":value}),
            Err(error) => json!({"error":error.to_string()}),
        };
        let mut out = io::stdout().lock();
        serde_json::to_writer(&mut out, &reply)?;
        writeln!(out)?;
        out.flush()?;
    }
    Ok(())
}
