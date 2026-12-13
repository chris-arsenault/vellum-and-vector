//! A map's report, read from its published GIS storage through the map service: the map's
//! description, every published kind with its count, and pictures in which the land, water,
//! fields, plots, ways and buildings are drawn at their real size.
use crate::{
    client::Server,
    picture::{Canvas, Extent, Frame, Point},
    write_json,
};
use atlas_map::{Geometry, MapFeature, MapRef};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, io, path::Path};

pub const BACKGROUND: &str = "#d9ddc7";
pub const FIELD: (&str, &str) = ("#d4c9a5", "#b3a682");
pub const PLOT: (&str, &str) = ("#e7ddbf", "#ae9f81");
pub const STREET: &str = "#82796b";
pub const FOOTPATH: &str = "#866e53";
pub const BUILDING_EDGE: &str = "#65584f";
/// Roof colour by a building's function: residential, civic or economic.
pub fn roof(function: &str) -> &'static str {
    match function {
        "civic" => "#587689",
        "economic" => "#bc883a",
        _ => "#ab6e58",
    }
}

#[derive(Deserialize)]
struct Page {
    items: Vec<MapFeature>,
    next: Option<String>,
}
/// Visits every feature of one space, optionally only those of the given layers.
pub fn features(
    server: &Server,
    reference: &MapRef,
    space: &str,
    layers: Option<&[&str]>,
    mut visit: impl FnMut(MapFeature),
) -> io::Result<()> {
    let mut cursor: Option<String> = None;
    loop {
        let page: Page = server.call(
            "maps/read",
            &json!({"method": "features", "args": [
                reference,
                {"spaceId": space, "layerIds": layers, "cursor": cursor},
            ]}),
        )?;
        page.items.into_iter().for_each(&mut visit);
        match page.next {
            Some(next) => cursor = Some(next),
            None => return Ok(()),
        }
    }
}

const WATER: &str = "#8fb1cf";
const PICTURE: u32 = 2000;
/// Width in metres of a city-scale overview frame minimum.
const CENTRE: f64 = 1_500.;
/// Width in metres of the street-level close-up centred on a town's buildings.
const STREET_CENTRE: f64 = 450.;
/// Minimum width in metres of a whole-town street picture.
const TOWN_MIN_SPAN: f64 = 250.;

/// What the map pictures draw, in drawing order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Layer {
    Water,
    River,
    Field,
    /// A city block, coloured by its use.
    Block,
    CityGround,
    CityTract,
    Park,
    Plot,
    Square,
    Footpath,
    Way,
    Wall,
    District,
    /// Major routes often follow district edges. Keep their carriageways visible.
    Avenue,
    CityDistrict,
    Building,
    /// A point place: a landmark or major work, marked at a fixed size in pixels.
    Mark,
}
/// A city block's colour by its use; the rest of a city map's kinds are drawn by kind.
fn block_colour(use_: &str) -> &'static str {
    match use_ {
        "residential" => "#d9a77f",
        "business" => "#c2553f",
        "civic" => "#7a68b0",
        _ => "#c8c08a",
    }
}
struct Drawn {
    arterial_strength: Option<f64>,
    layer: Layer,
    geometry: Geometry,
    footprint: Option<Geometry>,
    symbol_width: f64,
    width: f64,
    footpath_wear: Option<f64>,
    colour: &'static str,
    raw_regional_way: bool,
}
type Symbol = (Layer, f64, &'static str);

fn course_symbol(feature: &MapFeature, real_scale: bool) -> Option<Symbol> {
    let mean_width = |fallback: f64| {
        if let Some(width) = feature.attributes.get("widthM").and_then(Value::as_f64) {
            return width;
        }
        feature
            .attributes
            .get("widths")
            .and_then(Value::as_array)
            .map(|w| w.iter().filter_map(Value::as_f64).collect::<Vec<_>>())
            .filter(|w| !w.is_empty())
            .map_or(fallback, |w| w.iter().sum::<f64>() / w.len() as f64)
    };
    Some(match feature.kind.as_str() {
        "millrace" => (Layer::River, mean_width(2.), WATER),
        "river" | "stream" | "canal" if real_scale => (Layer::River, mean_width(8.), WATER),
        "river" | "stream" | "canal" => (Layer::River, 8., WATER),
        "street"
            if feature.attributes.get("roadClass").and_then(Value::as_str)
                == Some("mainStreet") =>
        {
            (Layer::Avenue, mean_width(8.), "#f4d69b")
        }
        "street" if real_scale => (Layer::Way, mean_width(6.0), "#f1e6cd"),
        "lane" if real_scale => (Layer::Way, mean_width(3.8), "#d8cbb0"),
        "alley" if real_scale => {
            let stairs = feature
                .attributes
                .get("stairs")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            (
                Layer::Way,
                mean_width(2.2),
                if stairs { "#7e6a50" } else { "#b8a88a" },
            )
        }
        "track" if real_scale => (Layer::Way, mean_width(2.6), "#9c8a65"),
        "street" | "lane" => (Layer::Way, mean_width(6.), STREET),
        "trail" | "track" | "alley" => (Layer::Way, mean_width(2.5), "#a08f6a"),
        "footpath" => (Layer::Footpath, mean_width(1.5), FOOTPATH),
        "road" => (Layer::Way, mean_width(8.), "#8a7350"),
        "thoroughfare" if real_scale => (Layer::Avenue, mean_width(9.0), "#f3d18a"),
        "thoroughfare" => match feature.attributes.get("class").and_then(Value::as_str) {
            Some("Avenue" | "Approach" | "Civic approach") => {
                (Layer::Avenue, mean_width(12.), "#fff1cf")
            }
            _ => (Layer::Way, mean_width(6.), "#f4e5c9"),
        },
        _ => return None,
    })
}

fn urban_ground_colour(feature: &MapFeature, real_scale: bool) -> &'static str {
    let ground_use = feature.attributes.get("groundUse").and_then(Value::as_str);
    let (city, street) = match ground_use {
        Some("Crowded housing") => ("#aa7557", "#d9c6b399"),
        Some("Garden housing") => ("#b9c69b", "#dce0c699"),
        Some("Trade frontage") => ("#c8915d", "#e1ceb399"),
        Some("Working ground") => ("#aaa394", "#d7d2c499"),
        Some("Civic precinct") => ("#ad9cb4", "#d9d0cc99"),
        Some("Common ground") => ("#c4d1b7", "#c4d1b799"),
        _ => ("#debf9c", "#e3d8c599"),
    };
    if real_scale {
        street
    } else {
        city
    }
}

fn feature_symbol(feature: &MapFeature, real_scale: bool) -> Option<Symbol> {
    Some(match feature.kind.as_str() {
        "park" => (Layer::Park, 0., "#a8bd90"),
        "square" => {
            let label = feature
                .name
                .as_deref()
                .or_else(|| feature.attributes.get("name").and_then(Value::as_str));
            match label {
                Some("Common green") => (Layer::Park, 0., "#a9be8e"),
                Some("Grove clearing") => (Layer::Park, 0., "#8ead79"),
                _ => (Layer::Square, 0., "#ece5cf"),
            }
        }
        "ocean" | "sea" | "lake" | "pool" | "lagoon" | "reservoir" | "channel-surface" => {
            (Layer::Water, 0., WATER)
        }
        "field" | "pasture" | "orchard" => (Layer::Field, 0., FIELD.0),
        "yard" | "house-lot" | "work-yard" | "trading-lot" | "civic-lot" | "court"
        | "farmstead" => (Layer::Plot, 0., PLOT.0),
        "garden" | "common" => (Layer::Plot, 0., "#beceaa"),
        "city-tract" => (Layer::CityTract, 0., tract_colour(feature, real_scale)),
        "urbanGround" => (
            Layer::CityGround,
            0.,
            urban_ground_colour(feature, real_scale),
        ),
        "cityBlock" if real_scale => (Layer::Block, 0., "#ddd7be"),
        "cityBlock" => (
            Layer::Block,
            0.,
            block_colour(
                feature
                    .attributes
                    .get("use")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            ),
        ),
        "cityWall" => (Layer::Wall, 8., "#3b2f28"),
        "district" if real_scale => (Layer::District, 1., "#627679"),
        "district" => (Layer::CityDistrict, 1., "#334f64"),
        "cityGate" => (Layer::Mark, 3., "#584335"),
        "majorWork" => (Layer::Mark, 14., "#1d1d1d"),
        "cityPlace" => (Layer::Mark, 4., "#853c55"),
        "market" | "meeting-ground" => (Layer::Square, 0., "#ece2c6"),
        "shrine" | "school" | "watchhouse" | "public-workshop" | "mill" | "well" | "sanitation"
        | "craft-ward" => (
            Layer::Mark,
            5.,
            match feature.kind.as_str() {
                "shrine" | "school" | "watchhouse" => "#3e5f8a",
                "well" => "#2f7fa3",
                "sanitation" => "#6b7b57",
                "craft-ward" => "#7b4b94",
                _ => "#8b5a2b",
            },
        ),
        "house" => (Layer::Building, 0., roof("residential")),
        "shop" | "inn" | "warehouse" | "workshop" => (Layer::Building, 0., roof("economic")),
        "institution" => (Layer::Building, 0., roof("civic")),
        "building" => (
            Layer::Building,
            0.,
            roof(
                feature
                    .attributes
                    .get("buildingFunction")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            ),
        ),
        _ => return course_symbol(feature, real_scale),
    })
}

fn tract_colour(feature: &MapFeature, real_scale: bool) -> &'static str {
    let demand = feature.attributes.get("demand");
    let palette = if real_scale {
        [
            ("housing", "#d6b79d88"),
            ("work", "#aaa39488"),
            ("trade", "#cb986b88"),
            ("civic", "#b3a5ba88"),
            ("green", "#b9c69b88"),
        ]
    } else {
        [
            ("housing", "#d6b79d"),
            ("work", "#aaa394"),
            ("trade", "#cb986b"),
            ("civic", "#b3a5ba"),
            ("green", "#b9c69b"),
        ]
    };
    palette
        .into_iter()
        .filter_map(|(use_, colour)| Some((demand?.get(use_)?.as_f64()?, colour)))
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(
            if real_scale { "#debf9c88" } else { "#debf9c" },
            |(_, colour)| colour,
        )
}

fn drawn(feature: &MapFeature, real_scale: bool) -> Option<Drawn> {
    let (layer, width, colour) = feature_symbol(feature, real_scale)?;
    Some(Drawn {
        footprint: if real_scale && matches!(layer, Layer::River | Layer::Way | Layer::Avenue) {
            feature
                .footprint
                .as_ref()
                .map(atlas_map::regions::as_geometry)
        } else {
            None
        },
        symbol_width: match feature
            .attributes
            .get("roadClass")
            .and_then(Value::as_str)
            .unwrap_or(feature.kind.as_str())
        {
            "mainStreet" | "thoroughfare" => 2.2,
            "road" | "street" => 1.5,
            "lane" => 0.95,
            "track" | "trail" => 0.75,
            "alley" => 0.58,
            _ => 0.7,
        },
        arterial_strength: feature
            .attributes
            .get("arterialStrength")
            .and_then(Value::as_f64),
        layer,
        geometry: feature.geometry.clone(),
        footpath_wear: feature.attributes.get("wear").and_then(Value::as_f64),
        width,
        colour,
        raw_regional_way: real_scale
            && (matches!(feature.kind.as_str(), "road" | "trail")
                || (feature.kind == "track" && !feature.attributes.contains_key("from"))),
    })
}
fn draw(canvas: &mut Canvas, things: &[Drawn]) {
    for thing in things {
        draw_feature(canvas, thing);
    }
}
fn draw_feature(canvas: &mut Canvas, thing: &Drawn) {
    match thing.layer {
        Layer::Park | Layer::Water => canvas.fill(&thing.geometry, thing.colour, None),
        Layer::Footpath => canvas.footpath(
            &crate::picture::parts(&thing.geometry),
            thing.width,
            thing.footpath_wear,
        ),
        Layer::River | Layer::Way => draw_course(canvas, thing, thing.symbol_width),
        Layer::Wall => canvas.outline(&thing.geometry, thing.width, 2., thing.colour),
        Layer::District => canvas.outline(&thing.geometry, thing.width, 1.2, thing.colour),
        Layer::CityDistrict => canvas.outline(&thing.geometry, thing.width, 1.2, thing.colour),
        Layer::Avenue => {
            let face = thing
                .arterial_strength
                .map_or(thing.symbol_width.max(1.6), |s| 0.8 + 2.8 * s);
            if thing.footprint.is_none() {
                canvas.outline(&thing.geometry, thing.width + 2., face + 1.2, "#80694e");
            }
            draw_course(canvas, thing, face);
        }
        Layer::CityGround => canvas.fill(&thing.geometry, thing.colour, None),
        Layer::Block | Layer::CityTract => {
            canvas.fill(&thing.geometry, thing.colour, Some((PLOT.1, 0.6)))
        }
        Layer::Mark => {
            if matches!(
                thing.geometry,
                Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
            ) {
                let mut ext = Extent::default();
                ext.include_geometry(&thing.geometry);
                let [w, s, e, n] = ext.0;
                if w.is_finite() {
                    let center = Geometry::Point {
                        coordinates: atlas_map::Position::xy((w + e) / 2., (s + n) / 2.),
                    };
                    canvas.mark(&center, thing.width, thing.colour);
                }
            } else {
                canvas.mark(&thing.geometry, thing.width, thing.colour);
            }
        }
        Layer::Field => canvas.fill(&thing.geometry, thing.colour, Some((FIELD.1, 0.6))),
        Layer::Plot | Layer::Square => {
            canvas.fill(&thing.geometry, thing.colour, Some((PLOT.1, 0.6)))
        }
        Layer::Building => canvas.fill(&thing.geometry, thing.colour, Some((BUILDING_EDGE, 0.6))),
    }
}

fn draw_course(canvas: &mut Canvas, thing: &Drawn, symbol_width: f64) {
    if let Some(area) = &thing.footprint {
        let road = matches!(thing.layer, Layer::Way | Layer::Avenue);
        canvas.fill(area, thing.colour, road.then_some(("#897454", 0.6)));
        if canvas.pixels(thing.width) < symbol_width {
            if road {
                canvas.outline(&thing.geometry, 0., symbol_width + 0.8, "#897454");
            }
            canvas.outline(&thing.geometry, 0., symbol_width, thing.colour);
        }
    } else {
        canvas.outline(&thing.geometry, thing.width, symbol_width, thing.colour);
    }
}

/// A town's buildings: how many, how many have a street address, and where they stand.
#[derive(Default)]
struct Town {
    buildings: usize,
    addressed: usize,
    extent: Extent,
    sum: [f64; 2],
}
/// True when `kind` is a published building (V2 typed premises or legacy `building`).
fn is_v2_building_kind(kind: &str) -> bool {
    matches!(
        kind,
        "house" | "shop" | "workshop" | "inn" | "warehouse" | "institution"
    )
}
/// A building counted into its settlement's street-map summary and extent.
fn count_building(towns: &mut Vec<(String, Town)>, feature: &MapFeature, fallback_name: &str) {
    let attribute = |name: &str| feature.attributes.get(name);
    let v2 = is_v2_building_kind(&feature.kind);
    let legacy = feature.kind == "building"
        && attribute("occupation")
            .and_then(Value::as_f64)
            .is_some_and(|o| o > 0.);
    if !v2 && !legacy {
        return;
    }
    let settlement = attribute("settlement")
        .and_then(Value::as_str)
        .unwrap_or(fallback_name);
    let index = match towns.iter().position(|(name, _)| name == settlement) {
        Some(index) => index,
        None => {
            towns.push((settlement.to_owned(), Town::default()));
            towns.len() - 1
        }
    };
    let town = &mut towns[index].1;
    town.buildings += 1;
    let has_v2_address = attribute("route").is_some_and(|v| !v.is_null())
        && attribute("entrance").is_some_and(|v| !v.is_null());
    let has_legacy_address = attribute("address").is_some_and(|a| !a.is_null())
        && atlas_map::authoring::street_of(feature).is_some();
    if has_v2_address || has_legacy_address {
        town.addressed += 1;
    }
    let mut extent = Extent::default();
    extent.include_geometry(&feature.geometry);
    let [w, s, e, n] = extent.0;
    town.extent.include([w, s]);
    town.extent.include([e, n]);
    town.sum[0] += (w + e) / 2.;
    town.sum[1] += (s + n) / 2.;
}

/// Writes `map.json`, `summary.txt` and the map pictures into `directory`.
/// A realm or an event the people suffered, as one line for reading a world's history at a
/// glance.
fn annal(feature: &MapFeature) -> Option<String> {
    let attribute = |name: &str| feature.attributes.get(name);
    let text = |name: &str| attribute(name).and_then(Value::as_str);
    let number = |name: &str| attribute(name).and_then(Value::as_f64).unwrap_or(0.);
    match feature.kind.as_str() {
        "sovereignty" => Some(format!(
            "  realm {}{}",
            feature.name.as_deref().unwrap_or("unnamed"),
            text("status").map_or_else(String::new, |s| format!(" ({s})"))
        )),
        "settlement" if number("goodsTradedPerYear") > 0.0 => Some(format!(
            "  town {} trades {} goods a year",
            feature.name.as_deref().unwrap_or("unnamed"),
            number("goodsTradedPerYear")
        )),
        "societyEvent" => Some(format!(
            "  {} at {}: {} died, {} fled{}",
            text("eventKind").unwrap_or("event"),
            text("era").unwrap_or("?"),
            number("casualties"),
            number("displaced"),
            if attribute("refugeAt").is_some_and(|r| !r.is_null()) {
                " to a town"
            } else {
                ""
            }
        )),
        _ => None,
    }
}
type KindCounts = BTreeMap<(String, String), Vec<(String, usize)>>;

pub fn report(server: &Server, reference: &MapRef, directory: &Path) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    let map: Value = server.call("maps/read", &json!({"method": "open", "args": [reference]}))?;
    write_json(&directory.join("map.json"), &map)?;
    let bounds: [f64; 4] = serde_json::from_value(map["bounds"].clone())?;
    let [w, s, e, n] = bounds;
    let map_name = text(&map["name"]);
    let mut lines = vec![
        format!("{map_name}  {}", serde_json::to_string(reference)?),
        format!("{:.2} × {:.2} km", (e - w) / 1000., (n - s) / 1000.),
    ];
    let spaces = map["spaces"].as_array().cloned().unwrap_or_default();
    let primary = text(&map["primarySpaceId"]);
    let real_scale = !map["realScale"].is_null();
    // hpc-exempt: published kind counts by space and layer, each in first-seen order.
    let mut counts = KindCounts::new();
    // hpc-exempt: towns by name, in first-seen order of their buildings.
    let mut towns = Vec::<(String, Town)>::new();
    let mut things = Vec::new();
    let mut has_refined_approach = false;
    let mut exposures = Vec::new();
    let mut annals = Vec::new();
    // A city map's blocks and districts, for a picture framed on the city.
    let mut city: Option<Extent> = None;
    // hpc-exempt: the area features of each layer drawn on its own over the relief.
    let mut layered = BTreeMap::<String, Vec<(String, Geometry)>>::new();
    for space in &spaces {
        let id = text(&space["id"]);
        features(server, reference, &id, None, |feature| {
            let kinds = counts
                .entry((feature.space_id.to_string(), feature.layer_id.clone()))
                .or_default();
            match kinds.iter_mut().find(|(kind, _)| *kind == feature.kind) {
                Some((_, count)) => *count += 1,
                None => kinds.push((feature.kind.clone(), 1)),
            }
            if id != primary {
                return;
            }
            if matches!(feature.kind.as_str(), "cityBlock" | "district") {
                city.get_or_insert_with(Extent::default)
                    .include_geometry(&feature.geometry);
            }
            annals.extend(annal(&feature));
            count_building(&mut towns, &feature, &map_name);
            let layer = feature.layer_id.trim_start_matches("vector:");
            record_layer_feature(&feature, layer, &mut layered);
            if feature
                .attributes
                .get("refinedApproach")
                .and_then(Value::as_bool)
                == Some(true)
            {
                has_refined_approach = true;
            }
            things.extend(drawn(&feature, real_scale));
            if matches!(feature.kind.as_str(), "outcrop" | "ledge") {
                exposures.push((feature.kind, feature.geometry));
            }
        })?;
    }
    for (name, town) in &towns {
        lines.push(format!(
            "{name}: {} of {} occupied buildings have a street address",
            town.addressed, town.buildings
        ));
    }
    list_layers(&map, &spaces, &counts, &mut lines);
    if !annals.is_empty() {
        lines.push("\nRealms and events:".into());
        lines.extend(annals);
    }
    let summary = lines.join("\n");
    fs::write(directory.join("summary.txt"), summary.clone() + "\n")?;
    println!("{summary}");
    if has_refined_approach {
        things.retain(|thing| !thing.raw_regional_way);
    }
    things.sort_by_key(|thing| thing.layer);
    let frame = Frame::around(bounds, 4. / 3., if real_scale { 0.04 } else { 0. }, 0.);
    let layers = map["layers"].as_array().cloned().unwrap_or_default();
    let geology = layers.iter().any(|l| {
        l["attribution"].as_array().is_some_and(|a| {
            a.iter()
                .any(|v| v == "Continental geology V2" || v == "Local geology V2")
        })
    });
    let mut written = vec![];
    let mut town_relief = None;
    let overview = if let Some(layer) = layers.iter().find(|l| geology && l["id"] == "terrain") {
        let layer = serde_json::from_value::<atlas_map::MapLayer>(layer.clone())?;
        let relief = surface_image(server, reference, &layer, map["profile"] == "local")?;
        let footprint: Geometry = serde_json::from_value(map["footprint"].clone())?;
        let base = || -> io::Result<Canvas> {
            let mut canvas = Canvas::new(
                PICTURE,
                Frame::around(bounds, (e - w) / (n - s), 0., 0.),
                BACKGROUND,
            )?;
            canvas.surface(&relief, layer.bounds, &footprint);
            Ok(canvas)
        };
        let mut canvas = base()?;
        if let Some(hydro) = layered.get("hydrology") {
            draw_map_hydrology(&mut canvas, hydro);
        }
        draw_exposures(&mut canvas, &exposures);
        let path = directory.join("map.png");
        canvas.save(&path)?;
        written.extend(layer_pictures(&base, &layered, directory)?);
        town_relief = Some((relief, layer.bounds, footprint));
        path.display().to_string()
    } else {
        picture(&things, frame, directory, "map.png")?
    };
    written.insert(0, overview);
    if let Some(city) = city {
        written.extend(city_pictures(
            server, reference, &map, city, &things, directory,
        )?);
    }
    // The town with the most buildings, whole and at its centre.
    if let Some((_, town)) = towns.iter().max_by_key(|(_, town)| town.buildings) {
        let centre: Point = [
            town.sum[0] / town.buildings as f64,
            town.sum[1] / town.buildings as f64,
        ];
        let town_picture = |f: Frame, file: &str| -> io::Result<String> {
            let mut canvas = Canvas::new(PICTURE, f, BACKGROUND)?;
            if let Some((relief, relief_bounds, footprint)) = &town_relief {
                canvas.surface(relief, *relief_bounds, footprint);
            }
            draw(&mut canvas, &things);
            let path = directory.join(file);
            canvas.save(&path)?;
            Ok(path.display().to_string())
        };
        written.push(town_picture(
            Frame::around(town.extent.0, 4. / 3., 0.08, TOWN_MIN_SPAN),
            "town.png",
        )?);
        written.push(town_picture(
            Frame::centred(centre, STREET_CENTRE, 4. / 3.),
            "town-centre.png",
        )?);
    }
    println!("\nWritten to {}", directory.display());
    for path in written {
        println!("picture {path}");
    }
    Ok(())
}
fn record_layer_feature(
    feature: &MapFeature,
    layer: &str,
    layered: &mut BTreeMap<String, Vec<(String, Geometry)>>,
) {
    if layer == "cultures" {
        let (bucket, tag) = match feature.kind.as_str() {
            "language-region" | "language-branch" | "common-tongue" => {
                let voice = feature
                    .attributes
                    .get("voice")
                    .and_then(Value::as_str)
                    .unwrap_or(&feature.kind);
                (
                    "languages",
                    format!("{}:{voice}:{}", feature.kind, feature.id),
                )
            }
            "faith-region" => {
                let dev = feature
                    .attributes
                    .get("devotion")
                    .and_then(Value::as_str)
                    .unwrap_or("faith");
                ("faiths", format!("{dev}:{}", feature.id))
            }
            _ => ("cultures", format!("{}:{}", feature.kind, feature.id)),
        };
        layered
            .entry(bucket.to_owned())
            .or_default()
            .push((tag, feature.geometry.clone()));
    } else if matches!(layer, "rivers" | "lakes" | "ice") {
        let tag = match feature.kind.as_str() {
            "river" | "stream" | "canal" => {
                let hierarchy = feature
                    .attributes
                    .get("hierarchy")
                    .and_then(Value::as_str)
                    .unwrap_or(if feature.kind == "stream" {
                        "stream"
                    } else {
                        "minor"
                    });
                let regime = feature
                    .attributes
                    .get("regime")
                    .and_then(Value::as_str)
                    .unwrap_or("perennial");
                let width_m = feature
                    .attributes
                    .get("widthM")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                format!("river:{hierarchy}:{regime}:{width_m:.2}")
            }
            "lake" => {
                let hierarchy = feature
                    .attributes
                    .get("hierarchy")
                    .and_then(Value::as_str)
                    .unwrap_or("minor");
                let saline = feature
                    .attributes
                    .get("saline")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                format!("lake:{hierarchy}:{saline}")
            }
            _ => feature.kind.clone(),
        };
        layered
            .entry("hydrology".to_owned())
            .or_default()
            .push((tag, feature.geometry.clone()));
    } else if LAYER_PICTURES.contains(&layer) {
        let tag = if layer == "settlements" {
            let status = feature
                .attributes
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("inhabited");
            let order = feature
                .attributes
                .get("order")
                .and_then(Value::as_str)
                .unwrap_or(&feature.kind);
            format!("{status}:{order}")
        } else if layer == "magic" {
            let system = feature
                .attributes
                .get("system")
                .and_then(Value::as_str)
                .unwrap_or("magic");
            let reach = feature
                .attributes
                .get("reachMetres")
                .and_then(Value::as_f64)
                .unwrap_or(0.);
            format!("{system}:{}:{reach:.0}", feature.kind)
        } else {
            feature.kind.clone()
        };
        layered
            .entry(layer.to_owned())
            .or_default()
            .push((tag, feature.geometry.clone()));
    }
}

/// Each layer's area features drawn on their own over the relief `base`, one picture a
/// layer, coloured by kind.
fn layer_pictures(
    base: &dyn Fn() -> io::Result<Canvas>,
    layered: &BTreeMap<String, Vec<(String, Geometry)>>,
    directory: &Path,
) -> io::Result<Vec<String>> {
    let mut written = vec![];
    for (id, features) in layered {
        let mut canvas = base()?;
        if id == "hydrology" {
            for (kind, geometry) in features {
                if !kind.starts_with("river:") && !matches!(geometry, Geometry::Point { .. }) {
                    draw_hydrology_feature(&mut canvas, kind, geometry);
                }
            }
            for tier in ["stream", "minor", "major", "trunk"] {
                for (kind, geometry) in features {
                    if kind.starts_with("river:") && river_tag_parts(kind).0 == tier {
                        draw_river_tag(&mut canvas, kind, geometry, 1.15);
                    }
                }
            }
            for (kind, geometry) in features {
                if matches!(geometry, Geometry::Point { .. }) {
                    draw_hydrology_feature(&mut canvas, kind, geometry);
                }
            }
            let path = directory.join(format!("layer-{id}.png"));
            canvas.save(&path)?;
            written.push(path.display().to_string());
            continue;
        }
        if id == "magic" {
            draw_magic_layer(&mut canvas, features);
            let path = directory.join(format!("layer-{id}.png"));
            canvas.save(&path)?;
            written.push(path.display().to_string());
            continue;
        }
        for (kind, geometry) in features {
            if matches!(geometry, Geometry::Point { .. }) {
                let (size, hex) = settlement_mark(kind);
                canvas.mark(geometry, size, hex);
            } else if kind.starts_with("cultural-range:") {
                canvas.fill(geometry, &kind_colour_alpha(kind, 0x44), None);
                canvas.outline(geometry, 0., 0.8, "#5a4a3a");
            } else if kind.starts_with("cultural-heartland:") {
                canvas.fill(geometry, &kind_colour_alpha(kind, 0xaa), None);
                canvas.outline(geometry, 0., 2.0, "#1c1917");
            } else if kind.starts_with("common-tongue:") {
                canvas.fill(geometry, &kind_colour_alpha(kind, 0x55), None);
                canvas.outline(geometry, 0., 1.8, "#1e4d6b");
            } else if id == "hydrology" {
                draw_hydrology_feature(&mut canvas, kind, geometry);
            } else {
                canvas.fill(geometry, &kind_colour(kind), None);
                canvas.outline(geometry, 0., 1., "#2b2b2b");
            }
        }
        let path = directory.join(format!("layer-{id}.png"));
        canvas.save(&path)?;
        written.push(path.display().to_string());
    }
    Ok(written)
}
fn list_layers(map: &Value, spaces: &[Value], counts: &KindCounts, lines: &mut Vec<String>) {
    let layers = map["layers"].as_array().cloned().unwrap_or_default();
    for space in spaces {
        let id = text(&space["id"]);
        let in_space: Vec<_> = layers
            .iter()
            .filter(|layer| text(&layer["spaceId"]) == id)
            .collect();
        let rasters = in_space
            .iter()
            .filter(|layer| layer["source"]["kind"] == "raster")
            .count();
        let floor = space["frame"]["floor"].as_str().unwrap_or("surface");
        lines.push(format!("\nSpace {floor} ({id}): {rasters} raster layers"));
        for layer in in_space
            .iter()
            .filter(|layer| layer["source"]["kind"] == "vector")
        {
            if let Some(kinds) = counts.get(&(id.clone(), text(&layer["id"]))) {
                let listed: Vec<_> = kinds.iter().map(|(k, c)| format!("{k} {c}")).collect();
                lines.push(format!("  {}: {}", text(&layer["name"]), listed.join(", ")));
            }
        }
    }
}

fn city_pictures(
    server: &Server,
    reference: &MapRef,
    map: &Value,
    city: Extent,
    things: &[Drawn],
    directory: &Path,
) -> io::Result<Vec<String>> {
    let mut written = Vec::new();
    let mut layers = map["layers"].as_array().into_iter().flatten();
    let primary = text(&map["primarySpaceId"]);
    let real_scale = !map["realScale"].is_null();
    let bounds: [f64; 4] = serde_json::from_value(map["bounds"].clone())?;
    if let Some(layer) = layers.find(|l| {
        !real_scale
            && (l["id"] == "raster:finalSurface" || l["id"] == "terrain")
            && l["spaceId"] == primary
    }) {
        let aspect = ((bounds[2] - bounds[0]) / (bounds[3] - bounds[1]).max(1.)).clamp(0.5, 2.0);
        let layer: atlas_map::MapLayer = serde_json::from_value(layer.clone())?;
        let footprint = serde_json::from_value(map["footprint"].clone())?;
        let image = surface_image(server, reference, &layer, map["profile"] == "local")?;
        // Full city map over terrain relief showing the surrounding countryside margin, coasts, and approaches.
        let mut canvas = Canvas::new(PICTURE, Frame::around(bounds, aspect, 0., 0.), "#f3f1e9")?;
        canvas.surface(&image, layer.bounds, &footprint);
        draw(&mut canvas, things);
        let path = directory.join("city.png");
        canvas.save(&path)?;
        written.push(path.display().to_string());
        // Tighter city-core view over relief for reading districts, parks, walls, and roads up close.
        let mut close = Canvas::new(
            PICTURE,
            Frame::around(city.0, 4. / 3., 0.14, CENTRE),
            "#f3f1e9",
        )?;
        close.surface(&image, layer.bounds, &footprint);
        draw(&mut close, things);
        let close_path = directory.join("city-close.png");
        close.save(&close_path)?;
        written.push(close_path.display().to_string());
    } else {
        written.push(picture(
            things,
            Frame::around(city.0, 4. / 3., 0.05, CENTRE),
            directory,
            "city.png",
        )?);
    }
    if real_scale && things.iter().any(|thing| thing.layer == Layer::Building) {
        let [centre]: [atlas_map::GeometryResult; 1] = server.call(
            "maps/read",
            &json!({"method":"geometries", "args":[reference, primary, [
                {"operation":"interior", "geometry":map["footprint"]}
            ]]}),
        )?;
        if let atlas_map::GeometryResult::Position(centre) = centre {
            let [x, y, _] = centre.coordinates();
            written.push(picture(
                things,
                Frame::centred([x, y], 500., 4. / 3.),
                directory,
                "district-detail.png",
            )?);
        }
    }
    Ok(written)
}

/// The layers whose features a world or region report draws each on its own over
/// the relief, to judge their shapes against the ground.
const LAYER_PICTURES: [&str; 11] = [
    "geology",
    "magic",
    "natural-regions",
    "biomes",
    "soils",
    "wildlife",
    "resources",
    "hazards",
    "surface-cover",
    "realms",
    "settlements",
];
fn draw_magic_layer(canvas: &mut Canvas, features: &[(String, Geometry)]) {
    for (kind, geometry) in features {
        if matches!(
            geometry,
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
        ) {
            let (fill, stroke) = magic_colours(kind);
            canvas.fill(geometry, fill, Some((stroke, 1.2)));
        }
    }
    for (kind, geometry) in features {
        if matches!(
            geometry,
            Geometry::LineString { .. } | Geometry::MultiLineString { .. }
        ) {
            let (_, stroke) = magic_colours(kind);
            canvas.outline(geometry, 0., 2.8, stroke);
        }
    }
    for (kind, geometry) in features {
        if matches!(geometry, Geometry::Point { .. }) {
            let (_, stroke) = magic_colours(kind);
            canvas.mark(geometry, 10.0, stroke);
        }
    }
}

fn magic_colours(tag: &str) -> (&'static str, &'static str) {
    let system = tag.split(':').next().unwrap_or("");
    match system {
        "fire" => ("#d96b2766", "#b8352a"),
        "aurora" => ("#3fd9b555", "#1c8c78"),
        "pressure" => ("#3c629c55", "#1d2f6b"),
        "salt" => ("#e0d6b377", "#8f7e4f"),
        "greenwood" => ("#3e8c4b66", "#1f5929"),
        "veil" => ("#945bc466", "#5c278a"),
        "hallowed" => ("#e8d08466", "#a88628"),
        _ => ("#9b7cc266", "#5c3d82"),
    }
}

fn settlement_mark(tag: &str) -> (f64, &'static str) {
    let (status, order) = tag.split_once(':').unwrap_or(("inhabited", tag));
    let hex = match status {
        "ruined" => "#5b5550",
        "contested" => "#c83e3b",
        _ => match order {
            "capital" | "city" => "#e8b339",
            "town" => "#d97a38",
            _ => "#4d8fa8",
        },
    };
    let size = match order {
        "capital" | "city" => 14.,
        "town" => 10.,
        _ => 8.,
    };
    (size, hex)
}
/// A see-through colour of its own for each kind, so neighbouring kinds stand apart.
fn kind_colour(kind: &str) -> String {
    kind_colour_alpha(kind, 0x99)
}
fn kind_colour_alpha(kind: &str, alpha: u8) -> String {
    let hash = kind.bytes().fold(0x811c_9dc5u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    let [r, g, b, _] = hash.to_le_bytes();
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        r / 2 + 64,
        g / 2 + 64,
        b / 2 + 64,
        alpha
    )
}
fn picture(things: &[Drawn], frame: Frame, directory: &Path, file: &str) -> io::Result<String> {
    let mut canvas = Canvas::new(PICTURE, frame, BACKGROUND)?;
    draw(&mut canvas, things);
    let path = directory.join(file);
    canvas.save(&path)?;
    Ok(path.display().to_string())
}
fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn draw_lake_tag(canvas: &mut Canvas, tag: &str, geometry: &Geometry) {
    let mut parts = tag.split(':');
    let _kind = parts.next();
    let hierarchy = parts.next().unwrap_or("minor");
    let saline = parts.next() == Some("true");
    if saline {
        let rim = if hierarchy == "major" { 1.4 } else { 0.9 };
        canvas.fill(geometry, "#68b0b8cc", Some(("#d8d2b2", rim)));
        return;
    }
    match hierarchy {
        "major" => canvas.fill(geometry, "#3b7ab5dd", Some(("#1c4f7d", 1.3))),
        "pond" => canvas.fill(geometry, "#7bb0d9bb", Some(("#4b7ea8", 0.55))),
        _ => canvas.fill(geometry, "#5591c4cc", Some(("#2f6594", 0.85))),
    }
}

fn river_tag_parts(tag: &str) -> (&str, &str, f64) {
    let mut parts = tag.split(':');
    let _kind = parts.next();
    let hierarchy = parts.next().unwrap_or("minor");
    let regime = parts.next().unwrap_or("perennial");
    let width_m = parts
        .next()
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    (hierarchy, regime, width_m)
}

fn draw_river_tag(canvas: &mut Canvas, tag: &str, geometry: &Geometry, bold_boost: f64) {
    let (hierarchy, regime, width_m) = river_tag_parts(tag);
    let (least, hex) = match (hierarchy, regime) {
        ("trunk", "dry") => (2.5 * bold_boost, "#4a6c85"),
        ("trunk", _) => (3.4 * bold_boost, "#104578"),
        ("major", "dry") => (1.8 * bold_boost, "#5f8199"),
        ("major", _) => (2.4 * bold_boost, "#1b5a94"),
        ("stream", "dry") => (0.65 * bold_boost, "#8ca5b5"),
        ("stream", _) => (0.78 * bold_boost, "#6a9cc4"),
        (_, "dry") => (1.0 * bold_boost, "#7796ab"),
        _ => (1.35 * bold_boost, "#3878b0"),
    };
    match regime {
        "seasonal" => canvas.dashed_outline(geometry, width_m, least * 0.9, hex, &[7.0, 4.5]),
        "dry" => canvas.dashed_outline(geometry, width_m, least * 0.85, hex, &[2.0, 4.5]),
        _ => canvas.outline(geometry, width_m, least, hex),
    }
}

fn draw_map_hydrology(canvas: &mut Canvas, hydro: &[(String, Geometry)]) {
    for (kind, geometry) in hydro {
        if kind.starts_with("lake:") {
            draw_lake_tag(canvas, kind, geometry);
        } else if matches!(
            kind.as_str(),
            "pool" | "lagoon" | "reservoir" | "channel-surface"
        ) {
            canvas.fill(geometry, "#5c92c4", Some(("#30608c", 0.8)));
        } else if matches!(kind.as_str(), "glacier" | "ice-cap" | "snowfield") {
            canvas.fill(geometry, "#edf6ffaa", Some(("#90b4d2", 0.7)));
        }
    }
    for tier in ["stream", "minor", "major", "trunk"] {
        for (kind, geometry) in hydro {
            if kind.starts_with("river:") && river_tag_parts(kind).0 == tier {
                draw_river_tag(canvas, kind, geometry, 1.0);
            }
        }
    }
}

fn draw_hydrology_feature(canvas: &mut Canvas, kind: &str, geometry: &Geometry) {
    if kind.starts_with("lake:") {
        draw_lake_tag(canvas, kind, geometry);
        return;
    }
    if kind.starts_with("river:") {
        draw_river_tag(canvas, kind, geometry, 1.15);
        return;
    }
    match kind {
        "lake" | "pool" | "lagoon" | "reservoir" | "channel-surface" => {
            canvas.fill(geometry, "#4f86b8", Some(("#285580", 1.0)));
        }
        "river" | "stream" | "canal" => {
            canvas.outline(geometry, 0., 1.8, "#25639a");
        }
        "floodplain" => canvas.fill(geometry, "#7aa89966", None),
        "alluvial-fan" | "alluvial-plain" | "lake-flat" => {
            canvas.fill(geometry, "#b8c78a55", None);
        }
        "pluvial-lake-bed" | "salt-pan" => canvas.fill(geometry, "#d8cf9e66", None),
        "old-shoreline" => canvas.outline(geometry, 0., 1.0, "#7c6b4d"),
        "glacier" | "ice-cap" | "snowfield" | "seasonal-sea-ice" => {
            canvas.fill(geometry, "#eef7ffbb", Some(("#7da7c9", 1.0)));
        }
        "relict-icefield" => canvas.outline(geometry, 0., 1.0, "#8aa4b866"),
        "waterfall" => {
            if matches!(geometry, Geometry::Point { .. }) {
                canvas.mark(geometry, 3.0, "#0ea5e9");
            } else {
                canvas.outline(geometry, 0., 2.6, "#0ea5e9");
            }
        }
        "cataract" => canvas.outline(geometry, 0., 2.8, "#0284c7"),
        "cataract-step" => canvas.outline(geometry, 0., 2.0, "#7dd3fc"),
        "rapids" => canvas.outline(geometry, 0., 2.0, "#38bdf8"),
        "steep-reach" => {}
        "delta" | "estuary" | "spring" => canvas.mark(geometry, 3.5, "#1d4ed8"),
        _ => {
            canvas.fill(geometry, &kind_colour(kind), None);
        }
    }
}

fn draw_exposures(canvas: &mut Canvas, exposures: &[(String, Geometry)]) {
    for (kind, geometry) in exposures {
        let (ink, width) = if kind == "outcrop" {
            ("#743e24", 2.)
        } else {
            ("#433849", 2.5)
        };
        canvas.outline(geometry, 0., width + 2.5, "#fff2db");
        canvas.outline(geometry, 0., width, ink);
    }
}

fn surface_image(
    server: &Server,
    reference: &MapRef,
    layer: &atlas_map::MapLayer,
    local: bool,
) -> io::Result<tiny_skia::Pixmap> {
    use atlas_gis::raster_values::Raster;
    let atlas_map::LayerSource::Raster(source) = &layer.source else {
        return Err(io::Error::other("Land cover needs a raster"));
    };
    let band = |name| {
        source
            .bands
            .iter()
            .zip(&source.band_indices)
            .find(|(b, _)| b.id == name)
    };
    let (classes, value) =
        band("value").ok_or_else(|| io::Error::other("Land cover needs a value band"))?;
    let coverage = band("coverage").map(|(_, index)| *index);
    let relief = if local && layer.id == "terrain" {
        let (low, high) = classes
            .range
            .ok_or_else(|| io::Error::other("Local terrain needs its elevation range"))?;
        let index = |id| {
            band(id)
                .map(|(_, i)| *i)
                .ok_or_else(|| io::Error::other(format!("Missing {id} band")))
        };
        Some((
            (low as f32, high as f32),
            index("east-gradient")?,
            index("north-gradient")?,
        ))
    } else {
        None
    };
    let colors: BTreeMap<_, _> = classes
        .categories
        .iter()
        .filter_map(|class| {
            Some((
                class.value,
                crate::picture::colour(class.color.as_deref()?)
                    .to_color_u8()
                    .premultiply(),
            ))
        })
        .collect();
    let bytes = server.get(&format!(
        "/api/maps/{}/{}/assets/{}",
        reference.map_id, reference.revision, source.asset_id
    ))?;
    let mut raster = Raster::new(io::Cursor::new(bytes))?;
    let mut image = tiny_skia::Pixmap::new(source.width, source.height)
        .ok_or_else(|| io::Error::other("Empty land cover image"))?;
    for (index, pixel) in image.pixels_mut().iter_mut().enumerate() {
        let at = (
            (index % source.width as usize) as u32,
            (index / source.width as usize) as u32,
        );
        if let Some(band) = coverage {
            if raster.sample(band, at)? <= 0. {
                continue;
            }
        }
        let height = raster.sample(*value, at)?;
        if let Some((range, east, north)) = relief {
            *pixel = local_relief(
                height,
                range,
                raster.sample(east, at)?,
                raster.sample(north, at)?,
            );
            continue;
        }
        if layer.id == "terrain" {
            let (lo, hi, scale) = if height < 0. {
                ([132., 184., 192.], [42., 82., 110.], 3500.)
            } else {
                ([170., 183., 143.], [231., 219., 194.], 2800.)
            };
            let west = raster.sample(*value, (at.0.saturating_sub(1), at.1))?;
            let shade = ((height - west) * 0.17).clamp(-42., 42.);
            let shade_band =
                |i: usize| (lo[i] + (hi[i] - lo[i]) * (height.abs() / scale).min(1.) + shade) as u8;
            *pixel =
                tiny_skia::ColorU8::from_rgba(shade_band(0), shade_band(1), shade_band(2), 255)
                    .premultiply();
        } else if let Some(color) = colors.get(&(height as i32)) {
            *pixel = *color;
        }
    }
    Ok(image)
}

/// Local elevation tint in metres. Sea level separates the two ramps even on a coastal sheet.
fn local_relief(
    height: f32,
    (low, high): (f32, f32),
    east: f32,
    north: f32,
) -> tiny_skia::PremultipliedColorU8 {
    let land = [
        [59., 88., 76.],
        [117., 150., 119.],
        [190., 192., 141.],
        [222., 197., 158.],
        [248., 240., 217.],
    ];
    let water = [
        [39., 74., 105.],
        [62., 107., 138.],
        [90., 144., 166.],
        [132., 177., 189.],
        [192., 216., 215.],
    ];
    let (colors, min, max) = if height < 0. {
        (&water, low, high.min(0.))
    } else {
        (&land, low.max(0.), high)
    };
    let t = (0.5 + (height - (min + max) * 0.5) / (max - min).max(1.)).clamp(0., 1.) * 4.;
    let i = (t as usize).min(3);
    let shade = (95. * (0.8 * east - 0.6 * north)).clamp(-48., 48.);
    let channel = |band: usize| {
        (colors[i][band] + (t - i as f32) * (colors[i + 1][band] - colors[i][band]) + shade).round()
            as u8
    };
    tiny_skia::ColorU8::from_rgba(channel(0), channel(1), channel(2), 255).premultiply()
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_map::{Id, Position};

    fn sample_feature(kind: &str, attributes: &[(&str, Value)]) -> MapFeature {
        MapFeature {
            id: Id::from_name(kind),
            space_id: Id::from_name("surface"),
            layer_id: "vector:buildings".into(),
            type_id: kind.into(),
            kind: kind.into(),
            name: None,
            entity_id: None,
            place_id: None,
            geometry: Geometry::Polygon {
                coordinates: vec![vec![
                    Position::xy(10., 20.),
                    Position::xy(20., 20.),
                    Position::xy(20., 30.),
                    Position::xy(10., 30.),
                    Position::xy(10., 20.),
                ]],
            },
            footprint: None,
            profile: None,
            roles: Vec::new(),
            attributes: attributes
                .iter()
                .map(|(k, v)| ((*k).to_owned(), v.clone()))
                .collect(),
            relations: Vec::new(),
            causes: Vec::new(),
            catalog: atlas_map::MapFeatureCatalog {
                values: BTreeMap::new(),
                origin: String::new(),
                map_only: false,
            },
        }
    }

    #[test]
    fn v2_buildings_and_landmarks_populate_town_summary_and_function_colours() {
        let mut towns = Vec::new();
        let house = sample_feature(
            "house",
            &[
                ("route", json!("r1")),
                ("entrance", json!([10., 20.])),
                ("buildingFunction", json!("residential")),
            ],
        );
        let shop = sample_feature(
            "shop",
            &[
                ("route", json!("r1")),
                ("entrance", json!([10., 20.])),
                ("buildingFunction", json!("economic")),
            ],
        );
        let school = sample_feature("institution", &[("buildingFunction", json!("civic"))]);
        for f in [&house, &shop, &school] {
            count_building(&mut towns, f, "Marenabotn");
        }
        assert_eq!(towns.len(), 1);
        assert_eq!(towns[0].0, "Marenabotn");
        assert_eq!(towns[0].1.buildings, 3);
        assert_eq!(towns[0].1.addressed, 2);
        assert_eq!(feature_symbol(&house, true).unwrap().2, roof("residential"));
        assert_eq!(feature_symbol(&shop, true).unwrap().2, roof("economic"));
        assert_eq!(feature_symbol(&school, true).unwrap().2, roof("civic"));
        let market = sample_feature("market", &[]);
        assert!(feature_symbol(&market, true).is_some());
    }
}
