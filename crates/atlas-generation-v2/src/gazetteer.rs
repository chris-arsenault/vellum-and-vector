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
    pub subject: crate::resolution::SubjectMeta,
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
    Hill,
    Peak,
    Volcano,
    Plateau,
    Escarpment,
    Mesa,
    Gorge,
    Crater,
    Trench,
    Waterfall,
    Cataract,
    Estuary,
    Delta,
    Spring,
    Karst,
    Cirque,
    Cave,
    Forest,
    Desert,
    Marsh,
    Fungal,
    Grounds,
    Rookery,
    Lair,
    Grove,
    Current,
    Settlement,
    Realm,
    People,
    Landmark,
    Door,
    WildZone,
    Ward,
    BarrowHeath,
    /// Broad ground of a soil that matters: black earth, a moor, a salt flat.
    SoilLand,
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
    pub fn from_place_class(id: &str) -> Option<Self> {
        match id {
            "continent" => Some(Self::Continent),
            "island" => Some(Self::Island),
            "sea" => Some(Self::Sea),
            "lake" => Some(Self::Lake),
            "river" => Some(Self::River),
            "glacier" => Some(Self::Glacier),
            "range" => Some(Self::Range),
            "hill" => Some(Self::Hill),
            "peak" => Some(Self::Peak),
            "volcano" => Some(Self::Volcano),
            "plateau" => Some(Self::Plateau),
            "escarpment" => Some(Self::Escarpment),
            "mesa" => Some(Self::Mesa),
            "gorge" => Some(Self::Gorge),
            "crater" => Some(Self::Crater),
            "trench" => Some(Self::Trench),
            "waterfall" => Some(Self::Waterfall),
            "cataract" => Some(Self::Cataract),
            "estuary" => Some(Self::Estuary),
            "delta" => Some(Self::Delta),
            "spring" => Some(Self::Spring),
            "karst" => Some(Self::Karst),
            "cirque" => Some(Self::Cirque),
            "cave" => Some(Self::Cave),
            "forest" => Some(Self::Forest),
            "desert" => Some(Self::Desert),
            "marsh" => Some(Self::Marsh),
            "fungal" => Some(Self::Fungal),
            "grounds" => Some(Self::Grounds),
            "rookery" => Some(Self::Rookery),
            "lair" => Some(Self::Lair),
            "grove" => Some(Self::Grove),
            "current" => Some(Self::Current),
            "settlement" => Some(Self::Settlement),
            "realm" => Some(Self::Realm),
            "people" => Some(Self::People),
            "landmark" => Some(Self::Landmark),
            "door" => Some(Self::Door),
            "wildzone" => Some(Self::WildZone),
            "ward" => Some(Self::Ward),
            "barrowheath" => Some(Self::BarrowHeath),
            "soilland" => Some(Self::SoilLand),
            _ => None,
        }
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
    use atlas_publication::catalogue::{FeatureKindFacts, PublicationMode};
    use Class::*;
    use Treatment::*;
    // A source record's kind is `system:rule`: the evidence a craft grew from.
    if kind.contains(':') {
        return Reference;
    }
    if let Some(facts) = FeatureKindFacts::of(layer, kind) {
        if let Some(mode) = facts.publication {
            return match mode {
                PublicationMode::Reference => Reference,
                PublicationMode::Mapped => Mapped,
                PublicationMode::Describes => Describes,
                PublicationMode::Named => {
                    Class::from_place_class(facts.place_class).map_or(Mapped, Named)
                }
                PublicationMode::MappedAndNamed => {
                    Class::from_place_class(facts.place_class).map_or(Mapped, MappedAndNamed)
                }
            };
        }
    }
    match (layer, kind) {
        ("landmasses", "landmass") => Named(Island),
        ("oceans", "ocean") => Named(Sea),
        ("lakes", "lake") => Named(Lake),
        ("rivers", "river") => Named(River),
        ("rivers", "warm-water" | "root-bound-banks" | "drowned-valley") => Reference,
        ("geology", "emergent-shore" | "drowned-ground") => Reference,
        ("ice", "glacier" | "ice-cap") => Named(Glacier),
        ("geology", "range") => MappedAndNamed(Range),
        ("geology", "hill") => Named(Hill),
        ("geology", "summit" | "peak" | "seamount") => Named(Peak),
        ("geology", "volcano" | "shield-volcano" | "caldera") => Named(Volcano),
        ("geology", "plateau") => Named(Plateau),
        ("geology", "escarpment") => Named(Escarpment),
        ("geology", "mesa") => Named(Mesa),
        ("geology", "gorge") => Named(Gorge),
        ("geology", "crater") => Named(Crater),
        ("geology", "trench") => Named(Trench),
        ("rivers", "waterfall") => Named(Waterfall),
        ("rivers", "cataract") => Named(Cataract),
        ("rivers", "rapids") => Mapped,
        ("rivers", "estuary") => Named(Estuary),
        ("rivers", "delta") => Named(Delta),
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
        ("soils", "soil-landscape") => Mapped,
        ("soils", _) => MappedAndNamed(SoilLand),
        ("wildlife", "lair") => Named(Lair),
        ("wildlife", "grove") => Named(Grove),
        // An individual is shown on the instance it was raised from.
        ("notables", "individual") => Describes,
        // A biome region's living things, shown on the region itself; a town's trade, on
        // the town.
        ("wildlife", "community") | ("economy", "specialization") | ("realms", "hold") => Describes,
        ("oceans", "surface-current") => Named(Current),
        ("oceans", "deep-current" | "pressure-current") | ("climate", _) => Reference,
        ("settlements", "settlement") => Named(Settlement),
        ("realms", "realm") => Named(Realm),
        (
            "cultures",
            "cultural-region" | "regional-tradition" | "language-region" | "language-branch"
            | "faith-region",
        ) => Named(People),
        ("cultures", "cultural-heartland" | "cultural-range" | "common-tongue") => Mapped,
        ("landmarks", _) | ("settlements", "ruin") => Named(Landmark),
        ("magic", "door") => Named(Door),
        ("magic", "wild-zone") => Named(WildZone),
        ("magic", "ward-interior") => Named(Ward),
        ("magic", "barrow-heath") => Named(BarrowHeath),
        // Records later processes read and the map does not draw: the small streams of the
        // drainage, the substrate and cover ecology and settlement weigh, the tectonic
        // structure under the relief, the sources the crafts grew from, and the working
        // detail of societies. Resources and hazards publish only what a map draws.
        ("rivers", "stream" | "distributary")
        | ("geology", "province")
        | ("magic", "source")
        | ("cultures", "community")
        | ("surface-cover" | "faults", _)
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
    let described = Descriptions::of(&offers);
    for mut offer in offers {
        described.apply(&mut offer);
        let effective = match treatment(&offer.layer, &offer.kind) {
            Treatment::Named(_) | Treatment::MappedAndNamed(_)
                if offer.subject.salience == crate::resolution::Salience::Subordinate =>
            {
                Treatment::Mapped
            }
            other => other,
        };
        match effective {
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
        described.joined(&mut place, &members);
        match at.get(&place.id) {
            Some(&i) => shown[i] = place,
            None => shown.push(place),
        }
    }
    Ok(shown)
}
/// Most living kinds a place lists.
const PLACE_KINDS: usize = 24;
/// Mark `offer` with the tier of its kind.
fn tier(offer: &mut Offer) {
    use crate::prominence::{ProminenceFacts, PROMINENCE};
    let (layer, kind) = (offer.layer.as_str(), offer.kind.as_str());
    let tier = PROMINENCE
        .find(|&(l, k)| (l, k).cmp(&(layer, kind)))
        .map_or(ProminenceFacts::UNLISTED, |p| p.tier);
    if let Some(attributes) = offer.attributes.as_object_mut() {
        attributes.insert("tier".into(), json!(tier));
    }
}
/// What describing records say of the records they describe: the living things of each
/// biome region, and the individual each instance was raised to.
struct Descriptions {
    palettes: std::collections::BTreeMap<Id, Vec<serde_json::Value>>,
    individuals: std::collections::BTreeMap<Id, serde_json::Value>,
    /// Facts a describing record keeps of the record it describes: a town's trade.
    facts: std::collections::BTreeMap<Id, serde_json::Map<String, serde_json::Value>>,
}
impl Descriptions {
    fn of(offers: &[Offer]) -> Self {
        let describing = || {
            offers
                .iter()
                .filter(|o| treatment(&o.layer, &o.kind) == Treatment::Describes)
        };
        let id = |o: &Offer, key: &str| -> Option<Id> {
            serde_json::from_value(o.attributes.get(key)?.clone()).ok()
        };
        Self {
            palettes: describing()
                .filter_map(|o| {
                    let species = o.attributes.get("species")?.as_array()?.clone();
                    Some((id(o, "region")?, species))
                })
                .collect(),
            individuals: describing()
                .filter_map(|o| {
                    let individual = json!({"id": o.id, "salience": o.attributes.get("salience")});
                    Some((id(o, "instance")?, individual))
                })
                .collect(),
            facts: describing().fold(std::collections::BTreeMap::new(), |mut all, o| {
                if let (Some(target), Some(facts)) = (
                    id(o, "describes"),
                    o.attributes.get("facts").and_then(|f| f.as_object()),
                ) {
                    let entry: &mut serde_json::Map<String, serde_json::Value> =
                        all.entry(target).or_default();
                    entry.extend(facts.clone());
                }
                all
            }),
        }
    }
    /// Show on `offer` its tier, its living things, the facts others record of it and
    /// the individual it was raised to.
    fn apply(&self, offer: &mut Offer) {
        let id = offer.id;
        self.list(offer, &[id]);
        tier(offer);
        if let (Some(attributes), Some(facts)) =
            (offer.attributes.as_object_mut(), self.facts.get(&id))
        {
            for (k, v) in facts {
                attributes.insert(k.clone(), v.clone());
            }
        }
        let individual = self.individuals.get(&id).cloned();
        if let (Some(attributes), Some(individual)) = (offer.attributes.as_object_mut(), individual)
        {
            attributes.insert("individual".into(), individual);
        }
    }
    /// Show on a place joined from `members` their living things and its tier.
    fn joined(&self, place: &mut Offer, members: &[Id]) {
        self.list(place, members);
        tier(place);
    }
    /// List on `offer` the living things of the biome regions `regions`, each once.
    fn list(&self, offer: &mut Offer, regions: &[Id]) {
        let mut species: Vec<serde_json::Value> = vec![];
        for sp in regions
            .iter()
            .flat_map(|r| self.palettes.get(r).into_iter().flatten())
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
            let place_id = Id::v5(ids[0], format!("{} place", class.name()).as_bytes());
            let mut place = Offer {
                id: place_id,
                layer: layer.into(),
                kind: kind.into(),
                geometry,
                owner: members[group[0]].owner.clone(),
                attributes: json!({}),
                subject: crate::resolution::SubjectMeta::default().with_place_id(place_id),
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
