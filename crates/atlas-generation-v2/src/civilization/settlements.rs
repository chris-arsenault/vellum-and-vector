use super::*;
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettlementRole {
    Port,
    Crossing,
    Market,
    Mining,
    Fishing,
    Farming,
    Sanctuary,
    Pass,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Siting {
    Anywhere,
    Mouth,
    BetweenRivers {
        first: Id,
        second: Id,
        radius_m: f64,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettlementRequest {
    pub id: Id,
    pub name: String,
    pub center: Point,
    pub radius_m: f64,
    pub role: Option<SettlementRole>,
    pub census: Option<u64>,
    pub envelope: Option<Geometry>,
    pub siting: Siting,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SettlementControls {
    pub abundance: f64,
    pub concentration: f64,
    pub urbanization: f64,
    pub interaction: f64,
    pub compactness: f64,
    pub requests: Vec<SettlementRequest>,
}
impl Default for SettlementControls {
    fn default() -> Self {
        Self {
            abundance: 0.55,
            concentration: 0.55,
            urbanization: 0.55,
            interaction: 0.55,
            compactness: 0.65,
            requests: vec![],
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settlement {
    pub id: Id,
    pub name: Option<String>,
    pub center: Point,
    pub envelope: Geometry,
    pub role: SettlementRole,
    pub reach_m: f64,
    pub development: f64,
    pub census: Option<u64>,
    pub satellite_of: Option<Id>,
    pub evidence: Vec<Id>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Occupation {
    pub center: Point,
    pub reach_m: f64,
    pub rural: f64,
    pub concentration: f64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Settlements {
    pub centers: Vec<Settlement>,
    pub population: Vec<Occupation>,
}
impl Settlements {
    pub fn intensity(&self, p: Point) -> f64 {
        let rural = self
            .population
            .iter()
            .map(|s| s.rural / (1. + (dist(p, s.center) / s.reach_m).powi(4)))
            .fold(0., f64::max);
        self.centers.iter().fold(rural, |value, s| {
            value + s.development / (1. + (dist(p, s.center) / (s.reach_m * 0.18)).powi(2))
        })
    }
    /// Each settlement one by one, the reach of its interaction by its development its
    /// salience: a census is not known on every map.
    pub fn instances(&self) -> Vec<crate::prominence::Instance> {
        self.centers
            .iter()
            .map(|s| crate::prominence::Instance {
                id: s.id,
                layer: "settlements".into(),
                kind: "settlement".into(),
                class: None,
                at: s.center,
                salience: s.reach_m * s.development,
            })
            .collect()
    }
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.centers.iter().flat_map(|s|{
            let facts=json!({"role":s.role,"census":s.census,"name":s.name,"development":s.development,"interactionMetres":s.reach_m,
                "settlement":s.id,"parentCentre":s.satellite_of,"evidence":s.evidence});
            [feature(s.id,"settlements","settlement",point(s.center),facts.clone()),feature(child(s.id,"occupied envelope"),"settlements","settlement-footprint",s.envelope.clone(),facts)]
        }).collect()
    }
    pub fn generate(
        d: &Domain<'_>,
        seed: u64,
        c: &SettlementControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        shares(&[
            c.abundance,
            c.concentration,
            c.urbanization,
            c.interaction,
            c.compactness,
        ])?;
        let mut result = Self::default();
        let draw = Chance::for_seed(seed, "civilization occupation");
        let reach = (d.reach() * (0.07 + 0.11 * c.interaction)).max(40.);
        capture(d, parent, c, &mut result)?;
        place_requests(d, c, draw, reach, &mut result)?;
        if c.abundance == 0.
            || d.detail == Detail::City
            || d.detail == Detail::Street
            || d.land.is_none()
        {
            return Ok(result);
        }
        let mut points = Vec::new();
        let mut scores = Vec::new();
        let side = (10. + 11. * c.abundance) as usize;
        let aspect = (d.frame.2 - d.frame.0) / (d.frame.3 - d.frame.1);
        let nx = (side as f64 * aspect.sqrt()).ceil() as usize;
        let ny = (side as f64 / aspect.sqrt()).ceil() as usize;
        for y in 0..ny {
            for x in 0..nx {
                let key = [x as f64, y as f64];
                let p = at(
                    d.frame,
                    (key[0] + draw.unit(key)) / nx as f64,
                    (key[1] + draw.nth(1).unit(key)) / ny as f64,
                );
                if !d.habitable(p)? {
                    continue;
                }
                let ground = (d.inputs.sample)(p)?;
                let water = d.water_distance(p)?.min((d.shore)(p)?.abs());
                let access = 1. / (1. + water / (reach * 0.35));
                let height = (d.height)(p)?;
                let rural = (0.22 + 0.5 * ground.fertility + 0.28 * access)
                    * (1. - ground.hazard.clamp(0., 1.))
                    / (1. + height.max(0.) / 3200.);
                result.population.push(Occupation {
                    center: p,
                    reach_m: reach,
                    rural: rural * c.abundance,
                    concentration: c.concentration,
                });
                scores.push(rural + draw.nth(3).unit(key) * (0.16 + 0.5 * c.concentration));
                points.push(p);
            }
        }
        let target =
            (c.abundance * points.len() as f64 / (5.5 + 6. * c.interaction)).ceil() as usize;
        let mut placed = 0;
        for i in ordered(&scores, atlas_hpc::Direction::Descending)? {
            if placed >= target {
                break;
            }
            let p = points[i];
            let id = d.id("settlement", i);
            if result
                .centers
                .iter()
                .any(|s| dist(p, s.center) < reach * (0.55 + 0.3 * s.development))
            {
                continue;
            }
            let strength = (scores[i]
                * (0.35 + 0.65 * c.urbanization)
                * draw.about(&id.to_bytes()).between([0., 0.], [0.55, 1.]))
            .clamp(0.03, 1.);
            let mut s = settlement(d, c, draw, id, p, strength, reach)?;
            s.satellite_of = result
                .centers
                .iter()
                .filter(|other| other.development > strength && dist(other.center, p) < reach * 2.)
                .min_by(|a, b| dist(a.center, p).total_cmp(&dist(b.center, p)))
                .map(|s| s.id);
            result.centers.push(s);
            placed += 1;
        }
        Ok(result)
    }
}
fn request_ok(d: &Domain<'_>, p: Point, condition: &Siting) -> Result<bool, String> {
    match *condition {
        Siting::Anywhere => Ok(true),
        Siting::Mouth => Ok(d
            .inputs
            .rivers
            .iter()
            .filter_map(|r| r.outlet)
            .any(|q| dist(p, q) < (d.reach() * 0.015).clamp(400., 15_000.))),
        Siting::BetweenRivers {
            first,
            second,
            radius_m,
        } => {
            if first == second || radius_m <= 0. {
                return Ok(false);
            }
            let mut vectors = Vec::new();
            for id in [first, second] {
                let Some(r) = d.inputs.rivers.iter().find(|r| r.id == id) else {
                    return Ok(false);
                };
                let q = xy(d.kernel.nearest_points(&point(p), &r.geometry)?[1]);
                if dist(p, q) > radius_m {
                    return Ok(false);
                }
                vectors.push([q[0] - p[0], q[1] - p[1]]);
            }
            Ok(vectors[0][0] * vectors[1][0] + vectors[0][1] * vectors[1][1] < 0.)
        }
    }
}
#[expect(
    clippy::too_many_arguments,
    reason = "A settlement is founded from its identity, site, development and reach, drawn under the stage's chance and controls; none derives from another"
)]
fn settlement(
    d: &Domain<'_>,
    c: &SettlementControls,
    draw: Chance,
    id: Id,
    p: Point,
    strength: f64,
    reach: f64,
) -> Result<Settlement, String> {
    let local = draw.about(&id.to_bytes());
    let radius = (90. + 4700. * strength.powf(2.5))
        .min(d.reach() * 0.055)
        .max(2.);
    let ground = (d.inputs.sample)(p)?;
    let shore = (d.shore)(p)?.abs();
    let near = d.near(p, reach * 0.3)?;
    let mineral = near.iter().any(|(s, _)| s.kind == OpportunityKind::Mineral);
    let shrine = near
        .iter()
        .any(|(s, _)| matches!(s.kind, OpportunityKind::Veil | OpportunityKind::Hallowed));
    let role = if shore < reach * 0.10 && strength > 0.42 {
        SettlementRole::Port
    } else if mineral {
        SettlementRole::Mining
    } else if shrine {
        SettlementRole::Sanctuary
    } else if d.water_distance(p)? < reach * 0.15 {
        SettlementRole::Crossing
    } else if shore < reach * 0.22 {
        SettlementRole::Fishing
    } else if (d.height)(p)? > 1400. {
        SettlementRole::Pass
    } else if ground.fertility > 0.60 {
        SettlementRole::Farming
    } else {
        SettlementRole::Market
    };
    let orientation = local.unit([0., 4.]) * TAU;
    let base_height = (d.height)(p)?;
    let mut ring = Vec::new();
    for i in 0..20 {
        let angle = TAU * i as f64 / 20.;
        let axis = 1. + (angle - orientation).cos().powi(2) * (1. - c.compactness);
        let probe = offset(p, angle, radius);
        let height_delta = ((d.height)(probe)? - base_height).abs();
        let grade = (height_delta / radius).min(1.);
        let distance =
            radius * local.between([i as f64, 3.], [0.75, 1.2]) * axis / (1. + 4. * grade);
        ring.push(Position::XY(offset(p, angle, distance)));
    }
    ring.push(ring[0]);
    let patch = Geometry::Polygon {
        coordinates: vec![ring],
    };
    let envelope = choose_piece(
        d,
        d.workable(&patch)?
            .ok_or("Settlement has no habitable envelope")?,
        p,
    )?
    .ok_or("Settlement centre is separated from its envelope")?;
    Ok(Settlement {
        id,
        name: None,
        center: p,
        envelope,
        role,
        reach_m: reach,
        development: strength,
        census: None,
        satellite_of: None,
        evidence: near.into_iter().map(|(s, _)| s.id).collect(),
    })
}
fn capture(
    d: &Domain<'_>,
    parent: Option<&Settlements>,
    c: &SettlementControls,
    result: &mut Settlements,
) -> Result<(), String> {
    if let Some(parent) = parent {
        for s in &parent.centers {
            if c.requests.iter().any(|r| r.id == s.id) {
                continue;
            }
            let Some(envelope) = d.clip_area(&s.envelope)? else {
                continue;
            };
            let mut s = s.clone();
            s.center = d.point_in_chart(s.center);
            if d.detail == Detail::City && s.census.is_none() {
                s.census = Some(
                    (d.kernel.area(&s.envelope)? * (0.0025 + 0.012 * s.development))
                        .round()
                        .max(1.) as u64,
                );
            }
            s.envelope = envelope;
            result.centers.push(s);
        }
        for o in &parent.population {
            let p = d.point_in_chart(o.center);
            if d.kernel.distance(&point(p), &d.outline)? <= o.reach_m * 2. {
                result.population.push(Occupation {
                    center: p,
                    ..o.clone()
                });
            }
        }
    }
    Ok(())
}
fn place_requests(
    d: &Domain<'_>,
    c: &SettlementControls,
    draw: Chance,
    reach: f64,
    result: &mut Settlements,
) -> Result<(), String> {
    let mut occupied: BTreeSet<_> = result.centers.iter().map(|s| s.id).collect();
    for request in &c.requests {
        if request.id == Id::NIL
            || !occupied.insert(request.id)
            || !request.radius_m.is_finite()
            || request.radius_m < 0.
            || !request.center.iter().all(|v| v.is_finite())
        {
            return Err(
                "Settlement requests require distinct identities and finite positions and radii"
                    .into(),
            );
        }
        let mut site = None;
        for i in 0..=72 {
            let local = draw.about(&request.id.to_bytes());
            let p = if i == 0 {
                request.center
            } else {
                offset(
                    request.center,
                    local.unit([i as f64, 0.]) * TAU,
                    request.radius_m * local.unit([i as f64, 1.]).sqrt(),
                )
            };
            if d.habitable(p)? && request_ok(d, p, &request.siting)? {
                site = Some(p);
                break;
            }
        }
        let p = site.ok_or_else(|| {
            format!(
                "No supported land satisfies the location and water relation for {}",
                request.name
            )
        })?;
        let mut s = settlement(d, c, draw, request.id, p, 0.85, reach)?;
        s.name = Some(request.name.clone());
        s.role = request.role.unwrap_or(s.role);
        if let Some(shape) = &request.envelope {
            let covered = d
                .workable(shape)?
                .ok_or("The requested settlement envelope misses dry land")?;
            if d.kernel.area(&covered)? < d.kernel.area(shape)? * 0.99999
                || !d.kernel.relation(&covered, &point(p), Predicate::Covers)?
            {
                return Err("The required settlement envelope must contain its centre and fit on habitable land".into());
            }
            s.envelope = choose_piece(d, covered, p)?
                .ok_or("The required settlement envelope is disconnected")?;
        }
        if let Some(n) = request.census {
            if n as f64 > d.kernel.area(&s.envelope)? * 0.055 {
                return Err(format!(
                    "{} exceeds the capacity of its inhabited envelope",
                    request.name
                ));
            }
            s.census = Some(n);
        }
        result.centers.push(s);
    }
    Ok(())
}
