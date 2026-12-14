//! Curated container persistence for Civilization (`Cultures`, `LanguageFamilies`, `Settlements`,
//! `WorkingLand`, `Realms`, `RegionalWays`, `RegionalPlaces`, `WorldPast`, `WorldChronicle`,
//! `Economy`, `Notables`) and Urban/Street (`CityProgram`, `CityLayout`, `AccessNetwork`,
//! `Holdings`, `Premises`, `LocalWorks`).
use crate::{
    civilization::{
        CommonTongue, CultureRange, Cultures, DamWork, Dialect, Domesticate, Economy, Extent,
        Faith, FaithExtent, Folk, HeartlandExtent, Journey, LandExtent, MassBurial, Pass, Place,
        Polity, Provision, Realms, RegionalPlaces, RegionalWays, RuralZone, Settlement,
        Settlements, Tract, TractMeta, Way, WorkingLand, WorldChronicle,
    },
    ecology::CoverChange,
    hydrology::Amendment,
    languages::{self, Branch, BranchExtent, Family, FamilyExtent, LanguageFamilies},
    notables::Notables,
    past::WorldPast,
    spatial::{xy, Point},
    store::{
        compact_id, geometry_bounds,
        pack::{union_bounds, ContainerKind},
        ByteStore, Document, PersistentProduct, SpatialEdge, SpatialGraph, SpatialItem,
        SpatialNode, SpatialSet,
    },
    street::{
        AccessNetwork, Building, Facility, FixedWay, Foundation, Holding, Holdings, Link,
        LocalWorks, Millrace, Neighborhood, Premises, RoadGrade, StreetCrossing,
    },
    urban::{CityLayout, CityProgram, CityTract, CityWork, District},
};
use atlas_map::{Bounds, Geometry, Id};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

// --- Cultures (`SpatialSet`) ---

#[derive(Clone, Serialize, Deserialize)]
enum CultureSpatial {
    Extent(u32, Extent),
    Land(u32, LandExtent),
    Heartland(u32, HeartlandExtent),
    Tradition(u32, LandExtent),
    Blend(u32, LandExtent),
    Range(u32, CultureRange),
    Faith(u32, FaithExtent),
    Lang(u32, FamilyExtent),
    Branch(u32, BranchExtent),
    Common(u32, CommonTongue),
}

impl SpatialItem for CultureSpatial {
    fn item_id(&self) -> Id {
        match self {
            Self::Extent(_, e) => e.id,
            Self::Land(i, l) => Id::v5(l.culture, &i.to_le_bytes()),
            Self::Heartland(i, h) => Id::v5(h.culture, &i.to_le_bytes()),
            Self::Tradition(i, l) => Id::v5(l.culture, &(*i | (1 << 30)).to_le_bytes()),
            Self::Blend(i, l) => Id::v5(l.culture, &(*i | (2 << 30)).to_le_bytes()),
            Self::Range(_, r) => r.id,
            Self::Faith(i, f) => Id::v5(f.faith, &i.to_le_bytes()),
            Self::Lang(i, l) => Id::v5(
                Id::from_name("culture-lang"),
                &(i, l.family).0.to_le_bytes(),
            ),
            Self::Branch(i, b) => Id::v5(
                Id::from_name("culture-branch"),
                &(i, b.branch).0.to_le_bytes(),
            ),
            Self::Common(_, c) => c.id,
        }
    }
    fn item_bounds(&self) -> Bounds {
        match self {
            Self::Extent(_, e) => geometry_bounds(&e.geometry),
            Self::Land(_, l) | Self::Tradition(_, l) | Self::Blend(_, l) => {
                geometry_bounds(&l.geometry)
            }
            Self::Heartland(_, h) => geometry_bounds(&h.geometry),
            Self::Range(_, r) => geometry_bounds(&r.geometry),
            Self::Faith(_, f) => geometry_bounds(&f.geometry),
            Self::Lang(_, l) => geometry_bounds(&l.geometry),
            Self::Branch(_, b) => geometry_bounds(&b.geometry),
            Self::Common(_, c) => geometry_bounds(&c.geometry),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct CulturesMeta {
    folk: Vec<Folk>,
    faiths: Vec<Faith>,
    languages: Vec<languages::Family>,
    dialects: Vec<Dialect>,
    frame: Option<Bounds>,
    wrap: Option<f64>,
}

fn push_culture_items(c: &Cultures, out: &mut Vec<CultureSpatial>) {
    out.extend(
        c.extents
            .iter()
            .enumerate()
            .map(|(i, v)| CultureSpatial::Extent(i as u32, v.clone())),
    );
    out.extend(
        c.lands
            .iter()
            .enumerate()
            .map(|(i, v)| CultureSpatial::Land(i as u32, v.clone())),
    );
    out.extend(
        c.heartlands
            .iter()
            .enumerate()
            .map(|(i, v)| CultureSpatial::Heartland(i as u32, v.clone())),
    );
    out.extend(
        c.traditions
            .iter()
            .enumerate()
            .map(|(i, v)| CultureSpatial::Tradition(i as u32, v.clone())),
    );
    out.extend(
        c.blends
            .iter()
            .enumerate()
            .map(|(i, v)| CultureSpatial::Blend(i as u32, v.clone())),
    );
    out.extend(
        c.ranges
            .iter()
            .enumerate()
            .map(|(i, v)| CultureSpatial::Range(i as u32, v.clone())),
    );
    out.extend(
        c.faith_extents
            .iter()
            .enumerate()
            .map(|(i, v)| CultureSpatial::Faith(i as u32, v.clone())),
    );
    out.extend(
        c.lang_extents
            .iter()
            .enumerate()
            .map(|(i, v)| CultureSpatial::Lang(i as u32, v.clone())),
    );
    out.extend(
        c.branch_extents
            .iter()
            .enumerate()
            .map(|(i, v)| CultureSpatial::Branch(i as u32, v.clone())),
    );
    out.extend(
        c.common_tongues
            .iter()
            .enumerate()
            .map(|(i, v)| CultureSpatial::Common(i as u32, v.clone())),
    );
}

fn sort_unpack<T>(mut pairs: Vec<(u32, T)>) -> Vec<T> {
    pairs.sort_by_key(|&(i, _)| i);
    pairs.into_iter().map(|(_, v)| v).collect()
}

pub fn write_cultures(
    store: &dyn ByteStore,
    key: &str,
    c: &Cultures,
) -> Result<ContainerKind, String> {
    let mut items = Vec::new();
    push_culture_items(c, &mut items);
    let meta = CulturesMeta {
        folk: c.folk.clone(),
        faiths: c.faiths.clone(),
        languages: c.languages.clone(),
        dialects: c.dialects.clone(),
        frame: c.frame,
        wrap: c.wrap,
    };
    SpatialSet::from_items_with_meta(items, &meta)?.write_to(store, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_cultures(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<Cultures, String> {
    let set = SpatialSet::<CultureSpatial>::open(store, key)?;
    let meta: CulturesMeta = set.meta()?;
    let items = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    let (mut extents, mut lands, mut heartlands, mut traditions, mut blends) =
        (vec![], vec![], vec![], vec![], vec![]);
    let (mut ranges, mut faith_extents, mut lang_extents, mut branch_extents, mut common_tongues) =
        (vec![], vec![], vec![], vec![], vec![]);
    for item in items {
        match item {
            CultureSpatial::Extent(i, v) => extents.push((i, v)),
            CultureSpatial::Land(i, v) => lands.push((i, v)),
            CultureSpatial::Heartland(i, v) => heartlands.push((i, v)),
            CultureSpatial::Tradition(i, v) => traditions.push((i, v)),
            CultureSpatial::Blend(i, v) => blends.push((i, v)),
            CultureSpatial::Range(i, v) => ranges.push((i, v)),
            CultureSpatial::Faith(i, v) => faith_extents.push((i, v)),
            CultureSpatial::Lang(i, v) => lang_extents.push((i, v)),
            CultureSpatial::Branch(i, v) => branch_extents.push((i, v)),
            CultureSpatial::Common(i, v) => common_tongues.push((i, v)),
        }
    }
    Ok(Cultures {
        folk: meta.folk,
        faiths: meta.faiths,
        extents: sort_unpack(extents),
        languages: meta.languages,
        dialects: meta.dialects,
        common_tongues: sort_unpack(common_tongues),
        frame: meta.frame,
        wrap: meta.wrap,
        lands: sort_unpack(lands),
        heartlands: sort_unpack(heartlands),
        traditions: sort_unpack(traditions),
        blends: sort_unpack(blends),
        ranges: sort_unpack(ranges),
        faith_extents: sort_unpack(faith_extents),
        lang_extents: sort_unpack(lang_extents),
        branch_extents: sort_unpack(branch_extents),
    })
}

// --- LanguageFamilies (`SpatialSet`) ---

#[derive(Clone, Serialize, Deserialize)]
enum LanguageSpatial {
    Current(u32, FamilyExtent),
    Oldest(u32, FamilyExtent),
    Branch(u32, BranchExtent),
}
impl SpatialItem for LanguageSpatial {
    fn item_id(&self) -> Id {
        match self {
            Self::Current(i, _) => Id::v5(Id::from_name("lang-cur"), &i.to_le_bytes()),
            Self::Oldest(i, _) => Id::v5(Id::from_name("lang-old"), &i.to_le_bytes()),
            Self::Branch(i, _) => Id::v5(Id::from_name("lang-br"), &i.to_le_bytes()),
        }
    }
    fn item_bounds(&self) -> Bounds {
        match self {
            Self::Current(_, e) | Self::Oldest(_, e) => geometry_bounds(&e.geometry),
            Self::Branch(_, b) => geometry_bounds(&b.geometry),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct LanguageMeta {
    families: Vec<Family>,
    branches: Vec<Branch>,
    wanted: u32,
    frame: Option<Bounds>,
    wrap: Option<f64>,
}

pub fn write_languages(
    store: &dyn ByteStore,
    key: &str,
    l: &LanguageFamilies,
) -> Result<ContainerKind, String> {
    let mut items = Vec::with_capacity(
        l.current_extents.len() + l.oldest_extents.len() + l.branch_extents.len(),
    );
    items.extend(
        l.current_extents
            .iter()
            .enumerate()
            .map(|(i, v)| LanguageSpatial::Current(i as u32, v.clone())),
    );
    items.extend(
        l.oldest_extents
            .iter()
            .enumerate()
            .map(|(i, v)| LanguageSpatial::Oldest(i as u32, v.clone())),
    );
    items.extend(
        l.branch_extents
            .iter()
            .enumerate()
            .map(|(i, v)| LanguageSpatial::Branch(i as u32, v.clone())),
    );
    let meta = LanguageMeta {
        families: l.families.clone(),
        branches: l.branches.clone(),
        wanted: l.wanted,
        frame: l.frame,
        wrap: l.wrap,
    };
    SpatialSet::from_items_with_meta(items, &meta)?.write_to(store, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_languages(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<LanguageFamilies, String> {
    let set = SpatialSet::<LanguageSpatial>::open(store, key)?;
    let meta: LanguageMeta = set.meta()?;
    let items = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    let (mut cur, mut old, mut br) = (vec![], vec![], vec![]);
    for item in items {
        match item {
            LanguageSpatial::Current(i, v) => cur.push((i, v)),
            LanguageSpatial::Oldest(i, v) => old.push((i, v)),
            LanguageSpatial::Branch(i, v) => br.push((i, v)),
        }
    }
    Ok(LanguageFamilies {
        families: meta.families,
        branches: meta.branches,
        wanted: meta.wanted,
        frame: meta.frame,
        wrap: meta.wrap,
        current_extents: sort_unpack(cur),
        oldest_extents: sort_unpack(old),
        branch_extents: sort_unpack(br),
    })
}

// --- Settlements (`SpatialSet`) ---

#[derive(Clone, Serialize, Deserialize)]
enum SettlementEntry {
    Center(u32, Box<Settlement>),
    Zone(u32, RuralZone),
}
impl SpatialItem for SettlementEntry {
    fn item_id(&self) -> Id {
        match self {
            Self::Center(_, s) => s.id,
            Self::Zone(i, _) => Id::v5(Id::from_name("rural-zone"), &i.to_le_bytes()),
        }
    }
    fn item_bounds(&self) -> Bounds {
        match self {
            Self::Center(_, s) => geometry_bounds(&s.envelope),
            Self::Zone(_, z) => z.bounds,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct FrameMeta {
    frame: Option<Bounds>,
    wrap: Option<f64>,
}

pub fn write_settlements(
    store: &dyn ByteStore,
    key: &str,
    s: &Settlements,
) -> Result<ContainerKind, String> {
    let mut items = Vec::with_capacity(s.centers.len() + s.zones.len());
    items.extend(
        s.centers
            .iter()
            .enumerate()
            .map(|(i, c)| SettlementEntry::Center(i as u32, Box::new(c.clone()))),
    );
    items.extend(
        s.zones
            .iter()
            .enumerate()
            .map(|(i, z)| SettlementEntry::Zone(i as u32, z.clone())),
    );
    let meta = FrameMeta {
        frame: s.frame,
        wrap: s.wrap,
    };
    SpatialSet::from_items_with_meta(items, &meta)?.write_to(store, key)?;
    s.subjects
        .write_beside(store, crate::resolution::FamilyKey::Settlements, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_settlements(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<Settlements, String> {
    let subjects = crate::resolution::SubjectSet::load_beside(
        store.clone(),
        crate::resolution::FamilyKey::Settlements,
        &key,
        slice,
    )?;
    let set = SpatialSet::<SettlementEntry>::open(store, key)?;
    let meta: FrameMeta = set.meta()?;
    let items = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    let (mut centers, mut zones) = (vec![], vec![]);
    for item in items {
        match item {
            SettlementEntry::Center(i, c) => centers.push((i, *c)),
            SettlementEntry::Zone(i, z) => zones.push((i, z)),
        }
    }
    Ok(Settlements {
        centers: sort_unpack(centers),
        zones: sort_unpack(zones),
        subjects,
        frame: meta.frame,
        wrap: meta.wrap,
    })
}

// --- WorkingLand (`SpatialSet`) ---

impl SpatialItem for Tract {
    fn item_id(&self) -> Id {
        self.id
    }
    fn item_bounds(&self) -> Bounds {
        geometry_bounds(&self.geometry)
    }
}

#[derive(Serialize, Deserialize)]
struct WorkingLandMeta {
    clearings: Vec<CoverChange>,
    domesticates: Vec<Domesticate>,
    provisions: Vec<Provision>,
    tract_meta: Vec<TractMeta>,
    frame: Option<Bounds>,
    wrap: Option<f64>,
}

pub fn write_working_land(
    store: &dyn ByteStore,
    key: &str,
    w: &WorkingLand,
) -> Result<ContainerKind, String> {
    let meta = WorkingLandMeta {
        clearings: w.clearings.clone(),
        domesticates: w.domesticates.clone(),
        provisions: w.provisions.clone(),
        tract_meta: w.tract_meta.clone(),
        frame: w.frame,
        wrap: w.wrap,
    };
    SpatialSet::from_items_with_meta(w.tracts.clone(), &meta)?.write_to(store, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_working_land(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<WorkingLand, String> {
    let set = SpatialSet::<Tract>::open(store, key)?;
    let meta: WorkingLandMeta = set.meta()?;
    let tracts = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    Ok(WorkingLand {
        tracts,
        clearings: meta.clearings,
        domesticates: meta.domesticates,
        provisions: meta.provisions,
        tract_meta: meta.tract_meta,
        frame: meta.frame,
        wrap: meta.wrap,
    })
}

// --- Realms (`SpatialSet`) ---

impl SpatialItem for Polity {
    fn item_id(&self) -> Id {
        self.id
    }
    fn item_bounds(&self) -> Bounds {
        union_bounds(
            geometry_bounds(&self.territory),
            geometry_bounds(&self.claim),
        )
    }
}

pub fn write_realms(store: &dyn ByteStore, key: &str, r: &Realms) -> Result<ContainerKind, String> {
    let meta = FrameMeta {
        frame: r.frame,
        wrap: r.wrap,
    };
    SpatialSet::from_items_with_meta(r.polities.clone(), &meta)?.write_to(store, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_realms(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<Realms, String> {
    let set = SpatialSet::<Polity>::open(store, key)?;
    let meta: FrameMeta = set.meta()?;
    let polities = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    Ok(Realms {
        polities,
        frame: meta.frame,
        wrap: meta.wrap,
    })
}

// --- RegionalWays (`SpatialGraph`) ---

#[derive(Clone, Serialize, Deserialize)]
struct WayNode {
    #[serde(with = "compact_id")]
    id: Id,
    point: Point,
}
impl SpatialNode for WayNode {
    fn node_id(&self) -> Id {
        self.id
    }
    fn node_point(&self) -> [f64; 2] {
        self.point
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct WayEdge {
    way: Way,
}
impl SpatialEdge for WayEdge {
    fn edge_id(&self) -> Id {
        self.way.id
    }
    fn start_node(&self) -> Id {
        self.way.from
    }
    fn end_node(&self) -> Id {
        self.way.to
    }
    fn edge_bounds(&self) -> Bounds {
        geometry_bounds(&self.way.geometry)
    }
}

#[derive(Serialize, Deserialize)]
struct WaysMeta {
    journeys: Vec<Journey>,
    passes: Vec<Pass>,
}

fn line_endpoints(g: &Geometry) -> (Point, Point) {
    match g {
        Geometry::LineString { coordinates } => (
            coordinates.first().map_or([0., 0.], |&p| xy(p)),
            coordinates.last().map_or([0., 0.], |&p| xy(p)),
        ),
        _ => {
            let b = geometry_bounds(g);
            ([b.0, b.1], [b.2, b.3])
        }
    }
}

pub fn write_ways(
    store: &dyn ByteStore,
    key: &str,
    w: &RegionalWays,
) -> Result<ContainerKind, String> {
    let mut node_map = BTreeMap::new();
    let mut edges = Vec::with_capacity(w.segments.len());
    for seg in &w.segments {
        let (p0, p1) = line_endpoints(&seg.geometry);
        node_map.entry(seg.from).or_insert(WayNode {
            id: seg.from,
            point: p0,
        });
        node_map.entry(seg.to).or_insert(WayNode {
            id: seg.to,
            point: p1,
        });
        edges.push(WayEdge { way: seg.clone() });
    }
    let meta = WaysMeta {
        journeys: w.journeys.clone(),
        passes: w.passes.clone(),
    };
    SpatialGraph::from_parts_with_meta(node_map.into_values().collect(), edges, &meta)?
        .write_to(store, key)?;
    Ok(ContainerKind::SpatialGraph)
}

pub fn load_ways(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<RegionalWays, String> {
    let graph = SpatialGraph::<WayNode, WayEdge>::open(store, key)?;
    let meta: WaysMeta = graph.meta()?;
    let edges = match slice {
        Some(b) => graph.query_edges(b)?,
        None => graph.load_all()?.1,
    };
    Ok(RegionalWays {
        segments: edges.into_iter().map(|e| e.way).collect(),
        journeys: meta.journeys,
        passes: meta.passes,
    })
}

// --- RegionalPlaces (`SpatialSet`) ---

impl SpatialItem for Place {
    fn item_id(&self) -> Id {
        self.id
    }
    fn item_bounds(&self) -> Bounds {
        geometry_bounds(&self.geometry)
    }
}

#[derive(Serialize, Deserialize)]
struct PlacesMeta {
    dams: Vec<DamWork>,
    earthworks: Vec<Amendment>,
    clearings: Vec<CoverChange>,
    mass_burials: Vec<MassBurial>,
}

pub fn write_places(
    store: &dyn ByteStore,
    key: &str,
    p: &RegionalPlaces,
) -> Result<ContainerKind, String> {
    let meta = PlacesMeta {
        dams: p.dams.clone(),
        earthworks: p.earthworks.clone(),
        clearings: p.clearings.clone(),
        mass_burials: p.mass_burials.clone(),
    };
    SpatialSet::from_items_with_meta(p.sites.clone(), &meta)?.write_to(store, key)?;
    p.crossings_works.write_beside(
        store,
        crate::resolution::FamilyKey::CrossingsAndWorks,
        key,
    )?;
    p.landmarks
        .write_beside(store, crate::resolution::FamilyKey::Landmarks, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_places(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<RegionalPlaces, String> {
    let crossings_works = crate::resolution::SubjectSet::load_beside(
        store.clone(),
        crate::resolution::FamilyKey::CrossingsAndWorks,
        &key,
        slice,
    )?;
    let landmarks = crate::resolution::SubjectSet::load_beside(
        store.clone(),
        crate::resolution::FamilyKey::Landmarks,
        &key,
        slice,
    )?;
    let set = SpatialSet::<Place>::open(store, key)?;
    let meta: PlacesMeta = set.meta()?;
    let sites = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    Ok(RegionalPlaces {
        sites,
        crossings_works,
        landmarks,
        dams: meta.dams,
        earthworks: meta.earthworks,
        clearings: meta.clearings,
        mass_burials: meta.mass_burials,
    })
}

// --- Urban & Street (`SpatialSet`, `SpatialGraph`, `Document`) ---

#[derive(Clone, Serialize, Deserialize)]
enum CitySpatial {
    Body(Id, Geometry),
    District(u32, District),
    Tract(u32, CityTract),
    Work(u32, CityWork),
}
impl SpatialItem for CitySpatial {
    fn item_id(&self) -> Id {
        match self {
            Self::Body(id, _) => *id,
            Self::District(_, d) => d.id,
            Self::Tract(_, t) => t.id,
            Self::Work(_, w) => w.id,
        }
    }
    fn item_bounds(&self) -> Bounds {
        match self {
            Self::Body(_, g) => geometry_bounds(g),
            Self::District(_, d) => geometry_bounds(&d.geometry),
            Self::Tract(_, t) => geometry_bounds(&t.geometry),
            Self::Work(_, w) => geometry_bounds(&w.geometry),
        }
    }
}

pub fn write_city_layout(
    store: &dyn ByteStore,
    key: &str,
    c: &CityLayout,
) -> Result<ContainerKind, String> {
    let mut items =
        Vec::with_capacity(c.bodies.len() + c.districts.len() + c.tracts.len() + c.works.len());
    items.extend(
        c.bodies
            .iter()
            .map(|(&id, g)| CitySpatial::Body(id, g.clone())),
    );
    items.extend(
        c.districts
            .iter()
            .enumerate()
            .map(|(i, d)| CitySpatial::District(i as u32, d.clone())),
    );
    items.extend(
        c.tracts
            .iter()
            .enumerate()
            .map(|(i, t)| CitySpatial::Tract(i as u32, t.clone())),
    );
    items.extend(
        c.works
            .iter()
            .enumerate()
            .map(|(i, w)| CitySpatial::Work(i as u32, w.clone())),
    );
    SpatialSet::from_items(items).write_to(store, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_city_layout(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<CityLayout, String> {
    let set = SpatialSet::<CitySpatial>::open(store, key)?;
    let items = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    let mut bodies = BTreeMap::new();
    let (mut districts, mut tracts, mut works) = (vec![], vec![], vec![]);
    for item in items {
        match item {
            CitySpatial::Body(id, g) => {
                bodies.insert(id, g);
            }
            CitySpatial::District(i, d) => districts.push((i, d)),
            CitySpatial::Tract(i, t) => tracts.push((i, t)),
            CitySpatial::Work(i, w) => works.push((i, w)),
        }
    }
    Ok(CityLayout {
        bodies,
        districts: sort_unpack(districts),
        tracts: sort_unpack(tracts),
        works: sort_unpack(works),
    })
}

#[derive(Clone, Serialize, Deserialize)]
struct StreetNode {
    #[serde(with = "compact_id")]
    id: Id,
    point: Point,
}
impl SpatialNode for StreetNode {
    fn node_id(&self) -> Id {
        self.id
    }
    fn node_point(&self) -> [f64; 2] {
        self.point
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct StreetEdge {
    link: Link,
}
impl SpatialEdge for StreetEdge {
    fn edge_id(&self) -> Id {
        self.link.id
    }
    fn start_node(&self) -> Id {
        self.link.from_node
    }
    fn end_node(&self) -> Id {
        self.link.to_node
    }
    fn edge_bounds(&self) -> Bounds {
        let mut b = Bounds(
            self.link.from[0].min(self.link.to[0]),
            self.link.from[1].min(self.link.to[1]),
            self.link.from[0].max(self.link.to[0]),
            self.link.from[1].max(self.link.to[1]),
        );
        for p in &self.link.path {
            b.0 = b.0.min(p[0]);
            b.1 = b.1.min(p[1]);
            b.2 = b.2.max(p[0]);
            b.3 = b.3.max(p[1]);
        }
        b
    }
}

#[derive(Serialize, Deserialize)]
struct StreetsMeta {
    pinned_ways: Vec<FixedWay>,
    crossings: Vec<StreetCrossing>,
    grades: Vec<RoadGrade>,
    #[serde(default)]
    squares: Vec<crate::street::StreetSquare>,
    areas: Vec<Neighborhood>,
    reserved: Vec<Geometry>,
    water: Vec<Geometry>,
    approaches: BTreeMap<Id, Id>,
    unmet: Vec<Id>,
}

pub fn write_streets(
    store: &dyn ByteStore,
    key: &str,
    a: &AccessNetwork,
) -> Result<ContainerKind, String> {
    let mut node_map = BTreeMap::new();
    let mut edges = Vec::with_capacity(a.links.len());
    for link in &a.links {
        node_map.entry(link.from_node).or_insert(StreetNode {
            id: link.from_node,
            point: link.from,
        });
        node_map.entry(link.to_node).or_insert(StreetNode {
            id: link.to_node,
            point: link.to,
        });
        edges.push(StreetEdge { link: link.clone() });
    }
    let meta = StreetsMeta {
        pinned_ways: a.pinned_ways.clone(),
        crossings: a.crossings.clone(),
        grades: a.grades.clone(),
        squares: a.squares.clone(),
        areas: a.areas.clone(),
        reserved: a.reserved.clone(),
        water: a.water.clone(),
        approaches: a.approaches.clone(),
        unmet: a.unmet.clone(),
    };
    SpatialGraph::from_parts_with_meta(node_map.into_values().collect(), edges, &meta)?
        .write_to(store, key)?;
    Ok(ContainerKind::SpatialGraph)
}

pub fn load_streets(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<AccessNetwork, String> {
    let graph = SpatialGraph::<StreetNode, StreetEdge>::open(store, key)?;
    let meta: StreetsMeta = graph.meta()?;
    let edges = match slice {
        Some(b) => graph.query_edges(b)?,
        None => graph.load_all()?.1,
    };
    Ok(AccessNetwork {
        links: edges.into_iter().map(|e| e.link).collect(),
        pinned_ways: meta.pinned_ways,
        crossings: meta.crossings,
        grades: meta.grades,
        squares: meta.squares,
        areas: meta.areas,
        reserved: meta.reserved,
        water: meta.water,
        approaches: meta.approaches,
        unmet: meta.unmet,
    })
}

impl SpatialItem for Holding {
    fn item_id(&self) -> Id {
        self.id
    }
    fn item_bounds(&self) -> Bounds {
        geometry_bounds(&self.geometry)
    }
}

pub fn write_holdings(
    store: &dyn ByteStore,
    key: &str,
    h: &Holdings,
) -> Result<ContainerKind, String> {
    SpatialSet::from_items(h.lots.clone()).write_to(store, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_holdings(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<Holdings, String> {
    let set = SpatialSet::<Holding>::open(store, key)?;
    let lots = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    Ok(Holdings { lots })
}

impl SpatialItem for Building {
    fn item_id(&self) -> Id {
        self.id
    }
    fn item_bounds(&self) -> Bounds {
        geometry_bounds(&self.geometry)
    }
}

#[derive(Serialize, Deserialize)]
struct PremisesMeta {
    foundations: Vec<Foundation>,
    unplaced: BTreeMap<Id, u64>,
}

pub fn write_premises(
    store: &dyn ByteStore,
    key: &str,
    p: &Premises,
) -> Result<ContainerKind, String> {
    let meta = PremisesMeta {
        foundations: p.foundations.clone(),
        unplaced: p.unplaced.clone(),
    };
    SpatialSet::from_items_with_meta(p.buildings.clone(), &meta)?.write_to(store, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_premises(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<Premises, String> {
    let set = SpatialSet::<Building>::open(store, key)?;
    let meta: PremisesMeta = set.meta()?;
    let buildings = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    Ok(Premises {
        buildings,
        foundations: meta.foundations,
        unplaced: meta.unplaced,
    })
}

impl SpatialItem for Facility {
    fn item_id(&self) -> Id {
        self.id
    }
    fn item_bounds(&self) -> Bounds {
        geometry_bounds(&self.geometry)
    }
}

#[derive(Serialize, Deserialize)]
struct ServicesMeta {
    millraces: Vec<Millrace>,
}

pub fn write_services(
    store: &dyn ByteStore,
    key: &str,
    s: &LocalWorks,
) -> Result<ContainerKind, String> {
    let meta = ServicesMeta {
        millraces: s.millraces.clone(),
    };
    SpatialSet::from_items_with_meta(s.sites.clone(), &meta)?.write_to(store, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_services(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<LocalWorks, String> {
    let set = SpatialSet::<Facility>::open(store, key)?;
    let meta: ServicesMeta = set.meta()?;
    let sites = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    Ok(LocalWorks {
        sites,
        millraces: meta.millraces,
    })
}

// --- Non-spatial structured records (`Document`) ---

pub fn write_document<T>(
    store: &dyn ByteStore,
    key: &str,
    value: &T,
) -> Result<ContainerKind, String>
where
    T: Clone + Serialize + serde::de::DeserializeOwned + Send + Sync + 'static,
{
    Document::new(value.clone()).write_to(store, key)?;
    Ok(ContainerKind::Document)
}

pub fn load_document<T>(store: Arc<dyn ByteStore>, key: String) -> Result<T, String>
where
    T: Clone + Serialize + serde::de::DeserializeOwned + Send + Sync + 'static,
{
    let doc = Document::<T>::open(store, key)?;
    Ok((*doc.get()?).clone())
}

pub fn write_past(
    store: &dyn ByteStore,
    key: &str,
    v: &WorldPast,
) -> Result<ContainerKind, String> {
    write_document(store, key, v)
}
pub fn write_chronicle(
    store: &dyn ByteStore,
    key: &str,
    v: &WorldChronicle,
) -> Result<ContainerKind, String> {
    write_document(store, key, v)
}
pub fn write_economy(
    store: &dyn ByteStore,
    key: &str,
    v: &Economy,
) -> Result<ContainerKind, String> {
    write_document(store, key, v)
}
pub fn write_notables(
    store: &dyn ByteStore,
    key: &str,
    v: &Notables,
) -> Result<ContainerKind, String> {
    write_document(store, key, v)
}
pub fn write_city_program(
    store: &dyn ByteStore,
    key: &str,
    v: &CityProgram,
) -> Result<ContainerKind, String> {
    write_document(store, key, v)
}
