use super::*;
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LandUse {
    Arable,
    Irrigated,
    Orchard,
    Pasture,
    Common,
    ManagedWood,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tract {
    pub id: Id,
    pub settlement: Id,
    pub geometry: Geometry,
    pub use_kind: LandUse,
    pub intensity: f64,
    pub access: Point,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WorkingLand {
    pub tracts: Vec<Tract>,
    #[serde(default)]
    pub clearings: Vec<crate::ecology::CoverChange>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LandUseControls {
    pub extent: f64,
    pub intensity: f64,
    pub pastoral: f64,
    pub enclosure: f64,
    pub protected: Vec<Geometry>,
    pub permit_clearing: bool,
    pub pins: Vec<Tract>,
}
impl Default for LandUseControls {
    fn default() -> Self {
        Self {
            extent: 0.52,
            intensity: 0.62,
            pastoral: 0.4,
            enclosure: 0.45,
            protected: vec![],
            permit_clearing: false,
            pins: vec![],
        }
    }
}
impl WorkingLand {
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.tracts.iter().map(|t|feature(t.id,"land-use","productive-land",t.geometry.clone(),json!({"use":t.use_kind,"settlement":t.settlement,"intensity":t.intensity,"access":t.access}))).collect()
    }
    pub fn generate(
        d: &Domain<'_>,
        up: &Upstream<'_>,
        seed: u64,
        c: &LandUseControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        let settlements = up.get::<Settlements>()?;
        shares(&[c.extent, c.intensity, c.pastoral, c.enclosure])?;
        let mut tracts = Vec::new();
        let mut known = BTreeSet::new();
        capture_tracts(d, c, parent, &mut known, &mut tracts)?;
        let mut exclude = c.protected.clone();
        exclude.extend(settlements.centers.iter().map(|s| s.envelope.clone()));
        exclude.extend(tracts.iter().map(|t| t.geometry.clone()));
        let mut occupied = atlas_map::spatial::BoundsIndex::default();
        for g in &exclude {
            occupied.push(d.kernel.bounds(g)?);
        }
        for s in &settlements.centers {
            if c.extent == 0. {
                break;
            }
            let draw = Chance::for_seed(seed, "working countryside").about(&s.id.to_bytes());
            let urban = (d.kernel.area(&s.envelope)? / std::f64::consts::PI).sqrt();
            let count = (2. + 7. * c.extent).ceil() as usize;
            for i in 0..count {
                let id = child(s.id, &format!("working tract {i}"));
                if known.contains(&id) {
                    continue;
                }
                let key = [i as f64, 0.];
                let angle = TAU * (i as f64 + draw.unit(key) * 0.65) / count as f64;
                let r = urban * (1.3 + draw.unit([i as f64, 1.]))
                    + s.reach_m.min(d.reach() * 0.14) * 0.1;
                let center = offset(s.center, angle, r);
                if !d.habitable(center)? {
                    continue;
                }
                let ground = (d.inputs.sample)(center)?;
                if ground.hazard > 0.75 {
                    continue;
                }
                let near_water = d.water_distance(center)? < r * 0.8;
                let kind = working_use(ground, c, near_water, draw.unit([i as f64, 2.]));
                let length = r * (0.35 + 0.6 * c.extent);
                let sketch = crate::continents::lobe(
                    center,
                    [length, length * (0.36 + 0.32 * (1. - c.enclosure))],
                    angle + 1.,
                    draw.nth(i as i32).seed() as u32 as u64,
                    0.22,
                );
                let Some(geometry) = d.workable(&sketch)? else {
                    continue;
                };
                let Some(geometry) = available_area(d, geometry, &occupied, &exclude)? else {
                    continue;
                };
                let access = xy(d.kernel.nearest_points(&s.envelope, &geometry)?[1]);
                occupied.push(d.kernel.bounds(&geometry)?);
                exclude.push(geometry.clone());
                tracts.push(Tract {
                    id,
                    settlement: s.id,
                    geometry,
                    use_kind: kind,
                    intensity: c.intensity * (0.35 + 0.65 * ground.fertility),
                    access,
                });
            }
        }
        let clearings = Self::capture_clearings(d, parent, &tracts)?;
        Ok(Self { tracts, clearings })
    }
    fn capture_clearings(
        d: &Domain<'_>,
        parent: Option<&Self>,
        tracts: &[Tract],
    ) -> Result<Vec<crate::ecology::CoverChange>, String> {
        let kept: BTreeMap<_, _> = tracts.iter().map(|t| (t.id, &t.geometry)).collect();
        let mut clearings = vec![];
        for change in parent.into_iter().flat_map(|p| &p.clearings) {
            if let Some(tract) = kept.get(&change.cause) {
                if let Some(g) = d.clip_area(&change.footprint)? {
                    if let Some(footprint) = d
                        .kernel
                        .overlay(&g, tract, Overlay::Intersection)?
                        .and_then(polygon)
                    {
                        clearings.push(crate::ecology::CoverChange {
                            footprint,
                            ..change.clone()
                        });
                    }
                }
            }
        }
        Ok(clearings)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Trade {
    Grain,
    Livestock,
    Timber,
    Ore,
    Fish,
    Hunting,
    Peat,
    Water,
    Transport,
    Craft,
    Service,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Livelihood {
    pub settlement: Id,
    pub center: Point,
    pub trade: Trade,
    pub secondary: Trade,
    pub prosperity: f64,
    pub practices: Vec<(OpportunityKind, Id)>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Exchange {
    pub id: Id,
    pub from: Id,
    pub to: Id,
    pub cargo: Trade,
    pub demand: f64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Economy {
    pub livelihoods: Vec<Livelihood>,
    pub exchanges: Vec<Exchange>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EconomyControls {
    pub specialization: f64,
    pub exchange_reach: f64,
    pub prosperity: f64,
    pub inequality: f64,
    pub magical_craft: f64,
    pub roles: BTreeMap<Id, Trade>,
    pub partners: Vec<(Id, Id)>,
}
impl Default for EconomyControls {
    fn default() -> Self {
        Self {
            specialization: 0.64,
            exchange_reach: 0.6,
            prosperity: 0.5,
            inequality: 0.45,
            magical_craft: 0.6,
            roles: Default::default(),
            partners: vec![],
        }
    }
}
impl Economy {
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.livelihoods.iter().map(|s|feature(child(s.settlement,"livelihood"),"economy","specialization",point(s.center),
            json!({"settlement":s.settlement,"trade":s.trade,"secondary":s.secondary,"prosperity":s.prosperity,"practices":s.practices,"exchange":self.exchanges.iter().filter(|e|e.from==s.settlement||e.to==s.settlement).collect::<Vec<_>>()}))).collect()
    }
    pub fn generate(
        d: &Domain<'_>,
        up: &Upstream<'_>,
        seed: u64,
        c: &EconomyControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        let (s, land) = (up.get::<Settlements>()?, up.get::<WorkingLand>()?);
        shares(&[
            c.specialization,
            c.exchange_reach,
            c.prosperity,
            c.inequality,
            c.magical_craft,
        ])?;
        let mut markets = Vec::new();
        for site in &s.centers {
            if !d
                .kernel
                .relation(&d.outline, &site.envelope, Predicate::Intersects)?
            {
                continue;
            }
            markets.push(livelihood(d, site, land, seed, c, parent)?);
        }
        let here: BTreeSet<_> = markets.iter().map(|r| r.settlement).collect();
        let mut exchanges: Vec<_> = parent
            .into_iter()
            .flat_map(|p| &p.exchanges)
            .filter(|e| here.contains(&e.from) || here.contains(&e.to))
            .cloned()
            .collect();
        for (i, source) in markets.iter().enumerate() {
            let reach = s
                .centers
                .iter()
                .find(|s| s.id == source.settlement)
                .map_or(d.reach(), |s| s.reach_m)
                * (1. + 8. * c.exchange_reach);
            let mut best = None;
            for (j, target) in markets.iter().enumerate() {
                if i == j || source.trade == target.trade {
                    continue;
                }
                let distance = dist(source.center, target.center);
                if distance > reach {
                    continue;
                }
                let score = (0.25 + target.prosperity) / (1. + distance / reach * 5.);
                if best.is_none_or(|(_, v)| score > v) {
                    best = Some((j, score));
                }
            }
            if let Some((j, weight)) = best {
                add_exchange(&mut exchanges, source, &markets[j], weight);
            }
        }
        for (from, to) in &c.partners {
            let source = markets
                .iter()
                .find(|m| m.settlement == *from)
                .ok_or("Unknown required supplier")?;
            let target = markets
                .iter()
                .find(|m| m.settlement == *to)
                .ok_or("Unknown required trading partner")?;
            if from == to {
                return Err("A trading partner must be a different settlement".into());
            }
            add_exchange(&mut exchanges, source, target, 1.);
        }
        Ok(Self {
            livelihoods: markets,
            exchanges,
        })
    }
}
fn add_exchange(
    exchanges: &mut Vec<Exchange>,
    source: &Livelihood,
    target: &Livelihood,
    weight: f64,
) {
    let id = Id::v5(
        child(source.settlement, "trade"),
        &target.settlement.to_bytes(),
    );
    if !exchanges.iter().any(|e| e.id == id) {
        exchanges.push(Exchange {
            id,
            from: source.settlement,
            to: target.settlement,
            cargo: source.trade,
            demand: weight,
        });
    }
}
fn working_use(ground: Ground, c: &LandUseControls, near_water: bool, orchard: f64) -> LandUse {
    let arable = ground.fertility * (1. - c.pastoral * 0.85);

    if ground.woodland > 0.65 && arable < 0.45 {
        LandUse::ManagedWood
    } else if near_water && arable > 0.4 {
        LandUse::Irrigated
    } else if arable > 0.52 {
        if orchard < 0.2 {
            LandUse::Orchard
        } else {
            LandUse::Arable
        }
    } else if c.enclosure < 0.25 {
        LandUse::Common
    } else {
        LandUse::Pasture
    }
}
fn available_area(
    d: &Domain<'_>,
    mut geometry: Geometry,
    occupied: &atlas_map::spatial::BoundsIndex,
    exclude: &[Geometry],
) -> Result<Option<Geometry>, String> {
    let mut available = true;
    for j in occupied.query(d.kernel.bounds(&geometry)?) {
        if let Some(piece) = d
            .kernel
            .overlay(&geometry, &exclude[j], Overlay::Difference)?
            .and_then(polygon)
        {
            geometry = piece
        } else {
            available = false;
            break;
        }
    }
    if !available || d.kernel.area(&geometry)? < 10. {
        return Ok(None);
    }
    Ok(Some(geometry))
}
fn livelihood(
    d: &Domain<'_>,
    site: &Settlement,
    land: &WorkingLand,
    seed: u64,
    c: &EconomyControls,
    parent: Option<&Economy>,
) -> Result<Livelihood, String> {
    let draw = Chance::for_seed(seed, "regional specialization").about(&site.id.to_bytes());
    let mut offers = BTreeMap::from([
        (Trade::Service, 0.2),
        (Trade::Craft, site.development * 0.6),
    ]);
    let signature = match site.role {
        SettlementRole::Farming => Trade::Grain,
        SettlementRole::Mining => Trade::Ore,
        SettlementRole::Fishing => Trade::Fish,
        SettlementRole::Port | SettlementRole::Crossing => Trade::Transport,
        SettlementRole::Market => Trade::Service,
        SettlementRole::Sanctuary => Trade::Craft,
        SettlementRole::Pass => Trade::Transport,
    };
    offers.insert(signature, 0.7);
    for t in land.tracts.iter().filter(|t| t.settlement == site.id) {
        let trade = match t.use_kind {
            LandUse::Pasture | LandUse::Common => Trade::Livestock,
            LandUse::ManagedWood => Trade::Timber,
            _ => Trade::Grain,
        };
        *offers.entry(trade).or_default() += t.intensity * 0.35;
    }
    let mut practices = Vec::new();
    for (o, distance) in d.near(site.center, site.reach_m)? {
        let weight = o.strength / (1. + 4. * distance / site.reach_m);
        let trade = match o.kind {
            OpportunityKind::Mineral => Trade::Ore,
            OpportunityKind::Fertile => Trade::Grain,
            OpportunityKind::Timber => Trade::Timber,
            OpportunityKind::Fish => Trade::Fish,
            OpportunityKind::Game => Trade::Hunting,
            OpportunityKind::Peat => Trade::Peat,
            OpportunityKind::Spring => Trade::Water,
            OpportunityKind::Hazard => continue,
            _ => {
                if weight * c.magical_craft > 0.10 {
                    practices.push((o.kind, o.id));
                }
                Trade::Craft
            }
        };
        *offers.entry(trade).or_default() += weight;
    }
    let trades: Vec<_> = offers.keys().copied().collect();
    let scores = offers
        .values()
        .enumerate()
        .map(|(i, v)| {
            v * (0.6 + c.specialization) + draw.unit([i as f64, 1.]) * (1. - c.specialization)
        })
        .collect::<Vec<_>>();
    let order = ordered(&scores, atlas_hpc::Direction::Descending)?;
    let inherited = parent.and_then(|p| p.livelihoods.iter().find(|r| r.settlement == site.id));
    let trade = c
        .roles
        .get(&site.id)
        .copied()
        .or(inherited.map(|r| r.trade))
        .unwrap_or(trades[order[0]]);
    let secondary = order
        .iter()
        .map(|i| trades[*i])
        .find(|t| *t != trade)
        .unwrap_or(Trade::Service);
    let prosperity = (c.prosperity
        + 0.25 * (site.development - 0.5)
        + c.inequality * (draw.unit([0., 7.]) - 0.5))
        .clamp(0., 1.);
    Ok(Livelihood {
        settlement: site.id,
        center: site.center,
        trade,
        secondary,
        prosperity,
        practices,
    })
}
fn capture_tracts(
    d: &Domain<'_>,
    c: &LandUseControls,
    parent: Option<&WorkingLand>,
    known: &mut BTreeSet<Id>,
    tracts: &mut Vec<Tract>,
) -> Result<(), String> {
    for t in c
        .pins
        .iter()
        .chain(parent.into_iter().flat_map(|p| &p.tracts))
    {
        if !known.insert(t.id) {
            continue;
        }
        if let Some(geometry) = d.clip_area(&t.geometry)? {
            tracts.push(Tract {
                geometry,
                ..t.clone()
            });
        }
    }
    Ok(())
}
