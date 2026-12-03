//! Biomes: the ecological regimes a landscape holds. Each station admits the regimes its
//! limits allow, each limit on its own: summer warmth and the length of the growing
//! season, winter cold, water against demand with the soil's store and the water table
//! within reach, the dry season, flooding and airless ground, salt, rooting depth and
//! exposure. No warmth makes up for a limit another sets. Among the regimes a station
//! admits, seeded fronts of each compete over the land, faster where a regime suits the
//! ground better and as each region of the world leans, so one landscape can hold closed
//! forest or open woodland, a marsh or a fungal mire, and the borders follow the ground
//! where it changes and wander where it does not. Crafts give their ground the habitats
//! their media make. Water stations hold aquatic zones.
use super::*;
use crate::geography::Upstream;
use crate::hydrology::StationGrid;
use crate::past::{EpisodeKind, WorldPast};

/// Summer air colder than this grows no trees.
const TREELINE_C: f64 = 10.;
/// Metres within which a regime's regions grow from one seed, before the diversity
/// control: forests, grasslands and marshes take this much ground each.
const REGION_M: f64 = 60_000.;
/// How unevenly the regime fronts advance.
const ROUGHNESS: f64 = 0.55;
/// Fewer stations than this make a speck, given to its neighbours.
const SPECK: usize = 6;
/// A craft's ground takes its habitat where the craft is at least this strong.
const MAGIC_HOLD: f64 = 0.25;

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
const ALL: [Habitat; 33] = [
    Habitat::RainForest,
    Habitat::SeasonalForest,
    Habitat::NeedleleafForest,
    Habitat::Woodland,
    Habitat::Grassland,
    Habitat::Scrub,
    Habitat::Desert,
    Habitat::Tundra,
    Habitat::Alpine,
    Habitat::CoastalHeath,
    Habitat::Swamp,
    Habitat::Marsh,
    Habitat::Fen,
    Habitat::Bog,
    Habitat::SaltMarsh,
    Habitat::FungalForest,
    Habitat::FungalMire,
    Habitat::EmberGrove,
    Habitat::ThawMeadow,
    Habitat::RimeForest,
    Habitat::GlowLichenBarrens,
    Habitat::FogHeath,
    Habitat::MossForest,
    Habitat::Deepwood,
    Habitat::WendingFen,
    Habitat::WellMeadow,
    Habitat::BarrowHeath,
    Habitat::SaltPan,
    Habitat::GlassFlat,
    Habitat::Shallows,
    Habitat::Shelf,
    Habitat::DeepSea,
    Habitat::LakeWater,
];
impl Habitat {
    fn label(self) -> u8 {
        ALL.iter().position(|&h| h == self).unwrap() as u8 + 1
    }
    fn of(label: u8) -> Option<Self> {
        (label > 0)
            .then(|| ALL.get(label as usize - 1).copied())
            .flatten()
    }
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
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HabitatMix {
    pub primary: Habitat,
    pub secondary: Habitat,
    pub primary_share: f64,
    pub transition_m: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BiomeControls {
    pub forest: f64,
    pub grassland: f64,
    pub desert: f64,
    /// How much each region of the world leans toward its own regimes.
    pub diversity: f64,
    /// How strongly the regimes past climates favoured hold on in sheltered ground.
    pub refugia: f64,
    pub transition: f64,
    /// How readily fungi grow into the tallest growth where the ground feeds them.
    pub fungi: f64,
    pub zones: Vec<Zone<Habitat>>,
}
impl Default for BiomeControls {
    fn default() -> Self {
        Self {
            forest: 0.6,
            grassland: 0.52,
            desert: 0.5,
            diversity: 0.55,
            refugia: 0.24,
            transition: 0.5,
            fungi: 0.5,
            zones: vec![],
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Biomes {
    grid: Option<StationGrid>,
    labels: Vec<u8>,
    secondary: Vec<u8>,
    share: Vec<u8>,
    transition_m: f64,
    pub zones: Vec<Zone<Habitat>>,
    pub regions: Vec<Patch<HabitatMix>>,
}
pub struct BiomeQuery<'a> {
    biomes: &'a Biomes,
    zones: Zones<'a, Habitat>,
}
impl BiomeQuery<'_> {
    pub fn at(&self, p: Point) -> Result<Option<HabitatMix>, String> {
        let Some(i) = self.biomes.station(p) else {
            return Ok(None);
        };
        let Some(mut mix) = self.biomes.mix(i) else {
            return Ok(None);
        };
        if let Some(z) = self.zones.at(p)? {
            mix.primary = z.kind;
        }
        Ok(Some(mix))
    }
}
/// The stations of a landscape as biomes and later owners read them: the soil and the
/// air of each, and how the land lies there.
pub(super) struct Site {
    pub air: Atmosphere,
    pub soil: SoilSample,
    pub height: f64,
    pub slope: f64,
    pub relief: f64,
    pub coast_m: f64,
}
impl Site {
    /// Water a plant can draw on here: the air's, held by the soil, with the water
    /// table within reach of roots on low ground.
    pub fn water(&self) -> f64 {
        let table = 0.35 * (1. - self.relief / 6.).clamp(0., 1.);
        self.air.moisture() * (0.75 + 0.5 * self.soil.retention) + table
    }
}
impl Biomes {
    pub fn query<'a>(&'a self, k: &'a dyn SpatialKernel) -> Result<BiomeQuery<'a>, String> {
        Ok(BiomeQuery {
            biomes: self,
            zones: Zones::new(k, &self.zones)?,
        })
    }
    fn station(&self, p: Point) -> Option<usize> {
        let c = self.grid.as_ref()?.around(p)?;
        let (i, _) = c.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1))?;
        (self.labels[i] != 0).then_some(i)
    }
    /// The regime of station `i`, if it has one.
    pub fn at_station(&self, i: usize) -> Option<Habitat> {
        Habitat::of(*self.labels.get(i)?)
    }
    fn mix(&self, i: usize) -> Option<HabitatMix> {
        let primary = Habitat::of(self.labels[i])?;
        Some(HabitatMix {
            primary,
            secondary: Habitat::of(self.secondary[i]).unwrap_or(primary),
            primary_share: f64::from(self.share[i]) / 255.,
            transition_m: self.transition_m,
        })
    }
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.regions
            .iter()
            .map(|p| feature(p, "biomes", &class_name(p.value.primary)))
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
            c.transition,
            c.fungi,
        ])?;
        let soils = up.get::<Soils>()?;
        let land = soils.landscape()?;
        let s = Stations::over(d.k, land, d.lineage, d.outline.clone())?;
        let weighing = Weighing {
            sites: sites(d, soils, &s)?,
            crafts: crafts(d, &s)?,
            past: Past::of(up.optional::<WorldPast>()?, c.refugia),
            lean: Lean::new(seed, land.spacing(), c),
            parent,
            c,
        };
        let options = weighing.options(&s);
        let seeds = seeds(
            &options,
            (REGION_M * (1.5 - c.diversity) / land.spacing()).max(3.),
            seed,
        );
        let zones = inherited_zones(parent, &c.zones);
        let fixed = fixed(&s, &zones, &options)?;
        let mut labels = s.compete(
            &options,
            &seeds,
            &fixed,
            Chance::for_seed(seed, "habitat fronts"),
            ROUGHNESS,
        );
        settle(&s, &options, &fixed, &mut labels);
        let (secondary, share) = runners_up(&options, &labels);
        for i in (0..land.len()).filter(|&i| land.active[i] && !land.land(i)) {
            labels[i] = aquatic(land, i).label();
        }
        let transition_m = land.spacing() * (0.5 + 2.5 * c.transition);
        let mut biomes = Self {
            grid: Some(land.grid),
            labels,
            secondary,
            share,
            transition_m,
            zones,
            regions: vec![],
        };
        biomes.regions = biomes.outline(d, &s)?;
        Ok(biomes)
    }
    /// Each station's land regime, nought on water and off the map.
    fn land_labels(&self) -> Vec<u8> {
        self.labels
            .iter()
            .map(|&l| {
                if Habitat::of(l).is_some_and(|h| !h.aquatic()) {
                    l
                } else {
                    0
                }
            })
            .collect()
    }
    /// The identity of the region of `primary` whose lowest station is `first`.
    fn region_id(d: &Domain<'_>, primary: Habitat, first: usize) -> Id {
        d.id(&format!("{} region", class_name(primary)), first)
    }
    /// The stations of each region, by its identity, read on the map's own stations.
    pub(super) fn region_stations(
        &self,
        d: &Domain<'_>,
        s: &Stations<'_>,
    ) -> Vec<(Id, Vec<usize>)> {
        s.m.groups(&self.land_labels())
            .into_iter()
            .filter_map(|(label, cells)| {
                let primary = Habitat::of(label)?;
                let first = *cells.iter().min()?;
                Some((Self::region_id(d, primary, first), cells))
            })
            .collect()
    }
    /// The regions of each land regime, for the map and for consumers that weigh areas.
    fn outline(&self, d: &Domain<'_>, s: &Stations<'_>) -> Result<Vec<Patch<HabitatMix>>, String> {
        let land = self.land_labels();
        let mut out = vec![];
        for super::stations::Group {
            label,
            cells,
            geometry,
        } in s.regions(&land)?
        {
            let Some(primary) = Habitat::of(label) else {
                continue;
            };
            let mut counts = std::collections::BTreeMap::<u8, usize>::new();
            for &i in &cells {
                *counts.entry(self.secondary[i]).or_default() += 1;
            }
            let secondary = counts
                .into_iter()
                .max_by_key(|&(l, n)| (n, std::cmp::Reverse(l)))
                .and_then(|(l, _)| Habitat::of(l))
                .unwrap_or(primary);
            let share = cells
                .iter()
                .map(|&i| f64::from(self.share[i]) / 255.)
                .sum::<f64>()
                / cells.len() as f64;
            let first = *cells.iter().min().unwrap();
            let pinned = self.zones.iter().any(|z| z.kind == primary);
            let id = Self::region_id(d, primary, first);
            out.push(Patch {
                id,
                source: None,
                geometry,
                value: HabitatMix {
                    primary,
                    secondary,
                    primary_share: share,
                    transition_m: self.transition_m,
                },
                scale_m: s.land.spacing(),
                seed: id_seed(id),
                pinned,
            });
        }
        Ok(out)
    }
}
/// A craft holding a station's ground, and how strongly.
#[derive(Clone, Copy)]
struct Hold {
    craft: SupportKind,
    strength: f64,
}
/// The craft whose landscape holds each station most strongly.
fn crafts(d: &Domain<'_>, s: &Stations<'_>) -> Result<Vec<Option<Hold>>, String> {
    let mut holds: Vec<Option<Hold>> = vec![None; s.len()];
    for sup in d.supports(&[
        SupportKind::Fire,
        SupportKind::Aurora,
        SupportKind::Pressure,
        SupportKind::Greenwood,
        SupportKind::Salt,
    ]) {
        for i in s.covered(&sup.geometry)? {
            if holds[i].is_none_or(|h| h.strength < sup.strength) {
                holds[i] = Some(Hold {
                    craft: sup.kind,
                    strength: sup.strength.min(1.),
                });
            }
        }
    }
    Ok(holds)
}
/// What weighs the regimes a station admits against each other: its site, the craft
/// holding it, the past, the region's lean and the parent map's regime there.
struct Weighing<'a> {
    sites: Vec<Option<Site>>,
    crafts: Vec<Option<Hold>>,
    past: Past,
    lean: Lean,
    parent: Option<&'a Biomes>,
    c: &'a BiomeControls,
}
impl Weighing<'_> {
    /// Every land station's regimes, each with how strongly it competes there.
    fn options(&self, s: &Stations<'_>) -> Vec<Vec<(u8, f64)>> {
        (0..s.len())
            .map(|i| match &self.sites[i] {
                Some(site) => self.weigh(s, i, site),
                None => vec![],
            })
            .collect()
    }
    fn weigh(&self, s: &Stations<'_>, i: usize, site: &Site) -> Vec<(u8, f64)> {
        let mut fits = viable(site, s.land.spacing(), self.c);
        if let Some(h) = self.crafts[i]
            .filter(|h| h.strength >= MAGIC_HOLD)
            .and_then(|h| crafted(h.craft, site))
        {
            fits.push((h, 3.));
        }
        let p = s.point(i);
        let inherited = self
            .parent
            .and_then(|b| b.station(p).and_then(|j| b.at_station(j)));
        fits.into_iter()
            .map(|(h, fit)| {
                let kept = if inherited == Some(h) { 1.6 } else { 1. };
                (
                    h.label(),
                    fit * self.lean.toward(h, p) * self.past.holds(h, site) * kept,
                )
            })
            .filter(|&(_, w)| w > 0.)
            .collect()
    }
}
/// Seeds of each regime, scattered where it competes, about one a `reach` of stations.
fn seeds(options: &[Vec<(u8, f64)>], reach: f64, seed: u64) -> Vec<(usize, u8)> {
    let draw = Chance::for_seed(seed, "habitat region seeds");
    let mut seeds = vec![];
    for (i, opts) in options.iter().enumerate() {
        let best = opts.iter().map(|o| o.1).fold(0., f64::max).max(1e-9);
        for &(label, w) in opts {
            if draw.unit([i as f64, f64::from(label)]) < w / best / (reach * reach) {
                seeds.push((i, label));
            }
        }
    }
    seeds
}
/// The regime an author required of each station, where the ground admits it.
fn fixed(
    s: &Stations<'_>,
    zones: &[Zone<Habitat>],
    options: &[Vec<(u8, f64)>],
) -> Result<Vec<u8>, String> {
    let mut fixed = vec![0u8; s.len()];
    for z in zones {
        let cells = s.covered(&z.geometry)?;
        let admits = |i: &&usize| options[**i].iter().any(|o| o.0 == z.kind.label());
        if cells.is_empty() || cells.iter().filter(admits).count() * 2 < cells.len() {
            return Err(format!(
                "Requested {} habitat is incompatible with the local climate, ground or magical medium",
                class_name(z.kind)
            ));
        }
        for i in cells {
            fixed[i] = z.kind.label();
        }
    }
    Ok(fixed)
}
/// Specks given to the neighbouring regime most around them that can hold their ground;
/// authored regimes stay.
fn settle(s: &Stations<'_>, options: &[Vec<(u8, f64)>], fixed: &[u8], labels: &mut [u8]) {
    let allowed = |i: usize, label: u8| fixed[i] == 0 && options[i].iter().any(|o| o.0 == label);
    s.absorb(labels, SPECK, &allowed);
}
/// Each land station's soil and air.
pub(super) fn sites(
    d: &Domain<'_>,
    soils: &Soils,
    s: &Stations<'_>,
) -> Result<Vec<Option<Site>>, String> {
    let land = s.land;
    let air = s.air(d.climate)?;
    Ok((0..land.len())
        .map(|i| {
            land.land(i).then(|| Site {
                air: air[i],
                soil: soils.sample(i),
                height: f64::from(land.height[i]),
                slope: f64::from(land.slope[i]),
                relief: f64::from(land.relief[i]),
                coast_m: f64::from(land.coast[i]),
            })
        })
        .collect())
}
/// The regimes a site admits, each with how well it suits the site.
fn viable(site: &Site, spacing: f64, c: &BiomeControls) -> Vec<(Habitat, f64)> {
    let soil = &site.soil;
    let coast = site.coast_m < (3. * spacing).max(1_500.);
    if soil.kind.wet() || soil.anaerobic > 0.5 || soil.flooding > 0.4 {
        return wetland(site, coast, c);
    }
    let mut out = wooded(site, c);
    out.extend(open(site, coast, c));
    if out.is_empty() {
        let summer = site.air.summer_c();
        out.push((
            if summer < 5. {
                Habitat::Alpine
            } else {
                Habitat::Desert
            },
            0.5,
        ));
    }
    out
}
/// The regimes of ground that stays wet, by the water that keeps it so.
fn wetland(site: &Site, coast: bool, c: &BiomeControls) -> Vec<(Habitat, f64)> {
    use Habitat::*;
    let (a, soil) = (&site.air, &site.soil);
    let mut out = vec![];
    if soil.salinity > 0.3 && coast {
        out.push((SaltMarsh, 1.));
    }
    if a.summer_c() >= TREELINE_C + 4. && a.growing_season() > 0.4 && soil.salinity < 0.3 {
        out.push((Swamp, 0.8 * (0.5 + c.forest)));
    }
    out.push(match soil.water {
        WaterSource::Rain => (Bog, 0.95),
        WaterSource::Ground => (Fen, 0.9),
        _ => (Marsh, 0.95),
    });
    if soil.organic > 0.55 && a.mean_c >= 3. && soil.salinity < 0.2 {
        out.push((FungalMire, soil.organic * (0.3 + 1.4 * c.fungi)));
    }
    out
}
/// The regimes whose tallest growth stands tall: trees where summers are warm, the
/// season long, the soil deep and fresh and water enough; fungal canopy where organic,
/// moist ground decays.
fn wooded(site: &Site, c: &BiomeControls) -> Vec<(Habitat, f64)> {
    use Habitat::*;
    let (a, soil) = (&site.air, &site.soil);
    let (summer, winter, season) = (a.summer_c(), a.winter_c(), a.growing_season());
    let water = site.water();
    let dry = a.seasonal_contrast.clamp(0., 1.);
    let rooted = soil.depth_m >= 0.35 && soil.salinity < 0.3;
    let mut out = vec![];
    if summer >= TREELINE_C && season >= 0.2 && rooted && water >= 0.45 {
        let wetness = (water / 0.9).min(1.);
        let tree = ((summer - TREELINE_C) / 8.).min(1.) * wetness * (0.5 + c.forest);
        if winter > 15. && water > 1.2 && dry < 0.45 {
            out.push((RainForest, tree * 1.1));
        }
        if winter < -5. || season < 0.5 {
            out.push((NeedleleafForest, tree));
        }
        if water >= 0.75 && winter > -30. {
            out.push((SeasonalForest, tree * (1. - 0.5 * dry)));
        }
        out.push((
            Woodland,
            (0.55 + 0.6 * dry) * wetness * (0.5 + 0.5 * c.grassland),
        ));
    }
    // Litter enough and decay fast enough to feed fungi that outgrow the trees.
    if soil.organic >= 0.2 && water >= 0.9 && summer >= 8. && soil.decomposition >= 0.3 && rooted {
        let feeding = (soil.organic * soil.decomposition * 5.).min(1.);
        out.push((FungalForest, feeding * (0.2 + 1.4 * c.fungi)));
    }
    out
}
/// The open regimes: grass, scrub, desert, cold ground and coastal heath.
fn open(site: &Site, coast: bool, c: &BiomeControls) -> Vec<(Habitat, f64)> {
    use Habitat::*;
    let (a, soil) = (&site.air, &site.soil);
    let (summer, season) = (a.summer_c(), a.growing_season());
    let water = site.water();
    let dry = a.seasonal_contrast.clamp(0., 1.);
    let mut out = vec![];
    if soil.salinity > 0.6 && water < 0.6 {
        out.push((SaltPan, 1.));
    }
    if season >= 0.25 && water >= 0.3 && soil.depth_m >= 0.15 {
        let slope = 1. - (site.slope * 2.).min(0.6);
        out.push((Grassland, (0.45 + 0.5 * dry) * slope * (0.5 + c.grassland)));
    }
    if water >= 0.15 && season >= 0.15 {
        out.push((Scrub, 0.6 * (1. - (water - 0.4).abs()).max(0.1)));
    }
    if water < 0.4 {
        out.push((Desert, ((0.4 - water) / 0.4 + 0.2) * (0.5 + c.desert)));
    }
    if summer < 12. && summer > -2. {
        let cold = (12. - summer) / 12. + 0.2;
        let high = site.height > 1_500. || site.slope > 0.25 || soil.depth_m < 0.2;
        out.push((if high { Alpine } else { Tundra }, cold));
    }
    if coast && summer > 5. && water > 0.6 && (soil.texture > 0.7 || dry > 0.3) {
        out.push((CoastalHeath, 0.8));
    }
    out
}
/// The habitat a craft's medium makes of the ground it holds.
fn crafted(kind: SupportKind, site: &Site) -> Option<Habitat> {
    use Habitat::*;
    let a = &site.air;
    Some(match kind {
        SupportKind::Fire if a.mean_c < 3. => ThawMeadow,
        SupportKind::Fire => EmberGrove,
        SupportKind::Aurora if a.mean_c >= 6. => return None,
        SupportKind::Aurora if site.soil.depth_m > 0.7 => RimeForest,
        SupportKind::Aurora => GlowLichenBarrens,
        SupportKind::Pressure if a.annual_mm > 1_150. => MossForest,
        SupportKind::Pressure => FogHeath,
        SupportKind::Greenwood if site.soil.drainage < 0.28 => WendingFen,
        SupportKind::Greenwood if a.moisture() < 0.6 => WellMeadow,
        SupportKind::Greenwood => Deepwood,
        SupportKind::Salt if a.moisture() < 0.25 => GlassFlat,
        SupportKind::Salt if site.soil.salinity > 0.6 => SaltPan,
        SupportKind::Salt => BarrowHeath,
        _ => return None,
    })
}
fn aquatic(land: &Landscape, i: usize) -> Habitat {
    match land.water[i] {
        Water::Lake | Water::SaltLake => Habitat::LakeWater,
        _ => {
            let depth = -f64::from(land.height[i]);
            if depth < 40. {
                Habitat::Shallows
            } else if depth < 200. {
                Habitat::Shelf
            } else {
                Habitat::DeepSea
            }
        }
    }
}
/// The regime each station would take next, and how firmly it holds its own.
fn runners_up(options: &[Vec<(u8, f64)>], labels: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let mut secondary = vec![0u8; labels.len()];
    let mut share = vec![255u8; labels.len()];
    for (i, opts) in options.iter().enumerate() {
        let own = opts.iter().find(|o| o.0 == labels[i]).map_or(0., |o| o.1);
        if let Some(next) = opts
            .iter()
            .filter(|o| o.0 != labels[i])
            .max_by(|a, b| a.1.total_cmp(&b.1))
        {
            secondary[i] = next.0;
            let s = (0.5 + 0.5 * (own - next.1) / (own + next.1).max(1e-9)).clamp(0.5, 1.);
            share[i] = (s * 255.) as u8;
        } else {
            secondary[i] = labels[i];
        }
    }
    (secondary, share)
}
/// How each region of the world leans among the regimes: a slow field per regime, so a
/// region favours its own where several are possible.
struct Lean {
    seed: u64,
    scale: f64,
    strength: f64,
}
impl Lean {
    fn new(seed: u64, spacing: f64, c: &BiomeControls) -> Self {
        Self {
            seed,
            scale: (REGION_M * 3.).max(spacing * 8.),
            strength: 0.2 + 0.6 * c.diversity,
        }
    }
    fn toward(&self, h: Habitat, p: Point) -> f64 {
        let n = perturb(self.seed ^ (u64::from(h.label()) << 40), p, self.scale);
        (1. + self.strength * n).max(0.05)
    }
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
            .map_or(0., |e| (e.summer_cooling_c / 10.).clamp(0., 1.));
        let wet = past
            .and_then(|p| p.episode(EpisodeKind::Pluvial))
            .map_or(0., |e| (e.rain - 1.).clamp(0., 1.));
        Self {
            cold: cold * refugia,
            wet: wet * refugia,
        }
    }
    fn holds(&self, h: Habitat, site: &Site) -> f64 {
        use Habitat::*;
        if !matches!(
            site.soil.setting,
            Setting::Floor | Setting::Footslope | Setting::Basin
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
fn inherited_zones(parent: Option<&Biomes>, own: &[Zone<Habitat>]) -> Vec<Zone<Habitat>> {
    let mut zones: Vec<Zone<Habitat>> = parent
        .map(|p| {
            p.zones
                .iter()
                .filter(|z| !own.iter().any(|o| o.id == z.id))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    zones.extend(own.iter().cloned());
    zones
}
#[cfg(test)]
mod tests {
    use super::*;

    /// A site under air with this rain, demand `drying` times it, and dry season.
    fn site(mean_c: f64, range_c: f64, annual_mm: f64, drying: f64, dry_season: f64) -> Site {
        Site {
            air: Atmosphere {
                mean_c,
                seasonal_range_c: range_c,
                annual_mm,
                demand_mm: annual_mm * drying,
                seasonal_contrast: dry_season,
                fog: 0.,
            },
            soil: SoilSample {
                kind: SoilKind::Residual,
                setting: Setting::Slope,
                water: WaterSource::None,
                fertility: 0.6,
                depth_m: 1.2,
                drainage: 0.6,
                salinity: 0.,
                texture: 0.45,
                retention: 0.5,
                flooding: 0.,
                organic: 0.3,
                decomposition: 0.5,
                anaerobic: 0.,
            },
            height: 300.,
            slope: 0.03,
            relief: 40.,
            coast_m: 200_000.,
        }
    }
    fn weight(options: &[(Habitat, f64)], h: Habitat) -> f64 {
        options.iter().find(|o| o.0 == h).map_or(0., |o| o.1)
    }

    /// With the same rain and warmth, a long dry season tips the balance from closed
    /// forest toward open woodland; both remain possible.
    #[test]
    fn a_dry_season_favours_open_woodland_over_closed_forest_at_the_same_rain() {
        let c = BiomeControls::default();
        let even = viable(&site(22., 8., 1_100., 0.8, 0.1), 1_000., &c);
        let seasonal = viable(&site(22., 8., 1_100., 0.8, 0.7), 1_000., &c);
        let ratio = |o: &[(Habitat, f64)]| {
            weight(o, Habitat::Woodland) / weight(o, Habitat::SeasonalForest)
        };
        assert!(weight(&seasonal, Habitat::SeasonalForest) > 0.);
        assert!(
            ratio(&seasonal) > ratio(&even) * 1.5,
            "{even:?} {seasonal:?}"
        );
    }
    /// Each limit holds on its own: hard winters keep out rain forest however wet,
    /// short cool summers keep out trees, salt keeps out forest, and waterlogged
    /// ground admits only wetland regimes.
    #[test]
    fn each_limit_excludes_the_regimes_it_forbids_without_compensation() {
        let c = BiomeControls::default();
        let frozen = viable(&site(2., 40., 2_400., 0.3, 0.1), 1_000., &c);
        assert_eq!(weight(&frozen, Habitat::RainForest), 0.);
        assert!(weight(&frozen, Habitat::NeedleleafForest) > 0.);
        let cool = viable(&site(-6., 20., 800., 0.6, 0.1), 1_000., &c);
        assert!(cool.iter().all(|(h, _)| !h.wooded()), "{cool:?}");
        let mut salty = site(18., 10., 300., 2.5, 0.4);
        salty.soil.salinity = 0.8;
        let salt = viable(&salty, 1_000., &c);
        assert!(weight(&salt, Habitat::SaltPan) > 0. && salt.iter().all(|(h, _)| !h.wooded()));
        let mut wet = site(14., 12., 1_200., 0.6, 0.2);
        wet.soil.anaerobic = 0.9;
        wet.soil.kind = SoilKind::Fen;
        wet.soil.water = WaterSource::Ground;
        let fen = viable(&wet, 1_000., &c);
        assert!(fen.iter().all(|(h, _)| h.wet()), "{fen:?}");
        assert!(weight(&fen, Habitat::Fen) > 0.);
    }
    /// Organic, moist, decaying ground admits a fungal canopy, more readily as the
    /// fungi control rises.
    #[test]
    fn rich_decaying_ground_admits_fungal_canopy_as_the_fungi_lean() {
        let mut rich = site(14., 10., 1_600., 0.5, 0.1);
        rich.soil.organic = 0.6;
        rich.soil.decomposition = 0.6;
        let low = BiomeControls {
            fungi: 0.1,
            ..Default::default()
        };
        let high = BiomeControls {
            fungi: 0.9,
            ..Default::default()
        };
        let (a, b) = (viable(&rich, 1_000., &low), viable(&rich, 1_000., &high));
        assert!(weight(&b, Habitat::FungalForest) > weight(&a, Habitat::FungalForest) * 3.);
        let poor = viable(&site(14., 10., 400., 1.5, 0.1), 1_000., &high);
        assert_eq!(weight(&poor, Habitat::FungalForest), 0.);
    }
}
