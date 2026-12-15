//! A refined region's coasts: reaches drawn for their causes, shaped by their forms.
//!
//! Each coastline of the parent is cut into reaches along its whole length, from its
//! first vertex, so every region refined from one parent cuts it the same way and a
//! reach keeps one identity across them. Each reach takes the form its causes favour:
//! the great cold the shore knew, the height behind it, the margin's origin, and the form of the
//! parent's reach it refines, whose finer forms it is drawn among. The part of each
//! coastline inside the region is then shaped by its reaches' forms in the band of
//! lengths the parent could not show, inside a fence along the region's edge, so the
//! coast leaves the region where the parent's did and nothing crosses into a neighbour.
use super::coast_form::{CoastForm, CoastGround, Margin, Wonder, Wonders, COAST_FORMS};
use super::{polygons, CoastControls, Continents, LandOrigin, Landmass};
use crate::chance::Chance;
use crate::elevation::Evaluator;
use crate::figures::Figured;
use crate::past::GreatCold;
use crate::scale::{ScaleContext, WorldFrame};
use crate::spatial::{edge_distance, smooth, xy, Boundary, LineIndex, Point};
use crate::structure::{Province, ProvinceLocator};
use atlas_catalogue::Closed;
use atlas_chance::profile::{
    shape, Character, Course, Fence, Realization, Segments, Setting, Stretch,
};
use atlas_map::{spatial::SpatialKernel, Bounds, Geometry, Id, Position};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// A reach is about this many of its parent's finest lengths long.
const REACH_SPAN: f64 = 24.;
/// Spread of the log of a reach's length about that.
const REACH_SPREAD: f64 = 0.4;

/// What a region knows of the causes of its coasts, read from its parent.
pub trait CoastCauses {
    /// Sea-level air of the world's last great cold at `p`, in degrees, where the map
    /// lies on a globe.
    fn cold(&self, p: Point) -> Option<f64>;
    /// The ground height at `p` in metres, where it is known.
    fn height(&self, p: Point) -> Result<Option<f64>, String>;
    /// The bearing the parent's rock grain runs along at `p`, if it has one.
    fn grain(&self, p: Point) -> Result<Option<f64>, String>;
    /// The wonders the parent's crafts work at `p`; none where its crafts are not known.
    fn wonders(&self, _p: Point) -> Result<Wonders, String> {
        Ok(Wonders::default())
    }
}

/// Where a parent's crafts remake its shores: the ground of each wonder and how strongly
/// it works there.
pub struct CraftShores {
    envelopes: atlas_map::spatial::BoundsIndex,
    areas: Vec<std::rc::Rc<dyn atlas_map::spatial::AreaMask>>,
    grounds: Vec<(Wonder, f64)>,
    /// A wrapping world's west edge and width: points beyond it are brought round into it.
    wrap: Option<(f64, f64)>,
}
impl CraftShores {
    pub fn new(
        k: &dyn SpatialKernel,
        grounds: &[(Wonder, &Geometry, f64)],
        world: WorldFrame,
    ) -> Result<Self, String> {
        let mut envelopes = atlas_map::spatial::BoundsIndex::default();
        let mut areas = Vec::with_capacity(grounds.len());
        for (_, geometry, _) in grounds {
            envelopes.push(k.bounds(geometry)?);
            areas.push(k.prepare_area(geometry)?);
        }
        Ok(Self {
            envelopes,
            areas,
            grounds: grounds
                .iter()
                .map(|&(w, _, s)| (w, s.clamp(0., 1.)))
                .collect(),
            wrap: world.width().map(|w| (world.bounds.0, w)),
        })
    }
    /// The strongest of each wonder whose ground holds `p`.
    pub fn at(&self, mut p: Point) -> Result<Wonders, String> {
        if let Some((west, width)) = self.wrap {
            p[0] = west + (p[0] - west).rem_euclid(width);
        }
        let here = Geometry::Point {
            coordinates: Position::XY(p),
        };
        let mut out = Wonders::default();
        for i in self.envelopes.query(Bounds(p[0], p[1], p[0], p[1])) {
            if self.areas[i].covers(&here)? {
                let (wonder, strength) = self.grounds[i];
                let slot = match wonder {
                    Wonder::Steam => &mut out.steam,
                    Wonder::Breach => &mut out.breach,
                    Wonder::Crystal => &mut out.crystal,
                };
                *slot = slot.max(strength);
            }
        }
        Ok(out)
    }
}

/// The causes a region reads from its parent's ground and rock, and the world's frame.
pub struct ParentCauses<'a> {
    pub world: WorldFrame,
    pub great_cold: &'a GreatCold,
    pub terrain: Evaluator<'a>,
    pub provinces: &'a [Arc<Province>],
    pub locator: ProvinceLocator<'a>,
    /// The length the parent's heights are read at.
    pub fidelity: f64,
    /// Where the parent's crafts remake its shores, if the parent has its crafts.
    pub crafts: Option<CraftShores>,
}
impl CoastCauses for ParentCauses<'_> {
    fn cold(&self, p: Point) -> Option<f64> {
        let g = self.world.geography?;
        Some(self.great_cold.air_c(g.latitude(self.world.bounds, p[1])))
    }
    fn height(&self, p: Point) -> Result<Option<f64>, String> {
        self.terrain.height(p, self.fidelity).map(Some)
    }
    fn grain(&self, p: Point) -> Result<Option<f64>, String> {
        Ok(self.locator.at(p)?.map(|i| self.provinces[i].bearing))
    }
    fn wonders(&self, p: Point) -> Result<Wonders, String> {
        self.crafts
            .as_ref()
            .map_or(Ok(Wonders::default()), |c| c.at(p))
    }
}

/// The causes a world's coasts are drawn for, before its rock and relief exist.
pub struct WorldCauses<'a> {
    pub world: WorldFrame,
    pub great_cold: &'a GreatCold,
}
impl CoastCauses for WorldCauses<'_> {
    fn cold(&self, p: Point) -> Option<f64> {
        let g = self.world.geography?;
        Some(self.great_cold.air_c(g.latitude(self.world.bounds, p[1])))
    }
    fn height(&self, _: Point) -> Result<Option<f64>, String> {
        Ok(None)
    }
    fn grain(&self, _: Point) -> Result<Option<f64>, String> {
        Ok(None)
    }
}

/// What coasts are shaped with.
pub struct CoastContext<'a> {
    /// The seed reaches are drawn from, with the identity of their landmass, so every
    /// region refined with one seed cuts and draws a coast alike.
    pub world_seed: u64,
    /// The authored coast roughness: how strongly forms show; the default shows them as
    /// written.
    pub roughness: f64,
    pub scale: ScaleContext,
    /// The longest length coasts are shaped at. What is longer is kept as given: for a
    /// region, the finest length its parent shows; for a world, what its growth made.
    pub coarsest_m: f64,
    pub causes: &'a dyn CoastCauses,
}

/// Blended physical generator weights and shore orientation around a coastal point.
#[derive(Clone, Copy, Debug)]
pub struct ShoreMargin {
    pub lowland: f64,
    pub cliff: f64,
    pub fjord: f64,
    pub skerry: f64,
    pub ria: f64,
    pub dalmatian: f64,
    pub barrier: f64,
    pub reef: f64,
    pub breach: f64,
    pub tangent_rad: f64,
}

impl Default for ShoreMargin {
    fn default() -> Self {
        Self {
            lowland: 1.0,
            cliff: 0.0,
            fjord: 0.0,
            skerry: 0.0,
            ria: 0.0,
            dalmatian: 0.0,
            barrier: 0.0,
            reef: 0.0,
            breach: 0.0,
            tangent_rad: 0.0,
        }
    }
}

/// The reaches of a set of landmasses, indexed to find the form a point's shore takes.
pub struct ShoreForms {
    index: LineIndex,
    lowland: Vec<f64>,
    forms: Vec<CoastForm>,
    strike_2x: Vec<[f64; 2]>,
}
impl ShoreForms {
    pub fn of(land: &Continents) -> Self {
        let reaches: Vec<&CoastReach> = land.land.iter().flat_map(|m| &m.reaches).collect();
        let mut lines = Vec::new();
        let mut strike_2x = Vec::with_capacity(reaches.len());
        for (owner, r) in reaches.iter().enumerate() {
            let tag = Id(owner as u128);
            let mut c2_acc = 0.0_f64;
            let mut s2_acc = 0.0_f64;
            for w in r.course.windows(2) {
                let dx = w[1][0] - w[0][0];
                let dy = w[1][1] - w[0][1];
                let len = dx.hypot(dy);
                if len > 1e-6 {
                    lines.push((tag, w[0], w[1]));
                    let ang2 = 2.0 * dy.atan2(dx);
                    c2_acc += len * ang2.cos();
                    s2_acc += len * ang2.sin();
                }
            }
            let norm = c2_acc.hypot(s2_acc);
            if norm > 1e-6 {
                strike_2x.push([c2_acc / norm, s2_acc / norm]);
            } else {
                strike_2x.push([1.0, 0.0]);
            }
        }
        Self {
            index: LineIndex::new(lines),
            lowland: reaches.iter().map(|r| r.form.item().lowland).collect(),
            forms: reaches.iter().map(|r| r.form).collect(),
            strike_2x,
        }
    }
    /// How far the lowland ramp of the shore near `p` reaches, smoothly blended across
    /// neighbouring reaches so transitions between cliffed/fjord shores and coastal plains
    /// never cast razor-sharp Voronoi bisector seams inland.
    pub fn lowland(&self, p: Point, start: f64, reach: f64) -> f64 {
        self.margin_at(p, start, reach).lowland
    }

    /// Smoothly blended physical coastal-generator shares and shoreline tangent around `p`.
    pub fn margin_at(&self, p: Point, start: f64, reach: f64) -> ShoreMargin {
        if self.lowland.is_empty() {
            return ShoreMargin::default();
        }
        let Some((nearest_id, d0)) = self.index.nearest(p) else {
            return ShoreMargin::default();
        };
        if d0 > reach {
            return ShoreMargin::default();
        }
        let blend_r = (d0 * 1.55 + 0.38 * start).min(reach).max(d0 + 1.);
        let span_d = (blend_r - d0).max(1.);
        let mut out = ShoreMargin {
            lowland: 0.0,
            ..ShoreMargin::default()
        };
        let mut den = 0.0_f64;
        let mut c2 = 0.0_f64;
        let mut s2 = 0.0_f64;

        let mut accum = |idx: usize, w: f64| {
            out.lowland += w * self.lowland[idx];
            let [sc, ss] = self.strike_2x[idx];
            c2 += w * sc;
            s2 += w * ss;
            match self.forms[idx] {
                CoastForm::Cliffed | CoastForm::Crystalline => out.cliff += w,
                CoastForm::HeadlandAndBay | CoastForm::SteamFractured => {
                    out.cliff += 0.55 * w;
                    out.ria += 0.30 * w;
                }
                CoastForm::Fjord => out.fjord += w,
                CoastForm::SkerryStrandflat => out.skerry += w,
                CoastForm::Ria => out.ria += w,
                CoastForm::Dalmatian => out.dalmatian += w,
                CoastForm::BarrierAndLagoon => out.barrier += w,
                CoastForm::ReefFringed => out.reef += w,
                CoastForm::Breached => out.breach += w,
            }
            den += w;
        };

        let mut any_hit = false;
        for (id, d, _, _) in self.index.sections(p, blend_r) {
            let idx = id.0 as usize;
            if idx < self.lowland.len() {
                let w = smooth(1. - ((d.abs() - d0).max(0.) / span_d).clamp(0., 1.));
                if w > 0. {
                    accum(idx, w);
                    any_hit = true;
                }
            }
        }
        if !any_hit {
            let idx = (nearest_id.0 as usize).min(self.lowland.len() - 1);
            accum(idx, 1.0);
        }
        let inv = 1.0 / den.max(1e-9);
        out.lowland *= inv;
        out.cliff *= inv;
        out.fjord *= inv;
        out.skerry *= inv;
        out.ria *= inv;
        out.dalmatian *= inv;
        out.barrier *= inv;
        out.reef *= inv;
        out.breach *= inv;
        out.tangent_rad = 0.5 * s2.atan2(c2);

        if d0 > 0.7 * reach {
            let fade = smooth(((reach - d0) / (0.3 * reach).max(1.)).clamp(0., 1.));
            out.lowland = 1. + fade * (out.lowland - 1.);
            out.cliff *= fade;
            out.fjord *= fade;
            out.skerry *= fade;
            out.ria *= fade;
            out.dalmatian *= fade;
            out.barrier *= fade;
            out.reef *= fade;
            out.breach *= fade;
        }
        out
    }
}

/// A stretch of one landmass's coast with one form, and the causes it was drawn for.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CoastReach {
    #[serde(with = "crate::store::compact_id")]
    pub id: Id,
    pub form: CoastForm,
    /// The coarser reach this one refines.
    #[serde(default)]
    pub parent: Option<Id>,
    pub cause: CoastGround,
    /// The coastline it covers, as its parent drew it.
    pub course: Vec<Point>,
}

/// Where a coastline lies among the landmasses: the landmass, its polygon and the ring.
#[derive(Clone, Copy)]
struct Place {
    mass: usize,
    part: usize,
    ring: usize,
}

/// A landmass's polygons, each a list of rings.
type Parts = Vec<Vec<Vec<Position>>>;

/// One coastline of a landmass being refined: its points, densified near the region,
/// their distance along it, and where it runs inside the region.
struct Line {
    place: Place,
    points: Vec<Point>,
    arcs: Vec<f64>,
    total: f64,
    /// Runs of consecutive points inside the region, as (first, count); a run may
    /// wrap past the last point. One run of every point is the whole closed line.
    runs: Vec<(usize, usize)>,
}

impl Line {
    fn closed_whole(&self) -> bool {
        self.runs.len() == 1 && self.runs[0].1 == self.points.len()
    }
    fn at(&self, s: f64) -> (Point, Point) {
        let s = s.rem_euclid(self.total);
        let i = self.arcs.partition_point(|&a| a <= s).max(1) - 1;
        let n = self.points.len();
        let (a, b) = (self.points[i], self.points[(i + 1) % n]);
        let span = if i + 1 < n {
            self.arcs[i + 1] - self.arcs[i]
        } else {
            self.total - self.arcs[i]
        };
        let t = if span > 0. {
            (s - self.arcs[i]) / span
        } else {
            0.
        };
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = d[0].hypot(d[1]).max(1e-9);
        ([a[0] + d[0] * t, a[1] + d[1] * t], [-d[1] / l, d[0] / l])
    }
    /// The points between two distances along the line.
    fn between(&self, from: f64, to: f64) -> Vec<Point> {
        let n = self.points.len();
        let mut out = vec![self.at(from).0];
        for i in 0..n {
            let mut s = self.arcs[i];
            if s < from {
                s += self.total;
            }
            if s > from && s < to {
                out.push(self.points[i]);
            }
        }
        out.push(self.at(to).0);
        out
    }
}

fn signed_area(ring: &[Point]) -> f64 {
    let n = ring.len();
    (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.
}

/// The ring's points without the closing repeat, turned to keep land on the left: an
/// outer ring counter-clockwise, a hole clockwise.
fn land_left(ring: &[Position], outer: bool) -> Vec<Point> {
    let mut points: Vec<Point> = ring.iter().map(|p| xy(*p)).collect();
    if points.len() > 1 && points.first() == points.last() {
        points.pop();
    }
    if (signed_area(&points) > 0.) != outer {
        points.reverse();
    }
    points
}

/// A water ring as a fence: land stays outside an outer ring and inside a hole.
pub(super) fn sea_left(ring: &[Position], outer: bool) -> Fence {
    Fence {
        points: land_left(ring, !outer),
        closed: true,
    }
}

fn closed(points: &[Point]) -> Vec<Position> {
    let mut ring: Vec<Position> = points.iter().map(|p| Position::XY(*p)).collect();
    if let Some(&first) = ring.first() {
        ring.push(first);
    }
    ring
}

/// The cuts of a line of length `total` into reaches, from its start.
fn reaches_along(total: f64, mean: f64, chance: Chance) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::new();
    let mut s = 0.;
    for i in 0.. {
        if s >= total {
            break;
        }
        let length = mean * (REACH_SPREAD * chance.nth(i).bell([0., 0.])).exp();
        out.push((s, (s + length).min(total)));
        s += length;
    }
    if out.len() > 1 && out[out.len() - 1].1 - out[out.len() - 1].0 < mean / 2. {
        let last = out.pop().map_or(total, |r| r.1);
        if let Some(r) = out.last_mut() {
            r.1 = last;
        }
    }
    out
}

/// The region's edge as fences, keeping what is inside on their left.
fn fences(frame: Bounds, boundary: Option<&Boundary>) -> Result<Vec<Fence>, String> {
    let Some(b) = boundary else {
        let Bounds(w, s, e, n) = frame;
        return Ok(vec![Fence {
            points: vec![[w, s], [e, s], [e, n], [w, n]],
            closed: true,
        }]);
    };
    let mut out = Vec::new();
    for poly in polygons(&b.geometry)? {
        for (i, ring) in poly.iter().enumerate() {
            out.push(Fence {
                points: land_left(ring, i == 0),
                closed: true,
            });
        }
    }
    Ok(out)
}

fn margin(origin: &LandOrigin) -> Margin {
    match origin {
        LandOrigin::Continental => Margin::Continental,
        LandOrigin::Rifted { .. } => Margin::Rifted,
        LandOrigin::ShelfChain { .. } => Margin::ShelfChain,
        LandOrigin::OceanicIsland { .. } => Margin::OceanicIsland,
    }
}

/// The parent's reaches on one landmass, indexed to find the one a point lies along.
struct ParentReaches<'a> {
    reaches: &'a [CoastReach],
    index: Segments,
}
impl<'a> ParentReaches<'a> {
    fn of(mass: &'a Landmass) -> Self {
        Self {
            reaches: &mass.reaches,
            index: Segments::of(mass.reaches.iter().map(|r| (&r.course[..], false))),
        }
    }
    fn nearest(&self, p: Point, start: f64) -> Option<&'a CoastReach> {
        if self.reaches.is_empty() {
            return None;
        }
        let (_, s) = self.index.nearest_widening(p, start, f64::MAX, |_| false)?;
        self.reaches.get(s.owner)
    }
}

/// A reach drawn for a line: its record and what shapes it.
struct Drawn {
    from: f64,
    to: f64,
    reach: CoastReach,
    grain: Option<f64>,
}

impl Continents {
    /// These coastlines shaped inside `frame` and, if given, its irregular `boundary`,
    /// each reach by its form, between the scale's finest length and `coarsest_m`.
    /// Nothing crosses `fixed`: water and land that must stay as they are.
    #[expect(
        clippy::too_many_arguments,
        reason = "Shaping reads the frame, its footprint, the fixed water and land, the map's own field seed and the reaches' context; none derives from another"
    )]
    pub(super) fn shape_coasts(
        &self,
        kernel: &dyn SpatialKernel,
        frame: Bounds,
        boundary: Option<&Boundary>,
        fixed: Vec<Fence>,
        seed: u64,
        cx: &CoastContext<'_>,
    ) -> Result<Self, String> {
        let finest = cx.scale.detail_m.max(8.);
        let spacing = finest / 2.;
        let coarsest = cx.coarsest_m.max(4. * finest);
        let inside = |p: Point| -> Result<bool, String> {
            Ok(match boundary {
                Some(b) => b.inside_distance(p)? > spacing,
                None => edge_distance(frame, p) > spacing,
            })
        };
        let near = Bounds(
            frame.0 - coarsest,
            frame.1 - coarsest,
            frame.2 + coarsest,
            frame.3 + coarsest,
        );
        let mut fences = fences(frame, boundary)?;
        fences.extend(fixed);
        let mut lines: Vec<Line> = Vec::new();
        for (m, mass) in self.land.iter().enumerate() {
            if !crate::spatial::intersects(kernel.bounds(&mass.geometry)?, frame) {
                continue;
            }
            for (part, poly) in polygons(&mass.geometry)?.iter().enumerate() {
                for (ring, positions) in poly.iter().enumerate() {
                    let given = land_left(positions, ring == 0);
                    if mass.pinned {
                        fences.push(Fence {
                            points: given,
                            closed: true,
                        });
                        continue;
                    }
                    lines.push(line(
                        Place {
                            mass: m,
                            part,
                            ring,
                        },
                        &given,
                        near,
                        spacing,
                        &inside,
                    )?);
                }
            }
        }
        let strength = cx.roughness / CoastControls::default().roughness;
        let characters: Vec<Character> = CoastForm::ALL
            .iter()
            .map(|f| f.item().character(strength))
            .collect();
        let mut drawn: Vec<Vec<Drawn>> = Vec::with_capacity(lines.len());
        for l in &lines {
            drawn.push(self.draw_reaches(l, cx)?);
        }
        let mut courses = Vec::new();
        let mut owners = Vec::new();
        for (li, l) in lines.iter().enumerate() {
            for (ri, &(first, count)) in l.runs.iter().enumerate() {
                let n = l.points.len();
                let points: Vec<Point> = (0..count).map(|o| l.points[(first + o) % n]).collect();
                let whole = l.closed_whole();
                let start = l.arcs[first];
                let length = if whole {
                    l.total
                } else {
                    let end = l.arcs[(first + count - 1) % n];
                    (end - start).rem_euclid(l.total)
                };
                let mut stretches = Vec::new();
                for d in &drawn[li] {
                    for shift in [0., l.total, -l.total] {
                        let (from, to) = (d.from + shift - start, d.to + shift - start);
                        if to > 0. && from < length {
                            stretches.push(Stretch {
                                from,
                                to,
                                character: &characters[d.reach.form as usize],
                                realization: Realization::new(
                                    Chance::for_seed(cx.world_seed, "coast.reach.character")
                                        .about(&d.reach.id.to_bytes()),
                                ),
                                grain: d.grain,
                            });
                        }
                    }
                }
                courses.push(Course {
                    points,
                    closed: whole,
                    stretches,
                });
                owners.push((li, ri));
            }
        }
        let setting = Setting {
            finest,
            coarsest,
            blend: coarsest,
            field: Chance::for_seed(seed, "coast.regional.field"),
        };
        let shaped = shape(&courses, &fences, &setting);
        self.assemble(kernel, &lines, drawn, &owners, shaped)
    }

    /// Shape a newly articulated island oval by [`COAST_FORMS`] up to its own short-axis
    /// radius (`cx.coarsest_m`), recording its [`CoastReach`]es so finer child maps refine
    /// its shores continuously through [`Self::shape_coasts`].
    pub(super) fn shape_island(
        kernel: &dyn SpatialKernel,
        mass: Arc<Landmass>,
        frame: Bounds,
        boundary: Option<&Boundary>,
        seed: u64,
        cx: &CoastContext<'_>,
    ) -> Result<Arc<Landmass>, String> {
        let polys = polygons(&mass.geometry)?;
        let mut total_perim = 0.0_f64;
        let mut min_minor_r = cx.coarsest_m;
        for poly in polys {
            if let Some(outer) = poly.first() {
                let pts = land_left(outer, true);
                let perim: f64 = (0..pts.len())
                    .map(|i| {
                        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                        (b[0] - a[0]).hypot(b[1] - a[1])
                    })
                    .sum();
                let area = signed_area(&pts).abs();
                if perim > 1.0 && area > 1.0 {
                    // Hydraulic minor half-width `~ 2 * area / perim` keeps inlet motifs smaller than thin keys/forks!
                    let minor_r = (1.75 * area / perim).max(12.0);
                    min_minor_r = min_minor_r.min(minor_r);
                    total_perim += perim;
                }
            }
        }
        let eff_coarsest = cx.coarsest_m.min(min_minor_r);
        let finest = cx
            .scale
            .detail_m
            .max(eff_coarsest / 28.)
            .max(total_perim / 240.)
            .max(8.);
        let spacing = finest / 2.;
        let coarsest = eff_coarsest.max(finest);
        let inside = |p: Point| -> Result<bool, String> {
            Ok(match boundary {
                Some(b) => b.inside_distance(p)? > spacing,
                None => edge_distance(frame, p) > spacing,
            })
        };
        let near = Bounds(
            frame.0 - coarsest,
            frame.1 - coarsest,
            frame.2 + coarsest,
            frame.3 + coarsest,
        );
        let single = Self {
            land: vec![mass.clone()],
            islands: Default::default(),
        };
        let mut lines = Vec::new();
        for (part, poly) in polygons(&mass.geometry)?.iter().enumerate() {
            for (ring, positions) in poly.iter().enumerate() {
                let given = land_left(positions, ring == 0);
                lines.push(line(
                    Place {
                        mass: 0,
                        part,
                        ring,
                    },
                    &given,
                    near,
                    spacing,
                    &inside,
                )?);
            }
        }
        if lines.is_empty() {
            return Ok(mass);
        }
        let local_cx = CoastContext {
            coarsest_m: eff_coarsest,
            ..*cx
        };
        let mut drawn = Vec::with_capacity(lines.len());
        for l in &lines {
            drawn.push(single.draw_reaches(l, &local_cx)?);
        }
        if eff_coarsest < 2. * finest || lines.iter().all(|l| l.runs.is_empty()) {
            return Ok(Arc::new(Landmass {
                reaches: drawn.into_iter().flatten().map(|d| d.reach).collect(),
                ..(*mass).clone()
            }));
        }
        let strength = cx.roughness / CoastControls::default().roughness;
        let characters: Vec<Character> = CoastForm::ALL
            .iter()
            .map(|f| f.item().character(strength))
            .collect();
        let fences = fences(frame, boundary)?;
        let mut courses = Vec::new();
        let mut owners = Vec::new();
        for (li, l) in lines.iter().enumerate() {
            for (ri, &(first, count)) in l.runs.iter().enumerate() {
                let n = l.points.len();
                let points: Vec<Point> = (0..count).map(|o| l.points[(first + o) % n]).collect();
                let whole = l.closed_whole();
                let start = l.arcs[first];
                let length = if whole {
                    l.total
                } else {
                    let end = l.arcs[(first + count - 1) % n];
                    (end - start).rem_euclid(l.total)
                };
                let mut stretches = Vec::new();
                for d in &drawn[li] {
                    for shift in [0., l.total, -l.total] {
                        let (from, to) = (d.from + shift - start, d.to + shift - start);
                        if to > 0. && from < length {
                            stretches.push(Stretch {
                                from,
                                to,
                                character: &characters[d.reach.form as usize],
                                realization: Realization::new(
                                    Chance::for_seed(cx.world_seed, "coast.reach.character")
                                        .about(&d.reach.id.to_bytes()),
                                ),
                                grain: d.grain,
                            });
                        }
                    }
                }
                courses.push(Course {
                    points,
                    closed: whole,
                    stretches,
                });
                owners.push((li, ri));
            }
        }
        let setting = Setting {
            finest,
            coarsest: eff_coarsest,
            blend: eff_coarsest,
            field: Chance::for_seed(seed, "coast.regional.field"),
        };
        let shaped = shape(&courses, &fences, &setting);
        let mut assembled = single.assemble(kernel, &lines, drawn, &owners, shaped)?;
        Ok(assembled.land.pop().unwrap_or(mass))
    }

    /// Cut a line into reaches and draw the form of each that reaches the region.
    fn draw_reaches(&self, l: &Line, cx: &CoastContext<'_>) -> Result<Vec<Drawn>, String> {
        let mass = &self.land[l.place.mass];
        let parents = ParentReaches::of(mass);
        let chance = Chance::for_seed(cx.world_seed, "coast.reach")
            .about(&mass.id.to_bytes())
            .nth(l.place.part as i32)
            .about(&(l.place.ring as u32).to_le_bytes());
        let mut out = Vec::new();
        let in_region = |from: f64, to: f64| {
            l.runs.iter().any(|&(first, count)| {
                let n = l.points.len();
                let a = l.arcs[first];
                let b = a + if count == n {
                    l.total
                } else {
                    (l.arcs[(first + count - 1) % n] - a).rem_euclid(l.total)
                };
                [0., l.total, -l.total]
                    .iter()
                    .any(|shift| to + shift > a && from + shift < b)
            })
        };
        let cuts = reaches_along(l.total, REACH_SPAN * cx.coarsest_m, chance);
        for (i, &(from, to)) in cuts.iter().enumerate() {
            if !in_region(from, to) {
                continue;
            }
            let (mid, inland) = l.at((from + to) / 2.);
            let behind = |d: f64| [mid[0] + inland[0] * d, mid[1] + inland[1] * d];
            let mut relief: Option<f64> = None;
            for d in [1., 2., 4.] {
                if let Some(h) = cx.causes.height(behind(d * cx.coarsest_m))? {
                    relief = Some(relief.map_or(h, |r: f64| r.max(h)));
                }
            }
            let parent = parents.nearest(mid, cx.coarsest_m);
            let grain = cx.causes.grain(behind(cx.coarsest_m))?;
            // The shore runs across its inland direction; grain along it is concordant.
            let along = inland[1].atan2(inland[0]) + std::f64::consts::FRAC_PI_2;
            // A wonder working anywhere along the reach remakes it.
            let mut wonders = Wonders::default();
            for p in [l.at(from).0, mid, l.at(to).0] {
                let w = cx.causes.wonders(p)?;
                wonders = Wonders {
                    steam: wonders.steam.max(w.steam),
                    breach: wonders.breach.max(w.breach),
                    crystal: wonders.crystal.max(w.crystal),
                };
            }
            let cause = CoastGround {
                cold_c: cx.causes.cold(mid),
                relief_m: relief,
                concordance: grain.map(|g| (g - along).cos().powi(2)),
                margin: margin(&mass.origin),
                parent: parent.map(|r| r.form),
                wonders,
            };
            let key = [i as f64, 0.];
            let Some(item) = chance.item(&COAST_FORMS, key, &cause) else {
                continue;
            };
            let within = parent.map_or(mass.id, |r| r.id);
            let id = Id::v5(
                within,
                &[l.place.part as u64, l.place.ring as u64, i as u64]
                    .iter()
                    .flat_map(|v| v.to_le_bytes())
                    .collect::<Vec<_>>(),
            );
            out.push(Drawn {
                from,
                to,
                grain,
                reach: CoastReach {
                    id,
                    form: item.entry.key,
                    parent: parent.map(|r| r.id),
                    cause,
                    course: l.between(from, to),
                },
            });
        }
        Ok(out)
    }

    /// Put each landmass back together from its shaped lines and new islands.
    fn assemble(
        &self,
        kernel: &dyn SpatialKernel,
        lines: &[Line],
        drawn: Vec<Vec<Drawn>>,
        owners: &[(usize, usize)],
        shaped: atlas_chance::profile::Shaped,
    ) -> Result<Self, String> {
        let mut by_line: Vec<Vec<Option<Vec<Point>>>> =
            lines.iter().map(|l| vec![None; l.runs.len()]).collect();
        for (course, &(li, ri)) in shaped.courses.into_iter().zip(owners) {
            by_line[li][ri] = Some(course);
        }
        let mut islands: Vec<Parts> = vec![Vec::new(); self.land.len()];
        for body in shaped.bodies {
            let (li, _) = owners[body.course];
            islands[lines[li].place.mass].push(vec![closed(&body.ring)]);
        }
        let mut reaches: Vec<Vec<CoastReach>> = vec![Vec::new(); self.land.len()];
        for (li, d) in drawn.into_iter().enumerate() {
            reaches[lines[li].place.mass].extend(d.into_iter().map(|d| d.reach));
        }
        let mut rebuilt: Vec<Option<Parts>> = vec![None; self.land.len()];
        for (li, l) in lines.iter().enumerate() {
            let parts = rebuilt[l.place.mass].get_or_insert_with(|| {
                polygons(&self.land[l.place.mass].geometry)
                    .map(|p| p.to_vec())
                    .unwrap_or_default()
            });
            parts[l.place.part][l.place.ring] = closed(&relink(l, &by_line[li]));
        }
        let mut land = Vec::with_capacity(self.land.len());
        for (m, mass) in self.land.iter().enumerate() {
            let Some(mut parts) = rebuilt[m].take() else {
                land.push(mass.clone());
                continue;
            };
            parts.append(&mut islands[m]);
            let shape = Geometry::MultiPolygon { coordinates: parts };
            match kernel.canonical(&shape) {
                Ok(geometry) => land.push(Arc::new(Landmass {
                    geometry,
                    reaches: std::mem::take(&mut reaches[m]),
                    ..(**mass).clone()
                })),
                Err(_) => land.push(mass.clone()),
            }
        }
        Ok(Self {
            land,
            islands: self.islands.clone(),
        })
    }
}

/// The line with each run inside the region replaced by its shaped course.
fn relink(l: &Line, shaped: &[Option<Vec<Point>>]) -> Vec<Point> {
    if l.closed_whole() {
        return shaped[0].clone().unwrap_or_else(|| l.points.clone());
    }
    let n = l.points.len();
    let mut skip = vec![false; n];
    let mut starts = vec![None; n];
    for (ri, &(first, count)) in l.runs.iter().enumerate() {
        for o in 0..count {
            skip[(first + o) % n] = true;
        }
        starts[first] = Some(ri);
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        if let Some(ri) = starts[i] {
            match &shaped[ri] {
                Some(course) => out.extend_from_slice(course),
                None => {
                    let (first, count) = l.runs[ri];
                    out.extend((0..count).map(|o| l.points[(first + o) % n]));
                }
            }
        } else if !skip[i] {
            out.push(l.points[i]);
        }
    }
    out
}

/// A coastline densified where it comes near the region, with its runs inside it.
fn line(
    place: Place,
    given: &[Point],
    near: Bounds,
    spacing: f64,
    inside: &dyn Fn(Point) -> Result<bool, String>,
) -> Result<Line, String> {
    let n = given.len();
    let mut points = Vec::with_capacity(n);
    for i in 0..n {
        let (a, b) = (given[i], given[(i + 1) % n]);
        points.push(a);
        let box_ab = Bounds(
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[0].max(b[0]),
            a[1].max(b[1]),
        );
        if crate::spatial::intersects(box_ab, near) {
            let steps = ((b[0] - a[0]).hypot(b[1] - a[1]) / spacing).ceil() as usize;
            for k in 1..steps {
                let t = k as f64 / steps as f64;
                points.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            }
        }
    }
    let mut arcs = Vec::with_capacity(points.len());
    let mut s = 0.;
    for (i, &p) in points.iter().enumerate() {
        if i > 0 {
            let q: Point = points[i - 1];
            s += (p[0] - q[0]).hypot(p[1] - q[1]);
        }
        arcs.push(s);
    }
    let last = points[points.len() - 1];
    let total = s + (points[0][0] - last[0]).hypot(points[0][1] - last[1]);
    let flags = points
        .iter()
        .map(|&p| {
            let b = Bounds(p[0], p[1], p[0], p[1]);
            if crate::spatial::intersects(b, near) {
                inside(p)
            } else {
                Ok(false)
            }
        })
        .collect::<Result<Vec<bool>, String>>()?;
    let m = points.len();
    let runs = if flags.iter().all(|&f| f) {
        vec![(0, m)]
    } else {
        let mut runs = Vec::new();
        let start = flags.iter().position(|&f| !f).unwrap_or(0);
        let mut current: Option<(usize, usize)> = None;
        for o in 1..=m {
            let i = (start + o) % m;
            match (flags[i], current.as_mut()) {
                (true, Some(run)) => run.1 += 1,
                (true, None) => current = Some((i, 1)),
                (false, _) => {
                    if let Some(run) = current.take().filter(|r| r.1 >= 2) {
                        runs.push(run);
                    }
                }
            }
        }
        if let Some(run) = current.filter(|r| r.1 >= 2) {
            runs.push(run);
        }
        runs
    };
    Ok(Line {
        place,
        points,
        arcs,
        total,
        runs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scale::{Quality, Scale};
    use atlas_spatial::geometry::NativeGeos;

    /// Causes read from simple rules of position, as a parent would give them.
    struct Plain {
        latitude: f64,
        relief: f64,
    }
    impl CoastCauses for Plain {
        fn cold(&self, _: Point) -> Option<f64> {
            Some(GreatCold::default().air_c(self.latitude))
        }
        fn height(&self, _: Point) -> Result<Option<f64>, String> {
            Ok(Some(self.relief))
        }
        fn grain(&self, _: Point) -> Result<Option<f64>, String> {
            Ok(Some(0.3))
        }
    }

    fn mass(name: &str, ring: &[[f64; 2]]) -> Arc<Landmass> {
        let mut ring: Vec<Position> = ring.iter().map(|p| Position::XY(*p)).collect();
        ring.push(ring[0]);
        Arc::new(Landmass {
            id: Id::from_name(name),
            origin: LandOrigin::Rifted {
                axis: Geometry::LineString {
                    coordinates: vec![Position::xy(0., 0.), Position::xy(1., 1.)],
                },
                half_opening: 0.5,
            },
            geometry: Geometry::Polygon {
                coordinates: vec![ring],
            },
            pinned: false,
            reaches: Vec::new(),
        })
    }

    fn refine(
        parent: &Continents,
        frame: Bounds,
        causes: &dyn CoastCauses,
        seed: u64,
    ) -> Continents {
        let scale = Scale {
            quality: Quality::Standard,
            level: 1,
            adaptive: None,
        };
        let context = CoastContext {
            world_seed: 11,
            roughness: CoastControls::default().roughness,
            scale: ScaleContext::of(frame, scale, None, true, Some(2_000.)),
            coarsest_m: 2_000.,
            causes,
        };
        let k = NativeGeos::new(0.01).unwrap();
        parent.region(&k, frame, None, seed, &context).unwrap()
    }

    fn rings(c: &Continents) -> Vec<Vec<Point>> {
        c.land
            .iter()
            .flat_map(|m| polygons(&m.geometry).unwrap().to_vec())
            .flatten()
            .map(|r| r.iter().map(|p| xy(*p)).collect())
            .collect()
    }

    fn length(ring: &[Point]) -> f64 {
        ring.windows(2)
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .sum()
    }

    fn forms(c: &Continents) -> Vec<CoastForm> {
        c.land
            .iter()
            .flat_map(|m| m.reaches.iter().map(|r| r.form))
            .collect()
    }

    const FRAME: Bounds = Bounds(0., 0., 40_000., 40_000.);

    /// A landmass whose east coast runs through the region, north to south.
    fn mainland() -> Continents {
        Continents {
            land: vec![mass(
                "mainland",
                &[
                    [-60_000., -60_000.],
                    [20_000., -60_000.],
                    [20_000., 100_000.],
                    [-60_000., 100_000.],
                ],
            )],
            ..Default::default()
        }
    }

    /// The forms drawn for every reach of the mainland's whole coast.
    fn drawn_forms(causes: &Plain, world_seed: u64) -> Vec<CoastForm> {
        let parent = mainland();
        let context = CoastContext {
            world_seed,
            roughness: CoastControls::default().roughness,
            scale: ScaleContext::of(FRAME, Scale::default(), None, true, Some(2_000.)),
            coarsest_m: 2_000.,
            causes,
        };
        let ring = land_left(&polygons(&parent.land[0].geometry).unwrap()[0][0], true);
        let everywhere = Bounds(-1e6, -1e6, 1e6, 1e6);
        let l = line(
            Place {
                mass: 0,
                part: 0,
                ring: 0,
            },
            &ring,
            everywhere,
            1_000.,
            &|_| Ok(true),
        )
        .unwrap();
        parent
            .draw_reaches(&l, &context)
            .unwrap()
            .into_iter()
            .map(|d| d.reach.form)
            .collect()
    }

    #[test]
    fn cold_high_ground_gives_fjords_and_warm_low_ground_barriers() {
        let share = |f: &[CoastForm], form| {
            f.iter().filter(|&&x| x == form).count() as f64 / f.len() as f64
        };
        let mut cold = Vec::new();
        let mut warm = Vec::new();
        for seed in 1..5 {
            cold.extend(drawn_forms(
                &Plain {
                    latitude: 64.,
                    relief: 1_200.,
                },
                seed,
            ));
            warm.extend(drawn_forms(
                &Plain {
                    latitude: 28.,
                    relief: 10.,
                },
                seed,
            ));
        }
        assert!(cold.len() > 20, "{}", cold.len());
        assert!(share(&cold, CoastForm::Fjord) > 0.55, "{cold:?}");
        assert!(share(&warm, CoastForm::BarrierAndLagoon) > 0.6, "{warm:?}");
        assert_eq!(share(&warm, CoastForm::Fjord), 0.);
    }

    #[test]
    fn the_refined_coast_gains_detail_and_leaves_the_region_where_the_parents_did() {
        let parent = mainland();
        let refined = refine(
            &parent,
            FRAME,
            &Plain {
                latitude: 64.,
                relief: 1_200.,
            },
            5,
        );
        let before = rings(&parent);
        let after = rings(&refined);
        // The 40 km of coast inside the region gains at least half its length again.
        let gained = length(&after[0]) - length(&before[0]);
        assert!(gained > 20_000., "{gained}");
        // Outside the region the coast is the parent's: every point of the refined
        // mainland beyond the frame lies on the parent's line.
        for p in &after[0] {
            if !crate::spatial::contains(FRAME, *p) {
                assert!(
                    (p[0] - 20_000.).abs() < 1.
                        || p[0] < -59_999.
                        || p[1].abs() > 59_999. && p[1] < 0.
                        || p[1] > 99_999.,
                    "{p:?}"
                );
            }
        }
    }

    #[test]
    fn neighbouring_landmasses_never_meet() {
        let parent = Continents {
            land: vec![
                mass(
                    "west",
                    &[
                        [-60_000., -60_000.],
                        [19_000., -60_000.],
                        [19_000., 100_000.],
                        [-60_000., 100_000.],
                    ],
                ),
                mass(
                    "east",
                    &[
                        [21_000., -60_000.],
                        [100_000., -60_000.],
                        [100_000., 100_000.],
                        [21_000., 100_000.],
                    ],
                ),
            ],
            ..Default::default()
        };
        for seed in 1..4 {
            let refined = refine(
                &parent,
                FRAME,
                &Plain {
                    latitude: 64.,
                    relief: 1_200.,
                },
                seed,
            );
            let k = NativeGeos::new(0.01).unwrap();
            let shared = k
                .intersection_areas(
                    &refined.land[0].geometry,
                    &[refined.land[1].geometry.clone()],
                )
                .unwrap();
            assert!(shared[0] < 1., "seed {seed}: {}", shared[0]);
        }
    }

    #[test]
    fn a_nested_region_draws_among_its_parent_reach_children() {
        let world = mainland();
        let causes = Plain {
            latitude: 28.,
            relief: 10.,
        };
        let region = refine(&world, FRAME, &causes, 7);
        assert!(forms(&region)
            .iter()
            .all(|&f| f != CoastForm::Fjord && f != CoastForm::SkerryStrandflat));
        // Under cold high ground a nested region still follows the warm reaches above it:
        // no fjord is among their children.
        let inner = Bounds(10_000., 10_000., 30_000., 30_000.);
        let nested = refine(
            &region,
            inner,
            &Plain {
                latitude: 64.,
                relief: 1_200.,
            },
            8,
        );
        let parents: Vec<&CoastReach> = region.land[0].reaches.iter().collect();
        assert!(!nested.land[0].reaches.is_empty());
        for reach in &nested.land[0].reaches {
            let above = parents
                .iter()
                .find(|r| Some(r.id) == reach.parent)
                .expect("a parent reach");
            assert!(
                above.form.item().child_weight(reach.form) > 0.,
                "{:?} under {:?}",
                reach.form,
                above.form
            );
        }
    }

    /// Plain causes, with steam working on every shore north of `north_of`.
    struct Steaming {
        plain: Plain,
        north_of: f64,
    }
    impl CoastCauses for Steaming {
        fn cold(&self, p: Point) -> Option<f64> {
            self.plain.cold(p)
        }
        fn height(&self, p: Point) -> Result<Option<f64>, String> {
            self.plain.height(p)
        }
        fn grain(&self, p: Point) -> Result<Option<f64>, String> {
            self.plain.grain(p)
        }
        fn wonders(&self, p: Point) -> Result<Wonders, String> {
            Ok(Wonders {
                steam: if p[1] > self.north_of { 1. } else { 0. },
                ..Wonders::default()
            })
        }
    }

    #[test]
    fn where_the_parent_crafts_make_steam_the_coast_is_steam_fractured_whatever_it_was() {
        // Fjord country, with steam working on its northern half.
        let causes = Steaming {
            plain: Plain {
                latitude: 64.,
                relief: 1_200.,
            },
            north_of: 20_000.,
        };
        // Long enough to hold several reaches on either side.
        let frame = Bounds(0., -40_000., 40_000., 40_000.);
        let region = refine(&mainland(), frame, &causes, 7);
        let reaches = &region.land[0].reaches;
        let (mut north, mut south) = (0, 0);
        for r in reaches {
            // A reach is drawn for what works anywhere along it.
            let ys = r.course.iter().map(|p| p[1]);
            let (low, high) = ys.fold((f64::MAX, f64::MIN), |(a, b), y| (a.min(y), b.max(y)));
            if r.course[r.course.len() / 2][1] > 20_000. {
                north += 1;
                assert_eq!(r.form, CoastForm::SteamFractured, "{:?}", r.cause);
            } else if high < 20_000. {
                south += 1;
                assert_ne!(r.form, CoastForm::SteamFractured, "{low} {:?}", r.cause);
            }
        }
        assert!(north > 0 && south > 0, "{north} {south}");
    }

    #[test]
    fn adjacent_regions_share_the_reaches_they_both_hold() {
        let world = mainland();
        let causes = Plain {
            latitude: 50.,
            relief: 300.,
        };
        let south = refine(&world, Bounds(0., 0., 40_000., 40_000.), &causes, 9);
        let north = refine(&world, Bounds(0., 30_000., 40_000., 70_000.), &causes, 9);
        let ids = |c: &Continents| {
            c.land[0]
                .reaches
                .iter()
                .map(|r| (r.id, r.form))
                .collect::<Vec<_>>()
        };
        let (south, north) = (ids(&south), ids(&north));
        let shared: Vec<_> = south
            .iter()
            .filter(|s| north.iter().any(|n| n.0 == s.0))
            .collect();
        assert!(!shared.is_empty());
        for s in shared {
            assert!(north.contains(s));
        }
    }
}
