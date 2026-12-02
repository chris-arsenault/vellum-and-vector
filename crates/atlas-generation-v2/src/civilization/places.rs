use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaceKind {
    Harbor,
    Quarry,
    Sanctuary,
    Waystation,
    MarketHall,
    FerryLanding,
    Observatory,
    BurialGround,
    Dam,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Place {
    pub id: Id,
    pub kind: PlaceKind,
    pub center: Point,
    pub geometry: Geometry,
    pub sponsor: Id,
    pub settlement: Id,
    pub purpose: String,
    pub evidence: Vec<Id>,
    pub access: Option<Id>,
    pub condition: f64,
    pub name: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RegionalPlaces {
    pub sites: Vec<Place>,
    #[serde(default)]
    pub dams: Vec<DamWork>,
    #[serde(default)]
    pub earthworks: Vec<crate::hydrology::Amendment>,
    #[serde(default)]
    pub mass_burials: Vec<MassBurial>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlaceRequest {
    pub settlement: Id,
    pub kind: PlaceKind,
    pub name: String,
    pub near: Option<Point>,
    pub within_m: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PlaceControls {
    pub density: f64,
    pub rarity: f64,
    pub scale: f64,
    pub condition: f64,
    pub requests: Vec<PlaceRequest>,
    pub pins: Vec<Place>,
    pub works: WorksControls,
    pub mass_burials: Vec<MassBurial>,
}
impl Default for PlaceControls {
    fn default() -> Self {
        Self {
            density: 0.5,
            rarity: 0.65,
            scale: 0.4,
            condition: 0.7,
            requests: vec![],
            pins: vec![],
            works: WorksControls::default(),
            mass_burials: vec![],
        }
    }
}
impl RegionalPlaces {
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.sites.iter().map(|p|feature(p.id,"landmarks",match p.kind{PlaceKind::Harbor=>"harbor",PlaceKind::Quarry=>"quarry",PlaceKind::Sanctuary=>"sanctuary",PlaceKind::Waystation=>"waystation",PlaceKind::MarketHall=>"market-hall",PlaceKind::FerryLanding=>"ferry-landing",PlaceKind::Observatory=>"observatory",PlaceKind::BurialGround=>"burial-ground",PlaceKind::Dam=>"dam"},p.geometry.clone(),json!({"settlement":p.settlement,"sponsor":p.sponsor,"purpose":p.purpose,"access":p.access,"evidence":p.evidence,"condition":p.condition,"name":p.name}))).collect()
    }
    pub fn generate(
        d: &Domain<'_>,
        up: &Upstream<'_>,
        seed: u64,
        c: &PlaceControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        let (s, e, cultures, realms, ways) = (
            up.get::<Settlements>()?,
            up.get::<Economy>()?,
            up.get::<Cultures>()?,
            up.get::<Realms>()?,
            up.get::<RegionalWays>()?,
        );
        shares(&[c.density, c.rarity, c.scale, c.condition])?;
        let mut sites = Vec::new();
        let mut seen = BTreeSet::new();
        for site in c
            .pins
            .iter()
            .chain(parent.into_iter().flat_map(|p| &p.sites))
        {
            if !seen.insert(site.id) {
                continue;
            }
            if let Some(geometry) = d.capture(&site.geometry)? {
                sites.push(Place {
                    geometry,
                    center: d.point_in_chart(site.center),
                    ..site.clone()
                });
            }
        }
        for request in &c.requests {
            if !s.centers.iter().any(|s| s.id == request.settlement) {
                return Err("A regional work needs an existing sponsoring settlement".into());
            }
        }
        for town in &s.centers {
            let draw = Chance::for_seed(seed, "regional places").about(&town.id.to_bytes());
            let market = e.livelihoods.iter().find(|m| m.settlement == town.id);
            let faith = cultures
                .communities
                .iter()
                .find(|m| m.settlement == town.id && m.affiliation == Affiliation::Faith)
                .and_then(|m| m.members.first())
                .map(|m| m.0);
            let realm = realms
                .polities
                .iter()
                .find(|p| p.controlled.contains(&town.id));
            let road = ways
                .segments
                .iter()
                .filter(|w| w.from == town.id || w.to == town.id)
                .max_by(|a, b| a.use_weight.total_cmp(&b.use_weight));
            let choices = candidates(d, town, (market, e), faith, road)?;
            let site = SiteContext {
                d,
                town,
                faith,
                realm,
                road,
                draw,
            };
            site.realize(&choices, c, &mut seen, &mut sites, seed)?;
        }
        let mut result = Self {
            sites,
            ..Self::default()
        };
        if let Some(parent) = parent {
            result.inherit_works(d, parent)?;
        }
        result.bind_burials(d, s, &c.mass_burials)?;
        Ok(result)
    }
}
type SiteChoice = (PlaceKind, Point, Option<Id>, &'static str);
fn candidates(
    d: &Domain<'_>,
    town: &Settlement,
    (market, e): (Option<&Livelihood>, &Economy),
    faith: Option<Id>,
    road: Option<&Way>,
) -> Result<Vec<SiteChoice>, String> {
    let near = d.near(town.center, town.reach_m * 0.45)?;
    let mut choices = Vec::new();
    travel_sites(d, town, road, &mut choices);
    if market.is_some_and(|m| matches!(m.trade, Trade::Service | Trade::Transport | Trade::Craft))
        && e.exchanges
            .iter()
            .any(|x| x.from == town.id || x.to == town.id)
    {
        choices.push((
            PlaceKind::MarketHall,
            town.center,
            Some(town.id),
            "exchange and storage",
        ));
    }
    for (o, _) in &near {
        let kind = match o.kind {
            OpportunityKind::Mineral => PlaceKind::Quarry,
            OpportunityKind::Hallowed | OpportunityKind::Greenwood => PlaceKind::Sanctuary,
            OpportunityKind::Aurora | OpportunityKind::Pressure => PlaceKind::Observatory,
            _ => continue,
        };
        let p = xy(d.kernel.nearest_points(&point(town.center), &o.geometry)?[1]);
        choices.push((
            kind,
            p,
            Some(o.id),
            match kind {
                PlaceKind::Quarry => "extraction face and loading ground",
                PlaceKind::Sanctuary => "protected observance ground",
                _ => "observation of a sustained magical phenomenon",
            },
        ));
    }
    if let Some(faith) = faith {
        let boundary = d
            .kernel
            .boundary(&town.envelope)?
            .ok_or("Settlement has no envelope boundary")?;
        let edge = xy(d.kernel.nearest_points(&point(town.center), &boundary)?[1]);
        if d.habitable(edge)? {
            choices.push((
                PlaceKind::BurialGround,
                edge,
                Some(faith),
                "community burial ground",
            ));
        }
        choices.push((
            PlaceKind::Sanctuary,
            town.center,
            Some(faith),
            "pilgrimage and assembly",
        ));
    }
    Ok(choices)
}
struct SiteContext<'a, 'b> {
    d: &'a Domain<'b>,
    town: &'a Settlement,
    faith: Option<Id>,
    realm: Option<&'a Polity>,
    road: Option<&'a Way>,
    draw: Chance,
}
impl SiteContext<'_, '_> {
    fn realize(
        &self,
        choices: &[SiteChoice],
        c: &PlaceControls,
        seen: &mut BTreeSet<Id>,
        sites: &mut Vec<Place>,
        seed: u64,
    ) -> Result<(), String> {
        let Self {
            d,
            town,
            faith,
            realm,
            road,
            draw,
        } = *self;
        let mut required = c
            .requests
            .iter()
            .filter(|r| r.settlement == town.id)
            .collect::<Vec<_>>();
        let mut scores: Vec<_> = choices
            .iter()
            .enumerate()
            .map(|(i, _)| draw.unit([i as f64, 1.]))
            .collect();
        for (i, (kind, p, _, _)) in choices.iter().enumerate() {
            if required
                .iter()
                .any(|r| r.kind == *kind && r.near.is_none_or(|q| dist(q, *p) <= r.within_m))
            {
                scores[i] += 2.;
            }
        }
        let mut made = 0;
        for i in ordered(&scores, atlas_hpc::Direction::Descending)? {
            let (kind, p, evidence, purpose) = choices[i];
            let request = required
                .iter()
                .position(|r| r.kind == kind && r.near.is_none_or(|q| dist(q, p) <= r.within_m));
            let id = child(town.id, &format!("place {kind:?} {evidence:?}"));
            if seen.contains(&id) {
                if let Some(n) = request {
                    required.remove(n);
                }
                continue;
            }
            if request.is_none()
                && (c.density == 0.
                    || made > (c.density * 2.) as usize
                    || scores[i] < 1. - c.density * (1. - c.rarity * 0.4))
            {
                continue;
            }
            let extent = (7. + c.scale * (18. + town.development * 170.)).min(town.reach_m * 0.2);
            let shape = crate::continents::lobe(
                p,
                [extent, extent * 0.55],
                draw.unit([i as f64, 5.]) * std::f64::consts::TAU,
                seed,
                0.16,
            );
            let Some(geometry) = d.clip_area(&shape)? else {
                continue;
            };
            let sponsor = if matches!(kind, PlaceKind::Sanctuary | PlaceKind::BurialGround) {
                faith.unwrap_or(town.id)
            } else {
                realm.map_or(town.id, |r| r.id)
            };
            let name = request.map(|n| required.remove(n).name.clone());
            sites.push(Place {
                id,
                kind,
                center: p,
                geometry,
                sponsor,
                settlement: town.id,
                name,
                purpose: purpose.into(),
                evidence: evidence.into_iter().collect(),
                access: road.map(|w| w.id),
                condition: (c.condition + 0.25 * (draw.unit([i as f64, 8.]) - 0.5)).clamp(0., 1.),
            });
            seen.insert(id);
            made += 1;
        }
        if let Some(r) = required.first() {
            return Err(format!(
                "{} has no eligible site, medium or approach at this settlement",
                r.name
            ));
        }
        Ok(())
    }
}
fn travel_sites(
    d: &Domain<'_>,
    town: &Settlement,
    road: Option<&Way>,
    choices: &mut Vec<SiteChoice>,
) {
    if let Some(r) = road {
        choices.push((
            PlaceKind::Waystation,
            town.center,
            Some(r.id),
            "travellers' shelter",
        ));
        if let Some(x) = r.crossings.iter().find(|x| x.ferry) {
            choices.push((
                PlaceKind::FerryLanding,
                x.point,
                Some(x.water),
                "ferry landing and waiting ground",
            ));
        }
    }
    if town.role == SettlementRole::Port {
        for r in d.inputs.rivers {
            if let Some(p) = r
                .outlet
                .filter(|p| dist(*p, town.center) < town.reach_m * 0.25)
            {
                choices.push((
                    PlaceKind::Harbor,
                    p,
                    Some(r.id),
                    "sheltered mouth and landing",
                ));
                break;
            }
        }
    }
}
