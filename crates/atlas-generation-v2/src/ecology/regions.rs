//! Natural regions: the land divided where its nature changes, as an ecoregion map
//! divides it — where the rock changes, at a mountain range's foot, at a plateau's or a
//! basin's rim, and, outside the mountains, where the climate crosses a line that changes
//! what can grow: the treeline (a warmest month of 10 °C), the edge of hard winters (a
//! coldest month of −3 °C) and of the tropics (18 °C), the arid and semi-arid margins
//! (rain against demand at 0.2 and 0.5). Mountains keep their climate inside them, where
//! it changes with height rather than across the land.
//!
//! Those lines cut the land into pieces; the regions are formed from the pieces
//! (`formed`): each piece the map can show seeds a region, fronts grow from the seeds,
//! and crossing a piece's edge costs a toll, so landform edges and rock contacts hold,
//! climate lines bend, and the world's noise shapes every edge. A piece too small to show
//! is taken by the regions around it, across its weakest edge, so the count follows the
//! land's geology, relief and climate, and a uniform plain on one rock is one region
//! however large.
//!
//! The regions supply edges and causes. The layers built on them place their own few,
//! non-covering features along those edges; a region is not itself a feature of any
//! layer. A refined map keeps its parent's regions, cut to its frame, and divides them
//! only by lesser landforms its parent was too coarse to hold. River plains are bodies,
//! never regions.
use super::*;
use crate::geography::Upstream;
use crate::hydrology::{IceGeography, WaterNetwork};
use crate::landforms::Shape;
use atlas_map::spatial::Overlay;
use atlas_materials::Crust;

mod bodies;
mod conditions;
mod formed;
mod links;
pub use bodies::{Body, BodyKind};
pub(crate) use conditions::weighted_air;
pub use conditions::{Conditions, Level, POSITIONS};
pub use links::{Edge, Link};

/// Height a range stands above the lowland around it at its foot: the local relief that
/// parts hill country from mountains.
const FOOT_RISE_M: f64 = 300.;
/// How far from its crests a range raises the ground, in widths: the landform's own
/// support, beyond which it adds no height.
const RANGE_REACH: f64 = 1.35;

/// The warmest month from which trees grow: the treeline.
const TREELINE_C: f64 = 10.;
/// The coldest month below which winters are hard: Köppen's line between temperate and
/// boreal climates.
const HARD_WINTER_C: f64 = -3.;
/// The coldest month from which the year has no winter: Köppen's tropical line.
const TROPICAL_C: f64 = 18.;
/// Rain against what the air would take, below which land is arid, and below which it is
/// semi-arid (the UNEP aridity classes).
const ARID: f64 = 0.2;
const SEMI_ARID: f64 = 0.5;

/// Minimum area of a natural region on `d`, in square kilometres, derived continuously
/// from the map's physical frame extent (`~20,000 km²` on a `6,000 × 3,000 km` reference
/// world, `~1,330 km²` on a country, `~89 km²` on a province, `~1 km²` on a city).
fn least(d: &Domain<'_>) -> f64 {
    let width_km = ((d.frame.2 - d.frame.0).abs() / 1e3).max(0.1);
    let height_km = ((d.frame.3 - d.frame.1).abs() / 1e3).max(0.1);
    let area_km2 = width_km * height_km;
    let cell_floor_km2 = (4. * d.fidelity()).powi(2) / 1e6;
    (0.016 * area_km2.powf(0.84)).max(cell_floor_km2)
}

/// The ground's shape at a region.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Relief {
    Plain,
    Basin,
    Upland,
    Mountain,
    Ice,
}
/// How warm a region is through the year.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Warmth {
    /// Above the treeline: no month warm enough for trees.
    Polar,
    /// Hard winters.
    Boreal,
    Temperate,
    /// No winter.
    Tropical,
}
/// How much rain a region has against what the air would take.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Wetness {
    Arid,
    SemiArid,
    Humid,
}
/// What a stretch of land is: its relief and the landform that makes it, its rock and its
/// climate.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Character {
    pub relief: Relief,
    pub landform: Option<Id>,
    pub crust: Option<Crust>,
    pub warmth: Warmth,
    pub wetness: Wetness,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NaturalRegion {
    #[serde(with = "crate::store::compact_id")]
    pub id: Id,
    #[serde(with = "crate::store::compact_geometry")]
    pub geometry: Geometry,
    pub area_km2: f64,
    /// The character of most of its ground.
    pub character: Character,
    /// The share of its ground of that character.
    pub share: f64,
    /// What it holds: its air, ground, catena, rock, water and crafts.
    #[serde(default)]
    pub conditions: Conditions,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NaturalRegions {
    pub regions: Vec<NaturalRegion>,
    /// The smallest region this map holds, in square kilometres.
    pub least_km2: f64,
    /// Which regions meet, and where their shared edges are lowest.
    #[serde(default)]
    pub links: Vec<Link>,
    /// The places earlier processes made within and across the regions.
    #[serde(default)]
    pub bodies: Vec<Body>,
}
/// A place ecology knows: a natural region or a body, by its place in the map's lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Place {
    Region(usize),
    Body(usize),
}
/// The places of a map found by a point: a body before the region around it, the
/// smallest body where several hold the point.
pub struct Places<'a> {
    natural: &'a NaturalRegions,
    regions: Box<dyn SpatialIndex + 'a>,
    bodies: Box<dyn SpatialIndex + 'a>,
}
impl Places<'_> {
    pub fn at(&self, p: Point) -> Result<Option<Place>, String> {
        let pos = Position::XY(p);
        let bodies = &self.natural.bodies;
        if let Some(b) = self.bodies.covering(pos)?.into_iter().min_by(|&a, &b| {
            bodies[a]
                .area_km2
                .total_cmp(&bodies[b].area_km2)
                .then(a.cmp(&b))
        }) {
            return Ok(Some(Place::Body(b)));
        }
        Ok(self
            .regions
            .covering(pos)?
            .into_iter()
            .min()
            .map(Place::Region))
    }
    /// What the place holding `p` holds.
    pub fn conditions(&self, p: Point) -> Result<Option<&Conditions>, String> {
        Ok(self.at(p)?.map(|place| self.natural.conditions(place)))
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RegionControls {}

/// A stretch of land while regions are made: its ground, area, and its ground's
/// characters by area.
#[derive(Clone, Debug)]
struct Piece {
    geometry: Geometry,
    km2: f64,
    made_of: Vec<(Character, f64)>,
    /// The parent's region it lies in, while it stands whole.
    kept: Option<Id>,
}
impl Piece {
    fn character(&self) -> Character {
        self.made_of
            .iter()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|c| c.0)
            .expect("a piece has ground")
    }
}
/// Ground that is a region of its own where it lies: a landform's body or an ice cap.
struct Divider {
    geometry: Geometry,
    relief: Relief,
    landform: Option<Id>,
}
/// The bodies that divide this map's pieces: landforms, then ice caps, each at least the
/// map's least region and, on a refined map, smaller than its parent's (`sizes`), the
/// great ones its parent already holds.
fn bodies(
    d: &Domain<'_>,
    up: &Upstream<'_>,
    sizes: (f64, f64),
    feet: &Feet<'_>,
) -> Result<Vec<Divider>, String> {
    let k = d.k;
    let (least_km2, parent_least) = sizes;
    let fits = |g: &Geometry| -> Result<bool, String> {
        let km2 = k.area(g)? / 1e6;
        Ok(km2 >= least_km2 && km2 < parent_least)
    };
    let mut out = vec![];
    for form in &d.terrain.forms.forms {
        let reach_m = form.width * RANGE_REACH;
        let pad = if matches!(
            form.kind,
            Shape::Range
                | Shape::FoldBelt
                | Shape::FaultBlocks
                | Shape::Volcano
                | Shape::ShieldVolcano
                | Shape::Caldera
        ) {
            reach_m * 1.5
        } else {
            form.width
        };
        let fb = k.bounds(&form.geometry())?;
        if fb.2 + pad < d.frame.0
            || d.frame.2 < fb.0 - pad
            || fb.3 + pad < d.frame.1
            || d.frame.3 < fb.1 - pad
        {
            continue;
        }
        let max_area_km2 =
            ((fb.2 - fb.0).abs() + 2. * pad) * ((fb.3 - fb.1).abs() + 2. * pad) / 1e6;
        if max_area_km2 < least_km2 {
            continue;
        }
        if let Some((geometry, relief)) = body(k, form, feet)? {
            if fits(&geometry)? {
                out.push(Divider {
                    geometry,
                    relief,
                    landform: Some(form.id),
                });
            }
        }
    }
    let ice = up
        .optional::<IceGeography>()?
        .map_or(&[][..], |i| &i.records);
    for r in ice.iter().filter(|r| r.kind == "ice-cap") {
        if let Some(geometry) = atlas_map::regions::polygon(r.geometry.clone()) {
            if fits(&geometry)? {
                out.push(Divider {
                    geometry,
                    relief: Relief::Ice,
                    landform: Some(r.id),
                });
            }
        }
    }
    Ok(out)
}
/// The polygons of an area.
fn parts(g: Geometry) -> Vec<Geometry> {
    match g {
        Geometry::Polygon { .. } => vec![g],
        Geometry::MultiPolygon { coordinates } => coordinates
            .into_iter()
            .map(|coordinates| Geometry::Polygon { coordinates })
            .collect(),
        Geometry::GeometryCollection { geometries } => {
            geometries.into_iter().flat_map(parts).collect()
        }
        _ => vec![],
    }
}
/// A landform's body as a region holds it: a range from its crests to its foot, a
/// plateau's or basin's footprint.
fn body(
    k: &dyn SpatialKernel,
    form: &crate::landforms::Form,
    feet: &Feet<'_>,
) -> Result<Option<(Geometry, Relief)>, String> {
    let relief = match form.kind {
        Shape::Range
        | Shape::FoldBelt
        | Shape::FaultBlocks
        | Shape::Volcano
        | Shape::ShieldVolcano
        | Shape::Caldera => Relief::Mountain,
        Shape::Hill | Shape::Plateau | Shape::LavaPlateau | Shape::Escarpment | Shape::Mesa => {
            Relief::Upland
        }
        Shape::Basin => Relief::Basin,
        _ => return Ok(None),
    };
    let geometry = if matches!(
        form.kind,
        Shape::Range | Shape::FoldBelt | Shape::FaultBlocks
    ) {
        feet.range(k, form)?
    } else if relief == Relief::Mountain {
        feet.range(k, form)?.or_else(|| Some(form.geometry()))
    } else {
        Some(form.geometry())
    };
    Ok(geometry.map(|g| (g, relief)))
}
/// The map's sea beyond its land: over the continental shelf, and beyond the shelf's
/// edge, each edged by the contour of the sea floor there.
fn seas(
    d: &Domain<'_>,
    feet: &Feet<'_>,
    regions: &[NaturalRegion],
) -> Result<Vec<(BodyKind, Geometry)>, String> {
    let k = d.k;
    let shapes: Vec<Geometry> = regions.iter().map(|r| r.geometry.clone()).collect();
    let sea = match union(k, &shapes)? {
        Some(land) => areal(k, &d.outline, &land, Overlay::Difference)?,
        None => atlas_map::regions::polygon(d.outline.clone()),
    };
    let Some(sea) = sea else {
        return Ok(vec![]);
    };
    let shelf_ground = feet
        .tracer
        .above(d.frame, feet.height, -bodies::SHELF_EDGE_M)?;
    let (shelf, deep) = match &shelf_ground {
        Some(g) => (
            areal(k, &sea, g, Overlay::Intersection)?,
            areal(k, &sea, g, Overlay::Difference)?,
        ),
        None => (None, Some(sea)),
    };
    let mut out = vec![];
    for (kind, g) in [(BodyKind::Sea, shelf), (BodyKind::DeepSea, deep)] {
        out.extend(g.into_iter().flat_map(parts).map(|g| (kind, g)));
    }
    Ok(out)
}
/// The parts of `ground` joined to `crest`: ground above a range's foot that stands apart
/// from its crests is a hill of the land around it.
fn joined_to(
    k: &dyn SpatialKernel,
    ground: Option<Geometry>,
    crest: &Geometry,
) -> Result<Option<Geometry>, String> {
    let mut kept = vec![];
    for g in ground.into_iter().flat_map(parts) {
        if k.relation(&g, crest, atlas_map::spatial::Predicate::Intersects)? {
            kept.push(g);
        }
    }
    Ok(union(k, &kept)?.and_then(atlas_map::regions::polygon))
}
/// What finds a range's foot: the terrain's height and a tracer for its contours.
struct Feet<'a> {
    tracer: crate::forming::FieldTracer<'a>,
    detail: &'a crate::detail::DetailMap,
    height: &'a dyn Fn(Point) -> Result<f64, String>,
    step: f64,
    /// The parent map's least region, or infinity on a world.
    parent_least: f64,
}
impl Feet<'_> {
    /// A range's body: the ground within its reach that stands above its foot, edged by
    /// the contour of the terrain at the foot's height, and only the ground joined to its
    /// crests. The foot is the lowland around the range — the lower quarter of the heights
    /// along the edge of its reach, ground the range never raised — and the rise that
    /// makes hills mountains. Where the range runs into other high ground before its foot,
    /// it ends where its own uplift does, at its reach.
    fn range(
        &self,
        k: &dyn SpatialKernel,
        form: &crate::landforms::Form,
    ) -> Result<Option<Geometry>, String> {
        let reach_m = form.width * RANGE_REACH;
        // A range whose reach circle alone already exceeds the parent's least region is
        // already held by the parent — skip tracing a huge continental corridor on a small map.
        if std::f64::consts::PI * reach_m * reach_m / 1e6 >= self.parent_least {
            return Ok(None);
        }
        let crest = form.geometry();
        // Where the range runs into other high ground its reach is its edge, so the reach
        // carries the world's noise like any other edge.
        let mut edge =
            crate::forming::Edge::of_detail(super::id_seed(form.id), "range reach", self.detail);
        edge.mesh_m = edge.mesh_m.max(reach_m / 32.);
        let reach = crate::forming::corridor(k, &crest, &|_, _| reach_m, &edge)?
            .and_then(atlas_map::regions::polygon);
        // A range great enough for the parent's map is the parent's region already.
        let Some(reach) = reach.filter(|r| k.area(r).is_ok_and(|a| a / 1e6 < self.parent_least))
        else {
            return Ok(None);
        };
        let rise_m = (0.35 * form.height).clamp(80., FOOT_RISE_M);
        let Some(foot) = self.foot(k, &reach, rise_m)? else {
            return Ok(None);
        };
        let above = self.tracer.above(k.bounds(&reach)?, self.height, foot)?;
        match above {
            Some(above) => joined_to(k, areal(k, &above, &reach, Overlay::Intersection)?, &crest),
            None => Ok(None),
        }
    }
    /// The height of a range's foot: the lower quarter of the lowland along the edge of its
    /// reach — the sea is no lowland, its shore is — plus the landform's foot rise.
    fn foot(
        &self,
        k: &dyn SpatialKernel,
        reach: &Geometry,
        rise_m: f64,
    ) -> Result<Option<f64>, String> {
        let Some(rim) = k.boundary(reach)? else {
            return Ok(None);
        };
        let mut lowland = links::along(&rim, self.step)
            .into_iter()
            .map(|p| (self.height)(p).map(|h| h.max(0.)))
            .collect::<Result<Vec<f64>, String>>()?;
        if lowland.is_empty() {
            return Ok(None);
        }
        lowland.sort_by(f64::total_cmp);
        Ok(Some(lowland[lowland.len() / 4] + rise_m))
    }
}

impl NaturalRegions {
    pub fn generate(
        d: &Domain<'_>,
        up: &Upstream<'_>,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        let k = d.k;
        let least_km2 = least(d);
        let mut pieces = match parent {
            Some(p) => Self::inherited(d, p)?,
            None => Self::rock(d)?,
        };
        let parent_least = parent
            .map(|p| p.least_km2.max(least_km2 * 1.5))
            .unwrap_or(f64::INFINITY);
        let sizes = (least_km2, parent_least);
        let terrain = d.terrain.evaluator(k)?;
        let fidelity = d.fidelity();
        let height = |p: Point| terrain.height(p, d.detail_map().at(p));
        let feet = Feet {
            tracer: d.field_tracer()?,
            detail: d.detail_map(),
            height: &height,
            step: fidelity,
            parent_least: sizes.1,
        };
        for b in bodies(d, up, sizes, &feet)? {
            pieces = cut(k, pieces, &b.geometry, |c| Character {
                relief: b.relief,
                landform: b.landform,
                ..c
            })?;
        }
        pieces = Self::climate(d, &feet.tracer, pieces)?;
        // Fronts pay character tolls along inherited rock/relief/climate transitions while
        // re-contouring edges along refined terrain spurs, localized landforms, and treelines.
        let mut regions = formed::formed(d, &pieces, &[], least_km2)?;
        // What each region holds, and which meet where.
        let water = up
            .optional::<WaterNetwork>()?
            .map_or(&[][..], |w| &w.landforms);
        let closed: Vec<Geometry> = water
            .iter()
            .filter(|f| matches!(f.kind.as_str(), "salt-pan" | "pluvial-lake-bed"))
            .map(|f| f.geometry.clone())
            .collect();
        let measure = conditions::Measure::new(d, closed)?;
        for r in regions.iter_mut() {
            r.conditions = measure.of(&r.geometry)?;
        }
        let links = links::links(k, &regions, &height, fidelity)?;
        let seas = seas(d, &feet, &regions)?;
        let bodies = bodies::bodies(d, up, &measure, &regions, seas)?;
        Ok(Self {
            regions,
            least_km2,
            links,
            bodies,
        })
    }
    /// The map's places found by a point.
    pub fn places<'a>(&'a self, k: &'a dyn SpatialKernel) -> Result<Places<'a>, String> {
        let regions: Vec<Geometry> = self.regions.iter().map(|r| r.geometry.clone()).collect();
        let bodies: Vec<Geometry> = self.bodies.iter().map(|b| b.geometry.clone()).collect();
        Ok(Places {
            natural: self,
            regions: k.index(&regions)?,
            bodies: k.index(&bodies)?,
        })
    }
    /// What a place holds.
    pub fn conditions(&self, place: Place) -> &Conditions {
        match place {
            Place::Region(r) => &self.regions[r].conditions,
            Place::Body(b) => &self.bodies[b].conditions,
        }
    }
    /// Every place of the map: its regions, then its bodies.
    pub fn every_place(&self) -> impl Iterator<Item = Place> {
        (0..self.regions.len())
            .map(Place::Region)
            .chain((0..self.bodies.len()).map(Place::Body))
    }
    /// A place's ground, area and identity.
    pub fn shape(&self, place: Place) -> (&Geometry, f64, Id) {
        match place {
            Place::Region(r) => {
                let r = &self.regions[r];
                (&r.geometry, r.area_km2, r.id)
            }
            Place::Body(b) => {
                let b = &self.bodies[b];
                (&b.geometry, b.area_km2, b.id)
            }
        }
    }
    /// The places in the list of regions that meet region `n`, with their links.
    pub fn neighbours(&self, n: usize) -> impl Iterator<Item = (usize, &Link)> {
        self.links.iter().filter_map(move |l| {
            if l.a as usize == n {
                Some((l.b as usize, l))
            } else if l.b as usize == n {
                Some((l.a as usize, l))
            } else {
                None
            }
        })
    }
    fn clipped_crusts(d: &Domain<'_>) -> Result<Vec<(Crust, Geometry)>, String> {
        let k = d.k;
        let ob = k.bounds(&d.outline)?;
        let mut crusts: Vec<(Crust, Vec<Geometry>)> = vec![];
        for p in &d.terrain.structure.provinces {
            let pb = k.bounds(&p.geometry)?;
            if pb.2 < ob.0 || ob.2 < pb.0 || pb.3 < ob.1 || ob.3 < pb.1 {
                continue;
            }
            let Some(clipped) = areal(k, &p.geometry, &d.outline, Overlay::Intersection)? else {
                continue;
            };
            match crusts.iter_mut().find(|c| c.0 == p.crust) {
                Some(c) => c.1.push(clipped),
                None => crusts.push((p.crust, vec![clipped])),
            }
        }
        let mut out = vec![];
        for (crust, shapes) in crusts {
            if let Some(g) = k.union_all(&shapes)?.and_then(atlas_map::regions::polygon) {
                out.push((crust, g));
            }
        }
        Ok(out)
    }
    /// Each landmass cut where its rock changes: one piece for each crust it holds, and
    /// the ground no province holds.
    fn rock(d: &Domain<'_>) -> Result<Vec<Piece>, String> {
        let k = d.k;
        let mut rocks = vec![];
        for (crust, g) in Self::clipped_crusts(d)? {
            rocks.push((Some(crust), k.bounds(&g)?, g));
        }
        let mut out = vec![];
        for land in &d.terrain.continents.land {
            let Some(land_g) = areal(k, &land.geometry, &d.outline, Overlay::Intersection)? else {
                continue;
            };
            let lb = k.bounds(&land_g)?;
            let mut rest = Some(land_g.clone());
            for (crust, rb, g) in &rocks {
                if lb.2 < rb.0 || rb.2 < lb.0 || lb.3 < rb.1 || rb.3 < lb.1 {
                    continue;
                }
                let Some(on) = areal(k, &land_g, g, Overlay::Intersection)? else {
                    continue;
                };
                rest = match rest {
                    Some(r) => areal(k, &r, g, Overlay::Difference)?,
                    None => None,
                };
                out.extend(pieces_of(k, on, *crust, None)?);
            }
            if let Some(r) = rest {
                out.extend(pieces_of(k, r, None, None)?);
            }
        }
        Ok(out)
    }
    /// The parent's regions, cut to this map's frame, whole.
    fn inherited(d: &Domain<'_>, parent: &Self) -> Result<Vec<Piece>, String> {
        let mut out = vec![];
        for r in &parent.regions {
            let Some(g) = areal(d.k, &r.geometry, &d.outline, Overlay::Intersection)? else {
                continue;
            };
            for g in parts(g) {
                let km2 = d.k.area(&g)? / 1e6;
                if km2 > 0. {
                    out.push(Piece {
                        geometry: g,
                        km2,
                        made_of: vec![(r.character, km2)],
                        kept: Some(r.id),
                    });
                }
            }
        }
        Ok(out)
    }
    /// Pieces outside the mountains split where the climate crosses its lines: each line
    /// a contour of the climate, read at the terrain's sampling and again where it
    /// crosses.
    fn climate(
        d: &Domain<'_>,
        tracer: &crate::forming::FieldTracer<'_>,
        pieces: Vec<Piece>,
    ) -> Result<Vec<Piece>, String> {
        let frame = d.frame;
        let (cells, air) = tracer.read_shared(frame, d.climate)?;
        let summer_v: Vec<f64> = air.iter().map(Atmosphere::summer_c).collect();
        let winter_v: Vec<f64> = air.iter().map(Atmosphere::winter_c).collect();
        let moisture_v: Vec<f64> = air.iter().map(Atmosphere::moisture).collect();
        let summer = |p: Point| (d.climate)(p).map(|a| a.summer_c());
        let winter = |p: Point| (d.climate)(p).map(|a| a.winter_c());
        let moisture = |p: Point| (d.climate)(p).map(|a| a.moisture());
        let mut treeline = tracer.above_from(&cells, &summer_v, &summer, &[TREELINE_C])?;
        let mut winters =
            tracer.above_from(&cells, &winter_v, &winter, &[HARD_WINTER_C, TROPICAL_C])?;
        let mut wet = tracer.above_from(&cells, &moisture_v, &moisture, &[ARID, SEMI_ARID])?;
        // The treeline first: it cuts the mountains too, where it follows their height, so
        // a range's summits are its alpine belt. The other lines stop at a range's foot.
        let lines = [
            treeline.remove(0),
            winters.remove(0),
            winters.remove(0),
            wet.remove(0),
            wet.remove(0),
        ];
        let mut out = pieces;
        for (n, line) in lines.iter().enumerate() {
            let line_bounds = line.as_ref().map(|g| d.k.bounds(g)).transpose()?;
            let mut next = vec![];
            for p in out {
                if n > 0 && p.character().relief == Relief::Mountain {
                    next.push(p);
                    continue;
                }
                next.extend(split(d.k, p, line.as_ref(), line_bounds)?);
            }
            out = next;
        }
        // Each piece lies on one side of every line it was cut by, so its middle tells its
        // climate; a mountain below its treeline, the climate of its middle.
        for p in out.iter_mut() {
            let a = (d.climate)(xy(d.k.interior_position(&p.geometry)?))?;
            for c in p.made_of.iter_mut() {
                c.0.warmth = warmth(&a);
                c.0.wetness = wetness(&a);
            }
        }
        Ok(out)
    }
    pub fn features(&self) -> Vec<ProcessFeature> {
        Vec::new()
    }
    /// The region each of `points` lies in, by its place in `regions`.
    pub fn of_points(
        &self,
        k: &dyn SpatialKernel,
        points: &[Point],
    ) -> Result<Vec<Option<u32>>, String> {
        let positions: Vec<Position> = points.iter().map(|&p| Position::XY(p)).collect();
        let mut out = vec![None; points.len()];
        for (n, r) in self.regions.iter().enumerate() {
            for (i, inside) in k
                .covers_points(&r.geometry, &positions)?
                .into_iter()
                .enumerate()
            {
                if inside && out[i].is_none() {
                    out[i] = Some(n as u32);
                }
            }
        }
        Ok(out)
    }
}
fn xy(p: Position) -> Point {
    match p {
        Position::XY(p) => p,
        Position::XYZ([x, y, _]) => [x, y],
    }
}
fn warmth(a: &Atmosphere) -> Warmth {
    if a.summer_c() < TREELINE_C {
        Warmth::Polar
    } else if a.winter_c() < HARD_WINTER_C {
        Warmth::Boreal
    } else if a.winter_c() < TROPICAL_C {
        Warmth::Temperate
    } else {
        Warmth::Tropical
    }
}
fn wetness(a: &Atmosphere) -> Wetness {
    let m = a.moisture();
    if m < ARID {
        Wetness::Arid
    } else if m < SEMI_ARID {
        Wetness::SemiArid
    } else {
        Wetness::Humid
    }
}
/// The pieces of an area, all of one rock, before any landform or climate cuts them.
fn pieces_of(
    k: &dyn SpatialKernel,
    g: Geometry,
    crust: Option<Crust>,
    kept: Option<Id>,
) -> Result<Vec<Piece>, String> {
    let mut out = vec![];
    for g in parts(g) {
        let km2 = k.area(&g)? / 1e6;
        if km2 > 0. {
            out.push(Piece {
                geometry: g,
                km2,
                made_of: vec![(
                    Character {
                        relief: Relief::Plain,
                        landform: None,
                        crust,
                        warmth: Warmth::Temperate,
                        wetness: Wetness::Humid,
                    },
                    km2,
                )],
                kept,
            });
        }
    }
    Ok(out)
}
/// Each piece cut by `body`: its part inside takes the body's character by `mark`.
fn cut(
    k: &dyn SpatialKernel,
    pieces: Vec<Piece>,
    body: &Geometry,
    mark: impl Fn(Character) -> Character,
) -> Result<Vec<Piece>, String> {
    let bounds = k.bounds(body)?;
    let mut out = vec![];
    for p in pieces {
        let b = k.bounds(&p.geometry)?;
        if b.2 < bounds.0 || b.0 > bounds.2 || b.3 < bounds.1 || b.1 > bounds.3 {
            out.push(p);
            continue;
        }
        let inside = areal(k, &p.geometry, body, Overlay::Intersection)?;
        if inside.is_none() {
            out.push(p);
            continue;
        }
        let outside = areal(k, &p.geometry, body, Overlay::Difference)?;
        for (g, inner) in [(inside, true), (outside, false)] {
            for g in g.into_iter().flat_map(parts) {
                let km2 = k.area(&g)? / 1e6;
                if km2 <= 0. {
                    continue;
                }
                let c = p.character();
                // What is left of a parent's region outside a new body is still that
                // region; the body is new ground.
                out.push(Piece {
                    geometry: g,
                    km2,
                    made_of: vec![(if inner { mark(c) } else { c }, km2)],
                    kept: if inner { None } else { p.kept },
                });
            }
        }
    }
    Ok(out)
}
/// A piece split by a climate line into its parts on either side: `above` the ground
/// where the field is above the line.
fn split(
    k: &dyn SpatialKernel,
    p: Piece,
    above: Option<&Geometry>,
    above_bounds: Option<Bounds>,
) -> Result<Vec<Piece>, String> {
    let Some(g) = above else {
        return Ok(vec![p]);
    };
    if let Some(ab) = above_bounds {
        let pb = k.bounds(&p.geometry)?;
        if pb.2 < ab.0 || ab.2 < pb.0 || pb.3 < ab.1 || ab.3 < pb.1 {
            return Ok(vec![p]);
        }
    }
    let Some(inside) = areal(k, &p.geometry, g, Overlay::Intersection)? else {
        return Ok(vec![p]);
    };
    let Some(outside) = areal(k, &p.geometry, g, Overlay::Difference)? else {
        return Ok(vec![p]);
    };
    let c = p.character();
    let kept = p.kept;
    let mut parts_with_area = vec![];
    for g in [inside, outside].into_iter().flat_map(parts) {
        let km2 = k.area(&g)? / 1e6;
        if km2 > 0. {
            parts_with_area.push((g, km2));
        }
    }
    let largest = parts_with_area
        .iter()
        .enumerate()
        .max_by(|a, b| a.1 .1.total_cmp(&b.1 .1))
        .map(|(i, _)| i);
    Ok(parts_with_area
        .into_iter()
        .enumerate()
        .map(|(i, (geometry, km2))| Piece {
            geometry,
            km2,
            made_of: vec![(c, km2)],
            kept: if Some(i) == largest { kept } else { None },
        })
        .collect())
}
/// The area parts of an overlay of two areas; lines and points either leaves are dropped.
fn areal(
    k: &dyn SpatialKernel,
    a: &Geometry,
    b: &Geometry,
    op: Overlay,
) -> Result<Option<Geometry>, String> {
    let (Some(a), Some(b)) = (
        atlas_map::regions::polygon(a.clone()),
        atlas_map::regions::polygon(b.clone()),
    ) else {
        return Ok(None);
    };
    Ok(k.overlay(&a, &b, op)?.and_then(atlas_map::regions::polygon))
}
