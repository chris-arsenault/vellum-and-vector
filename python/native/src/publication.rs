//! Publication coordinates cross PyO3 once as PostGIS-ready WKB. Remaining
//! fields use the existing map names and types, with no intermediate document.
use atlas_map::{
    regions::as_geometry, Geometry, Id, InspectionSection, MapFeatureCatalog, MapRelation,
    Position, PublicationBatch, RegionGeometry, SampleWindow,
};
use atlas_spatial::native_map_geometry::NativeMapGeometry;
use pyo3::{exceptions::PyValueError, prelude::*, types::PyBytes};
use serde::{Serialize, Serializer};
use serde_json::Value;
use std::{collections::BTreeMap, io};

struct Wkb(Vec<u8>);
impl Serialize for Wkb {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(&self.0)
    }
}

fn outline(shape: &RegionGeometry) -> io::Result<Wkb> {
    NativeMapGeometry.wkb(&as_geometry(shape)).map(Wkb)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Header<'a> {
    generator_version: Option<u8>,
    reference: &'a atlas_map::MapRef,
    world_id: Id,
    name: &'a str,
    primary_space_id: Id,
    profile: &'a str,
    region_scale: &'a atlas_map::RegionScale,
    footprint: Wkb,
    bounds: atlas_map::Bounds,
    spaces: &'a [atlas_map::MapSpace],
    parent: &'a Option<atlas_map::MapRef>,
    state: &'a atlas_map::PublicationState,
    layers: &'a [atlas_map::MapLayer],
    real_scale: Value,
}

pub(super) fn header(map: &atlas_map::MapDescriptor) -> io::Result<Header<'_>> {
    Ok(Header {
        generator_version: map.generator_version,
        reference: &map.reference,
        world_id: map.world_id,
        name: &map.name,
        primary_space_id: map.primary_space_id,
        profile: &map.profile,
        region_scale: &map.region_scale,
        footprint: outline(&map.footprint)?,
        bounds: map.bounds,
        spaces: &map.spaces,
        parent: &map.parent,
        state: &map.state,
        layers: &map.layers,
        real_scale: serde_json::to_value(&map.real_scale)?,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Feature<'a> {
    id: Id,
    space_id: Id,
    entity_id: Option<Id>,
    place_id: Option<Id>,
    layer_id: &'a str,
    name: Option<&'a str>,
    kind: &'a str,
    type_id: &'a str,
    catalog: &'a MapFeatureCatalog,
    geometry: Wkb,
    footprint: Option<Wkb>,
    attributes: &'a BTreeMap<String, Value>,
    relations: &'a [MapRelation],
    causes: &'a [String],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Sample<'a> {
    id: &'a str,
    space_id: Id,
    footprint: Wkb,
    window: &'a SampleWindow,
    cell_span: f64,
    center: Position,
    measure: f64,
    active: bool,
    sections: &'a [InspectionSection],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Rows<'a> {
    features: Vec<Feature<'a>>,
    samples: Vec<Sample<'a>>,
    history: &'a [atlas_map::HistoryEntry],
    entities: &'a [atlas_map::MapEntity],
    columns: &'a [atlas_map::MapColumn],
    assets: &'a [atlas_map::PublishedAsset],
}

pub(super) fn rows(batch: &PublicationBatch) -> io::Result<Rows<'_>> {
    let mut features = Vec::with_capacity(batch.features.len());
    for f in &batch.features {
        features.push(Feature {
            id: f.id,
            space_id: f.space_id,
            entity_id: f.entity_id,
            place_id: f.place_id,
            layer_id: &f.layer_id,
            name: f.name.as_deref(),
            kind: &f.kind,
            type_id: &f.type_id,
            catalog: &f.catalog,
            geometry: Wkb(NativeMapGeometry.wkb(&f.geometry)?),
            footprint: f.footprint.as_ref().map(outline).transpose()?,
            attributes: &f.attributes,
            relations: &f.relations,
            causes: &f.causes,
        });
    }
    let mut samples = Vec::with_capacity(batch.samples.len());
    for s in &batch.samples {
        samples.push(Sample {
            id: &s.id,
            space_id: s.space_id,
            footprint: outline(&s.footprint)?,
            window: &s.window,
            cell_span: s.cell_span,
            center: s.center,
            measure: s.measure,
            active: s.active,
            sections: &s.sections,
        });
    }
    Ok(Rows {
        features,
        samples,
        history: &batch.history,
        entities: &batch.entities,
        columns: &batch.columns,
        assets: &batch.assets,
    })
}

/// Python-authored shapes use the same encoder as native generation.
#[pyfunction]
pub fn geometry_wkb<'py>(
    py: Python<'py>,
    shapes: &Bound<'py, PyAny>,
) -> PyResult<Vec<Bound<'py, PyBytes>>> {
    let values: Vec<Geometry> = pythonize::depythonize(shapes)?;
    let buffers = py
        .detach(|| {
            values
                .iter()
                .map(|g| NativeMapGeometry.wkb(g))
                .collect::<io::Result<Vec<_>>>()
        })
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok(buffers.iter().map(|b| PyBytes::new(py, b)).collect())
}
