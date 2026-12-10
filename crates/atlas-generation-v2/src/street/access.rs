use super::*;
use atlas_hpc::{Direction, NumericKey, UnionFind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StreetKind {
    Principal,
    Street,
    Lane,
    Alley,
    Track,
}
impl StreetKind {
    fn label(self) -> &'static str {
        match self {
            Self::Principal => "thoroughfare",
            Self::Street => "street",
            Self::Lane => "lane",
            Self::Alley => "alley",
            Self::Track => "track",
        }
    }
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
    pub allow_bridges: bool,
    pub allow_grading: bool,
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
            allow_bridges: false,
            allow_grading: false,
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
    pub from_node: Id,
    pub to_node: Id,
    pub width_m: f64,
    pub kind: StreetKind,
    pub source: Option<Id>,
    pub inherited: bool,
}
impl Link {
    pub fn axis(&self) -> Geometry {
        line(self.from, self.to)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StreetCrossing {
    pub id: Id,
    pub link: Id,
    pub water: Id,
    pub geometry: Geometry,
    pub bridge: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoadGrade {
    pub cause: Id,
    pub support: Geometry,
    pub from: Point,
    pub to: Point,
    pub ends_m: [f64; 2],
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AccessNetwork {
    pub links: Vec<Link>,
    pub pinned_ways: Vec<FixedWay>,
    pub crossings: Vec<StreetCrossing>,
    pub grades: Vec<RoadGrade>,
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
            .filter(|r| !r.inherited && r.source.is_none())
            .map(|r| {
                feature(
                    r.id,
                    "roads",
                    r.kind.label(),
                    r.axis(),
                    json!({"widthM":r.width_m,"from":r.from_node,"to":r.to_node,"route":r.source}),
                )
            })
            .collect();
        f.extend(self.pinned_ways.iter().map(|r| {
            feature(
                r.id,
                "roads",
                r.kind.label(),
                r.geometry.clone(),
                json!({"widthM":r.width_m,"pinned":true}),
            )
        }));
        f.extend(self.crossings.iter().map(|c| {
            feature(
                c.id,
                "roads",
                if c.bridge { "bridge" } else { "ford" },
                c.geometry.clone(),
                json!({"route":c.link,"water":c.water}),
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
            areas: i.neighborhoods()?,
            reserved: c.protected.clone(),
            water: waters.iter().map(|(_, g, _)| g.clone()).collect(),
            ..Default::default()
        };
        let fixed = initial_ways(i, c, &mut result)?;
        let obstacle = union(
            k,
            result
                .reserved
                .iter()
                .filter_map(
                    |g| match k.relation(i.urban.selection, g, Predicate::Intersects) {
                        Ok(true) => Some(Ok(g.clone())),
                        Ok(false) => None,
                        Err(e) => Some(Err(e)),
                    },
                )
                .collect::<Result<Vec<_>, _>>()?,
        )?;
        let mut network = Builder {
            input: i,
            c,
            waters: &waters,
            obstacle: obstacle.as_ref(),
            nodes: vec![],
            indices: BTreeMap::new(),
            edges: BTreeSet::new(),
            result: &mut result,
        };
        network.fixed_ways(&fixed)?;
        network.pinned_crossings()?;
        let areas = network.result.areas.clone();
        for area in &areas {
            network.seed_area(area, seed)?;
        }
        let seeking = network.destinations()?;
        for r in &c.requests {
            if !(network.allowed(r.from)? && network.allowed(r.to)?) {
                return Err(format!(
                    "Route {} has a protected, flooded or outside approach",
                    r.id
                ));
            }
            network.node(r.from);
            network.node(r.to);
        }
        network.connect(seed)?;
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
        Ok(result)
    }
}
fn initial_ways(
    i: &StreetInputs<'_>,
    c: &StreetControls,
    result: &mut AccessNetwork,
) -> Result<Vec<(FixedWay, bool)>, String> {
    let mut fixed: Vec<(FixedWay, bool)> = Vec::new();
    for w in &i.urban.ways.segments {
        if let Some(width_m) = w.mode.ground_width_m() {
            fixed.push((
                FixedWay {
                    id: w.id,
                    geometry: w.geometry.clone(),
                    width_m,
                    kind: StreetKind::Principal,
                },
                true,
            ));
        }
    }
    if let Some(layout) = i.layout {
        city_works(
            i.urban.kernel,
            layout,
            c.width_m,
            &mut fixed,
            &mut result.reserved,
        )?;
    } else {
        result
            .reserved
            .extend(i.urban.places.sites.iter().map(|p| p.geometry.clone()));
    }
    fixed.extend(c.fixed.iter().cloned().map(|w| (w, false)));

    Ok(fixed)
}
fn city_works(
    k: &dyn SpatialKernel,
    layout: &CityLayout,
    width: f64,
    fixed: &mut Vec<(FixedWay, bool)>,
    reserved: &mut Vec<Geometry>,
) -> Result<(), String> {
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
            )),
            WorkKind::Reservation | WorkKind::Park => reserved.push(w.geometry.clone()),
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
                    reserved.push(wall);
                }
            }
            _ => (),
        }
    }

    Ok(())
}
struct Proposed {
    nodes: [usize; 2],
    water: Option<(Id, Geometry, bool)>,
    needs_grade: bool,
    ends: [f64; 2],
    cost: f64,
}
fn splits_route(
    k: &dyn SpatialKernel,
    axis: &Geometry,
    p: Point,
    q: Point,
    index: &dyn atlas_map::spatial::SpatialIndex,
    fixed: &[Geometry],
) -> Result<bool, String> {
    let mut splits_fixed = false;
    for idx in index.query(k.bounds(axis)?)? {
        if let Some(intersection) = k.overlay(axis, &fixed[idx], Overlay::Intersection)? {
            let cut = xy(k.interior_position(&intersection)?);
            if distance(cut, p).min(distance(cut, q)) > 0.01 {
                splits_fixed = true;
                break;
            }
        }
    }
    Ok(splits_fixed)
}
type Key = (i64, i64);
fn key(p: Point) -> Key {
    ((p[0] * 1000.).round() as i64, (p[1] * 1000.).round() as i64)
}
struct Builder<'a, 'b> {
    input: &'b StreetInputs<'a>,
    c: &'b StreetControls,
    waters: &'b [(Id, Geometry, f64)],
    obstacle: Option<&'b Geometry>,
    nodes: Vec<Point>,
    indices: BTreeMap<Key, usize>,
    edges: BTreeSet<(usize, usize)>,
    result: &'b mut AccessNetwork,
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
                        && length <= if pin.bridge { 32. } else { 3.5 }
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
            });
        }
        Ok(())
    }
    fn node_id(&self, p: Point) -> Id {
        self.input
            .lineage
            .of_world_kind("street junction", &format!("{:?}", key(p)))
    }
    fn node(&mut self, p: Point) -> usize {
        *self.indices.entry(key(p)).or_insert_with(|| {
            self.nodes.push(p);
            self.nodes.len() - 1
        })
    }
    fn allowed(&self, p: Point) -> Result<bool, String> {
        let k = self.input.urban.kernel;
        if !k.relation(self.input.urban.selection, &pt(p), Predicate::Covers)? {
            return Ok(false);
        }
        if let Some(mask) = self.obstacle {
            if k.relation(mask, &pt(p), Predicate::Covers)? {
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
    fn push(
        &mut self,
        nodes: [usize; 2],
        width: f64,
        kind: StreetKind,
        source: Option<Id>,
        inherited: bool,
    ) -> Option<Id> {
        let [a, b] = nodes;
        if a == b || !self.edges.insert((a.min(b), a.max(b))) {
            return None;
        }
        let from = self.nodes[a];
        let to = self.nodes[b];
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
            from_node,
            to_node,
            width_m: width,
            kind,
            source,
            inherited,
        });
        Some(id)
    }
    fn fixed_ways(&mut self, fixed: &[(FixedWay, bool)]) -> Result<(), String> {
        let k = self.input.urban.kernel;
        let mut corridors = vec![];
        let mut owners = vec![];
        for (w, inherited) in fixed {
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
                corridors.push(Geometry::LineString {
                    coordinates: piece.into_iter().map(Position::XY).collect(),
                });
                owners.push((w, *inherited));
            }
        }
        if corridors.is_empty() {
            return Ok(());
        }
        let index = k.index(&corridors)?;
        let shape = union(k, corridors)?.ok_or("Fixed streets do not contain linework")?;
        let mut lines = vec![];
        traces(&shape, &mut lines);
        for l in lines {
            for pair in l.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let at = between(a, b, 0.5);
                let nearest = index
                    .nearest(Position::XY(at))?
                    .ok_or("Fixed span lost its parent route")?;
                let (w, inherited) = owners[nearest];
                let count = (distance(a, b) / (self.c.frontage_depth_m * 1.8)).ceil() as usize;
                let mut prev = self.node(a);
                for n in 1..=count {
                    let next = self.node(between(a, b, n as f64 / count as f64));
                    self.push([prev, next], w.width_m, w.kind, Some(w.id), inherited);
                    prev = next;
                }
            }
        }
        Ok(())
    }
    fn seed_area(&mut self, a: &Neighborhood, seed: u64) -> Result<(), String> {
        let k = self.input.urban.kernel;
        let Bounds(x, y, e, n) = k.bounds(&a.geometry)?;
        let density = (0.15 + 0.85 * self.c.density)
            * (0.32 + 0.68 * a.demand.density)
            * (0.8 + 0.35 * a.demand.permeability);
        let spacing = self.c.frontage_depth_m
            * (1.4 + 1.3 / density)
            * (if a.farm.is_some() { 2.6 } else { 1. });
        let draw = Chance::for_seed(seed, "local frontage corridors").about(&a.id.to_bytes());
        let center = xy(k.interior_position(&a.geometry)?);
        if self.allowed(center)? {
            self.node(center);
        }
        let mask = k.prepare_area(&a.geometry)?;
        let nx = ((e - x) / spacing).ceil().max(1.) as usize;
        let ny = ((n - y) / spacing).ceil().max(1.) as usize;
        for row in 0..ny {
            for col in 0..nx {
                let sample = [col as f64, row as f64];
                let scatter = 0.76 * (1. - self.c.order);
                let p = [
                    x + (col as f64 + 0.5 + scatter * (draw.unit(sample) - 0.5)) * (e - x)
                        / nx as f64,
                    y + (row as f64 + 0.5 + scatter * (draw.nth(1).unit(sample) - 0.5)) * (n - y)
                        / ny as f64,
                ];
                if mask.covers(&pt(p))? && self.allowed(p)? {
                    self.node(p);
                }
            }
        }
        Ok(())
    }
    fn destinations(&mut self) -> Result<Vec<(Id, Point)>, String> {
        let i = self.input;
        let c = self.c;
        let k = i.urban.kernel;
        let mut destinations: Vec<_> = i
            .working_land
            .tracts
            .iter()
            .map(|t| (t.id, pt(t.access)))
            .collect();
        if i.layout.is_none() {
            destinations.extend(
                i.urban
                    .places
                    .sites
                    .iter()
                    .map(|s| (s.id, s.geometry.clone())),
            );
        }
        if let Some(program) = i.program {
            for d in &program.destinations {
                let reserved = i.layout.and_then(|l| l.works.iter().find(|w| w.id == d.id));
                destinations.push((
                    d.id,
                    reserved.map_or_else(|| pt(d.center), |w| w.geometry.clone()),
                ));
            }
        }
        let mut seeking = vec![];
        for (id, site) in destinations {
            if !k.relation(i.urban.selection, &site, Predicate::Intersects)? {
                continue;
            }
            let Some(range) = k.buffer(&site, c.width_m * 0.5 + 0.3)? else {
                continue;
            };
            let Some(boundary) = k.boundary(&range)? else {
                continue;
            };
            // Approach the nearest accessible side of the destination from the current streets.
            let mut best = None;
            for &p in &self.nodes {
                let position = xy(k.nearest_points(&pt(p), &boundary)?[1]);
                let d = distance(p, position);
                if best.as_ref().is_none_or(|(v, _)| *v > d) && self.allowed(position)? {
                    best = Some((d, position));
                }
            }
            if let Some((_, p)) = best {
                self.node(p);
                seeking.push((id, p));
            } else {
                self.result.unmet.push(id);
            }
        }

        Ok(seeking)
    }
    fn propose(
        &self,
        nodes: [usize; 2],
        homes: Option<&Geometry>,
        fixed: &[Geometry],
        fixed_index: &dyn atlas_map::spatial::SpatialIndex,
    ) -> Result<Option<Proposed>, String> {
        let k = self.input.urban.kernel;
        let [a, b] = nodes;
        if self.edges.contains(&(a.min(b), a.max(b))) {
            return Ok(None);
        }
        let (p, q) = (self.nodes[a], self.nodes[b]);
        let axis = line(p, q);
        let mid = between(p, q, 0.5);
        if !homes
            .map(|g| k.relation(g, &pt(mid), Predicate::Covers))
            .transpose()?
            .unwrap_or(false)
        {
            return Ok(None);
        }
        if !k.relation(self.input.urban.selection, &axis, Predicate::Covers)? {
            return Ok(None);
        }
        if splits_route(k, &axis, p, q, fixed_index, fixed)? {
            return Ok(None);
        }
        let ends = [(self.input.urban.height)(p)?, (self.input.urban.height)(q)?];
        let length = distance(p, q).max(0.01);
        let grade = (ends[0] - ends[1]).abs() / length;
        let crest = (self.input.urban.height)(mid)? - (ends[0] + ends[1]) * 0.5;
        let needs_grade = crest.abs() > 0.45 && gradeline(ends, crest, length) > 0.18;
        if grade > 0.24 || needs_grade && (!self.c.allow_grading || crest.abs() > 3.) {
            return Ok(None);
        }
        let corridor = k
            .buffer(&axis, self.c.width_m * 0.5)?
            .ok_or("Invalid access width")?;
        if let Some(g) = self.obstacle {
            if k.relation(&corridor, g, Predicate::Intersects)? {
                return Ok(None);
            }
        }

        let mut water = None;
        for (id, g, width) in self.waters {
            if let Some(cross) = k.overlay(&axis, g, Overlay::Intersection)? {
                let length = k.length(&cross)?;
                if length > if self.c.allow_bridges { 32. } else { 3.5 }
                    || length > width * 2.2 + 2.
                    || water.is_some()
                {
                    return Ok(None);
                }
                water = Some((*id, cross, length > 3.5));
            }
        }
        let len = distance(p, q);
        let alignment = ((q[1] - p[1]).abs().min((q[0] - p[0]).abs()) / len.max(1.)).powi(2);
        let value = len
            * (1. + grade * 8. + alignment * 4. * self.c.order + (self.input.ground)(mid)?.hazard)
            + water.is_some() as u8 as f64 * 45.;

        Ok(Some(Proposed {
            nodes,
            water,
            needs_grade,
            ends,
            cost: value,
        }))
    }
    fn accept(
        &mut self,
        candidate: &Proposed,
        groups: &mut UnionFind,
        draw: Chance,
    ) -> Result<(), String> {
        let k = self.input.urban.kernel;
        let Proposed {
            nodes: [a, b],
            water,
            needs_grade,
            ends,
            ..
        } = candidate;
        let (a, b) = (*a, *b);
        let p = self.nodes[a];
        let q = self.nodes[b];
        let mid = between(p, q, 0.5);
        let shortcut = groups.find(a) == groups.find(b);
        if shortcut && (water.is_some() || draw.unit(mid) > self.c.connectivity * 0.72) {
            return Ok(());
        }
        groups.union(a, b);
        let kind = if shortcut {
            StreetKind::Alley
        } else if draw.nth(1).unit(mid) < 0.2 + 0.65 * self.c.through_traffic {
            StreetKind::Street
        } else {
            StreetKind::Lane
        };
        let width = self.c.width_m
            * match kind {
                StreetKind::Alley => 0.38,
                StreetKind::Lane => 0.65,
                _ => 1.,
            };
        if let Some(id) = self.push([a, b], width, kind, None, false) {
            if let Some((water, geometry, bridge)) = water {
                self.result.crossings.push(StreetCrossing {
                    id: child(id, "crossing"),
                    link: id,
                    water: *water,
                    geometry: geometry.clone(),
                    bridge: *bridge,
                });
            }
            if *needs_grade && water.is_none() {
                self.result.grades.push(RoadGrade {
                    cause: id,
                    support: k
                        .buffer(&line(p, q), width * 0.5)?
                        .ok_or("Invalid grade support")?,
                    from: p,
                    to: q,
                    ends_m: *ends,
                });
            }
        }

        Ok(())
    }
    fn connect(&mut self, seed: u64) -> Result<(), String> {
        if self.nodes.len() < 2 {
            return Ok(());
        }
        let k = self.input.urban.kernel;
        let mut proposed = if self.nodes.len() > 2 {
            k.delaunay_edges(
                &self
                    .nodes
                    .iter()
                    .copied()
                    .map(Position::XY)
                    .collect::<Vec<_>>(),
            )?
        } else {
            vec![[0, 1]]
        };
        if proposed.is_empty() {
            let mut order: Vec<_> = (0..self.nodes.len()).collect();
            order.sort_by_key(|&n| key(self.nodes[n]));
            proposed.extend(order.windows(2).map(|w| [w[0], w[1]]));
        }
        let mut groups = UnionFind::new(self.nodes.len());
        for n in 0..self.nodes.len() {
            groups.make(n);
        }
        for &(a, b) in &self.edges {
            groups.union(a, b);
        }
        let fixed = self.result.links.iter().map(Link::axis).collect::<Vec<_>>();
        let fixed_index = k.index(&fixed)?;
        let homes = union(
            k,
            self.result
                .areas
                .iter()
                .map(|a| a.geometry.clone())
                .collect(),
        )?;
        let draw = Chance::for_seed(seed, "local journey value");
        let mut candidates = Vec::new();
        let mut costs = Vec::new();
        for [a, b] in proposed {
            if let Some(edge) =
                self.propose([a, b], homes.as_ref(), &fixed, fixed_index.as_ref())?
            {
                costs.push(edge.cost);
                candidates.push(edge);
            }
        }
        for n in atlas_hpc::radix_order(&[NumericKey::Float(&costs)], Direction::Ascending)
            .map_err(str::to_owned)?
        {
            self.accept(&candidates[n], &mut groups, draw)?;
        }
        for r in &self.c.requests {
            if groups.find(self.indices[&key(r.from)]) != groups.find(self.indices[&key(r.to)]) {
                return Err(format!("No feasible route between the anchors of {}", r.id));
            }
        }
        Ok(())
    }
}
fn gradeline(ends: [f64; 2], crest: f64, length: f64) -> f64 {
    let mid = (ends[0] + ends[1]) * 0.5 + crest;
    2. * (ends[0] - mid).abs().max((mid - ends[1]).abs()) / length
}
