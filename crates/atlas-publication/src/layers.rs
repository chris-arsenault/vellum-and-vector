//! Domain layer vocabulary shared by new maps and generation publication. A layer is a
//! subject a reader turns on and styles as one, and its declaration order is the order
//! readers meet the subjects in.
use super::catalogue::Layer;
use crate::Profile;
// hpc-exempt: GIS layer declarations keyed by identity, never numerical cell storage.
use std::collections::BTreeMap;

/// Which system a layer belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// The delivered system: generated, authored and real-scale maps.
    Delivered,
    /// The historical generator only (ADR 0021), until its code leaves the tree.
    Historical,
}
/// One layer's declaration.
struct Declared {
    id: &'static str,
    name: &'static str,
    /// The subject family a view preset turns on: physical, water, magic, transport,
    /// built, political, cultural, custom.
    family: &'static str,
    representation: &'static str,
    color: &'static str,
    /// The generator subject the layer belongs to, if any.
    generator: &'static str,
    reach: Reach,
}
const fn delivered(
    id: &'static str,
    name: &'static str,
    family: &'static str,
    representation: &'static str,
    color: &'static str,
    generator: &'static str,
) -> Declared {
    Declared {
        id,
        name,
        family,
        representation,
        color,
        generator,
        reach: Reach::Delivered,
    }
}
const fn historical(
    id: &'static str,
    name: &'static str,
    family: &'static str,
    representation: &'static str,
    color: &'static str,
    generator: &'static str,
) -> Declared {
    Declared {
        id,
        name,
        family,
        representation,
        color,
        generator,
        reach: Reach::Historical,
    }
}
const VOCABULARY: &[Declared] = &[
    delivered(
        "landmasses",
        "Land and coasts",
        "physical",
        "vector",
        "#c8b88a",
        "physical",
    ),
    delivered(
        "geology",
        "Landforms",
        "physical",
        "field",
        "#998477",
        "physical",
    ),
    delivered(
        "rivers", "Rivers", "water", "network", "#71c4de", "physical",
    ),
    delivered("lakes", "Lakes", "water", "vector", "#67aabe", "physical"),
    delivered("ice", "Ice", "water", "vector", "#d6eaf0", "physical"),
    delivered(
        "oceans",
        "Oceans and seas",
        "water",
        "vector",
        "#397d99",
        "physical",
    ),
    delivered(
        "climate", "Climate", "water", "field", "#80a89b", "physical",
    ),
    delivered(
        "natural-regions",
        "Natural regions",
        "physical",
        "vector",
        "#9a9078",
        "physical",
    ),
    delivered(
        "biomes", "Biomes", "physical", "vector", "#588860", "physical",
    ),
    delivered(
        "soils", "Soils", "physical", "vector", "#8c6d46", "physical",
    ),
    delivered(
        "wildlife", "Wildlife", "physical", "vector", "#8a7a3c", "physical",
    ),
    delivered(
        "resources",
        "Resources",
        "physical",
        "vector",
        "#a8743a",
        "physical",
    ),
    delivered(
        "hazards", "Hazards", "physical", "vector", "#b8483a", "physical",
    ),
    delivered("magic", "Magic", "magic", "field", "#c199ee", "magic"),
    delivered(
        "settlements",
        "Settlements",
        "built",
        "vector",
        "#f2dab0",
        "built",
    ),
    delivered(
        "roads",
        "Routes",
        "transport",
        "network",
        "#d9b779",
        "built",
    ),
    delivered(
        "landmarks",
        "Landmarks",
        "built",
        "vector",
        "#be9562",
        "built",
    ),
    delivered(
        "buildings",
        "Buildings",
        "built",
        "vector",
        "#d7b98f",
        "built",
    ),
    delivered(
        "plots",
        "Plots and land use",
        "built",
        "vector",
        "#c8c27a",
        "built",
    ),
    delivered(
        "structures",
        "Structures",
        "built",
        "vector",
        "#d7b98f",
        "built",
    ),
    delivered(
        "realms",
        "Realms",
        "political",
        "vector",
        "#d49f79",
        "political",
    ),
    delivered(
        "cultures", "Peoples", "cultural", "field", "#87b7a0", "cultural",
    ),
    delivered(
        "objects",
        "Objects and clutter",
        "physical",
        "vector",
        "#8f7f6a",
        "",
    ),
    delivered("hexes", "Hex grid", "custom", "vector", "#5b5b5b", ""),
    delivered(
        "caves",
        "Caves and passages",
        "physical",
        "vector",
        "#7a6a58",
        "",
    ),
    delivered(
        "caveEntrances",
        "Cave entrances",
        "physical",
        "vector",
        "#3b2f25",
        "",
    ),
    delivered(
        "caveHexes",
        "Cave hex grid",
        "custom",
        "vector",
        "#5b5b5b",
        "",
    ),
    delivered(
        "caveWalls",
        "Cave walls",
        "physical",
        "vector",
        "#4a3c30",
        "",
    ),
    historical(
        "elevation",
        "Elevation",
        "physical",
        "field",
        "#aaa183",
        "physical",
    ),
    historical(
        "ecology",
        "Biomes and life",
        "physical",
        "field",
        "#588860",
        "physical",
    ),
    historical(
        "faults",
        "Fault traces",
        "physical",
        "vector",
        "#998477",
        "physical",
    ),
    historical(
        "ruins",
        "Ruins and abandoned settlements",
        "built",
        "vector",
        "#8e806a",
        "built",
    ),
    historical(
        "waterworks",
        "Dams and irrigation",
        "built",
        "vector",
        "#438f9e",
        "built",
    ),
    historical(
        "transportSites",
        "Harbors and mountain passes",
        "transport",
        "vector",
        "#ac8553",
        "built",
    ),
    historical(
        "landUse",
        "Clearance, hunting and conservation",
        "built",
        "vector",
        "#718d51",
        "built",
    ),
    historical(
        "magicPractices",
        "Magical practice sites",
        "built",
        "vector",
        "#9b76b5",
        "built",
    ),
    historical(
        "institutions",
        "Institutions",
        "cultural",
        "vector",
        "#be9562",
        "cultural",
    ),
    historical(
        "historicalEvents",
        "Societal events and disasters",
        "built",
        "vector",
        "#b56e60",
        "built",
    ),
    historical(
        "sovereignty",
        "Sovereignty",
        "political",
        "vector",
        "#d49f79",
        "political",
    ),
    historical(
        "administration",
        "Administration",
        "political",
        "vector",
        "#b9a46d",
        "political",
    ),
    historical(
        "claims",
        "Territorial claims",
        "political",
        "vector",
        "#d8b36c",
        "political",
    ),
    historical(
        "control",
        "Effective control",
        "political",
        "vector",
        "#ac7f97",
        "political",
    ),
    historical(
        "languages",
        "Languages",
        "cultural",
        "field",
        "#9aa7d4",
        "cultural",
    ),
    historical(
        "religions",
        "Religions and traditions",
        "cultural",
        "field",
        "#bc9bc7",
        "cultural",
    ),
    historical(
        "pois",
        "Places of interest",
        "custom",
        "vector",
        "#f0cc7c",
        "",
    ),
];
/// Layers that exist only where things are their real size (ADR 0016), or on a city
/// and the maps within it.
const LOCAL_ONLY: &[&str] = &[
    "buildings",
    "structures",
    "objects",
    "hexes",
    "caves",
    "caveEntrances",
    "caveHexes",
    "caveWalls",
];
/// Layers published in the ground map's underground space rather than on its surface.
const UNDERGROUND: &[&str] = &["caves", "caveHexes", "caveWalls"];
pub fn underground(layer_id: &str) -> bool {
    UNDERGROUND.contains(&layer_id.strip_prefix("vector:").unwrap_or(layer_id))
}
/// Where a layer stands among the subjects readers meet: its place in the vocabulary.
pub fn order(layer_id: &str) -> usize {
    let id = layer_id.strip_prefix("vector:").unwrap_or(layer_id);
    VOCABULARY
        .iter()
        .position(|d| d.id == id)
        .unwrap_or(VOCABULARY.len())
}

/// City squares and commons occupy the plots layer on the City's regional storage profile.
// hpc-exempt: GIS layer declarations are keyed by catalogue identity.
pub fn city_plots(layers: &mut BTreeMap<String, Layer>) {
    if let Some(plots) = layers.get_mut("plots") {
        if !plots.profiles.contains(&Profile::Region) {
            plots.profiles.push(Profile::Region);
        }
    }
}
/// The delivered system's layers.
// hpc-exempt: the map layer catalogue is sparse metadata keyed by layer identity.
pub fn builtin() -> BTreeMap<String, Layer> {
    declared(|d| d.reach == Reach::Delivered)
}
/// Every layer, the historical generator's with the delivered ones, for the maps it
/// makes.
// hpc-exempt: the map layer catalogue is sparse metadata keyed by layer identity.
pub fn historical_layers() -> BTreeMap<String, Layer> {
    declared(|_| true)
}
// hpc-exempt: the map layer catalogue is sparse metadata keyed by layer identity.
fn declared(keep: impl Fn(&Declared) -> bool) -> BTreeMap<String, Layer> {
    VOCABULARY
        .iter()
        .filter(|d| keep(d))
        .map(|d| {
            let mut representations = vec![d.representation.into()];
            if d.representation != "vector" {
                representations.push("vector".into());
            }
            (
                d.id.into(),
                Layer {
                    id: d.id.into(),
                    name: d.name.into(),
                    family: d.family.into(),
                    color: d.color.into(),
                    representation: d.representation.into(),
                    representations: Some(representations),
                    profiles: if LOCAL_ONLY.contains(&d.id) {
                        vec![Profile::Local, Profile::Site, Profile::Interior]
                    } else {
                        vec![
                            Profile::World,
                            Profile::Region,
                            Profile::Local,
                            Profile::Site,
                            Profile::Interior,
                        ]
                    },
                    generator: (!d.generator.is_empty()).then(|| d.generator.into()),
                    facts: Some(facts(d.id).iter().map(|s| (*s).into()).collect()),
                    // hpc-exempt: named GIS attribute declarations for this layer.
                    schema: BTreeMap::new(),
                },
            )
        })
        .collect()
}
/// The historical generator's publication layers.
// hpc-exempt: publication adds presentation declarations to the named layer catalogue.
pub fn publication() -> BTreeMap<String, Layer> {
    let mut layers = historical_layers();
    layers
        .get_mut("rivers")
        .unwrap()
        .representations
        .as_mut()
        .unwrap()
        .push("field".into());
    let mut population = layers["cultures"].clone();
    population.id = "population".into();
    population.name = "Population and livelihoods".into();
    population.facts = Some(vec![
        "populationDensity".into(),
        "populationCapacity".into(),
    ]);
    layers.insert(population.id.clone(), population);
    layers
}
fn facts(id: &str) -> Vec<&str> {
    match id {
        "elevation" => vec!["Elevation", "relief"],
        "geology" => vec![
            "geology",
            "hardness",
            "FractureConductance",
            "lithology",
            "uplift",
        ],
        "ecology" => vec![
            "ecology",
            "BiomeCodes",
            "TreeCover",
            "GrassCover",
            "WetlandCover",
            "Productivity",
            "Herbivores",
            "Predators",
            "AquaticFauna",
        ],
        "climate" => vec![
            "climate",
            "Temperature",
            "Precipitation",
            "Moisture",
            "WindX",
            "WindY",
            "WindSpeed",
        ],
        "rivers" => vec!["rivers", "FlowAccumulation"],
        _ => vec![id],
    }
}
