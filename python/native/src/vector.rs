//! Map-local geometry planning. Database access and history remain on the calling host.
use atlas_map::{
    authoring::{self, Draft, EditCommand, EditRecord, EditSide, SpaceLayout},
    Id, MapDescriptor, MapFeature,
};
use atlas_spatial::{
    editing::{self, caves, change, clearance, links, marks, town, FeatureQuery, FeatureSource},
    geometry::NativeGeos,
};
use pyo3::{exceptions::PyValueError, prelude::*};
use serde::{de::DeserializeOwned, Serialize};
use std::io;

fn invalid(e: impl std::fmt::Display) -> PyErr {
    PyValueError::new_err(e.to_string())
}
fn parse<T: DeserializeOwned>(raw: &str) -> PyResult<T> {
    serde_json::from_str(raw).map_err(invalid)
}
fn dump(value: &impl Serialize) -> PyResult<String> {
    serde_json::to_string(value).map_err(invalid)
}
struct Source(Py<PyAny>);
impl Source {
    fn call<T: DeserializeOwned>(&self, query: &impl Serialize) -> io::Result<T> {
        let arg = serde_json::to_string(query)?;
        let result = Python::attach(|py| self.0.call1(py, (arg,))?.extract::<String>(py))
            .map_err(io::Error::other)?;
        Ok(serde_json::from_str(&result)?)
    }
}
impl FeatureSource for Source {
    fn all(&self, _: &MapDescriptor, query: FeatureQuery) -> io::Result<Vec<MapFeature>> {
        self.call(&query)
    }
}
struct Names;

/// Existing NameForge profiles, independent of the peoples that speak them.
#[pyfunction]
pub fn naming_profiles() -> Vec<String> {
    use atlas_catalogue::{CatalogueItem, Closed};
    atlas_names::Culture::KEYS
        .iter()
        .map(|c| c.item().id())
        .collect()
}

type NameRow = (
    String,
    String,
    Option<String>,
    Option<String>,
    Vec<(String, f64)>,
);

#[pyfunction]
pub fn culture_names(rows: Vec<NameRow>) -> PyResult<Vec<String>> {
    use atlas_catalogue::Closed;
    use atlas_names::{Culture, Drift, Request, VoiceSpec};
    let profile =
        |id: &str| Culture::from_id(id).ok_or_else(|| invalid(format!("Unknown speech {id}")));
    rows.into_iter()
        .map(|(seed, base, drift, old, partners)| {
            let blend = partners
                .iter()
                .map(|(id, w)| Ok((profile(id)?, *w)))
                .collect::<PyResult<Vec<_>>>()?;
            let drift = drift
                .as_deref()
                .map(|d| match d {
                    "lenition" => Ok(Drift::Lenition),
                    "fortition" => Ok(Drift::Fortition),
                    "raise" => Ok(Drift::VowelRaise),
                    "open" => Ok(Drift::VowelOpen),
                    "palatalize" => Ok(Drift::Palatalize),
                    "apocope" => Ok(Drift::Apocope),
                    _ => Err(invalid(format!("Unknown drift {d}"))),
                })
                .transpose()?;
            let voice = VoiceSpec {
                culture: profile(&base)?,
                drift,
                blend: &blend,
                substrate: old.as_deref().map(profile).transpose()?,
            };
            let request = Request {
                seed: &seed,
                kind: "culture",
                subkind: None,
                term: "",
            };
            atlas_names::Names::atlas()
                .generate_voice(&voice, request)
                .map_err(invalid)
        })
        .collect()
}

impl town::TownNames for Names {
    fn work(&self, culture: Option<&str>, work: &str, seed: &str) -> io::Result<String> {
        atlas_names::work_name(culture, work, seed)
    }
}
fn kernel(map: &MapDescriptor) -> PyResult<NativeGeos> {
    let space = map
        .spaces
        .iter()
        .find(|s| s.id == map.primary_space_id)
        .ok_or_else(|| invalid("No primary space"))?;
    NativeGeos::new(space.precision).map_err(invalid)
}

#[pyfunction]
pub fn plan_edit(
    py: Python<'_>,
    descriptor: &str,
    command: &str,
    query: Py<PyAny>,
    sample: Py<PyAny>,
    external: &str,
) -> PyResult<String> {
    py.detach(|| {
        let source = Source(query);
        let rasters = Source(sample);
        let map: MapDescriptor = parse(descriptor)?;
        let command: EditCommand = parse(command)?;
        let spatial = kernel(&map)?;
        let before = SpaceLayout::of(&map);
        let (map, hexes) = caves::opening(&source, map, &command).map_err(invalid)?;
        let mut targets = editing::targets(&source, &map, &command).map_err(invalid)?;
        targets.extend(parse::<Option<MapFeature>>(external)?);
        let mut draft = authoring::plan(
            &map,
            &command,
            &targets,
            &mut || Id::from_bytes(*uuid::Uuid::new_v4().as_bytes()),
            &spatial,
        )
        .map_err(EditRejectedError::new_err)?;
        town::name(&mut draft, map.reference.map_id, &Names).map_err(invalid)?;
        let scope = change::Scope {
            store: &source,
            map: &map,
            spatial: &spatial,
        };
        let draft = change::complete(&scope, draft).map_err(invalid)?;
        let mut draft = town::complete(&scope, draft).map_err(invalid)?;
        clearance::check(&scope, &draft).map_err(invalid)?;
        links::release(&source, &map, &mut draft).map_err(invalid)?;
        caves::read_walls(
            &source,
            &|points, ground| {
                let layers: Vec<_> = map
                    .layers
                    .iter()
                    .filter(|layer| ground(layer))
                    .map(|l| &l.id)
                    .collect();
                rasters.call(&(points, layers))
            },
            &map,
            &mut draft,
            &spatial,
        )
        .map_err(invalid)?;
        if before.layers.len() != map.layers.len() {
            draft.spaces = Some(SpaceLayout::of(&map));
            draft.after.extend(hexes);
        }
        let original = authoring::editable(&map).map_err(invalid)?;
        dump(&EditRecord {
            label: draft.label,
            before: EditSide {
                features: draft.before,
                layers: draft
                    .layers
                    .as_ref()
                    .map(|_| original.creator_layers.clone()),
                spaces: draft.spaces.as_ref().map(|_| before),
            },
            after: EditSide {
                features: draft.after,
                layers: draft.layers,
                spaces: draft.spaces,
            },
        })
    })
}

#[pyfunction]
pub fn mark_edit(
    py: Python<'_>,
    descriptor: &str,
    record: &str,
    query: Py<PyAny>,
    replay: bool,
) -> PyResult<String> {
    py.detach(|| {
        let source = Source(query);
        let map: MapDescriptor = parse(descriptor)?;
        let change: EditRecord = parse(record)?;
        let draft = Draft {
            label: change.label,
            before: change.before.features,
            after: change.after.features,
            layers: change.after.layers,
            spaces: change.after.spaces,
        };
        if replay {
            let real = authoring::editable(&map).map_err(invalid)?;
            for f in draft.before.iter().chain(&draft.after) {
                if draft.spaces.as_ref().is_none_or(|layout| {
                    layout.layers.iter().any(|l| l.id == f.layer_id)
                        && map.layers.iter().any(|l| l.id == f.layer_id)
                }) && authoring::in_locked_layer(f, real)
                {
                    return Err(EditRejectedError::new_err(
                        "Unlock the feature's layer first",
                    ));
                }
            }
        }
        let remarked = marks::remarked(&source, &map, &draft, &kernel(&map)?).map_err(invalid)?;
        let hexes: Vec<_> = draft
            .after
            .iter()
            .filter(|f| authoring::is_hex_layer(&f.layer_id))
            .map(|f| f.id)
            .collect();
        dump(&(remarked, hexes))
    })
}

#[pyfunction]
pub fn floor_shell(
    py: Python<'_>,
    parent: &str,
    building: &str,
    street: &str,
    reference: &str,
) -> PyResult<String> {
    use atlas_catalogue::Closed;
    use atlas_map::{
        structure::{shell, HexChoice, ShellRequest},
        MapRef,
    };
    use atlas_publication::HexSize;
    py.detach(|| {
        let map: MapDescriptor = parse(parent)?;
        let building: MapFeature = parse(building)?;
        let street: Option<MapFeature> = parse(street)?;
        let reference: MapRef = parse(reference)?;
        let hex: HexSize = serde_json::from_value(serde_json::json!(
            atlas_map::structure::vocabulary().shell.hex_size
        ))
        .map_err(invalid)?;
        let request = ShellRequest {
            parent: &map,
            building: &building,
            street: street.as_ref(),
            asset_id: format!("{}:shell", reference.map_id),
            reference,
            hex: HexChoice {
                label: hex.item().entry.name.into(),
                across_flats: hex.item().across_flats,
                feet: hex.item().feet,
            },
        };
        let space = map
            .spaces
            .iter()
            .find(|s| s.id == building.space_id)
            .ok_or_else(|| invalid("No building space"))?;
        let built = shell(
            &request,
            &NativeGeos::new(space.precision).map_err(invalid)?,
        )
        .map_err(invalid)?;
        dump(&(built.map, built.features))
    })
}
pyo3::create_exception!(atlas_native, EditRejectedError, PyValueError);

/// Compute all variable-width footprints and marked hexes for one coordinate space.
#[pyfunction]
pub fn hex_coverage(py: Python<'_>, grid: &str, features: &str) -> PyResult<String> {
    use atlas_map::{
        hexes::{fill, mark_shape, marks, widened_footprint, HexGrid, MarkSource},
        regions::as_region,
        Bounds,
    };
    use serde_json::json;
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Grid {
        bounds: Bounds,
        origin: [f64; 2],
        across_flats: f64,
        owner: Id,
        precision: f64,
    }
    py.detach(|| {
        let spec: Grid = parse(grid)?;
        spec.bounds.validate().map_err(invalid)?;
        let mut records: Vec<MapFeature> = parse(features)?;
        let spatial = NativeGeos::new(spec.precision).map_err(invalid)?;
        for f in &mut records {
            if let Some(shape) =
                widened_footprint(&f.geometry, f.attributes.get("widths"), &spatial)
                    .map_err(invalid)?
            {
                f.footprint = Some(as_region(shape).map_err(invalid)?);
            }
        }
        let grid = HexGrid::from_across_flats(spec.across_flats, spec.origin).map_err(invalid)?;
        let hexes = grid.covering(spec.bounds);
        let shapes: Vec<_> = records.iter().filter_map(mark_shape).collect();
        let sources: Vec<_> = shapes
            .iter()
            .map(|(geometry, mark)| MarkSource { geometry, mark })
            .collect();
        let coverage = marks(&grid, &hexes, &sources, &spatial).map_err(invalid)?;
        let cells: Vec<_> = hexes
            .into_iter()
            .zip(coverage)
            .map(|(h, m)| {
                json!({
                    "id": h.id(spec.owner), "q": h.q, "r": h.r,
                    "geometry": grid.polygon(h), "marks": m, "fill": fill(&m)
                })
            })
            .collect();
        let footprints: Vec<_> = records.iter().map(|f| &f.footprint).collect();
        dump(&json!({"footprints": footprints, "cells": cells}))
    })
}
