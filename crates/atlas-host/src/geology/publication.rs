use super::{error, Draft};
use super::{AssetWriter, GenerationMaps};
use atlas_catalogue::Closed;
use atlas_generation_v2::{
    elevation::Evaluator,
    geology::{Geology, LocalScale, Settings},
    processes::ProcessId,
    spatial::{at, Sample},
    summits::SummitWorkspace,
};
use atlas_map::{
    spatial::SpatialKernel, Bounds, Geometry, Id, LayerCatalog, LayerSource, MapDescriptor,
    MapFeature, MapFeatureCatalog, MapLayer, MapRef, Position, PublicationBatch, PublishedAsset,
    VectorSource,
};
use atlas_map::{
    CreatorLayer, MapFrame, MapSpace, PublicationState, RealScale, RealScaleKind, RegionGeometry,
    RegionScale,
};
use atlas_publication::{
    authoring_catalog::{catalogue_of, vocabulary},
    Profile,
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
/// Write north-first publication pixels. Repeated windows can share the same buffer.
pub(super) fn raster_into(
    surface: &atlas_generation_v2::surface::Surface,
    grid: RasterGrid,
    fidelity: f64,
    out: &mut Vec<f32>,
) -> std::io::Result<()> {
    let count = grid.count()?;
    let width = grid.width as usize;
    atlas_hpc::try_collect_into(
        out,
        (0..count).map(|i| {
            let p = at(
                grid.bounds,
                ((i % width) as f64 + 0.5) / f64::from(grid.width),
                1. - ((i / width) as f64 + 0.5) / f64::from(grid.height),
            );
            surface
                .sample(p, fidelity)
                .map_err(std::io::Error::other)?
                .map(|v| v as f32)
                .ok_or_else(|| std::io::Error::other("Terrain window is missing"))
        }),
    )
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
    let [base_w, base_h] = measures.raster_dimensions();
    // Upscale uniform GeoTIFF rasters by the configured adaptive multiplier up to the
    // 3,400 px long-side cap so Draft 8x/16x and Standard 8x display their adaptive detail
    // while keeping float32 rasters bounded.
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
    evaluator: &Evaluator<'_>,
) -> Result<Value, String> {
    use atlas_generation_v2::landforms::Framework;
    use atlas_generation_v2::landforms::Shape;
    let mut facts = json!({"intendedReliefMetres":f.height,"widthMetres":f.width});
    if let Some(profile) = &f.framework {
        facts["profile"] = match profile {
            Framework::Crests { stations } => json!({"crestSegments":stations.len()}),
            Framework::Orogen {
                form,
                tilt,
                stations,
                ..
            } => json!({"mountainForm":form,"tilt":tilt,"crestSegments":stations.len()}),
            Framework::Platform {
                shoulder,
                fill_metres,
                rim,
                ..
            } => {
                json!({
                    "shoulderMetres":shoulder,
                    "rimForm":rim.map(|r| r.form),
                    "floorFillMetres":if f.kind==Shape::Basin {Some(fill_metres)}else{None}
                })
            }
            Framework::Impact {
                crater_form,
                complex,
                fill,
                preservation,
                ..
            } => json!({
                "craterForm":crater_form,
                "complex":complex,
                "fillFraction":fill,
                "rimPreservation":preservation
            }),
            Framework::Edifice {
                form,
                summit,
                apron_bearing,
                last_eruption_years,
                ..
            } => {
                facts["lastEruptionYears"] = json!(last_eruption_years.round());
                facts["volcanicState"] = json!(atlas_generation_v2::landforms::volcanic_state(
                    *last_eruption_years
                ));
                json!({
                    "edificeForm":form,
                    "summitRadiusFraction":summit,
                    "apronBearing":apron_bearing
                })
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
    if let Some(style) = f.kind.structural_style() {
        facts["structuralStyle"] = json!(style);
    }
    if matches!(f.kind, Shape::Outcrop | Shape::Ledge) {
        facts["surfaceHeightMetres"] = json!(evaluator.height(f.center, 0.)?);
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
    evaluator: &Evaluator<'_>,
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
        "region" => Profile::Region,
        "local" => Profile::Local,
        _ => Profile::World,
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
    let mut publish = |o: atlas_generation_v2::gazetteer::Offer,
                       resolved_names: &BTreeMap<Id, String>|
     -> Result<(), String> {
        let id = o.id;
        let layer = o.layer.as_str();
        let kind = o.kind.as_str();
        let shape = &o.geometry;
        let owner = o.owner.as_str();
        let attributes = o.attributes;
        let subject = o.subject;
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
        let relations = subject
            .relations
            .iter()
            .map(|rel| {
                rel.to_map_relation(&|target| {
                    resolved_names
                        .get(&target)
                        .cloned()
                        .unwrap_or_else(|| target.to_string())
                })
            })
            .collect();
        let footprint = subject
            .footprint
            .as_ref()
            .and_then(|g| atlas_map::regions::polygon(g.clone()))
            .and_then(|g| atlas_map::regions::as_region(g).ok());
        rows.push(MapFeature {
            id,
            space_id: map.primary_space_id,
            entity_id: None,
            place_id: Some(subject.place_id.unwrap_or(id)),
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
            footprint,
            attributes: attributes.into_iter().collect(),
            relations,
            causes: vec![g.products[owner].id.to_string()],
        });
        Ok(())
    };
    // Every product's records are offered first; the gazetteer decides what the map shows
    // of them: reference records stay out, places are marked and joined.
    let mut offers = vec![];
    let mut add_subject = |id: Id,
                           layer: &str,
                           kind: &str,
                           shape: &Geometry,
                           owner: &str,
                           attributes: Value,
                           subject: atlas_generation_v2::resolution::SubjectMeta|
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
            subject,
        });
        Ok(())
    };
    macro_rules! add {
        ($id:expr, $layer:expr, $kind:expr, $shape:expr, $owner:expr, $attrs:expr $(,)?) => {
            add_subject(
                $id,
                $layer,
                $kind,
                $shape,
                $owner,
                $attrs,
                atlas_generation_v2::resolution::SubjectMeta::default(),
            )
        };
    }
    let land_owner = ProcessId::LandmassTopology.owner();
    let land = g.effective_land(k)?;
    for m in &land.land {
        let affinity = land_facts(m);
        let subject = land
            .island_subject(m.id)
            .map(|s| s.to_meta())
            .unwrap_or_else(|| {
                atlas_generation_v2::resolution::SubjectMeta::default().with_place_id(m.id)
            });
        add_subject(
            m.id,
            "landmasses",
            "landmass",
            &m.geometry,
            land_owner,
            affinity,
            subject,
        )?;
        if let Some(coast) = m.coastline(k, coords)? {
            add!(
                Id::v5(m.id, b"coastline"),
                "landmasses",
                "coastline",
                &coast,
                land_owner,
                json!({}),
            )?;
        }
        for reach in &m.reaches {
            let course = Geometry::LineString {
                coordinates: reach.course.iter().map(|p| Position::XY(*p)).collect(),
            };
            // Publishing wraps the course across a chart's seam and clips it to the
            // footprint, as it does the landmass.
            add!(
                reach.id,
                "landmasses",
                "coast-reach",
                &course,
                land_owner,
                json!({"form":reach.form,"cause":reach.cause,"parentReach":reach.parent,"landmass":m.id}),
            )?;
        }
    }
    let images = coords
        .width()
        .map(|w| land.in_chart(k, coords.bounds, w, true))
        .transpose()?;
    for water in images.as_ref().unwrap_or(&land).waters_in(k, coords)? {
        add!(
            water.id,
            "oceans",
            "ocean",
            &water.geometry,
            land_owner,
            json!({"openOcean":water.open,"setting":if water.open {"open-ocean"}else{"inland-sea"}}),
        )?;
    }
    record_forms(g, summits, evaluator, &mut add_subject)?;
    let magic = g.published_magic();
    record_outcomes(g, k, magic.as_ref(), &mut add_subject)?;
    // Places the map shows are named in the languages of their ground; an author's name
    // for a place still comes first. Name all composed offers before publishing so semantic
    // relations resolve target display names cleanly.
    let mut namer = super::naming::Namer::of(k, g)?;
    let mut composed = atlas_generation_v2::gazetteer::compose(k, offers)?;
    let mut resolved_names: BTreeMap<Id, String> =
        names.iter().map(|(&id, n)| (id, (*n).clone())).collect();
    for o in &mut composed {
        namer.name(o)?;
        if let Some(n) = o
            .attributes
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            resolved_names.entry(o.id).or_insert_with(|| n.to_owned());
        }
    }
    for o in composed {
        publish(o, &resolved_names)?;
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
    mut add: impl FnMut(
        Id,
        &str,
        &str,
        &Geometry,
        &str,
        Value,
        atlas_generation_v2::resolution::SubjectMeta,
    ) -> Result<(), String>,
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
                    feature.subject,
                )?;
            }
        }
    }
    Ok(())
}
fn record_forms(
    g: &Geology,
    summits: &atlas_generation_v2::summits::Summits,
    evaluator: &Evaluator<'_>,
    mut add: impl FnMut(
        Id,
        &str,
        &str,
        &Geometry,
        &str,
        Value,
        atlas_generation_v2::resolution::SubjectMeta,
    ) -> Result<(), String>,
) -> Result<(), String> {
    use atlas_generation_v2::resolution::{SemanticRelation, SubjectMeta};
    let landforms = g.forms()?;
    for f in &landforms.forms {
        let Some(published_kind) = f.kind.published_kind() else {
            continue;
        };
        let facts = form_facts(f, evaluator)?;
        let geom = f.geometry();
        let mut subject = landforms
            .subject_meta_of(f.id)
            .unwrap_or_else(|| SubjectMeta::default().with_place_id(f.id));
        if subject.footprint.is_none()
            && matches!(
                geom,
                Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
            )
        {
            subject = subject.with_footprint(geom.clone());
        }
        add(
            f.id,
            "geology",
            published_kind,
            &geom,
            ProcessId::LandformDefinitions.owner(),
            facts,
            subject,
        )?;
        if !f.kind.summited() {
            continue;
        }
        let Some((point, height, prominence)) = summits.of(f) else {
            continue;
        };
        let summit_subject = SubjectMeta::default().with_place_id(f.id).with_relation(
            SemanticRelation::RepresentationOf {
                subject: f.id,
                role: "summit".into(),
            },
        );
        add(
            Id::v5(f.id, b"summit"),
            "geology",
            "summit",
            &Geometry::Point {
                coordinates: Position::XY(point),
            },
            ProcessId::Elevation.owner(),
            json!({"landform":f.id,"heightMetres":height,"prominenceMetres":prominence}),
            summit_subject,
        )?;
    }
    Ok(())
}
fn map_descriptor(draft: &Draft, reference: &MapRef, name: &str) -> (MapDescriptor, Profile) {
    let (profile, profile_name) = if draft.settings.local.is_some() {
        (Profile::Local, "local")
    } else if draft.parent.is_some() || draft.settings.instructions.adopted_region {
        (Profile::Region, "region")
    } else {
        (Profile::World, "world")
    };
    let bounds = draft.frame;
    let Bounds(w, s, e, n) = bounds;
    let precision = draft.precision();
    let real_scale = match draft.settings.local {
        Some(LocalScale::Street { hex_size } | LocalScale::Ground { hex_size }) => {
            let size = hex_size.item();
            Some(RealScale {
                kind: RealScaleKind::Ground,
                hex_size: size.entry.name.into(),
                across_flats: size.across_flats,
                feet: size.feet,
                origin: [(w + e) / 2., (s + n) / 2.],
                triangles_per_edge: draft.settings.scale.hex_edges(),
                creator_layers: vec![CreatorLayer::base()],
                edits: 0,
                site: None,
                authoring: Default::default(),
            })
        }
        _ => None,
    };
    let wraps = seam(&draft.settings, draft.parent.is_some()) == Seam::Wraps;
    let subdivision = atlas_generation_v2::scale::REGION_SUBDIVISION;
    let map = MapDescriptor {
        reference: reference.clone(),
        world_id: draft.world,
        name: name.trim().into(),
        primary_space_id: draft.space,
        profile: profile_name.into(),
        region_scale: RegionScale {
            level: draft.settings.scale.level,
            next_area: (e - w) * (n - s) / subdivision,
            subdivision,
            minimum_width: precision,
            enabled: real_scale.is_none(),
        },
        footprint: draft.footprint.clone().unwrap_or_else(|| {
            RegionGeometry::Polygon(vec![vec![
                Position::xy(w, s),
                Position::xy(e, s),
                Position::xy(e, n),
                Position::xy(w, n),
                Position::xy(w, s),
            ]])
        }),
        bounds,
        spaces: vec![MapSpace {
            id: draft.space,
            bounds,
            parent_space_id: None,
            metres_per_unit: 1.,
            precision,
            periodic_width: wraps.then_some(e - w),
            frame: MapFrame {
                origin: [0.; 3],
                rotation: 0.,
                floor: None,
            },
        }],
        parent: draft.parent.clone(),
        state: PublicationState::Incomplete,
        layers: Vec::new(),
        real_scale,
    };
    (map, profile)
}

fn publish_terrain<S: atlas_map::Publisher + ?Sized>(
    store: &mut S,
    files: &dyn AssetWriter,
    map: &MapDescriptor,
    encoded: atlas_publication::heightmap::Encoded,
) -> io::Result<()> {
    publish_raster(
        store,
        files,
        map,
        encoded,
        "terrain",
        "Elevation",
        "Terrain",
    )
}
#[expect(
    clippy::too_many_arguments,
    reason = "A raster layer is written to the map's files and store from its encoding, id, display name and catalogue group; none derives from another"
)]
fn publish_raster<S: atlas_map::Publisher + ?Sized>(
    store: &mut S,
    files: &dyn AssetWriter,
    map: &MapDescriptor,
    mut encoded: atlas_publication::heightmap::Encoded,
    layer_id: &str,
    name: &str,
    group: &str,
) -> io::Result<()> {
    let reference = &map.reference;
    let id = format!("{}:{layer_id}", reference.map_id);
    encoded.source.asset_id = id.clone();
    let location = format!("{}.tiff", uuid::Uuid::new_v4());
    files.write(&location, &encoded.bytes)?;
    let asset = PublishedAsset {
        id,
        media_type: "image/tiff".into(),
        location,
        byte_length: encoded.bytes.len() as u64,
        illustration: false,
    };
    let layer = MapLayer {
        id: layer_id.into(),
        name: name.into(),
        space_id: map.primary_space_id,
        bounds: map.bounds,
        attribution: Vec::new(),
        catalog: LayerCatalog {
            path: vec![group.into()],
            common: true,
            feature_types: Vec::new(),
            default_style: None,
            presets: Vec::new(),
            properties: BTreeMap::new(),
            examples: Vec::new(),
            geometries: Vec::new(),
        },
        source: LayerSource::Raster(encoded.source),
    };
    store.add_layers(reference, std::slice::from_ref(&layer), asset)
}
/// Share the effective terrain and spatial indexes already prepared at acceptance.
pub(super) struct Accepted<'a> {
    pub draft: &'a Draft,
    pub kernel: &'a dyn SpatialKernel,
    pub evaluator: Evaluator<'a>,
}

pub(super) fn publish(
    store: &mut dyn GenerationMaps,
    files: &dyn AssetWriter,
    accepted: Accepted<'_>,
    scratch: &mut Scratch,
    reference: &MapRef,
    name: &str,
) -> io::Result<()> {
    write_pending(store, files, accepted, scratch, reference, name)?;
    let result = store.finish(reference);
    if result.is_err() {
        let _ = store.discard(reference);
    }
    result
}

fn write_pending(
    store: &mut dyn GenerationMaps,
    files: &dyn AssetWriter,
    accepted: Accepted<'_>,
    scratch: &mut Scratch,
    reference: &MapRef,
    name: &str,
) -> io::Result<()> {
    let Accepted {
        draft,
        kernel: k,
        evaluator,
    } = accepted;
    let g = &draft.geology;
    let surface = draft
        .published
        .as_ref()
        .ok_or_else(|| error("Missing accepted terrain surface"))?;
    let (mut map, profile) = map_descriptor(draft, reference, name);
    let Records {
        features: rows,
        amendments,
    } = {
        let empty = atlas_generation_v2::summits::Summits::default();
        let summits = if g
            .forms()
            .map_err(error)?
            .forms
            .iter()
            .any(|f| f.kind.summited())
        {
            scratch
                .summits
                .measure(
                    evaluator.detail(),
                    map.spaces[0].periodic_width.is_some(),
                    // The accepted surface already holds this terrain at these cells.
                    |p| {
                        surface
                            .sample_clamped(p)
                            .ok_or_else(|| "Terrain window is missing".to_owned())
                    },
                )
                .map_err(error)?
        } else {
            &empty
        };
        records(draft, k, &map, summits, &evaluator).map_err(error)?
    };
    drop(evaluator);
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
        // Only the display asset writers need pixels. All vector facts are complete.
        let grid = output_grid(draft.frame, &draft.settings, draft.parent.is_some());
        let fidelity = grid.pixel_span().into_iter().fold(f64::INFINITY, f64::min);
        raster_into(surface, grid, fidelity, &mut scratch.heights)?;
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
        publish_climate(store, files, &map, g, grid, coverage.as_deref())?;
        publish_magic(store, files, &map, g, grid, (k, draft.footprint.as_ref()))
    })();
    if result.is_err() {
        let _ = store.discard(reference);
    }
    result
}

fn publish_climate(
    store: &mut dyn GenerationMaps,
    files: &dyn AssetWriter,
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
        publish_raster(store, files, map, encoded, &id, &name, "Climate")?;
    }
    Ok(())
}

/// Publish magic field rasters (`magic:dominance`, `magic:intensity`, and per-craft intensity
/// bands) whenever any magical craft has run, so magic is immediately inspectable as an overlay
/// at World, Country, Province, and City scale.
fn publish_magic(
    store: &mut dyn GenerationMaps,
    files: &dyn AssetWriter,
    map: &MapDescriptor,
    g: &Geology,
    grid: RasterGrid,
    spatial: (&dyn SpatialKernel, Option<&atlas_map::RegionGeometry>),
) -> io::Result<()> {
    let (k, footprint) = spatial;
    use atlas_generation_v2::{
        crafts::{
            AuroraCraft, BarrowCraft, CraftProduct, FireCraft, GreenwoodCraft, HallowedCraft,
            PressureCraft, SaltCraft, VeilCraft,
        },
        geography::Owned,
    };
    use atlas_map::{Category, DisplayUnit, RasterBand};

    const CRAFTS: [(&str, &str, &str, i32); 7] = [
        ("fire", "Fire magic", "#d96b27", 1),
        ("aurora", "Aurora magic", "#3fd9b5", 2),
        ("pressure", "Pressure magic", "#3c629c", 3),
        ("salt", "Salt magic", "#d9c88c", 4),
        ("greenwood", "Greenwood magic", "#3e8c4b", 5),
        ("veil", "Veil magic", "#945bc4", 6),
        ("hallowed", "Hallowed magic", "#e8d084", 7),
    ];

    let groups: [Vec<&CraftProduct>; 7] = [
        FireCraft::get(g).into_iter().map(|c| &c.0).collect(),
        AuroraCraft::get(g).into_iter().map(|c| &c.0).collect(),
        PressureCraft::get(g).into_iter().map(|c| &c.0).collect(),
        SaltCraft::get(g)
            .into_iter()
            .map(|c| &c.0)
            .chain(BarrowCraft::get(g).into_iter().map(|c| &c.0))
            .collect(),
        GreenwoodCraft::get(g).into_iter().map(|c| &c.0).collect(),
        VeilCraft::get(g).into_iter().map(|c| &c.0).collect(),
        HallowedCraft::get(g).into_iter().map(|c| &c.0).collect(),
    ];
    let has_magic = groups
        .iter()
        .flatten()
        .any(|p| !p.landscapes.is_empty() || !p.meetings.is_empty() || !p.local_sites.is_empty());
    if !has_magic {
        return Ok(());
    }

    let mgrid = RasterGrid {
        width: grid.width.min(256),
        height: grid.height.min(256),
        bounds: grid.bounds,
    };
    let n = mgrid.width as usize * mgrid.height as usize;
    let mut pts = Vec::with_capacity(n);
    let mask = coverage(footprint, mgrid, k, &mut pts)?;
    let span_m = (mgrid.bounds.2 - mgrid.bounds.0)
        .abs()
        .min((mgrid.bounds.3 - mgrid.bounds.1).abs())
        .max(1.);
    let cell_m = span_m / f64::from(mgrid.width.min(mgrid.height).max(1));

    let mut per_craft: [Vec<f64>; 7] = std::array::from_fn(|_| vec![0.0; n]);
    let mut total = vec![0.0f64; n];
    let mut dominant = vec![0i32; n];

    for (ci, prods) in groups.iter().enumerate() {
        let mut canvas = MagicCanvas {
            field: &mut per_craft[ci],
            grid: mgrid,
            mask: mask.as_deref(),
        };
        for prod in prods {
            for site in &prod.local_sites {
                let strength = site.strength.clamp(0.18, 1.0);
                let halo = site.reach_m.clamp(cell_m * 1.2, span_m * 0.04);
                canvas.splat_geometry(k, &site.geometry, halo, strength)?;
            }
            for land in &prod.landscapes {
                let strength = land.strength.clamp(0.15, 1.0);
                let halo = land.reach_m.clamp(cell_m * 1.2, span_m * 0.05);
                canvas.splat_geometry(k, &land.geometry, halo, strength)?;
            }
            for meet in &prod.meetings {
                let strength = meet.strength.clamp(0.2, 1.0);
                let halo = cell_m * 1.5;
                canvas.splat_geometry(k, &meet.geometry, halo, strength)?;
            }
        }
        smooth_field(&mut per_craft[ci], mgrid, mask.as_deref());
        let code = CRAFTS[ci].3;
        for i in 0..n {
            if per_craft[ci][i] > total[i] {
                total[i] = per_craft[ci][i];
                dominant[i] = code;
            }
        }
    }

    let max_total = total.iter().copied().fold(0.0f64, f64::max);
    if max_total <= 0.01 {
        return Ok(());
    }

    // 1. Categorical dominant craft overlay (each craft in its lore colour; non-magical ground transparent).
    let categories: Vec<Category> = CRAFTS
        .iter()
        .enumerate()
        .map(|(ci, (_, name, color, code))| Category {
            value: *code,
            label: (*name).into(),
            color: Some((*color).into()),
            surface: None,
            present: dominant.contains(code) || per_craft[ci].iter().any(|&v| v > 0.04),
            soluble: None,
        })
        .collect();
    let dom_def = RasterBand {
        id: "dominance".into(),
        name: "Dominant magic craft".into(),
        unit: "craft".into(),
        display: DisplayUnit {
            unit: "craft".into(),
            factor: 1.,
        },
        nodata: Some(0.),
        categories,
        range: Some((1., 7.)),
    };
    let dom_encoded =
        atlas_publication::heightmap::encode_field(mgrid, published_seam(map), dom_def, |i| {
            (total[i] >= 0.04 && dominant[i] > 0).then(|| f64::from(dominant[i]))
        })?;
    publish_raster(
        store,
        files,
        map,
        dom_encoded,
        "magic:dominance",
        "Dominant magic craft",
        "Magic",
    )?;

    // 2. Combined continuous intensity overlay.
    let int_def = RasterBand {
        id: "intensity".into(),
        name: "Magical field intensity".into(),
        unit: "strength".into(),
        display: DisplayUnit {
            unit: "strength".into(),
            factor: 1.,
        },
        nodata: Some(-1.),
        categories: vec![],
        range: Some((0., max_total.max(0.25))),
    };
    let int_encoded =
        atlas_publication::heightmap::encode_field(mgrid, published_seam(map), int_def, |i| {
            (total[i] >= 0.02).then_some(total[i])
        })?;
    publish_raster(
        store,
        files,
        map,
        int_encoded,
        "magic:intensity",
        "Magical field intensity",
        "Magic",
    )?;

    // 3. Per-craft intensity overlays for every craft present on this map.
    for (ci, (slug, name, _, _)) in CRAFTS.iter().enumerate() {
        let field = &per_craft[ci];
        let max_c = field.iter().copied().fold(0.0f64, f64::max);
        if max_c <= 0.02 {
            continue;
        }
        let def = RasterBand {
            id: (*slug).into(),
            name: (*name).into(),
            unit: "strength".into(),
            display: DisplayUnit {
                unit: "strength".into(),
                factor: 1.,
            },
            nodata: Some(-1.),
            categories: vec![],
            range: Some((0., max_c.max(0.25))),
        };
        let encoded =
            atlas_publication::heightmap::encode_field(mgrid, published_seam(map), def, |i| {
                (field[i] >= 0.02).then_some(field[i])
            })?;
        publish_raster(
            store,
            files,
            map,
            encoded,
            &format!("magic:{slug}"),
            name,
            "Magic",
        )?;
    }
    Ok(())
}

struct MagicCanvas<'a> {
    field: &'a mut [f64],
    grid: RasterGrid,
    mask: Option<&'a [bool]>,
}

impl MagicCanvas<'_> {
    fn splat_disk(&mut self, center: [f64; 2], reach_m: f64, strength: f64) {
        let b = self.grid.bounds;
        let w = (b.2 - b.0).max(1.);
        let h = (b.3 - b.1).max(1.);
        let cutoff = reach_m * 2.2;
        let col0 = (((center[0] - cutoff - b.0) / w) * f64::from(self.grid.width)).floor() as isize;
        let col1 = (((center[0] + cutoff - b.0) / w) * f64::from(self.grid.width)).ceil() as isize;
        let row0 =
            ((1. - (center[1] + cutoff - b.1) / h) * f64::from(self.grid.height)).floor() as isize;
        let row1 =
            ((1. - (center[1] - cutoff - b.1) / h) * f64::from(self.grid.height)).ceil() as isize;
        let c0 = col0.clamp(0, self.grid.width as isize - 1) as usize;
        let c1 = col1.clamp(0, self.grid.width as isize - 1) as usize;
        let r0 = row0.clamp(0, self.grid.height as isize - 1) as usize;
        let r1 = row1.clamp(0, self.grid.height as isize - 1) as usize;
        let inv2 = 0.5 / (reach_m * reach_m).max(1.);
        for r in r0..=r1 {
            let y = b.1 + (1. - (r as f64 + 0.5) / f64::from(self.grid.height)) * h;
            let dy = y - center[1];
            for c in c0..=c1 {
                let idx = r * self.grid.width as usize + c;
                if self.mask.is_some_and(|m| !m[idx]) {
                    continue;
                }
                let x = b.0 + ((c as f64 + 0.5) / f64::from(self.grid.width)) * w;
                let d2 = (x - center[0]).powi(2) + dy * dy;
                if d2 <= cutoff * cutoff {
                    let v = strength * (-d2 * inv2).exp();
                    if v > self.field[idx] {
                        self.field[idx] = v;
                    }
                }
            }
        }
    }

    fn splat_geometry(
        &mut self,
        k: &dyn SpatialKernel,
        geom: &Geometry,
        halo_m: f64,
        strength: f64,
    ) -> io::Result<()> {
        match geom {
            Geometry::Point { coordinates } => {
                let [x, y, _] = coordinates.coordinates();
                self.splat_disk([x, y], halo_m, strength);
            }
            Geometry::LineString { coordinates } => {
                self.splat_polyline(coordinates, halo_m, strength);
            }
            Geometry::MultiLineString { coordinates } => {
                for line in coordinates {
                    self.splat_polyline(line, halo_m, strength);
                }
            }
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. } => {
                let gb = k.bounds(geom).map_err(io::Error::other)?;
                let b = self.grid.bounds;
                let w = (b.2 - b.0).max(1.);
                let h = (b.3 - b.1).max(1.);
                if gb.2 < b.0 || gb.0 > b.2 || gb.3 < b.1 || gb.1 > b.3 {
                    return Ok(());
                }
                let prepared = k.prepare_area(geom).map_err(io::Error::other)?;
                let c0 = (((gb.0 - b.0) / w) * f64::from(self.grid.width))
                    .floor()
                    .clamp(0., f64::from(self.grid.width - 1)) as usize;
                let c1 = (((gb.2 - b.0) / w) * f64::from(self.grid.width))
                    .ceil()
                    .clamp(0., f64::from(self.grid.width - 1)) as usize;
                let r0 = ((1. - (gb.3 - b.1) / h) * f64::from(self.grid.height))
                    .floor()
                    .clamp(0., f64::from(self.grid.height - 1)) as usize;
                let r1 = ((1. - (gb.1 - b.1) / h) * f64::from(self.grid.height))
                    .ceil()
                    .clamp(0., f64::from(self.grid.height - 1)) as usize;
                for r in r0..=r1 {
                    let y = b.1 + (1. - (r as f64 + 0.5) / f64::from(self.grid.height)) * h;
                    for c in c0..=c1 {
                        let idx = r * self.grid.width as usize + c;
                        if self.mask.is_some_and(|m| !m[idx]) || self.field[idx] >= strength {
                            continue;
                        }
                        let x = b.0 + ((c as f64 + 0.5) / f64::from(self.grid.width)) * w;
                        let pt = Geometry::Point {
                            coordinates: Position::XY([x, y]),
                        };
                        if prepared.covers(&pt).map_err(io::Error::other)? {
                            self.field[idx] = strength;
                        }
                    }
                }
            }
            Geometry::MultiPoint { coordinates } => {
                for pos in coordinates {
                    let [x, y, _] = pos.coordinates();
                    self.splat_disk([x, y], halo_m, strength);
                }
            }
            Geometry::GeometryCollection { geometries } => {
                for child in geometries {
                    self.splat_geometry(k, child, halo_m, strength)?;
                }
            }
        }
        Ok(())
    }

    fn splat_polyline(&mut self, line: &[Position], halo_m: f64, strength: f64) {
        let step = (halo_m * 0.7).max(1.);
        for pair in line.windows(2) {
            let [x0, y0, _] = pair[0].coordinates();
            let [x1, y1, _] = pair[1].coordinates();
            let dist = (x1 - x0).hypot(y1 - y0);
            let n = (dist / step).ceil().max(1.) as usize;
            for i in 0..=n {
                let t = i as f64 / n as f64;
                self.splat_disk([x0 + (x1 - x0) * t, y0 + (y1 - y0) * t], halo_m, strength);
            }
        }
    }
}

/// Fast separable Gaussian smoothing (`[1, 4, 6, 4, 1] / 16`) so magic field overlays taper
/// organically like climate and geology fields instead of showing hard pixel stair-steps.
fn smooth_field(field: &mut [f64], grid: RasterGrid, mask: Option<&[bool]>) {
    const K: [f64; 5] = [1. / 16., 4. / 16., 6. / 16., 4. / 16., 1. / 16.];
    let w = grid.width as usize;
    let h = grid.height as usize;
    if w < 3 || h < 3 || !field.iter().any(|&v| v > 0.) {
        return;
    }
    let mut tmp = vec![0.0f64; field.len()];
    for r in 0..h {
        for c in 0..w {
            let idx = r * w + c;
            if mask.is_some_and(|m| !m[idx]) {
                continue;
            }
            let mut acc = 0.;
            for (ki, &wt) in K.iter().enumerate() {
                let cc = (c as isize + ki as isize - 2).clamp(0, w as isize - 1) as usize;
                acc += field[r * w + cc] * wt;
            }
            tmp[idx] = acc;
        }
    }
    for r in 0..h {
        for c in 0..w {
            let idx = r * w + c;
            if mask.is_some_and(|m| !m[idx]) {
                field[idx] = 0.;
                continue;
            }
            let mut acc = 0.;
            for (ki, &wt) in K.iter().enumerate() {
                let rr = (r as isize + ki as isize - 2).clamp(0, h as isize - 1) as usize;
                acc += tmp[rr * w + c] * wt;
            }
            field[idx] = acc;
        }
    }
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
            place_id: None,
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
        let sampled = unadapted.scale.measures(bounds, None).raster_dimensions();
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
