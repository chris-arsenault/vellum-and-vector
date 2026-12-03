//! What a published map shows of everything the products made. Products keep every record
//! later processes need; publication shows each kind as one of three things. A reference
//! record stays in its product. A mapped record is shown as it is, unnamed: a soil patch,
//! a stream. A named record is a place: it stands alone, like a lake or a settlement, or
//! joins the records of its class nearby into one place, like the patches of one forest.
use atlas_map::{
    spatial::{BoundsIndex, SpatialKernel},
    Bounds, Geometry, Id,
};
use serde_json::{json, Value};
#[cfg(test)]
mod tests;

/// A record a product offers for publication.
#[derive(Clone, Debug)]
pub struct Offer {
    pub id: Id,
    pub layer: String,
    pub kind: String,
    pub geometry: Geometry,
    pub owner: String,
    pub attributes: Value,
}

/// The kinds of place a published map names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    Continent,
    Island,
    Sea,
    Lake,
    River,
    Glacier,
    Range,
    Peak,
    Volcano,
    Plateau,
    Basin,
    Valley,
    Crater,
    Waterfall,
    Estuary,
    Delta,
    Forest,
    Desert,
    Marsh,
    Fungal,
    Grounds,
    Rookery,
    Haven,
    Current,
    Settlement,
    Realm,
    People,
    Landmark,
    Door,
    WildZone,
    Ward,
    BarrowHeath,
}
impl Class {
    /// Metres within which records of this class join into one place; none where each
    /// record is a place of its own.
    fn joins_within(self) -> Option<f64> {
        match self {
            Self::Range => Some(40_000.),
            Self::Forest => Some(25_000.),
            Self::Desert => Some(40_000.),
            Self::Marsh => Some(20_000.),
            Self::Fungal => Some(20_000.),
            _ => None,
        }
    }
    /// The layer and kind a joined place is published as.
    fn published_as(self) -> (&'static str, &'static str) {
        match self {
            Self::Range => ("geology", "range"),
            Self::Forest => ("biomes", "forest-region"),
            Self::Desert => ("biomes", "desert-region"),
            Self::Marsh => ("biomes", "marsh-region"),
            Self::Fungal => ("biomes", "fungal-region"),
            _ => ("places", "place"),
        }
    }
    pub fn name(self) -> String {
        format!("{self:?}").to_lowercase()
    }
}

/// How publication shows one kind of record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Treatment {
    /// Kept in its product for later processes; not shown.
    Reference,
    /// Shown as it is, unnamed.
    Mapped,
    /// A place: shown as, or joined into, a named place of the class.
    Named(Class),
    /// Shown as it is, and also part of a named place of the class.
    MappedAndNamed(Class),
    /// Not shown itself: what it says is shown on the record it describes.
    Describes,
}
/// How publication shows a kind of record in a layer.
pub fn treatment(layer: &str, kind: &str) -> Treatment {
    use Class::*;
    use Treatment::*;
    // A source record's kind is `system:rule`: the evidence a craft grew from.
    if kind.contains(':') {
        return Reference;
    }
    match (layer, kind) {
        ("landmasses", "landmass") => Named(Island),
        ("oceans", "ocean") => Named(Sea),
        ("lakes", "lake") => Named(Lake),
        ("rivers", "river") => Named(River),
        ("rivers", "warm-water" | "root-bound-banks") => Reference,
        ("geology", "emergent-shore" | "drowned-ground") => Reference,
        ("geology", "glacier" | "ice-cap") => Named(Glacier),
        ("geology", "range" | "fault-block-range") => MappedAndNamed(Range),
        ("geology", "summit" | "peak" | "seamount") => Named(Peak),
        ("geology", "volcano" | "shield-volcano" | "caldera") => Named(Volcano),
        ("geology", "plateau") => Named(Plateau),
        ("geology", "basin") => Named(Basin),
        ("geology", "valley") => Named(Valley),
        ("geology", "crater") => Named(Crater),
        ("geology", "waterfall") => Named(Waterfall),
        ("geology", "estuary") => Named(Estuary),
        ("geology", "delta") => Named(Delta),
        (
            "biomes",
            "rain-forest" | "seasonal-forest" | "needleleaf-forest" | "swamp" | "deepwood"
            | "rime-forest" | "moss-forest" | "ember-grove",
        ) => MappedAndNamed(Forest),
        ("biomes", "desert" | "glass-flat" | "salt-pan") => MappedAndNamed(Desert),
        ("biomes", "marsh" | "fen" | "bog" | "salt-marsh" | "wending-fen") => MappedAndNamed(Marsh),
        ("biomes", "fungal-forest" | "fungal-mire") => MappedAndNamed(Fungal),
        ("wildlife", "herd-range") => MappedAndNamed(Grounds),
        ("wildlife", "colony") => MappedAndNamed(Rookery),
        ("wildlife", "haven") => Named(Haven),
        // A biome region's living things, shown on the region itself.
        ("wildlife", "community") => Describes,
        ("climate", "surface-current") => Named(Current),
        ("climate", _) => Reference,
        ("settlements", "settlement") => Named(Settlement),
        ("realms", "realm") => Named(Realm),
        ("cultures", "cultural-region" | "language-region" | "faith-region") => Named(People),
        ("landmarks", _) => Named(Landmark),
        ("magic", "door") => Named(Door),
        ("magic", "wild-zone") => Named(WildZone),
        ("magic", "ward-interior") => Named(Ward),
        ("magic", "barrow-heath") => Named(BarrowHeath),
        // Records later processes read and the map does not draw: the small streams of the
        // drainage, the substrate, cover, resources and hazards ecology and settlement
        // weigh, the tectonic structure under the relief, the sources the crafts grew
        // from, and the working detail of societies.
        ("rivers", "stream" | "distributary")
        | ("geology", "province")
        | ("magic", "source")
        | ("cultures", "community")
        | ("soils" | "surface-cover" | "resources" | "hazards" | "faults", _)
        | ("economy" | "land-use", _) => Reference,
        _ => Mapped,
    }
}

/// Land of at least this many square metres is a continent; less, an island.
const CONTINENT_M2: f64 = 1.0e12;

/// What publication shows of `offers`: reference records left out, mapped records as
/// they are, and places marked as named, those of a joining class joined into one.
pub fn compose(k: &dyn SpatialKernel, offers: Vec<Offer>) -> Result<Vec<Offer>, String> {
    let mut shown = vec![];
    let mut joining: Vec<(Class, Offer)> = vec![];
    let palettes = palettes(&offers);
    for mut offer in offers {
        let id = offer.id;
        list(&mut offer, &palettes, &[id]);
        match treatment(&offer.layer, &offer.kind) {
            Treatment::Reference | Treatment::Describes => {}
            Treatment::Mapped => shown.push(offer),
            Treatment::Named(class) if class.joins_within().is_none() => {
                let class = if class == Class::Island && k.area(&offer.geometry)? >= CONTINENT_M2 {
                    Class::Continent
                } else {
                    class
                };
                mark(&mut offer, class, &[]);
                shown.push(offer);
            }
            Treatment::Named(class) => joining.push((class, offer)),
            // A place that never joins others is the record itself, shown once.
            Treatment::MappedAndNamed(class) if class.joins_within().is_none() => {
                mark(&mut offer, class, &[]);
                shown.push(offer);
            }
            Treatment::MappedAndNamed(class) => {
                shown.push(offer.clone());
                joining.push((class, offer));
            }
        }
    }
    // A place of one record is that record, marked where it is already shown.
    let at: std::collections::BTreeMap<Id, usize> =
        shown.iter().enumerate().map(|(i, o)| (o.id, i)).collect();
    for mut place in join(k, joining)? {
        // A place joined from several records lists the living things of them all.
        let members: Vec<Id> = place
            .attributes
            .get("members")
            .and_then(|m| serde_json::from_value(m.clone()).ok())
            .unwrap_or_default();
        list(&mut place, &palettes, &members);
        match at.get(&place.id) {
            Some(&i) => shown[i] = place,
            None => shown.push(place),
        }
    }
    Ok(shown)
}
/// Most living kinds a place lists.
const PLACE_KINDS: usize = 24;
/// List on `offer` the living things of the biome regions `regions`, each once.
fn list(
    offer: &mut Offer,
    palettes: &std::collections::BTreeMap<Id, Vec<serde_json::Value>>,
    regions: &[Id],
) {
    let mut species: Vec<serde_json::Value> = vec![];
    for sp in regions
        .iter()
        .flat_map(|r| palettes.get(r).into_iter().flatten())
    {
        if !species.iter().any(|s| s.get("id") == sp.get("id")) {
            species.push(sp.clone());
        }
    }
    if species.is_empty() {
        return;
    }
    species.truncate(PLACE_KINDS);
    if let Some(attributes) = offer.attributes.as_object_mut() {
        attributes.insert("species".into(), json!(species));
    }
}
/// The living things of each biome region, from the community records that describe
/// them, by region.
fn palettes(offers: &[Offer]) -> std::collections::BTreeMap<Id, Vec<serde_json::Value>> {
    offers
        .iter()
        .filter(|o| treatment(&o.layer, &o.kind) == Treatment::Describes)
        .filter_map(|o| {
            let region: Id = serde_json::from_value(o.attributes.get("region")?.clone()).ok()?;
            let species = o.attributes.get("species")?.as_array()?.clone();
            Some((region, species))
        })
        .collect()
}
fn mark(offer: &mut Offer, class: Class, members: &[Id]) {
    if let Some(attributes) = offer.attributes.as_object_mut() {
        attributes.insert("place".into(), json!(class.name()));
        if !members.is_empty() {
            attributes.insert("members".into(), json!(members));
        }
    } else {
        offer.attributes = json!({ "place": class.name() });
    }
}
/// Join the records of each joining class that lie within its distance of each other
/// into one place each.
fn join(k: &dyn SpatialKernel, joining: Vec<(Class, Offer)>) -> Result<Vec<Offer>, String> {
    let mut out = vec![];
    let mut classes: Vec<Class> = joining.iter().map(|(c, _)| *c).collect();
    classes.sort();
    classes.dedup();
    for class in classes {
        let members: Vec<&Offer> = joining
            .iter()
            .filter(|(c, _)| *c == class)
            .map(|(_, o)| o)
            .collect();
        let within = class.joins_within().unwrap_or(0.);
        for group in groups(k, &members, within)? {
            // A record with none to join keeps its identity, and with it any name an
            // author gave it.
            if let [only] = group.as_slice() {
                let mut place = members[*only].clone();
                mark(&mut place, class, &[]);
                out.push(place);
                continue;
            }
            // Neighbouring members share edges, so only their union is a valid area.
            let parts: Vec<Geometry> = group.iter().map(|&i| members[i].geometry.clone()).collect();
            let Some(geometry) = k.union_all(&parts)? else {
                continue;
            };
            let mut ids: Vec<Id> = group.iter().map(|&i| members[i].id).collect();
            ids.sort();
            let (layer, kind) = class.published_as();
            let mut place = Offer {
                id: Id::v5(ids[0], format!("{} place", class.name()).as_bytes()),
                layer: layer.into(),
                kind: kind.into(),
                geometry,
                owner: members[group[0]].owner.clone(),
                attributes: json!({}),
            };
            mark(&mut place, class, &ids);
            out.push(place);
        }
    }
    Ok(out)
}
/// The groups of records that chain together within `within` metres of each other.
fn groups(
    k: &dyn SpatialKernel,
    members: &[&Offer],
    within: f64,
) -> Result<Vec<Vec<usize>>, String> {
    let mut index = BoundsIndex::default();
    let mut bounds = vec![];
    for m in members {
        let b = k.bounds(&m.geometry)?;
        index.push(b);
        bounds.push(b);
    }
    let mut parent: Vec<usize> = (0..members.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for (i, &Bounds(w, s, e, n)) in bounds.iter().enumerate() {
        for j in index.query(Bounds(w - within, s - within, e + within, n + within)) {
            if j <= i || root(&mut parent, i) == root(&mut parent, j) {
                continue;
            }
            if k.distance(&members[i].geometry, &members[j].geometry)? <= within {
                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                parent[a] = b;
            }
        }
    }
    let mut groups = std::collections::BTreeMap::<usize, Vec<usize>>::new();
    for i in 0..members.len() {
        let r = root(&mut parent, i);
        groups.entry(r).or_default().push(i);
    }
    Ok(groups.into_values().collect())
}
