//! Curated container persistence for Hydrology (`WaterNetwork`, `IceGeography`), Ecology
//! (`NaturalRegions`, `Soils`, `Biomes`, `Biota`, `Cover`, `Wildlife`, `Resources`), and
//! Magic (`MagicSources` and all 8 craft products).
use crate::{
    crafts::{
        CraftMeetingDomain, CraftProduct, Landscape, MagicLocusDomain, Meeting, Tear, WorldChange,
    },
    detail::DetailTrigger,
    ecology::{
        Arena, Biomes, Biota, Body, Catena, Community, Cover, CoverObject, Danger, Dangerous,
        DepositDomain, FaunaDomain, Fixed, Habitat, Held, Lair, Link, LoessSheet, NaturalRegion,
        NaturalRegions, Patch, Regime, ResourceSite, Resources, Scar, Signature, SoilKind,
        SoilRegion, Soils, Species, StandDomain, StandSample, Taxon, WildRange, Wildlife, Zone,
    },
    hydrology::{
        Amendment, AuroraBinding, CascadeDomain, GlacierDomain, HydroFeature, IceGeography,
        KarstDomain, Lake, LakeDomain, Meltwater, Reach, Reshaping, RiverBinding, RiverMouthDomain,
        WaterNetwork,
    },
    magic_foundations::{MagicSources, Source, SourceBinding, SourceNotice},
    spatial::{intersects, xy, Point},
    store::{
        compact_id, geometry_bounds, pack::ContainerKind, ByteStore, KeyedTable, PersistentProduct,
        SpatialEdge, SpatialGraph, SpatialItem, SpatialNode, SpatialSet,
    },
};
use atlas_map::{Bounds, Geometry, Id};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

// --- WaterNetwork (`SpatialGraph`) ---

#[derive(Clone, Serialize, Deserialize)]
struct HydroNode {
    #[serde(with = "compact_id")]
    id: Id,
    point: Point,
}
impl SpatialNode for HydroNode {
    fn node_id(&self) -> Id {
        self.id
    }
    fn node_point(&self) -> [f64; 2] {
        self.point
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct HydroEdge {
    #[serde(with = "compact_id")]
    start: Id,
    #[serde(with = "compact_id")]
    end: Id,
    reach: Reach,
}
impl SpatialEdge for HydroEdge {
    fn edge_id(&self) -> Id {
        self.reach.id
    }
    fn start_node(&self) -> Id {
        self.start
    }
    fn end_node(&self) -> Id {
        self.end
    }
    fn edge_bounds(&self) -> Bounds {
        geometry_bounds(&self.reach.geometry)
    }
}

#[derive(Serialize, Deserialize)]
struct WaterMeta {
    lakes: Vec<Lake>,
    landforms: Vec<HydroFeature>,
    amendments: Vec<Amendment>,
    reshaping: Option<Arc<Reshaping>>,
    bindings: BTreeMap<Id, RiverBinding>,
    notices: BTreeMap<Id, String>,
    detail_triggers: Vec<DetailTrigger>,
}

fn reach_endpoints(g: &Geometry) -> (Point, Point) {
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

pub fn write_water(
    store: &dyn ByteStore,
    key: &str,
    w: &WaterNetwork,
) -> Result<ContainerKind, String> {
    let mut nodes = Vec::with_capacity(w.reaches.len() * 2);
    let mut edges = Vec::with_capacity(w.reaches.len());
    for reach in &w.reaches {
        let (p0, p1) = reach_endpoints(&reach.geometry);
        let start = Id::v5(reach.id, b"start");
        let end = reach.downstream.unwrap_or_else(|| Id::v5(reach.id, b"end"));
        nodes.push(HydroNode {
            id: start,
            point: p0,
        });
        nodes.push(HydroNode { id: end, point: p1 });
        edges.push(HydroEdge {
            start,
            end,
            reach: reach.clone(),
        });
    }
    let meta = WaterMeta {
        lakes: w.lakes.clone(),
        landforms: w.landforms.clone(),
        amendments: w.amendments.clone(),
        reshaping: w.reshaping.clone(),
        bindings: w.bindings.clone(),
        notices: w.notices.clone(),
        detail_triggers: w.detail_triggers.clone(),
    };
    SpatialGraph::from_parts_with_meta(nodes, edges, &meta)?.write_to(store, key)?;
    w.cascades
        .write_beside(store, crate::resolution::FamilyKey::Cascades, key)?;
    w.lake_subjects
        .write_beside(store, crate::resolution::FamilyKey::Lakes, key)?;
    w.mouths
        .write_beside(store, crate::resolution::FamilyKey::RiverMouths, key)?;
    w.karst
        .write_beside(store, crate::resolution::FamilyKey::Karst, key)?;
    Ok(ContainerKind::SpatialGraph)
}

pub fn load_water(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<WaterNetwork, String> {
    let cascades = crate::resolution::SubjectSet::<CascadeDomain>::load_beside(
        store.clone(),
        crate::resolution::FamilyKey::Cascades,
        &key,
        slice,
    )?;
    let lake_subjects = crate::resolution::SubjectSet::<LakeDomain>::load_beside(
        store.clone(),
        crate::resolution::FamilyKey::Lakes,
        &key,
        slice,
    )?;
    let mouths = crate::resolution::SubjectSet::<RiverMouthDomain>::load_beside(
        store.clone(),
        crate::resolution::FamilyKey::RiverMouths,
        &key,
        slice,
    )?;
    let karst = crate::resolution::SubjectSet::<KarstDomain>::load_beside(
        store.clone(),
        crate::resolution::FamilyKey::Karst,
        &key,
        slice,
    )?;
    let graph = SpatialGraph::<HydroNode, HydroEdge>::open(store, key)?;
    let meta: WaterMeta = graph.meta()?;
    let edges = match slice {
        Some(b) => graph.query_edges(b)?,
        None => graph.load_all()?.1,
    };
    let reaches = edges.into_iter().map(|e| e.reach).collect();
    let (lakes, landforms) = match slice {
        Some(b) => (
            meta.lakes
                .into_iter()
                .filter(|l| intersects(geometry_bounds(&l.geometry), b))
                .collect(),
            meta.landforms
                .into_iter()
                .filter(|f| intersects(geometry_bounds(&f.geometry), b))
                .collect(),
        ),
        None => (meta.lakes, meta.landforms),
    };
    let reshaping = match (meta.reshaping, slice) {
        (Some(r), Some(b)) => Some(Arc::new(r.cropped(b))),
        (other, _) => other,
    };
    Ok(WaterNetwork {
        reaches,
        lakes,
        landforms,
        amendments: meta.amendments,
        reshaping,
        bindings: meta.bindings,
        notices: meta.notices,
        detail_triggers: meta.detail_triggers,
        cascades,
        lake_subjects: Box::new(lake_subjects),
        mouths: Box::new(mouths),
        karst: Box::new(karst),
    })
}

// --- IceGeography (`SpatialSet`) ---

impl SpatialItem for HydroFeature {
    fn item_id(&self) -> Id {
        self.id
    }
    fn item_bounds(&self) -> Bounds {
        geometry_bounds(&self.geometry)
    }
}

#[derive(Serialize, Deserialize)]
struct IceMeta {
    meltwater: Vec<Meltwater>,
    aurora: Vec<AuroraBinding>,
    amendments: Vec<Amendment>,
    reshaping: Option<Arc<Reshaping>>,
    detail_triggers: Vec<DetailTrigger>,
}

pub fn write_ice(
    store: &dyn ByteStore,
    key: &str,
    ice: &IceGeography,
) -> Result<ContainerKind, String> {
    let meta = IceMeta {
        meltwater: ice.meltwater.clone(),
        aurora: ice.aurora.clone(),
        amendments: ice.amendments.clone(),
        reshaping: ice.reshaping.clone(),
        detail_triggers: ice.detail_triggers.clone(),
    };
    SpatialSet::from_items_with_meta(ice.records.clone(), &meta)?.write_to(store, key)?;
    ice.glaciers
        .write_beside(store, crate::resolution::FamilyKey::Glaciers, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_ice(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<IceGeography, String> {
    let glaciers = crate::resolution::SubjectSet::<GlacierDomain>::load_beside(
        store.clone(),
        crate::resolution::FamilyKey::Glaciers,
        &key,
        slice,
    )?;
    let set = SpatialSet::<HydroFeature>::open(store, key)?;
    let meta: IceMeta = set.meta()?;
    let records = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    let reshaping = match (meta.reshaping, slice) {
        (Some(r), Some(b)) => Some(Arc::new(r.cropped(b))),
        (other, _) => other,
    };
    Ok(IceGeography {
        records,
        meltwater: meta.meltwater,
        aurora: meta.aurora,
        amendments: meta.amendments,
        reshaping,
        detail_triggers: meta.detail_triggers,
        glaciers,
    })
}

// --- MagicSources & 8 Crafts (`SpatialSet`) ---

impl SpatialItem for Source {
    fn item_id(&self) -> Id {
        self.id
    }
    fn item_bounds(&self) -> Bounds {
        let b = geometry_bounds(&self.geometry);
        let pad = self.radius_m.max(0.);
        Bounds(b.0 - pad, b.1 - pad, b.2 + pad, b.3 + pad)
    }
}

#[derive(Serialize, Deserialize)]
struct MagicSourcesMeta {
    notices: Vec<SourceNotice>,
    bindings: Vec<SourceBinding>,
    periodic_width: Option<f64>,
}

pub fn write_magic_sources(
    store: &dyn ByteStore,
    key: &str,
    m: &MagicSources,
) -> Result<ContainerKind, String> {
    let meta = MagicSourcesMeta {
        notices: m.notices.clone(),
        bindings: m.bindings.clone(),
        periodic_width: m.periodic_width,
    };
    SpatialSet::from_items_with_meta(m.records.clone(), &meta)?.write_to(store, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_magic_sources(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<MagicSources, String> {
    let set = SpatialSet::<Source>::open(store, key)?;
    let meta: MagicSourcesMeta = set.meta()?;
    let records = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    Ok(MagicSources {
        records,
        notices: meta.notices,
        bindings: meta.bindings,
        periodic_width: meta.periodic_width,
    })
}

impl SpatialItem for Landscape {
    fn item_id(&self) -> Id {
        self.id
    }
    fn item_bounds(&self) -> Bounds {
        let b = geometry_bounds(&self.geometry);
        let pad = self.reach_m.max(0.);
        Bounds(b.0 - pad, b.1 - pad, b.2 + pad, b.3 + pad)
    }
}

#[derive(Serialize, Deserialize)]
struct CraftMeta {
    meetings: Vec<Meeting>,
    bindings: Vec<Source>,
    changes: Vec<WorldChange>,
    earthworks: Vec<Amendment>,
    tears: Vec<Tear>,
    #[serde(default)]
    local_sites: Vec<crate::crafts::LocalSite>,
    notices: BTreeMap<Id, String>,
}

pub fn write_craft(
    store: &dyn ByteStore,
    key: &str,
    c: &CraftProduct,
) -> Result<ContainerKind, String> {
    let meta = CraftMeta {
        meetings: c.meetings.clone(),
        bindings: c.bindings.clone(),
        changes: c.changes.clone(),
        earthworks: c.earthworks.clone(),
        tears: c.tears.clone(),
        local_sites: c.local_sites.clone(),
        notices: c.notices.clone(),
    };
    SpatialSet::from_items_with_meta(c.landscapes.clone(), &meta)?.write_to(store, key)?;
    c.loci
        .write_beside(store, crate::resolution::FamilyKey::MagicLoci, key)?;
    c.meeting_subjects
        .write_beside(store, crate::resolution::FamilyKey::CraftMeetings, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_craft(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<CraftProduct, String> {
    let loci = crate::resolution::SubjectSet::<MagicLocusDomain>::load_beside(
        store.clone(),
        crate::resolution::FamilyKey::MagicLoci,
        &key,
        slice,
    )?;
    let meeting_subjects = crate::resolution::SubjectSet::<CraftMeetingDomain>::load_beside(
        store.clone(),
        crate::resolution::FamilyKey::CraftMeetings,
        &key,
        slice,
    )?;
    let set = SpatialSet::<Landscape>::open(store, key)?;
    let meta: CraftMeta = set.meta()?;
    let landscapes = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    Ok(CraftProduct {
        landscapes,
        meetings: meta.meetings,
        bindings: meta.bindings,
        changes: meta.changes,
        earthworks: meta.earthworks,
        tears: meta.tears,
        local_sites: meta.local_sites,
        notices: meta.notices,
        loci: Box::new(loci),
        meeting_subjects: Box::new(meeting_subjects),
    })
}

// --- Resources (`SpatialSet`) ---

impl SpatialItem for ResourceSite {
    fn item_id(&self) -> Id {
        self.id
    }
    fn item_bounds(&self) -> Bounds {
        geometry_bounds(&self.geometry)
    }
}

pub fn write_resources(
    store: &dyn ByteStore,
    key: &str,
    r: &Resources,
) -> Result<ContainerKind, String> {
    SpatialSet::from_items(r.sites.clone()).write_to(store, key)?;
    r.deposits
        .write_beside(store, crate::resolution::FamilyKey::Deposits, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_resources(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<Resources, String> {
    let deposits = crate::resolution::SubjectSet::<DepositDomain>::load_beside(
        store.clone(),
        crate::resolution::FamilyKey::Deposits,
        &key,
        slice,
    )?;
    let set = SpatialSet::<ResourceSite>::open(store, key)?;
    let sites = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    Ok(Resources {
        sites,
        deposits: Box::new(deposits),
    })
}

// --- NaturalRegions (`SpatialSet` preserving region/body ordinal indices) ---

#[derive(Clone, Serialize, Deserialize)]
enum RegionEntry {
    Region(u32, NaturalRegion),
    Body(u32, Body),
}

impl SpatialItem for RegionEntry {
    fn item_id(&self) -> Id {
        match self {
            Self::Region(_, r) => r.id,
            Self::Body(_, b) => b.id,
        }
    }
    fn item_bounds(&self) -> Bounds {
        match self {
            Self::Region(_, r) => geometry_bounds(&r.geometry),
            Self::Body(_, b) => geometry_bounds(&b.geometry),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct RegionsMeta {
    least_km2: f64,
    links: Vec<Link>,
}

pub fn write_regions(
    store: &dyn ByteStore,
    key: &str,
    nr: &NaturalRegions,
) -> Result<ContainerKind, String> {
    let mut items = Vec::with_capacity(nr.regions.len() + nr.bodies.len());
    for (i, r) in nr.regions.iter().enumerate() {
        items.push(RegionEntry::Region(i as u32, r.clone()));
    }
    for (i, b) in nr.bodies.iter().enumerate() {
        items.push(RegionEntry::Body(i as u32, b.clone()));
    }
    let meta = RegionsMeta {
        least_km2: nr.least_km2,
        links: nr.links.clone(),
    };
    SpatialSet::from_items_with_meta(items, &meta)?.write_to(store, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_regions(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<NaturalRegions, String> {
    let set = SpatialSet::<RegionEntry>::open(store, key)?;
    let meta: RegionsMeta = set.meta()?;
    let items = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    let mut reg = Vec::new();
    let mut bod = Vec::new();
    for item in items {
        match item {
            RegionEntry::Region(i, r) => reg.push((i, r)),
            RegionEntry::Body(i, b) => bod.push((i, b)),
        }
    }
    reg.sort_by_key(|&(i, _)| i);
    bod.sort_by_key(|&(i, _)| i);
    Ok(NaturalRegions {
        regions: reg.into_iter().map(|(_, r)| r).collect(),
        least_km2: meta.least_km2,
        links: meta.links,
        bodies: bod.into_iter().map(|(_, b)| b).collect(),
    })
}

// --- Soils (`KeyedTable` indexed by place ordinal) ---

#[derive(Serialize, Deserialize)]
struct SoilsMeta {
    sheets: Vec<LoessSheet>,
    zones: Vec<Zone<SoilKind>>,
    regions: Vec<SoilRegion>,
}

pub fn write_soils(store: &dyn ByteStore, key: &str, s: &Soils) -> Result<ContainerKind, String> {
    let map: BTreeMap<u32, Catena> = s
        .catenas
        .iter()
        .enumerate()
        .map(|(i, c)| (i as u32, c.clone()))
        .collect();
    let meta = SoilsMeta {
        sheets: s.sheets.clone(),
        zones: s.zones.clone(),
        regions: s.regions.clone(),
    };
    KeyedTable::from_map_with_meta(map, &meta)?.write_to(store, key)?;
    Ok(ContainerKind::KeyedTable)
}

pub fn load_soils(store: Arc<dyn ByteStore>, key: String) -> Result<Soils, String> {
    let table = KeyedTable::<u32, Catena>::open(store, key)?;
    let meta: SoilsMeta = table.meta()?;
    let catenas = table.load_all()?.into_values().collect();
    Ok(Soils {
        catenas,
        sheets: meta.sheets,
        zones: meta.zones,
        regions: meta.regions,
    })
}

// --- Biomes (`SpatialSet`) ---

#[derive(Clone, Serialize, Deserialize)]
enum BiomeEntry {
    Region(u32, Patch<Regime>),
    Belt(u32, Patch<Regime>),
}
impl SpatialItem for BiomeEntry {
    fn item_id(&self) -> Id {
        match self {
            Self::Region(_, p) | Self::Belt(_, p) => p.id,
        }
    }
    fn item_bounds(&self) -> Bounds {
        match self {
            Self::Region(_, p) | Self::Belt(_, p) => geometry_bounds(&p.geometry),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct BiomesMeta {
    zones: Vec<Zone<Habitat>>,
    favoured: Vec<Zone<Habitat>>,
    places: Vec<Option<Habitat>>,
    place_region: Vec<Option<u32>>,
    held: Vec<(Id, Habitat)>,
}

pub fn write_biomes(store: &dyn ByteStore, key: &str, b: &Biomes) -> Result<ContainerKind, String> {
    let mut items = Vec::with_capacity(b.regions.len() + b.belts.len());
    for (i, p) in b.regions.iter().enumerate() {
        items.push(BiomeEntry::Region(i as u32, p.clone()));
    }
    for (i, p) in b.belts.iter().enumerate() {
        items.push(BiomeEntry::Belt(i as u32, p.clone()));
    }
    let meta = BiomesMeta {
        zones: b.zones.clone(),
        favoured: b.favoured.clone(),
        places: b.places.clone(),
        place_region: b.place_region.clone(),
        held: b.held.clone(),
    };
    SpatialSet::from_items_with_meta(items, &meta)?.write_to(store, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_biomes(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<Biomes, String> {
    let set = SpatialSet::<BiomeEntry>::open(store, key)?;
    let meta: BiomesMeta = set.meta()?;
    let items = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    let mut regions = Vec::new();
    let mut belts = Vec::new();
    for item in items {
        match item {
            BiomeEntry::Region(i, p) => regions.push((i, p)),
            BiomeEntry::Belt(i, p) => belts.push((i, p)),
        }
    }
    regions.sort_by_key(|&(i, _)| i);
    belts.sort_by_key(|&(i, _)| i);
    Ok(Biomes {
        zones: meta.zones,
        favoured: meta.favoured,
        places: meta.places,
        regions: regions.into_iter().map(|(_, p)| p).collect(),
        place_region: meta.place_region,
        belts: belts.into_iter().map(|(_, p)| p).collect(),
        held: meta.held,
    })
}

// --- Biota (`KeyedTable` indexed by species ordinal) ---

#[derive(Serialize, Deserialize)]
struct BiotaMeta {
    taxa: Vec<Taxon>,
    signatures: Vec<Signature>,
    arenas: Vec<Arena>,
    arena: Vec<u16>,
    haunts: BTreeMap<Id, Vec<u32>>,
    favoured: Vec<Zone<Id>>,
}

pub fn write_biota(store: &dyn ByteStore, key: &str, b: &Biota) -> Result<ContainerKind, String> {
    let map: BTreeMap<u32, Species> = b
        .species
        .iter()
        .enumerate()
        .map(|(i, s)| (i as u32, s.clone()))
        .collect();
    let meta = BiotaMeta {
        taxa: b.taxa.clone(),
        signatures: b.signatures.clone(),
        arenas: b.arenas.clone(),
        arena: b.arena.clone(),
        haunts: b.haunts.clone(),
        favoured: b.favoured.clone(),
    };
    KeyedTable::from_map_with_meta(map, &meta)?.write_to(store, key)?;
    Ok(ContainerKind::KeyedTable)
}

pub fn load_biota(store: Arc<dyn ByteStore>, key: String) -> Result<Biota, String> {
    let table = KeyedTable::<u32, Species>::open(store, key)?;
    let meta: BiotaMeta = table.meta()?;
    let species = table.load_all()?.into_values().collect();
    Ok(Biota {
        taxa: meta.taxa,
        species,
        signatures: meta.signatures,
        arenas: meta.arenas,
        arena: meta.arena,
        haunts: meta.haunts,
        favoured: meta.favoured,
    })
}

// --- Cover (`SpatialSet`) ---

#[derive(Clone, Serialize, Deserialize)]
enum CoverEntry {
    Stand(u32, Patch<StandSample>),
    Object(u32, CoverObject),
    Override(u32, Patch<StandSample>),
    Scar(u32, Scar),
}
impl SpatialItem for CoverEntry {
    fn item_id(&self) -> Id {
        match self {
            Self::Stand(_, p) | Self::Override(_, p) => p.id,
            Self::Object(_, o) => o.id,
            Self::Scar(_, s) => s.id,
        }
    }
    fn item_bounds(&self) -> Bounds {
        match self {
            Self::Stand(_, p) | Self::Override(_, p) => geometry_bounds(&p.geometry),
            Self::Object(_, o) => Bounds(
                o.point[0] - o.crown_m,
                o.point[1] - o.crown_m,
                o.point[0] + o.crown_m,
                o.point[1] + o.crown_m,
            ),
            Self::Scar(_, s) => geometry_bounds(&s.geometry),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct CoverMeta {
    drawn: bool,
    places: Vec<Option<StandSample>>,
    scars_fixed_km2: f64,
}

pub fn write_cover(store: &dyn ByteStore, key: &str, c: &Cover) -> Result<ContainerKind, String> {
    let mut items =
        Vec::with_capacity(c.stands.len() + c.objects.len() + c.overrides.len() + c.scars.len());
    for (i, p) in c.stands.iter().enumerate() {
        items.push(CoverEntry::Stand(i as u32, p.clone()));
    }
    for (i, o) in c.objects.iter().enumerate() {
        items.push(CoverEntry::Object(i as u32, o.clone()));
    }
    for (i, p) in c.overrides.iter().enumerate() {
        items.push(CoverEntry::Override(i as u32, p.clone()));
    }
    for (i, s) in c.scars.iter().enumerate() {
        items.push(CoverEntry::Scar(i as u32, s.clone()));
    }
    let meta = CoverMeta {
        drawn: c.drawn,
        places: c.places.clone(),
        scars_fixed_km2: c.scars_fixed_km2,
    };
    SpatialSet::from_items_with_meta(items, &meta)?.write_to(store, key)?;
    c.stand_subjects
        .write_beside(store, crate::resolution::FamilyKey::Stands, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_cover(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<Cover, String> {
    let stand_subjects = crate::resolution::SubjectSet::<StandDomain>::load_beside(
        store.clone(),
        crate::resolution::FamilyKey::Stands,
        &key,
        slice,
    )?;
    let set = SpatialSet::<CoverEntry>::open(store, key)?;
    let meta: CoverMeta = set.meta()?;
    let items = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    let (mut stands, mut objects, mut overrides, mut scars) = (vec![], vec![], vec![], vec![]);
    for item in items {
        match item {
            CoverEntry::Stand(i, p) => stands.push((i, p)),
            CoverEntry::Object(i, o) => objects.push((i, o)),
            CoverEntry::Override(i, p) => overrides.push((i, p)),
            CoverEntry::Scar(i, s) => scars.push((i, s)),
        }
    }
    stands.sort_by_key(|&(i, _)| i);
    objects.sort_by_key(|&(i, _)| i);
    overrides.sort_by_key(|&(i, _)| i);
    scars.sort_by_key(|&(i, _)| i);
    Ok(Cover {
        stands: stands.into_iter().map(|(_, p)| p).collect(),
        objects: objects.into_iter().map(|(_, o)| o).collect(),
        overrides: overrides.into_iter().map(|(_, p)| p).collect(),
        drawn: meta.drawn,
        places: meta.places,
        scars: scars.into_iter().map(|(_, s)| s).collect(),
        scars_fixed_km2: meta.scars_fixed_km2,
        stand_subjects: Box::new(stand_subjects),
    })
}

// --- Wildlife / Fauna (`SpatialSet`) ---

#[derive(Clone, Serialize, Deserialize)]
enum FaunaEntry {
    Range(u32, WildRange),
    Lair(u32, Lair),
    Dangerous(u32, Dangerous),
}
impl SpatialItem for FaunaEntry {
    fn item_id(&self) -> Id {
        match self {
            Self::Range(_, r) => r.id,
            Self::Lair(_, l) => l.id,
            Self::Dangerous(_, d) => d.id,
        }
    }
    fn item_bounds(&self) -> Bounds {
        match self {
            Self::Range(_, r) => geometry_bounds(&r.geometry),
            Self::Lair(_, l) => geometry_bounds(&l.geometry),
            Self::Dangerous(_, d) => geometry_bounds(&d.geometry),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct FaunaMeta {
    communities: Vec<Community>,
    species: Vec<Species>,
    fixed: Vec<Fixed>,
    held: Vec<Held>,
    danger: Danger,
}

pub fn write_wildlife(
    store: &dyn ByteStore,
    key: &str,
    w: &Wildlife,
) -> Result<ContainerKind, String> {
    let mut items = Vec::with_capacity(w.ranges.len() + w.lairs.len() + w.dangerous.len());
    for (i, r) in w.ranges.iter().enumerate() {
        items.push(FaunaEntry::Range(i as u32, r.clone()));
    }
    for (i, l) in w.lairs.iter().enumerate() {
        items.push(FaunaEntry::Lair(i as u32, l.clone()));
    }
    for (i, d) in w.dangerous.iter().enumerate() {
        items.push(FaunaEntry::Dangerous(i as u32, d.clone()));
    }
    let meta = FaunaMeta {
        communities: w.communities.clone(),
        species: w.species.clone(),
        fixed: w.fixed.clone(),
        held: w.held.clone(),
        danger: w.danger.clone(),
    };
    SpatialSet::from_items_with_meta(items, &meta)?.write_to(store, key)?;
    w.subjects
        .write_beside(store, crate::resolution::FamilyKey::Fauna, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_wildlife(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<Wildlife, String> {
    let subjects = crate::resolution::SubjectSet::<FaunaDomain>::load_beside(
        store.clone(),
        crate::resolution::FamilyKey::Fauna,
        &key,
        slice,
    )?;
    let set = SpatialSet::<FaunaEntry>::open(store, key)?;
    let meta: FaunaMeta = set.meta()?;
    let items = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    let mut ranges = Vec::new();
    let mut lairs = Vec::new();
    let mut dangerous = Vec::new();
    for item in items {
        match item {
            FaunaEntry::Range(i, r) => ranges.push((i, r)),
            FaunaEntry::Lair(i, l) => lairs.push((i, l)),
            FaunaEntry::Dangerous(i, d) => dangerous.push((i, d)),
        }
    }
    ranges.sort_by_key(|&(i, _)| i);
    lairs.sort_by_key(|&(i, _)| i);
    dangerous.sort_by_key(|&(i, _)| i);
    Ok(Wildlife {
        ranges: ranges.into_iter().map(|(_, r)| r).collect(),
        lairs: lairs.into_iter().map(|(_, l)| l).collect(),
        communities: meta.communities,
        species: meta.species,
        fixed: meta.fixed,
        held: meta.held,
        danger: meta.danger,
        dangerous: dangerous.into_iter().map(|(_, d)| d).collect(),
        subjects: Box::new(subjects),
    })
}
