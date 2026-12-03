//! Soils: the rooting ground, built station by station from where each lies on its
//! hillslope. Crests and steep slopes keep thin soil, footslopes gather what creeps
//! down, valley floors hold what rivers and lakes laid. How a soil drains follows its
//! texture, its slope and how far it stands above its water; where it stays wet, the
//! water that keeps it so decides what it becomes: a river's floodplain gley, a
//! groundwater fen or a rain-fed bog. Closed hollows in dry country gather salt.
//! Depth, texture, drainage, salinity, nutrients, organic matter and the work of fungi
//! and microbes are each the ground's own property; the kind of soil is read from them.
use super::*;
use crate::structure::Material;
use std::sync::Arc;

/// Metres of soil a hillslope holds under mild, moist weather on rock that weathers at
/// an ordinary rate.
const WEATHERED_M: f64 = 1.6;
/// How fast slope strips soil: depth falls by this over a slope of one.
const EROSION: f64 = 12.;
/// Metres of creep a footslope gathers at full hollowness.
const COLLUVIUM_M: f64 = 1.4;
/// Metres above its channel a floodplain still floods most years.
const FLOOD_STAGE_M: f64 = 3.;
/// Metres above its river an old floodplain still counts as a terrace.
const TERRACE_M: f64 = 40.;
/// Drainage below this keeps the ground saturated.
const WATERLOGGED: f64 = 0.24;
/// Moisture at which rain alone keeps flat ground wet.
const RAIN_FED: f64 = 1.45;
/// Evaporative demand over rain past which water standing in a closed hollow leaves salt
/// behind.
const EVAPORITIC: f64 = 1.8;
/// Productive ground a later consumer reads as fertile.
const FERTILE: f64 = 0.45;
/// Below this soil depth bare rock shows.
const BARE_M: f64 = 0.2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SoilKind {
    Residual,
    Colluvial,
    Alluvial,
    Clay,
    Sand,
    Rock,
    Gley,
    Peat,
    Fen,
    Saline,
    Till,
    Organic,
    Volcanic,
}
impl SoilKind {
    /// Soil that stays wet through the year.
    pub fn wet(self) -> bool {
        matches!(self, Self::Gley | Self::Peat | Self::Fen)
    }
}
/// Where a station lies on its hillslope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Setting {
    Crest,
    Slope,
    Footslope,
    Floor,
    Terrace,
    Floodplain,
    Basin,
}
/// The water that keeps wet ground wet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WaterSource {
    None,
    Rain,
    Ground,
    River,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoilSample {
    pub kind: SoilKind,
    pub setting: Setting,
    pub water: WaterSource,
    /// Nutrients plants can draw on, nought to one.
    pub fertility: f64,
    pub depth_m: f64,
    /// Nought waterlogged, one excessively drained.
    pub drainage: f64,
    pub salinity: f64,
    /// Nought clay, one sand and gravel.
    pub texture: f64,
    /// Water the soil holds between rains.
    pub retention: f64,
    /// How often and deep floods reach it.
    pub flooding: f64,
    pub organic: f64,
    /// How fast fungi and microbes break down what falls.
    pub decomposition: f64,
    /// How much of the year the ground lies airless and waterlogged.
    pub anaerobic: f64,
}
impl SoilSample {
    /// What a soil yields to a plant rooted in it: nutrients the roots can reach, less
    /// what salt and floods take.
    pub fn productivity(&self) -> f64 {
        let rooting = self.depth_m / (0.5 + self.depth_m);
        (self.fertility
            * rooting
            * (0.55 + 0.45 * self.retention)
            * (1. - self.salinity)
            * (1. - 0.45 * self.flooding)
            * (1. - 0.5 * self.anaerobic))
            .clamp(0., 1.)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SoilControls {
    /// How much parent material varies from place to place.
    pub diversity: f64,
    pub fertility: f64,
    /// How sharply depth and drainage follow the hillslope.
    pub contrast: f64,
    /// How broad the variation of parent material is.
    pub patch_scale: f64,
    pub zones: Vec<Zone<SoilKind>>,
}
impl Default for SoilControls {
    fn default() -> Self {
        Self {
            diversity: 0.65,
            fertility: 0.55,
            contrast: 0.65,
            patch_scale: 0.55,
            zones: vec![],
        }
    }
}
/// Values from nought to one, kept to a byte.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Units(Vec<u8>);
impl Units {
    fn get(&self, i: usize) -> f64 {
        f64::from(self.0[i]) / 255.
    }
    fn of(values: impl Iterator<Item = f64>) -> Self {
        Self(
            values
                .map(|v| (v.clamp(0., 1.) * 255.).round() as u8)
                .collect(),
        )
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Soils {
    /// The ground every ecology owner of the map stands on.
    pub landscape: Option<Arc<Landscape>>,
    kind: Vec<SoilKind>,
    setting: Vec<Setting>,
    water: Vec<WaterSource>,
    depth_m: Vec<f32>,
    fertility: Units,
    drainage: Units,
    salinity: Units,
    texture: Units,
    retention: Units,
    flooding: Units,
    organic: Units,
    decomposition: Units,
    anaerobic: Units,
    pub zones: Vec<Zone<SoilKind>>,
    /// Connected productive ground, for consumers that weigh areas.
    pub fertile: Vec<Patch<f64>>,
}
pub struct SoilQuery<'a> {
    soils: &'a Soils,
    zones: Zones<'a, SoilKind>,
}
impl SoilQuery<'_> {
    pub fn at(&self, p: Point) -> Result<Option<SoilSample>, String> {
        let Some(land) = self.soils.landscape.as_deref() else {
            return Ok(None);
        };
        let Some(i) = land.station(p).filter(|&i| land.land(i)) else {
            return Ok(None);
        };
        let sample = self.soils.sample(i);
        Ok(Some(match self.zones.at(p)? {
            Some(zone) => required(zone.kind, sample),
            None => sample,
        }))
    }
}
impl Soils {
    pub fn query<'a>(&'a self, k: &'a dyn SpatialKernel) -> Result<SoilQuery<'a>, String> {
        Ok(SoilQuery {
            soils: self,
            zones: Zones::new(k, &self.zones)?,
        })
    }
    /// The soil of station `i`.
    pub fn sample(&self, i: usize) -> SoilSample {
        SoilSample {
            kind: self.kind[i],
            setting: self.setting[i],
            water: self.water[i],
            fertility: self.fertility.get(i),
            depth_m: f64::from(self.depth_m[i]),
            drainage: self.drainage.get(i),
            salinity: self.salinity.get(i),
            texture: self.texture.get(i),
            retention: self.retention.get(i),
            flooding: self.flooding.get(i),
            organic: self.organic.get(i),
            decomposition: self.decomposition.get(i),
            anaerobic: self.anaerobic.get(i),
        }
    }
    pub fn landscape(&self) -> Result<&Landscape, String> {
        self.landscape
            .as_deref()
            .ok_or_else(|| "Ecology needs the landscape soils survey".into())
    }
    /// Soils publish nothing: they are ground later processes read.
    pub fn features(&self) -> Vec<ProcessFeature> {
        vec![]
    }
    pub fn generate(
        d: &Domain<'_>,
        seed: u64,
        c: &SoilControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        finite_controls(&[c.diversity, c.contrast, c.fertility, c.patch_scale])?;
        let land = Arc::new(Landscape::survey(d)?);
        let s = Stations::over(d.k, &land, d.lineage, d.outline.clone())?;
        let air = s.air(d.climate)?;
        let mut magic = vec![[0f64; 4]; land.len()];
        for (slot, kind) in [
            SupportKind::Fire,
            SupportKind::Aurora,
            SupportKind::Pressure,
            SupportKind::Salt,
        ]
        .into_iter()
        .enumerate()
        {
            for sup in d.supports(&[kind]) {
                for i in s.covered(&sup.geometry)? {
                    magic[i][slot] = magic[i][slot].max(sup.strength.min(1.));
                }
            }
        }
        // Authored ground in a refined region carries on from its parent.
        let mut zones: Vec<Zone<SoilKind>> = parent
            .map(|p| {
                p.zones
                    .iter()
                    .filter(|z| !c.zones.iter().any(|own| own.id == z.id))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        zones.extend(c.zones.iter().cloned());
        let scale = land.spacing() * (4. + 20. * c.patch_scale);
        let ranks = Ranks::of(&land);
        let mut samples = Vec::with_capacity(land.len());
        for i in 0..land.len() {
            if !land.land(i) {
                samples.push(None);
                continue;
            }
            let p = s.point(i);
            let ground = Ground {
                air: air[i],
                fire: magic[i][0],
                aurora: magic[i][1],
                pressure: magic[i][2],
                salt: magic[i][3],
                variety: perturb(seed, p, scale) * c.diversity,
            };
            samples.push(Some(soil(&land, &ranks, i, &ground, c)));
        }
        if !zones.is_empty() {
            let query = Zones::new(d.k, &zones)?;
            for (i, sample) in samples.iter_mut().enumerate() {
                if let Some(v) = sample {
                    if let Some(z) = query.at(s.point(i))? {
                        *v = required(z.kind, *v);
                    }
                }
            }
        }
        let fertile = fertile(d, &s, &samples)?;
        drop(s);
        Ok(Self::from_samples(land, &samples, zones, fertile))
    }
    fn from_samples(
        land: Arc<Landscape>,
        samples: &[Option<SoilSample>],
        zones: Vec<Zone<SoilKind>>,
        fertile: Vec<Patch<f64>>,
    ) -> Self {
        let none = SoilSample {
            kind: SoilKind::Rock,
            setting: Setting::Floor,
            water: WaterSource::None,
            fertility: 0.,
            depth_m: 0.,
            drainage: 0.,
            salinity: 0.,
            texture: 0.,
            retention: 0.,
            flooding: 0.,
            organic: 0.,
            decomposition: 0.,
            anaerobic: 0.,
        };
        let all: Vec<SoilSample> = samples.iter().map(|s| s.unwrap_or(none)).collect();
        let units = |f: fn(&SoilSample) -> f64| Units::of(all.iter().map(f));
        Self {
            landscape: Some(land),
            kind: all.iter().map(|s| s.kind).collect(),
            setting: all.iter().map(|s| s.setting).collect(),
            water: all.iter().map(|s| s.water).collect(),
            depth_m: all.iter().map(|s| s.depth_m as f32).collect(),
            fertility: units(|s| s.fertility),
            drainage: units(|s| s.drainage),
            salinity: units(|s| s.salinity),
            texture: units(|s| s.texture),
            retention: units(|s| s.retention),
            flooding: units(|s| s.flooding),
            organic: units(|s| s.organic),
            decomposition: units(|s| s.decomposition),
            anaerobic: units(|s| s.anaerobic),
            zones,
            fertile,
        }
    }
}
/// What a station's soil forms under, beyond the shape of its ground.
struct Ground {
    air: Atmosphere,
    fire: f64,
    aurora: f64,
    pressure: f64,
    salt: f64,
    /// How the parent material differs here from the regional mean, nought on average.
    variety: f64,
}
/// Where a station lies and what it lies on, as each of its soil's properties reads it.
struct Hillslope<'a> {
    g: &'a Ground,
    c: &'a SoilControls,
    slope: f64,
    relief: f64,
    closed: f64,
    spacing: f64,
    upslope: f64,
    coast: f64,
    /// Hollowness against the slope around it: above nought a hollow, below a crest.
    bend: f64,
    laid: Laid,
    laid_m: f64,
    rock: Material,
    outlet: Outlet,
    alluvial: bool,
    moist: f64,
    contrast: f64,
    /// How steep the station is among the map's land, nought to one.
    steep: f64,
    /// How much more water gathers here than on most of the map's land: nought on all
    /// but the most convergent quarter, one on the most.
    gathering: f64,
}
/// Each land station's slope and wetness index as its rank among the map's land, so the
/// steepest and most convergent ground reads alike on a world map whose stations lie
/// kilometres apart and on a street map whose stations lie metres apart.
pub(super) struct Ranks {
    steep: Vec<f32>,
    gathering: Vec<f32>,
}
impl Ranks {
    pub(super) fn of(land: &Landscape) -> Self {
        let spacing = land.spacing();
        let rank = |value: &dyn Fn(usize) -> f64| -> Vec<f32> {
            let mut order: Vec<usize> = (0..land.len()).filter(|&i| land.land(i)).collect();
            order.sort_by(|&a, &b| value(a).total_cmp(&value(b)));
            let mut out = vec![0f32; land.len()];
            let n = order.len().max(2) - 1;
            let mut start = 0;
            // Ties share the middle of their ranks.
            while start < order.len() {
                let mut end = start;
                while end + 1 < order.len() && value(order[end + 1]) == value(order[start]) {
                    end += 1;
                }
                let r = ((start + end) as f64 * 0.5 / n as f64) as f32;
                for &i in &order[start..=end] {
                    out[i] = r;
                }
                start = end + 1;
            }
            out
        };
        Self {
            steep: rank(&|i| f64::from(land.slope[i])),
            gathering: rank(&|i| {
                f64::from(land.upslope[i]) / (spacing * f64::from(land.slope[i]).max(1e-5))
            }),
        }
    }
}
fn soil(land: &Landscape, ranks: &Ranks, i: usize, g: &Ground, c: &SoilControls) -> SoilSample {
    let slope = f64::from(land.slope[i]);
    let spacing = land.spacing();
    let h = Hillslope {
        steep: f64::from(ranks.steep[i]),
        gathering: ((f64::from(ranks.gathering[i]) - 0.75) / 0.25).clamp(0., 1.),
        g,
        c,
        slope,
        relief: f64::from(land.relief[i]),
        closed: f64::from(land.closed[i]),
        spacing,
        upslope: f64::from(land.upslope[i]),
        coast: f64::from(land.coast[i]),
        bend: (f64::from(land.hollow[i]) / (slope * spacing + 1.)).clamp(-1., 1.),
        laid: land.laid[i],
        laid_m: f64::from(land.laid_m[i]),
        rock: land.rock[i],
        outlet: land.outlet[i],
        alluvial: land.laid[i] == Laid::Alluvium || land.floodplain[i],
        moist: g.air.moisture().clamp(0.1, 1.5),
        contrast: 0.5 + c.contrast,
    };
    h.sample()
}
impl Hillslope<'_> {
    fn sample(&self) -> SoilSample {
        let depth = self.depth();
        let texture = self.texture();
        let drainage = self.drainage(texture);
        let wet = drainage < WATERLOGGED
            && (self.relief < 4. || self.closed > 0.3 || self.moist > RAIN_FED);
        let flooding = self.flooding();
        let water = self.water(wet, flooding);
        let anaerobic = if wet {
            (1. - drainage / WATERLOGGED).clamp(0.3, 1.)
        } else {
            0.
        };
        let salinity = self.salinity();
        let decomposition = self.decomposition(anaerobic);
        let organic = self.organic(wet, decomposition);
        let fertility = self.fertility(water, organic, anaerobic, salinity);
        let setting = self.setting(flooding);
        let mut s = SoilSample {
            kind: SoilKind::Residual,
            setting,
            water,
            fertility,
            depth_m: depth,
            drainage,
            salinity,
            texture,
            retention: ((1. - texture) * 0.7 + organic * 0.4).clamp(0., 1.),
            flooding,
            organic,
            decomposition,
            anaerobic,
        };
        s.kind = self.kind(&s);
        s
    }
    /// Rock weathers into soil, slope strips it, hollows gather it, water and ice lay it.
    fn depth(&self) -> f64 {
        let a = &self.g.air;
        let weathering = match self.rock {
            Material::Volcanic => 1.3,
            Material::Metamorphic => 0.8,
            Material::Shield => 0.6,
            _ => 1.0,
        };
        let warm = ((a.mean_c + 5.) / 25.).clamp(0.05, 1.4);
        let mut depth = WEATHERED_M
            * weathering
            * warm.sqrt()
            * self.moist.sqrt()
            * (1. + 0.4 * self.g.variety);
        let stripping = (self.slope * EROSION).max(3. * self.steep.powi(3));
        depth /= 1. + stripping * self.contrast;
        if self.bend < 0. {
            depth *= 1. + self.bend * 0.6 * self.contrast;
        } else if self.bend > 0.15 {
            depth += COLLUVIUM_M * self.bend;
        }
        (depth + self.laid_m.min(3.)).max(0.02)
    }
    fn texture(&self) -> f64 {
        let base = match self.laid {
            Laid::Alluvium if self.relief < FLOOD_STAGE_M => 0.3,
            Laid::Alluvium => 0.42,
            Laid::Fan => 0.8,
            Laid::LakeBed => 0.08,
            Laid::Till => 0.5,
            Laid::Outwash => 0.88,
            Laid::Shore => 0.95,
            Laid::None => match self.rock {
                Material::Shield => 0.65,
                Material::Volcanic => 0.35,
                Material::Metamorphic => 0.55,
                _ => 0.45,
            },
        };
        (base + 0.18 * self.g.variety).clamp(0., 1.)
    }
    /// Coarse, sloping, raised ground drains; ground that gathers much water over little
    /// fall, closed hollows and a wet climate hold it.
    fn drainage(&self, texture: f64) -> f64 {
        let raised = 1. - (-self.relief / 8.).exp();
        (0.5 * texture + 0.3 * self.steep + 0.2 * raised
            - 0.35 * self.gathering * self.contrast
            - 0.3 * (self.closed / 2.).min(1.)
            - 0.15 * (self.moist - 1.).max(0.))
        .clamp(0., 1.)
    }
    fn flooding(&self) -> f64 {
        if self.alluvial && self.outlet == Outlet::River {
            (1. - self.relief / FLOOD_STAGE_M).clamp(0., 1.)
        } else if self.closed > 0.3 && self.g.air.seasonal_contrast > 0.4 {
            0.35
        } else {
            0.
        }
    }
    /// The water that keeps wet ground wet: a river's floods, rain alone on ground that
    /// gathers little, or water seeping from the land above.
    fn water(&self, wet: bool, flooding: f64) -> WaterSource {
        if !wet {
            WaterSource::None
        } else if flooding > 0.2 || (self.alluvial && self.outlet == Outlet::River) {
            WaterSource::River
        } else if self.moist > RAIN_FED && self.upslope < 20. * self.spacing * self.spacing {
            WaterSource::Rain
        } else {
            WaterSource::Ground
        }
    }
    fn salinity(&self) -> f64 {
        let a = &self.g.air;
        let mut salinity: f64 = 0.;
        if self.outlet == Outlet::SaltLake && self.relief < 10. {
            salinity = salinity.max(0.7);
        }
        let drying = a.demand_mm / a.annual_mm.max(1.);
        if drying > EVAPORITIC && self.closed > 0.3 {
            salinity = salinity.max(0.6);
        }
        if drying > EVAPORITIC * 1.4 && self.relief < 3. && self.outlet != Outlet::Sea {
            salinity = salinity.max(0.35);
        }
        if self.coast < self.spacing * 1.5 {
            salinity += 0.06 + 0.12 * self.g.pressure;
        }
        salinity.max(0.85 * self.g.salt).clamp(0., 1.)
    }
    /// Fungi and microbes work fast in warm, moist, airy ground, faster on Fire's heat
    /// and slower under Aurora's cold.
    fn decomposition(&self, anaerobic: f64) -> f64 {
        let warm = ((self.g.air.mean_c + 5.) / 30.).clamp(0., 1.);
        (warm * self.moist.min(1.) * (1. - anaerobic) + 0.3 * self.g.fire - 0.5 * self.g.aurora)
            .clamp(0., 1.)
    }
    fn organic(&self, wet: bool, decomposition: f64) -> f64 {
        let supply = if wet { 0.9 } else { 0.25 * self.moist.min(1.4) };
        (supply * (1.25 - decomposition) * (1. + 0.6 * self.g.aurora)).clamp(0., 1.)
    }
    fn fertility(&self, water: WaterSource, organic: f64, anaerobic: f64, salinity: f64) -> f64 {
        let base = match self.laid {
            Laid::Alluvium => 0.85,
            Laid::LakeBed => 0.75,
            Laid::Till => 0.55,
            Laid::Fan => 0.5,
            Laid::Outwash => 0.3,
            Laid::Shore => 0.2,
            Laid::None => match self.rock {
                Material::Volcanic => 0.85,
                Material::Sedimentary => 0.6,
                Material::Metamorphic => 0.5,
                _ => 0.35,
            },
        };
        let leached = 1. - 0.35 * ((self.g.air.annual_mm - 1800.) / 1500.).clamp(0., 1.);
        let bog = if water == WaterSource::Rain { 0.3 } else { 1. };
        ((base * leached * bog + 0.15 * organic * (1. - anaerobic) + 0.15 * self.g.fire)
            * (1. - salinity)
            * (0.6 + 0.8 * self.c.fertility))
            .clamp(0., 1.)
    }
    fn setting(&self, flooding: f64) -> Setting {
        let lake = matches!(self.outlet, Outlet::Lake | Outlet::SaltLake);
        if flooding > 0.3 && self.alluvial {
            Setting::Floodplain
        } else if self.alluvial && self.relief < TERRACE_M {
            Setting::Terrace
        } else if self.closed > 0.5 || lake && self.relief < 3. {
            Setting::Basin
        } else if self.relief < 5. {
            Setting::Floor
        } else if self.bend < -0.15 {
            Setting::Crest
        } else if self.bend > 0.15 {
            Setting::Footslope
        } else {
            Setting::Slope
        }
    }
    /// The kind of soil its properties make.
    fn kind(&self, s: &SoilSample) -> SoilKind {
        if s.depth_m < BARE_M {
            SoilKind::Rock
        } else if s.salinity > 0.45 {
            SoilKind::Saline
        } else if s.anaerobic > 0.5 {
            match s.water {
                WaterSource::Rain => SoilKind::Peat,
                WaterSource::River => SoilKind::Gley,
                _ => SoilKind::Fen,
            }
        } else if s.organic > 0.6 {
            SoilKind::Organic
        } else if self.rock == Material::Volcanic && self.laid == Laid::None || self.g.fire > 0.5 {
            SoilKind::Volcanic
        } else {
            match self.laid {
                Laid::Alluvium | Laid::Fan => SoilKind::Alluvial,
                Laid::LakeBed => SoilKind::Clay,
                Laid::Till => SoilKind::Till,
                Laid::Outwash | Laid::Shore => SoilKind::Sand,
                Laid::None if s.setting == Setting::Footslope && s.depth_m > 1. => {
                    SoilKind::Colluvial
                }
                Laid::None if s.texture > 0.8 => SoilKind::Sand,
                Laid::None => SoilKind::Residual,
            }
        }
    }
}
/// A soil an author asked for, its defining properties set and the rest kept.
fn required(kind: SoilKind, mut s: SoilSample) -> SoilSample {
    s.kind = kind;
    match kind {
        SoilKind::Rock => s.depth_m = s.depth_m.min(0.12),
        SoilKind::Saline => s.salinity = s.salinity.max(0.8),
        SoilKind::Peat | SoilKind::Fen | SoilKind::Gley => {
            s.anaerobic = s.anaerobic.max(0.85);
            s.drainage = s.drainage.min(0.1);
            s.organic = s.organic.max(0.8);
            s.water = match kind {
                SoilKind::Peat => WaterSource::Rain,
                SoilKind::Fen => WaterSource::Ground,
                _ => WaterSource::River,
            };
        }
        SoilKind::Sand => s.texture = s.texture.max(0.85),
        SoilKind::Clay => s.texture = s.texture.min(0.12),
        SoilKind::Alluvial | SoilKind::Volcanic => {
            s.fertility = s.fertility.max(0.75);
            s.depth_m = s.depth_m.max(1.2);
        }
        SoilKind::Organic => s.organic = s.organic.max(0.7),
        _ => {}
    }
    s
}
/// Connected ground productive enough for a consumer that weighs fertile areas.
fn fertile(
    d: &Domain<'_>,
    s: &Stations<'_>,
    samples: &[Option<SoilSample>],
) -> Result<Vec<Patch<f64>>, String> {
    let value = |j: usize| samples[j].map_or(-1., |v| v.productivity() - FERTILE);
    let labels: Vec<u8> = (0..samples.len())
        .map(|j| u8::from(value(j) > 0.))
        .collect();
    let mut out = vec![];
    for (_, cells) in s.m.groups(&labels) {
        if cells.len() < 3 {
            continue;
        }
        let Some(geometry) = s.outline(&cells, &value)? else {
            continue;
        };
        let mean = cells.iter().map(|&j| value(j) + FERTILE).sum::<f64>() / cells.len() as f64;
        let first = *cells.iter().min().unwrap();
        let id = d.id("fertile ground", first);
        out.push(Patch {
            id,
            source: None,
            geometry,
            value: mean,
            scale_m: s.land.spacing(),
            seed: id_seed(id),
            pinned: false,
        });
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;

    /// Air with this rain, and evaporative demand `drying` times it.
    fn air(annual_mm: f64, drying: f64) -> Atmosphere {
        Atmosphere {
            mean_c: 12.,
            seasonal_range_c: 14.,
            annual_mm,
            demand_mm: annual_mm * drying,
            seasonal_contrast: 0.2,
            fog: 0.,
        }
    }
    fn ground(a: Atmosphere) -> Ground {
        Ground {
            air: a,
            fire: 0.,
            aurora: 0.,
            pressure: 0.,
            salt: 0.,
            variety: 0.,
        }
    }
    /// Station `i` of a row with the given place on its hillslope.
    struct Place {
        slope: f32,
        hollow: f32,
        relief: f32,
        upslope: f32,
        closed: f32,
        laid: Laid,
        floodplain: bool,
    }
    /// The places under test, then ordinary upland around them as the rest of a map,
    /// so ranks among the map's land mean what they do on a real one.
    fn row(places: &[Place]) -> Landscape {
        let mut l = Landscape::flat(places.len() + 16, 1, 500.);
        for i in places.len()..l.len() {
            l.slope[i] = 0.05;
            l.relief[i] = 50.;
        }
        for (i, p) in places.iter().enumerate() {
            l.slope[i] = p.slope;
            l.hollow[i] = p.hollow;
            l.relief[i] = p.relief;
            l.upslope[i] = p.upslope;
            l.closed[i] = p.closed;
            l.laid[i] = p.laid;
            l.laid_m[i] = if p.laid == Laid::None { 0. } else { 4. };
            l.floodplain[i] = p.floodplain;
        }
        l
    }
    fn place(slope: f32, hollow: f32, relief: f32, upslope: f32) -> Place {
        Place {
            slope,
            hollow,
            relief,
            upslope,
            closed: 0.,
            laid: Laid::None,
            floodplain: false,
        }
    }

    /// Down one valley side: thin soil on the crest, deep creep at the foot, a fertile
    /// terrace above the floods and a floodplain they reach.
    #[test]
    fn a_hillslope_thins_at_its_crest_gathers_at_its_foot_and_floods_on_its_floor() {
        let mut terrace = place(0.01, 1., 8., 4e7);
        terrace.laid = Laid::Alluvium;
        let mut floor = place(0.005, 0.5, 1.5, 4e8);
        floor.laid = Laid::Alluvium;
        floor.floodplain = true;
        let l = row(&[
            place(0.05, -15., 250., 2.5e5),
            place(0.25, 0., 170., 2e6),
            place(0.08, 12., 70., 1e7),
            terrace,
            floor,
        ]);
        let c = SoilControls::default();
        let g = ground(air(900., 0.9));
        let r = Ranks::of(&l);
        let s: Vec<_> = (0..5).map(|i| soil(&l, &r, i, &g, &c)).collect();
        let [crest, slope, foot, terrace, floor] = [s[0], s[1], s[2], s[3], s[4]];
        assert_eq!(crest.setting, Setting::Crest);
        assert_eq!(foot.setting, Setting::Footslope);
        assert_eq!(terrace.setting, Setting::Terrace);
        assert_eq!(floor.setting, Setting::Floodplain);
        assert!(
            crest.depth_m < foot.depth_m && slope.depth_m < foot.depth_m,
            "{s:?}"
        );
        assert!(floor.flooding > 0.4 && terrace.flooding < 0.05, "{s:?}");
        assert!(terrace.productivity() > floor.productivity(), "{s:?}");
        assert!(terrace.productivity() > crest.productivity(), "{s:?}");
    }
    /// What keeps flat ground wet decides what it becomes: rain alone a bog, water
    /// seeping from a large catchment a fen, a river's floods a gley. Rain on a slope
    /// keeps nothing wet.
    #[test]
    fn wet_ground_becomes_bog_fen_or_gley_by_the_water_that_keeps_it_wet() {
        let mut bog = place(0.0005, 0., 0.5, 2.5e5);
        bog.closed = 1.;
        bog.relief = 0.5;
        let mut fen = place(0.002, 2., 1., 1e9);
        fen.closed = 0.5;
        let mut gley = place(0.002, 1., 0.5, 1e9);
        gley.laid = Laid::Alluvium;
        gley.floodplain = true;
        let steep = place(0.4, 0., 200., 2.5e5);
        let l = row(&[bog, fen, gley, steep]);
        let c = SoilControls::default();
        let wet = ground(air(2_500., 0.3));
        let moist = ground(air(1_000., 0.8));
        let r = Ranks::of(&l);
        let bog = soil(&l, &r, 0, &wet, &c);
        let fen = soil(&l, &r, 1, &moist, &c);
        let gley = soil(&l, &r, 2, &moist, &c);
        let steep = soil(&l, &r, 3, &wet, &c);
        assert_eq!((bog.kind, bog.water), (SoilKind::Peat, WaterSource::Rain));
        assert_eq!((fen.kind, fen.water), (SoilKind::Fen, WaterSource::Ground));
        assert_eq!(
            (gley.kind, gley.water),
            (SoilKind::Gley, WaterSource::River)
        );
        assert!(!steep.kind.wet() && steep.anaerobic == 0., "{steep:?}");
        assert!(bog.fertility < fen.fertility, "{bog:?} {fen:?}");
    }
    /// In dry country a closed hollow gathers salt; the slope above it stays fresh.
    #[test]
    fn salt_gathers_in_dry_closed_hollows_not_on_dry_slopes() {
        let mut hollow = place(0.001, 3., 0., 1e8);
        hollow.closed = 2.;
        let l = row(&[hollow, place(0.08, 0., 60., 1e6)]);
        let c = SoilControls::default();
        let g = ground(air(150., 3.));
        let r = Ranks::of(&l);
        let (pan, slope) = (soil(&l, &r, 0, &g, &c), soil(&l, &r, 1, &g, &c));
        assert_eq!(pan.kind, SoilKind::Saline);
        assert!(
            slope.salinity < 0.2 && slope.fertility > pan.fertility,
            "{slope:?}"
        );
    }
}
