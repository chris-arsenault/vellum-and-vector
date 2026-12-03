//! The ground every ecology owner of a map stands on: the drainage stations sampled once
//! on the terrain, each with where it lies on its hillslope and how it drains. Water
//! is routed over the stations as over the ground, filling hollows to their spill, so
//! each station knows the drainage it reaches, how far below it that water stands and
//! how much ground drains through it.
use super::*;
use crate::hydrology::{Deposit, HydroClimate, StationGrid};
use crate::structure::Material;
use atlas_hpc::{BitSet, Direction, MultiKeyHeap};

/// What a station is: dry ground, ground a river runs through, a lake or the sea.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Water {
    Land,
    Channel,
    Lake,
    SaltLake,
    Sea,
}
/// What the water draining from a station reaches first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outlet {
    Sea,
    Lake,
    SaltLake,
    River,
    /// The edge of the map: the drainage continues beyond it.
    Edge,
}
/// What was laid on the ground at a station.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Laid {
    None,
    Alluvium,
    Fan,
    LakeBed,
    Till,
    Outwash,
    Shore,
}
fn laid(kind: Deposit) -> Laid {
    match kind {
        Deposit::None => Laid::None,
        Deposit::Alluvium => Laid::Alluvium,
        Deposit::Fan => Laid::Fan,
        Deposit::LakeBed => Laid::LakeBed,
        Deposit::Till => Laid::Till,
        Deposit::Outwash => Laid::Outwash,
    }
}
/// Water spreading inward from every outlet over the stations, lowest first: where each
/// station drains to, the level its hollow fills to, and the order the flood reached it.
struct Flood {
    toward: Vec<usize>,
    filled: Vec<f64>,
    order: Vec<usize>,
}
impl Flood {
    fn inward(&mut self, s: &Stations<'_>, height: &[f32], mut queue: MultiKeyHeap<1>) {
        let mut done = BitSet::new(self.filled.len());
        while let Some((q, [f])) = queue.pop() {
            let i = q as usize;
            if !done.add(i) {
                continue;
            }
            self.order.push(i);
            for &(j, _) in s.links(i) {
                let through = f64::from(height[j]).max(f);
                if !done.has(j) && through < self.filled[j] {
                    self.filled[j] = through;
                    self.toward[j] = i;
                    queue.push(j as u32, [through]);
                }
            }
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Landscape {
    pub grid: StationGrid,
    spacing: f64,
    seed: u64,
    world_width: Option<f64>,
    pub active: Vec<bool>,
    pub height: Vec<f32>,
    /// Signed metres to the coast: positive on land.
    pub coast: Vec<f32>,
    pub water: Vec<Water>,
    /// The steepest fall to a neighbour, metres a metre.
    pub slope: Vec<f32>,
    /// Metres the neighbours stand above a station on average: above nought in a
    /// hollow, below it on a crest.
    pub hollow: Vec<f32>,
    /// Square metres of ground that drain through a station.
    pub upslope: Vec<f32>,
    /// Metres a station stands above the water it drains to.
    pub relief: Vec<f32>,
    /// Metres along the drainage to that water.
    pub to_water: Vec<f32>,
    pub outlet: Vec<Outlet>,
    /// Metres a closed hollow holds below its spill.
    pub closed: Vec<f32>,
    pub rock: Vec<Material>,
    pub laid: Vec<Laid>,
    pub laid_m: Vec<f32>,
    /// Ground a river floods.
    pub floodplain: Vec<bool>,
}
impl Landscape {
    pub fn len(&self) -> usize {
        self.active.len()
    }
    pub fn is_empty(&self) -> bool {
        self.active.is_empty()
    }
    /// Whether a station is dry ground or ground a river crosses.
    pub fn land(&self, i: usize) -> bool {
        self.active[i] && matches!(self.water[i], Water::Land | Water::Channel)
    }
    pub fn spacing(&self) -> f64 {
        self.spacing
    }
    /// The station nearest `p`, if it is on this map.
    pub fn station(&self, p: Point) -> Option<usize> {
        let c = self.grid.around(p)?;
        let (i, _) = c.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1))?;
        self.active[i].then_some(i)
    }
    /// The stations of `d`'s map with the shape of its ground.
    pub(super) fn survey(d: &Domain<'_>) -> Result<Self, String> {
        let still = |_: Point, _: f64| Ok(HydroClimate::default());
        let hd = crate::hydrology::Domain::at_fidelity(
            d.k,
            d.terrain,
            d.fidelity(),
            d.detail.metric() || d.detail == Detail::City,
            d.lineage,
            &still,
        )?;
        let m = Mesh::sample(&hd, d.station_seed())?;
        let n = m.points.len();
        let mut land = Self {
            grid: m.grid(hd.wrap),
            spacing: hd.spacing,
            seed: d.station_seed(),
            world_width: hd.wrap,
            active: (0..n).map(|i| m.active.has(i)).collect(),
            height: m.sites.iter().map(|s| s.height as f32).collect(),
            coast: m.sites.iter().map(|s| s.coast as f32).collect(),
            water: m
                .sites
                .iter()
                .map(|s| {
                    if s.coast < 0. {
                        Water::Sea
                    } else {
                        Water::Land
                    }
                })
                .collect(),
            slope: vec![0.; n],
            hollow: vec![0.; n],
            upslope: vec![0.; n],
            relief: vec![0.; n],
            to_water: vec![0.; n],
            outlet: vec![Outlet::Edge; n],
            closed: vec![0.; n],
            rock: vec![Material::Shield; n],
            laid: vec![Laid::None; n],
            laid_m: vec![0.; n],
            floodplain: vec![false; n],
        };
        let frozen = land.clone();
        let s = Stations::over(d.k, &frozen, d.lineage, d.outline.clone())?;
        let mut level = vec![f64::NAN; n];
        for sup in d.supports(&[SupportKind::Lake]) {
            for i in s.covered(&sup.geometry)? {
                if land.water[i] == Water::Land {
                    land.water[i] = if sup.saline {
                        Water::SaltLake
                    } else {
                        Water::Lake
                    };
                    level[i] = sup.level_m.unwrap_or(f64::from(land.height[i]));
                }
            }
        }
        for sup in d.supports(&[SupportKind::River]) {
            for i in s.along(&sup.geometry) {
                if land.water[i] == Water::Land {
                    land.water[i] = Water::Channel;
                    level[i] = f64::from(land.height[i]);
                }
            }
        }
        land.route(&s, &level);
        land.shape(&s);
        land.ground(d, &s, &m.points)?;
        Ok(land)
    }
    /// Route water over the stations from every outlet inward, lowest spill first: each
    /// station drains to the neighbour the flood reached it from, so hollows fill to their
    /// spill and every route ends at water or the map's edge.
    fn route(&mut self, s: &Stations<'_>, level: &[f64]) {
        let n = self.len();
        let mut flood = Flood {
            toward: vec![usize::MAX; n],
            filled: vec![f64::INFINITY; n],
            order: Vec::with_capacity(n),
        };
        let mut queue = MultiKeyHeap::new([Direction::Ascending], Direction::Ascending);
        for i in (0..n).filter(|&i| self.active[i]) {
            let edge = s.m.edge(i) || s.links(i).len() < 8;
            if let Some((l, outlet)) = self.source(i, level, edge) {
                flood.filled[i] = l;
                self.outlet[i] = outlet;
                self.relief[i] = (f64::from(self.height[i]) - l).max(0.) as f32;
                queue.push(i as u32, [l]);
            }
        }
        flood.inward(s, &self.height, queue);
        let Flood {
            toward,
            filled,
            order,
        } = flood;
        for &i in &order {
            let j = toward[i];
            if j == usize::MAX {
                continue;
            }
            let step = s.distance(i, j);
            self.outlet[i] = self.outlet[j];
            let base = f64::from(self.height[j]) - f64::from(self.relief[j]);
            self.relief[i] = (f64::from(self.height[i]) - base).max(0.) as f32;
            self.to_water[i] = (f64::from(self.to_water[j]) + step) as f32;
            self.closed[i] = (filled[i] - f64::from(self.height[i])).max(0.) as f32;
        }
        let area = s.m.area() as f32;
        for &i in order.iter().rev() {
            if !self.land(i) {
                continue;
            }
            self.upslope[i] += area;
            let j = toward[i];
            if j != usize::MAX && self.land(j) {
                self.upslope[j] += self.upslope[i];
            }
        }
    }
    /// The water a station's drainage ends at, if it is water or the map's edge: the
    /// level that water stands at, and what it is.
    fn source(&self, i: usize, level: &[f64], edge: bool) -> Option<(f64, Outlet)> {
        match self.water[i] {
            Water::Sea => Some((0., Outlet::Sea)),
            Water::Lake => Some((level[i], Outlet::Lake)),
            Water::SaltLake => Some((level[i], Outlet::SaltLake)),
            Water::Channel => Some((level[i], Outlet::River)),
            Water::Land if edge => Some((f64::from(self.height[i]), Outlet::Edge)),
            Water::Land => None,
        }
    }
    /// Slope and hollowness from each station's neighbours on land.
    fn shape(&mut self, s: &Stations<'_>) {
        let ground: Vec<usize> = (0..self.len()).filter(|&i| self.land(i)).collect();
        for i in ground {
            let h = f64::from(self.height[i]);
            let (mut fall, mut sum, mut count) = (0f64, 0., 0.);
            for &(j, step) in s.links(i) {
                let hj = f64::from(self.height[j]).max(if self.land(j) { f64::MIN } else { 0. });
                fall = fall.max((h - hj) / step);
                if self.land(j) {
                    sum += hj;
                    count += 1.;
                }
            }
            self.slope[i] = fall.max(0.) as f32;
            self.hollow[i] = if count > 0. {
                (sum / count - h) as f32
            } else {
                0.
            };
        }
    }
    /// The rock under each station, and what water, ice and the sea laid on it.
    fn ground(&mut self, d: &Domain<'_>, s: &Stations<'_>, points: &[Point]) -> Result<(), String> {
        let rocks = crate::structure::ProvinceLocator::new(d.k, &d.terrain.structure.provinces)?
            .wrapping(d.terrain.coordinates());
        let materials: Vec<_> = d
            .terrain
            .structure
            .provinces
            .iter()
            .map(|p| p.material)
            .collect();
        let ground: Vec<usize> = (0..self.len()).filter(|&i| self.land(i)).collect();
        for i in ground {
            let p = points[i];
            if let Some(r) = rocks.at(p)? {
                self.rock[i] = materials[r];
            }
            // The thickest of what water and ice laid here.
            if let Some((kind, metres)) = d
                .deposits
                .iter()
                .filter_map(|field| field.deposit_at(p))
                .max_by(|a, b| a.1.total_cmp(&b.1))
            {
                self.laid_m[i] = metres as f32;
                self.laid[i] = laid(kind);
            }
        }
        self.laid_by_supports(d, s)
    }
    /// Floodplains, alluvium, till and shore deposits the earlier processes drew.
    fn laid_by_supports(&mut self, d: &Domain<'_>, s: &Stations<'_>) -> Result<(), String> {
        for sup in d.supports(&[
            SupportKind::Floodplain,
            SupportKind::Alluvium,
            SupportKind::GlacialTill,
            SupportKind::ShoreDeposit,
        ]) {
            let laid = match sup.kind {
                SupportKind::GlacialTill => Laid::Till,
                SupportKind::ShoreDeposit => Laid::Shore,
                _ => Laid::Alluvium,
            };
            for i in s.covered(&sup.geometry)? {
                if !self.land(i) {
                    continue;
                }
                if sup.kind == SupportKind::Floodplain {
                    self.floodplain[i] = true;
                }
                if self.laid[i] == Laid::None {
                    self.laid[i] = laid;
                    self.laid_m[i] = self.laid_m[i].max(2.);
                }
            }
        }
        Ok(())
    }
    /// The stations again, as a mesh to trace outlines and spread fronts on.
    pub(super) fn mesh(&self) -> Result<Mesh, String> {
        let mut m = Mesh::layout(
            self.grid.bounds,
            self.spacing,
            self.seed,
            self.grid.wrap.is_some(),
        )?;
        for (i, &on) in self.active.iter().enumerate() {
            if on {
                m.active.add(i);
                m.sites[i].height = f64::from(self.height[i]);
                m.sites[i].coast = f64::from(self.coast[i]);
            }
        }
        Ok(m)
    }
    pub(super) fn world_width(&self) -> Option<f64> {
        self.world_width
    }
    /// Level dry ground of `cols` by `rows` stations `spacing` metres apart, for tests to
    /// shape.
    #[cfg(test)]
    pub(super) fn flat(cols: usize, rows: usize, spacing: f64) -> Self {
        let n = cols * rows;
        Self {
            grid: StationGrid {
                bounds: Bounds(0., 0., cols as f64 * spacing, rows as f64 * spacing),
                cols,
                rows,
                wrap: None,
            },
            spacing,
            seed: 1,
            world_width: None,
            active: vec![true; n],
            height: vec![100.; n],
            coast: vec![50_000.; n],
            water: vec![Water::Land; n],
            slope: vec![0.01; n],
            hollow: vec![0.; n],
            upslope: vec![(spacing * spacing) as f32; n],
            relief: vec![20.; n],
            to_water: vec![1_000.; n],
            outlet: vec![Outlet::River; n],
            closed: vec![0.; n],
            rock: vec![Material::Sedimentary; n],
            laid: vec![Laid::None; n],
            laid_m: vec![0.; n],
            floodplain: vec![false; n],
        }
    }
}
