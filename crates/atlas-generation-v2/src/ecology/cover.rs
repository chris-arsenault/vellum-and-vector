//! Flora, fungi and natural cover: the plant and fungal communities that stand on each
//! regime, and the stands they make. Each regime's layers (its tallest growth, its
//! ground and its fungi) are filled from the species of its arena that live there, the
//! dominant of each grown out over the land by competing fronts, so a forest is one
//! tree's here and another's there, and a fungal mire is capped by the stalks of its own
//! fungi. Disturbance comes as a finite set of scars, fires through dry fuel, windthrow
//! on exposed ground and floods on floodplains, each grown across the ground it can
//! cross and dated, so recovering ground stands in shrubs and young growth among old
//! canopy. Stands are traced from the stations; on street and ground maps the stands
//! hold trees, mushrooms, shrubs, reeds and boulders drawn to the size of their species.
use super::*;
use crate::chance::Front;
use crate::geography::Upstream;
use atlas_map::spatial::BoundsIndex;

/// Metres a typical disturbance scar reaches.
const SCAR_M: f64 = 8_000.;
/// Years over which a canopy closes again after a scar.
const RECOVERY_YEARS: f64 = 80.;
/// Fewer stations than this make a speck of stand, given to its neighbours.
const SPECK: usize = 3;
/// How unevenly a community's dominant species advances.
const ROUGHNESS: f64 = 0.6;
/// Metres within which one species dominates a stretch of its layer.
const DOMINANCE_M: f64 = 25_000.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CoverKind {
    Woodland,
    Fungal,
    Shrub,
    Grass,
    Moss,
    Reeds,
    BareRock,
    BareSoil,
    Clearing,
    WetGround,
}
const KINDS: [CoverKind; 10] = [
    CoverKind::Woodland,
    CoverKind::Fungal,
    CoverKind::Shrub,
    CoverKind::Grass,
    CoverKind::Moss,
    CoverKind::Reeds,
    CoverKind::BareRock,
    CoverKind::BareSoil,
    CoverKind::Clearing,
    CoverKind::WetGround,
];
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StandSample {
    pub kind: CoverKind,
    /// Share of the ground under living cover.
    pub abundance: f64,
    /// Closure of a woody canopy.
    pub woodland: f64,
    pub maturity: f64,
    pub disturbance: f64,
    /// Closure of a fungal canopy.
    #[serde(default)]
    pub fungal: f64,
    /// The dominant species of the tallest growth, the ground and the fungi.
    #[serde(default)]
    pub canopy: Option<Id>,
    #[serde(default)]
    pub ground: Option<Id>,
    #[serde(default)]
    pub fungus: Option<Id>,
}
impl StandSample {
    fn open(kind: CoverKind, abundance: f64) -> Self {
        Self {
            kind,
            abundance,
            woodland: 0.,
            maturity: 0.,
            disturbance: 0.,
            fungal: 0.,
            canopy: None,
            ground: None,
            fungus: None,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ObjectKind {
    Tree,
    Mushroom,
    Shrub,
    Deadwood,
    Boulder,
    ReedClump,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverObject {
    pub id: Id,
    pub stand: Id,
    pub kind: ObjectKind,
    pub point: Point,
    pub crown_m: f64,
    pub height_m: f64,
    pub pinned: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CoverControls {
    pub abundance: f64,
    /// How broad one species' dominance runs.
    pub stand_scale: f64,
    pub openness: f64,
    pub age: f64,
    pub disturbance: f64,
    /// How readily fungi take the tallest growth where they can.
    pub fungi: f64,
    pub zones: Vec<Zone<CoverKind>>,
    pub pins: Vec<CoverObject>,
}
impl Default for CoverControls {
    fn default() -> Self {
        Self {
            abundance: 0.67,
            stand_scale: 0.57,
            openness: 0.28,
            age: 0.6,
            disturbance: 0.27,
            fungi: 0.5,
            zones: vec![],
            pins: vec![],
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cover {
    pub stands: Vec<Patch<StandSample>>,
    pub objects: Vec<CoverObject>,
    /// Authored cover, opened corridors and later changes, over the natural stations.
    pub overrides: Vec<Patch<StandSample>>,
    grid: Option<crate::hydrology::StationGrid>,
    samples: Vec<Option<StandSample>>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CoverChange {
    pub cause: Id,
    pub footprint: Geometry,
    pub kind: CoverKind,
}
pub struct CoverQuery<'a> {
    cover: &'a Cover,
    overrides: PatchQuery<'a, StandSample>,
}
impl CoverQuery<'_> {
    pub fn at(&self, p: Point) -> Result<Option<StandSample>, String> {
        if let Some(o) = self.overrides.patch(p)? {
            return Ok(Some(o.value));
        }
        Ok(self.cover.station(p).and_then(|i| self.cover.samples[i]))
    }
}
impl Cover {
    /// Cover made only of stands and objects, with no natural stations under them.
    pub fn of_stands(stands: Vec<Patch<StandSample>>, objects: Vec<CoverObject>) -> Self {
        Self {
            overrides: stands,
            stands: vec![],
            objects,
            grid: None,
            samples: vec![],
        }
    }
    /// Every area of cover: the natural stands, then the authored and later cover that
    /// holds its ground over them.
    pub fn areas(&self) -> impl Iterator<Item = &Patch<StandSample>> {
        self.stands.iter().chain(&self.overrides)
    }
    pub fn query<'a>(&'a self, k: &'a dyn SpatialKernel) -> Result<CoverQuery<'a>, String> {
        Ok(CoverQuery {
            cover: self,
            overrides: PatchQuery::new(k, &self.overrides)
                .map_err(|e| format!("Cover overrides: {e}"))?,
        })
    }
    /// The natural cover of station `i`, on the soils' stations.
    pub fn at_station(&self, i: usize) -> Option<StandSample> {
        self.samples.get(i).copied().flatten()
    }
    fn station(&self, p: Point) -> Option<usize> {
        let c = self.grid.as_ref()?.around(p)?;
        let (i, _) = c.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1))?;
        Some(i)
    }
    pub fn features(&self) -> Vec<ProcessFeature> {
        let mut out: Vec<_> = self
            .stands
            .iter()
            .chain(&self.overrides)
            .map(|p| feature(p, "surface-cover", &class_name(p.value.kind)))
            .collect();
        out.extend(self.objects.iter().map(|o| ProcessFeature {
            id: o.id,
            layer: "surface-cover",
            kind: class_name(o.kind),
            geometry: Geometry::Point {
                coordinates: Position::XY(o.point),
            },
            attributes: json!({"stand":o.stand,"crownMetres":o.crown_m,"heightMetres":o.height_m,"pinned":o.pinned}),
        }));
        out
    }
    pub fn generate(
        d: &Domain<'_>,
        up: &Upstream<'_>,
        seed: u64,
        c: &CoverControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        finite_controls(&[
            c.abundance,
            c.openness,
            c.age,
            c.disturbance,
            c.stand_scale,
            c.fungi,
        ])?;
        let (soils, biomes, biota) = (up.get::<Soils>()?, up.get::<Biomes>()?, up.get::<Biota>()?);
        let land = soils.landscape()?;
        let s = Stations::over(d.k, land, d.lineage, d.outline.clone())?;
        let sites = super::habitats::sites(d, soils, &s)?;
        let a = Assembly {
            s: &s,
            sites: &sites,
            biomes,
            biota,
            parent,
            seed,
            c,
        };
        let community = Community {
            canopy: a.dominance(Layer::Canopy),
            ground: a.dominance(Layer::Ground),
            fungus: a.dominance(Layer::Fungus),
        };
        let ages = scars(&s, &sites, biomes, seed, c);
        let mut samples = vec![None; land.len()];
        let gaps = land.spacing() * 6.;
        for i in (0..land.len()).filter(|&i| land.land(i)) {
            let n = perturb(seed, s.point(i), gaps);
            samples[i] = a.stand(i, &community, ages[i], n);
        }
        let mut cover = Self {
            stands: vec![],
            objects: vec![],
            overrides: vec![],
            grid: Some(land.grid),
            samples,
        };
        cover.stands = cover.trace(d, &s)?;
        if let Some(parent) = parent {
            for o in &parent.overrides {
                if let Some(g) =
                    d.k.overlay(
                        &o.geometry,
                        &d.outline,
                        atlas_map::spatial::Overlay::Intersection,
                    )?
                    .and_then(atlas_map::regions::polygon)
                {
                    cover.overrides.push(Patch {
                        geometry: g,
                        ..o.clone()
                    });
                }
            }
        }
        for zone in &c.zones {
            cover.overrides.retain(|s| s.id != zone.id);
            let abundance = if zone.kind == CoverKind::Clearing {
                0.
            } else {
                c.abundance
            };
            let mut value = StandSample::open(zone.kind, abundance);
            value.maturity = c.age;
            if zone.kind == CoverKind::Woodland {
                value.woodland = abundance;
            }
            cover.overrides.push(Patch {
                id: zone.id,
                source: None,
                value,
                geometry: zone.geometry.clone(),
                scale_m: land.spacing(),
                seed,
                pinned: true,
            });
        }
        cover.open_corridors(d, seed);
        let pins = cover_pins(d, parent, c)?;
        cover.objects = cover.populate(d, biota, seed, pins)?;
        Ok(cover)
    }
    /// Each connected stretch of one kind and age of cover, as a stand.
    fn trace(&self, d: &Domain<'_>, s: &Stations<'_>) -> Result<Vec<Patch<StandSample>>, String> {
        let mut labels: Vec<u8> = self
            .samples
            .iter()
            .map(|v| {
                v.map_or(0, |v| {
                    let k = KINDS.iter().position(|&k| k == v.kind).unwrap() as u8;
                    let age = u8::from(v.maturity > 0.3) + u8::from(v.maturity > 0.7);
                    1 + k * 3 + age
                })
            })
            .collect();
        s.absorb(&mut labels, SPECK, &|_, _| true);
        let mut out = vec![];
        for super::stations::Group {
            label,
            cells,
            geometry,
        } in s.regions(&labels)?
        {
            let kind = KINDS[((label - 1) / 3) as usize];
            let members: Vec<StandSample> = cells.iter().filter_map(|&i| self.samples[i]).collect();
            if members.is_empty() {
                continue;
            }
            let n = members.len() as f64;
            let mean = |f: fn(&StandSample) -> f64| members.iter().map(f).sum::<f64>() / n;
            let common = |f: fn(&StandSample) -> Option<Id>| {
                let mut counts = std::collections::BTreeMap::<Id, usize>::new();
                for m in &members {
                    if let Some(id) = f(m) {
                        *counts.entry(id).or_default() += 1;
                    }
                }
                counts
                    .into_iter()
                    .max_by_key(|&(id, c)| (c, std::cmp::Reverse(id)))
                    .map(|(id, _)| id)
            };
            let value = StandSample {
                kind,
                abundance: mean(|m| m.abundance),
                woodland: mean(|m| m.woodland),
                maturity: mean(|m| m.maturity),
                disturbance: mean(|m| m.disturbance),
                fungal: mean(|m| m.fungal),
                canopy: common(|m| m.canopy),
                ground: common(|m| m.ground),
                fungus: common(|m| m.fungus),
            };
            let first = *cells.iter().min().unwrap();
            let id = d.id("stand", first);
            out.push(Patch {
                id,
                source: None,
                geometry,
                value,
                scale_m: s.land.spacing(),
                seed: id_seed(id),
                pinned: false,
            });
        }
        Ok(out)
    }
    /// Ground a later process reserved stays open.
    fn open_corridors(&mut self, d: &Domain<'_>, seed: u64) {
        for s in d.supports(&[SupportKind::Exclusion]) {
            let id = Id::v5(s.id, b"open corridor");
            self.overrides.retain(|patch| patch.id != id);
            self.overrides.push(Patch {
                id,
                source: Some(s.id),
                geometry: s.geometry.clone(),
                value: StandSample::open(CoverKind::Clearing, 0.),
                scale_m: s.width_m.max(1.),
                seed,
                pinned: true,
            });
        }
    }
    fn populate(
        &self,
        d: &Domain<'_>,
        biota: &Biota,
        seed: u64,
        pins: Vec<CoverObject>,
    ) -> Result<Vec<CoverObject>, String> {
        if pins.is_empty() && !d.detail.metric() {
            return Ok(vec![]);
        }
        let mut planting = Planting {
            q: self.query(d.k)?,
            stands: PatchQuery::new(d.k, &self.stands)?,
            exclusions: exclusion_index(d, self)?,
            biota,
            seed,
            fidelity: d.fidelity(),
            objects: vec![],
            occupied: BoundsIndex::default(),
        };
        planting.keep(pins)?;
        if d.detail.metric() {
            for stand in self.overrides.iter().chain(&self.stands) {
                planting.plant(d.k, stand)?;
            }
        }
        Ok(planting.objects)
    }
    /// A declared downstream change creates a new effective cover. It cannot erase a kept object.
    pub fn amended(&self, k: &dyn SpatialKernel, change: &CoverChange) -> Result<Self, String> {
        let mask = k.prepare_area(&change.footprint)?;
        let mut result = self.clone();
        for o in &self.objects {
            if o.pinned
                && mask.covers(&Geometry::Point {
                    coordinates: Position::XY(o.point),
                })?
            {
                return Err("Cover change conflicts with a pinned object".into());
            }
        }
        result.objects.clear();
        for o in &self.objects {
            if !mask.covers(&Geometry::Point {
                coordinates: Position::XY(o.point),
            })? {
                result.objects.push(o.clone())
            }
        }
        for s in &self.overrides {
            if s.pinned
                && s.value.kind != change.kind
                && mask
                    .intersection(&s.geometry)?
                    .and_then(atlas_map::regions::polygon)
                    .is_some()
            {
                return Err("Cover change intersects protected cover".into());
            }
        }
        let changed = Patch {
            id: Id::v5(change.cause, b"effective cover"),
            source: Some(change.cause),
            geometry: change.footprint.clone(),
            value: StandSample {
                disturbance: 1.,
                ..StandSample::open(
                    change.kind,
                    if change.kind == CoverKind::Grass {
                        0.55
                    } else {
                        0.
                    },
                )
            },
            seed: id_seed(change.cause),
            scale_m: 1.,
            pinned: false,
        };
        result.overrides.push(changed);
        Ok(result)
    }
}
fn halo([x, y]: Point, r: f64) -> Bounds {
    Bounds(x - r, y - r, x + r, y + r)
}
/// The dominant species of each layer at each station.
struct Community {
    canopy: Vec<Option<Id>>,
    ground: Vec<Option<Id>>,
    fungus: Vec<Option<Id>>,
}
#[derive(Clone, Copy, PartialEq)]
enum Layer {
    Canopy,
    Ground,
    Fungus,
}
/// What cover assembles its communities from: the stations with their soil and air,
/// the regimes, the species, the parent's cover and the controls.
struct Assembly<'a> {
    s: &'a Stations<'a>,
    sites: &'a [Option<super::habitats::Site>],
    biomes: &'a Biomes,
    biota: &'a Biota,
    parent: Option<&'a Cover>,
    seed: u64,
    c: &'a CoverControls,
}
/// Whether a species can make up a layer of regime `h`, and how strongly it competes.
fn fits(sp: &Species, l: Layer, h: Habitat, fungi: f64, style: f64) -> f64 {
    use Form::*;
    match (l, sp.kingdom, sp.form) {
        (Layer::Canopy, Kingdom::Plant, Canopy) if h.wooded() => 1.,
        (Layer::Canopy, Kingdom::Fungus, Stalk) if h.fungal() => 1.6,
        // Fungal stalks rise among trees and reeds where their arena leans to fungi.
        (Layer::Canopy, Kingdom::Fungus, Stalk) if h.wooded() || h.wet() => {
            (style + fungi - 0.9).max(0.) * 1.2
        }
        (Layer::Canopy, Kingdom::Plant, Emergent) if h.wet() => 1.,
        (Layer::Canopy, Kingdom::Plant, Shrub) if !h.wooded() && !h.wet() => 0.8,
        (Layer::Ground, Kingdom::Plant, Grass | Herb | Mat | Shrub) => {
            if sp.form == Shrub && h.wooded() {
                0.5
            } else {
                1.
            }
        }
        (Layer::Ground, Kingdom::Plant, Emergent) if h.wet() => 0.8,
        (Layer::Ground, Kingdom::Microbe, Crust | Bloom) => 0.5,
        (Layer::Fungus, Kingdom::Fungus, Network | Shelf | Crust | Mat) => 1.,
        (Layer::Fungus, Kingdom::Fungus, Stalk) => 0.6,
        _ => 0.,
    }
}
impl Assembly<'_> {
    /// The dominant species of one layer over the land: each species competes from seeds
    /// where it lives, a front of its own growing across the stations it can hold.
    fn dominance(&self, l: Layer) -> Vec<Option<Id>> {
        let Self {
            s,
            sites,
            biomes,
            biota,
            parent,
            seed,
            c,
        } = *self;
        let land = s.land;
        let mut ids: Vec<Id> = vec![];
        let mut options: Vec<Vec<(u8, f64)>> = vec![vec![]; land.len()];
        let mut index = std::collections::BTreeMap::<Id, u8>::new();
        for i in (0..land.len()).filter(|&i| land.land(i)) {
            let (Some(site), Some(h), Some(a)) =
                (sites[i].as_ref(), biomes.at_station(i), biota.arena_at(i))
            else {
                continue;
            };
            let style = biota.arenas.get(a as usize).map_or(0.5, |a| a.style.fungal);
            let water = site.water();
            let inherited = parent.and_then(|p| p.dominant(s.point(i), l));
            for sp in biota
                .species
                .iter()
                .filter(|sp| sp.arenas.contains(&a) && biota.holds(sp, i))
            {
                let f = fits(sp, l, h, c.fungi, style);
                if f <= 0. || !sp.lives(h, &site.air, site.soil.salinity, water) {
                    continue;
                }
                let label = match index.get(&sp.id) {
                    Some(&l) => l,
                    None if ids.len() < 254 => {
                        ids.push(sp.id);
                        let l = ids.len() as u8;
                        index.insert(sp.id, l);
                        l
                    }
                    None => continue,
                };
                let w = f * sp.abundance * if inherited == Some(sp.id) { 1.6 } else { 1. };
                options[i].push((label, w));
            }
        }
        let reach = (DOMINANCE_M * (0.4 + 1.2 * c.stand_scale) / land.spacing()).max(2.);
        let draw = Chance::for_seed(seed, "dominant species seeds").nth(l as i32);
        let mut seeds = vec![];
        for (i, opts) in options.iter().enumerate() {
            for &(label, w) in opts {
                if draw.unit([i as f64, f64::from(label)]) < w / (reach * reach) {
                    seeds.push((i, label));
                }
            }
        }
        let labels = s.compete(
            &options,
            &seeds,
            &vec![0; land.len()],
            Chance::for_seed(seed, "dominant species fronts").nth(l as i32),
            ROUGHNESS,
        );
        labels
            .into_iter()
            .map(|l| (l > 0).then(|| ids[l as usize - 1]))
            .collect()
    }
    /// The cover of station `i`, from its community, the years since a scar last cleared
    /// it and the gap field there.
    fn stand(&self, i: usize, community: &Community, age: f64, gap: f64) -> Option<StandSample> {
        let (Some(site), Some(h)) = (self.sites[i].as_ref(), self.biomes.at_station(i)) else {
            return None;
        };
        let grown = Grown {
            canopy: community.canopy[i],
            ground: community.ground[i],
            fungus: community.fungus[i],
            age,
            gap,
        };
        Some(stand(h, site, &grown, self.biota, self.c))
    }
}
/// What grew at a station: its dominant species, the years since a scar last cleared
/// it, and the gap field there.
struct Grown {
    canopy: Option<Id>,
    ground: Option<Id>,
    fungus: Option<Id>,
    age: f64,
    gap: f64,
}
impl Cover {
    fn dominant(&self, p: Point, l: Layer) -> Option<Id> {
        let v = self
            .station(p)
            .and_then(|i| self.samples.get(i).copied().flatten())?;
        match l {
            Layer::Canopy => v.canopy,
            Layer::Ground => v.ground,
            Layer::Fungus => v.fungus,
        }
    }
}
/// The years since a disturbance last cleared each station, from a finite set of scars:
/// fires through dry fuel, windthrow on exposed ground and floods on floodplains, each
/// grown out over the ground it crosses. Infinite where none reached.
fn scars(
    s: &Stations<'_>,
    sites: &[Option<super::habitats::Site>],
    biomes: &Biomes,
    seed: u64,
    c: &CoverControls,
) -> Vec<f64> {
    let land = s.land;
    let mut age = vec![f64::INFINITY; land.len()];
    if c.disturbance <= 0. {
        return age;
    }
    #[derive(Clone, Copy, PartialEq)]
    enum Cause {
        Fire,
        Wind,
        Flood,
    }
    let fuel = |i: usize, cause: Cause| -> f64 {
        let (Some(site), Some(h)) = (sites[i].as_ref(), biomes.at_station(i)) else {
            return 0.;
        };
        match cause {
            Cause::Fire
                if !h.wet() && !h.barren() && !h.aquatic() && land.water[i] != Water::Channel =>
            {
                (0.2 + site.air.seasonal_contrast) * (1.2 - site.water().min(1.2))
            }
            Cause::Wind if h.wooded() || h.fungal() => {
                0.3 * (1. - (site.coast_m / 20_000.).min(1.)) + 0.3 * f64::from(site.slope > 0.15)
            }
            Cause::Flood => site.soil.flooding,
            _ => 0.,
        }
    };
    let reach = (SCAR_M / land.spacing()).max(1.5);
    let draw = Chance::for_seed(seed, "disturbance scars");
    let front = Front {
        chance: Chance::for_seed(seed, "disturbance fronts"),
        roughness: 0.7,
    };
    for (n, cause) in [Cause::Fire, Cause::Wind, Cause::Flood]
        .into_iter()
        .enumerate()
    {
        for i in (0..land.len()).filter(|&i| land.land(i)) {
            let f = fuel(i, cause);
            let key = [i as f64, n as f64];
            if f <= 0. || draw.unit(key) > f * c.disturbance * 2. / (reach * reach * 4.) {
                continue;
            }
            // Scars are mostly small, now and then vast; mostly old, some fresh.
            let extent = SCAR_M * draw.long_tail([key[0], key[1] + 0.5], 1.5).min(12.);
            let years = 300. * draw.unit([key[0], key[1] + 0.25]).powi(2) * (1.6 - c.age);
            let reached =
                front.arrivals(s, &[i], extent, |_, j| (fuel(j, cause) > 0.).then_some(1.));
            for (j, t) in reached.into_iter().enumerate() {
                if t.is_finite() && years < age[j] {
                    age[j] = years;
                }
            }
        }
    }
    age
}
/// The cover of one station.
fn stand(
    h: Habitat,
    site: &super::habitats::Site,
    grown: &Grown,
    biota: &Biota,
    c: &CoverControls,
) -> StandSample {
    let Grown {
        canopy, age, gap, ..
    } = *grown;
    let fungal_canopy = canopy
        .and_then(|id| biota.species_of(id))
        .is_some_and(|sp| sp.kingdom == Kingdom::Fungus);
    let (maturity, disturbance) = if age.is_finite() {
        (1. - (-age / RECOVERY_YEARS).exp(), (-age / 60.).exp())
    } else {
        ((c.age * (0.75 + 0.25 * gap)).clamp(0.2, 1.), 0.)
    };
    let soil = &site.soil;
    let lush = (0.55 + 0.45 * soil.productivity() + 0.15 * gap) * (0.4 + 0.9 * c.abundance);
    // Natural gaps open in old canopy where the gap field dips.
    let opened = if gap < -0.6 { 0.35 } else { 1. };
    let closure =
        (h.closure() * (0.25 + 0.75 * maturity) * lush * (1. - 0.5 * c.openness) * opened)
            .clamp(0., 1.);
    let canopied = closure >= 0.25 && canopy.is_some();
    let kind = cover_kind(h, soil, age, canopied, fungal_canopy);
    let abundance = match kind {
        CoverKind::BareRock | CoverKind::BareSoil => 0.08 * lush,
        CoverKind::WetGround => 0.3 * lush,
        _ => (0.45 + 0.55 * closure).min(1.) * lush.min(1.),
    }
    .clamp(0., 1.);
    StandSample {
        kind,
        abundance,
        woodland: if kind == CoverKind::Woodland {
            closure
        } else {
            0.
        },
        maturity,
        disturbance,
        fungal: if kind == CoverKind::Fungal {
            closure
        } else {
            0.
        },
        canopy,
        ground: grown.ground,
        fungus: grown.fungus,
    }
}
/// Bare ground where a regime is barren, and grass then shrubs where a scar in tall
/// growth is still young.
fn bare_or_recovering(h: Habitat, soil: &SoilSample, age: f64) -> Option<CoverKind> {
    if h.barren() {
        let rock = soil.depth_m < 0.2 || matches!(h, Habitat::Alpine | Habitat::GlowLichenBarrens);
        return Some(if rock {
            CoverKind::BareRock
        } else {
            CoverKind::BareSoil
        });
    }
    let tall = h.wooded() || h.fungal();
    (tall && age < 25.).then_some(if age < 6. {
        CoverKind::Grass
    } else {
        CoverKind::Shrub
    })
}
/// The kind of cover a regime's ground stands in: bare where barren, recovering where a
/// scar is young, its canopy's kind where one closes, else its open growth.
fn cover_kind(
    h: Habitat,
    soil: &SoilSample,
    age: f64,
    canopied: bool,
    fungal_canopy: bool,
) -> CoverKind {
    if let Some(kind) = bare_or_recovering(h, soil, age) {
        return kind;
    }
    if (h.wooded() || h.fungal() || h == Habitat::FungalMire) && canopied {
        return if fungal_canopy {
            CoverKind::Fungal
        } else if h.wet() && !h.wooded() {
            CoverKind::Reeds
        } else {
            CoverKind::Woodland
        };
    }
    match h {
        Habitat::Bog | Habitat::Fen | Habitat::Tundra => CoverKind::Moss,
        _ if h.wet() && soil.anaerobic > 0.9 && !canopied => CoverKind::WetGround,
        _ if h.wet() => CoverKind::Reeds,
        Habitat::Scrub | Habitat::CoastalHeath | Habitat::FogHeath | Habitat::BarrowHeath => {
            CoverKind::Shrub
        }
        _ => CoverKind::Grass,
    }
}
fn cover_pins(
    d: &Domain<'_>,
    parent: Option<&Cover>,
    c: &CoverControls,
) -> Result<Vec<CoverObject>, String> {
    let mut pins = vec![];
    if let Some(p) = parent {
        let mask = d.k.prepare_area(&d.outline)?;
        for o in &p.objects {
            if mask.covers(&Geometry::Point {
                coordinates: Position::XY(o.point),
            })? {
                pins.push(o.clone())
            }
        }
    }
    for pin in &c.pins {
        if !(pin.crown_m > 0.
            && pin.height_m >= 0.
            && pin.height_m.is_finite()
            && pin.crown_m.is_finite())
        {
            return Err("A pinned cover object needs valid physical dimensions".into());
        }
        pins.retain(|o| o.id != pin.id);
        pins.push(CoverObject {
            pinned: true,
            ..pin.clone()
        });
    }
    Ok(pins)
}
/// The trees, mushrooms, shrubs, reeds and boulders of a street or ground map as they
/// are placed: where cover lies, what keeps ground open, and what already stands.
struct Planting<'a> {
    q: CoverQuery<'a>,
    stands: PatchQuery<'a, StandSample>,
    exclusions: Box<dyn SpatialIndex + 'a>,
    biota: &'a Biota,
    seed: u64,
    fidelity: f64,
    objects: Vec<CoverObject>,
    occupied: BoundsIndex,
}
impl Planting<'_> {
    /// Keep the parent's and an author's objects where open ground does not refuse them.
    fn keep(&mut self, pins: Vec<CoverObject>) -> Result<(), String> {
        for object in pins {
            let open = self
                .q
                .at(object.point)?
                .is_none_or(|v| v.kind == CoverKind::Clearing || v.kind == CoverKind::WetGround);
            if enroaches(&*self.exclusions, object.point, object.crown_m)? || open {
                if object.pinned {
                    return Err(
                        "A kept plant or stone conflicts with open water or a clearing".into(),
                    );
                }
                continue;
            }
            self.occupied.push(halo(object.point, object.crown_m * 0.5));
            self.objects.push(object)
        }
        Ok(())
    }
    /// What a stand holds and how big: the object kind, its height, and the crown it
    /// spreads, from its species and how mature it stands.
    fn form_of(&self, v: &StandSample) -> Option<(ObjectKind, f64, f64)> {
        let size = |id: Option<Id>, default: f64| {
            id.and_then(|id| self.biota.species_of(id))
                .map_or(default, |s| s.size_m)
        };
        let (kind, height) = match v.kind {
            CoverKind::Woodland => (ObjectKind::Tree, size(v.canopy, 18.)),
            CoverKind::Fungal => (ObjectKind::Mushroom, size(v.canopy, 6.)),
            CoverKind::Shrub => (ObjectKind::Shrub, size(v.ground, 2.).min(6.)),
            CoverKind::Reeds => (
                ObjectKind::ReedClump,
                size(v.canopy.or(v.ground), 2.).min(5.),
            ),
            CoverKind::BareRock => (ObjectKind::Boulder, 1.5),
            _ => return None,
        };
        // Young stands stand lower.
        let height = height * (0.35 + 0.65 * v.maturity.max(0.2));
        let crown = match kind {
            ObjectKind::Tree => height * 0.35,
            ObjectKind::Mushroom => height * 0.6,
            ObjectKind::Boulder => 2.4,
            _ => height * 0.8,
        }
        .max(0.5);
        (crown >= self.fidelity * 0.65 && v.abundance > 0.).then_some((kind, height, crown))
    }
    /// Whether ground already open or occupied refuses a crown at `p`.
    fn crowded(&self, p: Point, crown: f64) -> Result<bool, String> {
        if enroaches(&*self.exclusions, p, crown)? {
            return Ok(true);
        }
        Ok(self.occupied.query(halo(p, crown * 0.5)).iter().any(|&i| {
            let prev = &self.objects[i];
            (p[0] - prev.point[0]).hypot(p[1] - prev.point[1]) < (crown + prev.crown_m) * 0.5
        }))
    }
    /// Authored and later cover holds its ground over the natural stands under it.
    fn owner(&self, p: Point) -> Result<Option<Id>, String> {
        Ok(match self.q.overrides.patch(p)? {
            Some(o) => Some(o.id),
            None => self.stands.patch(p)?.map(|s| s.id),
        })
    }
    /// Place a stand's objects: a clustered thinning intensity varies inside the stand,
    /// and the canopy clearance keeps crowns from overlapping in this and adjoining stands.
    fn plant(&mut self, k: &dyn SpatialKernel, stand: &Patch<StandSample>) -> Result<(), String> {
        let v = stand.value;
        let Some((kind, height, base)) = self.form_of(&v) else {
            return Ok(());
        };
        let draw = Chance::for_seed(self.seed, "individual cover").about(&stand.id.to_bytes());
        let rate = v.abundance.max(v.woodland).max(v.fungal) / (base * base) * 1.7;
        let points = draw
            .poisson_points(0, k.bounds(&stand.geometry)?, rate, |p| {
                rate * (0.56 + 0.44 * perturb(stand.seed, p, base * 5.)).clamp(0., 1.)
            })
            .map_err(str::to_owned)?;
        for (i, p) in points.into_iter().enumerate() {
            let crown = base * draw.between(p, [0.6, 1.38]);
            if self.owner(p)? != Some(stand.id) || self.crowded(p, crown)? {
                continue;
            }
            let dead = kind == ObjectKind::Tree && draw.unit([p[1], p[0]]) < v.disturbance * 0.14;
            let (kind, height) = match kind {
                _ if dead => (ObjectKind::Deadwood, crown * 0.24),
                ObjectKind::Boulder => (kind, crown * 0.62),
                _ => (kind, height * crown / base),
            };
            self.objects.push(CoverObject {
                id: Id::v5(stand.id, &(i as u64).to_be_bytes()),
                stand: stand.id,
                kind,
                point: p,
                crown_m: crown,
                height_m: height,
                pinned: false,
            });
            self.occupied.push(halo(p, crown * 0.5));
        }
        Ok(())
    }
}
fn exclusion_index<'a>(
    d: &'a Domain<'_>,
    cover: &Cover,
) -> Result<Box<dyn SpatialIndex + 'a>, String> {
    let mut shapes: Vec<_> = cover
        .overrides
        .iter()
        .filter(|s| s.pinned && s.value.kind == CoverKind::Clearing)
        .map(|s| s.geometry.clone())
        .collect();
    for s in d.supports(&[SupportKind::Lake]) {
        shapes.push(s.geometry.clone());
    }
    // River water stands bare; its banks keep their cover.
    for s in d.supports(&[SupportKind::River]) {
        if let Some(g) = d.k.buffer(&s.geometry, (s.width_m * 0.5).max(0.25))? {
            shapes.push(g);
        }
    }
    d.k.index(&shapes)
}
fn enroaches(exclusions: &dyn SpatialIndex, p: Point, diameter: f64) -> Result<bool, String> {
    let radius = diameter * 0.5;
    Ok(exclusions
        .distances(halo(p, radius), Position::XY(p))?
        .iter()
        .any(|(_, dist)| *dist < radius))
}
