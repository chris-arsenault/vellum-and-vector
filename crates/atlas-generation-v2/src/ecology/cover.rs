//! Flora, fungi and natural cover: what stands on each place now. Each place's layers
//! (its tallest growth, its ground and its fungi) are held by one of the species of its
//! land that live there, drawn by how well each fits the layer, so one forest is one
//! tree's and the next another's, and a fungal mire is capped by the stalks of its own
//! fungi. Its age is its history: fires, storms and floods reset standing growth
//! (`disturbance`), so a place that burns every fifty years stands mostly young and one
//! that floods once in centuries old, and the great scars a map shows are placed and
//! dated, each a stand of its own age within the stand around it. On city, street and
//! ground maps the stands are drawn and hold trees, mushrooms, shrubs, reeds and boulders
//! drawn to the size of their species; a world or region map draws no cover.
use super::*;
use crate::geography::Upstream;
use atlas_map::spatial::{BoundsIndex, Overlay};

mod disturbance;
use disturbance::Disturbance;
pub use disturbance::{Cause, Scar};

/// Years over which a canopy closes again after a scar.
const RECOVERY_YEARS: f64 = 80.;
/// Years over which the mark of a scar on its ground fades: ash, deadwood, raw silt.
const MARK_YEARS: f64 = 60.;
/// The share of an old canopy open in gaps where single trees have fallen, growing with
/// a stand's maturity.
const TREEFALL_GAPS: f64 = 0.15;
/// The power a species' fit is raised to as it is drawn to hold a place's layer: a
/// species at r of a rival's fit holds r³ / (1 + r³) of the places they share, as regimes
/// share ground at the default diversity.
const DOMINANCE_POWER: f64 = 3.;
/// How much more strongly a species competes where it dominated the parent map's ground,
/// so a refined map keeps its parent's stands in their places.
const INHERITED: f64 = 1.6;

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
    /// The share of a stand of tall growth reset so lately that it still stands in grass
    /// and shrubs: over a place, its ground spread across the ages its resets leave.
    #[serde(default)]
    pub young: f64,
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
    /// The scar that last reset it, if one did within the history cover remembers.
    #[serde(default)]
    pub origin: Option<Id>,
}
impl StandSample {
    fn open(kind: CoverKind, abundance: f64) -> Self {
        Self {
            kind,
            abundance,
            woodland: 0.,
            maturity: 0.,
            disturbance: 0.,
            young: 0.,
            fungal: 0.,
            canopy: None,
            ground: None,
            fungus: None,
            origin: None,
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
    pub openness: f64,
    /// How often fires, storms and floods reset standing growth: at one half each
    /// ground's stated return intervals, at one twice as often, at nought never. The age
    /// of the land follows from it.
    pub disturbance: f64,
    /// How readily fungal species take a stand's tallest growth where its regime and
    /// its land's communities allow them. Biomes' fungi sets how much ground is fungal,
    /// biogeography's how fungal communities lean.
    pub fungi: f64,
    pub zones: Vec<Zone<CoverKind>>,
    pub pins: Vec<CoverObject>,
}
impl Default for CoverControls {
    fn default() -> Self {
        Self {
            abundance: 0.67,
            openness: 0.28,
            disturbance: 0.5,
            fungi: 0.5,
            zones: vec![],
            pins: vec![],
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cover {
    /// Each place's stand, then the stands of the scars the map fixes, oldest first, so
    /// a younger stand holds its ground over an older.
    pub stands: Vec<Patch<StandSample>>,
    pub objects: Vec<CoverObject>,
    /// Authored cover, opened corridors and later changes, over the natural stands.
    pub overrides: Vec<Patch<StandSample>>,
    /// Whether the map draws its stands: city, street and ground maps do.
    #[serde(default)]
    pub drawn: bool,
    /// Each place's own stand, in the order of the map's places.
    #[serde(default)]
    pub places: Vec<Option<StandSample>>,
    /// The scars this map fixes: a world its great ones, a refined map every one it can
    /// draw, with its parent's.
    #[serde(default)]
    pub scars: Vec<Scar>,
    /// Square kilometres from which this map fixed its scars; a map refined from it draws
    /// only smaller ones.
    #[serde(default)]
    pub scars_fixed_km2: f64,
    /// Progressive multi-scale stand, gallery, wetland, glade, and scar subjects (`FamilyKey::Stands`).
    #[serde(skip)]
    pub stand_subjects: Box<crate::resolution::SubjectSet<super::StandDomain>>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CoverChange {
    pub cause: Id,
    pub footprint: Geometry,
    pub kind: CoverKind,
}
pub struct CoverQuery<'a> {
    overrides: PatchQuery<'a, StandSample>,
    stands: PatchQuery<'a, StandSample>,
}
impl CoverQuery<'_> {
    pub fn at(&self, p: Point) -> Result<Option<StandSample>, String> {
        if let Some(o) = self.overrides.patch(p)? {
            return Ok(Some(o.value));
        }
        Ok(self.stands.patch(p)?.map(|s| s.value))
    }
}
impl Cover {
    /// Cover made only of stands and objects, with no natural stations under them.
    pub fn of_stands(stands: Vec<Patch<StandSample>>, objects: Vec<CoverObject>) -> Self {
        Self {
            overrides: stands,
            objects,
            ..Default::default()
        }
    }
    /// Every area of cover: the natural stands, then the authored and later cover that
    /// holds its ground over them.
    pub fn areas(&self) -> impl Iterator<Item = &Patch<StandSample>> {
        self.stands.iter().chain(&self.overrides)
    }
    pub fn query<'a>(&'a self, k: &'a dyn SpatialKernel) -> Result<CoverQuery<'a>, String> {
        Ok(CoverQuery {
            overrides: PatchQuery::new(k, &self.overrides)
                .map_err(|e| format!("Cover overrides: {e}"))?,
            stands: PatchQuery::new(k, &self.stands)?,
        })
    }
    pub fn features(&self) -> Vec<ProcessFeature> {
        let mut out = super::stands::stand_features(&self.stand_subjects);
        for p in &self.overrides {
            if !p.pinned || p.source.is_some() {
                continue;
            }
            let kind = match p.value.kind {
                CoverKind::Woodland => "woodland",
                CoverKind::Fungal => "fungal-colony",
                CoverKind::Reeds | CoverKind::WetGround | CoverKind::Moss => "wetland",
                CoverKind::Clearing => "clearing",
                CoverKind::Shrub => "scrub",
                CoverKind::Grass => "grassland",
                CoverKind::BareRock | CoverKind::BareSoil => "desert",
            };
            out.push(feature(p, "biomes", kind));
        }
        out.extend(self.objects.iter().map(|o| {
            let (kind, plant_form) = match o.kind {
                ObjectKind::Tree => ("tree", "tree"),
                ObjectKind::Mushroom => ("tree", "fungal-stalk"),
                ObjectKind::Shrub => ("shrub", "shrub"),
                ObjectKind::ReedClump => ("reeds", "reeds"),
                ObjectKind::Boulder => ("boulder", "boulder"),
                ObjectKind::Deadwood => ("log", "deadwood"),
            };
            ProcessFeature {
                id: o.id,
                layer: "objects",
                kind: kind.into(),
                geometry: Geometry::Point {
                    coordinates: Position::XY(o.point),
                },
                attributes: json!({
                    "stand": o.stand,
                    "plantForm": plant_form,
                    "crownMetres": o.crown_m,
                    "heightMetres": o.height_m,
                    "pinned": o.pinned,
                }),
                subject: Default::default(),
            }
        }));
        out
    }
    pub fn generate(
        d: &Domain<'_>,
        up: &Upstream<'_>,
        seed: u64,
        c: &CoverControls,
        parent: Option<&Self>,
        wind: &dyn Fn(Point) -> Result<Point, String>,
    ) -> Result<Self, String> {
        finite_controls(&[c.abundance, c.openness, c.disturbance, c.fungi])?;
        let (soils, biomes, biota) = (up.get::<Soils>()?, up.get::<Biomes>()?, up.get::<Biota>()?);
        let natural = up.get::<NaturalRegions>()?;
        let sites: Vec<Option<super::habitats::Site>> = natural
            .every_place()
            .map(|p| super::habitats::site(natural, soils, p))
            .collect();
        let parent_stands = match parent {
            Some(p) => Some(p.query(d.k)?),
            None => None,
        };
        let a = Assembly {
            d,
            natural,
            sites: &sites,
            biomes,
            biota,
            parent: parent_stands.as_ref(),
            seed,
            c,
        };
        let community = Community {
            canopy: a.dominance(Layer::Canopy)?,
            ground: a.dominance(Layer::Ground)?,
            fungus: a.dominance(Layer::Fungus)?,
        };
        let history = Disturbance {
            d,
            natural,
            sites: &sites,
            biomes,
            wind,
            seed,
            c,
            parent: parent.map(|p| (p.scars.as_slice(), p.scars_fixed_km2)),
        }
        .history()?;
        let drawn = d.detail.metric() || d.detail == Detail::City;
        let mut cover = Self {
            drawn,
            scars_fixed_km2: history.fixes_km2,
            ..Default::default()
        };
        // Each place's stand at its mean age, cut around the scars it holds where the map
        // draws them, then each scar a stand of its own age.
        let scar_shapes: Vec<Geometry> = history.scars.iter().map(|s| s.geometry.clone()).collect();
        let scarred = if drawn {
            union(d.k, &scar_shapes)?
        } else {
            None
        };
        cover.places = (0..history.age.len())
            .map(|i| a.stand(i, &community, history.age[i], history.young[i]))
            .collect();
        cover.stands = a.place_stands(&cover.places, scarred.as_ref())?;
        cover
            .stands
            .extend(a.scar_stands(&community, &history.scars)?);
        cover.scars = history.scars;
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
            // An author's cover stands grown.
            let mut value = StandSample::open(zone.kind, abundance);
            value.maturity = 1.;
            if zone.kind == CoverKind::Woodland {
                value.woodland = abundance;
            }
            cover.overrides.push(Patch {
                id: zone.id,
                source: None,
                value,
                geometry: zone.geometry.clone(),
                scale_m: d.fidelity(),
                seed,
                pinned: true,
            });
        }
        cover.open_corridors(d, seed);
        cover.stand_subjects = Box::new(super::stands::resolve_stands(
            super::stands::StandContext {
                d,
                scale: d.scale(),
                seed,
                controls: c,
                natural,
                soils,
                habitats: &biomes.places,
                places: &cover.places,
                scars: &cover.scars,
                parent: parent.map(|p| p.stand_subjects.as_ref()),
            },
        )?);
        let pins = cover_pins(d, parent, c)?;
        cover.objects = cover.populate(d, biota, seed, pins)?;
        Ok(cover)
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
/// A place in a map's list of places: its regions, then its bodies.
fn index(natural: &NaturalRegions, place: Place) -> usize {
    match place {
        Place::Region(r) => r,
        Place::Body(b) => natural.regions.len() + b,
    }
}
fn halo([x, y]: Point, r: f64) -> Bounds {
    Bounds(x - r, y - r, x + r, y + r)
}
/// The dominant species of each layer at each place.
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
/// What cover assembles its communities from: the places with their soil and air, the
/// regimes, the species, the parent's cover and the controls.
struct Assembly<'a> {
    d: &'a Domain<'a>,
    natural: &'a NaturalRegions,
    sites: &'a [Option<super::habitats::Site>],
    biomes: &'a Biomes,
    biota: &'a Biota,
    parent: Option<&'a CoverQuery<'a>>,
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
    /// What can hold layer `l` at place `i`, and how strongly each competes for it.
    fn candidates(&self, i: usize, l: Layer) -> Result<Vec<(Id, f64)>, String> {
        let Self {
            d,
            natural,
            sites,
            biomes,
            biota,
            parent,
            c,
            ..
        } = *self;
        let (Some(site), Some(h), Some(a)) = (
            sites[i].as_ref(),
            biomes.places.get(i).copied().flatten(),
            biota.arena_of(i),
        ) else {
            return Ok(vec![]);
        };
        let style = biota.arenas.get(a as usize).map_or(0.5, |a| a.style.fungal);
        let water = site.water();
        let place = natural.every_place().nth(i).expect("a place of the map");
        let middle = crate::spatial::xy(d.k.interior_position(natural.shape(place).0)?);
        let inherited = match parent {
            Some(q) => q.at(middle)?.and_then(|v| match l {
                Layer::Canopy => v.canopy,
                Layer::Ground => v.ground,
                Layer::Fungus => v.fungus,
            }),
            None => None,
        };
        Ok(biota
            .species
            .iter()
            .filter(|sp| sp.arenas.contains(&a) && biota.holds_place(sp, i))
            .filter(|sp| sp.lives(h, &site.air, site.soil.salinity, water))
            .filter_map(|sp| {
                let f = fits(sp, l, h, c.fungi, style);
                let kept = if inherited == Some(sp.id) {
                    INHERITED
                } else {
                    1.
                };
                (f > 0.).then_some((sp.id, f * sp.abundance * kept))
            })
            .collect())
    }
    /// The dominant species of one layer at each place: drawn among those that can hold
    /// it there by their fit raised to `DOMINANCE_POWER`, by the place's own roll.
    fn dominance(&self, l: Layer) -> Result<Vec<Option<Id>>, String> {
        let draw = Chance::for_seed(self.seed, "dominant species").nth(l as i32);
        self.natural
            .every_place()
            .enumerate()
            .map(|(i, place)| {
                let options = self.candidates(i, l)?;
                let total: f64 = options.iter().map(|o| o.1.powf(DOMINANCE_POWER)).sum();
                if total <= 0. {
                    return Ok(None);
                }
                let id = self.natural.shape(place).2;
                let mut at = draw.about(&id.to_bytes()).unit([0., 0.]) * total;
                for &(sp, w) in &options {
                    let w = w.powf(DOMINANCE_POWER);
                    if at < w {
                        return Ok(Some(sp));
                    }
                    at -= w;
                }
                Ok(options.last().map(|o| o.0))
            })
            .collect()
    }
    /// Each place's stand on its ground, less the `scarred` ground where the map draws
    /// the scars.
    fn place_stands(
        &self,
        stands: &[Option<StandSample>],
        scarred: Option<&Geometry>,
    ) -> Result<Vec<Patch<StandSample>>, String> {
        let k = self.d.k;
        let mut out = vec![];
        for (i, place) in self.natural.every_place().enumerate() {
            let Some(value) = stands[i] else {
                continue;
            };
            let (g, _, id) = self.natural.shape(place);
            let geometry = match scarred {
                Some(s) => k
                    .overlay(g, s, Overlay::Difference)?
                    .and_then(atlas_map::regions::polygon),
                None => Some(g.clone()),
            };
            if let Some(geometry) = geometry {
                let id = Id::v5(id, b"stand");
                out.push(Patch {
                    id,
                    source: None,
                    geometry,
                    value,
                    scale_m: self.d.fidelity(),
                    seed: id_seed(id),
                    pinned: false,
                });
            }
        }
        Ok(out)
    }
    /// Each scar a stand of its own age, of the place where it set out.
    fn scar_stands(
        &self,
        community: &Community,
        scars: &[Scar],
    ) -> Result<Vec<Patch<StandSample>>, String> {
        let k = self.d.k;
        let places = self.natural.places(k)?;
        let mut out = vec![];
        for scar in scars {
            let at = crate::spatial::xy(k.interior_position(&scar.geometry)?);
            let Some(place) = places.at(at)? else {
                continue;
            };
            let young = if scar.years < SHRUB_YEARS { 1. } else { 0. };
            if let Some(value) =
                self.stand(index(self.natural, place), community, scar.years, young)
            {
                out.push(Patch {
                    id: scar.id,
                    source: Some(scar.id),
                    geometry: scar.geometry.clone(),
                    value: StandSample {
                        origin: Some(scar.id),
                        ..value
                    },
                    scale_m: self.d.fidelity(),
                    seed: id_seed(scar.id),
                    pinned: false,
                });
            }
        }
        Ok(out)
    }
    /// The cover of place `i`, from its community, the years since its ground was last
    /// reset and the share of it still young.
    fn stand(&self, i: usize, community: &Community, age: f64, young: f64) -> Option<StandSample> {
        let (Some(site), Some(h)) = (
            self.sites[i].as_ref(),
            self.biomes.places.get(i).copied().flatten(),
        ) else {
            return None;
        };
        let grown = Grown {
            canopy: community.canopy[i],
            ground: community.ground[i],
            fungus: community.fungus[i],
            age,
            young,
            gap: 0.,
        };
        Some(stand(h, site, &grown, self.biota, self.c))
    }
}
/// What grew at a place: its dominant species, the years since its ground was last
/// reset, the share of it still young, and how far its lushness strays from its soil's,
/// nought for a place's mean.
struct Grown {
    canopy: Option<Id>,
    ground: Option<Id>,
    fungus: Option<Id>,
    age: f64,
    young: f64,
    gap: f64,
}
/// How lush growth is on the poorest soil, and how much more on the richest: the soil's
/// productivity lifts it from the first to their sum.
const LUSH_POOR: f64 = 0.55;
const LUSH_RICH: f64 = 0.45;
/// How far the gap field lifts or lowers lushness either way: the unevenness of ground
/// the soil map does not see.
const LUSH_PATCHES: f64 = 0.15;
/// What the abundance control makes of lushness: this share of it at nought, rising by
/// the next for each unit of control.
const ABUNDANCE_LEAST: f64 = 0.4;
const ABUNDANCE_ADDS: f64 = 0.9;
/// The share of its regime's closure a canopy has just after a scar; the rest grows
/// with maturity.
const YOUNG_CLOSURE: f64 = 0.25;
/// How much of a canopy the openness control opens at one.
const OPENNESS_OPENS: f64 = 0.5;
/// Closure from which a canopy makes woodland, a fungal canopy or reeds.
const CANOPY_CLOSES: f64 = 0.25;
/// Ground covered by growth on bare ground and wet ground at full lushness, and on open
/// ground with no canopy, which rises with closure to all of it.
const BARE_COVERED: f64 = 0.08;
const WET_COVERED: f64 = 0.3;
const OPEN_COVERED: f64 = 0.45;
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
    // A canopy closes over the years since its last scar; ground no scar reached is grown.
    let maturity = 1. - (-age / RECOVERY_YEARS).exp();
    let disturbance = (-age / MARK_YEARS).exp();
    let soil = &site.soil;
    let lush = (LUSH_POOR + LUSH_RICH * soil.productivity() + LUSH_PATCHES * gap)
        * (ABUNDANCE_LEAST + ABUNDANCE_ADDS * c.abundance);
    // Old canopy opens in gaps where single trees fall.
    let fallen = 1. - TREEFALL_GAPS * maturity;
    let closure = (h.closure()
        * (YOUNG_CLOSURE + (1. - YOUNG_CLOSURE) * maturity)
        * lush
        * (1. - OPENNESS_OPENS * c.openness)
        * fallen)
        .clamp(0., 1.);
    let canopied = closure >= CANOPY_CLOSES && canopy.is_some();
    let kind = cover_kind(h, soil, age, canopied, fungal_canopy);
    let abundance = match kind {
        CoverKind::BareRock | CoverKind::BareSoil => BARE_COVERED * lush,
        CoverKind::WetGround => WET_COVERED * lush,
        _ => (OPEN_COVERED + (1. - OPEN_COVERED) * closure).min(1.) * lush.min(1.),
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
        young: if h.wooded() || h.fungal() {
            grown.young
        } else {
            0.
        },
        fungal: if kind == CoverKind::Fungal {
            closure
        } else {
            0.
        },
        canopy,
        ground: grown.ground,
        fungus: grown.fungus,
        origin: None,
    }
}
/// Years a scar in tall growth stands in grass, then in shrubs, before young trees or
/// stalks take it.
const GRASS_YEARS: f64 = 6.;
const SHRUB_YEARS: f64 = 25.;
/// Bare ground where a regime is barren, and grass then shrubs where a scar in tall
/// growth is still young.
fn bare_or_recovering(h: Habitat, soil: &Soil, age: f64) -> Option<CoverKind> {
    if h.barren() {
        let rock = soil.kind == SoilKind::Bare
            || matches!(h, Habitat::Alpine | Habitat::GlowLichenBarrens);
        return Some(if rock {
            CoverKind::BareRock
        } else {
            CoverKind::BareSoil
        });
    }
    let tall = h.wooded() || h.fungal();
    (tall && age < SHRUB_YEARS).then_some(if age < GRASS_YEARS {
        CoverKind::Grass
    } else {
        CoverKind::Shrub
    })
}
/// The kind of cover a regime's ground stands in: bare where barren, recovering where a
/// scar is young, its canopy's kind where one closes, else its open growth.
fn cover_kind(h: Habitat, soil: &Soil, age: f64, canopied: bool, fungal_canopy: bool) -> CoverKind {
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
