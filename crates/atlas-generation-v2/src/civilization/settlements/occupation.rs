//! Off-lattice rural occupation zones, pure-Rust point-in-polygon queries, lightweight
//! dry-land mask, and sparse region/river/sea travel graph for [`Settlements`].
use super::*;
use crate::civilization::catalogues::{ways::LivingFacts, PointGround};
use crate::civilization::chronicle::{
    CorridorKind, PlaceStatus, DOOR_PASSAGE_M, NAVIGABLE_DEPTH_M, REGION_NAVIGABLE_DEPTH_M,
    TOBLER_SLOPE,
};
use crate::civilization::peoples::{CultureLookup, Ways};
use crate::ecology::{BodyKind, Relief};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Maximum open-water distance (m) for a direct coastal sea hop between coastal regions.
const COASTAL_HOP_MAX_M: f64 = 650_000.;
/// Embarkation overhead (m) and sea freight factor on coastal hops.
const SEA_EMBARK_TOLL_M: f64 = 80_000.;
const SEA_COST_FACTOR: f64 = 0.70;
/// Navigable river freight ratios relative to overland walking.
const MAJOR_RIVER_FACTOR: f64 = 0.38;
const BARGE_RIVER_FACTOR: f64 = 0.55;
/// Local step cost (m) linking a `RiverPlain` body zone to its enclosing `NaturalRegion`.
const FLOODPLAIN_LOCAL_LINK_M: f64 = 5_000.;
/// Overland multiplier when crossing dangerous wildlife country.
const DANGER_LINK_MULT: f64 = 2.8;
/// Maximum planar search radius (m) when snapping an off-zone settlement to a graph node.
const GRAPH_ATTACH_MAX_M: f64 = 180_000.;

/// Normalize a query point `p` horizontally into `[frame.0, frame.0 + w)` when wrapped.
pub(crate) fn normalize_point(mut p: Point, frame: Option<Bounds>, wrap: Option<f64>) -> Point {
    if let (Some(frame), Some(w)) = (frame, wrap) {
        if w > 0. {
            let mut x = p[0];
            while x < frame.0 {
                x += w;
            }
            while x >= frame.0 + w {
                x -= w;
            }
            p[0] = x;
        }
    }
    p
}

pub(crate) fn in_bounds(p: Point, b: Bounds) -> bool {
    p[0] >= b.0 && p[0] <= b.2 && p[1] >= b.1 && p[1] <= b.3
}

/// Wrap-aware pure-Rust point-in-zone test (zero GEOS calls).
pub(crate) fn zone_contains(z: &RuralZone, p: Point, wrap: Option<f64>) -> bool {
    if in_bounds(p, z.bounds) && geometry_contains(&z.geometry, p) {
        return true;
    }
    if let Some(w) = wrap.filter(|&w| w > 0.) {
        for shift in [-w, w] {
            let q = [p[0] + shift, p[1]];
            if in_bounds(q, z.bounds) && geometry_contains(&z.geometry, q) {
                return true;
            }
        }
    }
    false
}

/// Pure-Rust even-odd ray-casting containment for `Polygon` and `MultiPolygon`.
pub(crate) fn geometry_contains(g: &Geometry, p: Point) -> bool {
    match g {
        Geometry::Polygon { coordinates } => polygon_rings_contain(coordinates, p),
        Geometry::MultiPolygon { coordinates } => coordinates
            .iter()
            .any(|rings| polygon_rings_contain(rings, p)),
        _ => false,
    }
}

fn polygon_rings_contain(rings: &[Vec<Position>], p: Point) -> bool {
    let Some(outer) = rings.first() else {
        return false;
    };
    if !ring_contains(outer, p) {
        return false;
    }
    !rings[1..].iter().any(|hole| ring_contains(hole, p))
}

fn ring_contains(ring: &[Position], p: Point) -> bool {
    let n = ring.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let a = xy(ring[i]);
        let b = xy(ring[j]);
        let crosses = (a[1] > p[1]) != (b[1] > p[1]);
        if crosses {
            let x_int = (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0];
            if p[0] < x_int {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

struct LakeMask<'a> {
    bounds: Bounds,
    mask: Rc<dyn AreaMask>,
    geom: &'a Geometry,
}

/// Lightweight off-lattice dry-land and water-channel mask replacing `Domain` + `Country`.
pub(crate) struct LandMask<'a> {
    land: Option<Rc<dyn AreaMask>>,
    river_segs: Vec<(Bounds, Point, Point, f64)>,
    reaches: Vec<(Bounds, f64, &'a Geometry)>,
    lakes: Vec<LakeMask<'a>>,
}

impl<'a> LandMask<'a> {
    pub(crate) fn new(inputs: &'a SettlementInputs<'a>) -> Result<Self, String> {
        let k = inputs.kernel;
        let mut dry = vec![];
        for m in &inputs.continents.land {
            let local = atlas_publication::features::chart::working(
                &m.geometry,
                inputs.frame,
                inputs.wrap,
                k,
            )?;
            let cut = k.overlay(&local, inputs.outline, Overlay::Intersection)?;
            dry.extend(
                cut.and_then(polygon)
                    .iter()
                    .flat_map(atlas_map::regions::parts),
            );
        }
        let land = crate::spatial::gather(k, dry)?
            .map(|g| k.prepare_area(&g))
            .transpose()?;

        let mut river_segs = vec![];
        let mut reaches = vec![];
        for r in &inputs.water.reaches {
            let bank = (1.4 * r.runoff_m3_s.max(0.).sqrt()).clamp(1., 350.);
            reaches.push((k.bounds(&r.geometry)?, bank, &r.geometry));
            for path in crate::spatial::trace_paths(&r.geometry) {
                for w in path.windows(2) {
                    let (a, b) = (xy(w[0]), xy(w[1]));
                    let bnd = Bounds(
                        a[0].min(b[0]) - bank,
                        a[1].min(b[1]) - bank,
                        a[0].max(b[0]) + bank,
                        a[1].max(b[1]) + bank,
                    );
                    river_segs.push((bnd, a, b, bank));
                }
            }
        }
        let mut lakes = vec![];
        for l in &inputs.water.lakes {
            lakes.push(LakeMask {
                bounds: k.bounds(&l.geometry)?,
                mask: k.prepare_area(&l.geometry)?,
                geom: &l.geometry,
            });
        }
        Ok(Self {
            land,
            river_segs,
            reaches,
            lakes,
        })
    }

    /// True if `p` stands on dry land outside lakes and active river channels.
    pub(crate) fn habitable(&self, p: Point) -> Result<bool, String> {
        let pt = point(p);
        let on_land = self.land.as_ref().map_or(Ok(false), |m| m.covers(&pt))?;
        if !on_land {
            return Ok(false);
        }
        for lake in &self.lakes {
            if in_bounds(p, lake.bounds) && lake.mask.covers(&pt)? {
                return Ok(false);
            }
        }
        for &(b, a, c, bank) in &self.river_segs {
            if in_bounds(p, b) && point_seg_dist2(p, a, c) <= bank * bank {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Clip a candidate built-ground polygon to dry land minus overlapping rivers/lakes.
    pub(crate) fn workable(
        &self,
        k: &dyn SpatialKernel,
        g: &Geometry,
    ) -> Result<Option<Geometry>, String> {
        let Some(mut land) = self
            .land
            .as_ref()
            .map_or(Ok(None), |m| m.intersection(g))?
            .and_then(polygon)
        else {
            return Ok(None);
        };
        let b = k.bounds(&land)?;
        for lake in &self.lakes {
            if !bounds_overlap(b, lake.bounds, 0.) {
                continue;
            }
            let Some(part) = k
                .overlay(&land, lake.geom, Overlay::Difference)?
                .and_then(polygon)
            else {
                return Ok(None);
            };
            land = part;
        }
        for &(rb, bank, rgeom) in &self.reaches {
            if !bounds_overlap(b, rb, bank) {
                continue;
            }
            let Some(channel) = k.buffer(rgeom, bank)? else {
                continue;
            };
            let Some(part) = k
                .overlay(&land, &channel, Overlay::Difference)?
                .and_then(polygon)
            else {
                return Ok(None);
            };
            land = part;
        }
        Ok(Some(land))
    }

    /// Keep the polygon piece covering `p` when `g` is a `MultiPolygon`; if a carved-out
    /// river channel lies right on `p`, keep the nearest/largest bank piece instead of
    /// collapsing the footprint.
    pub(crate) fn piece_at(
        k: &dyn SpatialKernel,
        g: Geometry,
        p: Point,
    ) -> Result<Option<Geometry>, String> {
        let Geometry::MultiPolygon { coordinates } = g else {
            return Ok(Some(g));
        };
        let pt = point(p);
        let mut best: Option<(Geometry, f64, f64)> = None;
        for rings in coordinates {
            let piece = Geometry::Polygon { coordinates: rings };
            if k.relation(&piece, &pt, Predicate::Covers)? {
                return Ok(Some(piece));
            }
            let area = k.area(&piece)?;
            let near = k.nearest_points(&pt, &piece)?;
            let d = dist(p, xy(near[1]));
            if best
                .as_ref()
                .is_none_or(|b| d < b.1 - 1. || ((d - b.1).abs() <= 1. && area > b.2))
            {
                best = Some((piece, d, area));
            }
        }
        Ok(best.map(|(piece, _, _)| piece))
    }
}

fn bounds_overlap(a: Bounds, b: Bounds, pad: f64) -> bool {
    a.0 <= b.2 + pad && a.2 >= b.0 - pad && a.1 <= b.3 + pad && a.3 >= b.1 - pad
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

/// Country folk per square kilometre supported by `ground` under `ways`.
pub(crate) fn folk_rural_density(ways: &Ways, g: &PointGround) -> f64 {
    if g.hard_unpeopled {
        return 0.;
    }
    let raw: f64 = LivingFacts::ALL
        .into_iter()
        .map(|lf| ways.living(lf.living).max(0.04) * lf.support(g) * lf.density_km2)
        .sum();
    raw * (1. - ways.urbanism).clamp(0.1, 1.)
}

/// Rural density at one exact map point: weighted sum over living cultures present there,
/// strictly `0.0` on unpeopled or hard-unpeopled ground.
pub(crate) fn point_rural_density(
    p: Point,
    ground: &GroundReader<'_>,
    cultures_ix: &CultureLookup<'_>,
) -> Result<f64, String> {
    let Some(g) = ground.at(p)? else {
        return Ok(0.);
    };
    if g.hard_unpeopled {
        return Ok(0.);
    }
    let Some(demo) = cultures_ix.demographics_at(p)? else {
        return Ok(0.);
    };
    let density = demo
        .cultures
        .iter()
        .map(|(folk, share)| share * folk_rural_density(&folk.ways, &g))
        .sum();
    Ok(density)
}

/// Build off-lattice [`RuralZone`]s (`BodyKind::RiverPlain` first so floodplains carry
/// richer density than surrounding plains, followed by every `NaturalRegion`) together
/// with their non-overlapping effective area in km² for hinterland headcount accounting.
pub(crate) fn build_rural_zones(
    inputs: &SettlementInputs<'_>,
    ground: &GroundReader<'_>,
    cultures_ix: &CultureLookup<'_>,
) -> Result<(Vec<RuralZone>, Vec<f64>), String> {
    let k = inputs.kernel;
    let nr = inputs.natural.regions.len();
    let mut fp_area_in_region = vec![0.; nr];
    let mut zones = vec![];
    let mut eff_areas = vec![];

    for b in &inputs.natural.bodies {
        if b.kind != BodyKind::RiverPlain || b.area_km2 <= 0. {
            continue;
        }
        let bounds = k.bounds(&b.geometry)?;
        let center = xy(k.interior_position(&b.geometry)?);
        let density = sample_zone_density(&b.geometry, bounds, center, ground, cultures_ix)?;
        if let Some(ri) = b.region {
            if let Some(slot) = fp_area_in_region.get_mut(ri as usize) {
                *slot += b.area_km2;
            }
        }
        zones.push(RuralZone {
            bounds,
            center,
            area_km2: b.area_km2,
            rural_km2: density,
            market: None,
            region: b.region,
            geometry: b.geometry.clone(),
        });
        eff_areas.push(b.area_km2);
    }

    for (ri, r) in inputs.natural.regions.iter().enumerate() {
        let bounds = k.bounds(&r.geometry)?;
        let center = if geometry_contains(&r.geometry, r.conditions.valley) {
            r.conditions.valley
        } else {
            xy(k.interior_position(&r.geometry)?)
        };
        let density = sample_zone_density(&r.geometry, bounds, center, ground, cultures_ix)?;
        let eff = (r.area_km2 - fp_area_in_region[ri]).max(0.);
        zones.push(RuralZone {
            bounds,
            center,
            area_km2: r.area_km2,
            rural_km2: density,
            market: None,
            region: Some(ri as u32),
            geometry: r.geometry.clone(),
        });
        eff_areas.push(eff);
    }
    Ok((zones, eff_areas))
}

fn sample_zone_density(
    geom: &Geometry,
    b: Bounds,
    center: Point,
    ground: &GroundReader<'_>,
    cultures_ix: &CultureLookup<'_>,
) -> Result<f64, String> {
    let probes = [
        center,
        [b.0 + 0.25 * (b.2 - b.0), b.1 + 0.25 * (b.3 - b.1)],
        [b.0 + 0.75 * (b.2 - b.0), b.1 + 0.25 * (b.3 - b.1)],
        [b.0 + 0.25 * (b.2 - b.0), b.1 + 0.75 * (b.3 - b.1)],
        [b.0 + 0.75 * (b.2 - b.0), b.1 + 0.75 * (b.3 - b.1)],
    ];
    let mut sum = 0.;
    let mut count = 0usize;
    for (idx, p) in probes.into_iter().enumerate() {
        if idx > 0 && !geometry_contains(geom, p) {
            continue;
        }
        sum += point_rural_density(p, ground, cultures_ix)?;
        count += 1;
    }
    Ok(if count > 0 { sum / count as f64 } else { 0. })
}

#[derive(Clone, Copy)]
struct GraphEdge {
    to: usize,
    cost_m: f64,
    is_door: bool,
}

/// Sparse multimodal travel graph over [`RuralZone`]s: overland links with Tobler slope
/// and danger penalties, navigable rivers, coastal sea hops, Veil doors, and historic
/// chronicle trade corridors.
pub(crate) struct TravelGraph {
    zone_count: usize,
    region_to_zone: Vec<usize>,
    adj: Vec<Vec<GraphEdge>>,
}

/// Rural hinterland draw per settlement computed across central-place orders.
pub(crate) struct HinterlandDraw {
    pub(crate) urban_draw: Vec<f64>,
    pub(crate) hinterland_folk: Vec<f64>,
    pub(crate) area_km2: Vec<f64>,
}

impl TravelGraph {
    pub(crate) fn build(
        inputs: &SettlementInputs<'_>,
        zones: &[RuralZone],
        ground: &GroundReader<'_>,
    ) -> Result<Self, String> {
        let nr = inputs.natural.regions.len();
        let nz = zones.len();
        let mut region_to_zone = vec![usize::MAX; nr];
        let mut adj = vec![vec![]; nz];

        for (zi, z) in zones.iter().enumerate() {
            if let Some(ri) = z.region {
                let ri = ri as usize;
                if ri < nr && region_to_zone[ri] == usize::MAX && zi >= nz - nr {
                    region_to_zone[ri] = zi;
                }
            }
        }
        // Link RiverPlain body zones directly to their enclosing NaturalRegion zone.
        for (zi, z) in zones.iter().enumerate().take(nz.saturating_sub(nr)) {
            if let Some(ri) = z.region.map(|r| r as usize) {
                if let Some(&rz) = region_to_zone.get(ri).filter(|&&v| v < nz) {
                    push_edge(&mut adj, zi, rz, FLOODPLAIN_LOCAL_LINK_M, false);
                }
            }
        }

        let region_danger = region_danger_flags(inputs, ground)?;
        add_overland_links(inputs, zones, &region_to_zone, &region_danger, &mut adj);
        add_river_links(inputs, zones, &mut adj);
        add_coastal_links(inputs, zones, &region_to_zone, &mut adj);
        add_door_and_corridor_links(inputs, zones, &mut adj);

        Ok(Self {
            zone_count: nz,
            region_to_zone,
            adj,
        })
    }

    /// Attach each settlement to its containing zone (or nearest zone within
    /// `GRAPH_ATTACH_MAX_M`).
    pub(crate) fn attach(
        &self,
        zones: &[RuralZone],
        centers: &[Settlement],
        frame: Bounds,
        wrap: Option<f64>,
    ) -> Vec<Option<usize>> {
        centers
            .iter()
            .map(|s| self.zone_for_point(zones, s.center, frame, wrap))
            .collect()
    }

    pub(crate) fn zone_for_point(
        &self,
        zones: &[RuralZone],
        p: Point,
        frame: Bounds,
        wrap: Option<f64>,
    ) -> Option<usize> {
        let p = normalize_point(p, Some(frame), wrap);
        for (zi, z) in zones.iter().enumerate() {
            if zone_contains(z, p, wrap) {
                return Some(zi);
            }
        }
        zones
            .iter()
            .enumerate()
            .map(|(zi, z)| (zi, dist_m(p, z.center, wrap)))
            .filter(|&(_, d)| d <= GRAPH_ATTACH_MAX_M)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(zi, _)| zi)
    }

    /// Shortest travel cost (m) between two zone nodes, capped at `max_cost`.
    pub(crate) fn cost_between(
        &self,
        from: usize,
        to: usize,
        max_cost: f64,
        allow_doors: bool,
    ) -> f64 {
        if from == to {
            return 0.;
        }
        if from >= self.zone_count || to >= self.zone_count {
            return f64::INFINITY;
        }
        let mut best = vec![f64::INFINITY; self.zone_count];
        let mut heap: BinaryHeap<Reverse<(u64, usize)>> = BinaryHeap::new();
        best[from] = 0.;
        heap.push(Reverse((0, from)));
        while let Some(Reverse((c_bits, u))) = heap.pop() {
            let cost = f64::from_bits(c_bits);
            if cost > best[u] || cost > max_cost {
                continue;
            }
            if u == to {
                return cost;
            }
            for &e in &self.adj[u] {
                if e.is_door && !allow_doors {
                    continue;
                }
                let next = cost + e.cost_m;
                if next < best[e.to] && next <= max_cost {
                    best[e.to] = next;
                    heap.push(Reverse((next.to_bits(), e.to)));
                }
            }
        }
        f64::INFINITY
    }

    /// Divide rural zones across central-place orders by travel cost, assigning each
    /// zone's `market` settlement and accumulating each settlement's reachable hinterland
    /// folk and urban draw.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn serve_hinterlands(
        &self,
        zones: &mut [RuralZone],
        eff_areas: &[f64],
        centers: &[Settlement],
        attached: &[Option<usize>],
        cultures_ix: &CultureLookup<'_>,
        controls: &SettlementControls,
        wrap: Option<f64>,
    ) -> HinterlandDraw {
        let n = centers.len();
        let mut out = HinterlandDraw {
            urban_draw: vec![0.; n],
            hinterland_folk: vec![0.; n],
            area_km2: vec![0.; n],
        };
        for o in [
            Order::Camp,
            Order::Village,
            Order::MarketTown,
            Order::Town,
            Order::City,
            Order::Metropolis,
        ] {
            self.serve_order(
                o,
                zones,
                eff_areas,
                centers,
                attached,
                cultures_ix,
                controls,
                wrap,
                &mut out,
            );
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn serve_order(
        &self,
        o: Order,
        zones: &mut [RuralZone],
        eff_areas: &[f64],
        centers: &[Settlement],
        attached: &[Option<usize>],
        cultures_ix: &CultureLookup<'_>,
        controls: &SettlementControls,
        wrap: Option<f64>,
        out: &mut HinterlandDraw,
    ) {
        let members: Vec<usize> = (0..centers.len())
            .filter(|&k| {
                let s = &centers[k];
                if s.status == PlaceStatus::Ruined || attached[k].is_none() {
                    return false;
                }
                match o {
                    Order::Camp => s.order == Order::Camp,
                    _ => s.order != Order::Camp && s.order >= o,
                }
            })
            .collect();
        if members.is_empty() {
            return;
        }
        // Group members sharing the same graph node so co-located places share rural folk
        // without double-counting.
        let mut by_node: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &k in &members {
            if let Some(node) = attached[k] {
                by_node.entry(node).or_default().push(k);
            }
        }
        let sources: Vec<usize> = by_node.keys().copied().collect();
        let limit = o.spacing_m() * (1.6 - 1.1 * controls.abundance) * 1.35;
        let owner = self.voronoi(&sources, limit);

        let mut folk = vec![0.; centers.len()];
        let mut area = vec![0.; centers.len()];
        for (zi, z) in zones.iter_mut().enumerate() {
            let Some(src_node) = owner[zi] else { continue };
            let Some(group) = by_node.get(&src_node) else {
                continue;
            };
            let zone_folk = z.rural_km2 * eff_areas[zi];
            let share = 1. / group.len() as f64;
            for &k in group {
                folk[k] += zone_folk * share;
                area[k] += eff_areas[zi] * share;
            }
            if o != Order::Camp && z.market.is_none() {
                let nearest = group.iter().copied().min_by(|&a, &b| {
                    dist_m(z.center, centers[a].center, wrap).total_cmp(&dist_m(
                        z.center,
                        centers[b].center,
                        wrap,
                    ))
                });
                z.market = nearest.map(|k| k as u32);
            }
        }

        let urbanize = 0.4 + 1.2 * controls.urbanization;
        let tier_weight = if o >= Order::City {
            0.55 + 0.9 * controls.concentration
        } else {
            1.
        };
        for &k in &members {
            let u = cultures_ix
                .at(centers[k].center)
                .ok()
                .flatten()
                .map_or(0.14, |h| h.people.ways.urbanism);
            out.urban_draw[k] += o.draw() * u * urbanize * tier_weight * folk[k];
            if out.hinterland_folk[k] == 0. && folk[k] > 0. {
                out.hinterland_folk[k] = folk[k];
                out.area_km2[k] = area[k];
            }
        }
    }

    fn voronoi(&self, sources: &[usize], limit: f64) -> Vec<Option<usize>> {
        let mut best = vec![f64::INFINITY; self.zone_count];
        let mut owner = vec![None; self.zone_count];
        let mut heap: BinaryHeap<Reverse<(u64, usize)>> = BinaryHeap::new();
        for &src in sources {
            if src < self.zone_count {
                best[src] = 0.;
                owner[src] = Some(src);
                heap.push(Reverse((0, src)));
            }
        }
        while let Some(Reverse((c_bits, u))) = heap.pop() {
            let cost = f64::from_bits(c_bits);
            if cost > best[u] || cost > limit {
                continue;
            }
            let src = owner[u];
            for &e in &self.adj[u] {
                if e.is_door {
                    continue;
                }
                let next = cost + e.cost_m;
                if next < best[e.to] && next <= limit {
                    best[e.to] = next;
                    owner[e.to] = src;
                    heap.push(Reverse((next.to_bits(), e.to)));
                }
            }
        }
        owner
    }

    #[allow(dead_code)]
    pub(crate) fn region_zone(&self, region_idx: usize) -> Option<usize> {
        self.region_to_zone
            .get(region_idx)
            .copied()
            .filter(|&z| z < self.zone_count)
    }
}

fn push_edge(adj: &mut [Vec<GraphEdge>], a: usize, b: usize, cost_m: f64, is_door: bool) {
    if a == b || !cost_m.is_finite() || cost_m <= 0. {
        return;
    }
    insert_min_edge(&mut adj[a], b, cost_m, is_door);
    insert_min_edge(&mut adj[b], a, cost_m, is_door);
}

fn insert_min_edge(list: &mut Vec<GraphEdge>, to: usize, cost_m: f64, is_door: bool) {
    if let Some(existing) = list.iter_mut().find(|e| e.to == to && e.is_door == is_door) {
        existing.cost_m = existing.cost_m.min(cost_m);
    } else {
        list.push(GraphEdge {
            to,
            cost_m,
            is_door,
        });
    }
}

fn region_danger_flags(
    inputs: &SettlementInputs<'_>,
    ground: &GroundReader<'_>,
) -> Result<Vec<bool>, String> {
    let mut out = vec![false; inputs.natural.regions.len()];
    for (ri, r) in inputs.natural.regions.iter().enumerate() {
        out[ri] = ground
            .at(r.conditions.valley)?
            .is_some_and(|g| g.hard_unpeopled);
    }
    Ok(out)
}

fn add_overland_links(
    inputs: &SettlementInputs<'_>,
    zones: &[RuralZone],
    region_to_zone: &[usize],
    danger: &[bool],
    adj: &mut [Vec<GraphEdge>],
) {
    let regions = &inputs.natural.regions;
    for link in &inputs.natural.links {
        let (a, b) = (link.a as usize, link.b as usize);
        let (Some(&za), Some(&zb)) = (region_to_zone.get(a), region_to_zone.get(b)) else {
            continue;
        };
        if za >= zones.len() || zb >= zones.len() {
            continue;
        }
        let d = dist_m(zones[za].center, zones[zb].center, inputs.wrap).max(10_000.);
        let rise = (link.pass_m - regions[a].conditions.height_m).abs()
            + (link.pass_m - regions[b].conditions.height_m).abs();
        let slope = (rise / d).clamp(0., 1.);
        let grade = (1. + TOBLER_SLOPE * slope).clamp(1., 4.5);
        let relief_mult = |r: Relief| -> f64 {
            match r {
                Relief::Mountain => 1.35,
                Relief::Ice => 2.8,
                _ => 1.,
            }
        };
        let relief =
            relief_mult(regions[a].character.relief).max(relief_mult(regions[b].character.relief));
        let hazard = if danger[a] || danger[b] {
            DANGER_LINK_MULT
        } else {
            1.
        };
        push_edge(adj, za, zb, d * grade * relief * hazard, false);
    }
}

fn add_river_links(inputs: &SettlementInputs<'_>, zones: &[RuralZone], adj: &mut [Vec<GraphEdge>]) {
    for reach in &inputs.water.reaches {
        if reach.depth_m < REGION_NAVIGABLE_DEPTH_M {
            continue;
        }
        let factor = if reach.depth_m >= NAVIGABLE_DEPTH_M {
            MAJOR_RIVER_FACTOR
        } else {
            BARGE_RIVER_FACTOR
        };
        let Some(path) = crate::spatial::trace_paths(&reach.geometry)
            .into_iter()
            .next()
        else {
            continue;
        };
        if path.len() < 2 {
            continue;
        }
        let mut prev_zone: Option<(usize, Point)> = None;
        for pos in [path[0], path[path.len() / 2], path[path.len() - 1]] {
            let p = xy(pos);
            let zi = zones.iter().position(|z| zone_contains(z, p, inputs.wrap));
            if let Some(zi) = zi {
                if let Some((pz, pp)) = prev_zone {
                    if pz != zi {
                        let d = dist_m(pp, p, inputs.wrap).max(5_000.);
                        push_edge(adj, pz, zi, d * factor, false);
                    }
                }
                prev_zone = Some((zi, p));
            }
        }
    }
}

fn add_coastal_links(
    inputs: &SettlementInputs<'_>,
    zones: &[RuralZone],
    region_to_zone: &[usize],
    adj: &mut [Vec<GraphEdge>],
) {
    let coastal: Vec<usize> = inputs
        .natural
        .regions
        .iter()
        .enumerate()
        .filter(|(_, r)| r.conditions.coast_km > 0.)
        .filter_map(|(ri, _)| region_to_zone.get(ri).copied().filter(|&z| z < zones.len()))
        .collect();
    for i in 0..coastal.len() {
        for j in (i + 1)..coastal.len() {
            let (za, zb) = (coastal[i], coastal[j]);
            let d = dist_m(zones[za].center, zones[zb].center, inputs.wrap);
            if d <= COASTAL_HOP_MAX_M {
                push_edge(adj, za, zb, SEA_EMBARK_TOLL_M + d * SEA_COST_FACTOR, false);
            }
        }
    }
}

fn add_door_and_corridor_links(
    inputs: &SettlementInputs<'_>,
    zones: &[RuralZone],
    adj: &mut [Vec<GraphEdge>],
) {
    add_door_links(inputs, zones, adj);
    add_corridor_links(inputs, zones, adj);
}

fn add_door_links(inputs: &SettlementInputs<'_>, zones: &[RuralZone], adj: &mut [Vec<GraphEdge>]) {
    let tears: BTreeMap<Id, Point> = inputs
        .magic
        .crafts()
        .flat_map(|(_, c)| &c.tears)
        .map(|t| (t.id, t.point))
        .collect();
    for tear in inputs.magic.crafts().flat_map(|(_, c)| &c.tears) {
        let Some(&q) = tear.partner.and_then(|pid| tears.get(&pid)) else {
            continue;
        };
        let za = zones
            .iter()
            .position(|z| zone_contains(z, tear.point, inputs.wrap));
        let zb = zones.iter().position(|z| zone_contains(z, q, inputs.wrap));
        if let (Some(za), Some(zb)) = (za, zb) {
            push_edge(adj, za, zb, DOOR_PASSAGE_M, true);
        }
    }
}

fn add_corridor_links(
    inputs: &SettlementInputs<'_>,
    zones: &[RuralZone],
    adj: &mut [Vec<GraphEdge>],
) {
    let Some(chronicle) = inputs.chronicle else {
        return;
    };
    for corr in &chronicle.corridors {
        if corr.kind == CorridorKind::Contested || corr.waypoints.len() < 2 {
            continue;
        }
        let is_door = matches!(corr.mode, crate::civilization::chronicle::EdgeMode::Door);
        let za = zones
            .iter()
            .position(|z| zone_contains(z, corr.waypoints[0], inputs.wrap));
        let zb = zones
            .iter()
            .position(|z| zone_contains(z, *corr.waypoints.last().unwrap(), inputs.wrap));
        let (Some(za), Some(zb)) = (za, zb) else {
            continue;
        };
        if is_door {
            push_edge(adj, za, zb, DOOR_PASSAGE_M, true);
        } else {
            discount_corridor_edge(&mut adj[za], zb);
            discount_corridor_edge(&mut adj[zb], za);
        }
    }
}

fn discount_corridor_edge(edges: &mut [GraphEdge], to: usize) {
    if let Some(edge) = edges.iter_mut().find(|e| e.to == to && !e.is_door) {
        edge.cost_m *= 0.85;
    }
}
