use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkKind {
    PrincipalWay,
    Bridge,
    Wall,
    Gate,
    Park,
    Reservation,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CityWork {
    pub id: Id,
    pub settlement: Id,
    pub kind: WorkKind,
    pub geometry: Geometry,
    pub width_m: f64,
    pub related: Vec<Id>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct District {
    pub id: Id,
    pub settlement: Id,
    pub geometry: Geometry,
    pub population: Option<u64>,
    pub demand: Demand,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CityTract {
    pub id: Id,
    pub district: Id,
    pub geometry: Geometry,
    pub population: Option<u64>,
    pub demand: Demand,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CityLayout {
    pub bodies: BTreeMap<Id, Geometry>,
    pub districts: Vec<District>,
    pub tracts: Vec<CityTract>,
    pub works: Vec<CityWork>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LayoutControls {
    pub road_density: f64,
    pub hierarchy: f64,
    pub enclosure: f64,
    pub circularity: f64,
    pub park_scale: f64,
    pub boundary_flexibility: f64,
    pub road_grain_m: f64,
    pub bridge_span_m: f64,
    pub district_pins: Vec<District>,
    pub works: Vec<CityWork>,
}
impl Default for LayoutControls {
    fn default() -> Self {
        Self {
            road_density: 0.5,
            hierarchy: 0.55,
            enclosure: 0.72,
            circularity: 0.,
            park_scale: 1.,
            boundary_flexibility: 0.65,
            road_grain_m: 180.,
            bridge_span_m: 110.,
            district_pins: vec![],
            works: vec![],
        }
    }
}
impl CityLayout {
    pub fn generate(
        input: &UrbanInputs<'_>,
        up: &Upstream<'_>,
        seed: u64,
        c: &LayoutControls,
    ) -> Result<Self, String> {
        let program = up.get::<CityProgram>()?;
        shares(&[
            c.road_density,
            c.hierarchy,
            c.enclosure,
            c.circularity,
            c.boundary_flexibility,
        ])?;
        if [c.road_grain_m, c.bridge_span_m]
            .iter()
            .any(|v| !v.is_finite() || *v <= 0.)
            || !c.park_scale.is_finite()
            || c.park_scale < 0.
        {
            return Err(
                "Choose positive principal way grain and bridge span, and a nonnegative park scale"
                    .into(),
            );
        }
        let mut result = Self::default();
        for s in &input.settlements.centers {
            let districts: Vec<_> = program
                .districts
                .iter()
                .filter(|d| d.settlement == s.id)
                .collect();
            if districts.is_empty() {
                continue;
            }
            let Some(body) = input.body(s)? else { continue };
            let water = input.selected_water(&body)?;
            let start = result.works.len();
            for w in c.works.iter().filter(|w| w.settlement == s.id) {
                let shape_ok = match w.kind {
                    WorkKind::Gate => matches!(w.geometry, Geometry::Point { .. }),
                    WorkKind::Park | WorkKind::Reservation => input.kernel.area(&w.geometry)? > 0.,
                    _ => !crate::spatial::trace_paths(&w.geometry).is_empty(),
                };
                if !shape_ok {
                    return Err(format!(
                        "Fixed city work {} has incompatible geometry",
                        w.id
                    ));
                }
                if !input
                    .kernel
                    .relation(&body, &w.geometry, Predicate::Covers)?
                {
                    return Err(format!(
                        "Fixed city work {} extends outside its settlement",
                        w.id
                    ));
                }
                if w.id == Id::NIL
                    || !w.width_m.is_finite()
                    || w.width_m < 0.
                    || result.works.iter().any(|old| old.id == w.id)
                {
                    return Err("City works require distinct identities and finite widths".into());
                }
                result.works.push(w.clone());
            }
            let destinations: Vec<_> = program
                .destinations
                .iter()
                .filter(|p| p.settlement == s.id)
                .collect();
            reserve(input, s, &body, &destinations, c, &water, &mut result.works)?;
            ways::connect(
                input,
                s,
                &body,
                &districts,
                &destinations,
                &water,
                c,
                seed,
                &mut result.works,
            )?;
            enclose(input, s, &body, c, &mut result.works, start)?;
            for gate in c
                .works
                .iter()
                .filter(|w| w.settlement == s.id && w.kind == WorkKind::Gate)
            {
                let local = &result.works[start..];
                for kind in [WorkKind::Wall, WorkKind::PrincipalWay] {
                    let mut distance = f64::INFINITY;
                    for w in local.iter().filter(|w| w.kind == kind) {
                        distance =
                            distance.min(input.kernel.distance(&gate.geometry, &w.geometry)?);
                    }
                    let tolerance = if kind == WorkKind::Wall {
                        gate.width_m.max(12.)
                    } else {
                        0.1
                    };
                    if distance > tolerance {
                        return Err(format!(
                            "Gate {} needs a viable opening connected to a principal way",
                            gate.id
                        ));
                    }
                }
            }
            let (territories, tracts) = super::partition::partition(
                input,
                s,
                &body,
                &districts,
                c,
                seed,
                &water,
                &result.works[start..],
            )?;
            result.bodies.insert(s.id, body);
            result.districts.extend(territories);
            result.tracts.extend(tracts);
        }
        if c.works
            .iter()
            .any(|w| !result.works.iter().any(|x| x.id == w.id))
            || c.district_pins
                .iter()
                .any(|d| !result.districts.iter().any(|x| x.id == d.id))
        {
            return Err("A pinned city feature lacks a selected district or settlement".into());
        }
        Ok(result)
    }
    pub fn features(&self) -> Vec<ProcessFeature> {
        let mut out: Vec<_> = self
            .bodies
            .iter()
            .map(|(id, g)| {
                feature(
                    child(*id, "city body"),
                    "plots",
                    "urbanGround",
                    g.clone(),
                    json!({"settlement":id}),
                )
            })
            .collect();
        out.extend(self.districts.iter().map(|d|feature(d.id,"settlements","district",d.geometry.clone(),json!({"settlement":d.settlement,"district":d.id,"population":d.population,"demand":d.demand}))));
        out.extend(self.tracts.iter().map(|d| {
            feature(
                d.id,
                "plots",
                "city-tract",
                d.geometry.clone(),
                json!({"district":d.district,"population":d.population,"demand":d.demand,"groundUse":d.demand.ground_use()}),
            )
        }));
        out.extend(self.works.iter().map(|w| {
            let (layer, kind) = match w.kind {
                WorkKind::PrincipalWay => ("roads", "thoroughfare"),
                WorkKind::Bridge => ("roads", "bridge"),
                WorkKind::Wall => ("structures", "cityWall"),
                WorkKind::Gate => ("structures", "cityGate"),
                WorkKind::Park => ("plots", "park"),
                WorkKind::Reservation => ("settlements", "cityPlace"),
            };
            feature(
                w.id,
                layer,
                kind,
                w.geometry.clone(),
                json!({"settlement":w.settlement,"widthM":w.width_m,"related":w.related}),
            )
        }));
        out
    }
}
#[expect(
    clippy::too_many_arguments,
    reason = "Reservation siting reads the actual body, destination requests, water, and retained city works"
)]
fn reserve(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    body: &Geometry,
    destinations: &[&Destination],
    c: &LayoutControls,
    water: &[(Id, Geometry)],
    out: &mut Vec<CityWork>,
) -> Result<(), String> {
    let k = input.kernel;
    let mut excluded = reservation_exclusions(input, s, body, c, water, out)?;
    for d in destinations {
        if d.kind == DestinationKind::Hotspot || out.iter().any(|w| w.id == d.id) {
            continue;
        }
        let Some(g) = reservation(input, d, body, c, excluded.as_ref())? else {
            continue;
        };
        excluded = match excluded {
            Some(e) => k.overlay(&e, &g, Overlay::Union)?,
            None => Some(g.clone()),
        };
        out.push(CityWork {
            id: d.id,
            settlement: s.id,
            kind: if d.is_park() {
                WorkKind::Park
            } else {
                WorkKind::Reservation
            },
            geometry: g,
            width_m: 0.,
            related: d.source.into_iter().collect(),
        });
    }
    Ok(())
}
fn reservation_exclusions(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    body: &Geometry,
    c: &LayoutControls,
    water: &[(Id, Geometry)],
    out: &[CityWork],
) -> Result<Option<Geometry>, String> {
    let k = input.kernel;
    let mut excluded: Vec<_> = water
        .iter()
        .map(|(_, g)| g.clone())
        .chain(
            out.iter()
                .filter(|w| {
                    w.settlement == s.id && matches!(w.kind, WorkKind::Park | WorkKind::Reservation)
                })
                .map(|w| w.geometry.clone()),
        )
        .collect();
    for w in &input.ways.segments {
        if w.mode.overland() {
            if let Some(trace) = k.clip_trace(&w.geometry, body)? {
                if let Some(bed) = k.buffer(&trace, (5. + w.use_weight.min(8.)) * 0.5)? {
                    excluded.push(bed);
                }
            }
        }
    }
    for w in c.works.iter().filter(|w| {
        w.settlement == s.id
            && matches!(
                w.kind,
                WorkKind::PrincipalWay | WorkKind::Wall | WorkKind::Bridge
            )
    }) {
        if let Some(bed) = k.buffer(&w.geometry, w.width_m.max(1.) * 0.5)? {
            excluded.push(bed);
        }
    }
    union(k, &excluded)
}
fn reservation(
    input: &UrbanInputs<'_>,
    d: &Destination,
    body: &Geometry,
    c: &LayoutControls,
    excluded: Option<&Geometry>,
) -> Result<Option<Geometry>, String> {
    let k = input.kernel;
    let source = input.places.sites.iter().find(|p| Some(p.id) == d.source);
    let radius =
        (d.area_m2 * (if d.is_park() { c.park_scale } else { 1. }) / std::f64::consts::PI).sqrt();
    if radius <= 0. {
        return Ok(None);
    }
    let geometry = match source {
        Some(p) => {
            let src_area = k.area(&p.geometry)?;
            if src_area > 0. && src_area <= d.area_m2 * 1.5 {
                p.geometry.clone()
            } else {
                k.buffer(&point(d.center), radius)?
                    .ok_or("City reservation lacks an extent")?
            }
        }
        None => k
            .buffer(&point(d.center), radius)?
            .ok_or("City reservation lacks an extent")?,
    };
    let Some(g) = k.overlay(&geometry, body, Overlay::Intersection)? else {
        return Ok(None);
    };
    match excluded {
        Some(e) => area_only(k, k.overlay(&g, e, Overlay::Difference)?),
        None => area_only(k, Some(g)),
    }
}

fn enclose(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    body: &Geometry,
    c: &LayoutControls,
    out: &mut Vec<CityWork>,
    start: usize,
) -> Result<(), String> {
    let k = input.kernel;
    let walls: Vec<_> = out[start..]
        .iter()
        .filter(|w| w.kind == WorkKind::Wall)
        .map(|w| (w.id, w.geometry.clone()))
        .collect();
    let mut walls = walls;
    let generated = walls.is_empty();
    if generated {
        if c.enclosure <= 0. || s.development * c.enclosure < 0.17 {
            return Ok(());
        }
        let radius = (k.area(&s.envelope)? / std::f64::consts::PI).sqrt();
        let setback = (radius * (0.12 - 0.055 * c.enclosure)).max(0.1);
        let Some(mut interior) = k.buffer(&s.envelope, -setback)? else {
            return Ok(());
        };
        if c.circularity > 0. {
            let Some(circle) =
                k.buffer(&point(s.center), radius * (1.65 - 0.82 * c.circularity))?
            else {
                return Ok(());
            };
            let Some(shape) = area_only(k, k.overlay(&interior, &circle, Overlay::Intersection)?)?
            else {
                return Ok(());
            };
            interior = shape;
        }
        let Some(ring) = k.boundary(&interior)? else {
            return Ok(());
        };
        let frame = k
            .boundary(input.selection)?
            .ok_or("City selection requires a boundary")?;
        // Discard segments tracing the clipped map frame, including its inward offset.
        let frame_strip = k
            .buffer(&frame, setback * 1.03)?
            .ok_or("City frame has no boundary strip")?;
        let Some(mut trace) = k.overlay(&ring, &frame_strip, Overlay::Difference)? else {
            return Ok(());
        };
        let Some(clipped) = k.clip_trace(&trace, body)? else {
            return Ok(());
        };
        trace = clipped;
        let mut keep: Vec<Vec<Position>> = Vec::new();
        for path in crate::spatial::trace_paths(&trace) {
            let len = path.len();
            let take = if c.enclosure >= 0.7 {
                len
            } else {
                (len as f64 * c.enclosure / 0.7).ceil() as usize
            };
            if take >= 2 {
                keep.push(path.into_iter().take(take).collect());
            }
        }
        if keep.is_empty() {
            return Ok(());
        }
        for gate in out[start..].iter().filter(|w| w.kind == WorkKind::Gate) {
            let Geometry::Point { coordinates } = gate.geometry else {
                unreachable!("validated gate")
            };
            let mut nearest = None;
            for (path, section) in keep.iter().enumerate() {
                for (index, seg) in section.windows(2).enumerate() {
                    let d = k.distance(&line(&[xy(seg[0]), xy(seg[1])]), &gate.geometry)?;
                    if nearest.is_none_or(|(best, _, _)| d < best) {
                        nearest = Some((d, path, index));
                    }
                }
            }
            if let Some((d, path, index)) = nearest {
                if d > 0.01 {
                    let segment = &keep[path][index..=index + 1];
                    let shaped = line(&[xy(segment[0]), xy(coordinates), xy(segment[1])]);
                    if !k.relation(body, &shaped, Predicate::Covers)? {
                        return Err(
                            "A requested gate would carry the enclosure outside the inhabited body"
                                .into(),
                        );
                    }
                    keep[path].insert(index + 1, coordinates);
                }
            }
        }
        let trace = Geometry::MultiLineString { coordinates: keep };
        let water = input.selected_water(body)?;
        let trace =
            if let Some(w) = union(k, &water.into_iter().map(|(_, g)| g).collect::<Vec<_>>())? {
                let Some(g) = k.overlay(&trace, &w, Overlay::Difference)? else {
                    return Ok(());
                };
                g
            } else {
                trace
            };
        walls.push((child(s.id, "principal enclosure"), trace));
    }
    install_gates(k, s, out, start, walls, generated)
}
fn install_gates(
    k: &dyn SpatialKernel,
    s: &Settlement,
    out: &mut Vec<CityWork>,
    start: usize,
    walls: Vec<(Id, Geometry)>,
    generated: bool,
) -> Result<(), String> {
    let roads: Vec<_> = out[start..]
        .iter()
        .filter(|w| w.kind == WorkKind::PrincipalWay)
        .map(|w| (w.id, w.geometry.clone(), w.width_m))
        .collect();
    for (id, wall) in walls {
        let mut gaps = vec![];
        for (road, g, width) in &roads {
            let Some(cross) = k.overlay(&wall, g, Overlay::Intersection)? else {
                continue;
            };
            for (i, p) in intersection_points(&cross).into_iter().enumerate() {
                let geometry = point(p);
                let gate = out[start..].iter().find(|w| {
                    w.kind == WorkKind::Gate
                        && k.distance(&w.geometry, &geometry)
                            .is_ok_and(|d| d < (*width).max(3.))
                });
                if gate.is_none() {
                    out.push(CityWork {
                        id: child(id, &format!("gate {road} {i}")),
                        settlement: s.id,
                        kind: WorkKind::Gate,
                        geometry: geometry.clone(),
                        width_m: *width,
                        related: vec![id, *road],
                    });
                }
                if let Some(gap) = k.buffer(&geometry, width * 0.6 + 0.2)? {
                    gaps.push(gap);
                }
            }
        }
        if generated {
            let remaining = match union(k, &gaps)? {
                Some(g) => k.overlay(&wall, &g, Overlay::Difference)?,
                None => Some(wall),
            };
            if let Some(geometry) = remaining {
                out.push(CityWork {
                    id,
                    settlement: s.id,
                    kind: WorkKind::Wall,
                    geometry,
                    width_m: 3.,
                    related: vec![],
                });
            }
        }
    }
    Ok(())
}
fn intersection_points(g: &Geometry) -> Vec<Point> {
    match g {
        Geometry::Point { coordinates } => vec![xy(*coordinates)],
        Geometry::MultiPoint { coordinates } => coordinates.iter().map(|p| xy(*p)).collect(),
        Geometry::GeometryCollection { geometries } => {
            geometries.iter().flat_map(intersection_points).collect()
        }
        _ => vec![],
    }
}
