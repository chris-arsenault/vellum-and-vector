use super::*;
use crate::hydrology::{HydroFeature, Reach, WaterNetwork};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MillraceRequest {
    pub reach: Id,
    pub intake: Point,
    pub return_to: Point,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Millrace {
    pub mill: Id,
    pub reach: Id,
    pub intake: Point,
    pub return_to: Point,
    pub wheel: Point,
    pub channel: Geometry,
    pub support: Geometry,
    /// Excavated channel footprint; the existing river bed is left in place.
    pub bed: Geometry,
    pub width_m: f64,
    pub flow_m3_s: f64,
    pub stages_m: [f64; 2],
}
pub(super) struct MillSite<'a> {
    pub facility: Id,
    pub lot: &'a Holding,
    pub geometry: &'a Geometry,
    pub access: &'a AccessNetwork,
    pub holdings: &'a Holdings,
    pub premises: &'a Premises,
    pub protected: &'a [Geometry],
}
impl Millrace {
    pub(super) fn plan(
        i: &StreetInputs<'_>,
        request: &MillraceRequest,
        site: MillSite<'_>,
    ) -> Result<Option<Self>, String> {
        let k = i.urban.kernel;
        let Some(r) = request.source(i.urban.water)? else {
            return Ok(None);
        };
        let Some((stations, ends, stages)) = stations(k, r, request)? else {
            return Ok(None);
        };
        let Some((channel, wheel)) = trace(k, i.urban.selection, site.geometry, r, stations, ends)?
        else {
            return Ok(None);
        };
        let flow = (r.runoff_m3_s * 0.16).min(1.5);
        let width = (flow / 0.65).sqrt().max(0.7);
        let excavation = k
            .buffer(&channel, width * 0.5)?
            .ok_or("The millrace needs bank width")?;
        let support = changed_footprint(k, &excavation, r, stations)?;
        let race = Self {
            mill: site.facility,
            reach: r.id,
            intake: ends[0],
            return_to: ends[1],
            wheel,
            channel,
            support,
            bed: excavation,
            width_m: width,
            flow_m3_s: flow,
            stages_m: stages,
        };
        Ok(site.permitted_ground(i, &race)?.then_some(race))
    }
    fn apply(&self, k: &dyn SpatialKernel, water: &mut WaterNetwork) -> Result<(), String> {
        let source = water
            .reaches
            .iter()
            .position(|r| r.id == self.reach)
            .ok_or("The millrace source reach is unavailable")?;
        let r = &water.reaches[source];
        if r.pinned || r.runoff_m3_s <= self.flow_m3_s {
            return Err("The millrace conflicts with a protected reach or available flow".into());
        }
        let req = MillraceRequest {
            reach: self.reach,
            intake: self.intake,
            return_to: self.return_to,
        };
        let Some(([a, b], ends, stages)) = stations(k, r, &req)? else {
            return Err("The approved millrace lost its intake, head or downstream return".into());
        };
        if distance(ends[0], self.intake) > 0.05
            || distance(ends[1], self.return_to) > 0.05
            || stages
                .iter()
                .zip(self.stages_m)
                .any(|(new, old)| (new - old).abs() > 0.05)
        {
            return Err("The millrace was laid out on a different reach geometry or stage".into());
        }
        let race = child(self.mill, "millrace");
        let bypass = child(self.mill, "bypassed reach");
        let tail = child(self.mill, "tailwater reach");
        if water
            .reaches
            .iter()
            .any(|r| [race, bypass, tail].contains(&r.id))
        {
            return Err("Mill waterworks conflict with an existing channel identity".into());
        }
        let stretch =
            |start, end, id, downstream, stage: [f64; 2], flow| -> Result<Reach, String> {
                let geometry = subline(k, &r.geometry, start, end)?;
                Ok(Reach {
                    id,
                    downstream,
                    stages_m: stage,
                    slope: (stage[0] - stage[1]) / k.length(&geometry)?,
                    geometry,
                    runoff_m3_s: flow,
                    ..r.clone()
                })
            };
        let head = stretch(
            0.,
            a,
            r.id,
            Some(bypass),
            [r.stages_m[0], stages[0]],
            r.runoff_m3_s,
        )?;
        let channel = stretch(
            a,
            b,
            bypass,
            Some(tail),
            stages,
            r.runoff_m3_s - self.flow_m3_s,
        )?;
        let downstream = stretch(
            b,
            1.,
            tail,
            r.downstream,
            [stages[1], r.stages_m[1]],
            r.runoff_m3_s,
        )?;
        let raceway = Reach {
            id: race,
            geometry: self.channel.clone(),
            downstream: Some(tail),
            stages_m: stages,
            slope: (stages[0] - stages[1]) / k.length(&self.channel)?,
            runoff_m3_s: self.flow_m3_s,
            width_m: self.width_m,
            depth_m: 0.65,
            contributing_area_m2: 0.,
            ..r.clone()
        };
        water.reaches[source] = head;
        water.reaches.extend([channel, raceway, downstream]);
        water.landforms.push(HydroFeature {
            id: child(self.mill, "race surface"),
            kind: "channel-surface".into(),
            layer: "rivers".into(),
            geometry: self.bed.clone(),
            cause: self.mill,
            attributes: BTreeMap::from([
                ("reach".into(), json!(race)),
                ("mill".into(), json!(self.mill)),
                ("setting".into(), json!("millrace")),
            ]),
            subject: Default::default(),
        });
        let upstream = self.reach;
        for (kind, point, from, to) in [
            (
                "mill-intake",
                self.intake,
                vec![upstream],
                vec![bypass, race],
            ),
            (
                "mill-tailrace",
                self.return_to,
                vec![bypass, race],
                vec![tail],
            ),
        ] {
            water.landforms.push(HydroFeature {
                id: child(self.mill, kind),
                cause: self.mill,
                layer: "rivers".into(),
                kind: kind.into(),
                geometry: pt(point),
                attributes: BTreeMap::from([
                    ("upstream".into(), json!(from)),
                    ("downstream".into(), json!(to)),
                    ("divertedM3S".into(), json!(self.flow_m3_s)),
                ]),
                subject: Default::default(),
            });
        }
        Ok(())
    }
}
impl MillraceRequest {
    fn source<'a>(&self, water: &'a WaterNetwork) -> Result<Option<&'a Reach>, String> {
        let Some(r) = water.reaches.iter().find(|r| r.id == self.reach) else {
            return Ok(None);
        };
        if !r.metric
            || r.pinned
            || !r.perennial
            || r.runoff_m3_s < 0.8
            || !matches!(r.geometry, Geometry::LineString { .. })
        {
            return Ok(None);
        }
        if !self
            .intake
            .iter()
            .chain(&self.return_to)
            .all(|x| x.is_finite())
        {
            return Err("Millrace intake and tail need finite positions".into());
        }
        Ok(Some(r))
    }
}
fn trace(
    k: &dyn SpatialKernel,
    selection: &Geometry,
    site: &Geometry,
    r: &Reach,
    stations: [f64; 2],
    ends: [Point; 2],
) -> Result<Option<(Geometry, Point)>, String> {
    let wheel = xy(k.nearest_points(site, &r.geometry)?[0]);
    let turn = k.line_fraction(&r.geometry, Position::XY(wheel))?;
    if turn <= stations[0]
        || turn >= stations[1]
        || k.distance(&pt(wheel), &r.geometry)? < r.width_m * 0.5 + 0.5
    {
        return Ok(None);
    }
    let mut coords = vec![Position::XY(ends[0])];
    // Add gentle smooth transition stations on longer headrace/tailrace legs instead of a stark
    // 3-point V-bend, while keeping the wheel strictly at the mill wall.
    for (a, b) in [(ends[0], wheel), (wheel, ends[1])] {
        if distance(a, b) > 18.0 {
            let mid = between(a, b, 0.5);
            let bend = [
                0.75 * mid[0] + 0.25 * wheel[0],
                0.75 * mid[1] + 0.25 * wheel[1],
            ];
            coords.push(Position::XY(bend));
        }
        coords.push(Position::XY(b));
    }
    let channel = Geometry::LineString {
        coordinates: coords,
    };
    let len = k.length(&channel)?;
    if len > 180. || len < 5. || !k.relation(selection, &channel, Predicate::Covers)? {
        return Ok(None);
    }
    Ok(Some((channel, wheel)))
}
type Stations = ([f64; 2], [Point; 2], [f64; 2]);
fn stations(
    k: &dyn SpatialKernel,
    r: &Reach,
    req: &MillraceRequest,
) -> Result<Option<Stations>, String> {
    let mut fractions = [0.; 2];
    let mut points = [[0.; 2]; 2];
    let mut stages = [0.; 2];
    for (j, p) in [req.intake, req.return_to].into_iter().enumerate() {
        let f = k.line_fraction(&r.geometry, Position::XY(p))?;
        let station = xy(k.line_at(&r.geometry, f)?);
        if distance(p, station) > r.width_m * 0.5 + 2. {
            return Ok(None);
        }
        fractions[j] = f;
        points[j] = station;
        stages[j] = r.stages_m[0] + (r.stages_m[1] - r.stages_m[0]) * f;
    }
    let len = k.length(&r.geometry)?;
    if fractions[0] * len < 1.
        || (1. - fractions[1]) * len < 1.
        || fractions[0] >= fractions[1]
        || stages[0] - stages[1] < 0.6
    {
        return Ok(None);
    }
    Ok(Some((fractions, points, stages)))
}
fn suitable_ground(i: &StreetInputs<'_>, g: &Geometry, levels: [f64; 2]) -> Result<bool, String> {
    let k = i.urban.kernel;
    let count = (k.length(g)? / 3.).ceil() as usize;
    for n in 1..count {
        let f = n as f64 / count as f64;
        let p = xy(k.line_at(g, f)?);
        let z = (i.urban.height)(p)?;
        let cut = z - (levels[0] + f * (levels[1] - levels[0]));
        if !(-0.95..=2.5).contains(&cut) {
            return Ok(false);
        }
    }
    Ok(true)
}
impl MillSite<'_> {
    fn permitted_ground(&self, i: &StreetInputs<'_>, race: &Millrace) -> Result<bool, String> {
        Ok(self.available(i, &race.bed, race.reach)?
            && self.preserves_channel_rights(i, &race.support, race.reach)?
            && suitable_ground(i, &race.channel, race.stages_m)?)
    }

    fn preserves_channel_rights(
        &self,
        i: &StreetInputs<'_>,
        support: &Geometry,
        reach: Id,
    ) -> Result<bool, String> {
        let k = i.urban.kernel;
        let fixed = self.access.reserved.iter().chain(self.protected).chain(
            self.access
                .crossings
                .iter()
                .filter(|x| x.water == reach)
                .map(|x| &x.geometry),
        );
        for g in fixed {
            if k.relation(support, g, Predicate::Intersects)? {
                return Ok(false);
            }
        }
        for crossing in i
            .urban
            .ways
            .segments
            .iter()
            .flat_map(|w| &w.crossings)
            .filter(|x| x.water == reach)
        {
            if k.relation(support, &pt(crossing.point), Predicate::Covers)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn available(&self, i: &StreetInputs<'_>, wet: &Geometry, water: Id) -> Result<bool, String> {
        let k = i.urban.kernel;
        let obstacles = self
            .access
            .reserved
            .iter()
            .chain(self.protected)
            .chain(
                self.holdings
                    .lots
                    .iter()
                    .filter(|l| {
                        l.id != self.lot.id
                            && !matches!(l.use_kind, HoldingUse::Common | HoldingUse::Court)
                    })
                    .map(|l| &l.geometry),
            )
            .chain(self.premises.buildings.iter().map(|b| &b.approach))
            .chain(
                self.premises
                    .buildings
                    .iter()
                    .filter(|b| b.lot != self.lot.id)
                    .map(|b| &b.geometry),
            )
            .chain(i.urban.water.lakes.iter().map(|l| &l.geometry));
        for g in obstacles {
            if k.relation(wet, g, Predicate::Intersects)? {
                return Ok(false);
            }
        }
        for l in &self.access.links {
            if k.distance(&l.axis(), wet)? < l.width_m * 0.5 {
                return Ok(false);
            }
        }
        for r in i.urban.water.reaches.iter().filter(|r| r.id != water) {
            if k.distance(&r.geometry, wet)? < r.width_m * 0.5 {
                return Ok(false);
            }
        }
        k.relation(i.urban.selection, wet, Predicate::Covers)
    }
}
fn changed_footprint(
    k: &dyn SpatialKernel,
    excavation: &Geometry,
    r: &Reach,
    stations: [f64; 2],
) -> Result<Geometry, String> {
    let channel = subline(k, &r.geometry, stations[0], stations[1])?;
    let natural = k
        .buffer(&channel, r.width_m * 0.5)?
        .ok_or("The natural bypass needs banks")?;
    k.overlay(excavation, &natural, Overlay::Union)?
        .ok_or("Mill waterworks need their local footprint".into())
}
fn subline(k: &dyn SpatialKernel, g: &Geometry, start: f64, end: f64) -> Result<Geometry, String> {
    let Geometry::LineString { coordinates } = g else {
        return Err("A millrace requires an ordered channel trace".into());
    };
    let fractions = k.line_fractions(g, coordinates)?;
    let mut path = vec![k.line_at(g, start)?];
    path.extend(
        coordinates
            .iter()
            .zip(fractions)
            .filter(|(_, f)| *f > start && *f < end)
            .map(|(p, _)| *p),
    );
    path.push(k.line_at(g, end)?);
    Ok(Geometry::LineString { coordinates: path })
}
impl LocalWorks {
    /// Realize every approved split and return on an independent copy of the accepted network.
    pub fn effective_water(
        &self,
        k: &dyn SpatialKernel,
        base: &WaterNetwork,
    ) -> Result<WaterNetwork, String> {
        let mut water = base.clone();
        for work in &self.millraces {
            work.apply(k, &mut water)?;
        }
        Ok(water)
    }
}
