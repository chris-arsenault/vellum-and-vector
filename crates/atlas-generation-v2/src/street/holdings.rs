use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HoldingUse {
    Dwelling,
    WorkYard,
    Trading,
    Civic,
    Court,
    Garden,
    Common,
    Field,
    Pasture,
    Orchard,
    Farmstead,
}
impl HoldingUse {
    pub fn label(self) -> &'static str {
        match self {
            Self::Dwelling => "house-lot",
            Self::WorkYard => "work-yard",
            Self::Trading => "trading-lot",
            Self::Civic => "civic-lot",
            Self::Court => "court",
            Self::Garden => "garden",
            Self::Common => "common",
            Self::Field => "field",
            Self::Pasture => "pasture",
            Self::Orchard => "orchard",
            Self::Farmstead => "farmstead",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Holding {
    pub id: Id,
    pub area: Id,
    pub district: Option<Id>,
    pub settlement: Id,
    pub geometry: Geometry,
    pub use_kind: HoldingUse,
    pub street: Id,
    pub published_way: Id,
    pub entry: Point,
    pub bearing: Point,
    pub inward: Point,
    pub depth_m: f64,
    pub frontage_m: f64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Holdings {
    pub lots: Vec<Holding>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HoldingRequest {
    pub id: Id,
    pub near: Point,
    pub within_m: f64,
    pub minimum_area_m2: f64,
    pub use_kind: HoldingUse,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct HoldingControls {
    pub grain_m: f64,
    pub frontage_depth_m: f64,
    pub diversity: f64,
    pub commons: f64,
    pub gardens: f64,
    pub pins: Vec<Holding>,
    pub requests: Vec<HoldingRequest>,
}
impl Default for HoldingControls {
    fn default() -> Self {
        Self {
            grain_m: 10.,
            frontage_depth_m: 22.,
            diversity: 0.62,
            commons: 0.26,
            gardens: 0.32,
            pins: vec![],
            requests: vec![],
        }
    }
}
fn shifted(origin: Point, v: Point, t: f64, n: Point, s: f64) -> Point {
    [
        origin[0] + v[0] * t + n[0] * s,
        origin[1] + v[1] * t + n[1] * s,
    ]
}
pub(super) fn rectangle(origin: Point, v: Point, n: Point, x: [f64; 2], y: [f64; 2]) -> Geometry {
    Geometry::Polygon {
        coordinates: vec![[
            [x[0], y[0]],
            [x[1], y[0]],
            [x[1], y[1]],
            [x[0], y[1]],
            [x[0], y[0]],
        ]
        .into_iter()
        .map(|[a, b]| Position::XY(shifted(origin, v, a, n, b)))
        .collect()],
    }
}
struct Taken {
    index: BoundsIndex,
    geometry: Vec<Geometry>,
}
impl Taken {
    fn insert(&mut self, k: &dyn SpatialKernel, g: Geometry) -> Result<(), String> {
        self.index.push(k.bounds(&g)?);
        self.geometry.push(g);
        Ok(())
    }
    fn remove(
        &self,
        k: &dyn SpatialKernel,
        mut shape: Geometry,
    ) -> Result<Option<Geometry>, String> {
        for i in self.index.query(k.bounds(&shape)?) {
            let Some(g) = cut(k, shape, &self.geometry[i])? else {
                return Ok(None);
            };
            shape = g;
        }
        Ok(Some(shape))
    }
}
impl Taken {
    fn reserve(
        &mut self,
        k: &dyn SpatialKernel,
        network: &AccessNetwork,
        pins: &[Holding],
        result: &mut Holdings,
    ) -> Result<(), String> {
        for g in network
            .reserved
            .iter()
            .chain(&network.water)
            .chain(network.squares.iter().map(|s| &s.geometry))
        {
            self.insert(k, g.clone())?
        }
        for link in &network.links {
            let corridor = k
                .buffer(&link.axis(), link.width_m * 0.5)?
                .ok_or("A street needs physical width")?;
            self.insert(k, corridor)?;
        }
        for pin in pins {
            let route = network
                .links
                .iter()
                .find(|l| l.id == pin.street || l.source == Some(pin.street))
                .ok_or("Pinned lot lacks its access road")?;
            let area = network
                .areas
                .iter()
                .find(|a| a.id == pin.area)
                .ok_or("Pinned lot lacks its original holding area")?;
            let available = self.remove(k, pin.geometry.clone())?;
            if available
                .as_ref()
                .map(|g| k.area(g))
                .transpose()?
                .unwrap_or(0.)
                + 0.01
                < k.area(&pin.geometry)?
                || !k.relation(&area.geometry, &pin.geometry, Predicate::Covers)?
                || k.distance(&pt(pin.entry), &route.axis())? > route.width_m * 0.5 + 0.2
            {
                return Err(format!(
                    "Pinned lot {} conflicts with access, a right of way or a reservation",
                    pin.id
                ));
            }
            self.insert(k, pin.geometry.clone())?;
            result.lots.push(pin.clone());
        }

        Ok(())
    }
    fn frontage_piece(
        &self,
        k: &dyn SpatialKernel,
        proposal: &Geometry,
        area: &Geometry,
        route: &Link,
        minimum_area: f64,
    ) -> Result<Option<Geometry>, String> {
        let Some(part) = k
            .overlay(proposal, area, Overlay::Intersection)?
            .and_then(polygon)
        else {
            return Ok(None);
        };
        let Some(free) = self.remove(k, part)? else {
            return Ok(None);
        };
        let mut best = None;
        for g in parts(free) {
            let size = k.area(&g)?;
            if size >= minimum_area
                && k.distance(&g, &route.axis())? <= route.width_m * 0.5 + 0.12
                && best.as_ref().is_none_or(|(v, _)| size > *v)
            {
                best = Some((size, g));
            }
        }
        Ok(best.map(|(_, g)| g))
    }
}
impl Holdings {
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.lots.iter().map(|h|feature(h.id,"plots",h.use_kind.label(),h.geometry.clone(),
        json!({"settlement":h.settlement,"district":h.district,"area":h.area,"route":h.published_way,"span":h.street,"entry":h.entry,"frontageM":h.frontage_m}))).collect()
    }
    pub fn generate(
        i: &StreetInputs<'_>,
        up: &Upstream<'_>,
        seed: u64,
        c: &HoldingControls,
    ) -> Result<Self, String> {
        let network = up.get::<AccessNetwork>()?;
        positive(&[c.grain_m, c.frontage_depth_m])?;
        shares(&[c.diversity, c.commons, c.gardens])?;
        let k = i.urban.kernel;
        let mut result = Self::default();
        let mut taken = Taken {
            index: BoundsIndex::default(),
            geometry: vec![],
        };
        taken.reserve(k, network, &c.pins, &mut result)?;
        let draw = Chance::for_seed(seed, "local frontage allocation");
        let areas = k.index(
            &network
                .areas
                .iter()
                .map(|a| a.geometry.clone())
                .collect::<Vec<_>>(),
        )?;
        for route in &network.links {
            for (seg_idx, (seg_from, seg_to)) in route.segments().into_iter().enumerate() {
                stamp_segment(
                    i,
                    (network, route, seg_idx, seg_from, seg_to),
                    areas.as_ref(),
                    (&mut taken, &mut result),
                    (c, draw),
                )?;
            }
        }
        result.allocate_requests(i, c)?;
        Ok(result)
    }
    fn allocate_requests(
        &mut self,
        i: &StreetInputs<'_>,
        c: &HoldingControls,
    ) -> Result<(), String> {
        let k = i.urban.kernel;
        let mut kept: BTreeSet<_> = c.pins.iter().map(|p| p.id).collect();
        for f in &i.working_land.tracts {
            let mut fields: Vec<_> = self
                .lots
                .iter_mut()
                .filter(|l| {
                    l.area == f.id
                        && !kept.contains(&l.id)
                        && matches!(
                            l.use_kind,
                            HoldingUse::Field | HoldingUse::Pasture | HoldingUse::Orchard
                        )
                })
                .collect();
            if fields.len() < 3 {
                continue;
            }
            fields.sort_by(|a, b| {
                distance(a.entry, f.access).total_cmp(&distance(b.entry, f.access))
            });
            fields[0].use_kind = HoldingUse::Farmstead;
        }
        for r in &c.requests {
            if r.id == Id::NIL
                || kept.contains(&r.id)
                || !r.near.iter().all(|x| x.is_finite())
                || r.within_m < 0.
                || !r.within_m.is_finite()
                || r.minimum_area_m2 < 0.
                || !r.minimum_area_m2.is_finite()
            {
                return Err("Holding requests need distinct identity, finite position, radius and minimum area".into());
            }
            let farm = matches!(
                r.use_kind,
                HoldingUse::Field
                    | HoldingUse::Pasture
                    | HoldingUse::Orchard
                    | HoldingUse::Farmstead
            );
            let mut selected = None;
            for (n, l) in self.lots.iter().enumerate() {
                let rural = matches!(
                    l.use_kind,
                    HoldingUse::Field
                        | HoldingUse::Pasture
                        | HoldingUse::Orchard
                        | HoldingUse::Farmstead
                );
                if rural != farm || kept.contains(&l.id) || k.area(&l.geometry)? < r.minimum_area_m2
                {
                    continue;
                }
                let d = k.distance(&pt(r.near), &l.geometry)?;
                if d <= r.within_m && selected.is_none_or(|(_, best)| d < best) {
                    selected = Some((n, d));
                }
            }
            let (n, _) =
                selected.ok_or_else(|| format!("No accessible holding fits request {}", r.id))?;
            self.lots[n].id = r.id;
            self.lots[n].use_kind = r.use_kind;
            kept.insert(r.id);
        }
        Ok(())
    }
}
fn holding_area<'a>(
    k: &dyn SpatialKernel,
    index: &dyn atlas_map::spatial::SpatialIndex,
    areas: &'a [Neighborhood],
    p: Point,
) -> Result<Option<&'a Neighborhood>, String> {
    for n in index.query(Bounds(p[0], p[1], p[0], p[1]))? {
        if k.relation(&areas[n].geometry, &pt(p), Predicate::Covers)? {
            return Ok(Some(&areas[n]));
        }
    }
    Ok(None)
}
fn holding_use(
    farm: Option<LandUse>,
    d: Demand,
    c: &HoldingControls,
    draw: Chance,
    p: Point,
    g: StreetGround,
) -> HoldingUse {
    use HoldingUse::*;
    if let Some(f) = farm {
        return match f {
            LandUse::Arable
            | LandUse::Irrigated
            | LandUse::Terraced
            | LandUse::FloodRecession
            | LandUse::WetFields
            | LandUse::FungalBeds => Field,
            LandUse::Pasture | LandUse::Transhumance | LandUse::Range => Pasture,
            LandUse::Orchard => Orchard,
            LandUse::ManagedWood | LandUse::Foraging => Common,
        };
    }
    let uses = [
        (Dwelling, d.housing),
        (WorkYard, d.work),
        (Trading, d.trade),
        (Civic, d.civic * 0.6),
        (Court, d.civic * d.density),
        (Garden, d.green * (c.gardens + g.fertility * 0.3)),
        (Common, d.green * (c.commons + g.woodland * 0.45)),
    ];
    draw.about(&p[0].to_le_bytes())
        .weighted(uses, |(kind, _)| [*kind as u8 as f64, p[1]], |(_, w)| *w)
        .map_or(Common, |x| x.0)
}

fn stamp_segment(
    i: &StreetInputs<'_>,
    (network, route, seg_idx, seg_from, seg_to): (&AccessNetwork, &Link, usize, Point, Point),
    areas: &dyn atlas_map::spatial::SpatialIndex,
    (taken, result): (&mut Taken, &mut Holdings),
    (c, draw): (&HoldingControls, Chance),
) -> Result<(), String> {
    let k = i.urban.kernel;
    let len = distance(seg_from, seg_to);
    if len < 3. {
        return Ok(());
    }
    let v = [
        (seg_to[0] - seg_from[0]) / len,
        (seg_to[1] - seg_from[1]) / len,
    ];
    for side in [-1., 1.] {
        let inward = [-v[1] * side, v[0] * side];
        let mut start = 0.;
        let mut n = 0;
        while start < len - 2.6 {
            let sample = shifted(
                seg_from,
                v,
                (start + 3.).min(len),
                inward,
                route.width_m * 0.5 + 1.,
            );
            let Some(area) = holding_area(k, areas, &network.areas, sample)? else {
                start += c.grain_m.min(6.);
                continue;
            };
            let density = area.demand.density;
            let field = area.farm.is_some();
            let grain = c.grain_m
                * (if field { 2.5 } else { 1.6 - 0.98 * density })
                * (1. + c.diversity * (draw.unit(sample) - 0.5));
            let end = (start + grain.max(3.)).min(len);
            if end - start < 2.6 {
                break;
            }
            let width = end - start;
            let depth = c.frontage_depth_m
                * (if field { 2.8 } else { 1.23 - 0.55 * density })
                * (0.75 + 0.5 * draw.nth(1).unit(sample));
            let center = shifted(
                seg_from,
                v,
                (start + end) * 0.5,
                inward,
                route.width_m * 0.5,
            );
            let proposal = rectangle(center, v, inward, [-width * 0.5, width * 0.5], [0., depth]);
            if let Some(geometry) =
                taken.frontage_piece(k, &proposal, &area.geometry, route, width * depth * 0.27)?
            {
                let entry = xy(k.nearest_points(&pt(center), &geometry)?[1]);
                let p = xy(k.interior_position(&geometry)?);
                let grade = ((i.urban.height)(entry)? - (i.urban.height)(p)?).abs()
                    / distance(entry, p).max(1.);
                let ground = (i.ground)(p)?;
                let d = area.demand.at_site(
                    if route.kind == StreetKind::Alley {
                        0.35
                    } else {
                        0.85
                    },
                    density,
                    ground.hazard,
                    grade,
                );
                let use_kind = holding_use(area.farm, d, c, draw, p, ground);
                let actual_area = k.area(&geometry)?;
                let fit = (actual_area / (width * depth).max(1.))
                    .sqrt()
                    .clamp(0.45, 1.);
                let id = child(
                    route.id,
                    &format!("holding/{seg_idx}/{side}/{n}/{}", area.id),
                );
                taken.insert(k, geometry.clone())?;
                result.lots.push(Holding {
                    id,
                    area: area.id,
                    district: area.district,
                    settlement: area.settlement,
                    geometry,
                    use_kind,
                    street: route.id,
                    published_way: route.source.unwrap_or(route.id),
                    entry,
                    bearing: v,
                    inward,
                    depth_m: depth * fit,
                    frontage_m: width * fit,
                });
            }
            n += 1;
            start = end;
        }
    }
    Ok(())
}
