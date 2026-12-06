//! Disturbance: the fires, storms and floods that reset standing growth, as a counted set
//! of dated scars over the span of history cover remembers.
//!
//! Each place of wooded or fungal ground has a return interval for each cause: the years
//! between fires its dry seasons bring, between storms its exposure brings — the share
//! of its ground near the sea and on steep slopes — between floods its floodplain
//! brings. The time since a stand was last reset is spread exponentially about the
//! intervals together, and ground no reset reached is as old as the history; a place's
//! stand stands at the mean of that.
//!
//! The scars a map can show are placed. Over the history a place sends out as many scars
//! as its intervals give — so many square kilometres of scar each year for each
//! interval's worth of ground — each in a year drawn evenly over it and of a size drawn
//! long-tailed: mostly small, now and then vast. A fire or a storm runs with the wind,
//! so its scar is an ellipse drawn out along the wind there, longer the stronger the
//! wind, its edge ragged; it covers only ground its cause can cross. A flood scours a
//! river's whole plain. A map fixes the scars as large as it shows — a world its great
//! ones, a refined map those as large as its least natural region — and a map refined
//! from it keeps them and fixes only smaller ones, so neither counts a scar twice.
use super::*;

/// Years of history cover remembers: nearly four times a canopy takes to close, so
/// ground no scar reached in it has grown up undisturbed.
pub(super) const HISTORY_YEARS: f64 = 300.;
/// Years between fires on ground of fire weather one, a dry, strongly seasonal woodland.
/// A boreal forest's weather gives fifty to a hundred, a damp temperate forest's
/// centuries, a rain forest's none.
const FIRE_YEARS: f64 = 25.;
/// Years between stand-flattening storms on fully exposed wooded ground, on a coast and
/// a steep slope at once.
const STORM_YEARS: f64 = 150.;
/// Metres from the sea within which storms reach full strength, fading to none at it.
const STORM_COAST_M: f64 = 20_000.;
/// Slope from which ground stands exposed to storms.
const STORM_SLOPE: f64 = 0.15;
/// Years between scouring floods on ground that floods fully.
const FLOOD_YEARS: f64 = 30.;
/// Square kilometres of the commonest scar. Sizes are long-tailed: a scar is at least
/// this, and one in `x²` is `x` times it or more, up to `SCAR_MOST` times — so the mean
/// scar is about twice the commonest.
const SCAR_KM2: f64 = 50.;
const SCAR_TAIL: f64 = 2.;
const SCAR_MOST: f64 = 400.;
/// The mean scar against the commonest, for the rate of origins.
const SCAR_MEAN: f64 = 2.;
/// Square kilometres from which a scar is great: a burn or blowdown a whole country
/// remembers, one in sixteen hundred scars. A world fixes these alone.
const GREAT_SCAR_KM2: f64 = 2_000.;
/// Metres a second of wind over which a scar runs one breadth further with it: a fire
/// before a strong wind burns a long tongue, under a calm a round patch.
const WIND_DRAWS_M_S: f64 = 5.;
/// How far a scar's edge strays from its ellipse, as a share of the radius there: the
/// tongues and bays a front leaves.
const RAGGED: f64 = 0.25;
/// Points around a scar's edge.
const EDGE_POINTS: usize = 32;

/// Every cause that resets a stand.
const CAUSES: [Cause; 3] = [Cause::Fire, Cause::Storm, Cause::Flood];
/// What reset a stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Cause {
    Fire,
    Storm,
    Flood,
}
impl Cause {
    /// The kind a scar of this cause is published as.
    pub fn kind(self) -> &'static str {
        match self {
            Cause::Fire => "burn",
            Cause::Storm => "windthrow",
            Cause::Flood => "flood-scour",
        }
    }
}
/// A scar a map fixes: what made it, how many years ago, and its ground.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scar {
    pub id: Id,
    pub cause: Cause,
    pub years: f64,
    pub area_km2: f64,
    pub geometry: Geometry,
}
/// What disturbance left on a map: each place's mean years since its ground was reset,
/// and the scars the map fixes.
pub(super) struct History {
    /// Each place's mean years since a reset, in the order of the map's places.
    pub age: Vec<f64>,
    /// The share of each place's ground reset so lately that it still stands in grass
    /// and shrubs.
    pub young: Vec<f64>,
    pub scars: Vec<Scar>,
    /// Square kilometres from which this map fixes its scars.
    pub fixes_km2: f64,
}
/// The mean years since a reset at `rate` resets a year, ages never older than the
/// history.
fn mean_age(rate: f64) -> f64 {
    if rate > 0. {
        (1. - (-HISTORY_YEARS * rate).exp()) / rate
    } else {
        HISTORY_YEARS
    }
}
/// Whether a regime's ground carries standing growth a scar resets.
fn tall(h: Habitat) -> bool {
    h.wooded() || h.fungal()
}
pub(super) struct Disturbance<'a> {
    pub d: &'a Domain<'a>,
    pub natural: &'a NaturalRegions,
    pub sites: &'a [Option<super::super::habitats::Site>],
    pub biomes: &'a Biomes,
    pub wind: &'a dyn Fn(Point) -> Result<Point, String>,
    pub seed: u64,
    pub c: &'a CoverControls,
    /// The scars the parent map fixed, and the size from which it fixed them.
    pub parent: Option<(&'a [Scar], f64)>,
}
impl Disturbance<'_> {
    fn place(&self, i: usize) -> Place {
        let n = self.natural.regions.len();
        if i < n {
            Place::Region(i)
        } else {
            Place::Body(i - n)
        }
    }
    /// The years between resets of place `i` by `cause`, or none where it never comes.
    fn interval(&self, i: usize, cause: Cause) -> Option<f64> {
        let (Some(site), Some(h)) = (self.sites[i].as_ref(), self.biomes.places[i]) else {
            return None;
        };
        if !tall(h) {
            return None;
        }
        let c = self.natural.conditions(self.place(i));
        let (_, km2, _) = self.natural.shape(self.place(i));
        let weight = match cause {
            // Fire weather: a long dry season over ground that dries out.
            Cause::Fire if !h.wet() => {
                (0.2 + site.air.seasonal_contrast) * (1.2 - site.water().min(1.2))
            }
            // Storms: the share of the place's ground within their reach of the sea,
            // their strength fading inland to half on average across that band, and the
            // share standing exposed on steep slopes.
            Cause::Storm => {
                let coastal =
                    (c.coast_km * STORM_COAST_M / 1e3 * 0.5 / km2.max(f64::MIN_POSITIVE)).min(1.);
                let steep: f64 = c
                    .catena
                    .iter()
                    .filter(|l| l.slope > STORM_SLOPE)
                    .map(|l| l.share)
                    .sum();
                0.5 * coastal + 0.5 * steep
            }
            Cause::Flood => site.soil.flooding,
            Cause::Fire => 0.,
        };
        let years = match cause {
            Cause::Fire => FIRE_YEARS,
            Cause::Storm => STORM_YEARS,
            Cause::Flood => FLOOD_YEARS,
        };
        // The control at one half gives the stated intervals, at one twice as many scars.
        let rate = weight * 2. * self.c.disturbance;
        (rate > 0.).then(|| years / rate)
    }
    /// The size from which this map fixes its scars: a world its great ones, any other
    /// map those as large as the least land it shows.
    fn fixes_km2(&self) -> f64 {
        if self.parent.is_none() && self.d.detail == Detail::World {
            GREAT_SCAR_KM2
        } else {
            self.natural.least_km2.max(SCAR_KM2)
        }
    }
    /// The history of the map's places.
    pub fn history(&self) -> Result<History, String> {
        let fixes = (self.fixes_km2(), self.parent.map_or(f64::INFINITY, |p| p.1));
        let mut scars = self.inherited()?;
        for cause in CAUSES {
            scars.extend(self.scars(cause, fixes)?);
        }
        // The oldest first, so a younger scar overprints an older one.
        scars.sort_by(|a, b| b.years.total_cmp(&a.years).then(a.id.cmp(&b.id)));
        let rates = self.rates();
        Ok(History {
            age: rates.iter().map(|&r| mean_age(r)).collect(),
            young: rates
                .iter()
                .map(|&r| 1. - (-r * super::SHRUB_YEARS).exp())
                .collect(),
            scars,
            fixes_km2: fixes.0,
        })
    }
    /// Each place's resets a year by all its causes together. The years since a point
    /// of it was last reset spread exponentially at that rate, never older than the
    /// history: so the share of its ground younger than T years is 1 − e^(−rate·T).
    fn rates(&self) -> Vec<f64> {
        (0..self.sites.len())
            .map(|i| {
                CAUSES
                    .iter()
                    .filter_map(|&c| self.interval(i, c))
                    .map(|y| 1. / y)
                    .sum()
            })
            .collect()
    }
    /// The parent's scars, cut to this map.
    fn inherited(&self) -> Result<Vec<Scar>, String> {
        let mut out = vec![];
        for scar in self.parent.map_or(&[][..], |p| p.0) {
            if let Some(geometry) = self
                .d
                .k
                .overlay(&scar.geometry, &self.d.outline, Overlay::Intersection)?
                .and_then(atlas_map::regions::polygon)
            {
                out.push(Scar {
                    geometry,
                    ..scar.clone()
                });
            }
        }
        Ok(out)
    }
    /// The scars `cause` left over the history that this map fixes: those at least the
    /// first of `fixes` and smaller than the second, which the parent fixed.
    fn scars(&self, cause: Cause, fixes: (f64, f64)) -> Result<Vec<Scar>, String> {
        let n = self.sites.len();
        // The ground this cause can cross.
        let ground: Vec<Geometry> = (0..n)
            .filter(|&i| self.interval(i, cause).is_some())
            .map(|i| self.natural.shape(self.place(i)).0.clone())
            .collect();
        let Some(ground) = union(self.d.k, &ground)? else {
            return Ok(vec![]);
        };
        let mut out = vec![];
        for i in 0..n {
            let Some(interval) = self.interval(i, cause) else {
                continue;
            };
            if cause == Cause::Flood {
                out.extend(self.scour(i, interval, fixes));
            } else {
                out.extend(self.burns(i, interval, cause, fixes, &ground)?);
            }
        }
        Ok(out)
    }
    /// A flood scours a river's whole plain: its last scour, as long ago as its interval
    /// spreads it.
    fn scour(&self, i: usize, interval: f64, fixes: (f64, f64)) -> Option<Scar> {
        let place = self.place(i);
        let plain = matches!(place, Place::Body(b)
            if self.natural.bodies[b].kind == BodyKind::RiverPlain);
        let (g, km2, id) = self.natural.shape(place);
        if !plain || km2 < fixes.0 || km2 >= fixes.1 {
            return None;
        }
        let key = Chance::for_seed(self.seed, "disturbance scars").about(&id.to_bytes());
        let years = (-interval * (1. - key.unit([2., 0.])).ln()).min(HISTORY_YEARS);
        Some(Scar {
            id: Id::v5(id, b"flood scour"),
            cause: Cause::Flood,
            years,
            area_km2: km2,
            geometry: g.clone(),
        })
    }
    /// The fires or storms that set out from place `i` over the history as large as the
    /// map fixes: the place's ground over its interval in mean scars, the share of them
    /// that large; each drawn long-tailed from the fixed size up, in a year drawn evenly,
    /// run out over the `ground` its cause can cross.
    fn burns(
        &self,
        i: usize,
        interval: f64,
        cause: Cause,
        fixes: (f64, f64),
        ground: &Geometry,
    ) -> Result<Vec<Scar>, String> {
        let k = self.d.k;
        let (g, km2, id) = self.natural.shape(self.place(i));
        let key = Chance::for_seed(self.seed, "disturbance scars").about(&id.to_bytes());
        let c = cause as usize as f64;
        let all = km2 * HISTORY_YEARS / (interval * SCAR_KM2 * SCAR_MEAN);
        let expected = all / (fixes.0 / SCAR_KM2).max(1.).powf(SCAR_TAIL);
        let count = expected.floor() as usize + usize::from(key.unit([c, 0.5]) < expected.fract());
        let mut out = vec![];
        for s in 0..count {
            let at = c * 64. + s as f64;
            let size = (fixes.0 * key.long_tail([at, 0.25], SCAR_TAIL)).min(SCAR_KM2 * SCAR_MOST);
            if size >= fixes.1 || size < fixes.0 {
                continue;
            }
            let scar_id = Id::v5(id, format!("scar {cause:?} {s}").as_bytes());
            let local = key.about(&scar_id.to_bytes());
            let Some(origin) = self.origin(g, local)? else {
                continue;
            };
            let shape = self.shape(origin, size, cause, local)?;
            let geometry = k
                .overlay(&shape, ground, Overlay::Intersection)?
                .and_then(atlas_map::regions::polygon);
            if let Some(geometry) = geometry {
                let area_km2 = k.area(&geometry)? / 1e6;
                if area_km2 >= fixes.0 {
                    out.push(Scar {
                        id: scar_id,
                        cause,
                        years: HISTORY_YEARS * key.unit([at, 0.75]),
                        area_km2,
                        geometry,
                    });
                }
            }
        }
        Ok(out)
    }
    /// A point inside `g` drawn evenly over its ground.
    fn origin(&self, g: &Geometry, draw: Chance) -> Result<Option<Point>, String> {
        let k = self.d.k;
        let b = k.bounds(g)?;
        let tries: Vec<Point> = (0..64)
            .map(|t| {
                [
                    b.0 + (b.2 - b.0) * draw.unit([t as f64, 1.]),
                    b.1 + (b.3 - b.1) * draw.unit([t as f64, 2.]),
                ]
            })
            .collect();
        let probes: Vec<Position> = tries.iter().map(|&p| Position::XY(p)).collect();
        let inside = k.covers_points(g, &probes)?;
        Ok(tries
            .into_iter()
            .zip(inside)
            .find(|(_, on)| *on)
            .map(|(p, _)| p))
    }
    /// A scar of `km2` about `at`: an ellipse drawn out along the wind there, its edge
    /// ragged.
    fn shape(&self, at: Point, km2: f64, cause: Cause, draw: Chance) -> Result<Geometry, String> {
        let w = (self.wind)(at)?;
        let speed = w[0].hypot(w[1]);
        let along = if speed > 0. {
            [w[0] / speed, w[1] / speed]
        } else {
            [1., 0.]
        };
        let stretch = match cause {
            Cause::Fire | Cause::Storm => 1. + speed / WIND_DRAWS_M_S,
            Cause::Flood => 1.,
        };
        let breadth = (km2 * 1e6 / (std::f64::consts::PI * stretch)).sqrt();
        let length = breadth * stretch;
        let mut ring: Vec<Position> = (0..EDGE_POINTS)
            .map(|j| {
                let t = j as f64 / EDGE_POINTS as f64 * std::f64::consts::TAU;
                let r = 1. + RAGGED * draw.signed([j as f64, 3.]);
                let (x, y) = (length * t.cos() * r, breadth * t.sin() * r);
                Position::XY([
                    at[0] + x * along[0] - y * along[1],
                    at[1] + x * along[1] + y * along[0],
                ])
            })
            .collect();
        ring.push(ring[0]);
        Ok(Geometry::Polygon {
            coordinates: vec![ring],
        })
    }
}
