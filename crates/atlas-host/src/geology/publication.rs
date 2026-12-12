use super::{error, Draft};
use crate::authored_maps::{
    catalogue_of, descriptor, publish_terrain, vocabulary, AuthoredProfile, NewMapRequest,
};
use atlas_catalogue::Closed;
use atlas_generation_v2::{
    geology::{Geology, LocalScale, Settings},
    processes::ProcessId,
    spatial::{at, Sample},
    summits::SummitWorkspace,
};
use atlas_gis::{map_files::MapFiles, map_store::MapAccess};
use atlas_map::{
    spatial::SpatialKernel, Bounds, Geometry, Id, LayerCatalog, LayerSource, MapDescriptor,
    MapFeature, MapFeatureCatalog, MapLayer, MapRef, Position, PublicationBatch, PublishedAsset,
    VectorSource,
};
use atlas_publication::{
    catalogue::{FeatureKindFacts, FeatureTypes, Layer},
    geotiff::{wrapping_grid, Seam},
    layers::LayerId,
    raster::RasterGrid,
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, io};

/// The catalogue of one published vector layer: the vocabulary's types and any its features
/// add, each counted, and whether the layer shows when the map opens. Viewers list, draw and
/// pick only the types a map says it holds.
fn layer_catalog(
    layer: &Layer,
    features: &[&MapFeature],
    vocab: &BTreeMap<String, Layer>,
    types: &FeatureTypes<'_>,
) -> LayerCatalog {
    let mut catalog = catalogue_of(layer, vocab);
    for f in features {
        if !catalog.feature_types.iter().any(|t| t.id == f.type_id) {
            catalog.feature_types.push(types.describe(
                &layer.id,
                &f.kind,
                &f.attributes.clone().into_iter().collect(),
            ));
        }
    }
    for kind in &mut catalog.feature_types {
        kind.count = features.iter().filter(|f| f.type_id == kind.id).count() as u32;
    }
    // Types stand in the catalogue's order within their layer, so groups read as declared.
    catalog
        .feature_types
        .sort_by_key(|t| FeatureKindFacts::of(&layer.id, &t.kind).map_or(usize::MAX, |k| k.rank));
    if let Some(style) = &mut catalog.default_style {
        // Generated physical and magical structure shows; the ocean and landmass areas and
        // the living layers wait to be switched on.
        style.visible = matches!(
            layer.id.as_str(),
            "landmasses"
                | "geology"
                | "magic"
                | "rivers"
                | "lakes"
                | "ice"
                | "settlements"
                | "roads"
                | "buildings"
        );
        if layer.id == "landmasses" {
            for t in catalog
                .feature_types
                .iter()
                .filter(|t| t.kind == "landmass")
            {
                style.types.insert(
                    t.id.clone(),
                    atlas_map::MapFeatureTypeStyle {
                        footprints: None,
                        visible: Some(false),
                        labels: None,
                        color: None,
                        opacity: None,
                    },
                );
            }
        }
    }
    catalog
}
#[derive(Default)]
pub(super) struct Scratch {
    pub heights: Vec<f32>,
    pub points: Vec<Position>,
    summits: SummitWorkspace,
}
pub(super) fn tolerance(settings: &Settings, fidelity: f64, continental: f64) -> f64 {
    if settings.local.is_some() {
        (fidelity * 0.05).min(0.15)
    } else {
        continental
    }
}
/// Whether the published map repeats east–west: only a whole cylindrical world does, not
/// a region or a local map cut from one. `child` is whether the map refines a parent map.
pub(super) fn seam(settings: &Settings, child: bool) -> Seam {
    if settings.local.is_none()
        && !child
        && !settings.instructions.adopted_region
        && settings.geography.is_some_and(|g| g.cylindrical)
    {
        Seam::Wraps
    } else {
        Seam::Open
    }
}
/// The seam of a published map's rasters, from whether its space repeats east–west.
fn published_seam(map: &MapDescriptor) -> Seam {
    if map.spaces[0].periodic_width.is_some() {
        Seam::Wraps
    } else {
        Seam::Open
    }
}
/// The published raster grid; `child` is whether the map refines a parent map.
pub(super) fn output_grid(bounds: Bounds, settings: &Settings, child: bool) -> RasterGrid {
    if settings.geography.is_none() {
        return grid(bounds, 512);
    }
    let measures = settings.scale.measures(bounds, settings.local);
    let [base_w, base_h] = measures.dimensions();
    // Upscale uniform GeoTIFF rasters by the configured adaptive multiplier up to the
    // 3,400 px long-side cap so Draft 8x/16x and Standard 8x display their adaptive detail
    // while keeping browser/WASM float32 rasters bounded.
    let max_long = 3_400_u32;
    let allowed = (max_long / base_w.max(base_h).max(1)).max(1);
    // Street and Ground already set `measures.adaptive == 1`, while City carries its
    // configured adaptive multiplier so cliffs, canyons, and spires publish sharply.
    let upscale = u32::from(measures.adaptive).min(allowed).max(1);
    let (width, height) = (base_w * upscale, base_h * upscale);
    match seam(settings, child) {
        Seam::Wraps => wrapping_grid(bounds, width),
        Seam::Open => RasterGrid {
            bounds,
            width,
            height,
        },
    }
}
pub fn grid(bounds: Bounds, long_side: u32) -> RasterGrid {
    let w = bounds.2 - bounds.0;
    let h = bounds.3 - bounds.1;
    let pixels = |v: f64| (f64::from(long_side) * v / w.max(h)).round().max(1.) as u32;
    RasterGrid {
        bounds,
        width: pixels(w),
        height: pixels(h),
    }
}
pub(super) fn coverage(
    footprint: Option<&atlas_map::RegionGeometry>,
    grid: RasterGrid,
    k: &dyn SpatialKernel,
    points: &mut Vec<Position>,
) -> io::Result<Option<Vec<bool>>> {
    footprint
        .map(|f| -> io::Result<Vec<bool>> {
            points.clear();
            points.extend((0..grid.count()?).map(|i| {
                Position::XY(at(
                    grid.bounds,
                    (i % grid.width as usize) as f64 / f64::from(grid.width)
                        + 0.5 / f64::from(grid.width),
                    1. - ((i / grid.width as usize) as f64 + 0.5) / f64::from(grid.height),
                ))
            }));
            k.covers_points(&atlas_map::regions::as_geometry(f), points)
                .map_err(error)
        })
        .transpose()
}
fn form_facts(
    f: &atlas_generation_v2::landforms::Form,
    surface: &atlas_generation_v2::surface::Surface,
    fidelity: f64,
) -> Result<Value, String> {
    use atlas_generation_v2::landforms::Framework;
    use atlas_generation_v2::landforms::Shape;
    let mut facts = json!({"intendedReliefMetres":f.height,"widthMetres":f.width});
    if let Some(profile) = &f.framework {
        facts["profile"] = match profile {
            Framework::Crests { stations } => json!({"crestSegments":stations.len()}),
            Framework::Platform {
                shoulder,
                fill_metres,
                ..
            } => {
                json!({"shoulderMetres":shoulder,"floorFillMetres":if f.kind==Shape::Basin {Some(fill_metres)}else{None}})
            }
            Framework::Impact {
                complex,
                fill,
                preservation,
            } => json!({"complex":complex,"fillFraction":fill,"rimPreservation":preservation}),
            Framework::Edifice {
                summit,
                apron_bearing,
                last_eruption_years,
            } => {
                facts["lastEruptionYears"] = json!(last_eruption_years.round());
                facts["volcanicState"] = json!(atlas_generation_v2::landforms::volcanic_state(
                    *last_eruption_years
                ));
                json!({"summitRadiusFraction":summit,"apronBearing":apron_bearing})
            }
            Framework::Axis { system, .. } => json!({"system":system}),
            Framework::Sculpted {
                polarity,
                wall,
                flat,
                steps,
                tilt,
                stations,
            } => json!({
                "polarity": polarity,
                "wallSteepness": wall,
                "flatFraction": flat,
                "strataSteps": steps,
                "tilt": tilt,
                "crestSegments": stations.len()
            }),
        };
    }
    if matches!(f.kind, Shape::Outcrop | Shape::Ledge) {
        if let Some(height) = surface.sample(f.center, fidelity)? {
            facts["surfaceHeightMetres"] = json!(height);
        }
    }
    Ok(facts)
}
fn land_facts(m: &atlas_generation_v2::continents::Landmass) -> Value {
    use atlas_generation_v2::continents::LandOrigin;
    match &m.origin {
        LandOrigin::Continental => json!({"origin":"continental","shelfGroup":m.id}),
        LandOrigin::Rifted { half_opening, .. } => {
            json!({"origin":"rifted","shelfGroup":m.id,"openingMetres":2.*half_opening})
        }
        LandOrigin::ShelfChain { mainland } => {
            json!({"origin":"shelf-chain","shelfGroup":mainland})
        }
        LandOrigin::OceanicIsland { radius, .. } => {
            json!({"origin":"oceanic-island","edificeRadiusMetres":radius})
        }
    }
}
/// A shape as the map shows it: whole where the map's footprint holds it, else cut to it.
fn published_shape(
    shape: &Geometry,
    mask: &dyn atlas_map::spatial::AreaMask,
) -> Result<Option<Geometry>, String> {
    if mask.covers(shape)? {
        return Ok(Some(shape.clone()));
    }
    let Some(geometry) = mask.intersection(shape)? else {
        return Ok(None);
    };
    let geometry = match shape {
        Geometry::Polygon { .. } | Geometry::MultiPolygon { .. } => {
            let Some(g) = atlas_map::regions::polygon(geometry) else {
                return Ok(None);
            };
            g
        }
        _ => geometry,
    };
    Ok(Some(geometry))
}
struct Records {
    features: Vec<MapFeature>,
    amendments: Vec<atlas_generation_v2::stage::Revision<Vec<Id>>>,
}
fn records(
    draft: &Draft,
    k: &dyn SpatialKernel,
    map: &MapDescriptor,
    summits: &atlas_generation_v2::summits::Summits,
    surface: &atlas_generation_v2::surface::Surface,
    fidelity: f64,
) -> Result<Records, String> {
    let g = &draft.geology;
    let instructions = &draft.settings.instructions;
    let names: BTreeMap<_, _> = instructions
        .inherited
        .iter()
        .chain(&instructions.declarations)
        .filter(|d| {
            !matches!(
                d.placement,
                atlas_generation_v2::intent::Placement::Existing { .. }
            )
        })
        .map(|d| (d.id, &d.name))
        .collect();
    let vocab = vocabulary(match map.profile.as_str() {
        "region" => AuthoredProfile::Region,
        "local" => AuthoredProfile::City,
        _ => AuthoredProfile::World,
    });
    let types = FeatureTypes {
        layers: &vocab,
        magic: &[],
    };
    let mask = atlas_map::regions::as_geometry(&map.footprint);
    let footprint = k.prepare_area(&mask)?;
    let coords = g.terrain()?.coordinates();
    let mut rows = vec![];
    // Every published feature has its own identity; a second one under the same identity
    // is a defect in the product that made it, named here rather than by the database.
    let mut published = BTreeMap::<Id, String>::new();
    let mut publish = |id: Id,
                       layer: &str,
                       kind: &str,
                       shape: &Geometry,
                       owner: &str,
                       attributes: Value|
     -> Result<(), String> {
        if let Some(earlier) = published.insert(id, format!("{owner} {layer}/{kind}")) {
            return Err(format!(
                "Feature {id} is published twice: by {earlier} and by {owner} {layer}/{kind}"
            ));
        }
        let working = if let Some(width) = coords.width() {
            if map.spaces[0].periodic_width.is_some() {
                atlas_publication::features::chart::Chart {
                    domain: &mask,
                    bounds: map.bounds,
                    cylindrical: true,
                }
                .geometry(shape, k)?
            } else {
                atlas_publication::features::chart::working(shape, map.bounds, Some(width), k)?
            }
        } else {
            shape.clone()
        };
        let Some(geometry) = published_shape(&working, footprint.as_ref())? else {
            return Ok(());
        };
        // Every kind a generated map shows is one the catalogue places and labels.
        if !FeatureKindFacts::of(layer, kind).is_some_and(|k| !k.historical) {
            return Err(format!(
                "{owner} publishes {layer}/{kind}, which the catalogue does not hold"
            ));
        }
        let mut attributes = attributes.as_object().cloned().unwrap_or_default();
        let ty = types.describe(layer, kind, &attributes);
        let name = names
            .get(&id)
            .map(|s| s.as_str())
            .or_else(|| {
                attributes
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
            })
            .map(str::to_owned)
            .unwrap_or_else(|| {
                attributes.insert("nameStatus".into(), json!("label"));
                format!("{} {}", ty.label, rows.len() + 1)
            });
        let values = BTreeMap::from([
            ("product".into(), json!(owner)),
            ("revision".into(), json!(g.products[owner].id)),
        ]);
        rows.push(MapFeature {
            id,
            space_id: map.primary_space_id,
            entity_id: None,
            layer_id: format!("vector:{layer}"),
            name: Some(name),
            kind: kind.into(),
            type_id: ty.id,
            catalog: MapFeatureCatalog {
                values,
                origin: "generated".into(),
                map_only: false,
            },
            geometry,
            footprint: None,
            attributes: attributes.into_iter().collect(),
            relations: vec![],
            causes: vec![g.products[owner].id.to_string()],
        });
        Ok(())
    };
    // Every product's records are offered first; the gazetteer decides what the map shows
    // of them: reference records stay out, places are marked and joined.
    let mut offers = vec![];
    let mut add = |id: Id,
                   layer: &str,
                   kind: &str,
                   shape: &Geometry,
                   owner: &str,
                   attributes: Value|
     -> Result<(), String> {
        // A record kept only for later processes goes no further.
        if atlas_generation_v2::gazetteer::treatment(layer, kind)
            == atlas_generation_v2::gazetteer::Treatment::Reference
        {
            return Ok(());
        }
        offers.push(atlas_generation_v2::gazetteer::Offer {
            id,
            layer: layer.into(),
            kind: kind.into(),
            geometry: shape.clone(),
            owner: owner.into(),
            attributes,
        });
        Ok(())
    };
    let land_owner = ProcessId::LandmassTopology.owner();
    let rock_owner = ProcessId::GeologicalProvinces.owner();
    let land = g.effective_land(k)?;
    for m in &land.land {
        let affinity = land_facts(m);
        add(
            m.id,
            "landmasses",
            "landmass",
            &m.geometry,
            land_owner,
            affinity,
        )?;
        if let Some(coast) = m.coastline(k, coords)? {
            add(
                Id::v5(m.id, b"coastline"),
                "landmasses",
                "coastline",
                &coast,
                land_owner,
                json!({}),
            )?;
        }
    }
    let images = coords
        .width()
        .map(|w| land.in_chart(k, coords.bounds, w, true))
        .transpose()?;
    for water in images.as_ref().unwrap_or(&land).waters_in(k, coords)? {
        add(
            water.id,
            "oceans",
            "ocean",
            &water.geometry,
            land_owner,
            json!({"openOcean":water.open,"setting":if water.open {"open-ocean"}else{"inland-sea"}}),
        )?;
    }
    for p in &g.rock()?.provinces {
        add(
            p.id,
            "geology",
            "province",
            &p.geometry,
            rock_owner,
            json!({"crust":p.crust,"bearing":p.bearing}),
        )?;
        for e in &p.corridors.edges {
            let line = Geometry::LineString {
                coordinates: vec![
                    Position::XY(p.corridors.nodes[&e.from]),
                    Position::XY(p.corridors.nodes[&e.to]),
                ],
            };
            add(
                e.id,
                "faults",
                &format!("{:?}", e.attribute).to_lowercase(),
                &line,
                rock_owner,
                json!({"province":p.id}),
            )?;
        }
    }
    for belt in &g.rock()?.belts {
        add(
            belt.id,
            "faults",
            belt.kind.name(),
            &belt.geometry(),
            rock_owner,
            json!({"system":belt.system,"widthMetres":belt.width}),
        )?;
    }
    record_forms(g, summits, surface, fidelity, &mut add)?;
    let magic = g.published_magic();
    record_outcomes(g, k, magic.as_ref(), &mut add)?;
    // Places the map shows are named in the languages of their ground; an author's name
    // for a place still comes first.
    let mut namer = super::naming::Namer::of(k, g)?;
    for mut o in atlas_generation_v2::gazetteer::compose(k, offers)? {
        namer.name(&mut o)?;
        publish(o.id, &o.layer, &o.kind, &o.geometry, &o.owner, o.attributes)?;
    }
    let amendments = g.geographic_amendments(k, magic.as_ref())?;
    tag_amendments(&mut rows, &amendments);
    Ok(Records {
        features: rows,
        amendments,
    })
}
fn tag_amendments(
    rows: &mut [MapFeature],
    amendments: &[atlas_generation_v2::stage::Revision<Vec<Id>>],
) {
    let positions: BTreeMap<_, _> = rows.iter().enumerate().map(|(i, f)| (f.id, i)).collect();
    for revision in amendments {
        for index in revision.value.iter().filter_map(|id| positions.get(id)) {
            let f = &mut rows[*index];
            f.causes.push(revision.id.to_string());
            f.catalog
                .values
                .insert("revision".into(), json!(revision.id));
        }
    }
}
fn record_outcomes(
    g: &Geology,
    k: &dyn SpatialKernel,
    magic: Option<&atlas_generation_v2::crafts::Magic<'_>>,
    mut add: impl FnMut(Id, &str, &str, &Geometry, &str, Value) -> Result<(), String>,
) -> Result<(), String> {
    use atlas_generation_v2::geography::Outcome;
    for (owner, revision) in &g.products {
        if let atlas_generation_v2::geology::Product::Geography(product) = &revision.value {
            // Before the magical landscapes stage runs, each product shows as it was made.
            let features = match (product.as_ref(), magic) {
                (Outcome::Sources(s), Some(magic)) => {
                    magic.effective_sources(s).features().collect()
                }
                (Outcome::Ice(i), Some(magic)) => magic.effective_ice(k, i)?.features(),
                (Outcome::Drainage(_), Some(magic)) => g.published_water(k, magic)?.features(),
                (Outcome::Cover(_), _) => g.effective_cover(k, None)?.features(),
                _ => product.features(),
            };
            for feature in features {
                add(
                    feature.id,
                    feature.layer,
                    &feature.kind,
                    &feature.geometry,
                    owner,
                    feature.attributes,
                )?;
            }
        }
    }
    Ok(())
}
fn record_forms(
    g: &Geology,
    summits: &atlas_generation_v2::summits::Summits,
    surface: &atlas_generation_v2::surface::Surface,
    fidelity: f64,
    mut add: impl FnMut(Id, &str, &str, &Geometry, &str, Value) -> Result<(), String>,
) -> Result<(), String> {
    for f in &g.forms()?.forms {
        let facts = form_facts(f, surface, fidelity)?;
        add(
            f.id,
            "geology",
            f.kind.name(),
            &f.geometry(),
            ProcessId::LandformDefinitions.owner(),
            facts,
        )?;
        if !f.kind.summited() {
            continue;
        }
        let Some((point, height, prominence)) = summits.of(f) else {
            continue;
        };
        add(
            Id::v5(f.id, b"summit"),
            "geology",
            "summit",
            &Geometry::Point {
                coordinates: Position::XY(point),
            },
            ProcessId::Elevation.owner(),
            json!({"landform":f.id,"heightMetres":height,"prominenceMetres":prominence}),
        )?;
    }
    Ok(())
}
fn map_descriptor(
    draft: &Draft,
    reference: &MapRef,
    name: &str,
) -> (MapDescriptor, AuthoredProfile) {
    let profile = if draft.settings.local.is_some() {
        AuthoredProfile::City
    } else if draft.parent.is_some() || draft.settings.instructions.adopted_region {
        AuthoredProfile::Region
    } else {
        AuthoredProfile::World
    };
    let request = NewMapRequest {
        name: name.into(),
        profile,
        width: None,
        height: None,
    };
    let mut map = descriptor(&request, reference, draft.frame, draft.precision());
    match draft.settings.local {
        Some(LocalScale::Street { hex_size } | LocalScale::Ground { hex_size }) => {
            let grid = map
                .real_scale
                .as_mut()
                .expect("descriptor supplies an editing grid");
            grid.kind = atlas_map::RealScaleKind::Ground;
            let size = hex_size.item();
            grid.hex_size = size.entry.name.into();
            grid.across_flats = size.across_flats;
            grid.feet = size.feet;
            grid.triangles_per_edge = draft.settings.scale.hex_edges();
        }
        _ => map.real_scale = None,
    }
    map.region_scale.level = draft.settings.scale.level;
    if seam(&draft.settings, draft.parent.is_some()) == Seam::Wraps {
        map.spaces[0].periodic_width = Some(draft.frame.2 - draft.frame.0);
    }
    map.region_scale.enabled = map.real_scale.is_none();
    map.parent = draft.parent.clone();
    map.world_id = draft.world;
    map.primary_space_id = draft.space;
    map.spaces[0].id = draft.space;
    if let Some(footprint) = &draft.footprint {
        map.footprint = footprint.clone();
    }
    (map, profile)
}
pub fn publish(
    store: &mut dyn MapAccess,
    files: &MapFiles,
    draft: &Draft,
    scratch: &mut Scratch,
    reference: &MapRef,
    name: &str,
) -> io::Result<()> {
    write_pending(store, files, draft, scratch, reference, name)?;
    let result = store.finish(reference);
    if result.is_err() {
        let _ = store.discard(reference);
    }
    result
}

/// Write a new pending revision, its vector/raster layers, and its S3/FS assets without
/// committing `map.heads`. Caller commits via `store.finish(reference)` or a guarded
/// `PostgresMaps::finish_for_job(reference, &guard)` (and discards on refusal).
pub fn write_pending(
    store: &mut dyn MapAccess,
    files: &MapFiles,
    draft: &Draft,
    scratch: &mut Scratch,
    reference: &MapRef,
    name: &str,
) -> io::Result<()> {
    let g = &draft.geology;
    let k = &draft.kernel()?;
    let (mut map, profile) = map_descriptor(draft, reference, name);
    let grid = output_grid(draft.frame, &draft.settings, draft.parent.is_some());
    let fidelity = grid.pixel_span().into_iter().fold(f64::INFINITY, f64::min);
    let surface = draft
        .published
        .as_ref()
        .ok_or_else(|| error("Missing accepted terrain surface"))?;
    surface.raster_into(grid, fidelity, &mut scratch.heights)?;
    let summits = scratch.summits.measure(grid, &scratch.heights)?;
    let Records {
        features: rows,
        amendments,
    } = records(draft, k, &map, summits, surface, fidelity).map_err(error)?;
    let vocab = vocabulary(profile);
    let types = FeatureTypes {
        layers: &vocab,
        magic: &[],
    };
    let asset_id = format!("{}:geology", reference.revision);
    let mut grouped: BTreeMap<String, Vec<&MapFeature>> = BTreeMap::new();
    for f in &rows {
        grouped.entry(f.layer_id.clone()).or_default().push(f);
    }
    // Layers stand in the order readers meet their subjects.
    let mut grouped: Vec<_> = grouped.into_iter().collect();
    grouped.sort_by_key(|(id, _)| LayerId::of(id).map_or(usize::MAX, Closed::ordinal));
    for (id, features) in grouped {
        let key = id.trim_start_matches("vector:");
        let fallback = Layer {
            id: key.into(),
            name: key.into(),
            family: "physical".into(),
            color: "#8c8573".into(),
            representation: "vector".into(),
            representations: None,
            profiles: vec![],
            generator: None,
            facts: None,
            schema: BTreeMap::new(),
        };
        let layer = vocab.get(key).unwrap_or(&fallback);
        let catalog = layer_catalog(layer, &features, &vocab, &types);
        map.layers.push(MapLayer {
            id,
            name: layer.name.clone(),
            space_id: draft.space,
            bounds: draft.frame,
            // The second entry names the generator; viewers and the harness read it to
            // treat the layers as generated geology.
            attribution: vec![
                "Vellum & Vector".into(),
                if draft.settings.local.is_some() {
                    "Local geology V2"
                } else {
                    "Continental geology V2"
                }
                .into(),
            ],
            catalog,
            source: LayerSource::Vector(VectorSource {
                asset_id: asset_id.clone(),
                media_type: "application/geo+json".into(),
            }),
        });
    }
    let bytes = serde_json::to_vec(
        &json!({"type":"FeatureCollection","features":rows.iter().map(|f|json!({"type":"Feature","id":f.id,"geometry":f.geometry,"properties":{"featureId":(f.kind!="ocean").then_some(f.id),"layerId":f.layer_id,"kind":f.kind,"name":f.name,"typeId":f.type_id}})).collect::<Vec<_>>()}),
    )?;
    let world_bounds = g.terrain().map_err(error)?.world_frame();
    let mut history: Vec<_> = g
        .products
        .values()
        .map(|r| atlas_map::HistoryEntry {
            id: r.id,
            title: r.origin.owner.clone(),
            description: format!("{} produced by {}", r.origin.strategy, r.origin.producer),
            epoch: None,
            feature_ids: rows
                .iter()
                .filter(|f| f.causes.contains(&r.id.to_string()))
                .map(|f| f.id)
                .collect(),
            attributes: BTreeMap::from([
                ("lineage".into(), json!(r.origin)),
                ("geography".into(), json!(draft.settings.geography)),
                ("scale".into(), json!(draft.settings.scale)),
                ("worldBounds".into(), json!(world_bounds)),
            ]),
        })
        .collect();
    for revision in g.terrain_revisions(k).map_err(error)? {
        history.push(atlas_map::HistoryEntry {
            id: revision.id,
            title: "Elevation".into(),
            description: format!("Terrain shaped by {}", revision.origin.producer),
            epoch: None,
            feature_ids: g
                .changed_surfaces()
                .find(|(owner, _)| owner.owner() == revision.origin.producer)
                .map(|(_, ops)| ops.into_iter().map(|(id, _)| id).collect())
                .unwrap_or_default(),
            attributes: BTreeMap::from([("lineage".into(), json!(revision.origin))]),
        });
    }
    history.extend(
        amendments
            .into_iter()
            .map(|revision| atlas_map::HistoryEntry {
                id: revision.id,
                title: revision.origin.owner.clone(),
                description: format!(
                    "{} amended by {}",
                    revision.origin.owner, revision.origin.producer
                ),
                epoch: None,
                feature_ids: revision.value,
                attributes: BTreeMap::from([("lineage".into(), json!(revision.origin))]),
            }),
    );
    let columns = ["product", "revision"]
        .map(|key| atlas_map::MapColumn {
            key: key.into(),
            label: key.into(),
            numeric: false,
        })
        .to_vec();
    let location = format!("{}.geojson", reference.revision);
    store.begin(&map, draft.base.as_ref(), false)?;
    let result = (|| {
        files.write(&location, &bytes)?;
        let assets = vec![PublishedAsset {
            id: asset_id,
            media_type: "application/geo+json".into(),
            location,
            byte_length: bytes.len() as u64,
            illustration: true,
        }];
        store.append(
            reference,
            PublicationBatch {
                features: rows,
                history,
                columns,
                assets,
                ..Default::default()
            },
        )?;
        let coverage = coverage(draft.footprint.as_ref(), grid, k, &mut scratch.points)?;
        publish_terrain(
            store,
            files,
            &map,
            atlas_publication::heightmap::encode_with(
                grid,
                &scratch.heights,
                coverage.as_deref(),
                published_seam(&map),
            )?,
        )?;
        publish_climate(store, files, &map, g, grid, coverage.as_deref())
    })();
    if result.is_err() {
        let _ = store.discard(reference);
    }
    result
}

fn publish_climate(
    store: &mut dyn MapAccess,
    files: &MapFiles,
    map: &MapDescriptor,
    g: &Geology,
    grid: RasterGrid,
    coverage: Option<&[bool]>,
) -> io::Result<()> {
    use atlas_generation_v2::{
        climate::{Moisture, Ocean, Thermal, Wind, CLIMATE_BANDS},
        geography::Owned,
    };
    // Climate rasters exist once the climate stage has run.
    let (Some(t), Some(o), Some(w), Some(m)) = (
        Thermal::get(g),
        Ocean::get(g),
        Wind::get(g),
        Moisture::get(g),
    ) else {
        return Ok(());
    };
    for facts in CLIMATE_BANDS.iter() {
        let band = facts.entry.key;
        let mut definition = facts.definition();
        // Publish each map's actual sampled climate range so Province/City/Ground overlays
        // automatically stretch across their real local microclimate spread instead of
        // compressing a 15°C mountain city into a global -45..40°C color band.
        definition.range = None;
        let name = definition.name.clone();
        let id = format!("climate:{}", definition.id);
        let encoded = atlas_publication::heightmap::encode_field(
            grid,
            published_seam(map),
            definition,
            |i| {
                if coverage.is_some_and(|mask| !mask[i]) {
                    return None;
                }
                let p = at(
                    grid.bounds,
                    ((i % grid.width as usize) as f64 + 0.5) / f64::from(grid.width),
                    1. - ((i / grid.width as usize) as f64 + 0.5) / f64::from(grid.height),
                );
                band.sample_products(t, o, w, m, p)
            },
        )?;
        crate::authored_maps::publish_raster(store, files, map, encoded, &id, &name, "Climate")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_generation_v2::scale::Geography;

    fn layer(id: &str) -> Layer {
        Layer {
            id: id.into(),
            name: id.into(),
            family: "physical".into(),
            color: "#8c8573".into(),
            representation: "vector".into(),
            representations: None,
            profiles: vec![],
            generator: None,
            facts: None,
            schema: BTreeMap::new(),
        }
    }
    fn feature(layer: &str, kind: &str, types: &FeatureTypes<'_>, n: u8) -> MapFeature {
        MapFeature {
            id: Id::from_name(&format!("{layer} {kind} {n}")),
            space_id: Id::from_name("space"),
            entity_id: None,
            layer_id: format!("vector:{layer}"),
            name: None,
            kind: kind.into(),
            type_id: types.describe(layer, kind, &Default::default()).id,
            catalog: MapFeatureCatalog {
                values: BTreeMap::new(),
                origin: "generated".into(),
                map_only: false,
            },
            geometry: Geometry::Point {
                coordinates: Position::XY([0., 0.]),
            },
            footprint: None,
            attributes: BTreeMap::new(),
            relations: vec![],
            causes: vec![],
        }
    }
    /// Only a whole cylindrical world wraps; its rasters are laid out for the seam and a
    /// region cut from it keeps its own sampling.
    #[test]
    fn only_a_cylindrical_world_publishes_wrapping_rasters() {
        let bounds = Bounds(0., 0., 6e6, 3e6);
        let world = Settings::default();
        assert_eq!(seam(&world, false), Seam::Wraps);
        assert_eq!(seam(&world, true), Seam::Open);
        let mut flat = Settings::default();
        flat.geography = flat.geography.map(|g| Geography {
            cylindrical: false,
            ..g
        });
        assert_eq!(seam(&flat, false), Seam::Open);
        let mut unadapted = world.clone();
        unadapted.scale.adaptive = Some(1);
        let sampled = unadapted.scale.measures(bounds, None).dimensions();
        assert_eq!(
            output_grid(bounds, &unadapted, false),
            wrapping_grid(bounds, sampled[0])
        );
        let region_1x = output_grid(bounds, &unadapted, true);
        assert_eq!([region_1x.width, region_1x.height], sampled);

        // Adaptive Standard (8x) upscales output_grid by M (capped <= 3,400 px on the long side),
        // wrapping cylindrical worlds and keeping cut regions unpadded.
        let expected_scale = (3_400 / sampled[0].max(sampled[1]).max(1)).clamp(1, 8);
        assert_eq!(
            output_grid(bounds, &world, false),
            wrapping_grid(bounds, sampled[0] * expected_scale)
        );
        let region = output_grid(bounds, &world, true);
        assert_eq!(
            [region.width, region.height],
            [sampled[0] * expected_scale, sampled[1] * expected_scale]
        );
        let mut extreme = world.clone();
        extreme.scale.adaptive = Some(32);
        let capped = output_grid(Bounds(0., 0., 12e6, 6e6), &extreme, true);
        assert!(capped.width <= 3_400 && capped.height <= 3_400);
    }
    #[test]
    fn generated_layers_count_their_types_and_show_their_structure() {
        let vocab = BTreeMap::from([
            ("geology".into(), layer("geology")),
            ("climate".into(), layer("climate")),
        ]);
        let types = FeatureTypes {
            layers: &vocab,
            magic: &[],
        };
        let cirques: Vec<_> = (0..3)
            .map(|n| feature("geology", "cirque", &types, n))
            .collect();
        let catalog = layer_catalog(
            &vocab["geology"],
            &cirques.iter().collect::<Vec<_>>(),
            &vocab,
            &types,
        );
        let cirque = catalog
            .feature_types
            .iter()
            .find(|t| t.kind == "cirque")
            .unwrap();
        assert_eq!(cirque.count, 3);
        assert!(catalog.default_style.unwrap().visible);
        let streamline = [feature("climate", "wind-streamline", &types, 0)];
        let catalog = layer_catalog(
            &vocab["climate"],
            &streamline.iter().collect::<Vec<_>>(),
            &vocab,
            &types,
        );
        assert_eq!(
            catalog.feature_types.iter().map(|t| t.count).sum::<u32>(),
            1
        );
        assert!(!catalog.default_style.unwrap().visible);
    }
}
