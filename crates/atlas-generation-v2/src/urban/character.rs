use super::*;
use crate::{
    civilization::{
        chronicle::EventKind, Governance, Livelihood, OpportunityKind, PlaceKind, SettlementRole,
        Trade,
    },
    crafts::Craft,
    ecology::RangeKind,
};
use atlas_catalogue::Closed;
use atlas_materials::CRAFTS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum EconomicRole {
    #[serde(rename = "economic.market-exchange")]
    Market,
    #[serde(rename = "economic.craft-workshops")]
    Workshops,
    #[serde(rename = "economic.freight-hub")]
    Freight,
    #[serde(rename = "economic.food-provision")]
    Provision,
    #[serde(rename = "economic.household-services")]
    Households,
    #[serde(rename = "economic.learned-services")]
    Learned,
}
impl EconomicRole {
    pub const ALL: [Self; 6] = [
        Self::Market,
        Self::Workshops,
        Self::Freight,
        Self::Provision,
        Self::Households,
        Self::Learned,
    ];
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SocialCharacter {
    #[serde(rename = "social.crowded-tenements")]
    Tenements,
    #[serde(rename = "social.patrician-estates")]
    Estates,
    #[serde(rename = "social.guild-commons")]
    Guild,
    #[serde(rename = "social.newcomer-quarter")]
    Newcomers,
    #[serde(rename = "social.free-commons")]
    FreeCommons,
}
impl SocialCharacter {
    pub const ALL: [Self; 5] = [
        Self::Tenements,
        Self::Estates,
        Self::Guild,
        Self::Newcomers,
        Self::FreeCommons,
    ];
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DistrictTrait {
    #[serde(rename = "trait.ordinary")]
    Ordinary,
    #[serde(rename = "trait.veil-discontinuity")]
    Veil,
    #[serde(rename = "trait.greenwood-encroachment")]
    Greenwood,
    #[serde(rename = "trait.salt-ossuary")]
    Ossuary,
    #[serde(rename = "trait.fire-hearthworks")]
    FireHearth,
    #[serde(rename = "trait.aurora-sanctum")]
    AuroraSpire,
    #[serde(rename = "trait.pressure-wharf")]
    PressureVault,
    #[serde(rename = "trait.hallowed-precinct")]
    HallowedGround,
    #[serde(rename = "trait.flood-exposure")]
    Flood,
    #[serde(rename = "trait.reliable-spring")]
    Spring,
    #[serde(rename = "trait.ancient-ruins")]
    Ruins,
    #[serde(rename = "trait.outgrown-wall")]
    OldWall,
    #[serde(rename = "trait.notable-resident")]
    Resident,
    #[serde(rename = "trait.creature-rookery")]
    Rookery,
}
impl DistrictTrait {
    pub const ALL: [Self; 14] = [
        Self::Ordinary,
        Self::Veil,
        Self::Greenwood,
        Self::Ossuary,
        Self::FireHearth,
        Self::AuroraSpire,
        Self::PressureVault,
        Self::HallowedGround,
        Self::Flood,
        Self::Spring,
        Self::Ruins,
        Self::OldWall,
        Self::Resident,
        Self::Rookery,
    ];
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TraitEvidence {
    pub kind: DistrictTrait,
    pub source: Id,
    pub geometry: Geometry,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SupportedTrait {
    pub kind: DistrictTrait,
    pub source: Option<Id>,
}

/// Optional city-wide magical craft practised by the city's institutions and workshops.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CityCraft {
    pub craft: Craft,
    pub strength: f64,
    pub source: Option<Id>,
    pub cause: String,
}

/// City-wide civic charter: orthogonal governance order, spatial posture, and optional craft.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CityCharter {
    pub settlement: Id,
    pub civic_order: CivicOrder,
    pub posture: OrderPosture,
    pub practised_craft: Option<CityCraft>,
    pub causes: Vec<String>,
}

/// Resolved district character before demand composition.
pub(super) struct DistrictCharacter {
    pub role: EconomicRole,
    pub social: SocialCharacter,
    pub traits: Vec<SupportedTrait>,
    pub causes: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Demand {
    pub housing: f64,
    pub work: f64,
    pub trade: f64,
    pub civic: f64,
    pub green: f64,
    pub access: f64,
    pub density: f64,
    pub permeability: f64,
}
impl Demand {
    pub(super) fn ground_use(&self) -> &'static str {
        [
            (self.housing, "Crowded housing"),
            (self.work, "Working ground"),
            (self.trade, "Trade frontage"),
            (self.civic, "Civic precinct"),
            (self.green, "Common ground"),
        ]
        .into_iter()
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap()
        .1
    }
    /// Strengths at the actual site. Higher grades and flooding disfavor building,
    /// accessible frontage supports business and open land can support a common.
    pub fn at_site(self, frontage: f64, built: f64, wet: f64, grade: f64) -> Self {
        let dry = (1. - wet.clamp(0., 1.)) / (1. + 3. * grade.abs());
        let access = 0.2 + 0.8 * frontage.clamp(0., 1.);
        Self {
            housing: self.housing * dry * (0.4 + 0.6 * built),
            work: self.work * dry * access,
            trade: self.trade * access,
            civic: self.civic * (0.4 + 0.6 * access) * dry,
            green: self.green * (1. - 0.7 * built) / (1. + grade.abs()),
            ..self
        }
    }
    fn apply(&mut self, delta: DemandDelta) {
        self.housing += delta.housing;
        self.work += delta.work;
        self.trade += delta.trade;
        self.civic += delta.civic;
        self.green += delta.green;
        self.access += delta.access;
        self.density += delta.density;
        self.permeability += delta.permeability;
    }
    pub(crate) fn compose(
        role: EconomicRole,
        social: SocialCharacter,
        traits: &[SupportedTrait],
        charter: &CityCharter,
        ground: UrbanGround,
        (density, use_mix): (f64, f64),
    ) -> Self {
        // European mixed-use baseline: commercial, workshop, and residential uses intermix
        // by default while role, social character, traits, civic posture, and local
        // climate/ecology tilt the balance.
        let effective_mix = (0.65 * use_mix + 0.35 * charter.posture.use_mixing).clamp(0., 1.);
        let cold_harsh = ((5.0 - ground.mean_temp_c) / 18.0).clamp(0.0, 1.0);
        let arid_harsh = ((ground.aridity - 0.55) / 0.45).clamp(0.0, 1.0);
        let climate_compact = cold_harsh.max(arid_harsh);
        let mut d = Self {
            housing: 0.25 + 0.25 * effective_mix,
            work: 0.10 * effective_mix,
            trade: 0.10 * effective_mix,
            civic: 0.08,
            green: 0.10,
            access: 0.35,
            density: density + 0.08 * climate_compact - 0.12 * ground.wetness,
            permeability: 0.55,
        };
        d.apply(role.item().delta);
        d.apply(social.item().delta);
        for t in traits {
            d.apply(t.kind.item().delta);
        }
        if charter.practised_craft.is_some() {
            d.civic += 0.06;
            d.work += 0.04;
        }
        // Climate & ecology shape green-space appetite: arid/frozen cities stay compact while
        // fertile, wooded, or damp lowlands carry stronger green/garden demand.
        let green_climate = (1.0 - 0.55 * arid_harsh - 0.35 * cold_harsh).clamp(0.25, 1.15);
        d.green = (d.green * green_climate
            + 0.10 * ground.woodland
            + 0.08 * (ground.fertility - 0.45).max(0.0))
        .clamp(0.02, 1.0);
        d.density = d.density.clamp(0.08, 1.);
        d.permeability = d.permeability.clamp(0.05, 1.);
        d
    }
}

pub(super) fn opportunity_craft(kind: OpportunityKind) -> Option<Craft> {
    match kind {
        OpportunityKind::Fire => Some(Craft::Fire),
        OpportunityKind::Aurora => Some(Craft::Aurora),
        OpportunityKind::Pressure => Some(Craft::Pressure),
        OpportunityKind::Salt => Some(Craft::Salt),
        OpportunityKind::Greenwood => Some(Craft::Greenwood),
        OpportunityKind::Veil => Some(Craft::Veil),
        OpportunityKind::Hallowed => Some(Craft::Hallowed),
        _ => None,
    }
}

/// Derive a settlement's orthogonal [`CityCharter`] from upstream `Cultures`, `Economy`,
/// `Settlement`, and local magical opportunities.
pub(crate) fn charter(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    body_radius_m: f64,
    c: &ProgramControls,
    seed: u64,
) -> Result<CityCharter, String> {
    let livelihood = input
        .economy
        .livelihoods
        .iter()
        .find(|e| e.settlement == s.id);
    let mut causes = Vec::new();
    let civic_order = choose_civic_order(input, s, livelihood, c, seed, &mut causes);
    let posture = civic_order.item().posture;
    let practised_craft =
        choose_practised_craft(input, s, livelihood, body_radius_m, c, seed, &mut causes)?;
    Ok(CityCharter {
        settlement: s.id,
        civic_order,
        posture,
        practised_craft,
        causes,
    })
}

fn choose_civic_order(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    livelihood: Option<&Livelihood>,
    c: &ProgramControls,
    seed: u64,
    causes: &mut Vec<String>,
) -> CivicOrder {
    if let Some(locked) = c.civic_order {
        causes.push(format!("authored civic order {}", locked.item().entry.name));
        return locked;
    }
    let mut gov_shares: BTreeMap<Governance, f64> = BTreeMap::new();
    for (folk_id, share) in &s.community.peoples {
        if let Some(folk) = input.cultures.folk.iter().find(|f| f.id == *folk_id) {
            *gov_shares.entry(folk.ways.governance).or_default() += *share;
        }
    }
    let marks: Vec<ChronicleMark> = s
        .chronicle
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::RealmSeat { .. } => Some(ChronicleMark::RealmSeat),
            EventKind::SacredFounded { .. } => Some(ChronicleMark::SacredFounded),
            EventKind::Conquered { .. } => Some(ChronicleMark::Conquered),
            EventKind::Blended { .. } => Some(ChronicleMark::Blended),
            _ => None,
        })
        .collect();
    let ground = CivicGround {
        governance: &gov_shares,
        role: s.role,
        functions: &s.functions,
        marks: &marks,
        prosperity: livelihood.map_or(s.development, |e| e.prosperity),
    };
    let order_draw = Chance::for_seed(seed, "city civic order").about(&s.id.to_bytes());
    let chosen = order_draw
        .item(&CIVIC_ORDERS, [1., 0.], &ground)
        .expect("every civic order weighs above zero")
        .entry
        .key;
    let order = chosen.item().entry.name;
    if let Some((top_gov, share)) = gov_shares
        .iter()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .filter(|(_, share)| **share > 0.1)
    {
        causes.push(format!(
            "{order} from {:.0}% {} tradition",
            share * 100.,
            top_gov.item().entry.name,
        ));
    } else {
        causes.push(format!("{order} from {:?} settlement standing", s.role));
    }
    chosen
}

#[expect(
    clippy::too_many_arguments,
    reason = "City craft selection weighs economy practices, folk craft traditions, and nearby magical media"
)]
fn choose_practised_craft(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    livelihood: Option<&Livelihood>,
    body_radius_m: f64,
    c: &ProgramControls,
    seed: u64,
    causes: &mut Vec<String>,
) -> Result<Option<CityCraft>, String> {
    if let Some(locked) = c.practised_craft {
        let craft = CityCraft {
            craft: locked,
            strength: 1.,
            source: None,
            cause: format!("authored {} craft", locked.item().entry.name),
        };
        causes.push(craft.cause.clone());
        return Ok(Some(craft));
    }
    let craft_reach = (body_radius_m * 2.0).max(2_500.);
    let mut open = Vec::new();
    for craft in Craft::ALL {
        if let Some(scored) = score_city_craft(input, s, livelihood, craft, craft_reach)? {
            open.push(scored);
        }
    }
    let craft_draw = Chance::for_seed(seed, "city practised craft").about(&s.id.to_bytes());
    let picked = draw_practised_craft(&OpenCrafts(open), craft_draw);
    if let Some(ref cc) = picked {
        causes.push(cc.cause.clone());
    }
    Ok(picked)
}

/// The craft a city practises among those open to it; it may still practise none,
/// weighed at [`NONE_CRAFT_WEIGHT`] beside them.
pub(super) fn draw_practised_craft(open: &OpenCrafts, draw: Chance) -> Option<CityCraft> {
    let total = open.total();
    if total <= 0. || draw.unit([2., 1.]) * (total + NONE_CRAFT_WEIGHT) < NONE_CRAFT_WEIGHT {
        return None;
    }
    draw.item(&CRAFTS, [2., 0.], open)
        .and_then(|c| open.practice(c.entry.key))
}

fn score_city_craft(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    livelihood: Option<&Livelihood>,
    craft: Craft,
    craft_reach: f64,
) -> Result<Option<(CityCraft, f64)>, String> {
    let econ_source = livelihood.and_then(|e| {
        e.practices
            .iter()
            .find(|(ok, _)| opportunity_craft(*ok) == Some(craft))
            .map(|(_, id)| *id)
    });
    let folk_depth: f64 = s
        .community
        .peoples
        .iter()
        .filter_map(|(folk_id, share)| {
            input
                .cultures
                .folk
                .iter()
                .find(|f| f.id == *folk_id)
                .map(|folk| *share * folk.ways.practises(craft))
        })
        .sum();
    let mut local_best = 0_f64;
    let mut local_source = None;
    for opp in input.opportunities {
        if opportunity_craft(opp.kind) != Some(craft) || opp.strength <= 0. {
            continue;
        }
        let d = input.kernel.distance(&point(s.center), &opp.geometry)?;
        if d < craft_reach {
            let s_here = opp.strength * (1. - d / craft_reach);
            if s_here > local_best {
                local_best = s_here;
                local_source = Some(opp.id);
            }
        }
    }
    let total = if econ_source.is_some() { 1.8 } else { 0. } + 1.4 * folk_depth + 1.5 * local_best;
    if total <= 0.15 {
        return Ok(None);
    }
    let mut parts = Vec::new();
    if econ_source.is_some() {
        parts.push("active craft economy");
    }
    if folk_depth > 0.1 {
        parts.push("cultural craft tradition");
    }
    if local_best > 0.05 {
        parts.push("local magical medium");
    }
    Ok(Some((
        CityCraft {
            craft,
            strength: (total / 3.0).clamp(0.2, 1.0),
            source: econ_source.or(local_source),
            cause: format!("{} from {}", craft.item().entry.name, parts.join(" & ")),
        },
        total,
    )))
}

#[expect(
    clippy::too_many_arguments,
    reason = "District character reads upstream settlement/economy/wildlife evidence, city charter, physical catchment, controls, prior districts, and seeded chance"
)]
pub(super) fn character(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    p: Point,
    charter: &CityCharter,
    reach: f64,
    c: &ProgramControls,
    previous: &[DistrictProgram],
    draw: Chance,
) -> Result<DistrictCharacter, String> {
    let livelihood = input
        .economy
        .livelihoods
        .iter()
        .find(|e| e.settlement == s.id);
    let trade = livelihood.map(|e| e.trade);
    let mut arrivals = 0_f64;
    for way in &input.ways.segments {
        let d = input.kernel.distance(&point(p), &way.geometry)?;
        arrivals = arrivals.max(1. / (1. + (d / reach).powi(2)));
    }
    let contact = 1.
        - s.community
            .peoples
            .iter()
            .map(|(_, share)| *share)
            .fold(0., f64::max);
    let g = (input.ground)(p)?;
    let wind_speed = g.wind[0].hypot(g.wind[1]);
    // Signed alignment along prevailing wind relative to settlement core: +1 downwind, -1 upwind.
    let downwind = if wind_speed > 0.05 {
        let dx = p[0] - s.center[0];
        let dy = p[1] - s.center[1];
        let span = dx.hypot(dy).max(reach * 0.5).max(1.);
        ((dx * g.wind[0] + dy * g.wind[1]) / (span * wind_speed)).clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let ground = DistrictGround {
        ground: &g,
        arrivals,
        industrial: matches!(trade, Some(Trade::Craft | Trade::Ore | Trade::Timber)),
        food: matches!(trade, Some(Trade::Fish | Trade::Grain | Trade::Livestock)),
        downwind: downwind.max(0.0),
        upwind: (-downwind).max(0.0),
        wealth: livelihood.map_or(s.development, |e| e.prosperity),
        development: s.development,
        contact,
        port: matches!(s.role, SettlementRole::Port | SettlementRole::RiverPort),
        density: c.density,
        civic_order: charter.civic_order,
        wealth_spread: charter.posture.wealth_spread,
        previous,
        settlement: s.id,
        diversity: c.diversity,
    };
    // The role follows economy, transport and ground; the social character follows the
    // civic order and the ground. Both are drawn away from what earlier districts took.
    let role = draw
        .item(&ECONOMIC_ROLES, [1., 0.], &ground)
        .expect("every economic role weighs above zero")
        .entry
        .key;
    let social = draw
        .item(&SOCIAL_CHARACTERS, [2., 0.], &ground)
        .expect("every social character weighs above zero")
        .entry
        .key;

    let (traits, trait_causes) = traits(input, s, p, charter, reach, c, previous, draw)?;
    let mut causes = vec![
        format!("role {}", role.item().entry.name),
        format!(
            "character {} under {}",
            social.item().entry.name,
            charter.civic_order.item().entry.name
        ),
    ];
    causes.extend(trait_causes);
    Ok(DistrictCharacter {
        role,
        social,
        traits,
        causes,
    })
}

type TraitEvidenceItem = (DistrictTrait, Id, f64, String);

#[expect(
    clippy::too_many_arguments,
    reason = "Trait activation weighs local opportunities, water landforms, chronicle history, regional places, wildlife, charter craft, and author evidence"
)]
fn traits(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    p: Point,
    charter: &CityCharter,
    reach: f64,
    c: &ProgramControls,
    previous: &[DistrictProgram],
    draw: Chance,
) -> Result<(Vec<SupportedTrait>, Vec<String>), String> {
    let mut evidence: Vec<TraitEvidenceItem> = Vec::new();
    collect_opportunity_and_water_traits(input, p, charter, reach, c, &mut evidence)?;
    collect_place_traits(input, s, p, reach, &mut evidence)?;
    collect_chronicle_traits(s, p, reach, &mut evidence);
    collect_wildlife_traits(input, p, reach, &mut evidence)?;

    evidence.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.1.cmp(&b.1)));
    let penalty = |n: usize| 1. + n as f64 * (0.4 + 5. * c.diversity);
    let mut traits = Vec::new();
    let mut causes = Vec::new();
    for (kind, source, strength, why) in evidence {
        let n = previous
            .iter()
            .filter(|d| d.settlement == s.id && d.traits.iter().any(|t| t.kind == kind))
            .count();
        if kind != DistrictTrait::Ordinary
            && !traits.iter().any(|t: &SupportedTrait| t.kind == kind)
            && draw.about(&source.to_bytes()).unit(p)
                < strength * c.trait_prevalence / penalty(n).sqrt()
        {
            traits.push(SupportedTrait {
                kind,
                source: Some(source),
            });
            causes.push(format!("{} ({why})", kind.item().entry.name));
        }
    }
    if traits.is_empty() {
        traits.push(SupportedTrait {
            kind: DistrictTrait::Ordinary,
            source: None,
        });
    }
    Ok((traits, causes))
}

fn push_within(
    k: &dyn SpatialKernel,
    p: Point,
    reach: f64,
    item: (DistrictTrait, Id, &Geometry, f64, String),
    out: &mut Vec<TraitEvidenceItem>,
) -> Result<(), String> {
    let (kind, id, g, strength, why) = item;
    let d = k.distance(&point(p), g)?;
    if d < reach && strength > 0. {
        out.push((kind, id, strength * (1. - d / reach), why));
    }
    Ok(())
}

fn collect_opportunity_and_water_traits(
    input: &UrbanInputs<'_>,
    p: Point,
    charter: &CityCharter,
    reach: f64,
    c: &ProgramControls,
    out: &mut Vec<TraitEvidenceItem>,
) -> Result<(), String> {
    for e in input.opportunities {
        if let Some(craft) = opportunity_craft(e.kind) {
            let charter_boost = if charter
                .practised_craft
                .as_ref()
                .is_some_and(|cc| cc.craft == craft)
            {
                1.35
            } else {
                1.0
            };
            push_within(
                input.kernel,
                p,
                reach,
                (
                    DistrictTrait::of_craft(craft),
                    e.id,
                    &e.geometry,
                    e.strength * charter_boost,
                    format!("local {} medium", craft.item().entry.name),
                ),
                out,
            )?;
        } else if e.kind == OpportunityKind::Spring {
            push_within(
                input.kernel,
                p,
                reach,
                (
                    DistrictTrait::Spring,
                    e.id,
                    &e.geometry,
                    e.strength,
                    "reliable spring".into(),
                ),
                out,
            )?;
        }
    }
    for e in &c.trait_evidence {
        push_within(
            input.kernel,
            p,
            reach,
            (
                e.kind,
                e.source,
                &e.geometry,
                1.,
                "authored evidence".into(),
            ),
            out,
        )?;
    }
    for f in &input.water.landforms {
        let (kind, why) = match f.kind.as_str() {
            "floodplain" | "delta" => (DistrictTrait::Flood, "river floodplain"),
            "spring" => (DistrictTrait::Spring, "natural spring"),
            _ => continue,
        };
        push_within(
            input.kernel,
            p,
            reach,
            (kind, f.id, &f.geometry, 1., why.into()),
            out,
        )?;
    }
    Ok(())
}

fn collect_place_traits(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    p: Point,
    reach: f64,
    out: &mut Vec<TraitEvidenceItem>,
) -> Result<(), String> {
    let place_reach = reach * 1.5;
    for place in &input.places.sites {
        let d = input.kernel.distance(&point(p), &place.geometry)?;
        if d >= place_reach {
            continue;
        }
        let proximity = 1. - d / place_reach;
        match place.kind {
            PlaceKind::Ruin | PlaceKind::Battlefield => out.push((
                DistrictTrait::Ruins,
                place.id,
                0.95 * proximity,
                format!("nearby {}", place.kind.item().feature_kind),
            )),
            PlaceKind::Fortress if place.settlement == s.id => out.push((
                DistrictTrait::OldWall,
                place.id,
                0.85 * proximity,
                "historic fortress precinct".into(),
            )),
            PlaceKind::Palace | PlaceKind::Academy if place.settlement == s.id => out.push((
                DistrictTrait::Resident,
                place.id,
                0.85 * proximity,
                format!("notable {}", place.kind.item().feature_kind),
            )),
            _ => {}
        }
    }
    Ok(())
}

fn collect_chronicle_traits(
    s: &Settlement,
    p: Point,
    reach: f64,
    out: &mut Vec<TraitEvidenceItem>,
) {
    let core_proximity = (1. - distance(p, s.center) / (reach * 1.6)).clamp(0., 1.);
    if core_proximity <= 0.1 {
        return;
    }
    if s.chronicle.iter().any(|e| {
        matches!(
            e.kind,
            EventKind::Ruined { .. } | EventKind::RefugeeFounded { .. }
        )
    }) {
        out.push((
            DistrictTrait::Ruins,
            child(s.id, "chronicle ruins"),
            0.75 * core_proximity,
            "rebuilt over ruined predecessors".into(),
        ));
    }
    if s.chronicle.iter().any(|e| {
        matches!(
            e.kind,
            EventKind::Conquered { .. }
                | EventKind::Contested { .. }
                | EventKind::WatchEstablished { .. }
        )
    }) || s.role == SettlementRole::Stronghold
    {
        out.push((
            DistrictTrait::OldWall,
            child(s.id, "chronicle old wall"),
            0.75 * core_proximity,
            "outgrown historic fortifications".into(),
        ));
    }
    if s.chronicle.iter().any(|e| {
        matches!(
            e.kind,
            EventKind::RealmSeat { .. } | EventKind::SacredFounded { .. }
        )
    }) {
        out.push((
            DistrictTrait::Resident,
            child(s.id, "chronicle seat"),
            0.70 * core_proximity,
            "historic seat of notable figures".into(),
        ));
    }
}

fn collect_wildlife_traits(
    input: &UrbanInputs<'_>,
    p: Point,
    reach: f64,
    out: &mut Vec<TraitEvidenceItem>,
) -> Result<(), String> {
    let Some(wildlife) = input.wildlife else {
        return Ok(());
    };
    let lair_reach = (reach * 2.5).max(2_500.);
    for range in &wildlife.ranges {
        if !matches!(range.kind, RangeKind::Colony | RangeKind::Haunt) {
            continue;
        }
        let d = input.kernel.distance(&point(p), &range.geometry)?;
        if d < lair_reach {
            let strength = (0.55 + 0.45 * range.abundance.clamp(0., 1.)) * (1. - d / lair_reach);
            out.push((
                DistrictTrait::Rookery,
                range.id,
                strength,
                "adjacent wildlife colony".into(),
            ));
        }
    }
    for lair in &wildlife.lairs {
        let d = input.kernel.distance(&point(p), &lair.geometry)?;
        if d < lair_reach {
            let strength = (0.60 + 0.40 * lair.salience.clamp(0., 1.)) * (1. - d / lair_reach);
            out.push((
                DistrictTrait::Rookery,
                lair.id,
                strength,
                "nearby creature territory".into(),
            ));
        }
    }
    Ok(())
}
