//! One soil's properties from where it lies on its hillslope and what it formed from.
//! Crests and steep slopes keep thin soil, footslopes gather what creeps down, valley
//! floors hold what rivers and lakes laid. How a soil drains follows its texture, its
//! slope and how far it stands above its water; where it stays wet, the water that
//! keeps it so decides what it becomes. Every measure is absolute — metres, slopes,
//! rain against demand — so the same ground reads alike on any map.
//!
//! Most properties are a sum of shares that add to one, so each share says how much of
//! the property that cause can make: half of drainage is texture, because sand drains
//! in hours and clay in days whatever the slope.
use super::*;

// Depth.
/// Metres of soil a hillslope holds under mild, moist weather on rock that weathers at
/// an ordinary rate: a typical temperate upland soil profile.
const WEATHERED_M: f64 = 1.6;
/// Weathering starts at this mean temperature and reaches the ordinary rate this many
/// degrees above it, running up to this many times faster in the tropics and no
/// slower than this share of it under permafrost.
const WEATHERING_FROM_C: f64 = -5.;
const WEATHERING_SPAN_C: f64 = 25.;
const WEATHERING_FASTEST: f64 = 1.4;
const WEATHERING_SLOWEST: f64 = 0.05;
/// How fast slope strips soil: depth halves on a slope of one twelfth (about five
/// degrees) at ordinary contrast.
const EROSION: f64 = 12.;
/// Hollowness past which ground is a crest or a hollow rather than an even slope.
const BEND: f64 = 0.15;
/// The share of a crest's soil its sharpest convexity sheds.
const CREST_SHEDS: f64 = 0.6;
/// Metres of creep a footslope gathers at full hollowness.
const COLLUVIUM_M: f64 = 1.4;
/// Metres of a deposit that count toward rooting depth: below this roots seldom reach.
const ROOTED_DEPOSIT_M: f64 = 3.;
/// The thinnest soil any ground keeps: a film in the cracks.
const THINNEST_M: f64 = 0.02;
/// How far the parent material's variety moves depth and texture at its strongest:
/// two fifths of the depth, a fifth of the texture's span.
const VARIETY_DEPTH: f64 = 0.4;
const VARIETY_TEXTURE: f64 = 0.18;
/// The span of moisture the soil reads: below a tenth is desert however dry, above
/// one and a half rain-forest however wet.
const MOISTURE: [f64; 2] = [0.1, 1.5];
/// How sharply depth and drainage follow the hillslope at a contrast control of
/// nought; the control adds to it.
const CONTRAST_BASE: f64 = 0.5;

// Water.
/// Metres above its channel a floodplain still floods most years.
pub(super) const FLOOD_STAGE_M: f64 = 3.;
/// Metres above its river an old floodplain still counts as a terrace.
pub(super) const TERRACE_M: f64 = 40.;
/// Drainage is half texture, three tenths slope and a fifth height above water: what
/// holds water back takes its own shares away from that.
const TEXTURE_DRAINS: f64 = 0.5;
const SLOPE_DRAINS: f64 = 0.3;
const HEIGHT_DRAINS: f64 = 0.2;
/// A slope at which drainage takes half its share from steepness: about eight degrees.
const STEEP_SLOPE: f64 = 0.15;
/// Metres above its water at which ground has two thirds of its height's share.
const RAISED_M: f64 = 8.;
/// What ground that gathers water, a full closed hollow and a wet sky take from
/// drainage, and the metres of hollow that count as full.
const GATHERING_HOLDS: f64 = 0.35;
const HOLLOW_HOLDS: f64 = 0.3;
const FULL_HOLLOW_M: f64 = 2.;
const WET_SKY_HOLDS: f64 = 0.15;
/// Drainage below this keeps the ground saturated: a heavy soil on a gentle slope.
const WATERLOGGED: f64 = 0.24;
/// Ground saturates only where water can stand: within this many metres of its water,
/// in a closed hollow at least this deep, or under rain past this moisture.
const STANDING_WATER_M: f64 = 4.;
const HOLDING_HOLLOW_M: f64 = 0.3;
/// Moisture at which rain alone keeps flat ground wet.
const RAIN_FED: f64 = 1.45;
/// Square metres of catchment per metre of contour below which wet ground is fed by
/// the rain on it rather than by water from the land above: a raised bog's own surface.
const RAIN_FED_CATCHMENT_M: f64 = 2_000.;
/// Saturated ground is airless for at least this share of the year.
const LEAST_AIRLESS: f64 = 0.3;
/// A closed hollow in a land of wet and dry seasons floods in the wet one: this much,
/// where the seasons differ by at least this contrast.
const SEASONAL_FLOOD: f64 = 0.35;
const SEASONAL: f64 = 0.4;
/// Flooding past this makes a river the water that keeps the ground wet, and past this
/// makes river ground a floodplain.
const RIVER_WETS: f64 = 0.2;
const FLOODPLAIN: f64 = 0.3;
/// Metres below which ground by a lake is the lake's basin, and any ground is a floor.
const LAKE_FLAT_M: f64 = 3.;
const FLOOR_M: f64 = 5.;
/// Metres of closed hollow that make ground a basin: deep enough to hold a pond.
pub(super) const BASIN_M: f64 = 0.5;

// Salt.
/// Evaporative demand over rain past which water standing in a closed hollow leaves salt
/// behind, and the salt it leaves; at half as dry again, flats by any water but the sea
/// gather some too.
const EVAPORITIC: f64 = 1.8;
const EVAPORITE_SALT: f64 = 0.6;
const DRY_FLAT_SALT: f64 = 0.35;
const DRIER: f64 = 1.4;
/// Ground within this many metres of a salt lake and how salt it is.
const SALT_SHORE_M: f64 = 10.;
const SALT_SHORE: f64 = 0.7;
/// Metres from the sea within which spray salts the ground, the salt it brings, and
/// how much more Pressure's storms drive in.
const SEA_SPRAY_M: f64 = 30_000.;
const SEA_SALT: f64 = 0.06;
const STORM_SALT: f64 = 0.12;
/// How much of Salt's strength becomes the salinity of the ground it holds.
const SALT_CRAFT: f64 = 0.85;

// Life in the soil.
/// Fungi and microbes stir at this mean temperature and reach full pace this many
/// degrees above it; Fire's heat speeds them and Aurora's cold slows them by these at
/// full strength.
const DECAY_FROM_C: f64 = -5.;
const DECAY_SPAN_C: f64 = 30.;
const FIRE_DECAY: f64 = 0.3;
const AURORA_DECAY: f64 = 0.5;
/// Litter a wet soil and a dry one take in, the dry one per unit of moisture up to
/// the wettest it reads; what decay leaves of it, and how much more Aurora's cold keeps.
const WET_LITTER: f64 = 0.9;
const DRY_LITTER: f64 = 0.25;
const DRY_LITTER_MOISTURE: f64 = 1.4;
const LITTER_KEPT: f64 = 1.25;
const AURORA_KEEPS: f64 = 0.6;
/// Water a soil holds between rains: clay's share and organic matter's.
const CLAY_HOLDS: f64 = 0.7;
const ORGANIC_HOLDS: f64 = 0.4;

// Nutrients.
/// Millimetres of rain over demand in a year that wash a freely draining soil out, and
/// the share of leaching even a waterlogged soil suffers.
const LEACHING_MM: f64 = 1_200.;
const STILL_LEACHES: f64 = 0.4;
/// What a washed-out soil loses of its parent's nutrients, and what a rain-fed bog
/// keeps of them.
const LEACHED_LOSS: f64 = 0.4;
const BOG_KEEPS: f64 = 0.3;
/// Nutrients litter returns through airy soil, and Fire's ash at full strength.
const LITTER_FEEDS: f64 = 0.15;
const FIRE_FEEDS: f64 = 0.15;
/// The fertility control scales nutrients from this at nought by this much more at one.
const FERTILITY_CONTROL: [f64; 2] = [0.6, 0.8];

/// What a soil forms under, beyond the shape of its ground.
pub(super) struct Ground {
    pub air: Atmosphere,
    pub fire: f64,
    pub aurora: f64,
    pub pressure: f64,
    pub salt: f64,
    /// How the parent material differs here from the regional mean, nought on average.
    pub variety: f64,
}
/// Where one soil lies and what it lies on, as each of its properties reads it.
pub(super) struct Hillslope<'a> {
    pub g: &'a Ground,
    pub c: &'a SoilControls,
    pub slope: f64,
    /// Metres above the water it drains to.
    pub relief: f64,
    /// Metres a closed hollow holds below its spill.
    pub closed: f64,
    /// Metres to the coast.
    pub coast: f64,
    /// Hollowness against the slope around it: above nought a hollow, below a crest.
    pub bend: f64,
    pub parent: Parent,
    /// Metres of deposit, where the soil formed on one.
    pub laid_m: f64,
    pub rock: Rock,
    pub outlet: Outlet,
    /// Whether a river laid the ground or floods it.
    pub by_river: bool,
    /// How much more water gathers here than falls on it, nought to one.
    pub gathering: f64,
    /// Square metres of ground draining through each metre of contour here.
    pub catchment_m: f64,
}
impl Hillslope<'_> {
    fn moist(&self) -> f64 {
        self.g.air.moisture().clamp(MOISTURE[0], MOISTURE[1])
    }
    fn contrast(&self) -> f64 {
        CONTRAST_BASE + self.c.contrast
    }
    pub fn sample(&self) -> Soil {
        let depth = self.depth();
        let texture = self.texture();
        let drainage = self.drainage(texture);
        let wet = drainage < WATERLOGGED
            && (self.relief < STANDING_WATER_M
                || self.closed > HOLDING_HOLLOW_M
                || self.moist() > RAIN_FED);
        let flooding = self.flooding();
        let water = self.water(wet, flooding);
        let anaerobic = if wet {
            (1. - drainage / WATERLOGGED).clamp(LEAST_AIRLESS, 1.)
        } else {
            0.
        };
        let salinity = self.salinity();
        let decomposition = self.decomposition(anaerobic);
        let organic = self.organic(wet, decomposition);
        let leached = self.leached(drainage);
        let fertility = self.fertility(water, organic, anaerobic, salinity, leached);
        let mut s = Soil {
            kind: SoilKind::Residual,
            position: self.position(flooding),
            water,
            fertility,
            depth_m: depth,
            drainage,
            salinity,
            texture,
            retention: ((1. - texture) * CLAY_HOLDS + organic * ORGANIC_HOLDS).clamp(0., 1.),
            flooding,
            organic,
            decomposition,
            anaerobic,
            leached,
        };
        s.kind = SoilKind::of(&s, self.parent);
        s
    }
    /// Rock weathers into soil as fast as the catalogue says and leaves what water does
    /// not dissolve; warmth and water speed it; slope strips it, hollows gather it, and
    /// what water, ice and wind laid adds to it.
    fn depth(&self) -> f64 {
        let a = &self.g.air;
        let rock = self.rock.item();
        let weathering = (rock.weathering() * rock.residue()).sqrt();
        let warm = ((a.mean_c - WEATHERING_FROM_C) / WEATHERING_SPAN_C)
            .clamp(WEATHERING_SLOWEST, WEATHERING_FASTEST);
        let mut depth = WEATHERED_M
            * weathering
            * warm.sqrt()
            * self.moist().sqrt()
            * (1. + VARIETY_DEPTH * self.g.variety);
        depth /= 1. + self.slope * EROSION * self.contrast();
        if self.bend < 0. {
            depth *= 1. + self.bend * CREST_SHEDS * self.contrast();
        } else if self.bend > BEND {
            depth += COLLUVIUM_M * self.bend;
        }
        (depth + self.laid_m.min(ROOTED_DEPOSIT_M)).max(THINNEST_M)
    }
    fn texture(&self) -> f64 {
        (self.parent.texture(self.relief, FLOOD_STAGE_M) + VARIETY_TEXTURE * self.g.variety)
            .clamp(0., 1.)
    }
    /// Coarse, sloping, raised ground drains; ground that gathers much water over little
    /// fall, closed hollows and a wet climate hold it.
    fn drainage(&self, texture: f64) -> f64 {
        let raised = 1. - (-self.relief / RAISED_M).exp();
        let steep = self.slope / (self.slope + STEEP_SLOPE);
        (TEXTURE_DRAINS * texture + SLOPE_DRAINS * steep + HEIGHT_DRAINS * raised
            - GATHERING_HOLDS * self.gathering * self.contrast()
            - HOLLOW_HOLDS * (self.closed / FULL_HOLLOW_M).min(1.)
            - WET_SKY_HOLDS * (self.moist() - 1.).max(0.))
        .clamp(0., 1.)
    }
    fn flooding(&self) -> f64 {
        if self.by_river && self.outlet == Outlet::River {
            (1. - self.relief / FLOOD_STAGE_M).clamp(0., 1.)
        } else if self.closed > HOLDING_HOLLOW_M && self.g.air.seasonal_contrast > SEASONAL {
            SEASONAL_FLOOD
        } else {
            0.
        }
    }
    /// The water that keeps wet ground wet: a river's floods, rain alone on ground that
    /// gathers little, or water seeping from the land above.
    fn water(&self, wet: bool, flooding: f64) -> WaterSource {
        if !wet {
            WaterSource::None
        } else if flooding > RIVER_WETS || (self.by_river && self.outlet == Outlet::River) {
            WaterSource::River
        } else if self.moist() > RAIN_FED && self.catchment_m < RAIN_FED_CATCHMENT_M {
            WaterSource::Rain
        } else {
            WaterSource::Ground
        }
    }
    fn salinity(&self) -> f64 {
        let a = &self.g.air;
        let mut salinity: f64 = 0.;
        if self.outlet == Outlet::SaltLake && self.relief < SALT_SHORE_M {
            salinity = salinity.max(SALT_SHORE);
        }
        let drying = a.demand_mm / a.annual_mm.max(1.);
        if drying > EVAPORITIC && self.closed > HOLDING_HOLLOW_M {
            salinity = salinity.max(EVAPORITE_SALT);
        }
        if drying > EVAPORITIC * DRIER && self.relief < LAKE_FLAT_M && self.outlet != Outlet::Sea {
            salinity = salinity.max(DRY_FLAT_SALT);
        }
        if self.coast < SEA_SPRAY_M {
            salinity += SEA_SALT + STORM_SALT * self.g.pressure;
        }
        salinity
            .max(self.rock.item().salt)
            .max(SALT_CRAFT * self.g.salt)
            .clamp(0., 1.)
    }
    /// Fungi and microbes work fast in warm, moist, airy ground, faster on Fire's heat
    /// and slower under Aurora's cold.
    fn decomposition(&self, anaerobic: f64) -> f64 {
        let warm = ((self.g.air.mean_c - DECAY_FROM_C) / DECAY_SPAN_C).clamp(0., 1.);
        (warm * self.moist().min(1.) * (1. - anaerobic) + FIRE_DECAY * self.g.fire
            - AURORA_DECAY * self.g.aurora)
            .clamp(0., 1.)
    }
    /// Litter falls on wet ground and dry, and what decay does not take stays as organic
    /// matter; Aurora's cold keeps more of it.
    fn organic(&self, wet: bool, decomposition: f64) -> f64 {
        let supply = if wet {
            WET_LITTER
        } else {
            DRY_LITTER * self.moist().min(DRY_LITTER_MOISTURE)
        };
        (supply * (LITTER_KEPT - decomposition) * (1. + AURORA_KEEPS * self.g.aurora)).clamp(0., 1.)
    }
    /// Rain beyond what the air takes back washes through a soil as fast as it drains.
    fn leached(&self, drainage: f64) -> f64 {
        let a = &self.g.air;
        (((a.annual_mm - a.demand_mm) / LEACHING_MM).clamp(0., 1.)
            * (STILL_LEACHES + (1. - STILL_LEACHES) * drainage))
            .clamp(0., 1.)
    }
    /// The nutrients the parent brings, less what rain washed out, plus what litter
    /// returns and Fire's ash adds; salt and a rain-fed bog take them away.
    fn fertility(
        &self,
        water: WaterSource,
        organic: f64,
        anaerobic: f64,
        salinity: f64,
        leached: f64,
    ) -> f64 {
        let bog = if water == WaterSource::Rain {
            BOG_KEEPS
        } else {
            1.
        };
        ((self.parent.bases() * (1. - LEACHED_LOSS * leached) * bog
            + LITTER_FEEDS * organic * (1. - anaerobic)
            + FIRE_FEEDS * self.g.fire)
            * (1. - salinity)
            * (FERTILITY_CONTROL[0] + FERTILITY_CONTROL[1] * self.c.fertility))
            .clamp(0., 1.)
    }
    fn position(&self, flooding: f64) -> SlopePosition {
        let lake = matches!(self.outlet, Outlet::Lake | Outlet::SaltLake);
        if flooding > FLOODPLAIN && self.by_river {
            SlopePosition::Floodplain
        } else if self.by_river && self.relief < TERRACE_M {
            SlopePosition::Terrace
        } else if self.closed > BASIN_M || lake && self.relief < LAKE_FLAT_M {
            SlopePosition::Basin
        } else if self.relief < FLOOR_M {
            SlopePosition::Floor
        } else if self.bend < -BEND {
            SlopePosition::Crest
        } else if self.bend > BEND {
            SlopePosition::Footslope
        } else {
            SlopePosition::Slope
        }
    }
}
