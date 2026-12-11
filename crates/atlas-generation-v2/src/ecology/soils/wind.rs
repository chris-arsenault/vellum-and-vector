//! What the wind laid: loess lifted from outwash plains, dry lake beds and desert, laid
//! as a sheet downwind of where it rose and thinning away from it.
//!
//! Each place the wind lifts dust from is a source. Its dust lies thickest at its
//! downwind edge — as thick as its silt and its fetch along the wind allow — and thins
//! by a third every `LOESS_DECAY_M` beyond, so the sheet reaches as far as that depth
//! stays above the two metres soils read as loess. The sheet is the source's plume
//! (`crate::forming::plume`): from points along its downwind edge the dust is carried
//! along the wind itself for that reach, spreading across it as it goes, so the sheet
//! runs downwind and bends where the wind turns. Dust stays where grass and woods hold
//! it — not on arid ground, which lets it blow on, nor on water — and covers its source
//! where that ground holds it. Sheets that meet are one.
use super::*;
use crate::forming::{plume, Carry};

/// How far dust spreads across the wind for each metre it is carried along it: a fifth.
const LOESS_SPREAD: f64 = 0.2;
/// How far apart dust sets out along a source's downwind edge, in its reach; its plumes
/// set out as wide as that, so neighbouring plumes join into one sheet.
const SEED_SPACING: f64 = 1. / 10.;

/// Metres downwind over which loess thins to about a third: the silt of a great outwash
/// plain or desert lies thick for some hundreds of kilometres beyond it.
const LOESS_DECAY_M: f64 = 200_000.;
/// Metres of loess laid just downwind of a broad source that gives all the dust it can.
const LOESS_EMIT_M: f64 = 20.;
/// Dust bare desert ground gives, against an outwash plain's one.
const DESERT_DUST: f64 = 0.4;
/// Metres of loess that make the ground's own deposit: thinner, it mixes into the soil
/// beneath.
pub(super) const LOESS_M: f64 = 2.;

/// A sheet of loess, the places it rose from and its depth at their edge.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoessSheet {
    pub id: Id,
    /// The places whose dust it is, and each one's ground.
    pub sources: Vec<Id>,
    pub source: Geometry,
    pub geometry: Geometry,
    /// Metres of loess at the sources' downwind edge.
    pub depth_m: f64,
}
impl LoessSheet {
    /// Metres of loess at `p`: the depth at the source's edge, thinning with distance
    /// from it.
    pub fn depth_at(&self, k: &dyn SpatialKernel, p: Position) -> Result<f64, String> {
        let at = Geometry::Point { coordinates: p };
        let gone = k.distance(&at, &self.source)?;
        Ok(self.depth_m * (-gone / LOESS_DECAY_M).exp())
    }
}
fn drying(a: &Atmosphere) -> f64 {
    a.demand_mm / a.annual_mm.max(1.)
}
/// How dry ground is for the wind to lift dust from it: nought where rain keeps pace
/// with what the air takes, one in desert.
fn dryness(a: &Atmosphere) -> f64 {
    ((drying(a) - 1.5) / 1.5).clamp(0., 1.)
}
/// A place the wind lifts dust from: its ground, the wind's heading over it, the depth it
/// lays at its downwind edge, how far that depth holds, and whether its own ground holds
/// the dust too — ground that is not arid lifts dust and keeps it.
struct Source {
    id: Id,
    ground: Geometry,
    heading: Point,
    depth_m: f64,
    reach_m: f64,
    holds: bool,
}
pub(super) struct Sheets<'a> {
    pub d: &'a Domain<'a>,
    pub natural: &'a NaturalRegions,
    /// The prevailing wind at a point, metres a second east and north.
    pub wind: &'a dyn Fn(Point) -> Result<Point, String>,
}
impl Sheets<'_> {
    /// The map's loess sheets; a refined map keeps its parent's, whose sources may lie
    /// beyond its edge, and adds none of its own where they lie.
    pub fn lay(&self, parent: Option<&[LoessSheet]>) -> Result<Vec<LoessSheet>, String> {
        let k = self.d.k;
        if let Some(parent) = parent {
            let mut kept = vec![];
            for s in parent {
                if let Some(g) = k
                    .overlay(&s.geometry, &self.d.outline, Overlay::Intersection)?
                    .and_then(atlas_map::regions::polygon)
                {
                    kept.push(LoessSheet {
                        geometry: g,
                        ..s.clone()
                    });
                }
            }
            return Ok(kept);
        }
        let Some(held) = self.held()? else {
            return Ok(vec![]);
        };
        let mut laid: Vec<(Source, Geometry)> = vec![];
        for place in self.natural.every_place() {
            if matches!(place, Place::Body(b) if self.natural.bodies[b].kind.water()) {
                continue;
            }
            let (g, _, id) = self.natural.shape(place);
            let Some(mut source) = self.source(g, self.natural.conditions(place), id)? else {
                continue;
            };
            source.holds = self.holds(place);
            if let Some(sheet) = self.plume(g, &source, &held)? {
                laid.push((source, sheet));
            }
        }
        self.sheets(laid)
    }
    /// The ground that holds dust: land that is not arid, less its waters.
    fn held(&self) -> Result<Option<Geometry>, String> {
        let k = self.d.k;
        let regions: Vec<Geometry> = (0..self.natural.regions.len())
            .filter(|&r| self.holds(Place::Region(r)))
            .map(|r| self.natural.regions[r].geometry.clone())
            .collect();
        let Some(land) = union(k, &regions)? else {
            return Ok(None);
        };
        let waters: Vec<Geometry> = self
            .natural
            .bodies
            .iter()
            .filter(|b| b.kind.water() && !b.kind.sea())
            .map(|b| b.geometry.clone())
            .collect();
        Ok(match union(k, &waters)? {
            Some(w) => k
                .overlay(&land, &w, Overlay::Difference)?
                .and_then(atlas_map::regions::polygon),
            None => Some(land),
        })
    }
    /// The sheet `source`'s dust lays on the ground that holds it: its plume from the
    /// downwind edge of its ground `g`, and that ground itself where it holds dust.
    fn plume(
        &self,
        g: &Geometry,
        source: &Source,
        held: &Geometry,
    ) -> Result<Option<Geometry>, String> {
        let k = self.d.k;
        let mesh_m = self.d.fidelity();
        let flow = |p: Point| Ok(heading((self.wind)(p)?));
        let carry = Carry {
            reach_m: source.reach_m,
            step_m: mesh_m,
            width_m: SEED_SPACING * source.reach_m,
            spread: LOESS_SPREAD,
        };
        let edge = self.d.edge(
            id_seed(self.d.lineage.own("loess sheets", "edges")),
            "loess sheets",
        );
        let starts = self.downwind(g, source)?;
        let mut shapes: Vec<Geometry> = vec![];
        if let Some(dust) = plume(k, &starts, &flow, carry, &edge)? {
            shapes.extend(
                k.overlay(&dust, held, Overlay::Intersection)?
                    .and_then(atlas_map::regions::polygon),
            );
        }
        if source.holds {
            shapes.push(g.clone());
        }
        union(k, &shapes)
    }
    /// The sheets laid, those that meet joined, each as deep as its deepest source and
    /// known by its first source.
    fn sheets(&self, laid: Vec<(Source, Geometry)>) -> Result<Vec<LoessSheet>, String> {
        let k = self.d.k;
        let bounds: Vec<Bounds> = laid
            .iter()
            .map(|(_, g)| k.bounds(g))
            .collect::<Result<_, _>>()?;
        let mut joins = Joins::new(laid.len());
        for i in 0..laid.len() {
            for j in i + 1..laid.len() {
                let (a, b) = (bounds[i], bounds[j]);
                if a.2 < b.0 || b.2 < a.0 || a.3 < b.1 || b.3 < a.1 {
                    continue;
                }
                if k.relation(
                    &laid[i].1,
                    &laid[j].1,
                    atlas_map::spatial::Predicate::Intersects,
                )? {
                    joins.join(i, j);
                }
            }
        }
        let mesh_m = self.d.fidelity();
        let mut out = vec![];
        for group in joins.groups(|_| true) {
            let mut ids: Vec<Id> = group.iter().map(|&i| laid[i].0.id).collect();
            ids.sort();
            let shapes: Vec<Geometry> = group.iter().map(|&i| laid[i].1.clone()).collect();
            let grounds: Vec<Geometry> = group.iter().map(|&i| laid[i].0.ground.clone()).collect();
            let joined = union(k, &shapes)?.and_then(|g| crate::forming::without_specks(g, mesh_m));
            let (Some(geometry), Some(source), Some(first)) =
                (joined, union(k, &grounds)?, ids.first())
            else {
                continue;
            };
            out.push(LoessSheet {
                id: self.d.lineage.own("loess sheet", &first.to_string()),
                sources: ids.clone(),
                source,
                geometry,
                depth_m: group.iter().map(|&i| laid[i].0.depth_m).fold(0., f64::max),
            });
        }
        Ok(out)
    }
    /// Place `id` as a source of dust, where it gives enough to lay a sheet: the depth at
    /// its downwind edge, as much as its silt and the stretch of it the wind crosses give,
    /// and how far that depth holds above the loess soils read.
    fn source(&self, g: &Geometry, c: &Conditions, id: Id) -> Result<Option<Source>, String> {
        let k = self.d.k;
        let dry = dryness(&c.air);
        let dust = c.laid.map_or(DESERT_DUST * dry, |d| d.item().dust_in(dry));
        if dust <= 0. {
            return Ok(None);
        }
        let middle = crate::spatial::xy(k.interior_position(g)?);
        let Some(heading) = heading((self.wind)(middle)?) else {
            return Ok(None);
        };
        let fetch = self.fetch(g, heading)?;
        let depth_m = LOESS_EMIT_M * dust * (1. - (-fetch / LOESS_DECAY_M).exp());
        if depth_m <= LOESS_M {
            return Ok(None);
        }
        Ok(Some(Source {
            id,
            ground: g.clone(),
            heading,
            depth_m,
            reach_m: LOESS_DECAY_M * (depth_m / LOESS_M).ln(),
            holds: false,
        }))
    }
    /// Whether dust stays on `place`: land that is not arid, nor water.
    fn holds(&self, place: Place) -> bool {
        let region = match place {
            Place::Region(r) => Some(r),
            Place::Body(b) => {
                let body = &self.natural.bodies[b];
                if body.kind.water() {
                    return false;
                }
                body.region.map(|r| r as usize)
            }
        };
        region.is_none_or(|r| self.natural.regions[r].character.wetness != Wetness::Arid)
    }
    /// The seeds of `source`'s sheet on the downwind edge of its ground `g`, a tenth of its
    /// reach apart.
    fn downwind(&self, g: &Geometry, source: &Source) -> Result<Vec<Point>, String> {
        let k = self.d.k;
        let step = self.d.fidelity();
        let [hx, hy] = source.heading;
        let Some(edge) = k.boundary(g)? else {
            return Ok(vec![]);
        };
        // The downwind edge: where a step along the wind leaves the ground.
        let points = crate::spatial::points_along(&edge, step);
        let probes: Vec<Position> = points
            .iter()
            .map(|p| Position::XY([p[0] + hx * step, p[1] + hy * step]))
            .collect();
        let leaves = k.covers_points(g, &probes)?;
        // A source that holds its dust sets out from just inside that edge, so the sheet
        // meets its ground; one that does not, from just beyond it.
        let by = if source.holds { -step } else { step };
        let mut out: Vec<Point> = vec![];
        for (p, inside) in points.into_iter().zip(leaves) {
            let at = [p[0] + hx * by, p[1] + hy * by];
            let apart =
                |q: &Point| (q[0] - at[0]).hypot(q[1] - at[1]) >= SEED_SPACING * source.reach_m;
            if !inside && out.iter().all(apart) {
                out.push(at);
            }
        }
        Ok(out)
    }
    /// Metres of a source the wind crosses: its extent along the wind.
    fn fetch(&self, g: &Geometry, heading: Point) -> Result<f64, String> {
        let k = self.d.k;
        let Some(edge) = k.boundary(g)? else {
            return Ok(0.);
        };
        let along: Vec<f64> = crate::spatial::points_along(&edge, self.d.fidelity())
            .into_iter()
            .map(|p| p[0] * heading[0] + p[1] * heading[1])
            .collect();
        let lo = along.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = along.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        Ok((hi - lo).max(0.))
    }
}
/// The unit vector the wind blows along, where it blows at all.
fn heading(w: Point) -> Option<Point> {
    let speed = w[0].hypot(w[1]);
    (speed > 0.1).then(|| [w[0] / speed, w[1] / speed])
}
