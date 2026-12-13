//! Static browser test fixture maps, published directly through `MapStore` and `atlas-publication`.
//! No generation process runs.
mod real_scale;
mod records;
mod town;

use atlas_catalogue::Closed;
use atlas_gis::{
    geometry::NativeGeos,
    map_files::MapFiles,
    map_store::{MapStore, SaveRequest},
    sql::Database,
};
use atlas_map::{
    authoring::choices::{cover_classes, ground_classes, AuthoringChoices},
    hexes::{fill, mark_shape, marks, widened_footprint, HexGrid, MarkSource},
    regions::{as_region, rectangle},
    spatial::SpatialKernel,
    Bounds, CreatorLayer, DisplayUnit, Geometry, HistoryEntry, Id, InspectionSection, LayerCatalog,
    LayerSource, MapColumn, MapDescriptor, MapEntity, MapFeature, MapFeatureCatalog, MapFrame,
    MapLayer, MapProperty, MapRef, MapRelation, MapSample, MapSpace, Position, PropertyType,
    PublicationBatch, PublicationState, PublishedAsset, Publisher, RasterBand, RealScale,
    RealScaleKind, RegionScale, SampleWindow, VectorSource,
};
use atlas_publication::{
    catalogue::{presets, style, FeatureTypes, Layer, MagicKind, MagicSystem},
    geotiff, heightmap,
    layers::{self, LayerId},
    raster::RasterGrid,
    HexSize, Profile,
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, io, path::Path, rc::Rc};

pub fn fixed(text: &str) -> Id {
    text.parse().expect("Fixture map identities are UUID text")
}

pub const WORLD_ID: &str = "edfcf658-e7d1-42d9-b388-9ec1fdb055f1";
pub const ISLAND_ID: &str = "1cf976e4-f403-5a35-ba6c-19d63f51c7a0";
pub const COASTAL_ID: &str = "5b1f0c2e-8f3a-4d6b-9c71-2a4e6d8f0b13";

pub struct MapSpec {
    pub reference: MapRef,
    pub parent: Option<MapRef>,
    pub name: String,
    pub profile: Profile,
    pub bounds: Bounds,
    pub spaces: Vec<MapSpace>,
    pub real_scale: Option<RealScale>,
    pub features: Vec<MapFeature>,
    pub samples: Vec<MapSample>,
    pub history: Vec<HistoryEntry>,
    pub entities: Vec<MapEntity>,
    pub terrain: Option<(RasterGrid, Vec<f32>)>,
    pub rasters: Vec<RasterSpec>,
    pub illustration: Option<Value>,
}

pub struct RasterSpec {
    pub id: String,
    pub name: String,
    pub group: Vec<String>,
    pub grid: RasterGrid,
    pub band: RasterBand,
    pub values: Vec<Option<f64>>,
}

fn main() -> io::Result<()> {
    let root = std::env::temp_dir().join(format!("atlas-ui-fixture-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(root.join("map-assets"))?;
    let result = build(&root);
    fs::remove_dir_all(&root)?;
    result
}

fn build(root: &Path) -> io::Result<()> {
    let mut maps = MapStore::open_database(Rc::new(Database::open(root.join("maps.sqlite"))?))?;
    let files = MapFiles::new(root.join("map-assets"));
    let spatial = NativeGeos::new(1e-6).map_err(io::Error::other)?;

    let world_space = fixed(WORLD_ID);
    let island_ref = MapRef {
        map_id: fixed(ISLAND_ID),
        revision: Id::from_name("published"),
    };
    let coastal_ref = MapRef {
        map_id: fixed(COASTAL_ID),
        revision: Id::from_name("captured"),
    };
    let glen_ref = MapRef {
        map_id: fixed(real_scale::CHILD),
        revision: Id::from_name("published"),
    };
    let village_ref = MapRef {
        map_id: fixed(town::VILLAGE),
        revision: Id::from_name("published"),
    };

    publish_spec(
        &mut maps,
        &files,
        &spatial,
        records::island_spec(world_space, island_ref.clone()),
    )?;
    publish_spec(
        &mut maps,
        &files,
        &spatial,
        records::coastal_spec(world_space, coastal_ref.clone(), island_ref.clone()),
    )?;
    publish_spec(
        &mut maps,
        &files,
        &spatial,
        real_scale::glen_spec(world_space, glen_ref.clone(), island_ref.clone(), &spatial)?,
    )?;
    publish_spec(
        &mut maps,
        &files,
        &spatial,
        town::village_spec(
            world_space,
            village_ref.clone(),
            island_ref.clone(),
            &spatial,
        )?,
    )?;

    for saved in [&island_ref, &glen_ref, &village_ref] {
        maps.save(
            SaveRequest {
                reference: saved.clone(),
                expected_version: None,
                navigation: maps.access().read_navigation(saved)?,
                settings: Default::default(),
            },
            "2026-11-14T00:00:00Z".into(),
        )?;
    }
    drop(maps);

    let mut out_files =
        vec![json!({"path":["maps.sqlite"], "bytes":fs::read(root.join("maps.sqlite"))?})];
    for entry in fs::read_dir(root.join("map-assets"))? {
        let entry = entry?;
        out_files.push(json!({
            "path": ["map-assets", entry.file_name().to_string_lossy()],
            "bytes": fs::read(entry.path())?,
        }));
    }
    let output =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.artifacts/browser-fixture.json");
    fs::create_dir_all(output.parent().unwrap())?;
    fs::write(
        output,
        serde_json::to_vec(&json!({
            "reference": island_ref,
            "child": coastal_ref,
            "files": out_files,
        }))?,
    )
}

pub struct FeatureSpec<'a> {
    pub id: &'a str,
    pub space_id: Id,
    pub layer: &'a str,
    pub kind: &'a str,
    pub name: &'a str,
    pub geometry: Geometry,
    pub attributes: Value,
    pub relations: Vec<MapRelation>,
    pub causes: Vec<String>,
}

pub fn make_feature(spec: FeatureSpec<'_>) -> MapFeature {
    let mut values = BTreeMap::new();
    values.insert("name".into(), json!(spec.name));
    values.insert("kind".into(), json!(spec.kind));
    if let Some(obj) = spec.attributes.as_object() {
        for (k, v) in obj {
            values.insert(k.clone(), v.clone());
        }
    }
    let layer_id = format!("vector:{}", spec.layer);
    let type_id = format!("[\"{}\",\"{}\",\"\"]", spec.layer, spec.kind);
    MapFeature {
        id: Id::from_name(spec.id),
        name: Some(spec.name.into()),
        space_id: spec.space_id,
        layer_id,
        type_id,
        kind: spec.kind.into(),
        entity_id: None,
        place_id: None,
        geometry: spec.geometry,
        footprint: None,
        profile: None,
        roles: Vec::new(),
        attributes: spec
            .attributes
            .as_object()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .collect(),
        relations: spec.relations,
        causes: spec.causes,
        catalog: MapFeatureCatalog {
            values,
            origin: "Generated geography".into(),
            map_only: false,
        },
    }
}

pub fn attach_footprints(
    features: &mut [MapFeature],
    spatial: &dyn SpatialKernel,
) -> io::Result<()> {
    for feature in features {
        if let Some(widths) = feature.attributes.get("widths") {
            if let Some(fp) = widened_footprint(&feature.geometry, Some(widths), spatial)
                .map_err(io::Error::other)?
            {
                feature.footprint = Some(as_region(fp).map_err(io::Error::other)?);
            }
        }
    }
    Ok(())
}

pub struct HexLayerSpec<'a> {
    pub owner: Id,
    pub space_id: Id,
    pub layer: &'a str,
    pub bounds: Bounds,
    pub size: HexSize,
}

pub fn build_hexes(
    spec: HexLayerSpec<'_>,
    features: &[MapFeature],
    spatial: &dyn SpatialKernel,
) -> io::Result<Vec<MapFeature>> {
    let HexLayerSpec {
        owner,
        space_id,
        layer,
        bounds,
        size,
    } = spec;
    let origin = [(bounds.0 + bounds.2) / 2.0, (bounds.1 + bounds.3) / 2.0];
    let grid =
        HexGrid::from_across_flats(size.item().across_flats, origin).map_err(io::Error::other)?;
    let hexes = grid.covering(bounds);
    let owned: Vec<(Geometry, &'static str)> = features
        .iter()
        .filter(|f| f.space_id == space_id)
        .filter_map(mark_shape)
        .collect();
    let sources: Vec<MarkSource<'_>> = owned
        .iter()
        .map(|(g, m)| MarkSource {
            geometry: g,
            mark: m,
        })
        .collect();
    let found = marks(&grid, &hexes, &sources, spatial).map_err(io::Error::other)?;
    let layer_id = format!("vector:{layer}");
    let type_id = format!("[\"{layer}\",\"hex\",\"\"]");
    Ok(hexes
        .into_iter()
        .zip(found)
        .map(|(hex, hex_marks)| {
            let mut attrs = BTreeMap::new();
            attrs.insert("q".into(), json!(hex.q));
            attrs.insert("r".into(), json!(hex.r));
            attrs.insert("marks".into(), json!(hex_marks));
            if let Some(top) = fill(&hex_marks) {
                attrs.insert("fill".into(), json!(top));
            }
            let name = format!("Hex {}, {}", hex.q, hex.r);
            let mut values = BTreeMap::new();
            values.insert("name".into(), json!(name));
            values.insert("kind".into(), json!("hex"));
            MapFeature {
                id: hex.id(owner),
                name: Some(name),
                space_id,
                layer_id: layer_id.clone(),
                type_id: type_id.clone(),
                kind: "hex".into(),
                entity_id: None,
                place_id: None,
                geometry: grid.polygon(hex),
                footprint: None,
                profile: None,
                roles: Vec::new(),
                attributes: attrs,
                relations: Vec::new(),
                causes: Vec::new(),
                catalog: MapFeatureCatalog {
                    values,
                    origin: "Generated geography".into(),
                    map_only: false,
                },
            }
        })
        .collect())
}

pub fn default_real_scale(bounds: Bounds, size: HexSize) -> RealScale {
    RealScale {
        kind: RealScaleKind::Ground,
        hex_size: size.item().entry.name.into(),
        across_flats: size.item().across_flats,
        feet: size.item().feet,
        origin: [(bounds.0 + bounds.2) / 2.0, (bounds.1 + bounds.3) / 2.0],
        triangles_per_edge: 2,
        creator_layers: vec![CreatorLayer::base()],
        edits: 0,
        site: None,
        authoring: AuthoringChoices {
            ground_classes: ground_classes(&[]),
            cover_classes: cover_classes(),
            latent_layers: Vec::new(),
        },
    }
}

pub fn surface_space(id: Id, bounds: Bounds) -> MapSpace {
    MapSpace {
        id,
        bounds,
        parent_space_id: None,
        metres_per_unit: 1.0,
        precision: 1e-6,
        periodic_width: None,
        frame: MapFrame {
            origin: [0.0, 0.0, 0.0],
            rotation: 0.0,
            floor: None,
        },
    }
}

pub fn underground_space(id: Id, parent: Id, bounds: Bounds) -> MapSpace {
    MapSpace {
        id,
        bounds,
        parent_space_id: Some(parent),
        metres_per_unit: 1.0,
        precision: 1e-6,
        periodic_width: None,
        frame: MapFrame {
            origin: [0.0, 0.0, 0.0],
            rotation: 0.0,
            floor: Some("underground".into()),
        },
    }
}

fn registry_columns(features: &[MapFeature]) -> Vec<MapColumn> {
    let mut columns = BTreeMap::new();
    for (key, label, numeric) in [
        ("name", "Name", false),
        ("type", "Type", false),
        ("population", "Settlement residents", true),
    ] {
        columns.insert(
            key.to_string(),
            MapColumn {
                key: key.into(),
                label: label.into(),
                numeric,
            },
        );
    }
    for feature in features {
        for (key, value) in &feature.catalog.values {
            let numeric = match value {
                Value::Number(_) => true,
                Value::String(_) | Value::Bool(_) => false,
                _ => continue,
            };
            columns.entry(key.clone()).or_insert_with(|| MapColumn {
                key: key.clone(),
                label: key.clone(),
                numeric,
            });
        }
    }
    columns.into_values().collect()
}

fn layer_properties(features: &[&MapFeature]) -> BTreeMap<String, MapProperty> {
    let mut properties = BTreeMap::new();
    for key in ["name", "kind"] {
        properties.insert(
            key.into(),
            MapProperty {
                kind: PropertyType::String,
            },
        );
    }
    for feature in features {
        for (key, value) in &feature.attributes {
            let kind = match value {
                Value::Number(_) => Some(PropertyType::Number),
                Value::Bool(_) => Some(PropertyType::Boolean),
                Value::String(_) => Some(PropertyType::String),
                _ => None,
            };
            if let Some(kind) = kind {
                properties
                    .entry(key.clone())
                    .or_insert(MapProperty { kind });
            }
        }
    }
    properties
}

fn classify_features(
    vocab: &BTreeMap<String, Layer>,
    features: &mut [MapFeature],
) -> BTreeMap<String, BTreeMap<String, atlas_map::MapFeatureType>> {
    let magic = [MagicSystem {
        id: "veil".into(),
        name: "Veil".into(),
        kinds: vec![MagicKind {
            id: "wild".into(),
            name: "Wandering ground".into(),
            interaction: false,
            depiction: None,
        }],
    }];
    let feature_types = FeatureTypes {
        layers: vocab,
        magic: &magic,
    };
    let mut described: BTreeMap<String, BTreeMap<String, atlas_map::MapFeatureType>> =
        BTreeMap::new();
    for layer in vocab.values() {
        described.insert(
            format!("vector:{}", layer.id),
            feature_types.available(&layer.id),
        );
    }
    for f in features {
        let short = f.layer_id.strip_prefix("vector:").unwrap_or(&f.layer_id);
        let attrs: serde_json::Map<String, Value> = f
            .attributes
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let entry = feature_types.describe(short, &f.kind, &attrs);
        f.type_id = entry.id.clone();
        f.catalog
            .values
            .insert("type".into(), json!(entry.label.clone()));
        let types = described.entry(f.layer_id.clone()).or_default();
        let ft = types.entry(entry.id.clone()).or_insert(entry);
        ft.count += 1;
        if f.footprint.is_some() {
            ft.footprints = true;
        }
    }
    described
}

fn publish_spec(
    store: &mut MapStore,
    files: &MapFiles,
    _spatial: &NativeGeos,
    mut spec: MapSpec,
) -> io::Result<()> {
    let primary_space = spec.spaces[0].id;
    let underground = spec
        .spaces
        .iter()
        .find(|s| s.frame.floor.as_deref() == Some("underground"))
        .map(|s| s.id);
    let below = |id: &str| LayerId::of(id).is_some_and(|l| l.item().underground);
    let mut vocab = layers::builtin();
    vocab.retain(|id, layer| {
        layer.profiles.contains(&spec.profile)
            && layer.vector()
            && (!below(id) || underground.is_some())
    });
    let mut described = classify_features(&vocab, &mut spec.features);

    let mut vector_layers = Vec::new();
    let mut assets = Vec::new();
    for layer in vocab.values() {
        let layer_id = format!("vector:{}", layer.id);
        let space_id = if below(&layer.id) {
            underground.unwrap_or(primary_space)
        } else {
            primary_space
        };
        let layer_features: Vec<&MapFeature> = spec
            .features
            .iter()
            .filter(|f| f.layer_id == layer_id)
            .collect();
        let asset = write_geojson(files, &spec.reference, &layer_id, &layer_features)?;
        let feature_types: Vec<_> = described
            .remove(&layer_id)
            .unwrap_or_default()
            .into_values()
            .collect();
        let properties = layer_properties(&layer_features);
        vector_layers.push(MapLayer {
            id: layer_id,
            name: layer.name.clone(),
            space_id,
            bounds: spec.bounds,
            attribution: Vec::new(),
            catalog: LayerCatalog {
                path: vec![layer.name.clone()],
                common: true,
                feature_types,
                default_style: Some(style(layer)),
                presets: presets(layer),
                properties,
                examples: Vec::new(),
                geometries: Vec::new(),
            },
            source: LayerSource::Vector(VectorSource {
                asset_id: asset.id.clone(),
                media_type: "application/geo+json".into(),
            }),
        });
        assets.push(asset);
    }
    if let Some(collection) = spec.illustration {
        assets.push(write_illustration(files, &spec.reference, &collection)?);
    }

    let Bounds(w, s, e, n) = spec.bounds;
    let profile_name = match spec.profile {
        Profile::World => "world",
        Profile::Region => "region",
        Profile::Local => "local",
        Profile::Site => "site",
        Profile::Interior => "interior",
    };
    let descriptor = MapDescriptor {
        reference: spec.reference.clone(),
        world_id: fixed(WORLD_ID),
        name: spec.name,
        primary_space_id: primary_space,
        profile: profile_name.into(),
        region_scale: RegionScale {
            level: if spec.profile == Profile::Region {
                1
            } else {
                0
            },
            next_area: (e - w) * (n - s) / 25.0,
            subdivision: 25.0,
            minimum_width: 1e-6,
            enabled: spec.profile != Profile::Local,
        },
        footprint: as_region(rectangle(spec.bounds)).map_err(io::Error::other)?,
        bounds: spec.bounds,
        spaces: spec.spaces,
        parent: spec.parent,
        state: PublicationState::Incomplete,
        layers: vector_layers,
        real_scale: spec.real_scale,
    };

    let columns = registry_columns(&spec.features);
    store.begin(&descriptor, None, false)?;
    store.append(
        &spec.reference,
        PublicationBatch {
            features: spec.features,
            samples: spec.samples,
            history: spec.history,
            entities: spec.entities,
            columns,
            assets,
        },
    )?;

    if let Some((grid, heights)) = spec.terrain {
        let mut encoded = heightmap::encode(grid, &heights, None)?;
        let asset = write_tiff(files, &spec.reference, "terrain", &encoded.bytes)?;
        encoded.source.asset_id = asset.id.clone();
        let layer = raster_layer(
            "terrain",
            "Elevation",
            vec!["Terrain".into()],
            primary_space,
            spec.bounds,
            encoded.source,
        );
        store.add_layers(&spec.reference, &[layer], asset)?;
    }

    for raster in spec.rasters {
        let mut encoded =
            heightmap::encode_field(raster.grid, geotiff::Seam::Open, raster.band, |i| {
                raster.values[i]
            })?;
        let asset = write_tiff(files, &spec.reference, &raster.id, &encoded.bytes)?;
        encoded.source.asset_id = asset.id.clone();
        let layer = raster_layer(
            &raster.id,
            &raster.name,
            raster.group,
            primary_space,
            spec.bounds,
            encoded.source,
        );
        store.add_layers(&spec.reference, &[layer], asset)?;
    }

    store.finish(&spec.reference)
}

fn raster_layer(
    id: &str,
    name: &str,
    path: Vec<String>,
    space_id: Id,
    bounds: Bounds,
    source: atlas_map::RasterSource,
) -> MapLayer {
    MapLayer {
        id: id.into(),
        name: name.into(),
        space_id,
        bounds,
        attribution: Vec::new(),
        catalog: LayerCatalog {
            path,
            common: true,
            feature_types: Vec::new(),
            default_style: None,
            presets: Vec::new(),
            properties: BTreeMap::new(),
            examples: Vec::new(),
            geometries: Vec::new(),
        },
        source: LayerSource::Raster(source),
    }
}

fn write_geojson(
    files: &MapFiles,
    reference: &MapRef,
    layer_id: &str,
    features: &[&MapFeature],
) -> io::Result<PublishedAsset> {
    let collection = json!({
        "type": "FeatureCollection",
        "features": features.iter().map(|f| {
            let mut props = serde_json::Map::new();
            for (k, v) in &f.attributes {
                props.insert(k.clone(), v.clone());
            }
            props.insert("name".into(), json!(f.name));
            props.insert("kind".into(), json!(f.kind));
            props.insert("layerId".into(), json!(f.layer_id));
            props.insert("spaceId".into(), json!(f.space_id));
            json!({
                "type": "Feature",
                "id": f.id,
                "geometry": f.geometry,
                "properties": props,
            })
        }).collect::<Vec<_>>(),
    });
    let bytes = serde_json::to_vec(&collection)?;
    let location = format!("{}.json", uuid::Uuid::new_v4());
    files.ensure_directory()?;
    fs::write(files.path(&location)?, &bytes)?;
    Ok(PublishedAsset {
        id: format!("{}:{layer_id}", reference.map_id),
        media_type: "application/geo+json".into(),
        location,
        byte_length: bytes.len() as u64,
        illustration: false,
    })
}

fn write_illustration(
    files: &MapFiles,
    reference: &MapRef,
    collection: &Value,
) -> io::Result<PublishedAsset> {
    let bytes = serde_json::to_vec(collection)?;
    let location = format!("{}.json", uuid::Uuid::new_v4());
    files.ensure_directory()?;
    fs::write(files.path(&location)?, &bytes)?;
    Ok(PublishedAsset {
        id: format!("{}:illustration:water", reference.map_id),
        media_type: "application/geo+json".into(),
        location,
        byte_length: bytes.len() as u64,
        illustration: true,
    })
}

fn write_tiff(
    files: &MapFiles,
    reference: &MapRef,
    layer_id: &str,
    bytes: &[u8],
) -> io::Result<PublishedAsset> {
    let location = format!("{}.tif", uuid::Uuid::new_v4());
    files.ensure_directory()?;
    fs::write(files.path(&location)?, bytes)?;
    Ok(PublishedAsset {
        id: format!("{}:{layer_id}", reference.map_id),
        media_type: geotiff::MEDIA_TYPE.into(),
        location,
        byte_length: bytes.len() as u64,
        illustration: false,
    })
}

pub fn scalar_band(
    name: &str,
    unit: &str,
    display_unit: &str,
    display_factor: f64,
    range: Option<(f64, f64)>,
) -> RasterBand {
    RasterBand {
        id: "value".into(),
        name: name.into(),
        unit: unit.into(),
        display: DisplayUnit {
            unit: display_unit.into(),
            factor: display_factor,
        },
        nodata: None,
        range,
        categories: Vec::new(),
    }
}

pub fn sample_grid(
    space_id: Id,
    bounds: Bounds,
    cols: usize,
    rows: usize,
    layer_name: &str,
    thickness: &str,
) -> Vec<MapSample> {
    let dx = (bounds.2 - bounds.0) / cols as f64;
    let dy = (bounds.3 - bounds.1) / rows as f64;
    let mut out = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            let idx = r * cols + c;
            let w = bounds.0 + c as f64 * dx;
            let s = bounds.1 + r as f64 * dy;
            let e = w + dx;
            let n = s + dy;
            let id = format!("0:cell:{idx}");
            let mut rec = BTreeMap::new();
            rec.insert("Formed".into(), json!("epoch 0"));
            rec.insert("Fractured".into(), json!("0%"));
            rec.insert("Layer, top first".into(), json!(layer_name));
            rec.insert("Strength".into(), json!("0"));
            rec.insert("Thickness".into(), json!(thickness));
            out.push(MapSample {
                id: id.clone(),
                space_id,
                footprint: as_region(rectangle(Bounds(w, s, e, n))).expect("rect region"),
                window: SampleWindow {
                    bounds: Bounds(w, s, e, n),
                    closed_east: c + 1 == cols,
                    closed_north: r + 1 == rows,
                },
                cell_span: dx.max(dy),
                center: Position::xy((w + e) / 2.0, (s + n) / 2.0),
                measure: dx * dy,
                active: true,
                sections: vec![InspectionSection {
                    id: format!("{id}:ground-column"),
                    title: "Under this ground".into(),
                    records: vec![rec],
                }],
            });
        }
    }
    out
}
