//! Declarative civilization catalogues and off-lattice ground reading.
//!
//! Five focused catalogues (`folk`, `ways`, `devotion`, `goods`, `places`) separate
//! physical/cultural facts from generation algorithms, paired with [`GroundReader`] which
//! evaluates any map point off published `NaturalRegions`, `Biomes`, `Cover`, `Wildlife`,
//! `Magic`, and `WaterNetwork` with zero `StationGrid` or `Country::survey` reads.
pub mod devotion;
pub mod folk;
pub mod goods;
pub mod places;
#[cfg(test)]
mod tests;
pub mod ways;

use crate::{
    crafts::{Craft, LandscapeKind, Magic},
    ecology::{
        Biomes, Cover, Habitat, NaturalRegion, NaturalRegions, Place, Places, Relief, SupportKind,
        Warmth, Wetness, Wildlife,
    },
    hydrology::WaterNetwork,
    spatial::{xy, Point},
};
use atlas_map::{
    spatial::{AreaMask, SpatialKernel},
    Bounds, Geometry, Position,
};
use serde::{Deserialize, Serialize};
use std::rc::Rc;

/// The ways people get their living from the land.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Living {
    Cultivation,
    Herding,
    Fishing,
    Foraging,
    Fungal,
}

impl Living {
    pub const ALL: [Self; 5] = [
        Self::Cultivation,
        Self::Herding,
        Self::Fishing,
        Self::Foraging,
        Self::Fungal,
    ];

    /// People a square kilometre of the best ground for this way of living feeds.
    pub fn density_km2(self) -> f64 {
        match self {
            Self::Cultivation => 70.,
            Self::Herding => 8.,
            Self::Fishing => 15.,
            Self::Foraging => 1.,
            Self::Fungal => 45.,
        }
    }
}

/// How a link of the travel graph is crossed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Land,
    River,
    Sea,
    Door,
}

/// The seven magical crafts in fixed array-slot order.
pub const CRAFTS: [Craft; 7] = [
    Craft::Fire,
    Craft::Aurora,
    Craft::Pressure,
    Craft::Salt,
    Craft::Greenwood,
    Craft::Veil,
    Craft::Hallowed,
];

pub fn craft_slot(c: Craft) -> usize {
    CRAFTS.iter().position(|&k| k == c).unwrap_or(0)
}

/// Smoothstep: 0 below `low`, 1 above `high`, cubic Hermite between; falling when `low > high`.
pub fn smooth(low: f64, high: f64, x: f64) -> f64 {
    let t = ((x - low) / (high - low)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// Off-lattice environmental summary at a point or natural-region place.
#[derive(Clone, Copy, Debug)]
pub struct PointGround {
    pub relief: Relief,
    pub warmth: Warmth,
    pub wetness: Wetness,
    pub mean_c: f64,
    pub winter_c: f64,
    pub moisture: f64,
    pub height_m: f64,
    pub slope: f64,
    pub woodland: f64,
    pub soil_fertility: f64,
    pub shore: f64,
    pub river_access: f64,
    pub floodplain: f64,
    pub lake: f64,
    pub habitat: Option<Habitat>,
    /// Presence (0..=1) of each craft in `CRAFTS` order.
    pub crafts: [f64; 7],
    /// True inside formed `Wildlife::dangerous` polygons or `Magic` `WildZone`s.
    pub hard_unpeopled: bool,
}

impl Default for PointGround {
    fn default() -> Self {
        Self {
            relief: Relief::Plain,
            warmth: Warmth::Temperate,
            wetness: Wetness::Humid,
            mean_c: 14.,
            winter_c: 4.,
            moisture: 0.65,
            height_m: 150.,
            slope: 0.02,
            woodland: 0.35,
            soil_fertility: 0.6,
            shore: 0.,
            river_access: 0.,
            floodplain: 0.,
            lake: 0.,
            habitat: None,
            crafts: [0.; 7],
            hard_unpeopled: false,
        }
    }
}

impl PointGround {
    /// Coarse ground summary from a [`NaturalRegion`]'s precomputed conditions.
    pub fn from_region(r: &NaturalRegion) -> Self {
        let c = &r.conditions;
        let crafts = crafts_from_supports(&c.crafts);
        let woodland = match (r.character.wetness, r.character.relief) {
            (_, Relief::Ice) => 0.,
            (Wetness::Humid, _) => 0.65,
            (Wetness::SemiArid, _) => 0.18,
            (Wetness::Arid, _) => 0.02,
        };
        let shore = if c.coast_km > 0. {
            (c.coast_km / (c.coast_km + 200.)).clamp(0.15, 1.)
        } else {
            0.
        };
        let air_moisture = c.air.moisture();
        let has_air = c.air.annual_mm > 0. || c.air.mean_c != 0.;
        let moisture = if air_moisture > 0. || c.air.annual_mm > 0. {
            air_moisture
        } else {
            match r.character.wetness {
                Wetness::Humid => 0.85,
                Wetness::SemiArid => 0.35,
                Wetness::Arid => 0.05,
            }
        };
        let mean_c = if has_air {
            c.air.mean_c
        } else {
            match r.character.warmth {
                Warmth::Polar => -8.,
                Warmth::Boreal => 4.,
                Warmth::Temperate => 14.,
                Warmth::Tropical => 26.,
            }
        };
        let winter_c = if has_air {
            c.air.winter_c()
        } else {
            mean_c - 8.
        };
        Self {
            relief: r.character.relief,
            warmth: r.character.warmth,
            wetness: r.character.wetness,
            mean_c,
            winter_c,
            moisture,
            height_m: c.height_m,
            slope: c.slope,
            woodland,
            soil_fertility: (0.4
                + 0.5 * c.floodplain.min(0.5)
                + 0.2 * (c.laid_m / 2.).clamp(0., 1.))
            .min(1.),
            shore,
            river_access: (c.floodplain * 2.5).clamp(0., 1.),
            floodplain: c.floodplain,
            lake: c.lake,
            habitat: None,
            crafts,
            hard_unpeopled: false,
        }
    }
}

fn crafts_from_supports(supports: &[(SupportKind, f64)]) -> [f64; 7] {
    let mut out = [0.0_f64; 7];
    for &(kind, share) in supports {
        let craft = match kind {
            SupportKind::Fire => Some(Craft::Fire),
            SupportKind::Aurora => Some(Craft::Aurora),
            SupportKind::Pressure => Some(Craft::Pressure),
            SupportKind::Salt => Some(Craft::Salt),
            SupportKind::Greenwood => Some(Craft::Greenwood),
            SupportKind::Veil => Some(Craft::Veil),
            _ => None,
        };
        if let Some(c) = craft {
            let slot = craft_slot(c);
            out[slot] = out[slot].max(share.clamp(0., 1.));
        }
    }
    out
}

struct PreparedZone {
    bounds: Bounds,
    mask: Rc<dyn AreaMask>,
}

struct PreparedCraft {
    bounds: Bounds,
    mask: Rc<dyn AreaMask>,
    slot: usize,
    strength: f64,
}

/// Fast off-lattice ground evaluator precomputed per [`NaturalRegions`] place (`Region`
/// and `Body`), plus prepared masks for hard unpeopled zones (`Wildlife::dangerous` and
/// `Magic` `WildZone`), local magic landscapes, and navigable rivers.
pub struct GroundReader<'a> {
    places: Places<'a>,
    region_count: usize,
    place_ground: Vec<PointGround>,
    unpeopled: Vec<PreparedZone>,
    craft_zones: Vec<PreparedCraft>,
    river_bounds: Vec<(Bounds, Point, Point)>,
}

/// Borrowed upstream layers read by [`GroundReader`].
pub struct GroundInputs<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub natural: &'a NaturalRegions,
    pub biomes: Option<&'a Biomes>,
    pub cover: Option<&'a Cover>,
    pub wildlife: Option<&'a Wildlife>,
    pub magic: &'a Magic<'a>,
    pub water: &'a WaterNetwork,
}

impl<'a> GroundReader<'a> {
    pub fn new(inputs: &GroundInputs<'a>) -> Result<Self, String> {
        let k = inputs.kernel;
        let natural = inputs.natural;
        let biomes = inputs.biomes;
        let cover = inputs.cover;
        let wildlife = inputs.wildlife;
        let magic = inputs.magic;
        let water = inputs.water;
        let places = natural.places(k)?;
        let region_count = natural.regions.len();
        let total = region_count + natural.bodies.len();
        let mut place_ground = Vec::with_capacity(total);
        for (ri, r) in natural.regions.iter().enumerate() {
            let mut g = PointGround::from_region(r);
            enrich_place(&mut g, ri, biomes, cover);
            place_ground.push(g);
        }
        for (bi, b) in natural.bodies.iter().enumerate() {
            let mut g = PointGround {
                height_m: b.conditions.height_m,
                slope: b.conditions.slope,
                mean_c: b.conditions.air.mean_c,
                winter_c: b.conditions.air.winter_c(),
                moisture: b.conditions.air.moisture(),
                floodplain: b.conditions.floodplain,
                lake: b.conditions.lake,
                crafts: crafts_from_supports(&b.conditions.crafts),
                ..Default::default()
            };
            enrich_place(&mut g, region_count + bi, biomes, cover);
            place_ground.push(g);
        }
        let unpeopled = build_unpeopled_zones(k, wildlife, magic)?;
        let craft_zones = build_craft_zones(k, magic)?;
        let river_bounds = collect_navigable_river_segments(water);
        Ok(Self {
            places,
            region_count,
            place_ground,
            unpeopled,
            craft_zones,
            river_bounds,
        })
    }

    /// Evaluate the ground at `p`. Returns `None` outside any natural region/body (open sea).
    pub fn at(&self, p: Point) -> Result<Option<PointGround>, String> {
        let Some(place) = self.places.at(p)? else {
            return Ok(None);
        };
        let idx = match place {
            Place::Region(i) => i,
            Place::Body(b) => self.region_count + b,
        };
        let mut g = self.place_ground.get(idx).copied().unwrap_or_default();
        if self.in_unpeopled(p)? {
            g.hard_unpeopled = true;
        }
        self.apply_local_crafts(p, &mut g)?;
        if g.river_access < 0.8 && self.near_navigable_river(p, 25_000.) {
            g.river_access = g.river_access.max(0.85);
        }
        Ok(Some(g))
    }

    pub fn region_ground(&self, region_idx: usize) -> PointGround {
        self.place_ground
            .get(region_idx)
            .copied()
            .unwrap_or_default()
    }

    fn in_unpeopled(&self, p: Point) -> Result<bool, String> {
        let mut pt: Option<Geometry> = None;
        for z in &self.unpeopled {
            if p[0] >= z.bounds.0 && p[0] <= z.bounds.2 && p[1] >= z.bounds.1 && p[1] <= z.bounds.3
            {
                let g = pt.get_or_insert(Geometry::Point {
                    coordinates: Position::XY(p),
                });
                if z.mask.covers(g)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn apply_local_crafts(&self, p: Point, g: &mut PointGround) -> Result<(), String> {
        let mut pt: Option<Geometry> = None;
        for z in &self.craft_zones {
            if p[0] >= z.bounds.0 && p[0] <= z.bounds.2 && p[1] >= z.bounds.1 && p[1] <= z.bounds.3
            {
                let geom = pt.get_or_insert(Geometry::Point {
                    coordinates: Position::XY(p),
                });
                if z.mask.covers(geom)? {
                    g.crafts[z.slot] = g.crafts[z.slot].max(z.strength);
                }
            }
        }
        Ok(())
    }

    fn near_navigable_river(&self, p: Point, radius: f64) -> bool {
        let r2 = radius * radius;
        self.river_bounds.iter().any(|&(b, a, c)| {
            p[0] >= b.0 - radius
                && p[0] <= b.2 + radius
                && p[1] >= b.1 - radius
                && p[1] <= b.3 + radius
                && point_seg_dist2(p, a, c) <= r2
        })
    }
}

fn enrich_place(g: &mut PointGround, idx: usize, biomes: Option<&Biomes>, cover: Option<&Cover>) {
    if let Some(h) = biomes.and_then(|b| b.places.get(idx)).copied().flatten() {
        g.habitat = Some(h);
    }
    if let Some(stand) = cover.and_then(|c| c.places.get(idx)).copied().flatten() {
        g.woodland = stand.woodland.clamp(0., 1.);
    }
}

fn build_unpeopled_zones(
    k: &dyn SpatialKernel,
    wildlife: Option<&Wildlife>,
    magic: &Magic<'_>,
) -> Result<Vec<PreparedZone>, String> {
    let mut zones = vec![];
    if let Some(wl) = wildlife {
        for d in &wl.dangerous {
            zones.push(PreparedZone {
                bounds: k.bounds(&d.geometry)?,
                mask: k.prepare_area(&d.geometry)?,
            });
        }
    }
    for ls in magic.landscapes() {
        if ls.kind == LandscapeKind::WildZone {
            zones.push(PreparedZone {
                bounds: k.bounds(&ls.geometry)?,
                mask: k.prepare_area(&ls.geometry)?,
            });
        }
    }
    Ok(zones)
}

fn build_craft_zones(
    k: &dyn SpatialKernel,
    magic: &Magic<'_>,
) -> Result<Vec<PreparedCraft>, String> {
    let mut zones = vec![];
    for ls in magic.landscapes() {
        if ls.kind == LandscapeKind::WildZone {
            continue;
        }
        zones.push(PreparedCraft {
            bounds: k.bounds(&ls.geometry)?,
            mask: k.prepare_area(&ls.geometry)?,
            slot: craft_slot(ls.craft()),
            strength: ls.strength.clamp(0.25, 1.0),
        });
    }
    Ok(zones)
}

fn collect_navigable_river_segments(water: &WaterNetwork) -> Vec<(Bounds, Point, Point)> {
    let mut segs = vec![];
    for r in &water.reaches {
        if r.depth_m < 1.4 {
            continue;
        }
        for path in crate::spatial::trace_paths(&r.geometry) {
            for w in path.windows(2) {
                let (a, b) = (xy(w[0]), xy(w[1]));
                segs.push((
                    Bounds(
                        a[0].min(b[0]),
                        a[1].min(b[1]),
                        a[0].max(b[0]),
                        a[1].max(b[1]),
                    ),
                    a,
                    b,
                ));
            }
        }
    }
    segs
}

fn point_seg_dist2(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0. {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0., 1.)
    } else {
        0.
    };
    let (px, py) = (a[0] + t * dx, a[1] + t * dy);
    (p[0] - px).powi(2) + (p[1] - py).powi(2)
}
