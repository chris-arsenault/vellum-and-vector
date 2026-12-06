//! Belts: ground inside a place that its place's own regime does not hold, because a
//! limit runs through the place along a height, a river or a coast. The treeline crosses
//! a range, wetter slopes stand above a desert, trees line a river through dry country,
//! heath and salt marsh fringe a coast. Each belt takes the form its limit gives it: the
//! ground above or below the height between two catena levels, a corridor as wide as the
//! water table keeps trees, a shore as deep as the sea's wind and salt reach.
//!
//! A belt's regime is drawn as its place's is, from what the belt's own ground admits, so
//! where a limit only weakens a regime chance may still keep the place's.
use super::admit::SEA_WIND_M;
use super::*;
use crate::forming::{corridor, level, shore, Contour, Edge};
use atlas_map::spatial::Overlay;

/// The flattest a valley floor reads, metres a metre: what keeps a river's wooded banks
/// from widening without end where a coarse map reads its floor as flat.
const FLATTEST_FLOOR: f64 = 1e-3;

/// Why a belt holds its ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Limit {
    /// Ground above the height between two catena levels.
    Above(usize),
    /// Ground below the height between two catena levels.
    Below(usize),
    River,
    Coast,
}
/// What belts are found from: the places, their regimes and sites, and how regimes are
/// weighed and drawn.
pub(super) struct Belting<'a> {
    pub d: &'a Domain<'a>,
    pub natural: &'a NaturalRegions,
    pub soils: &'a Soils,
    pub weighing: &'a Weighing<'a>,
    /// Each place's regime, where it was drawn from what its ground admits.
    pub drawn: &'a [Option<Habitat>],
    pub draw: &'a Chance,
    pub power: f64,
}
impl Belting<'_> {
    /// Every belt of the map's natural regions.
    pub fn belts(&self) -> Result<Vec<Patch<Regime>>, String> {
        let terrain = self.d.terrain.evaluator(self.d.k)?;
        let mesh_m = self.d.fidelity();
        let height = |p: Point| terrain.height(p, mesh_m);
        let mut coast: Option<Option<Geometry>> = None;
        let mut out = vec![];
        for r in 0..self.natural.regions.len() {
            let place = Place::Region(r);
            let Some(h) = self.drawn[r] else { continue };
            for (limit, l) in self.heights(place, h) {
                out.extend(self.height_belt(place, h, limit, l, &height)?);
            }
            out.extend(self.river_belt(place, h)?);
            if self.natural.conditions(place).coast_km > 0. {
                let band = match &coast {
                    Some(band) => band.clone(),
                    None => {
                        let band = self.coast_band()?;
                        coast = Some(band.clone());
                        band
                    }
                };
                if let Some(band) = band {
                    out.extend(self.coast_belt(place, h, &band, &height)?);
                }
            }
        }
        Ok(out)
    }
    /// The ground of catena level `l` as a site: its own air, soil, height and slope.
    fn level_site(&self, place: Place, l: usize) -> Option<Site> {
        let c = self.natural.conditions(place);
        let soil = self.soils.catena(self.natural, place).levels[l]?;
        let v = &c.catena[l];
        Some(Site {
            air: v.air,
            soil,
            height: v.height_m,
            slope: v.slope,
            relief: (v.height_m - c.low_m).max(0.),
            coast_m: c.coast_m(),
        })
    }
    /// The runs of catena levels, at the crest or at the floor, where trees stand when they
    /// do not on the place's dominant level, or fail where they stand there: each as the
    /// limit and the level the run's regime is read at.
    fn heights(&self, place: Place, h: Habitat) -> Vec<(Limit, usize)> {
        let Some(dominant) = self.soils.catena(self.natural, place).dominant_level() else {
            return vec![];
        };
        let trees = |l: usize| self.level_site(place, l).map(|s| s.treeless().is_none());
        let Some(here) = trees(dominant) else {
            return vec![];
        };
        let differs = |l: usize| trees(l).is_some_and(|t| t != here);
        let mut out = vec![];
        // The lowest level from which every level to the crest differs.
        let upper = (dominant + 1..5).find(|&u| (u..5).all(differs));
        if let Some(u) = upper {
            out.push((Limit::Above(u), (u + 4).div_ceil(2)));
        }
        // The highest level up to which every level from the floor differs.
        let lower = (0..dominant).rev().find(|&v| (0..=v).all(differs));
        if let Some(v) = lower {
            out.push((Limit::Below(v), v / 2));
        }
        out.retain(|_| !h.crafted());
        out
    }
    /// A belt above or below the height between two catena levels.
    fn height_belt(
        &self,
        place: Place,
        h: Habitat,
        limit: Limit,
        l: usize,
        height: &dyn Fn(Point) -> Result<f64, String>,
    ) -> Result<Option<Patch<Regime>>, String> {
        let Some(site) = self.level_site(place, l) else {
            return Ok(None);
        };
        let Some(regime) = self.regime(place, &site, l as f64 + 1.)? else {
            return Ok(None);
        };
        if regime == h {
            return Ok(None);
        }
        let c = self.natural.conditions(place);
        let (at, above) = match limit {
            Limit::Above(u) => (c.level_floor_m(u), true),
            Limit::Below(v) => (c.level_floor_m(v + 1), false),
            _ => return Ok(None),
        };
        let (g, _, id) = self.natural.shape(place);
        let contour = Contour {
            level: at,
            above,
            mesh_m: self.d.fidelity(),
        };
        let edge = Edge::of_map(id_seed(id), "biome belts", self.d.fidelity());
        let Some(ground) = level(self.d.k, g, height, contour, &edge)? else {
            return Ok(None);
        };
        self.patch(place, regime, &site, ground, limit)
    }
    /// Trees along the rivers of a place too dry for them, as far from each river as the
    /// water table keeps its banks wet enough.
    fn river_belt(&self, place: Place, h: Habitat) -> Result<Option<Patch<Regime>>, String> {
        let Some(dominant) = self.soils.catena(self.natural, place).dominant_level() else {
            return Ok(None);
        };
        let dry = self
            .level_site(place, dominant)
            .is_some_and(|s| s.treeless() == Some(RegimeCause::TooDry));
        let Some(floor) = self.level_site(place, 0).filter(|_| dry) else {
            return Ok(None);
        };
        let bank = Site {
            relief: 0.,
            ..floor
        };
        let reach_m = bank.wooded_above_water_m();
        if bank.treeless().is_some() || reach_m <= 0. {
            return Ok(None);
        }
        let Some(regime) = self.regime(place, &bank, 10.)? else {
            return Ok(None);
        };
        if regime == h || !regime.wooded() {
            return Ok(None);
        }
        let k = self.d.k;
        let (g, _, id) = self.natural.shape(place);
        let edge = Edge::of_map(id_seed(id), "wooded banks", self.d.fidelity());
        let across_m = reach_m / floor.slope.max(FLATTEST_FLOOR);
        let mut banks = vec![];
        for river in self.d.supports(&[SupportKind::River]) {
            if !k.relation(
                &river.geometry,
                g,
                atlas_map::spatial::Predicate::Intersects,
            )? {
                continue;
            }
            let width = 0.5 * river.width_m + across_m;
            banks.extend(corridor(k, &river.geometry, &|_, _| width, &edge)?);
        }
        let Some(banks) = union(k, &banks)? else {
            return Ok(None);
        };
        let Some(ground) = k
            .overlay(&banks, g, Overlay::Intersection)?
            .and_then(atlas_map::regions::polygon)
        else {
            return Ok(None);
        };
        self.patch(place, regime, &bank, ground, Limit::River)
    }
    /// The land's coastal band, as deep as the sea's wind reaches.
    fn coast_band(&self) -> Result<Option<Geometry>, String> {
        let k = self.d.k;
        let regions: Vec<Geometry> = self
            .natural
            .regions
            .iter()
            .map(|r| r.geometry.clone())
            .collect();
        let Some(land) = union(k, &regions)? else {
            return Ok(None);
        };
        let seed = id_seed(self.d.lineage.own("coastal belts", "edges"));
        let edge = Edge::of_map(seed, "coastal belts", self.d.fidelity());
        shore(k, &land, &|_, _| SEA_WIND_M, true, &edge)
    }
    /// Heath or salt marsh along a place's coast, where the coast admits it and the place's
    /// own regime is another: heath as deep as the sea's wind, salt marsh on its floor.
    fn coast_belt(
        &self,
        place: Place,
        h: Habitat,
        band: &Geometry,
        height: &dyn Fn(Point) -> Result<f64, String>,
    ) -> Result<Option<Patch<Regime>>, String> {
        let Some(floor) = self.level_site(place, 0) else {
            return Ok(None);
        };
        let shore_site = Site {
            coast_m: 0.,
            ..floor
        };
        let Some(regime) = self.regime(place, &shore_site, 20.)? else {
            return Ok(None);
        };
        if regime == h || !matches!(regime, Habitat::CoastalHeath | Habitat::SaltMarsh) {
            return Ok(None);
        }
        let k = self.d.k;
        let (g, _, id) = self.natural.shape(place);
        let Some(mut ground) = k
            .overlay(band, g, Overlay::Intersection)?
            .and_then(atlas_map::regions::polygon)
        else {
            return Ok(None);
        };
        if regime == Habitat::SaltMarsh {
            let c = self.natural.conditions(place);
            let contour = Contour {
                level: c.level_floor_m(1),
                above: false,
                mesh_m: self.d.fidelity(),
            };
            let edge = Edge::of_map(id_seed(id), "salt marsh", self.d.fidelity());
            let Some(floor_ground) = level(k, &ground, height, contour, &edge)? else {
                return Ok(None);
            };
            ground = floor_ground;
        }
        self.patch(place, regime, &shore_site, ground, Limit::Coast)
    }
    /// The regime drawn for a belt of `place` from what `site` admits.
    fn regime(&self, place: Place, site: &Site, key: f64) -> Result<Option<Habitat>, String> {
        let (_, _, id) = self.natural.shape(place);
        let options = self.weighing.options(place, site)?;
        Ok(drawn(
            &options,
            self.power,
            self.draw.about(&id.to_bytes()).unit([key, 0.]),
        ))
    }
    /// A belt's record: its regime, why it holds, its ground's climate; drawn where the
    /// regime is a figure, or where trees stand against the limit of the place around
    /// them, and the ground is at least the map's least region.
    fn patch(
        &self,
        place: Place,
        habitat: Habitat,
        site: &Site,
        geometry: Geometry,
        limit: Limit,
    ) -> Result<Option<Patch<Regime>>, String> {
        let (_, _, place_id) = self.natural.shape(place);
        let id = Id::v5(
            place_id,
            format!("belt {limit:?} {}", class_name(habitat)).as_bytes(),
        );
        let km2 = self.d.k.area(&geometry)? / 1e6;
        let Place::Region(r) = place else {
            return Ok(None);
        };
        let around = self.drawn[r];
        let against = habitat.wooded() && !around.is_some_and(Habitat::wooded);
        let a = &site.air;
        Ok(Some(Patch {
            id,
            source: Some(place_id),
            geometry,
            pinned: false,
            value: Regime {
                habitat,
                cause: habitat.cause(site, false),
                summer_c: a.summer_c().round(),
                winter_c: a.winter_c().round(),
                rain_mm: a.annual_mm.round(),
                water: (site.water() * 100.).round() / 100.,
                dry_season: (a.seasonal_contrast * 100.).round() / 100.,
                shown: (habitat.figure() || against) && km2 >= self.natural.least_km2,
            },
            scale_m: self.d.fidelity(),
            seed: id_seed(id),
        }))
    }
}
