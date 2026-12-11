//! Which regimes a station's ground and air admit, and how strongly each competes there.
//! Each limit holds on its own and nothing makes up for another: no warmth grows trees
//! on a soil too thin to root them. A regime's weight is how strongly it competes where
//! it is admitted, against the strongest natural regime at about one.
use super::*;

// Trees.
/// Summer air colder than this grows no trees: the treeline.
pub(super) const TREELINE_C: f64 = 10.;
/// The least share of the year warm enough to grow in that trees need.
pub(super) const TREE_SEASON: f64 = 0.2;
/// Metres of soil trees need to root, and the salt past which they die back.
pub(super) const TREE_ROOTING_M: f64 = 0.35;
pub(super) const TREE_SALT: f64 = 0.3;
/// Water against demand below which trees cannot stand: open ground instead.
pub(super) const TREE_WATER: f64 = 0.45;
/// Water against demand at which trees grow to their full strength, and degrees of
/// summer above the treeline at which they do.
const FULL_WATER: f64 = 0.9;
const FULL_SUMMER_C: f64 = 8.;
/// Rain forest: frostless winters past this, water well past demand, and a dry season
/// short of this; it outgrows other forest by a tenth where admitted.
const TROPICAL_WINTER_C: f64 = 15.;
const RAINFOREST_WATER: f64 = 1.2;
const RAINFOREST_DRY: f64 = 0.45;
const RAINFOREST_GROWS: f64 = 1.1;
/// Needleleaf forest: winters below this or a growing season shorter than this.
const BOREAL_WINTER_C: f64 = -5.;
const BOREAL_SEASON: f64 = 0.5;
/// Broadleaf forest: water at least this and winters above this; a dry season takes up
/// to half its strength.
const BROADLEAF_WATER: f64 = 0.75;
const BROADLEAF_WINTER_C: f64 = -30.;
const DRY_THINS_FOREST: f64 = 0.5;
/// Open woodland: this strong in a land without a dry season, this much more as the
/// dry season lengthens, as fire and drought keep the canopy open.
const WOODLAND: f64 = 0.55;
const DRY_OPENS: f64 = 0.6;
/// Fungal canopy: organic matter, water, summer warmth and decay at least these; how
/// much litter and decay together feed it, its full feeding.
const FUNGAL_ORGANIC: f64 = 0.2;
const FUNGAL_WATER: f64 = 0.9;
const FUNGAL_SUMMER_C: f64 = 8.;
const FUNGAL_DECAY: f64 = 0.3;
const FUNGAL_FEEDING: f64 = 5.;
/// The fungi control scales fungal regimes from these at nought by this much more at
/// one: canopy and mire.
const FUNGAL_CANOPY: [f64; 2] = [0.2, 1.4];
const FUNGAL_MIRE: [f64; 2] = [0.3, 1.4];

// Wet ground.
/// Ground is wetland where its soil is a mire kind, airless past this share of the year
/// or flooded past this.
const AIRLESS: f64 = 0.5;
const FLOODED: f64 = 0.4;
/// Metres from the sea within which sea wind and spray make ground coastal, as soils
/// read the sea's salt.
pub(super) const SEA_WIND_M: f64 = 30_000.;
/// Salt past which coastal wet ground is salt marsh.
const SALT_MARSH: f64 = 0.3;
/// Swamp forest: summers this far past the treeline and a season this long, on fresh
/// ground; it competes at this share of a forest's strength.
const SWAMP_WARMTH_C: f64 = 4.;
const SWAMP_SEASON: f64 = 0.4;
const SWAMP: f64 = 0.8;
/// The open mire each water makes, and how strongly: rain a bog, ground water a fen,
/// floods a marsh.
const BOG: f64 = 0.95;
const FEN: f64 = 0.9;
const MARSH: f64 = 0.95;
/// Fungal mire: organic matter past this, mean warmth past this, salt below this.
const MIRE_ORGANIC: f64 = 0.55;
const MIRE_WARMTH_C: f64 = 3.;
const MIRE_SALT: f64 = 0.2;

// Open ground.
/// Salt past this on ground drier than this is a salt pan.
const PAN_SALT: f64 = 0.6;
const PAN_WATER: f64 = 0.6;
/// Grass: a season, water and soil at least these; strong at this, stronger by this
/// as the dry season lengthens, and weaker on slopes, losing up to this share of its
/// strength at twice the slope.
const GRASS_SEASON: f64 = 0.25;
const GRASS_WATER: f64 = 0.3;
const GRASS_SOIL_M: f64 = 0.15;
const GRASS: f64 = 0.45;
const DRY_FAVOURS_GRASS: f64 = 0.5;
const SLOPE_STARVES_GRASS: f64 = 0.6;
/// Scrub: water and season at least these; strongest at this water, as strong as this
/// at its best, and never weaker than this share of it.
const SCRUB_WATER: f64 = 0.15;
const SCRUB_SEASON: f64 = 0.15;
const SCRUB_BEST_WATER: f64 = 0.4;
const SCRUB: f64 = 0.6;
const SCRUB_LEAST: f64 = 0.1;
/// Desert where water falls below this, gaining strength as it falls, from this at the
/// edge.
const DESERT_WATER: f64 = 0.4;
const DESERT_EDGE: f64 = 0.2;
/// Tundra and alpine ground: summers between these, colder making them stronger from
/// this at the warm edge. Ground higher, steeper or thinner-soiled than these is
/// alpine, the rest tundra.
const COLD_SUMMER_C: [f64; 2] = [-2., 12.];
const COLD_EDGE: f64 = 0.2;
const ALPINE_M: f64 = 1_500.;
const ALPINE_SLOPE: f64 = 0.25;
const ALPINE_SOIL_M: f64 = 0.2;
/// Coastal heath: summers past this, water past this, on sandy ground past this or in
/// a land with a dry season past this.
const HEATH_SUMMER_C: f64 = 5.;
const HEATH_WATER: f64 = 0.6;
const HEATH_SAND: f64 = 0.7;
const HEATH_DRY: f64 = 0.3;
const HEATH: f64 = 0.8;
/// Where nothing else is admitted: alpine ground under summers colder than this, desert
/// otherwise, at this strength.
const BARE_SUMMER_C: f64 = 5.;
const BARE: f64 = 0.5;
/// The water table's share of water at the water's edge, and the metres above it at
/// which roots no longer reach it; how much the soil's retention adds to rain.
const WATER_TABLE: f64 = 0.35;
const TABLE_REACH_M: f64 = 6.;
const RAIN_KEPT: f64 = 0.75;
const RETENTION_ADDS: f64 = 0.5;

// Crafts.
/// Fire makes thaw meadows where the mean warmth is below this, ember groves elsewhere;
/// Aurora works only below this mean warmth, rime forest on soil deeper than this;
/// Pressure's fog grows moss forest past this rain; Greenwood makes wending fen below
/// this drainage and well meadow below this moisture; Salt makes glass flats below this
/// moisture and salt pans on soil saltier than this.
const THAW_C: f64 = 3.;
const AURORA_C: f64 = 6.;
const RIME_SOIL_M: f64 = 0.7;
const MOSS_RAIN_MM: f64 = 1_150.;
const WENDING_DRAINAGE: f64 = 0.28;
const WELL_MOISTURE: f64 = 0.6;
const GLASS_MOISTURE: f64 = 0.25;
const CRAFT_PAN_SALT: f64 = 0.6;

/// How a forest, grassland or desert control scales its regimes: half as strong at
/// nought, as strong at one half, half again at one. Open woodland sits between forest
/// and grass and takes half the grassland control's swing.
fn swing(control: f64) -> f64 {
    0.5 + control
}

/// The stations of a landscape as biomes and later owners read them: the soil and the
/// air of each, and how the land lies there.
pub(in crate::ecology) struct Site {
    pub air: Atmosphere,
    pub soil: Soil,
    pub height: f64,
    pub slope: f64,
    pub relief: f64,
    pub coast_m: f64,
}
impl Site {
    /// Water a plant can draw on here, against what the air would take: the air's,
    /// held by the soil, with the water table within reach of roots on low ground.
    pub fn water(&self) -> f64 {
        let table = WATER_TABLE * (1. - self.relief / TABLE_REACH_M).clamp(0., 1.);
        self.air.moisture() * (RAIN_KEPT + RETENTION_ADDS * self.soil.retention) + table
    }
    /// Metres above standing water to which the water table lifts this ground's water to
    /// what trees need; nought where even the water's edge stays too dry.
    pub fn wooded_above_water_m(&self) -> f64 {
        let rain = self.air.moisture() * (RAIN_KEPT + RETENTION_ADDS * self.soil.retention);
        let needed = (TREE_WATER - rain) / WATER_TABLE;
        if needed >= 1. {
            0.
        } else {
            TABLE_REACH_M * (1. - needed.max(0.))
        }
    }
    fn coast(&self) -> bool {
        self.coast_m < SEA_WIND_M
    }
    fn rooted(&self) -> bool {
        self.soil.depth_m >= TREE_ROOTING_M && self.soil.salinity < TREE_SALT
    }
    /// The first limit that keeps trees off this ground, if any does.
    pub fn treeless(&self) -> Option<RegimeCause> {
        let a = &self.air;
        if a.summer_c() < TREELINE_C {
            Some(RegimeCause::TooCold)
        } else if a.growing_season() < TREE_SEASON {
            Some(RegimeCause::ShortSeason)
        } else if self.water() < TREE_WATER {
            Some(RegimeCause::TooDry)
        } else if self.soil.salinity >= TREE_SALT {
            Some(RegimeCause::Salt)
        } else if self.soil.depth_m < TREE_ROOTING_M {
            Some(RegimeCause::ThinSoil)
        } else {
            None
        }
    }
}
/// The regimes a site admits, each with how well it suits the site.
pub(super) fn viable(site: &Site, c: &BiomeControls) -> Vec<(Habitat, f64)> {
    let soil = &site.soil;
    if soil.kind.item().wet || soil.anaerobic > AIRLESS || soil.flooding > FLOODED {
        return wetland(site, c);
    }
    let mut out = wooded(site, c);
    out.extend(open(site, c));
    if out.is_empty() {
        let bare = if site.air.summer_c() < BARE_SUMMER_C {
            Habitat::Alpine
        } else {
            Habitat::Desert
        };
        out.push((bare, BARE));
    }
    out
}
/// The regimes of ground that stays wet, by the water that keeps it so.
fn wetland(site: &Site, c: &BiomeControls) -> Vec<(Habitat, f64)> {
    use Habitat::*;
    let (a, soil) = (&site.air, &site.soil);
    let mut out = vec![];
    if soil.salinity > SALT_MARSH && site.coast() {
        out.push((SaltMarsh, 1.));
    }
    if a.summer_c() >= TREELINE_C + SWAMP_WARMTH_C
        && a.growing_season() > SWAMP_SEASON
        && soil.salinity < SALT_MARSH
    {
        out.push((Swamp, SWAMP * swing(c.forest)));
    }
    out.push(match soil.water {
        WaterSource::Rain => (Bog, BOG),
        WaterSource::Ground => (Fen, FEN),
        _ => (Marsh, MARSH),
    });
    if soil.organic > MIRE_ORGANIC && a.mean_c >= MIRE_WARMTH_C && soil.salinity < MIRE_SALT {
        out.push((
            FungalMire,
            soil.organic * (FUNGAL_MIRE[0] + FUNGAL_MIRE[1] * c.fungi),
        ));
    }
    out
}
/// The regimes whose tallest growth stands tall: trees where summers are warm, the
/// season long, the soil deep and fresh and water enough; fungal canopy where organic,
/// moist ground decays.
fn wooded(site: &Site, c: &BiomeControls) -> Vec<(Habitat, f64)> {
    use Habitat::*;
    let (a, soil) = (&site.air, &site.soil);
    let (summer, winter) = (a.summer_c(), a.winter_c());
    let water = site.water();
    let dry = a.seasonal_contrast.clamp(0., 1.);
    let mut out = vec![];
    if site.treeless().is_none() {
        let wetness = (water / FULL_WATER).min(1.);
        let tree = ((summer - TREELINE_C) / FULL_SUMMER_C).min(1.) * wetness * swing(c.forest);
        if winter > TROPICAL_WINTER_C && water > RAINFOREST_WATER && dry < RAINFOREST_DRY {
            out.push((RainForest, tree * RAINFOREST_GROWS));
        }
        if winter < BOREAL_WINTER_C || a.growing_season() < BOREAL_SEASON {
            out.push((NeedleleafForest, tree));
        }
        if water >= BROADLEAF_WATER && winter > BROADLEAF_WINTER_C {
            out.push((SeasonalForest, tree * (1. - DRY_THINS_FOREST * dry)));
        }
        out.push((
            Woodland,
            (WOODLAND + DRY_OPENS * dry) * wetness * swing(0.5 * c.grassland),
        ));
    }
    // Litter enough and decay fast enough to feed fungi that outgrow the trees.
    if soil.organic >= FUNGAL_ORGANIC
        && water >= FUNGAL_WATER
        && summer >= FUNGAL_SUMMER_C
        && soil.decomposition >= FUNGAL_DECAY
        && site.rooted()
    {
        let feeding = (soil.organic * soil.decomposition * FUNGAL_FEEDING).min(1.);
        out.push((
            FungalForest,
            feeding * (FUNGAL_CANOPY[0] + FUNGAL_CANOPY[1] * c.fungi),
        ));
    }
    out
}
/// The open regimes: grass, scrub, desert, cold ground and coastal heath.
fn open(site: &Site, c: &BiomeControls) -> Vec<(Habitat, f64)> {
    use Habitat::*;
    let (a, soil) = (&site.air, &site.soil);
    let (summer, season) = (a.summer_c(), a.growing_season());
    let water = site.water();
    let dry = a.seasonal_contrast.clamp(0., 1.);
    let mut out = vec![];
    if soil.salinity > PAN_SALT && water < PAN_WATER {
        out.push((SaltPan, 1.));
    }
    if season >= GRASS_SEASON && water >= GRASS_WATER && soil.depth_m >= GRASS_SOIL_M {
        let slope = 1. - (site.slope * 2.).min(SLOPE_STARVES_GRASS);
        out.push((
            Grassland,
            (GRASS + DRY_FAVOURS_GRASS * dry) * slope * swing(c.grassland),
        ));
    }
    if water >= SCRUB_WATER && season >= SCRUB_SEASON {
        out.push((
            Scrub,
            SCRUB * (1. - (water - SCRUB_BEST_WATER).abs()).max(SCRUB_LEAST),
        ));
    }
    if water < DESERT_WATER {
        out.push((
            Desert,
            ((DESERT_WATER - water) / DESERT_WATER + DESERT_EDGE) * swing(c.desert),
        ));
    }
    if summer < COLD_SUMMER_C[1] && summer > COLD_SUMMER_C[0] {
        let cold = (COLD_SUMMER_C[1] - summer) / COLD_SUMMER_C[1] + COLD_EDGE;
        let high =
            site.height > ALPINE_M || site.slope > ALPINE_SLOPE || soil.depth_m < ALPINE_SOIL_M;
        out.push((if high { Alpine } else { Tundra }, cold));
    }
    if site.coast()
        && summer > HEATH_SUMMER_C
        && water > HEATH_WATER
        && (soil.texture > HEATH_SAND || dry > HEATH_DRY)
    {
        out.push((CoastalHeath, HEATH));
    }
    out
}
/// The habitat a craft's medium makes of the ground it holds.
pub(super) fn crafted(kind: SupportKind, site: &Site) -> Option<Habitat> {
    use Habitat::*;
    let a = &site.air;
    Some(match kind {
        SupportKind::Fire if a.mean_c < THAW_C => ThawMeadow,
        SupportKind::Fire => EmberGrove,
        SupportKind::Aurora if a.mean_c >= AURORA_C => return None,
        SupportKind::Aurora if site.soil.depth_m > RIME_SOIL_M => RimeForest,
        SupportKind::Aurora => GlowLichenBarrens,
        SupportKind::Pressure if a.annual_mm > MOSS_RAIN_MM => MossForest,
        SupportKind::Pressure => FogHeath,
        SupportKind::Greenwood if site.soil.drainage < WENDING_DRAINAGE => WendingFen,
        SupportKind::Greenwood if a.moisture() < WELL_MOISTURE => WellMeadow,
        SupportKind::Greenwood => Deepwood,
        SupportKind::Salt if a.moisture() < GLASS_MOISTURE => GlassFlat,
        SupportKind::Salt if site.soil.salinity > CRAFT_PAN_SALT => SaltPan,
        SupportKind::Salt => BarrowHeath,
        _ => return None,
    })
}
