use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Form {
    RowHouse,
    CourtHouse,
    Detached,
    Compound,
    Tenement,
    Hall,
    Workshop,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Occupation {
    Home,
    Shop,
    Workshop,
    Warehouse,
    Inn,
    Institution,
}
impl Occupation {
    fn function(self) -> &'static str {
        match self {
            Self::Home => "residential",
            Self::Institution => "civic",
            _ => "economic",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Home => "house",
            Self::Shop => "shop",
            Self::Workshop => "workshop",
            Self::Warehouse => "warehouse",
            Self::Inn => "inn",
            Self::Institution => "institution",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Building {
    pub id: Id,
    pub lot: Id,
    pub area: Id,
    pub street: Id,
    pub published_way: Id,
    pub geometry: Geometry,
    pub entrance: Point,
    pub approach: Geometry,
    pub use_kind: Occupation,
    pub form: Form,
    pub floors: u16,
    pub capacity: u64,
    pub households: Vec<u16>,
    pub condition: f64,
    pub culture: Option<Id>,
}
impl Building {
    pub fn occupants(&self) -> u64 {
        self.households.iter().map(|&v| u64::from(v)).sum()
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Foundation {
    pub building: Id,
    pub support: Geometry,
    pub height_m: Option<f64>,
    pub clear_cover: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BuildingRequest {
    pub id: Id,
    pub use_kind: Occupation,
    pub near: Point,
    pub within_m: f64,
    pub holding: Option<Id>,
}
impl BuildingRequest {
    fn fits(&self, lot: &Holding) -> bool {
        if self.holding.is_some_and(|id| id != lot.id)
            || distance(self.near, lot.entry) > self.within_m
        {
            return false;
        }
        matches!(
            (lot.use_kind, self.use_kind),
            (
                HoldingUse::Dwelling | HoldingUse::Farmstead,
                Occupation::Home
            ) | (HoldingUse::Trading, Occupation::Shop | Occupation::Inn)
                | (
                    HoldingUse::WorkYard,
                    Occupation::Workshop | Occupation::Warehouse
                )
                | (HoldingUse::Civic, Occupation::Institution)
        )
    }
}
struct Site<'a> {
    lot: &'a Holding,
    area: &'a Neighborhood,
    request: Option<&'a BuildingRequest>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Premises {
    pub buildings: Vec<Building>,
    pub foundations: Vec<Foundation>,
    pub unplaced: BTreeMap<Id, u64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PremisesControls {
    pub density: f64,
    pub coverage: f64,
    pub height: f64,
    pub occupancy: f64,
    pub household_size: f64,
    pub condition: f64,
    pub trade_clustering: f64,
    pub permit_clearance: bool,
    pub permit_grading: bool,
    pub pins: Vec<Building>,
    pub requests: Vec<BuildingRequest>,
    pub census: BTreeMap<Id, u64>,
}
impl Default for PremisesControls {
    fn default() -> Self {
        Self {
            density: 0.82,
            coverage: 0.7,
            height: 0.45,
            occupancy: 0.78,
            household_size: 0.5,
            condition: 0.75,
            trade_clustering: 0.56,
            permit_clearance: false,
            permit_grading: false,
            pins: vec![],
            requests: vec![],
            census: BTreeMap::new(),
        }
    }
}
impl Premises {
    pub fn features(&self) -> Vec<ProcessFeature> {
        let mut result = Vec::new();
        for b in &self.buildings {
            result.push(feature(b.id,"buildings",b.use_kind.label(),b.geometry.clone(),
                json!({"holding":b.lot,"route":b.published_way,"span":b.street,"entrance":b.entrance,"access":b.approach,"form":b.form,
                    "floors":b.floors,"buildingFunction":b.use_kind.function(),"capacity":b.capacity,"occupants":b.occupants(),"households":b.households,"condition":b.condition,"culture":b.culture})));
        }
        result
    }
    pub fn generate(
        i: &StreetInputs<'_>,
        up: &Upstream<'_>,
        seed: u64,
        c: &PremisesControls,
    ) -> Result<Self, String> {
        let (network, h) = (up.get::<AccessNetwork>()?, up.get::<Holdings>()?);
        shares(&[
            c.density,
            c.coverage,
            c.height,
            c.occupancy,
            c.household_size,
            c.condition,
            c.trade_clustering,
        ])?;
        let k = i.urban.kernel;
        let mut out = Self::default();
        let mut occupied: BTreeSet<Id> = BTreeSet::new();
        let lots: BTreeMap<_, _> = h.lots.iter().map(|l| (l.id, l)).collect();
        let areas: BTreeMap<_, _> = network.areas.iter().map(|a| (a.id, a)).collect();
        let draw = Chance::for_seed(seed, "premises on eligible holdings");
        for pin in &c.pins {
            let l = lots
                .get(&pin.lot)
                .ok_or("Pinned building requires its original holding")?;
            if pin.id == Id::NIL
                || pin.street != l.street
                || pin.area != l.area
                || !k.relation(&l.geometry, &pin.geometry, Predicate::Covers)?
                || !k.relation(&l.geometry, &pin.approach, Predicate::Covers)?
                || k.distance(&pt(pin.entrance), &pin.geometry)? > 0.05
                || pin.occupants() > pin.capacity
                || !occupied.insert(pin.lot)
            {
                return Err(format!(
                    "Pinned premises {} conflict with their parcel, capacity or access",
                    pin.id
                ));
            }
            out.buildings.push(pin.clone());
        }
        let pinned = occupied.clone();
        for request in &c.requests {
            if request.id == Id::NIL
                || !request.near.iter().all(|x| x.is_finite())
                || !request.within_m.is_finite()
                || request.within_m < 0.
                || out.buildings.iter().any(|b| b.id == request.id)
            {
                return Err(
                    "Choose a distinct premises identity, finite position and search radius".into(),
                );
            }
            let mut eligible: Vec<_> = h
                .lots
                .iter()
                .filter(|l| request.fits(l) && !occupied.contains(&l.id))
                .collect();
            eligible.sort_by(|a, b| {
                distance(request.near, a.entry).total_cmp(&distance(request.near, b.entry))
            });
            let before = out.buildings.len();
            for lot in eligible {
                out.build(
                    i,
                    Site {
                        lot,
                        area: areas[&lot.area],
                        request: Some(request),
                    },
                    c,
                    draw,
                )?;
                if out.buildings.len() > before {
                    occupied.insert(lot.id);
                    break;
                }
            }
            if out.buildings.len() == before {
                return Err(format!(
                    "Requested premises {} lack a compatible accessible foundation",
                    request.id
                ));
            }
        }
        for lot in &h.lots {
            if occupied.contains(&lot.id) {
                continue;
            }
            out.build(
                i,
                Site {
                    lot,
                    area: areas[&lot.area],
                    request: None,
                },
                c,
                draw,
            )?;
        }
        out.populate(network, &pinned, c, draw)?;
        Ok(out)
    }
    fn build(
        &mut self,
        i: &StreetInputs<'_>,
        site: Site<'_>,
        c: &PremisesControls,
        draw: Chance,
    ) -> Result<(), String> {
        let Site { lot, area, request } = site;
        let k = i.urban.kernel;
        let d = area.demand;
        let local = draw.about(&lot.id.to_bytes());
        if request.is_none() && local.unit([0., 0.]) > c.density * (0.65 + 0.35 * d.density) {
            return Ok(());
        }
        let Some(use_kind) = request
            .map(|r| r.use_kind)
            .or_else(|| occupant_use(lot, c, local, draw))
        else {
            return Ok(());
        };
        let form = building_form(lot, area, c, use_kind);
        let Some((size, geometry)) = footprint(k, lot, d, c, form)? else {
            return Ok(());
        };
        let entrance = xy(k.nearest_points(&pt(lot.entry), &geometry)?[1]);
        let approach = passage(lot.entry, entrance);
        if !k.relation(&lot.geometry, &approach, Predicate::Covers)? {
            return Ok(());
        }
        let p = xy(k.interior_position(&geometry)?);
        let z = (i.urban.height)(p)?;
        let rise = (z - (i.urban.height)(lot.entry)?).abs() / distance(p, lot.entry).max(1.);
        let ground = (i.ground)(p)?;
        if rise > 0.45
            || rise > 0.18 && !c.permit_grading
            || ground.woodland > 0.85 && !c.permit_clearance
        {
            return Ok(());
        }
        let id = request.map_or_else(|| child(lot.id, "premises"), |r| r.id);
        if rise > 0.18 || ground.woodland > 0.65 && c.permit_clearance {
            self.foundations.push(Foundation {
                building: id,
                support: geometry.clone(),
                height_m: (rise > 0.18).then_some(z),
                clear_cover: ground.woodland > 0.65 && c.permit_clearance,
            });
        }
        let floors = 1
            + (c.height * (0.8 + 3.8 * d.density) * local.unit([3., 0.])).round() as u16
            + u16::from(matches!(form, Form::Tenement));
        let residential = match use_kind {
            Occupation::Home => 0.88,
            Occupation::Inn => 0.65,
            Occupation::Shop => 0.28,
            _ => 0.,
        };
        let capacity =
            (size * f64::from(floors) * residential / (14. + area.wealth * 12.)).floor() as u64;
        self.buildings.push(Building {
            id,
            lot: lot.id,
            area: area.id,
            street: lot.street,
            published_way: lot.published_way,
            geometry,
            entrance,
            approach,
            use_kind,
            form,
            floors,
            capacity,
            households: vec![],
            condition: (0.38 * c.condition + 0.45 * area.wealth + 0.17 * local.unit([4., 0.])
                - 0.12 * ground.hazard)
                .clamp(0., 1.),
            culture: area.culture,
        });
        Ok(())
    }

    fn populate(
        &mut self,
        network: &AccessNetwork,
        occupied: &BTreeSet<Id>,
        c: &PremisesControls,
        draw: Chance,
    ) -> Result<(), String> {
        let areas: BTreeMap<_, _> = network.areas.iter().map(|a| (a.id, a)).collect();
        let mut per_area: BTreeMap<Id, Vec<usize>> = BTreeMap::new();
        for (n, b) in self.buildings.iter().enumerate() {
            per_area
                .entry(
                    if areas[&b.area].farm.is_some()
                        && areas.contains_key(&areas[&b.area].settlement)
                        && !c.census.contains_key(&b.area)
                    {
                        areas[&b.area].settlement
                    } else {
                        b.area
                    },
                )
                .or_default()
                .push(n);
        }
        for area in &network.areas {
            let indices = per_area.get(&area.id).map(Vec::as_slice).unwrap_or(&[]);
            let capacity = indices
                .iter()
                .filter(|&&n| !occupied.contains(&self.buildings[n].lot))
                .map(|&n| self.buildings[n].capacity)
                .sum::<u64>();
            let kept = indices
                .iter()
                .map(|&n| self.buildings[n].occupants())
                .sum::<u64>();
            let target = c
                .census
                .get(&area.id)
                .copied()
                .or(area.census)
                .unwrap_or(kept + (capacity as f64 * c.occupancy).round() as u64);
            if kept > target {
                return Err(format!(
                    "Pinned households exceed the specified census in {}",
                    area.id
                ));
            }
            let mut left = target - kept;
            let mut beds = capacity;
            for &n in indices {
                let b = &mut self.buildings[n];
                if occupied.contains(&b.lot) || b.capacity == 0 {
                    continue;
                }
                let count = ((left.min(beds) as u128 * u128::from(b.capacity)
                    + u128::from(beds) / 2)
                    / u128::from(beds.max(1))) as u64;
                let mut residents = count.min(left).min(b.capacity);
                left -= residents;
                beds -= b.capacity;
                while residents > 0 {
                    let size = 1
                        + (draw
                            .about(&b.id.to_bytes())
                            .unit([b.households.len() as f64, 5.])
                            * (1. + 6. * c.household_size))
                            .round() as u16;
                    let household = residents.min(u64::from(size)) as u16;
                    b.households.push(household);
                    residents -= u64::from(household);
                }
            }
            if left > 0 {
                self.unplaced.insert(area.id, left);
            }
        }
        if c.census.keys().any(|id| !areas.contains_key(id)) {
            return Err("A census must identify a selected settlement or tract".into());
        }
        Ok(())
    }
}
fn occupant_use(
    lot: &Holding,
    c: &PremisesControls,
    local: Chance,
    draw: Chance,
) -> Option<Occupation> {
    Some(match lot.use_kind {
        HoldingUse::Dwelling | HoldingUse::Farmstead => Occupation::Home,
        HoldingUse::Trading => {
            if local.unit([1., 0.]) < 0.18 {
                Occupation::Inn
            } else {
                Occupation::Shop
            }
        }
        HoldingUse::WorkYard => {
            let street = draw.about(&lot.street.to_bytes()).unit([2., 0.]);
            if (1. - c.trade_clustering) * local.unit([2., 0.]) + street * c.trade_clustering < 0.58
            {
                Occupation::Workshop
            } else {
                Occupation::Warehouse
            }
        }
        HoldingUse::Civic => Occupation::Institution,
        _ => return None,
    })
}
fn building_form(
    lot: &Holding,
    area: &Neighborhood,
    c: &PremisesControls,
    use_kind: Occupation,
) -> Form {
    let d = area.demand;
    match use_kind {
        Occupation::Home if d.density > 0.75 && lot.frontage_m > 8. && c.height > 0.4 => {
            Form::Tenement
        }
        Occupation::Home if d.density > 0.65 => Form::RowHouse,
        Occupation::Home if area.wealth > 0.58 && lot.frontage_m > 14. => Form::CourtHouse,
        Occupation::Home => Form::Detached,
        Occupation::Workshop => Form::Workshop,
        Occupation::Warehouse if lot.frontage_m > 18. => Form::Compound,
        Occupation::Shop => Form::RowHouse,
        _ => Form::Hall,
    }
}
fn footprint(
    k: &dyn SpatialKernel,
    lot: &Holding,
    d: Demand,
    c: &PremisesControls,
    form: Form,
) -> Result<Option<(f64, Geometry)>, String> {
    let attached = matches!(form, Form::RowHouse | Form::Tenement);
    let half = lot.frontage_m
        * 0.5
        * (if attached {
            1.
        } else {
            0.48 + 0.45 * c.coverage
        });
    let front = if attached {
        0.4
    } else {
        1.2 + (1. - d.density) * 2.8
    };
    let back = (front + lot.depth_m * (0.32 + 0.5 * c.coverage)).min(lot.depth_m - 0.65);
    if back - front < 2.7 {
        return Ok(None);
    }
    let rect = |x, y| super::holdings::rectangle(lot.entry, lot.bearing, lot.inward, x, y);
    let mut envelope = rect([-half, half], [front, back]);
    if matches!(form, Form::CourtHouse | Form::Compound | Form::Tenement)
        && half > 4.2
        && back - front > 9.
    {
        let open = rect(
            [-half * 0.46, half * 0.46],
            [front + (back - front) * 0.46, back + 1.],
        );
        let Some(g) = cut(k, envelope, &open)? else {
            return Ok(None);
        };
        envelope = g;
    }
    let Some(candidate) = k
        .overlay(&envelope, &lot.geometry, Overlay::Intersection)?
        .and_then(polygon)
    else {
        return Ok(None);
    };
    let mut best = None;
    for part in parts(candidate) {
        let size = k.area(&part)?;
        if size > 13. && best.as_ref().is_none_or(|(a, _)| size > *a) {
            best = Some((size, part));
        }
    }
    let Some((mut size, mut geometry)) = best else {
        return Ok(None);
    };
    // An oblique parcel edge and its clipped foundation can round to opposite
    // sides of the precision grid. Keep the setback inside the accepted right.
    if !k.relation(&lot.geometry, &geometry, Predicate::Covers)? {
        let Some(inset) = k.buffer(&geometry, -0.02)?.and_then(polygon) else {
            return Ok(None);
        };
        if !k.relation(&lot.geometry, &inset, Predicate::Covers)? {
            return Ok(None);
        }
        geometry = inset;
        size = k.area(&geometry)?;
    }
    Ok(Some((size, geometry)))
}
