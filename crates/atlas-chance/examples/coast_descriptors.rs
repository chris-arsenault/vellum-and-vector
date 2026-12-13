//! Describe shores written by `scripts/coast-teachers.py`, per ruler, as JSON lines.
//!
//! cargo run --release -p atlas-chance --example coast_descriptors -- \
//!     <finest-ruler-m> <coarsest-ruler-m> <shore.json>...
use atlas_chance::profile::{describe, dyadic_rulers, Runs, Shore};
use serde_json::{json, Value};

fn points(v: &Value) -> Vec<Vec<[f64; 2]>> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|line| {
            line.as_array()
                .into_iter()
                .flatten()
                .map(|p| [p[0].as_f64().unwrap_or(0.), p[1].as_f64().unwrap_or(0.)])
                .collect()
        })
        .filter(|l: &Vec<[f64; 2]>| l.len() >= 2)
        .collect()
}

fn runs(r: &Runs) -> Value {
    json!({"perKm": r.per_km, "mouth": r.mouth_m, "depth": r.depth_m, "aspect": r.aspect})
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (finest, coarsest): (f64, f64) = (args[1].parse().unwrap(), args[2].parse().unwrap());
    let rulers = dyadic_rulers(finest, coarsest);
    for path in &args[3..] {
        let shore: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut rings = points(&shore["rings"]);
        rings.extend(points(&shore["reefs"]));
        let s = Shore {
            courses: points(&shore["courses"]),
            rings,
        };
        let started = std::time::Instant::now();
        let d = describe(&s, &rulers);
        let bands: Vec<Value> = d
            .bands
            .iter()
            .map(|b| {
                json!({
                    "ruler": b.ruler_m, "length": b.length_m, "dimension": b.dimension,
                    "persistence": b.persistence, "inlets": runs(&b.inlets),
                    "capes": runs(&b.capes), "nesting": b.nesting, "alignment": b.alignment,
                })
            })
            .collect();
        let b = d.bodies;
        println!(
            "{}",
            json!({
                "profile": shore["profile"], "extent": shore["extent"], "about": shore["about"],
                "seconds": started.elapsed().as_secs_f64(), "bands": bands,
                "bodies": {"count": b.count, "perKm": b.per_km, "logArea": b.log_area,
                    "elongation": b.elongation, "parallel": b.parallel, "offset": b.offset,
                    "clustering": b.clustering},
            })
        );
    }
}
