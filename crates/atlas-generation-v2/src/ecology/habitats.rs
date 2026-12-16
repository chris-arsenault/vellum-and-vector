//! Biomes: the ecological regime each place holds, and the biome regions a map shows.
//!
//! What a place admits comes from its limits (admit.rs), read on its site: its air, the
//! soil most of its ground holds, its height and slope. Summer warmth and the growing
//! season, winter cold, water against demand with the soil's store and the water table
//! within reach, the dry season, flooding and airless ground, salt, rooting depth and
//! exposure. No warmth makes up for a limit another sets.
//!
//! Each place — each natural region and each body within or across them — takes one
//! regime. Where its site admits several, it draws one by their powered shares: each
//! admitted regime's weight to the power `s` over all the admitted weights so powered,
//! `s = 1 + 4 × (1 − diversity)`, three at diversity one half. A regime at r of a rival's
//! weight takes about r^s / (1 + r^s) of the places they share. A craft whose landscape
//! covers at least half a region remakes the whole region; a craft's own body is its
//! regime. An author's required regime holds the places most of which the author's area
//! covers.
//!
//! A biome region is neighbouring regions of one regime; a body of a regime other than
//! the region around it is a piece of its own. Their edges are the places' edges — rock
//! contacts, range feet, rims, climate lines, a river plain's or a lake's shore.
//!
//! A map draws the figures among them, the regimes something makes: a limit trees cannot
//! pass — the arid limit or the treeline — standing water, a craft, a fungal regime, an
//! author's hand. The woodland, grassland and scrub a moderate climate admits are the
//! ground an atlas leaves unpainted; they are held for later processes and not drawn.
//!
//! A refined map keeps its parent's regime on every region it inherits, and weighs its
//! parent's regime more strongly on the places it adds.
use super::*;
use crate::geography::Upstream;
use crate::past::{EpisodeKind, WorldPast};

mod admit;
mod belts;
mod regions;
#[cfg(test)]
mod tests;
pub(super) use admit::Site;
use admit::{crafted, viable};
pub use regions::{Regime, RegimeCause};

/// The share of a natural region one craft's landscape must cover for the whole region
/// to take its regime: most of its ground.
const CRAFT_HOLDS: f64 = 0.5;
/// The share of a place an author's area must cover for the author's regime to hold or
/// be favoured there: most of its ground.
const AUTHOR_HOLDS: f64 = 0.5;
/// How much more strongly a refined map weighs the regime its parent holds there.
const PARENT_KEEPS: f64 = 1.6;
/// How much more strongly a regime an author favours competes inside the favoured area:
/// twice, so it takes about eight ninths of the ground it shares with an equal rival and
/// chance still decides the rest.
const FAVOUR: f64 = 2.;
/// The power a regime's weight is raised to at diversity one, and how much more at
/// nought: at one the plain share; at nought five, so a regime at half its rival's weight
/// takes a thirty-third of the places they share.
const POWER: [f64; 2] = [1., 4.];
/// The degrees of past summer cooling and the share of extra past rain at which a cold
/// or wet age's refugia hold at full strength.
const FULL_COOLING_C: f64 = 10.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Habitat {
    RainForest,
    SeasonalForest,
    NeedleleafForest,
    Woodland,
    Grassland,
    Scrub,
    Desert,
    Tundra,
    Alpine,
    CoastalHeath,
    Swamp,
    Marsh,
    Fen,
    Bog,
    SaltMarsh,
    FungalForest,
    FungalMire,
    EmberGrove,
    ThawMeadow,
    RimeForest,
    GlowLichenBarrens,
    FogHeath,
    MossForest,
    Deepwood,
    WendingFen,
    WellMeadow,
    BarrowHeath,
    SaltPan,
    GlassFlat,
    Shallows,
    Shelf,
    DeepSea,
    LakeWater,
}
impl Habitat {
    /// A regime whose canopy is trees.
    pub fn wooded(self) -> bool {
        matches!(
            self,
            Self::RainForest
                | Self::SeasonalForest
                | Self::NeedleleafForest
                | Self::Woodland
                | Self::Swamp
                | Self::EmberGrove
                | Self::RimeForest
                | Self::MossForest
                | Self::Deepwood
        )
    }
    /// A regime on ground that stays wet.
    pub fn wet(self) -> bool {
        matches!(
            self,
            Self::Swamp
                | Self::Marsh
                | Self::Fen
                | Self::Bog
                | Self::SaltMarsh
                | Self::FungalMire
                | Self::WendingFen
        )
    }
    /// A regime whose tallest growth is fungal.
    pub fn fungal(self) -> bool {
        matches!(self, Self::FungalForest | Self::FungalMire)
    }
    /// A regime only a craft's medium makes.
    pub fn crafted(self) -> bool {
        matches!(
            self,
            Self::EmberGrove
                | Self::ThawMeadow
                | Self::RimeForest
                | Self::GlowLichenBarrens
                | Self::FogHeath
                | Self::MossForest
                | Self::Deepwood
                | Self::WendingFen
                | Self::WellMeadow
                | Self::BarrowHeath
                | Self::GlassFlat
        )
    }
    pub fn aquatic(self) -> bool {
        matches!(
            self,
            Self::Shallows | Self::Shelf | Self::DeepSea | Self::LakeWater
        )
    }
    /// A regime with little growth: rock, sand, salt and ice-bound ground.
    pub fn barren(self) -> bool {
        matches!(
            self,
            Self::Desert | Self::Alpine | Self::GlowLichenBarrens | Self::SaltPan | Self::GlassFlat
        )
    }
    /// How closed the tallest growth stands where nothing has disturbed it.
    pub fn closure(self) -> f64 {
        match self {
            Self::RainForest | Self::Deepwood | Self::MossForest => 0.95,
            Self::SeasonalForest | Self::NeedleleafForest | Self::Swamp | Self::RimeForest => 0.85,
            Self::FungalForest => 0.8,
            Self::FungalMire | Self::EmberGrove => 0.6,
            Self::Woodland => 0.4,
            Self::Scrub | Self::CoastalHeath | Self::FogHeath | Self::BarrowHeath => 0.3,
            _ => 0.1,
        }
    }
    /// A regime something makes, which a map draws as a figure: a limit trees cannot
    /// pass (the arid limit, the treeline), standing water, a craft, fungi. Woodland,
    /// grassland and scrub are the ground a moderate climate admits, and are not.
    fn figure(self) -> bool {
        matches!(
            self,
            Self::Desert | Self::Tundra | Self::Alpine | Self::SaltPan
        ) || self.wet()
            || self.crafted()
            || self.fungal()
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BiomeControls {
    pub forest: f64,
    pub grassland: f64,
    pub desert: f64,
    /// How freely places of comparable fitness take different regimes: at one each takes
    /// a regime by its plain share, toward nought the stronger regime holds them all.
    pub diversity: f64,
    /// How strongly the regimes past climates favoured hold on in sheltered ground.
    pub refugia: f64,
    /// How readily fungal regimes win the ground that feeds them: how much of a world is
    /// fungal forest and mire. Biogeography's fungi sets how fungal communities lean,
    /// cover's how readily fungi take a stand's canopy.
    pub fungi: f64,
    /// Regimes an author requires over an area.
    pub zones: Vec<Zone<Habitat>>,
    /// Regimes an author favours over an area, such as a fungal continent: inside, the
    /// regime competes more strongly wherever the ground admits it, and chance still
    /// decides where it wins. It never grows where a limit forbids it.
    pub favoured: Vec<Zone<Habitat>>,
}
impl Default for BiomeControls {
    fn default() -> Self {
        Self {
            forest: 0.6,
            grassland: 0.52,
            desert: 0.5,
            diversity: 0.55,
            refugia: 0.24,
            fungi: 0.5,
            zones: vec![],
            favoured: vec![],
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Biomes {
    pub zones: Vec<Zone<Habitat>>,
    pub favoured: Vec<Zone<Habitat>>,
    /// Each place's regime: the natural regions' in their order, then the bodies'.
    pub places: Vec<Option<Habitat>>,
    /// Every biome region, drawn or held for later processes.
    pub regions: Vec<Patch<Regime>>,
    /// Each place's biome region, by its place in `regions`.
    #[serde(default)]
    pub place_region: Vec<Option<u32>>,
    /// Ground inside a place that a limit along a height, a river or a coast gives
    /// another regime than its place's (belts.rs); each records its place as its source.
    #[serde(default)]
    pub belts: Vec<Patch<Regime>>,
    /// The regime each natural region holds, by the region's identity, and each body, by
    /// that of the feature it is: what a refined map keeps.
    #[serde(default)]
    pub(crate) held: Vec<(Id, Habitat)>,
}
/// Regimes found by a point: the regime of the belt holding it, else of the place.
pub struct BiomeQuery<'a> {
    biomes: &'a Biomes,
    natural: &'a NaturalRegions,
    places: Places<'a>,
    belts: Box<dyn atlas_map::spatial::SpatialIndex + 'a>,
}
impl BiomeQuery<'_> {
    pub fn at(&self, p: Point) -> Result<Option<Habitat>, String> {
        if let Some(b) = self.belts.covering(Position::XY(p))?.into_iter().next() {
            return Ok(Some(self.biomes.belts[b].value.habitat));
        }
        Ok(self
            .places
            .at(p)?
            .and_then(|place| self.biomes.of(self.natural, place)))
    }
}
impl Biomes {
    /// A place's regime.
    pub fn of(&self, natural: &NaturalRegions, place: Place) -> Option<Habitat> {
        *self.places.get(index(natural, place))?
    }
    pub fn query<'a>(
        &'a self,
        k: &'a dyn SpatialKernel,
        natural: &'a NaturalRegions,
    ) -> Result<BiomeQuery<'a>, String> {
        let belts: Vec<Geometry> = self.belts.iter().map(|b| b.geometry.clone()).collect();
        Ok(BiomeQuery {
            biomes: self,
            natural,
            places: natural.places(k)?,
            belts: k.index(&belts)?,
        })
    }
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.regions
            .iter()
            .chain(&self.belts)
            .filter(|p| p.value.shown)
            .map(biome_feature)
            .collect()
    }
    pub fn generate(
        d: &Domain<'_>,
        up: &Upstream<'_>,
        seed: u64,
        c: &BiomeControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        finite_controls(&[
            c.forest,
            c.grassland,
            c.desert,
            c.diversity,
            c.refugia,
            c.fungi,
        ])?;
        let soils = up.get::<Soils>()?;
        let natural = up.get::<NaturalRegions>()?;
        let k = d.k;
        let favoured = inherited_zones(parent.map(|p| p.favoured.as_slice()), &c.favoured);
        let zones = inherited_zones(parent.map(|p| p.zones.as_slice()), &c.zones);
        let places: Vec<Place> = natural.every_place().collect();
        let sites: Vec<Option<Site>> = places.iter().map(|&p| site(natural, soils, p)).collect();
        let weighing = Weighing {
            d,
            natural,
            past: Past::of(up.optional::<WorldPast>()?, c.refugia),
            parent,
            favoured: &favoured,
            c,
        };
        let draw = Chance::for_seed(seed, "biome regimes");
        let power = POWER[0] + POWER[1] * (1. - c.diversity);
        let mut held: Vec<Option<Habitat>> = vec![None; places.len()];
        // The places whose regime was drawn from what their ground admits, or kept from
        // the parent's draw: the ones a limit through them can belt.
        let mut drawn_here: Vec<Option<Habitat>> = vec![None; places.len()];
        for (n, &place) in places.iter().enumerate() {
            let (g, _, id) = natural.shape(place);
            if let Place::Body(b) = place {
                let water = match natural.bodies[b].kind {
                    BodyKind::Lake | BodyKind::SaltLake => Some(Habitat::LakeWater),
                    BodyKind::Sea => Some(Habitat::Shelf),
                    BodyKind::DeepSea => Some(Habitat::DeepSea),
                    _ => None,
                };
                if water.is_some() {
                    held[n] = water;
                    continue;
                }
            }
            let Some(site) = &sites[n] else {
                continue;
            };
            // An author's required regime, where most of the place lies in its area.
            if let Some(z) = covering(k, g, &zones)? {
                if !viable(site, c).iter().any(|o| o.0 == z.kind) && !z.kind.crafted() {
                    return Err(format!(
                        "Requested {} habitat is incompatible with the local climate, ground or magical medium",
                        class_name(z.kind)
                    ));
                }
                held[n] = Some(z.kind);
                continue;
            }
            if let Some(h) = weighing.crafted(place, site) {
                held[n] = Some(h);
                continue;
            }
            let options = weighing.options(place, site)?;
            let kept = weighing.kept(place, &options);
            if kept.is_some() {
                held[n] = kept;
                drawn_here[n] = kept;
                continue;
            }
            held[n] = drawn(&options, power, draw.about(&id.to_bytes()).unit([0., 0.]));
            drawn_here[n] = held[n];
        }
        let belts = belts::Belting {
            d,
            natural,
            soils,
            weighing: &weighing,
            drawn: &drawn_here,
            draw: &draw,
            power,
        }
        .belts()?;
        let mut biomes = Self {
            zones,
            favoured,
            held: natural
                .regions
                .iter()
                .map(|r| r.id)
                .chain(natural.bodies.iter().map(|b| b.cause))
                .zip(&held)
                .filter_map(|(id, h)| Some((id, (*h)?)))
                .collect(),
            ..Self::default()
        };
        let joined = regions::Joining {
            d,
            natural,
            held: &held,
            sites: &sites,
            favoured: &biomes.favoured,
            zones: &biomes.zones,
            parent,
        }
        .regions()?;
        biomes.regions = joined.0;
        biomes.place_region = joined.1;
        biomes.belts = belts;
        biomes.places = held;
        Ok(biomes)
    }
}
/// Maps an internal [`Habitat`] simulation regime onto the bounded `"biomes"` feature
/// vocabulary while preserving subtype detail in attributes.
fn biome_feature(p: &Patch<Regime>) -> ProcessFeature {
    let h = p.value.habitat;
    let kind = match h {
        Habitat::RainForest => "rain-forest",
        Habitat::SeasonalForest | Habitat::MossForest => "seasonal-forest",
        Habitat::NeedleleafForest | Habitat::RimeForest => "needleleaf-forest",
        Habitat::Woodland | Habitat::EmberGrove | Habitat::Deepwood => "woodland",
        Habitat::Grassland | Habitat::ThawMeadow | Habitat::WellMeadow => "grassland",
        Habitat::Scrub | Habitat::BarrowHeath => "scrub",
        Habitat::CoastalHeath | Habitat::FogHeath => "coastal-heath",
        Habitat::Desert | Habitat::SaltPan | Habitat::GlassFlat | Habitat::GlowLichenBarrens => {
            "desert"
        }
        Habitat::Tundra => "tundra",
        Habitat::Alpine => "alpine",
        Habitat::Swamp
        | Habitat::Marsh
        | Habitat::Fen
        | Habitat::Bog
        | Habitat::SaltMarsh
        | Habitat::WendingFen => "wetland",
        Habitat::FungalForest => "fungal-forest",
        Habitat::FungalMire => "fungal-mire",
        Habitat::Shallows | Habitat::Shelf | Habitat::DeepSea | Habitat::LakeWater => "wetland",
    };
    let mut f = feature(p, "biomes", kind);
    if let Some(obj) = f.attributes.as_object_mut() {
        let raw = class_name(h);
        obj.insert("regime".into(), json!(raw));
        if h.wet() {
            obj.insert("wetlandKind".into(), json!(raw));
        }
        if h.crafted() {
            obj.insert("craftedRegime".into(), json!(raw));
        }
    }
    f
}

/// A place in a map's list of places: its regions, then its bodies.
fn index(natural: &NaturalRegions, place: Place) -> usize {
    match place {
        Place::Region(r) => r,
        Place::Body(b) => natural.regions.len() + b,
    }
}
/// A place's site: its air, the soil of the level most of its ground stands at, and how
/// its ground lies.
pub(in crate::ecology) fn site(
    natural: &NaturalRegions,
    soils: &Soils,
    place: Place,
) -> Option<Site> {
    let cond = natural.conditions(place);
    let catena = soils.catena(natural, place);
    let level = catena.dominant_level()?;
    Some(Site {
        air: cond.air,
        soil: catena.levels[level]?,
        height: cond.height_m,
        slope: cond.slope,
        relief: (cond.catena[level].height_m - cond.low_m).max(0.),
        coast_m: cond.coast_m(),
    })
}
/// The regime drawn from `options` by their powered shares, at `u` along them.
fn drawn(options: &[(Habitat, f64)], power: f64, u: f64) -> Option<Habitat> {
    let total: f64 = options.iter().map(|o| o.1.powf(power)).sum();
    if total <= 0. {
        return None;
    }
    let mut at = u * total;
    for &(h, w) in options {
        let w = w.powf(power);
        if at < w {
            return Some(h);
        }
        at -= w;
    }
    options.last().map(|o| o.0)
}
/// What weighs the regimes a place admits against each other: the past, the parent
/// map's regime there and the author's favour.
struct Weighing<'a> {
    d: &'a Domain<'a>,
    natural: &'a NaturalRegions,
    past: Past,
    parent: Option<&'a Biomes>,
    favoured: &'a [Zone<Habitat>],
    c: &'a BiomeControls,
}
impl Weighing<'_> {
    /// The regime a craft remakes a place to: a craft's own body, or a region most of
    /// which one craft's landscape covers.
    fn crafted(&self, place: Place, site: &Site) -> Option<Habitat> {
        craft(self.natural, place).and_then(|kind| crafted(kind, site))
    }
    /// The regime the parent map holds on a place's ground, its region's or that of the same
    /// body, wherever this map's finer reading of the ground still admits it.
    fn kept(&self, place: Place, options: &[(Habitat, f64)]) -> Option<Habitat> {
        let ground = match place {
            Place::Region(r) => self.natural.regions[r].within?,
            Place::Body(b) => self.natural.bodies[b].cause,
        };
        let (_, held) = self.parent?.held.iter().find(|k| k.0 == ground)?;
        options.iter().any(|o| o.0 == *held).then_some(*held)
    }
    /// The regimes a place admits, each with how strongly it competes there.
    fn options(&self, place: Place, site: &Site) -> Result<Vec<(Habitat, f64)>, String> {
        let k = self.d.k;
        let (g, _, _) = self.natural.shape(place);
        let inherited = match self.parent {
            Some(parent) => {
                // The parent's regime on the ground this place was added to.
                let p = crate::spatial::xy(k.interior_position(g)?);
                parent
                    .regions
                    .iter()
                    .find(|r| {
                        k.covers_points(&r.geometry, &[Position::XY(p)])
                            .is_ok_and(|c| c[0])
                    })
                    .map(|r| r.value.habitat)
            }
            None => None,
        };
        let favour = covering(k, g, self.favoured)?.map(|z| z.kind);
        Ok(viable(site, self.c)
            .into_iter()
            .map(|(h, fit)| {
                let kept = if inherited == Some(h) {
                    PARENT_KEEPS
                } else {
                    1.
                };
                let favoured = if favour == Some(h) { FAVOUR } else { 1. };
                (h, fit * self.past.holds(h, site) * kept * favoured)
            })
            .filter(|&(_, w)| w > 0.)
            .collect())
    }
}
/// The craft whose medium remakes a place: a craft's own body, or the craft whose
/// landscape covers most of a region.
fn craft(natural: &NaturalRegions, place: Place) -> Option<SupportKind> {
    match place {
        Place::Body(b) => match natural.bodies[b].kind {
            BodyKind::Craft(kind) => Some(kind),
            _ => None,
        },
        Place::Region(_) => natural
            .conditions(place)
            .crafts
            .iter()
            .filter(|c| c.1 >= CRAFT_HOLDS)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|c| c.0),
    }
}
/// The latest of an author's areas covering most of `g`.
fn covering<'z>(
    k: &dyn SpatialKernel,
    g: &Geometry,
    zones: &'z [Zone<Habitat>],
) -> Result<Option<&'z Zone<Habitat>>, String> {
    if zones.is_empty() {
        return Ok(None);
    }
    let area = k.area(g)?;
    if area <= 0. {
        return Ok(None);
    }
    let shapes: Vec<Geometry> = zones.iter().map(|z| z.geometry.clone()).collect();
    let shared = k.intersection_areas(g, &shapes)?;
    Ok((0..zones.len())
        .rev()
        .find(|&i| shared[i] / area >= AUTHOR_HOLDS)
        .map(|i| &zones[i]))
}
/// The regimes the world's past climates favoured, which hold on in sheltered ground:
/// cold ones after a great cold, wet ones after a wetter age.
struct Past {
    cold: f64,
    wet: f64,
}
impl Past {
    fn of(past: Option<&WorldPast>, refugia: f64) -> Self {
        let cold = past
            .and_then(|p| p.episode(EpisodeKind::GlacialMaximum))
            .map_or(0., |e| (e.summer_cooling_c / FULL_COOLING_C).clamp(0., 1.));
        let wet = past
            .and_then(|p| p.episode(EpisodeKind::Pluvial))
            .map_or(0., |e| (e.rain - 1.).clamp(0., 1.));
        Self {
            cold: cold * refugia,
            wet: wet * refugia,
        }
    }
    /// Sheltered ground — floors, feet of slopes and basins — keeps the regimes a past
    /// age favoured, the more so the colder or wetter that age.
    fn holds(&self, h: Habitat, site: &Site) -> f64 {
        use Habitat::*;
        if !matches!(
            site.soil.position,
            SlopePosition::Floor | SlopePosition::Footslope | SlopePosition::Basin
        ) {
            return 1.;
        }
        match h {
            NeedleleafForest | Tundra | Bog => 1. + self.cold,
            Marsh | Fen | Swamp | Woodland => 1. + self.wet,
            _ => 1.,
        }
    }
}
/// An author's habitats carried on from the parent map, with this map's own.
fn inherited_zones(parent: Option<&[Zone<Habitat>]>, own: &[Zone<Habitat>]) -> Vec<Zone<Habitat>> {
    let mut zones: Vec<Zone<Habitat>> = parent
        .map(|p| {
            p.iter()
                .filter(|z| !own.iter().any(|o| o.id == z.id))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    zones.extend(own.iter().cloned());
    zones
}
