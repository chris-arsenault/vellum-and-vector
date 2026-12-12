use super::{
    grower::PlanarState,
    network::{
        build_convergence_squares, curve_local_approach, curve_street_trace, point_along_polyline,
        scaled_standalone_place_footprint, size_network_hierarchy, OpenSquare, SquareCandidate,
        StreetField,
    },
    *,
};
use crate::{
    chance::{Chance, Noise},
    urban::{DestinationKind, DistrictTrait},
};
use atlas_catalogue::Closed;
use atlas_hpc::UnionFind;

pub use super::network::OpenSquare as StreetSquare;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum StreetKind {
    Principal,
    Street,
    Lane,
    Alley,
    Track,
}
impl StreetKind {
    pub const ALL: [Self; 5] = [
        Self::Principal,
        Self::Street,
        Self::Lane,
        Self::Alley,
        Self::Track,
    ];
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FixedWay {
    pub id: Id,
    pub geometry: Geometry,
    pub width_m: f64,
    pub kind: StreetKind,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FixedCrossing {
    pub id: Id,
    pub way: Id,
    pub water: Id,
    pub near: Point,
    pub within_m: f64,
    pub bridge: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RouteRequest {
    pub id: Id,
    pub from: Point,
    pub to: Point,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StreetControls {
    pub density: f64,
    pub order: f64,
    pub connectivity: f64,
    pub through_traffic: f64,
    pub width_m: f64,
    pub frontage_depth_m: f64,
    pub fixed: Vec<FixedWay>,
    pub crossings: Vec<FixedCrossing>,
    pub requests: Vec<RouteRequest>,
    pub protected: Vec<Geometry>,
}
impl Default for StreetControls {
    fn default() -> Self {
        Self {
            density: 0.55,
            order: 0.45,
            connectivity: 0.42,
            through_traffic: 0.5,
            width_m: 5.5,
            frontage_depth_m: 20.,
            fixed: vec![],
            crossings: vec![],
            requests: vec![],
            protected: vec![],
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Link {
    pub id: Id,
    pub from: Point,
    pub to: Point,
    #[serde(default)]
    pub path: Vec<Point>,
    pub from_node: Id,
    pub to_node: Id,
    pub width_m: f64,
    pub kind: StreetKind,
    pub source: Option<Id>,
    pub inherited: bool,
    #[serde(default)]
    pub stairs: bool,
    #[serde(default)]
    pub locally_refined: bool,
}
impl Link {
    pub fn axis(&self) -> Geometry {
        if self.path.len() >= 2 {
            polyline_geom(&self.path)
        } else {
            line(self.from, self.to)
        }
    }
    pub fn length_m(&self) -> f64 {
        if self.path.len() >= 2 {
            polyline_length(&self.path)
        } else {
            distance(self.from, self.to)
        }
    }
    pub fn segments(&self) -> Vec<(Point, Point)> {
        if self.path.len() >= 2 {
            self.path.windows(2).map(|w| (w[0], w[1])).collect()
        } else {
            vec![(self.from, self.to)]
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StreetCrossing {
    pub id: Id,
    pub link: Id,
    pub water: Id,
    pub geometry: Geometry,
    pub bridge: bool,
    #[serde(default)]
    pub inherited: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoadGrade {
    pub cause: Id,
    pub support: Geometry,
    pub axis: Geometry,
    pub ends_m: [f64; 2],
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AccessNetwork {
    pub links: Vec<Link>,
    pub pinned_ways: Vec<FixedWay>,
    pub crossings: Vec<StreetCrossing>,
    pub grades: Vec<RoadGrade>,
    #[serde(default)]
    pub squares: Vec<OpenSquare>,
    pub areas: Vec<Neighborhood>,
    pub reserved: Vec<Geometry>,
    pub water: Vec<Geometry>,
    /// Accepted approach node for an inherited place, district destination or farm.
    pub approaches: BTreeMap<Id, Id>,
    pub unmet: Vec<Id>,
}

impl AccessNetwork {
    pub fn features(&self) -> Vec<ProcessFeature> {
        let mut f: Vec<_> = self
            .links
            .iter()
            .filter(|r| (!r.inherited && r.source.is_none()) || r.locally_refined)
            .map(|r| {
                feature(
                    r.id,
                    "roads",
                    r.kind.item().feature_kind,
                    r.axis(),
                    json!({
                        "widthM": r.width_m,
                        "from": r.from_node,
                        "to": r.to_node,
                        "route": r.source,
                        "stairs": r.stairs,
                        "refinedApproach": r.locally_refined,
                    }),
                )
            })
            .collect();
        f.extend(self.pinned_ways.iter().map(|r| {
            feature(
                r.id,
                "roads",
                r.kind.item().feature_kind,
                r.geometry.clone(),
                json!({"widthM": r.width_m, "pinned": true}),
            )
        }));
        f.extend(self.crossings.iter().filter(|c| !c.inherited).map(|c| {
            feature(
                c.id,
                "roads",
                if c.bridge { "bridge" } else { "ford" },
                c.geometry.clone(),
                json!({"route": c.link, "water": c.water}),
            )
        }));
        f.extend(self.squares.iter().map(|sq| {
            feature(
                sq.id,
                "plots",
                "square",
                sq.geometry.clone(),
                json!({
                    "settlement": sq.settlement,
                    "district": sq.district,
                    "name": sq.label,
                    "cause": sq.cause,
                }),
            )
        }));
        f
    }

    pub fn generate(i: &StreetInputs<'_>, seed: u64, c: &StreetControls) -> Result<Self, String> {
        shares(&[c.density, c.order, c.connectivity, c.through_traffic])?;
        positive(&[c.width_m, c.frontage_depth_m])?;
        let k = i.urban.kernel;
        let waters = water(i)?;
        let mut result = Self {
            areas: i.neighborhoods(seed)?,
            reserved: c.protected.clone(),
            water: waters.iter().map(|(_, g, _)| g.clone()).collect(),
            ..Default::default()
        };
        let InitialContext { fixed, hotspots } = initial_ways(i, c, &waters, seed, &mut result)?;
        let obstacle = collect_obstacles(k, i.urban.selection, &result.reserved)?;
        let anchors = collect_fixed_segments(&fixed);
        let field = StreetField::build(i, k.bounds(i.urban.selection)?, &anchors, &waters, seed)?;
        // Resolve every neighborhood's street style directly from its existing civic, social,
        // trait, magic craft, and measured physical-site signals.
        for area in &mut result.areas {
            let site = field.site_signals(k, &area.geometry)?;
            area.style = resolve_street_style(area, site, c, seed);
        }
        let mut network = Builder {
            input: i,
            c,
            waters: &waters,
            obstacle: obstacle.as_ref(),
            square_obstacle: None,
            field: &field,
            nodes: vec![],
            indices: BTreeMap::new(),
            edges: BTreeSet::new(),
            fixed_node_count: 0,
            result: &mut result,
        };
        network.fixed_ways(&fixed)?;
        network.fixed_node_count = network.nodes.len();
        network.pinned_crossings()?;
        network.place_squares(&hotspots, seed)?;
        let mut state = network.initial_planar_state()?;
        network.grow_all_areas(&mut state, seed)?;
        let seeking = network.destinations(&hotspots, &mut state)?;
        for r in &c.requests {
            if !(network.allowed(r.from)? && network.allowed(r.to)?) {
                return Err(format!(
                    "Route {} has a protected, flooded or outside approach",
                    r.id
                ));
            }
            network.ensure_node(r.from, &mut state);
            network.ensure_node(r.to, &mut state);
        }
        network.connect_destinations_and_requests(&seeking, &mut state, seed)?;
        network.cut_deep_blocks(seed)?;
        size_network_hierarchy(k, &mut network.result.links, &network.result.areas, c)?;
        record_approaches(&mut network, seeking);
        Ok(result)
    }
}

fn collect_obstacles(
    k: &dyn SpatialKernel,
    selection: &Geometry,
    reserved: &[Geometry],
) -> Result<Option<Geometry>, String> {
    let mut active = Vec::new();
    for g in reserved {
        if k.relation(selection, g, Predicate::Intersects)? {
            active.push(g.clone());
        }
    }
    union(k, active)
}

fn collect_fixed_segments(fixed: &[(FixedWay, bool, bool)]) -> Vec<(Point, Point)> {
    let mut segs = Vec::new();
    for (w, _, _) in fixed {
        let mut lines = Vec::new();
        traces(&w.geometry, &mut lines);
        for l in lines {
            for pair in l.windows(2) {
                segs.push((pair[0], pair[1]));
            }
        }
    }
    segs
}

fn record_approaches(network: &mut Builder<'_, '_>, seeking: Vec<(Id, Point)>) {
    let attached: BTreeSet<_> = network
        .result
        .links
        .iter()
        .flat_map(|l| [l.from_node, l.to_node])
        .collect();
    for (source, p) in seeking {
        let node = network.node_id(p);
        if attached.contains(&node) {
            network.result.approaches.insert(source, node);
        } else {
            network.result.unmet.push(source);
        }
    }
}

pub(super) struct FocalAnchor {
    pub id: Id,
    pub settlement: Id,
    pub center: Point,
    pub label: String,
    pub prominence: f64,
}

struct InitialContext {
    /// `(way, inherited, locally_refined)`
    fixed: Vec<(FixedWay, bool, bool)>,
    hotspots: Vec<FocalAnchor>,
}

pub(super) struct GradeStats {
    pub ends: [f64; 2],
    pub max_grade: f64,
    pub crest: f64,
    pub length: f64,
}

fn initial_ways(
    i: &StreetInputs<'_>,
    c: &StreetControls,
    waters: &[(Id, Geometry, f64)],
    seed: u64,
    result: &mut AccessNetwork,
) -> Result<InitialContext, String> {
    let mut fixed: Vec<(FixedWay, bool, bool)> = Vec::new();
    let mut hotspots: Vec<FocalAnchor> = Vec::new();
    let standalone = i.layout.is_none();
    for w in &i.urban.ways.segments {
        let Some(width_m) = w.mode.ground_width_m() else {
            continue;
        };
        let geom = if standalone {
            curve_regional_way(i, &w.geometry, waters, c.order, seed)?
        } else {
            w.geometry.clone()
        };
        fixed.push((
            FixedWay {
                id: w.id,
                geometry: geom,
                width_m,
                kind: StreetKind::Principal,
            },
            true,
            standalone,
        ));
    }
    if let Some(layout) = i.layout {
        city_works(i, layout, c.width_m, waters, &mut fixed, result)?;
        collect_city_hotspots(i, &mut hotspots)?;
    } else {
        collect_standalone_places(i, seed, &mut hotspots, result)?;
    }
    fixed.extend(c.fixed.iter().cloned().map(|w| (w, false, false)));
    Ok(InitialContext { fixed, hotspots })
}

fn collect_city_hotspots(
    i: &StreetInputs<'_>,
    hotspots: &mut Vec<FocalAnchor>,
) -> Result<(), String> {
    let k = i.urban.kernel;
    let Some(program) = i.program else {
        return Ok(());
    };
    for d in &program.destinations {
        if d.kind == DestinationKind::Hotspot
            && k.relation(i.urban.selection, &pt(d.center), Predicate::Covers)?
        {
            hotspots.push(FocalAnchor {
                id: d.id,
                settlement: d.settlement,
                center: d.center,
                label: d.label.clone(),
                prominence: 0.75,
            });
        }
    }
    Ok(())
}

fn collect_standalone_places(
    i: &StreetInputs<'_>,
    seed: u64,
    hotspots: &mut Vec<FocalAnchor>,
    result: &mut AccessNetwork,
) -> Result<(), String> {
    use crate::civilization::catalogues::places::UrbanPlaceRole;
    let k = i.urban.kernel;
    let draw = Chance::for_seed(seed, "standalone place orientation");
    for place in &i.urban.places.sites {
        if !k.relation(i.urban.selection, &pt(place.center), Predicate::Covers)? {
            continue;
        }
        let spec = place.kind.item();
        match spec.urban_role {
            UrbanPlaceRole::Outskirt => (),
            UrbanPlaceRole::MajorWork => {
                let bearing = draw.unit(place.center) * std::f64::consts::PI;
                if let Some(fp) = scaled_standalone_place_footprint(place, bearing) {
                    result.reserved.push(fp);
                }
                hotspots.push(FocalAnchor {
                    id: place.id,
                    settlement: place.settlement,
                    center: place.center,
                    label: place
                        .name
                        .clone()
                        .unwrap_or_else(|| spec.feature_kind.to_string()),
                    prominence: 0.85,
                });
            }
            UrbanPlaceRole::Hotspot => hotspots.push(FocalAnchor {
                id: place.id,
                settlement: place.settlement,
                center: place.center,
                label: place
                    .name
                    .clone()
                    .unwrap_or_else(|| spec.feature_kind.to_string()),
                prominence: 0.7,
            }),
        }
    }
    Ok(())
}

fn curve_regional_way(
    i: &StreetInputs<'_>,
    geom: &Geometry,
    waters: &[(Id, Geometry, f64)],
    order: f64,
    seed: u64,
) -> Result<Geometry, String> {
    let k = i.urban.kernel;
    let Some(clipped) = k.overlay(i.urban.selection, geom, Overlay::Intersection)? else {
        return Ok(geom.clone());
    };
    let mut pieces = Vec::new();
    traces(&clipped, &mut pieces);
    if pieces.is_empty() {
        return Ok(geom.clone());
    }
    let mut curved = Vec::with_capacity(pieces.len());
    for piece in pieces {
        let pts = curve_local_approach(i, &piece, waters, order, seed)?;
        curved.push(pts.into_iter().map(Position::XY).collect::<Vec<_>>());
    }
    Ok(if curved.len() == 1 {
        Geometry::LineString {
            coordinates: curved.pop().unwrap(),
        }
    } else {
        Geometry::MultiLineString {
            coordinates: curved,
        }
    })
}

fn city_works(
    i: &StreetInputs<'_>,
    layout: &CityLayout,
    width: f64,
    waters: &[(Id, Geometry, f64)],
    fixed: &mut Vec<(FixedWay, bool, bool)>,
    result: &mut AccessNetwork,
) -> Result<(), String> {
    let k = i.urban.kernel;
    let selection = i.urban.selection;
    for w in &layout.works {
        match w.kind {
            WorkKind::PrincipalWay => fixed.push((
                FixedWay {
                    id: w.id,
                    geometry: w.geometry.clone(),
                    width_m: w.width_m,
                    kind: StreetKind::Principal,
                },
                true,
                false,
            )),
            WorkKind::Bridge => {
                if k.relation(selection, &w.geometry, Predicate::Intersects)? {
                    let water_id = waters
                        .iter()
                        .find(|(_, g, _)| {
                            k.relation(g, &w.geometry, Predicate::Intersects)
                                .unwrap_or(false)
                        })
                        .map_or(
                            w.related.first().copied().unwrap_or(Id::NIL),
                            |(id, _, _)| *id,
                        );
                    let route_id = w.related.get(1).copied().unwrap_or(w.id);
                    result.crossings.push(StreetCrossing {
                        id: w.id,
                        link: route_id,
                        water: water_id,
                        geometry: w.geometry.clone(),
                        bridge: true,
                        inherited: true,
                    });
                }
            }
            WorkKind::Reservation | WorkKind::Park => result.reserved.push(w.geometry.clone()),
            WorkKind::Wall => {
                if let Some(mut wall) = k.buffer(&w.geometry, (w.width_m * 0.5).max(1.))? {
                    for gate in layout.works.iter().filter(|g| g.kind == WorkKind::Gate) {
                        if let Some(open) = k.buffer(&gate.geometry, gate.width_m.max(width))? {
                            let Some(rest) = cut(k, wall.clone(), &open)? else {
                                continue;
                            };
                            wall = rest;
                        }
                    }
                    result.reserved.push(wall);
                }
            }
            _ => (),
        }
    }
    Ok(())
}

pub(super) type Key = (i64, i64);
pub(super) fn key(p: Point) -> Key {
    ((p[0] * 1000.).round() as i64, (p[1] * 1000.).round() as i64)
}

pub(super) struct Builder<'a, 'b> {
    pub(super) input: &'b StreetInputs<'a>,
    pub(super) c: &'b StreetControls,
    pub(super) waters: &'b [(Id, Geometry, f64)],
    pub(super) obstacle: Option<&'b Geometry>,
    pub(super) square_obstacle: Option<Geometry>,
    pub(super) field: &'b StreetField,
    pub(super) nodes: Vec<Point>,
    pub(super) indices: BTreeMap<Key, usize>,
    pub(super) edges: BTreeSet<(usize, usize)>,
    pub(super) fixed_node_count: usize,
    pub(super) result: &'b mut AccessNetwork,
}

impl Builder<'_, '_> {
    fn pinned_crossings(&mut self) -> Result<(), String> {
        let k = self.input.urban.kernel;
        for pin in &self.c.crossings {
            if pin.id == Id::NIL || pin.within_m < 0. || !pin.within_m.is_finite() {
                return Err("A crossing needs its identity and finite search area".into());
            }
            let water = self
                .waters
                .iter()
                .find(|(id, _, _)| *id == pin.water)
                .ok_or("The pinned crossing needs its water body")?;
            let max_span = if pin.bridge {
                BRIDGE_MAX_SPAN_M
            } else {
                FORD_MAX_WIDTH_M
            };
            let mut best = None;
            for link in self
                .result
                .links
                .iter()
                .filter(|l| l.source == Some(pin.way))
            {
                if let Some(g) = k.overlay(&link.axis(), &water.1, Overlay::Intersection)? {
                    let length = k.length(&g)?;
                    let dist = k.distance(&g, &pt(pin.near))?;
                    if length > 0.1
                        && length <= max_span
                        && dist <= pin.within_m
                        && best.as_ref().is_none_or(|(d, _, _)| dist < *d)
                    {
                        best = Some((dist, link.id, g));
                    }
                }
            }
            let (_, link, geometry) = best.ok_or_else(|| {
                format!(
                    "Pinned crossing {} lacks compatible banks on its fixed approach",
                    pin.id
                )
            })?;
            self.result.crossings.push(StreetCrossing {
                id: pin.id,
                link,
                water: pin.water,
                geometry,
                bridge: pin.bridge,
                inherited: false,
            });
        }
        Ok(())
    }

    pub(super) fn node_id(&self, p: Point) -> Id {
        self.input
            .lineage
            .of_world_kind("street junction", &format!("{:?}", key(p)))
    }

    pub(super) fn node(&mut self, p: Point) -> usize {
        *self.indices.entry(key(p)).or_insert_with(|| {
            self.nodes.push(p);
            self.nodes.len() - 1
        })
    }

    pub(super) fn allowed(&self, p: Point) -> Result<bool, String> {
        let k = self.input.urban.kernel;
        if !k.relation(self.input.urban.selection, &pt(p), Predicate::Covers)? {
            return Ok(false);
        }
        if let Some(mask) = self.obstacle {
            if k.relation(mask, &pt(p), Predicate::Covers)? {
                return Ok(false);
            }
        }
        if let Some(sq) = &self.square_obstacle {
            if k.relation(sq, &pt(p), Predicate::Covers)? {
                return Ok(false);
            }
        }
        for (_, g, _) in self.waters {
            if k.relation(g, &pt(p), Predicate::Covers)? {
                return Ok(false);
            }
        }
        Ok((self.input.urban.height)(p)? >= 0.)
    }

    pub(super) fn far_enough(&self, p: Point, min_dist: f64) -> bool {
        !self.nodes.iter().any(|&q| distance(p, q) < min_dist)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Pushing a polyline street link records junction nodes, curve path, hierarchy tier, provenance, stairs, and local refinement"
    )]
    pub(super) fn push_link(
        &mut self,
        nodes: [usize; 2],
        path: Vec<Point>,
        width: f64,
        kind: StreetKind,
        source: Option<Id>,
        inherited: bool,
        stairs: bool,
        locally_refined: bool,
    ) -> Option<Id> {
        let [a, b] = nodes;
        if a == b || !self.edges.insert((a.min(b), a.max(b))) {
            return None;
        }
        let from = self.nodes[a];
        let to = self.nodes[b];
        let path = if path.len() >= 2 {
            path
        } else {
            vec![from, to]
        };
        let from_node = self.node_id(from);
        let to_node = self.node_id(to);
        let id = child(
            source.unwrap_or(self.input.lineage.area),
            &format!("street span/{from_node}/{to_node}"),
        );
        self.result.links.push(Link {
            id,
            from,
            to,
            path,
            from_node,
            to_node,
            width_m: width,
            kind,
            source,
            inherited,
            stairs,
            locally_refined,
        });
        Some(id)
    }

    fn fixed_ways(&mut self, fixed: &[(FixedWay, bool, bool)]) -> Result<(), String> {
        let k = self.input.urban.kernel;
        let mut corridors = vec![];
        let mut owners = vec![];
        for (w, inherited, refined) in fixed {
            positive(&[w.width_m])?;
            let mut pieces = vec![];
            if let Some(g) = k.overlay(
                self.input.urban.selection,
                &w.geometry,
                Overlay::Intersection,
            )? {
                traces(&g, &mut pieces);
                if !*inherited {
                    self.result.pinned_ways.push(FixedWay {
                        geometry: g,
                        ..w.clone()
                    });
                }
            }
            if !*inherited && pieces.is_empty() {
                return Err("A pinned street needs a line within the selection".into());
            }
            for piece in pieces {
                if piece.len() >= 2 {
                    corridors.push(polyline_geom(&piece));
                    owners.push((w, *inherited, *refined));
                }
            }
        }
        if corridors.is_empty() {
            return Ok(());
        }
        let index = k.index(&corridors)?;
        let shape = union(k, corridors)?.ok_or("Fixed streets do not contain linework")?;
        let mut lines = vec![];
        traces(&shape, &mut lines);
        let span_target = (self.c.frontage_depth_m * 1.9).clamp(24., 55.);
        for l in lines {
            if l.len() < 2 {
                continue;
            }
            let mid = point_along_polyline(&l, polyline_length(&l) * 0.5);
            let nearest = index
                .nearest(Position::XY(mid))?
                .ok_or("Fixed span lost its parent route")?;
            let (w, inherited, refined) = owners[nearest];
            let total = polyline_length(&l);
            let count = (total / span_target).ceil().max(1.) as usize;
            let mut prev = self.node(l[0]);
            for n in 1..=count {
                let d0 = total * (n - 1) as f64 / count as f64;
                let d1 = total * n as f64 / count as f64;
                let sub = sub_polyline(&l, d0, d1);
                let next = self.node(*sub.last().unwrap());
                self.push_link(
                    [prev, next],
                    sub,
                    w.width_m,
                    w.kind,
                    Some(w.id),
                    inherited,
                    false,
                    refined,
                );
                prev = next;
            }
        }
        Ok(())
    }

    fn initial_planar_state(&self) -> Result<PlanarState, String> {
        let k = self.input.urban.kernel;
        let mut groups = UnionFind::new(self.nodes.len());
        for n in 0..self.nodes.len() {
            groups.make(n);
        }
        let mut deg = vec![0usize; self.nodes.len()];
        for &(a, b) in &self.edges {
            groups.union(a, b);
            deg[a] += 1;
            deg[b] += 1;
        }
        let mut accepted_axes = Vec::with_capacity(self.result.links.len());
        let mut accepted_bounds = BoundsIndex::default();
        let mut link_indices = Vec::with_capacity(self.result.links.len());
        for (idx, l) in self.result.links.iter().enumerate() {
            let axis = l.axis();
            accepted_bounds.push(k.bounds(&axis)?);
            accepted_axes.push(axis);
            link_indices.push(idx);
        }
        Ok(PlanarState {
            groups,
            deg,
            accepted_axes,
            accepted_bounds,
            link_indices,
        })
    }

    fn place_squares(&mut self, hotspots: &[FocalAnchor], seed: u64) -> Result<(), String> {
        let k = self.input.urban.kernel;
        let candidates = self.gather_square_candidates(hotspots, seed)?;
        if candidates.is_empty() {
            return Ok(());
        }
        let formed =
            build_convergence_squares(self.input, &candidates, self.waters, self.obstacle, seed)?;
        let mut sq_masks = Vec::new();
        for (sq, ring) in formed {
            let ring_nodes: Vec<usize> = ring.iter().map(|&p| self.node(p)).collect();
            let ring_kind = if sq.label == "Grove clearing" || sq.label == "Common green" {
                StreetKind::Lane
            } else {
                StreetKind::Street
            };
            let ring_w = self.c.width_m * ring_kind.item().width_share;
            for i in 0..ring_nodes.len() {
                let a = ring_nodes[i];
                let b = ring_nodes[(i + 1) % ring_nodes.len()];
                let path = vec![self.nodes[a], self.nodes[b]];
                self.push_link([a, b], path, ring_w, ring_kind, None, false, false, false);
            }
            if let Some(inner) = k.buffer(&sq.geometry, -(self.c.width_m * 0.72).max(2.8))? {
                if let Some(poly) = polygon(inner) {
                    sq_masks.push(poly);
                }
            }
            self.result.squares.push(sq);
        }
        self.square_obstacle = union(k, sq_masks)?;
        Ok(())
    }

    fn gather_square_candidates(
        &self,
        hotspots: &[FocalAnchor],
        seed: u64,
    ) -> Result<Vec<SquareCandidate>, String> {
        let urban_areas: Vec<&Neighborhood> = self
            .result
            .areas
            .iter()
            .filter(|a| a.farm.is_none())
            .collect();
        if urban_areas.is_empty() {
            return Ok(vec![]);
        }
        let mut out = Vec::new();
        self.add_junction_squares(&urban_areas, &mut out);
        self.add_hotspot_squares(&urban_areas, hotspots, &mut out);
        if self.input.layout.is_none() {
            self.add_standalone_contextual_squares(&urban_areas, seed, &mut out)?;
        } else {
            self.add_district_style_squares(&urban_areas, seed, &mut out)?;
        }
        Ok(out)
    }

    fn add_junction_squares(&self, urban_areas: &[&Neighborhood], out: &mut Vec<SquareCandidate>) {
        let k = self.input.urban.kernel;
        let mut deg = vec![0usize; self.nodes.len()];
        for &(a, b) in &self.edges {
            deg[a] += 1;
            deg[b] += 1;
        }
        for (idx, &d) in deg.iter().enumerate().filter(|(_, d)| **d >= 3) {
            let p = self.nodes[idx];
            let Some(area) = urban_areas.iter().find(|a| {
                k.relation(&a.geometry, &pt(p), Predicate::Covers)
                    .unwrap_or(false)
            }) else {
                continue;
            };
            let spec = area.style.item();
            let grain = GrainProfile::resolve(area, self.c);
            let (road_ang, _) = self.field.anchor_at(p);
            let (form, label) = if area.district.is_none() && area.demand.green > 0.42 {
                (SquareForm::IrregularGreen, "Common green".to_string())
            } else {
                (spec.square_form, style_square_label(spec.square_form))
            };
            // Offset standalone junction squares cleanly beside the road so highways frame an edge
            // rather than slicing straight across the middle of the square.
            let center = if area.district.is_none() {
                let off = grain.square_radius_m * 0.78 + self.c.width_m * 0.6;
                let perp = [-road_ang.sin(), road_ang.cos()];
                let shifted = [p[0] + perp[0] * off, p[1] + perp[1] * off];
                if k.relation(&area.geometry, &pt(shifted), Predicate::Covers)
                    .unwrap_or(false)
                {
                    shifted
                } else {
                    p
                }
            } else {
                p
            };
            out.push(SquareCandidate {
                id: child(area.id, &format!("junction square {idx}")),
                settlement: area.settlement,
                district: area.district,
                center,
                radius_m: grain.square_radius_m,
                bearing: road_ang,
                form,
                priority: 1.0 + 0.3 * d as f64 + area.demand.trade,
                label,
                cause: "street convergence open space".into(),
            });
        }
    }

    fn add_hotspot_squares(
        &self,
        urban_areas: &[&Neighborhood],
        hotspots: &[FocalAnchor],
        out: &mut Vec<SquareCandidate>,
    ) {
        let k = self.input.urban.kernel;
        for h in hotspots {
            let Some(area) = urban_areas.iter().find(|a| {
                a.settlement == h.settlement
                    && k.relation(&a.geometry, &pt(h.center), Predicate::Covers)
                        .unwrap_or(false)
            }) else {
                continue;
            };
            let spec = area.style.item();
            let grain = GrainProfile::resolve(area, self.c);
            out.push(SquareCandidate {
                id: child(h.id, "focal square"),
                settlement: h.settlement,
                district: area.district,
                center: h.center,
                radius_m: (grain.square_radius_m * 0.90).clamp(11., 30.),
                bearing: self.field.angle_at(h.center),
                form: spec.square_form,
                priority: 0.85 + h.prominence + area.demand.civic,
                label: format!("{} Square", h.label),
                cause: format!("focal open space at {}", h.label),
            });
        }
    }

    fn add_standalone_contextual_squares(
        &self,
        urban_areas: &[&Neighborhood],
        seed: u64,
        out: &mut Vec<SquareCandidate>,
    ) -> Result<(), String> {
        let k = self.input.urban.kernel;
        for s in &self.input.urban.settlements.centers {
            let Some(area) = urban_areas.iter().find(|a| a.settlement == s.id) else {
                continue;
            };
            if !k.relation(&area.geometry, &pt(s.center), Predicate::Covers)? {
                continue;
            }
            let pop = s.census.unwrap_or(100) as f64;
            let draw = Chance::for_seed(seed, "standalone green").about(&s.id.to_bytes());
            // Tiny diffuse hamlets rarely need a formal square; only emit an off-road Common green
            // when green/civic pull or chance warrants one.
            if pop < 110. && area.demand.green < 0.44 && !draw.happens([pop, 1.], 0.35) {
                continue;
            }
            let spec = area.style.item();
            let grain = GrainProfile::resolve(area, self.c);
            let near_road = self
                .nodes
                .iter()
                .copied()
                .min_by(|a, b| distance(*a, s.center).total_cmp(&distance(*b, s.center)))
                .filter(|&p| distance(p, s.center) < 95.)
                .unwrap_or(s.center);
            let (road_ang, road_d) = self.field.anchor_at(near_road);
            let max_r = if pop < 120. { 15. } else { 27. };
            let radius =
                (grain.square_radius_m * (0.58 + 0.065 * pop.ln().min(6.))).clamp(10., max_r);
            // Tuck the square into the clearest open quadrant beside the road convergence so no
            // intersecting highway grazes or slices through the square edge.
            let center = if road_d < 22. {
                let off = radius * 1.28 + self.c.width_m * 0.9;
                let fixed_axes: Vec<Geometry> = self
                    .result
                    .links
                    .iter()
                    .filter(|l| l.inherited || l.source.is_some())
                    .map(Link::axis)
                    .collect();
                let mut best_pt = near_road;
                let mut best_clear = -1.0_f64;
                for q in 0..4 {
                    let ang = road_ang
                        + std::f64::consts::FRAC_PI_4
                        + (q as f64) * std::f64::consts::FRAC_PI_2;
                    let cand = [
                        near_road[0] + ang.cos() * off,
                        near_road[1] + ang.sin() * off,
                    ];
                    if !k.relation(&area.geometry, &pt(cand), Predicate::Covers)?
                        || !self.allowed(cand)?
                    {
                        continue;
                    }
                    let clear = fixed_axes
                        .iter()
                        .map(|ax| k.distance(&pt(cand), ax).unwrap_or(999.))
                        .fold(f64::INFINITY, f64::min);
                    if clear > best_clear {
                        best_clear = clear;
                        best_pt = cand;
                    }
                }
                best_pt
            } else {
                near_road
            };
            let is_green =
                pop < 650. || area.demand.green >= 0.42 || area.style == StreetStyle::GroveWeaving;
            let (form, label) = if area.style == StreetStyle::GroveWeaving {
                (SquareForm::GroveClearing, "Grove clearing".to_string())
            } else if is_green {
                (SquareForm::IrregularGreen, "Common green".to_string())
            } else {
                (spec.square_form, style_square_label(spec.square_form))
            };
            out.push(SquareCandidate {
                id: child(s.id, "village common square"),
                settlement: s.id,
                district: None,
                center,
                radius_m: radius,
                bearing: road_ang,
                form,
                priority: 0.70 + area.demand.trade * 0.35 + area.demand.green * 0.25,
                label,
                cause: "settlement nucleus green".into(),
            });
        }
        Ok(())
    }

    fn add_district_style_squares(
        &self,
        urban_areas: &[&Neighborhood],
        seed: u64,
        out: &mut Vec<SquareCandidate>,
    ) -> Result<(), String> {
        let k = self.input.urban.kernel;
        let sel_edge = k.boundary(self.input.urban.selection)?;
        for area in urban_areas {
            let area_m2 = k.area(&area.geometry)?;
            if area_m2 < 38_000. {
                continue;
            }
            let grain = GrainProfile::resolve(area, self.c);
            let draw = Chance::for_seed(seed, "district style square").about(&area.id.to_bytes());
            if area.style == StreetStyle::GroveWeaving {
                self.add_grove_clearings(area, area_m2, &grain, draw, out)?;
            } else if area.style == StreetStyle::WaterfrontComb
                && self.add_waterfront_quay(area, &grain, out)?
            {
                continue;
            } else {
                self.add_general_district_square(area, &grain, sel_edge.as_ref(), draw, out)?;
            }
        }
        Ok(())
    }

    fn add_grove_clearings(
        &self,
        area: &Neighborhood,
        area_m2: f64,
        grain: &GrainProfile,
        draw: Chance,
        out: &mut Vec<SquareCandidate>,
    ) -> Result<(), String> {
        let k = self.input.urban.kernel;
        let count = ((area_m2 / 85_000.).round() as usize).clamp(1, 3);
        let Bounds(x0, y0, x1, y1) = k.bounds(&area.geometry)?;
        for i in 0..count {
            for attempt in 0..10 {
                let px = x0
                    + (0.18 + 0.64 * draw.unit([i as f64 * 7. + attempt as f64, 1.])) * (x1 - x0);
                let py = y0
                    + (0.18 + 0.64 * draw.unit([i as f64 * 11. + attempt as f64, 2.])) * (y1 - y0);
                let p = [px, py];
                if k.relation(&area.geometry, &pt(p), Predicate::Covers)? && self.allowed(p)? {
                    out.push(SquareCandidate {
                        id: child(area.id, &format!("grove clearing {i}")),
                        settlement: area.settlement,
                        district: area.district,
                        center: p,
                        radius_m: (grain.square_radius_m
                            * (0.78 + 0.24 * draw.unit([i as f64, 5.])))
                        .clamp(13., 28.),
                        bearing: draw.unit([i as f64, 9.]) * std::f64::consts::PI,
                        form: SquareForm::GroveClearing,
                        priority: 0.78 + area.demand.green * 0.4,
                        label: "Grove clearing".into(),
                        cause: "preserved greenwood grove clearing".into(),
                    });
                    break;
                }
            }
        }
        Ok(())
    }

    fn add_waterfront_quay(
        &self,
        area: &Neighborhood,
        grain: &GrainProfile,
        out: &mut Vec<SquareCandidate>,
    ) -> Result<bool, String> {
        let k = self.input.urban.kernel;
        let Bounds(x0, y0, x1, y1) = k.bounds(&area.geometry)?;
        let mut best: Option<(f64, Point, f64)> = None;
        for gy in 0..7 {
            for gx in 0..7 {
                let p = [
                    x0 + (gx as f64 + 0.5) * (x1 - x0) / 7.,
                    y0 + (gy as f64 + 0.5) * (y1 - y0) / 7.,
                ];
                if !k.relation(&area.geometry, &pt(p), Predicate::Covers)? {
                    continue;
                }
                let (w_ang, w_dist) = self.field.water_at(p);
                if (18.0..=55.0).contains(&w_dist)
                    && best.is_none_or(|(bd, _, _)| (w_dist - 30.).abs() < (bd - 30.).abs())
                {
                    best = Some((w_dist, p, w_ang));
                }
            }
        }
        if let Some((_, p, w_ang)) = best {
            out.push(SquareCandidate {
                id: child(area.id, "quay apron"),
                settlement: area.settlement,
                district: area.district,
                center: p,
                radius_m: (grain.square_radius_m * 0.85).clamp(13., 26.),
                bearing: w_ang,
                form: SquareForm::QuayApron,
                priority: 0.82 + area.demand.trade * 0.35,
                label: "Quay Apron".into(),
                cause: "waterfront landing apron".into(),
            });
            return Ok(true);
        }
        Ok(false)
    }

    fn add_general_district_square(
        &self,
        area: &Neighborhood,
        grain: &GrainProfile,
        sel_edge: Option<&Geometry>,
        draw: Chance,
        out: &mut Vec<SquareCandidate>,
    ) -> Result<(), String> {
        let k = self.input.urban.kernel;
        let spec = area.style.item();
        let spring_bonus = if area.traits.contains(&DistrictTrait::Spring) {
            0.35
        } else {
            0.0
        };
        let warrant = spec.square_propensity
            * (0.45 + 0.55 * (0.5 * area.demand.trade + 0.5 * area.demand.civic))
            + spring_bonus;
        if area.style != StreetStyle::RadialCompass && !draw.happens([1., 2.], warrant) {
            return Ok(());
        }
        let base = xy(k.interior_position(&area.geometry)?);
        let center = if area.style == StreetStyle::RadialCompass {
            base
        } else {
            let ang = draw.angle([3., 4.]);
            let shift = (grain.block_span_m * (0.5 + 0.7 * draw.unit([5., 6.]))).min(70.);
            let cand = [base[0] + ang.cos() * shift, base[1] + ang.sin() * shift];
            if k.relation(&area.geometry, &pt(cand), Predicate::Covers)? && self.allowed(cand)? {
                cand
            } else {
                base
            }
        };
        let radius = (grain.square_radius_m * 0.88).clamp(13., 28.);
        if sel_edge.is_some_and(|b| k.distance(b, &pt(center)).unwrap_or(0.) < radius * 1.35) {
            return Ok(());
        }
        let (form, label) = if area.traits.contains(&DistrictTrait::Spring) {
            (SquareForm::IrregularGreen, "Common green".to_string())
        } else {
            (spec.square_form, style_square_label(spec.square_form))
        };
        let bearing = if form == SquareForm::TerracePlaza {
            let g = self.field.gradient_at(center);
            g[1].atan2(g[0]) + std::f64::consts::FRAC_PI_2
        } else {
            self.field.angle_at(center)
        };
        out.push(SquareCandidate {
            id: child(area.id, "ward style plaza"),
            settlement: area.settlement,
            district: area.district,
            center,
            radius_m: radius,
            bearing,
            form,
            priority: 0.72 + area.demand.trade * 0.35 + area.demand.civic * 0.35,
            label,
            cause: format!("{} district square", spec.entry.name),
        });
        Ok(())
    }

    fn destinations(
        &mut self,
        hotspots: &[FocalAnchor],
        state: &mut PlanarState,
    ) -> Result<Vec<(Id, Point)>, String> {
        let destinations = self.collect_destination_sites(hotspots);
        let mut seeking = vec![];
        for (id, site) in destinations {
            if !self.input.urban.kernel.relation(
                self.input.urban.selection,
                &site,
                Predicate::Intersects,
            )? {
                continue;
            }
            if let Some(p) = self.resolve_destination_approach(&site)? {
                self.ensure_node(p, state);
                seeking.push((id, p));
            } else {
                self.result.unmet.push(id);
            }
        }
        Ok(seeking)
    }

    fn collect_destination_sites(&self, hotspots: &[FocalAnchor]) -> Vec<(Id, Geometry)> {
        let i = self.input;
        let mut destinations: Vec<_> = i
            .working_land
            .tracts
            .iter()
            .map(|t| (t.id, pt(t.access)))
            .collect();
        for h in hotspots {
            destinations.push((h.id, pt(h.center)));
        }
        if let Some(program) = i.program {
            for d in &program.destinations {
                if d.kind == DestinationKind::Hotspot {
                    continue;
                }
                let reserved = i.layout.and_then(|l| l.works.iter().find(|w| w.id == d.id));
                destinations.push((
                    d.id,
                    reserved.map_or_else(|| pt(d.center), |w| w.geometry.clone()),
                ));
            }
        }
        destinations
    }

    fn resolve_destination_approach(&self, site: &Geometry) -> Result<Option<Point>, String> {
        let k = self.input.urban.kernel;
        if let Geometry::Point { coordinates } = site {
            let p = xy(*coordinates);
            if self.allowed(p)? {
                return Ok(Some(p));
            }
        }
        let Some(range) = k.buffer(site, self.c.width_m * 0.5 + 0.4)? else {
            return Ok(None);
        };
        let Some(boundary) = k.boundary(&range)? else {
            return Ok(None);
        };
        let mut best: Option<(f64, Point)> = None;
        for &p in &self.nodes {
            let position = xy(k.nearest_points(&pt(p), &boundary)?[1]);
            let d = distance(p, position);
            if best.is_none_or(|(v, _)| v > d) && self.allowed(position)? {
                best = Some((d, position));
            }
        }
        Ok(best.map(|(_, p)| p))
    }

    /// Connect any remaining unattached destination, farm access point, or explicit `RouteRequest`
    /// pair to the street network via curved physically-feasible links (bridging rivers <= 36 m,
    /// fording streams <= 4 m, grading <= 3.5 m, and rejecting unfeasible requests cleanly).
    fn connect_destinations_and_requests(
        &mut self,
        seeking: &[(Id, Point)],
        state: &mut PlanarState,
        seed: u64,
    ) -> Result<(), String> {
        let k = self.input.urban.kernel;
        let homes = union(
            k,
            self.result
                .areas
                .iter()
                .filter(|a| a.farm.is_none())
                .map(|a| a.geometry.clone())
                .collect(),
        )?;
        let bend_noise = Noise::new(Chance::for_seed(seed, "feeder curve field"), 68., 3);
        let requests = self.c.requests.clone();
        for r in &requests {
            self.fulfill_route_request(r, homes.as_ref(), &bend_noise, state)?;
        }
        for &(_, p) in seeking {
            let idx = self.indices[&key(p)];
            self.attach_node_to_network(idx, 260., homes.as_ref(), &bend_noise, state, false)?;
        }
        Ok(())
    }

    fn fulfill_route_request(
        &mut self,
        r: &RouteRequest,
        homes: Option<&Geometry>,
        bend_noise: &Noise,
        state: &mut PlanarState,
    ) -> Result<(), String> {
        for end in [r.from, r.to] {
            let idx = self.indices[&key(end)];
            self.attach_node_to_network(idx, 180., homes, bend_noise, state, true)?;
        }
        let a = self.indices[&key(r.from)];
        let b = self.indices[&key(r.to)];
        if state.groups.find(a) == state.groups.find(b) {
            return Ok(());
        }
        if self.try_connect_pair([a, b], homes, bend_noise, state, true)? {
            return Ok(());
        }
        let comp_a = state.groups.find(a);
        let comp_b = state.groups.find(b);
        let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
        for u in 0..self.nodes.len() {
            if state.groups.find(u) != comp_a {
                continue;
            }
            for v in 0..self.nodes.len() {
                if state.groups.find(v) == comp_b {
                    pairs.push((distance(self.nodes[u], self.nodes[v]), u, v));
                }
            }
        }
        pairs.sort_by(|x, y| x.0.total_cmp(&y.0));
        for (_, u, v) in pairs.into_iter().take(32) {
            if self.try_connect_pair([u, v], homes, bend_noise, state, true)? {
                return Ok(());
            }
        }
        if state.groups.find(a) != state.groups.find(b) {
            return Err(format!("No feasible route between the anchors of {}", r.id));
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Attaching an isolated destination node checks distance cap, homes mask, curve field, planar state, and fallback flag"
    )]
    fn attach_node_to_network(
        &mut self,
        idx: usize,
        max_dist: f64,
        homes: Option<&Geometry>,
        bend_noise: &Noise,
        state: &mut PlanarState,
        allow_straight: bool,
    ) -> Result<(), String> {
        if state.deg[idx] > 0 {
            return Ok(());
        }
        let p = self.nodes[idx];
        let mut peers: Vec<(f64, usize)> = (0..self.nodes.len())
            .filter(|&m| m != idx && state.deg[m] > 0)
            .map(|m| (distance(p, self.nodes[m]), m))
            .filter(|&(d, _)| d <= max_dist)
            .collect();
        peers.sort_by(|x, y| x.0.total_cmp(&y.0));
        for (_, m) in peers.into_iter().take(10) {
            if self.try_connect_pair([idx, m], homes, bend_noise, state, allow_straight)? {
                break;
            }
        }
        Ok(())
    }

    fn try_connect_pair(
        &mut self,
        [a, b]: [usize; 2],
        homes: Option<&Geometry>,
        bend_noise: &Noise,
        state: &mut PlanarState,
        allow_straight_fallback: bool,
    ) -> Result<bool, String> {
        let k = self.input.urban.kernel;
        if a == b || self.edges.contains(&(a.min(b), a.max(b))) {
            return Ok(false);
        }
        let (p, q) = (self.nodes[a], self.nodes[b]);
        let direct = distance(p, q);
        if direct < MIN_LINK_LENGTH_M {
            return Ok(false);
        }
        let mid_raw = between(p, q, 0.5);
        let in_homes = homes
            .map(|g| k.relation(g, &pt(mid_raw), Predicate::Covers))
            .transpose()?
            .unwrap_or(false);
        let countryside = !in_homes;
        let tier = if countryside {
            StreetKind::Track
        } else {
            StreetKind::Lane
        };
        let mut path = curve_street_trace(
            p,
            q,
            self.field,
            self.c.order,
            tier.item().curve_share,
            1.0,
            bend_noise,
            k,
            self.input.urban.selection,
        )?;
        let mut axis = polyline_geom(&path);
        if crosses_accepted_interior(k, &axis, p, q, &state.accepted_bounds, &state.accepted_axes)?
        {
            if !allow_straight_fallback {
                return Ok(false);
            }
            path = vec![p, q];
            axis = polyline_geom(&path);
            if crosses_accepted_interior(
                k,
                &axis,
                p,
                q,
                &state.accepted_bounds,
                &state.accepted_axes,
            )? {
                return Ok(false);
            }
        }
        if !k.relation(self.input.urban.selection, &axis, Predicate::Covers)? {
            return Ok(false);
        }
        let stats = self.measure_grade(&path)?;
        let stairs = !countryside
            && stats.max_grade > STAIRS_GRADE
            && stats.max_grade <= MAX_STAIRS_GRADE
            && stats.length <= 68.;
        if (!stairs && stats.max_grade > 0.24) || stats.max_grade > MAX_STAIRS_GRADE {
            return Ok(false);
        }
        let needs_grade = !stairs
            && stats.crest.abs() > 0.45
            && gradeline(stats.ends, stats.crest, stats.length) > 0.16;
        if needs_grade && stats.crest.abs() > MAX_GRADE_CUT_M {
            return Ok(false);
        }
        let kind = if stairs { StreetKind::Alley } else { tier };
        let width = self.c.width_m * kind.item().width_share;
        let corridor = k
            .buffer(&axis, width * 0.45)?
            .ok_or("Invalid access width")?;
        if let Some(g) = self.obstacle {
            if k.relation(&corridor, g, Predicate::Intersects)? {
                return Ok(false);
            }
        }
        if let Some(sq) = &self.square_obstacle {
            if k.relation(&axis, sq, Predicate::Intersects)? {
                return Ok(false);
            }
        }
        let water = self.check_water_crossing(&axis)?;
        if water.is_none()
            && self
                .waters
                .iter()
                .any(|(_, g, _)| k.relation(&axis, g, Predicate::Intersects).unwrap_or(false))
        {
            return Ok(false);
        }
        if let Some(id) = self.push_link([a, b], path, width, kind, None, false, stairs, false) {
            let link_idx = self.result.links.len() - 1;
            state.groups.union(a, b);
            state.deg[a] += 1;
            state.deg[b] += 1;
            state.accepted_bounds.push(k.bounds(&axis)?);
            state.accepted_axes.push(axis.clone());
            state.link_indices.push(link_idx);
            if let Some((w_id, geometry, bridge)) = water {
                self.result.crossings.push(StreetCrossing {
                    id: child(id, "crossing"),
                    link: id,
                    water: w_id,
                    geometry,
                    bridge,
                    inherited: false,
                });
            }
            if needs_grade && self.result.crossings.last().is_none_or(|x| x.link != id) {
                self.result.grades.push(RoadGrade {
                    cause: id,
                    support: k
                        .buffer(&axis, width * 0.5)?
                        .ok_or("Invalid grade support")?,
                    axis,
                    ends_m: stats.ends,
                });
            }
            return Ok(true);
        }
        Ok(false)
    }

    pub(super) fn measure_grade(&self, path: &[Point]) -> Result<GradeStats, String> {
        let h0 = (self.input.urban.height)(path[0])?;
        let h1 = (self.input.urban.height)(*path.last().unwrap())?;
        let mut max_grade = 0.0_f64;
        let mut total = 0.0_f64;
        let mut max_crest = 0.0_f64;
        let mut prev_h = h0;
        let full_len = polyline_length(path).max(0.01);
        for w in path.windows(2) {
            let seg = distance(w[0], w[1]).max(0.01);
            let next_h = (self.input.urban.height)(w[1])?;
            max_grade = max_grade.max((next_h - prev_h).abs() / seg);
            total += seg;
            let expected = h0 + (h1 - h0) * (total / full_len);
            let dev = next_h - expected;
            if dev.abs() > max_crest.abs() {
                max_crest = dev;
            }
            prev_h = next_h;
        }
        let mid = point_along_polyline(path, full_len * 0.5);
        let mid_crest = (self.input.urban.height)(mid)? - 0.5 * (h0 + h1);
        if mid_crest.abs() > max_crest.abs() {
            max_crest = mid_crest;
        }
        Ok(GradeStats {
            ends: [h0, h1],
            max_grade,
            crest: max_crest,
            length: full_len,
        })
    }

    pub(super) fn check_water_crossing(
        &self,
        axis: &Geometry,
    ) -> Result<Option<(Id, Geometry, bool)>, String> {
        let k = self.input.urban.kernel;
        let mut water = None;
        for (id, g, width) in self.waters {
            let Some(cross) = k.overlay(axis, g, Overlay::Intersection)? else {
                continue;
            };
            let length = k.length(&cross)?;
            if length < 0.05 {
                continue;
            }
            if length > BRIDGE_MAX_SPAN_M || length > width * 2.4 + 2.5 || water.is_some() {
                return Ok(None);
            }
            water = Some((*id, cross, length > FORD_MAX_WIDTH_M));
        }
        Ok(water)
    }

    /// Upfront density-driven block subdivision: for dense inhabited areas, detect any buildable
    /// block interior sitting farther than `grain.alley_cut_depth_m` from all streets and thread
    /// curved back-lanes / alleys through them so Phase 5 never inherits hollow 120 m cores.
    fn cut_deep_blocks(&mut self, seed: u64) -> Result<(), String> {
        let k = self.input.urban.kernel;
        let areas = self.result.areas.clone();
        let bend_noise = Noise::new(Chance::for_seed(seed, "block back-lane curve"), 46., 2);
        for area in &areas {
            if area.farm.is_some() {
                continue;
            }
            let grain = GrainProfile::resolve(area, self.c);
            if grain.alley_cut_depth_m > 44. {
                continue;
            }
            let spec = area.style.item();
            let mask = k.prepare_area(&area.geometry)?;
            let Bounds(x0, y0, x1, y1) = k.bounds(&area.geometry)?;
            let probe_step = (grain.alley_cut_depth_m * 0.55).clamp(11., 24.);
            let cols = (((x1 - x0) / probe_step).ceil() as usize).clamp(1, 36);
            let rows = (((y1 - y0) / probe_step).ceil() as usize).clamp(1, 36);
            let mut probes = Vec::new();
            for row in 0..rows {
                for col in 0..cols {
                    let p = [
                        x0 + (col as f64 + 0.5) * (x1 - x0) / cols as f64,
                        y0 + (row as f64 + 0.5) * (y1 - y0) / rows as f64,
                    ];
                    if mask.covers(&pt(p))? && self.allowed(p)? {
                        probes.push(p);
                    }
                }
            }
            for _cut in 0..22 {
                let Some(deepest) =
                    self.deepest_interior_probe(&probes, grain.alley_cut_depth_m)?
                else {
                    break;
                };
                if !self.insert_block_back_lane(deepest, &grain, spec.meander_mult, &bend_noise)? {
                    probes.retain(|&p| distance(p, deepest) > grain.alley_cut_depth_m * 0.75);
                }
            }
        }
        Ok(())
    }

    fn deepest_interior_probe(
        &self,
        probes: &[Point],
        threshold: f64,
    ) -> Result<Option<Point>, String> {
        let k = self.input.urban.kernel;
        if self.result.links.is_empty() || probes.is_empty() {
            return Ok(None);
        }
        let axes: Vec<Geometry> = self.result.links.iter().map(Link::axis).collect();
        let idx = k.index(&axes)?;
        let mut best: Option<(f64, Point)> = None;
        for &p in probes {
            let Some(near) = idx.nearest(Position::XY(p))? else {
                continue;
            };
            let d = k.distance(&pt(p), &axes[near])?;
            if d > threshold && best.is_none_or(|(bd, _)| d > bd) {
                best = Some((d, p));
            }
        }
        Ok(best.map(|(_, p)| p))
    }

    fn insert_block_back_lane(
        &mut self,
        center: Point,
        grain: &GrainProfile,
        meander_mult: f64,
        bend_noise: &Noise,
    ) -> Result<bool, String> {
        let k = self.input.urban.kernel;
        if self.nodes.is_empty() {
            return Ok(false);
        }
        let n1 = (0..self.nodes.len())
            .min_by(|&a, &b| {
                distance(self.nodes[a], center).total_cmp(&distance(self.nodes[b], center))
            })
            .unwrap();
        let d1 = distance(self.nodes[n1], center);
        if d1 > grain.block_span_m * 2.5 {
            return Ok(false);
        }
        let dir1 = [
            (center[0] - self.nodes[n1][0]) / d1.max(1.),
            (center[1] - self.nodes[n1][1]) / d1.max(1.),
        ];
        let n2 = (0..self.nodes.len())
            .filter(|&i| {
                i != n1 && {
                    let v = [self.nodes[i][0] - center[0], self.nodes[i][1] - center[1]];
                    let d = v[0].hypot(v[1]);
                    d < grain.block_span_m * 2.5
                        && (v[0] * dir1[0] + v[1] * dir1[1]) / d.max(1.) > 0.25
                }
            })
            .min_by(|&a, &b| {
                distance(self.nodes[a], center).total_cmp(&distance(self.nodes[b], center))
            });
        let mid_idx = self.node(center);
        let alley_w = self.c.width_m * StreetKind::Alley.item().width_share;
        let mut added = false;
        for anchor in std::iter::once(n1).chain(n2) {
            let path = curve_street_trace(
                self.nodes[anchor],
                center,
                self.field,
                grain.effective_order,
                StreetKind::Alley.item().curve_share,
                meander_mult,
                bend_noise,
                k,
                self.input.urban.selection,
            )?;
            let axis = polyline_geom(&path);
            let stats = self.measure_grade(&path)?;
            if stats.max_grade > MAX_STAIRS_GRADE {
                continue;
            }
            let Some(corridor) = k.buffer(&axis, alley_w * 0.5)? else {
                continue;
            };
            let blocked = self.obstacle.is_some_and(|g| {
                k.relation(&corridor, g, Predicate::Intersects)
                    .unwrap_or(true)
            }) || self
                .square_obstacle
                .as_ref()
                .is_some_and(|g| k.relation(&axis, g, Predicate::Intersects).unwrap_or(true))
                || self.waters.iter().any(|(_, g, _)| {
                    k.relation(&corridor, g, Predicate::Intersects)
                        .unwrap_or(true)
                });
            if blocked {
                continue;
            }
            let stairs = stats.max_grade > STAIRS_GRADE;
            if self
                .push_link(
                    [anchor, mid_idx],
                    path,
                    alley_w,
                    StreetKind::Alley,
                    None,
                    false,
                    stairs,
                    false,
                )
                .is_some()
            {
                added = true;
            }
        }
        Ok(added)
    }
}

fn style_square_label(form: SquareForm) -> String {
    match form {
        SquareForm::FormalRect => "Civic Plaza".into(),
        SquareForm::RadialCircle => "Compass Plaza".into(),
        SquareForm::IrregularGreen => "Common green".into(),
        SquareForm::GroveClearing => "Grove clearing".into(),
        SquareForm::QuayApron => "Quay Apron".into(),
        SquareForm::TerracePlaza => "Terrace Plaza".into(),
        SquareForm::WidenedCrossroads => "Market Square".into(),
    }
}

fn crosses_accepted_interior(
    k: &dyn SpatialKernel,
    axis: &Geometry,
    p: Point,
    q: Point,
    index: &BoundsIndex,
    accepted: &[Geometry],
) -> Result<bool, String> {
    for idx in index.query(k.bounds(axis)?) {
        if let Some(intersection) = k.overlay(axis, &accepted[idx], Overlay::Intersection)? {
            let cut = xy(k.interior_position(&intersection)?);
            if distance(cut, p).min(distance(cut, q)) > 0.25 {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub(super) fn has_acute_incident_angle(links: &[Link], a: Point, b: Point, cos_limit: f64) -> bool {
    let dir_ab = {
        let d = distance(a, b).max(1e-6);
        [(b[0] - a[0]) / d, (b[1] - a[1]) / d]
    };
    for l in links {
        for (end, cand_dir) in [(a, dir_ab), (b, [-dir_ab[0], -dir_ab[1]])] {
            let peer = if distance(l.from, end) < 0.05 {
                Some(l.to)
            } else if distance(l.to, end) < 0.05 {
                Some(l.from)
            } else {
                None
            };
            if let Some(p) = peer {
                let d = distance(end, p).max(1e-6);
                let dot = ((p[0] - end[0]) / d) * cand_dir[0] + ((p[1] - end[1]) / d) * cand_dir[1];
                if dot > cos_limit {
                    return true;
                }
            }
        }
    }
    false
}

fn sub_polyline(pts: &[Point], d0: f64, d1: f64) -> Vec<Point> {
    let mut out = vec![point_along_polyline(pts, d0)];
    let mut acc = 0.;
    for w in pts.windows(2) {
        let seg = distance(w[0], w[1]);
        acc += seg;
        if acc > d0 + 0.25 && acc < d1 - 0.25 {
            out.push(w[1]);
        }
    }
    out.push(point_along_polyline(pts, d1));
    out
}

pub(super) fn gradeline(ends: [f64; 2], crest: f64, length: f64) -> f64 {
    let mid = (ends[0] + ends[1]) * 0.5 + crest;
    2. * (ends[0] - mid).abs().max((mid - ends[1]).abs()) / length
}
