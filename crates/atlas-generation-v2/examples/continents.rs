//! Explicit science harness reference. Only time the isolated V2 process.
use atlas_generation_v2::{
    continents::{CoastControls, Continents},
    past::GreatCold,
    scale::{Geography, Scale, WorldFrame},
};
use atlas_map::Bounds;
use atlas_spatial::geometry::NativeGeos;
use serde::Deserialize;
use std::time::Instant;

#[derive(Deserialize)]
struct Request {
    seed: u64,
    bounds: Bounds,
    geography: Option<Geography>,
    controls: CoastControls,
    scale: Scale,
}

fn main() -> Result<(), String> {
    let req: Request = serde_json::from_reader(std::io::stdin()).map_err(|e| e.to_string())?;
    let world = WorldFrame {
        bounds: req.bounds,
        geography: req.geography,
    };
    let kernel = NativeGeos::new(0.01)?;
    let start = Instant::now();
    let result = Continents::at_scale(
        &kernel,
        world,
        req.seed,
        &req.controls,
        &[],
        req.scale,
        &GreatCold::default(),
    )?;
    let elapsed = start.elapsed().as_secs_f64();
    let geometries: Vec<_> = result.land.iter().map(|m| &m.geometry).collect();
    println!(
        "{}",
        serde_json::json!({"seconds": elapsed, "land": geometries})
    );
    Ok(())
}
