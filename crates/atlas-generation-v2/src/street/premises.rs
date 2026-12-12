use super::{
    siting::{
        assign_street_addresses, rank_lots, site_holding, AreaSiting, SiteTarget, SitingContext,
        StreetFields,
    },
    *,
};
use atlas_catalogue::Closed;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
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
    #[serde(default)]
    pub premises_kind: Option<PremisesKind>,
    #[serde(default)]
    pub trade: Option<TradeSpecialty>,
    #[serde(default)]
    pub tier: u8,
    #[serde(default)]
    pub standing: f64,
    #[serde(default)]
    pub address_number: u32,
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
            result.push(feature(
                b.id,
                "buildings",
                b.use_kind.label(),
                b.geometry.clone(),
                json!({
                    "holding": b.lot,
                    "route": b.published_way,
                    "span": b.street,
                    "entrance": b.entrance,
                    "access": b.approach,
                    "form": b.form,
                    "premisesKind": b.premises_kind.map(|k| k.item().published_as),
                    "trade": b.trade.map(|t| t.item().published_as),
                    "tier": b.tier,
                    "standing": b.standing,
                    "streetNumber": b.address_number,
                    "floors": b.floors,
                    "buildingFunction": b.use_kind.function(),
                    "capacity": b.capacity,
                    "occupants": b.occupants(),
                    "households": b.households,
                    "condition": b.condition,
                    "culture": b.culture,
                }),
            ));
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
        let mut fields = StreetFields::new(&network.links);
        let mut area_siting: BTreeMap<Id, AreaSiting> = network
            .areas
            .iter()
            .map(|a| (a.id, AreaSiting::resolve(a, i, c, draw)))
            .collect();

        // 1. Accepted pinned premises first; seed spatial fields from their standing and trade.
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
            if let Some(area) = areas.get(&pin.area) {
                fields.seed_from_building(pin, area.posture.standing_segregation);
            }
            if let Some(st) = area_siting.get_mut(&pin.area) {
                st.placed_count += 1;
                st.placed_capacity += pin.capacity;
            }
            out.buildings.push(pin.clone());
        }
        let pinned = occupied.clone();

        // 2. Explicit author requests sited on nearest compatible accessible holding.
        {
            let mut ctx = SitingContext {
                inputs: i,
                controls: c,
                draw,
                fields: &mut fields,
                out: &mut out,
            };
            for request in &c.requests {
                if request.id == Id::NIL
                    || !request.near.iter().all(|x| x.is_finite())
                    || !request.within_m.is_finite()
                    || request.within_m < 0.
                    || ctx.out.buildings.iter().any(|b| b.id == request.id)
                {
                    return Err(
                        "Choose a distinct premises identity, finite position and search radius"
                            .into(),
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
                let mut placed = false;
                for lot in eligible {
                    let area = areas[&lot.area];
                    let lot_area_m2 = k.area(&lot.geometry)?;
                    let st = area_siting.get_mut(&lot.area).unwrap();
                    if site_holding(
                        &mut ctx,
                        SiteTarget {
                            lot,
                            lot_area_m2,
                            area,
                            anchor: true,
                            request: Some(request),
                        },
                        st,
                    )? {
                        occupied.insert(lot.id);
                        placed = true;
                        break;
                    }
                }
                if !placed {
                    return Err(format!(
                        "Requested premises {} lack a compatible accessible foundation",
                        request.id
                    ));
                }
            }

            // 3. Single-pass priority walk over remaining buildable lots (squares -> civic/anchors
            //    -> principal corners -> standing/frontage -> rear lanes), updating street fields.
            let ranked = rank_lots(k, &h.lots, &network.links, &occupied)?;
            for item in ranked {
                let area = areas[&item.lot.area];
                let st = area_siting.get_mut(&item.lot.area).unwrap();
                if site_holding(
                    &mut ctx,
                    SiteTarget {
                        lot: item.lot,
                        lot_area_m2: item.lot_area_m2,
                        area,
                        anchor: item.anchor,
                        request: None,
                    },
                    st,
                )? {
                    occupied.insert(item.lot.id);
                }
            }
        }

        // 4. Populate households against census/occupancy and assign odd/even street addresses.
        out.populate(network, &pinned, c, draw)?;
        assign_street_addresses(&mut out.buildings, &network.links);
        Ok(out)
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
