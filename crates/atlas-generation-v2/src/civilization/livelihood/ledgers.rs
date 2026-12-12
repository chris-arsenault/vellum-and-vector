//! Off-lattice production and consumption ledgers over living settlements.
//!
//! Supplies come from `WorkingLand` tracts, coastal & offshore upwelling fishing banks,
//! published `Resources`, `Wildlife` herd/monster yields, `WorldChronicle` ruin salvage,
//! river-waterpowered urban workshops, and practised `Magic` crafts (recording real
//! upstream `Landscape.id`).
use super::*;
use crate::civilization::catalogues::{ways::GovernanceFacts, GroundReader, PointGround};
use crate::civilization::chronicle::{Era, PlaceStatus};
use crate::civilization::peoples::{CultureLookup, Governance, Ways};
use crate::civilization::provisioning::LandUse;
use crate::civilization::settlements::{dist_m, SettlementRole};
use crate::crafts::{Craft, Landscape};
use crate::ecology::{Habitat, ResourceKind, Role, Yield};
use atlas_catalogue::Closed;

/// Maximum distance (m) for attributing a land resource site to its nearest living market.
const RESOURCE_REACH_M: f64 = 120_000.;
/// Base and seafaring-scaled offshore reach (m) for deep-sea upwelling fishing banks.
const FISHING_BANK_BASE_M: f64 = 80_000.;
const FISHING_BANK_SEAFARING_M: f64 = 180_000.;
/// Distance (m) from a perennial river giving waterpower to urban workshops.
const WATERPOWER_REACH_M: f64 = 15_000.;
/// Distance (m) within which living settlements salvage relics from ruins or harvest monster lairs.
const FRONTIER_HARVEST_REACH_M: f64 = 180_000.;
/// Distance (m) for matching a practised craft to its upstream `Magic` landscape ID.
const CRAFT_PRACTICE_REACH_M: f64 = 120_000.;

pub(super) struct LedgerSet {
    /// Gross produced volume per settlement & good (before netting self-consumption).
    pub(super) produced: Ledger,
    /// Net exportable supply per settlement & good.
    pub(super) supply: Ledger,
    /// Net import demand per settlement & good.
    pub(super) demand: Ledger,
    /// Practised crafts with real upstream `Landscape.id`.
    pub(super) practices: Vec<Vec<(OpportunityKind, Id)>>,
}

pub(super) fn build_ledgers(
    inputs: &EconomyInputs<'_>,
    living: &[&Settlement],
    ground: &GroundReader<'_>,
    cultures_ix: &CultureLookup<'_>,
    controls: &EconomyControls,
) -> Result<LedgerSet, String> {
    let n = living.len();
    let index: BTreeMap<Id, usize> = living.iter().enumerate().map(|(k, s)| (s.id, k)).collect();
    let mut supply = vec![[0.; GOOD_COUNT]; n];
    let mut demand = vec![[0.; GOOD_COUNT]; n];

    add_working_land_goods(inputs, &index, ground, &mut supply)?;
    add_resource_and_fishing_goods(inputs, living, &index, ground, cultures_ix, &mut supply)?;
    add_wildlife_and_relic_goods(inputs, living, &mut supply)?;

    let landscapes: Vec<(Point, &Landscape)> = collect_landscapes(inputs)?;
    let mut practices = Vec::with_capacity(n);
    let mut produced = vec![[0.; GOOD_COUNT]; n];

    for (k, &s) in living.iter().enumerate() {
        let ways = cultures_ix.at(s.center)?.map(|h| h.people.ways.clone());
        let g = ground.at(s.center)?.unwrap_or_default();
        let waterpower = if near_perennial_river(inputs, s.center) {
            1.25
        } else {
            1.0
        };
        let town = TownSpec {
            people: s.census.unwrap_or(0) as f64,
            wealth: s.development,
            cold: (5. - g.winter_c).max(0.) / 10.,
            waterpower,
            coastal: s.role == SettlementRole::Port
                || s.functions.contains(&SettlementRole::Port)
                || g.shore > 0.15,
            contested: s.status == PlaceStatus::Contested
                || s.role == SettlementRole::Stronghold
                || s.functions.contains(&SettlementRole::Stronghold),
            gov: ways
                .as_ref()
                .map_or(Governance::Kingship, |w| w.governance)
                .item(),
        };
        add_town_consumption(&town, &mut supply[k], &mut demand[k]);
        add_town_wares(
            &town,
            ways.as_ref(),
            controls,
            &mut supply[k],
            &mut demand[k],
        );
        let town_practices = add_town_crafts(
            inputs,
            s,
            ways.as_ref(),
            &town,
            &landscapes,
            controls,
            &mut supply[k],
            &mut demand[k],
        );
        practices.push(town_practices);
        produced[k] = supply[k];
        for good in Good::ALL {
            let gi = good as usize;
            let own = supply[k][gi].min(demand[k][gi]);
            supply[k][gi] -= own;
            demand[k][gi] -= own;
        }
    }

    Ok(LedgerSet {
        produced,
        supply,
        demand,
        practices,
    })
}

fn add_working_land_goods(
    inputs: &EconomyInputs<'_>,
    index: &BTreeMap<Id, usize>,
    ground: &GroundReader<'_>,
    supply: &mut Ledger,
) -> Result<(), String> {
    for (ti, t) in inputs.working_land.tracts.iter().enumerate() {
        let Some(&k) = index.get(&t.settlement) else {
            continue;
        };
        let folk = inputs.working_land.tract_rural_folk(ti);
        if folk <= 0. {
            continue;
        }
        let g = ground.at(t.access)?.unwrap_or_default();
        let (good, rate) = tract_good_and_rate(t.use_kind, &g);
        supply[k][good as usize] += folk * rate * (0.65 + 0.5 * t.intensity);
        if good == Good::Livestock {
            supply[k][Good::Cloth as usize] += folk * 0.05;
        }
        if g.woodland > 0.5 && t.use_kind != LandUse::ManagedWood {
            supply[k][Good::Timber as usize] += folk * 0.05;
        }
    }
    Ok(())
}

fn tract_good_and_rate(use_kind: LandUse, g: &PointGround) -> (Good, f64) {
    match use_kind {
        LandUse::Orchard if g.moisture < 1.0 && g.winter_c > 2. => (Good::Wine, 0.45),
        LandUse::Orchard => (Good::Fruit, 0.50),
        LandUse::FungalBeds => (Good::Caps, 0.52),
        LandUse::ManagedWood => (Good::Timber, 0.65),
        LandUse::Pasture | LandUse::Transhumance | LandUse::Range => (Good::Livestock, 0.26),
        LandUse::Foraging => (fur_or_dye(g), 0.09),
        _ => (Good::Grain, use_kind.item().yield_over),
    }
}

fn fur_or_dye(g: &PointGround) -> Good {
    match g.habitat {
        Some(Habitat::RainForest | Habitat::SeasonalForest | Habitat::Deepwood)
            if g.winter_c > 5. =>
        {
            Good::Dyes
        }
        _ => Good::Furs,
    }
}

fn add_resource_and_fishing_goods(
    inputs: &EconomyInputs<'_>,
    living: &[&Settlement],
    index: &BTreeMap<Id, usize>,
    ground: &GroundReader<'_>,
    cultures_ix: &CultureLookup<'_>,
    supply: &mut Ledger,
) -> Result<(), String> {
    // Local coastal and river fishing proportional to hinterland rural folk.
    for (k, &s) in living.iter().enumerate() {
        let g = ground.at(s.center)?.unwrap_or_default();
        let water_access = (g.shore + g.river_access * 0.7).clamp(0., 1.);
        if water_access > 0.15 {
            supply[k][Good::Fish as usize] += s.hinterland as f64 * 0.12 * water_access;
        }
    }

    // Published Resources::sites (land mines/quarries/peat/timber + offshore upwelling fishing banks).
    for site in &inputs.resources.sites {
        let Some(good) = Good::from_resource(site.kind, site.commodity) else {
            continue;
        };
        let at = xy(inputs.kernel.interior_position(&site.geometry)?);
        let value = (site.grade * site.access).clamp(0.1, 1.0);
        if site.kind == ResourceKind::Fish {
            attribute_fishing_bank(inputs, living, ground, cultures_ix, at, value, supply)?;
            continue;
        }
        let target = inputs
            .settlements
            .market_at(at)
            .and_then(|s| index.get(&s.id).copied())
            .or_else(|| nearest_living(living, at, RESOURCE_REACH_M, inputs.wrap));
        if let Some(k) = target {
            supply[k][good as usize] += 1_800. * value;
        }
    }

    // Salt preservation bonus on coastal fish supply.
    for row in supply.iter_mut() {
        if row[Good::Fish as usize] > 0. && row[Good::Salt as usize] > 0. {
            row[Good::Fish as usize] *= 1.30;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn attribute_fishing_bank(
    inputs: &EconomyInputs<'_>,
    living: &[&Settlement],
    ground: &GroundReader<'_>,
    cultures_ix: &CultureLookup<'_>,
    bank_at: Point,
    value: f64,
    supply: &mut Ledger,
) -> Result<(), String> {
    let mut best: Option<(usize, f64)> = None;
    for (k, &s) in living.iter().enumerate() {
        let coastal = s.role == SettlementRole::Port
            || s.functions.contains(&SettlementRole::Port)
            || ground.at(s.center)?.is_some_and(|g| g.shore > 0.15);
        if !coastal {
            continue;
        }
        let seafaring = cultures_ix
            .at(s.center)?
            .map_or(0.3, |h| h.people.ways.seafaring);
        let max_r = FISHING_BANK_BASE_M + FISHING_BANK_SEAFARING_M * seafaring;
        let d = dist_m(s.center, bank_at, inputs.wrap);
        if d <= max_r && best.is_none_or(|b| d < b.1) {
            best = Some((k, d));
        }
    }
    if let Some((k, _)) = best {
        supply[k][Good::Fish as usize] += 2_400. * value;
    }
    Ok(())
}

fn add_wildlife_and_relic_goods(
    inputs: &EconomyInputs<'_>,
    living: &[&Settlement],
    supply: &mut Ledger,
) -> Result<(), String> {
    add_wildlife_goods(inputs, living, supply)?;
    add_relic_goods(inputs, living, supply);
    Ok(())
}

fn add_wildlife_goods(
    inputs: &EconomyInputs<'_>,
    living: &[&Settlement],
    supply: &mut Ledger,
) -> Result<(), String> {
    let (Some(wl), Some(biota)) = (inputs.wildlife, inputs.biota) else {
        return Ok(());
    };
    let species_map: BTreeMap<Id, &crate::ecology::Species> =
        biota.species.iter().map(|sp| (sp.id, sp)).collect();

    for range in &wl.ranges {
        let Some(&sp) = species_map.get(&range.species) else {
            continue;
        };
        if !matches!(sp.role, Role::Grazer | Role::Browser) || sp.size_m < 1.5 {
            continue;
        }
        let at = xy(inputs.kernel.interior_position(&range.geometry)?);
        if let Some(k) = nearest_living(living, at, FRONTIER_HARVEST_REACH_M, inputs.wrap) {
            supply[k][Good::AntlerHorn as usize] += 380. * range.abundance.clamp(0.2, 1.0);
            supply[k][Good::Furs as usize] += 220. * range.abundance.clamp(0.2, 1.0);
        }
    }

    for lair in &wl.lairs {
        let Some(&sp) = species_map.get(&lair.species) else {
            continue;
        };
        let yields = sp.yields();
        let has_spoils = yields
            .iter()
            .any(|y| matches!(y, Yield::Scale | Yield::Venom | Yield::Hoard));
        let has_remedy = yields.contains(&Yield::Remedy);
        if !has_spoils && !has_remedy {
            continue;
        }
        if let Some(k) = nearest_living(living, lair.at, FRONTIER_HARVEST_REACH_M, inputs.wrap) {
            if has_spoils {
                supply[k][Good::MonsterSpoils as usize] += 260. * lair.salience.clamp(0.3, 1.0);
            }
            if has_remedy {
                supply[k][Good::Remedies as usize] += 220. * lair.salience.clamp(0.3, 1.0);
            }
        }
    }
    Ok(())
}

fn add_relic_goods(inputs: &EconomyInputs<'_>, living: &[&Settlement], supply: &mut Ledger) {
    for ruin in inputs
        .settlements
        .centers
        .iter()
        .filter(|s| s.status == PlaceStatus::Ruined)
    {
        let age_bonus = match ruin.chronicle.first().map(|e| e.era) {
            Some(Era::Homelands) => 1.4,
            Some(Era::ContactAndEmpires) => 1.15,
            _ => 0.85,
        };
        if let Some(k) = nearest_living(living, ruin.center, FRONTIER_HARVEST_REACH_M, inputs.wrap)
        {
            supply[k][Good::Relics as usize] += 240. * age_bonus;
        }
    }
}

struct TownSpec {
    people: f64,
    wealth: f64,
    cold: f64,
    waterpower: f64,
    coastal: bool,
    contested: bool,
    gov: &'static GovernanceFacts,
}

fn add_town_consumption(
    t: &TownSpec,
    supply: &mut [f64; GOOD_COUNT],
    demand: &mut [f64; GOOD_COUNT],
) {
    // Each non-grain staple satisfies at most 35% of a town's diet so specialized fishing,
    // pastoral, or orchard towns still trade their surplus for bread grain.
    let mut eaten = 0.;
    for g in [Good::Livestock, Good::Fish, Good::Fruit, Good::Caps] {
        let cap = (t.people * 0.35).min((t.people - eaten).max(0.));
        let take = supply[g as usize].min(cap);
        supply[g as usize] -= take;
        eaten += take;
    }
    let grain_take = supply[Good::Grain as usize].min((t.people - eaten).max(0.));
    supply[Good::Grain as usize] -= grain_take;
    eaten += grain_take;

    let hunger = (t.people - eaten).max(0.);
    demand[Good::Grain as usize] += hunger * 0.70;
    demand[Good::Livestock as usize] += hunger * 0.15 + t.people * 0.02;
    demand[Good::Fish as usize] += hunger * 0.15 + t.people * 0.015;
    demand[Good::Timber as usize] += t.people * 0.05;
    demand[Good::Stone as usize] += t.people * 0.03;
    demand[Good::Fuel as usize] += t.people * 0.03 * (1. + t.cold);
    demand[Good::Salt as usize] += t.people * 0.012;
    demand[Good::Metal as usize] += t.people * 0.012;
}

fn add_town_wares(
    t: &TownSpec,
    ways: Option<&Ways>,
    controls: &EconomyControls,
    supply: &mut [f64; GOOD_COUNT],
    demand: &mut [f64; GOOD_COUNT],
) {
    let spec_boost = 0.75 + 0.5 * controls.specialization;
    let works = t.people.max(1.).powf(1.15) * 0.004 * t.waterpower * t.gov.ware_mod * spec_boost;
    let metal_ratio = (supply[Good::Metal as usize] / works.max(1.)).clamp(0., 1.);
    supply[Good::Tools as usize] += works * (0.30 + 0.70 * metal_ratio);
    supply[Good::Cloth as usize] += works * 0.55;
    supply[Good::Arms as usize] +=
        works * (0.15 + 0.65 * metal_ratio) * if t.contested { 1.35 } else { 1.0 };

    let seafaring = ways.map_or(0.3, |w| w.seafaring);
    if t.coastal && seafaring > 0.15 {
        let timber_ratio = (supply[Good::Timber as usize] / (works * 2.).max(1.)).clamp(0.1, 1.2);
        supply[Good::Ships as usize] += works * 0.35 * seafaring * timber_ratio;
        demand[Good::Timber as usize] += works * 0.45 * seafaring;
    }

    demand[Good::Tools as usize] += t.people * 0.01;
    demand[Good::Cloth as usize] += t.people * 0.015;
    let martial = t.gov.martial_demand * if t.contested { 2.2 } else { 1.0 };
    demand[Good::Arms as usize] += t.people * 0.006 * martial;
    if t.coastal {
        demand[Good::Ships as usize] += t.people * 0.004 * (0.3 + seafaring);
    }

    let rich = ((t.wealth - 0.45) / 0.35).clamp(0., 1.);
    for g in [
        Good::Furs,
        Good::AntlerHorn,
        Good::Dyes,
        Good::Wine,
        Good::Gems,
        Good::MonsterSpoils,
        Good::Remedies,
        Good::Relics,
    ] {
        demand[g as usize] += t.people * 0.005 * rich;
    }
}

#[allow(clippy::too_many_arguments)]
fn add_town_crafts(
    inputs: &EconomyInputs<'_>,
    s: &Settlement,
    ways: Option<&Ways>,
    t: &TownSpec,
    landscapes: &[(Point, &Landscape)],
    controls: &EconomyControls,
    supply: &mut [f64; GOOD_COUNT],
    demand: &mut [f64; GOOD_COUNT],
) -> Vec<(OpportunityKind, Id)> {
    let practises = |cr: Craft| ways.map_or(0., |w| w.practises(cr));
    let magic_scale = 0.3 + controls.magical_craft;
    let mut practices = vec![];

    for (role, good, craft, opp_kind) in [
        (
            SettlementRole::Forge,
            Good::Cores,
            Craft::Fire,
            OpportunityKind::Fire,
        ),
        (
            SettlementRole::Archive,
            Good::Crystals,
            Craft::Aurora,
            OpportunityKind::Aurora,
        ),
        (
            SettlementRole::OathCourt,
            Good::Brine,
            Craft::Salt,
            OpportunityKind::Salt,
        ),
        (
            SettlementRole::Grove,
            Good::Sap,
            Craft::Greenwood,
            OpportunityKind::Greenwood,
        ),
        (
            SettlementRole::Sounding,
            Good::Charges,
            Craft::Pressure,
            OpportunityKind::Pressure,
        ),
    ] {
        let p = practises(craft);
        if s.functions.contains(&role) {
            supply[good as usize] +=
                magic_scale * 600. * (0.5 + p) * (1. + t.people / 20_000.).sqrt();
            if let Some(ls_id) = nearest_craft_landscape(landscapes, craft, s.center, inputs.wrap) {
                practices.push((opp_kind, ls_id));
            }
        }
        demand[good as usize] += magic_scale * t.people * 0.002 * (t.wealth + p);
    }
    if s.functions.contains(&SettlementRole::DoorPort) {
        if let Some(ls_id) = nearest_craft_landscape(landscapes, Craft::Veil, s.center, inputs.wrap)
        {
            practices.push((OpportunityKind::Veil, ls_id));
        }
    }
    practices
}

fn collect_landscapes<'a>(
    inputs: &'a EconomyInputs<'a>,
) -> Result<Vec<(Point, &'a Landscape)>, String> {
    inputs
        .magic
        .landscapes()
        .map(|ls| Ok((xy(inputs.kernel.interior_position(&ls.geometry)?), ls)))
        .collect()
}

fn nearest_craft_landscape(
    landscapes: &[(Point, &Landscape)],
    craft: Craft,
    center: Point,
    wrap: Option<f64>,
) -> Option<Id> {
    landscapes
        .iter()
        .filter(|(_, ls)| ls.craft() == craft)
        .map(|&(p, ls)| (ls.id, dist_m(center, p, wrap)))
        .filter(|&(_, d)| d <= CRAFT_PRACTICE_REACH_M)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| id)
}

fn near_perennial_river(inputs: &EconomyInputs<'_>, center: Point) -> bool {
    let r2 = WATERPOWER_REACH_M * WATERPOWER_REACH_M;
    for reach in &inputs.water.reaches {
        if !reach.perennial || reach.runoff_m3_s < 10. {
            continue;
        }
        for path in crate::spatial::trace_paths(&reach.geometry) {
            for w in path.windows(2) {
                let (a, b) = (xy(w[0]), xy(w[1]));
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len2 = dx * dx + dy * dy;
                let t = if len2 > 0. {
                    (((center[0] - a[0]) * dx + (center[1] - a[1]) * dy) / len2).clamp(0., 1.)
                } else {
                    0.
                };
                let d2 =
                    (center[0] - (a[0] + t * dx)).powi(2) + (center[1] - (a[1] + t * dy)).powi(2);
                if d2 <= r2 {
                    return true;
                }
            }
        }
    }
    false
}

fn nearest_living(
    living: &[&Settlement],
    at: Point,
    max_m: f64,
    wrap: Option<f64>,
) -> Option<usize> {
    living
        .iter()
        .enumerate()
        .map(|(k, s)| (k, dist_m(s.center, at, wrap)))
        .filter(|&(_, d)| d <= max_m)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(k, _)| k)
}
