//! Explicit reference timing for the Copperhead harness on supplied land outlines.
use atlas_generation_v2::{
    continents::{Continents, LandOrigin, Landmass},
    scale::{Geography, Scale, ScaleContext, WorldFrame},
    structure::{Lithology, Structure, StructureControls},
};
use atlas_map::{Bounds, Geometry, Id};
use atlas_spatial::geometry::NativeGeos;
use serde::Deserialize;
use std::{sync::Arc, time::Instant};

#[derive(Deserialize)]
struct Body {
    id: Id,
    geometry: Geometry,
    origin: LandOrigin,
}
fn land(bodies: Vec<Body>) -> Continents {
    Continents {
        land: bodies
            .into_iter()
            .map(|b| {
                Arc::new(Landmass {
                    id: b.id,
                    geometry: b.geometry,
                    origin: b.origin,
                    pinned: false,
                    reaches: vec![],
                })
            })
            .collect(),
        ..Default::default()
    }
}

#[derive(Deserialize)]
struct Request {
    seed: u64,
    bounds: Bounds,
    geography: Option<Geography>,
    controls: StructureControls,
    scale: Scale,
    world: Vec<Body>,
    child: Vec<Body>,
    region: Bounds,
    sites: Vec<[f64; 2]>,
}

fn main() -> Result<(), String> {
    let req: Request = serde_json::from_reader(std::io::stdin()).map_err(|e| e.to_string())?;
    let frame = WorldFrame {
        bounds: req.bounds,
        geography: req.geography,
    };
    let kernel = NativeGeos::new(0.01)?;
    let topology = land(req.world);
    let local = land(req.child);
    let start = Instant::now();
    let result = Structure::at_scale(&kernel, frame, &topology, req.seed, req.controls, req.scale)?;
    let world = start.elapsed().as_secs_f64();
    let start = Instant::now();
    let context = ScaleContext::of(req.region, req.scale, None, true, None);
    let child = result.region(
        &kernel,
        req.region,
        None,
        &local,
        req.seed,
        req.controls,
        context,
    )?;
    let region = start.elapsed().as_secs_f64();
    let start = Instant::now();
    let field = Lithology::new(&kernel, &result, req.seed, frame)?;
    let mut covered = 0;
    for q in req.sites {
        covered += usize::from(std::hint::black_box(field.at(q)?).is_some());
    }
    let sample = start.elapsed().as_secs_f64();
    println!(
        "{}",
        serde_json::json!({"world":world,"region":region,"sample":sample,"covered":covered,"blocks":result.provinces.len(),"child_blocks":child.provinces.len(),"belts":result.belts.len()})
    );
    Ok(())
}
