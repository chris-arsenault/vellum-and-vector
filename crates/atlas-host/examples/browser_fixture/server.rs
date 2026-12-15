//! Isolated loopback server for supplied maps. Playwright runs one scenario at a time.
use atlas_gis::{
    map_files::MapFiles,
    map_protocol::{EditingCall, LibraryCall, NavigationCall, ReadCall},
    map_store::{codec, MapStore},
};
use atlas_host::map_http::decode_request as decode;
use atlas_host::{
    authored_maps, authored_terrain,
    context_inventory::{selected_maps, Call, Inventory, Target},
    map_http, town_names,
};
use atlas_map::MapRef;
use serde_json::{json, Value};
use std::{fs, io, path::Path};
use tiny_http::{Header, Request, Response, ResponseBox, Server};

pub fn serve(root: &Path) -> io::Result<()> {
    let mut args = std::env::args().skip(1);
    let port: u16 = args
        .next()
        .expect("port")
        .parse()
        .map_err(io::Error::other)?;
    let dist = args.next().expect("frontend directory");
    let server = Server::http(("127.0.0.1", port)).map_err(io::Error::other)?;
    let mut fixture = super::build(root)?;
    for mut req in server.incoming_requests() {
        if req.url() == "/fixture/reset" && req.method() == &tiny_http::Method::Post {
            drop(fixture);
            fs::remove_file(root.join("maps.sqlite"))?;
            fs::remove_dir_all(root.join("map-assets"))?;
            fs::create_dir(root.join("map-assets"))?;
            fixture = super::build(root)?;
        }
        let response = handle(&mut req, Path::new(&dist), &mut fixture).unwrap_or_else(|e| {
            Response::from_string(json!({"message":e.to_string()}).to_string())
                .with_status_code(400)
                .boxed()
        });
        let _ = req.respond(response);
    }
    Ok(())
}
fn handle(
    req: &mut Request,
    dist: &Path,
    (maps, files, refs): &mut (MapStore, MapFiles, Value),
) -> io::Result<ResponseBox> {
    let path = req.url().split('?').next().unwrap().to_owned();
    if path.starts_with("/fixture/") {
        return Ok(Response::from_string(refs.to_string()).boxed());
    }
    if !path.starts_with("/api/") {
        return map_http::static_files::serve(dist, &path);
    }
    if let ["", "api", "maps", id, revision, "assets", asset] =
        path.split('/').collect::<Vec<_>>().as_slice()
    {
        let r = MapRef {
            map_id: id.parse().map_err(io::Error::other)?,
            revision: revision.parse().map_err(io::Error::other)?,
        };
        let asset = percent_encoding::percent_decode_str(asset)
            .decode_utf8()
            .map_err(io::Error::other)?;
        return map_http::assets::serve(req, maps.access(), files, &r, &asset);
    }
    let bytes = match path.as_str() {
        "/api/maps/read" => decode::<ReadCall>(req)?.execute(maps.access(), files)?,
        "/api/maps/library" => {
            decode::<LibraryCall>(req)?.execute(maps.access(), chrono::Utc::now().to_rfc3339())?
        }
        "/api/maps/navigation" => futures::executor::block_on(
            decode::<NavigationCall>(req)?.execute(maps.access(), files),
        )?,
        "/api/maps/editing" => {
            let value: Value = decode(req)?;
            if let Some(call) =
                atlas_host::structure_maps::StructureCall::parse_value(value.clone())
            {
                codec::encode(&call.execute(maps, files)?)?
            } else if let Some(call) = authored_maps::AuthoredCall::parse_value(value.clone()) {
                codec::encode(&call.execute(maps, files, authored_terrain::history())?)?
            } else {
                authored_maps::edit(
                    serde_json::from_value::<EditingCall>(value)?,
                    maps.edits(),
                    files,
                    &town_names::AtlasNames,
                    authored_terrain::history(),
                )?
            }
        }
        "/api/catalogues" => codec::encode(
            &decode::<atlas_host::catalogues::CatalogueCall>(req)?
                .answer()
                .map_err(io::Error::other)?,
        )?,
        "/api/contexts" => match decode::<Call>(req)? {
            Call::Maps => codec::encode(&maps.map_index()?)?,
            call => {
                if let Call::Delete(Target::Map { id, descendants }) = call {
                    for id in selected_maps(&maps.inventory()?, id, descendants) {
                        maps.delete_map(id)?;
                    }
                }
                codec::encode(&Inventory {
                    maps: maps.inventory()?,
                    orphans: vec![],
                    cleanup: vec![],
                    problems: vec![],
                })?
            }
        },
        _ => return Ok(Response::empty(404).boxed()),
    };
    Ok(Response::from_data(bytes)
        .with_header(Header::from_bytes("Content-Type", "application/cbor").unwrap())
        .boxed())
}
