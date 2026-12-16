use super::{error, Draft};
use crate::{
    elevation::Evaluator,
    geology::{Geology, LocalScale},
    processes::ProcessId,
    summits::SummitWorkspace,
};
use atlas_catalogue::Closed;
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
    layers::LayerId,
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
fn form_facts(f: &crate::landforms::Form, evaluator: &Evaluator<'_>) -> Result<Value, String> {
    use crate::landforms::Framework;
    use crate::landforms::Shape;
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
                facts["volcanicState"] =
                    json!(crate::landforms::volcanic_state(*last_eruption_years));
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
fn land_facts(m: &crate::continents::Landmass) -> Value {
    use crate::continents::LandOrigin;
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
    amendments: Vec<crate::stage::Revision<Vec<Id>>>,
}
fn records(
    draft: &Draft,
    k: &dyn SpatialKernel,
    map: &MapDescriptor,
    summits: &crate::summits::Summits,
    evaluator: &Evaluator<'_>,
) -> Result<Records, String> {
    let g = &draft.geology;
    let instructions = &draft.settings.instructions;
    let names: BTreeMap<_, _> = instructions
        .inherited
        .iter()
        .chain(&instructions.declarations)
        .filter(|d| !matches!(d.placement, crate::intent::Placement::Existing { .. }))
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
    let mut publish =
        |o: crate::gazetteer::Offer, resolved_names: &BTreeMap<Id, String>| -> Result<(), String> {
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
                           subject: crate::resolution::SubjectMeta|
     -> Result<(), String> {
        // A record kept only for later processes goes no further.
        if crate::gazetteer::treatment(layer, kind) == crate::gazetteer::Treatment::Reference {
            return Ok(());
        }
        offers.push(crate::gazetteer::Offer {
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
                crate::resolution::SubjectMeta::default(),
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
            .unwrap_or_else(|| crate::resolution::SubjectMeta::default().with_place_id(m.id));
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
    let mut namer = crate::gazetteer::naming::Namer::of(k, g)?;
    let mut composed = crate::gazetteer::compose(k, offers)?;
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
fn tag_amendments(rows: &mut [MapFeature], amendments: &[crate::stage::Revision<Vec<Id>>]) {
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
    magic: Option<&crate::crafts::Magic<'_>>,
    mut add: impl FnMut(
        Id,
        &str,
        &str,
        &Geometry,
        &str,
        Value,
        crate::resolution::SubjectMeta,
    ) -> Result<(), String>,
) -> Result<(), String> {
    use crate::geography::Outcome;
    for (owner, revision) in &g.products {
        if let crate::geology::Product::Geography(product) = &revision.value {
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
    summits: &crate::summits::Summits,
    evaluator: &Evaluator<'_>,
    mut add: impl FnMut(
        Id,
        &str,
        &str,
        &Geometry,
        &str,
        Value,
        crate::resolution::SubjectMeta,
    ) -> Result<(), String>,
) -> Result<(), String> {
    use crate::resolution::{SemanticRelation, SubjectMeta};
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
    let wraps = draft.wraps();
    let subdivision = crate::scale::REGION_SUBDIVISION;
    let map = MapDescriptor {
        generator_version: Some(2),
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

/// Vector rows and their illustration are generated from the same clipped geometry.
pub struct Vectors {
    pub map: MapDescriptor,
    pub batch: PublicationBatch,
    pub illustration: Vec<u8>,
}
impl Draft {
    pub fn vectors(
        &self,
        k: &dyn SpatialKernel,
        reference: &MapRef,
        name: &str,
    ) -> io::Result<Vectors> {
        let draft = self;
        let terrain = self.geology.effective_terrain(k).map_err(error)?;
        let evaluator = terrain.evaluator(k).map_err(error)?;
        let mut workspace = SummitWorkspace::default();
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
            let empty = crate::summits::Summits::default();
            let summits = if g
                .forms()
                .map_err(error)?
                .forms
                .iter()
                .any(|f| f.kind.summited())
            {
                workspace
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
        let assets = vec![PublishedAsset {
            id: asset_id,
            media_type: "application/geo+json".into(),
            location,
            byte_length: bytes.len() as u64,
            illustration: true,
        }];

        Ok(Vectors {
            map,
            batch: PublicationBatch {
                features: rows,
                history,
                columns,
                assets,
                ..Default::default()
            },
            illustration: bytes,
        })
    }
    pub fn magic_marks(&self) -> [Vec<atlas_publication::render::Mark<'_>>; 7] {
        let g = &self.geology;
        use crate::{
            crafts::{
                AuroraCraft, BarrowCraft, CraftProduct, FireCraft, GreenwoodCraft, HallowedCraft,
                PressureCraft, SaltCraft, VeilCraft,
            },
            geography::Owned,
        };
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

        use atlas_publication::render::Mark;
        groups.map(|group| {
            let mut marks = Vec::new();
            for product in group {
                marks.extend(
                    product
                        .local_sites
                        .iter()
                        .map(|s| Mark::Site(&s.geometry, s.reach_m, s.strength)),
                );
                marks.extend(
                    product
                        .landscapes
                        .iter()
                        .map(|s| Mark::Landscape(&s.geometry, s.reach_m, s.strength)),
                );
                marks.extend(
                    product
                        .meetings
                        .iter()
                        .map(|s| Mark::Meeting(&s.geometry, s.strength)),
                );
            }
            marks
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;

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
