use super::*;

/// Test a proposed impoundment against accepted flow, downstream drainage, and valley walls.
pub(super) fn propose(
    d: &Domain<'_>,
    req: &DamRequest,
    r: &Reach,
    water: &WaterNetwork,
) -> Result<Option<(DamWork, Amendment)>, String> {
    let fall = r.stages_m[0] - r.stages_m[1];
    if !req.rise_m.is_finite()
        || req.rise_m <= 0.
        || !(0.0..1.0).contains(&req.station)
        || !fall.is_finite()
        || fall * req.station <= req.rise_m
        || r.pinned
        || !r.perennial
        || r.runoff_m3_s <= 0.
        || !matches!(r.geometry, Geometry::LineString { .. })
        || !viable_outlet(water, r)
    {
        return Ok(None);
    }
    let inlet_station = req.station - req.rise_m / fall;
    let stage = r.stages_m[0] - fall * inlet_station;
    let survey = Survey { d, r, stage };
    let Some((geometry, axis)) = survey.basin(inlet_station, req.station)? else {
        return Ok(None);
    };
    let sill = xy(d.kernel.line_at(&r.geometry, req.station)?);
    let inlet = xy(d.kernel.line_at(&r.geometry, inlet_station)?);
    if !d
        .kernel
        .relation(&geometry, &point(sill), Predicate::Intersects)?
    {
        return Ok(None);
    }
    let radius_m = (r.width_m * 0.22).max(1.);
    let Some(footprint) = d.kernel.buffer(&axis, radius_m)? else {
        return Ok(None);
    };
    for other in water.reaches.iter().filter(|other| other.id != r.id) {
        if d.kernel
            .relation(&geometry, &other.geometry, Predicate::Intersects)?
            || d.kernel
                .relation(&footprint, &other.geometry, Predicate::Intersects)?
        {
            return Ok(None);
        }
    }
    let reservoir = Lake {
        id: child(req.id, "reservoir"),
        geometry,
        stage_m: stage,
        bed_m: stage - req.rise_m - r.depth_m.max(0.),
        outlet: r.outlet.clone(),
        spill: Some(sill),
        saline: false,
        crater: false,
    };
    let op = Amendment {
        cause: req.id,
        kind: Earthwork::DamEmbankment,
        axis,
        support: footprint.clone(),
        radius_m,
        displacement_m: req.rise_m,
    };
    Ok(Some((
        DamWork {
            id: req.id,
            reach: r.id,
            inlet,
            footprint,
            reservoir,
        },
        op,
    )))
}

fn viable_outlet(water: &WaterNetwork, r: &Reach) -> bool {
    let mut seen = BTreeSet::new();
    let mut next = r;
    loop {
        if !seen.insert(next.id)
            || next.stages_m[1] > next.stages_m[0]
            || next.outlet.id != r.outlet.id
        {
            return false;
        }
        let Some(id) = next.downstream else {
            return next.outlet.id != Id::NIL;
        };
        let Some(reach) = water.reaches.iter().find(|reach| reach.id == id) else {
            return next.outlet.kind == crate::hydrology::OutletKind::External;
        };
        if reach.stages_m[1] > next.stages_m[1] {
            return false;
        }
        next = reach;
    }
}

struct Survey<'a, 'b> {
    d: &'a Domain<'b>,
    r: &'a Reach,
    stage: f64,
}
impl Survey<'_, '_> {
    fn basin(&self, from: f64, to: f64) -> Result<Option<(Geometry, Geometry)>, String> {
        let k = self.d.kernel;
        let length = k.length(&self.r.geometry)? * (to - from);
        if length <= self.r.width_m {
            return Ok(None);
        }
        // Each adjacent pair of surveyed banks encloses one connected strip of inundated valley.
        let count = (length / (self.r.width_m.max(1.) * 2.))
            .ceil()
            .clamp(6., 64.) as usize;
        let mut sections = vec![];
        for i in 0..=count {
            let station = from + (to - from) * (i as f64 / count as f64);
            let Some(section) = self.banks(station)? else {
                return Ok(None);
            };
            sections.push(section);
        }
        let banks = sections.last().ok_or("Missing valley cross section")?;
        let barrier_span = dist(banks[0], banks[1]);
        if !sections
            .iter()
            .any(|[a, b]| dist(*a, *b) > barrier_span * 1.15)
        {
            return Ok(None);
        }
        let mut strips = vec![];
        for pair in sections.windows(2) {
            let [left, right] = pair[0];
            let [up, down] = pair[1];
            strips.push(Geometry::Polygon {
                coordinates: vec![[left, up, down, right, left].map(Position::XY).to_vec()],
            });
        }
        let Some(g) = k.union_all(&strips)?.and_then(polygon) else {
            return Ok(None);
        };
        if !matches!(g, Geometry::Polygon { .. }) {
            return Ok(None);
        }
        Ok(Some((g, line(banks))))
    }
    fn banks(&self, t: f64) -> Result<Option<[Point; 2]>, String> {
        let k = self.d.kernel;
        let center = xy(k.line_at(&self.r.geometry, t)?);
        if !self.d.contains(center)? {
            return Ok(None);
        }
        let a = xy(k.line_at(&self.r.geometry, (t - 0.0001).max(0.))?);
        let b = xy(k.line_at(&self.r.geometry, (t + 0.0001).min(1.))?);
        let length = dist(a, b);
        if length <= 0. {
            return Ok(None);
        }
        let normal = [(a[1] - b[1]) / length, (b[0] - a[0]) / length];
        let mut banks = [center; 2];
        for (slot, sign) in banks.iter_mut().zip([-1., 1.]) {
            let Some(bank) = self.bank(center, [normal[0] * sign, normal[1] * sign])? else {
                return Ok(None);
            };
            *slot = bank;
        }
        Ok(Some(banks))
    }
    fn bank(&self, center: Point, normal: Point) -> Result<Option<Point>, String> {
        let sample = |r: f64| [center[0] + r * normal[0], center[1] + r * normal[1]];
        // The river already occupies its channel. Search outwards for the first containing bank.
        let mut wet = self.r.width_m.max(1.) * 0.5;
        let mut next = wet * 1.15;
        let limit = self
            .d
            .reach()
            .min((self.r.width_m.max(1.) * 128.).max(250.));
        while next <= limit {
            let p = sample(next);
            if !self.d.contains(p)? {
                return Ok(None);
            }
            if (self.d.height)(p)? >= self.stage {
                for _ in 0..7 {
                    let middle = (wet + next) * 0.5;
                    if (self.d.height)(sample(middle))? >= self.stage {
                        next = middle;
                    } else {
                        wet = middle;
                    }
                }
                return Ok(Some(sample((next + wet) * 0.5)));
            }
            wet = next;
            next *= 1.35;
        }
        Ok(None)
    }
}

impl RegionalPlaces {
    pub fn effective_water(
        &self,
        k: &dyn SpatialKernel,
        base: &WaterNetwork,
    ) -> Result<WaterNetwork, String> {
        let mut effective = base.clone();
        for dam in &self.dams {
            if effective.lakes.iter().any(|l| l.id == dam.reservoir.id) {
                continue;
            }
            if let Some(i) = effective.reaches.iter().position(|r| r.id == dam.reach) {
                let pieces = dam.partition(k, &effective.reaches[i])?;
                if !pieces.is_empty() {
                    effective.reaches.splice(i..=i, pieces);
                }
            }
            effective.lakes.push(dam.reservoir.clone());
        }
        Ok(effective)
    }
}
impl DamWork {
    fn partition(&self, k: &dyn SpatialKernel, r: &Reach) -> Result<Vec<Reach>, String> {
        let Geometry::LineString { coordinates } = &r.geometry else {
            return Ok(vec![]);
        };
        if coordinates.len() < 2
            || !k.relation(&self.reservoir.geometry, &r.geometry, Predicate::Intersects)?
        {
            return Ok(vec![]);
        }
        if r.pinned {
            return Err("Reservoir conflicts with a pinned reach".into());
        }
        let spill = self
            .reservoir
            .spill
            .ok_or("Reservoir has no downstream spill")?;
        let fractions = k.line_fractions(
            &r.geometry,
            &[Position::XY(self.inlet), Position::XY(spill)],
        )?;
        let (head, sill) = (fractions[0], fractions[1]);
        if sill <= head {
            return Ok(vec![]);
        }
        let positions = k.line_fractions(&r.geometry, coordinates)?;
        let id_pool = child(self.id, "impounded reach");
        let id_tail = child(self.id, "outflow reach");
        let ordinary = |f: f64| r.stages_m[0] + (r.stages_m[1] - r.stages_m[0]) * f;
        let mut parts = vec![];
        for (start, end, id, stages) in [
            (0., head, r.id, [r.stages_m[0], self.reservoir.stage_m]),
            (head, sill, id_pool, [self.reservoir.stage_m; 2]),
            (sill, 1., id_tail, [ordinary(sill), r.stages_m[1]]),
        ] {
            if end - start <= 1e-9 {
                continue;
            }
            let mut segment = vec![k.line_at(&r.geometry, start)?];
            segment.extend(
                coordinates
                    .iter()
                    .zip(&positions)
                    .filter(|(_, f)| **f > start && **f < end)
                    .map(|(p, _)| *p),
            );
            segment.push(k.line_at(&r.geometry, end)?);
            let geometry = Geometry::LineString {
                coordinates: segment,
            };
            let slope = ((stages[0] - stages[1]) / k.length(&geometry)?.max(0.1)).max(0.);
            parts.push(Reach {
                id,
                stages_m: stages,
                slope,
                geometry,
                ..r.clone()
            });
        }
        // Incoming tributaries continue to reference the identity of the accepted reach.
        if let Some(first) = parts.first_mut() {
            first.id = r.id;
        }
        for i in 1..parts.len() {
            parts[i - 1].downstream = Some(parts[i].id);
        }
        Ok(parts)
    }
}
