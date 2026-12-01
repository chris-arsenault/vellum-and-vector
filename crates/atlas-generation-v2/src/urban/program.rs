use super::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DistrictProgram {
    pub id: Id,
    pub settlement: Id,
    pub name: Option<String>,
    pub center: Point,
    pub catchment_m: f64,
    pub role: EconomicRole,
    pub social: SocialCharacter,
    pub traits: Vec<SupportedTrait>,
    pub civic_order: f64,
    pub demand: Demand,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Destination {
    pub id: Id,
    pub settlement: Id,
    pub center: Point,
    pub area_m2: f64,
    pub park: bool,
    pub source: Option<Id>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CityProgram {
    pub districts: Vec<DistrictProgram>,
    pub destinations: Vec<Destination>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DistrictRequest {
    pub id: Id,
    pub settlement: Id,
    pub center: Point,
    pub name: Option<String>,
    pub role: Option<EconomicRole>,
    pub social: Option<SocialCharacter>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProgramControls {
    pub catchment_m: f64,
    pub density: f64,
    pub use_mix: f64,
    pub diversity: f64,
    pub civic_order: f64,
    pub trait_prevalence: f64,
    pub districts: Vec<DistrictRequest>,
    pub pins: Vec<DistrictProgram>,
    pub destinations: Vec<Destination>,
    pub trait_evidence: Vec<TraitEvidence>,
}
impl Default for ProgramControls {
    fn default() -> Self {
        Self {
            catchment_m: 900.,
            density: 0.58,
            use_mix: 0.65,
            diversity: 0.72,
            civic_order: 0.55,
            trait_prevalence: 0.45,
            districts: vec![],
            pins: vec![],
            destinations: vec![],
            trait_evidence: vec![],
        }
    }
}

impl CityProgram {
    pub fn generate(
        input: &UrbanInputs<'_>,
        seed: u64,
        c: &ProgramControls,
    ) -> Result<Self, String> {
        shares(&[
            c.density,
            c.use_mix,
            c.diversity,
            c.civic_order,
            c.trait_prevalence,
        ])?;
        if !c.catchment_m.is_finite() || c.catchment_m <= 0. {
            return Err("Choose a positive district catchment in metres".into());
        }
        let mut result = Self::default();
        for s in &input.settlements.centers {
            let Some(body) = input.body(s)? else { continue };
            if s.census == Some(0) {
                continue;
            }
            let wet = input.selected_water(&body)?;
            let wet = union(
                input.kernel,
                &wet.into_iter().map(|(_, g)| g).collect::<Vec<_>>(),
            )?;
            let dry = match wet {
                Some(w) => area_only(
                    input.kernel,
                    input.kernel.overlay(&body, &w, Overlay::Difference)?,
                )?,
                None => Some(body),
            };
            let Some(dry) = dry else { continue };
            result.found(
                input,
                s,
                &dry,
                c,
                Chance::for_seed(seed, "district intent").about(&s.id.to_bytes()),
            )?;
        }
        let required = c
            .pins
            .iter()
            .map(|p| p.id)
            .chain(c.districts.iter().map(|p| p.id));
        if required
            .into_iter()
            .any(|id| !result.districts.iter().any(|d| d.id == id))
        {
            return Err("A required district has no inhabited ground in this selection".into());
        }
        if c.destinations
            .iter()
            .any(|a| !result.destinations.iter().any(|d| d.id == a.id))
        {
            return Err("A required city destination has no occupied settlement".into());
        }
        Ok(result)
    }
    fn found(
        &mut self,
        input: &UrbanInputs<'_>,
        s: &Settlement,
        body: &Geometry,
        c: &ProgramControls,
        draw: Chance,
    ) -> Result<(), String> {
        let k = input.kernel;
        let area = k.area(body)?;
        let mask = k.prepare_area(body)?;
        let valid = |id: Id, p: Point, ds: &[DistrictProgram]| -> Result<(), String> {
            if id == Id::NIL
                || ds
                    .iter()
                    .any(|d| d.id == id || (d.settlement == s.id && distance(p, d.center) < 0.01))
                || !mask.covers(&point(p))?
            {
                return Err(
                    "District centres need distinct identities and inhabited, dry positions".into(),
                );
            }
            Ok(())
        };
        let first = self.districts.len();
        for pin in c.pins.iter().filter(|d| d.settlement == s.id) {
            valid(pin.id, pin.center, &self.districts)?;
            self.districts.push(pin.clone());
        }
        for req in c.districts.iter().filter(|d| d.settlement == s.id) {
            valid(req.id, req.center, &self.districts)?;
            self.add(input, s, c, req, draw)?;
        }
        let center = if mask.covers(&point(s.center))? {
            s.center
        } else {
            xy(k.interior_position(body)?)
        };
        let area_target = area / (std::f64::consts::PI * c.catchment_m.powi(2));
        let coverage = (area / k.area(&s.envelope)?.max(area)).clamp(0., 1.);
        let pop_target = s.census.map_or(area_target, |n| {
            n as f64 * coverage / (24_000. * (c.catchment_m / 900.).powi(2))
        });
        let weight = 0.5 * area_target + 0.5 * pop_target;
        let target = weight.round().max(1.) as usize;
        // A physical survey within the body supplies discrete reachable alternatives.
        // Authoring a denser catchment requests more samples and more destinations.
        let sites = survey(input, body, target.saturating_mul(14).max(20), draw)?;
        let mut eligible = vec![];
        let edge = k.boundary(body)?.ok_or("City body needs an exterior")?;
        for p in sites {
            let margin = k.distance(&point(p), &edge)? / c.catchment_m;
            let relief =
                ((input.height)(p)? - (input.height)(center)?).abs() / distance(p, center).max(1.);
            let support = input.settlements.intensity(p).clamp(0., 1.);
            eligible.push((
                p,
                (0.25 + margin.min(1.)) * (0.8 + 0.2 * support) / (1. + 3. * relief),
            ));
        }
        let mut ordinal = 0;
        while self.districts.len() - first < target {
            let founded = &self.districts[first..];
            let p = if founded.is_empty() {
                center
            } else {
                let best = eligible
                    .iter()
                    .enumerate()
                    .map(|(i, (p, w))| {
                        let nearest = founded
                            .iter()
                            .map(|d| distance(*p, d.center))
                            .fold(f64::INFINITY, f64::min);
                        (i, nearest * w)
                    })
                    .max_by(|a, b| a.1.total_cmp(&b.1));
                let Some((i, score)) = best else { break };
                if score < 0.01 {
                    break;
                }
                eligible.swap_remove(i).0
            };
            let id = loop {
                let id = child(s.id, &format!("district {ordinal}"));
                ordinal += 1;
                if self.districts.iter().all(|d| d.id != id) {
                    break id;
                }
            };
            self.add(
                input,
                s,
                c,
                &DistrictRequest {
                    id,
                    settlement: s.id,
                    center: p,
                    name: None,
                    role: None,
                    social: None,
                },
                draw,
            )?;
        }
        self.capture_destinations(input, s, mask.as_ref(), c)?;
        if !self
            .destinations
            .iter()
            .any(|d| d.settlement == s.id && d.park)
            && (target > 1 || area > 250_000.)
        {
            let d = self.districts[first..]
                .iter()
                .max_by(|a, b| a.demand.green.total_cmp(&b.demand.green))
                .unwrap();
            // Offset the common from the district centre to keep a usable approach.
            let p = eligible
                .iter()
                .min_by(|a, b| distance(a.0, d.center).total_cmp(&distance(b.0, d.center)))
                .map_or(d.center, |v| v.0);
            self.destinations.push(Destination {
                id: child(d.id, "principal common"),
                settlement: s.id,
                center: p,
                area_m2: area * (0.015 + 0.03 * d.demand.green),
                park: true,
                source: Some(d.id),
            });
        }
        Ok(())
    }
    fn capture_destinations(
        &mut self,
        input: &UrbanInputs<'_>,
        s: &Settlement,
        mask: &dyn atlas_map::spatial::AreaMask,
        c: &ProgramControls,
    ) -> Result<(), String> {
        let k = input.kernel;
        for req in c.destinations.iter().filter(|d| d.settlement == s.id) {
            if !mask.covers(&point(req.center))?
                || !req.area_m2.is_finite()
                || req.area_m2 < 0.
                || self.destinations.iter().any(|d| d.id == req.id)
            {
                return Err(
                    "A required reservation needs a distinct identity, dry centre and finite area"
                        .into(),
                );
            }
            self.destinations.push(req.clone());
        }
        for place in input.places.sites.iter().filter(|p| p.settlement == s.id) {
            if mask.covers(&point(place.center))? {
                self.destinations.push(Destination {
                    id: child(place.id, "city reservation"),
                    settlement: s.id,
                    center: place.center,
                    area_m2: k.area(&place.geometry)?.max(36.),
                    park: false,
                    source: Some(place.id),
                });
            }
        }
        Ok(())
    }
    fn add(
        &mut self,
        input: &UrbanInputs<'_>,
        s: &Settlement,
        c: &ProgramControls,
        req: &DistrictRequest,
        draw: Chance,
    ) -> Result<(), String> {
        let (role, social, traits) = character::character(
            input,
            s,
            req.center,
            c,
            &self.districts,
            draw.about(&req.id.to_bytes()),
        )?;
        let role = req.role.unwrap_or(role);
        let social = req.social.unwrap_or(social);
        self.districts.push(DistrictProgram {
            id: req.id,
            settlement: s.id,
            name: req.name.clone(),
            center: req.center,
            catchment_m: c.catchment_m,
            role,
            social,
            demand: Demand::compose(role, social, &traits, c.density, c.use_mix),
            traits,
            civic_order: c.civic_order,
        });
        Ok(())
    }
    pub fn features(&self) -> Vec<ProcessFeature> {
        let mut out: Vec<_> = self
            .districts
            .iter()
            .map(|d| {
                feature(
                    child(d.id, "program anchor"),
                    "settlements",
                    "district-program",
                    point(d.center),
                    json!(d),
                )
            })
            .collect();
        out.extend(self.destinations.iter().map(|d| {
            feature(
                child(d.id, "intended destination"),
                "settlements",
                "planned-destination",
                point(d.center),
                json!(d),
            )
        }));
        out
    }
}

pub(super) fn survey(
    input: &UrbanInputs<'_>,
    g: &Geometry,
    count: usize,
    draw: Chance,
) -> Result<Vec<Point>, String> {
    let bounds = input.kernel.bounds(g)?;
    let points: Vec<_> = (0..count)
        .map(|n| {
            Position::XY(at(
                bounds,
                draw.unit([n as f64, 0.]),
                draw.unit([n as f64, 1.]),
            ))
        })
        .collect();
    let inside = input.kernel.covers_points(g, &points)?;
    Ok(points
        .into_iter()
        .zip(inside)
        .filter_map(|(p, i)| i.then_some(xy(p)))
        .collect())
}
