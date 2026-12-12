//! Single-pass priority siting, spatial street-standing and trade-clustering fields,
//! density-faithful GEOS footprints, automatic physically-feasible foundation grading/clearance,
//! mixed-use occupancy capacity, and deterministic odd/even street addresses for `premises`.

use super::{
    child, cut, distance, draw_signature_trades, parts, passage, pt, select_premises, Building,
    BuildingRequest, Form, Foundation, Holding, HoldingUse, Link, Neighborhood, Occupation, Point,
    Premises, PremisesChoice, PremisesControls, PremisesKind, PremisesSiteInput, StreetInputs,
    StreetKind, TradeSpecialty,
};
use crate::{chance::Chance, civilization::Trade, spatial::xy, urban::SocialCharacter};
use atlas_catalogue::{Closed, Level};
use atlas_map::{
    regions::polygon,
    spatial::{Overlay, Predicate, SpatialKernel},
    Geometry, Id,
};
use std::collections::{BTreeMap, BTreeSet};

/// Maximum physical slope grade (`rise / run`) across a building site before rejection.
pub const MAX_BUILDING_SLOPE: f64 = 0.45;
/// Slope grade above which an automatic graded foundation pad is emitted.
pub const GRADE_FOUNDATION_SLOPE: f64 = 0.18;
/// Woodland cover above which an automatic bounded woodland clearance is emitted.
pub const CLEAR_WOODLAND_THRESHOLD: f64 = 0.65;

/// Flat dense spatial fields indexed by `AccessNetwork::links` position, tracking
/// street standing/regard and street trade affinities with 1-hop junction propagation.
pub(super) struct StreetFields {
    link_index: BTreeMap<Id, usize>,
    link_regard: Vec<f64>,
    /// Trades along each link: one per premises carrying the trade on it and a part per
    /// premises on a link meeting it. A trade not yet there is left out.
    link_trades: Vec<Vec<Level<TradeSpecialty>>>,
    link_counts: Vec<u32>,
    link_neighbors: Vec<Vec<usize>>,
}

impl StreetFields {
    pub(super) fn new(links: &[Link]) -> Self {
        let mut link_index = BTreeMap::new();
        let mut by_node: BTreeMap<Id, Vec<usize>> = BTreeMap::new();
        for (idx, link) in links.iter().enumerate() {
            link_index.insert(link.id, idx);
            by_node.entry(link.from_node).or_default().push(idx);
            by_node.entry(link.to_node).or_default().push(idx);
        }
        let mut link_neighbors = vec![Vec::new(); links.len()];
        for (idx, link) in links.iter().enumerate() {
            let mut nbs = Vec::new();
            for node in [link.from_node, link.to_node] {
                if let Some(incident) = by_node.get(&node) {
                    for &other in incident {
                        if other != idx && !nbs.contains(&other) {
                            nbs.push(other);
                        }
                    }
                }
            }
            link_neighbors[idx] = nbs;
        }
        Self {
            link_index,
            link_regard: vec![0.0; links.len()],
            link_trades: vec![Vec::new(); links.len()],
            link_counts: vec![0; links.len()],
            link_neighbors,
        }
    }

    pub(super) fn local_standing(&self, link_id: Id, base_standing: f64, segregation: f64) -> f64 {
        let Some(&idx) = self.link_index.get(&link_id) else {
            return base_standing.clamp(0.02, 0.98);
        };
        let scale = 0.45 + 0.95 * segregation.clamp(0.0, 1.0);
        let shift = (self.link_regard[idx] * scale).clamp(-0.38, 0.38);
        (base_standing + shift).clamp(0.02, 0.98)
    }

    pub(super) fn street_trades(&self, link_id: Id) -> &[Level<TradeSpecialty>] {
        match self.link_index.get(&link_id) {
            Some(&idx) => &self.link_trades[idx],
            None => &[],
        }
    }

    pub(super) fn record(&mut self, link_id: Id, choice: PremisesChoice, segregation: f64) {
        let Some(&idx) = self.link_index.get(&link_id) else {
            return;
        };
        let count = f64::from(self.link_counts[idx]);
        let decay = 1.0 / (1.0 + 0.16 * count);
        let trade_delta = choice.trade.map_or(0.0, |t| {
            let ts = t.item();
            ts.standing_delta - 0.14 * ts.nuisance
        });
        let seg_mult = 0.65 + 0.70 * segregation.clamp(0.0, 1.0);
        let delta = (choice.kind.item().standing_delta + trade_delta) * decay * seg_mult;
        self.link_regard[idx] = (self.link_regard[idx] + delta).clamp(-0.55, 0.55);
        for &nb in &self.link_neighbors[idx] {
            self.link_regard[nb] = (self.link_regard[nb] + 0.40 * delta).clamp(-0.55, 0.55);
        }
        if let Some(tr) = choice.trade {
            add_trade(&mut self.link_trades[idx], tr, 1.0);
            for &nb in &self.link_neighbors[idx] {
                add_trade(&mut self.link_trades[nb], tr, 0.35);
            }
        }
        self.link_counts[idx] += 1;
    }

    pub(super) fn seed_from_building(&mut self, b: &Building, segregation: f64) {
        let kind = b.premises_kind.unwrap_or(match b.use_kind {
            Occupation::Home => PremisesKind::Townhouse,
            Occupation::Shop => PremisesKind::Shopfront,
            Occupation::Workshop => PremisesKind::ArtisanWorkshop,
            Occupation::Warehouse => PremisesKind::Storehouse,
            Occupation::Inn => PremisesKind::TavernInn,
            Occupation::Institution => PremisesKind::CivicHall,
        });
        self.record(
            b.street,
            PremisesChoice {
                kind,
                trade: b.trade,
                occupation: b.use_kind,
                form: b.form,
                tier: b.tier.max(1),
            },
            segregation,
        );
    }
}

/// Count `amount` more of `trade` along a link.
fn add_trade(trades: &mut Vec<Level<TradeSpecialty>>, trade: TradeSpecialty, amount: f64) {
    match trades.iter_mut().find(|t| t.key == trade) {
        Some(t) => t.level += amount,
        None => trades.push(Level::new(trade, amount)),
    }
}

/// Per-neighborhood siting configuration resolved once before walking lots.
pub(super) struct AreaSiting {
    pub(super) economy_trade: Option<Trade>,
    pub(super) signatures: Vec<TradeSpecialty>,
    pub(super) dense_urban: bool,
    pub(super) target_census: Option<u64>,
    pub(super) placed_count: usize,
    pub(super) placed_capacity: u64,
    pub(super) max_rural_buildings: Option<usize>,
}

impl AreaSiting {
    pub(super) fn resolve(
        area: &Neighborhood,
        i: &StreetInputs<'_>,
        c: &PremisesControls,
        draw: Chance,
    ) -> Self {
        let economy_trade = i
            .urban
            .economy
            .livelihoods
            .iter()
            .find(|m| m.settlement == area.settlement)
            .map(|m| m.trade);
        let signatures =
            draw_signature_trades(area, economy_trade, draw.about(&area.id.to_bytes()));
        let dense_urban = area.district.is_some()
            && area.farm.is_none()
            && area.social != Some(SocialCharacter::Estates)
            && area.demand.density >= 0.42;
        let target_census = c.census.get(&area.id).copied().or(area.census);
        // Pace standalone hamlet/village builds against census so tiny hamlets never produce
        // more roofs than people or ghost rows, while guaranteeing ample capacity for populate().
        let max_rural_buildings = if !dense_urban && area.district.is_none() && area.farm.is_none()
        {
            target_census.map(|pop| {
                let per_roof = if pop <= 80 { 2.4 } else { 2.9 };
                ((pop as f64 / per_roof).ceil() as usize).clamp(8, 380)
            })
        } else {
            None
        };
        Self {
            economy_trade,
            signatures,
            dense_urban,
            target_census,
            placed_count: 0,
            placed_capacity: 0,
            max_rural_buildings,
        }
    }

    fn rural_pace_reached(&self, lot: &Holding, anchor: bool) -> bool {
        if anchor || matches!(lot.use_kind, HoldingUse::Farmstead | HoldingUse::Civic) {
            return false;
        }
        let (Some(max_b), Some(pop)) = (self.max_rural_buildings, self.target_census) else {
            return false;
        };
        let min_cap = ((pop as f64) * 1.45).ceil() as u64;
        self.placed_count >= max_b && self.placed_capacity >= min_cap
    }
}

pub(super) struct RankedLot<'a> {
    pub(super) lot: &'a Holding,
    pub(super) lot_area_m2: f64,
    pub(super) anchor: bool,
    priority: f64,
}

/// Sort all buildable unplaced holdings into priority siting order (squares -> civic/anchors ->
/// prominent corners on principal streets -> high-standing frontages -> interior/lanes).
pub(super) fn rank_lots<'a>(
    k: &dyn SpatialKernel,
    lots: &'a [Holding],
    links: &[Link],
    occupied: &BTreeSet<Id>,
) -> Result<Vec<RankedLot<'a>>, String> {
    let link_kinds: BTreeMap<Id, StreetKind> = links.iter().map(|l| (l.id, l.kind)).collect();
    let mut ranked = Vec::with_capacity(lots.len());
    for lot in lots {
        if occupied.contains(&lot.id) || !is_buildable_use(lot.use_kind) {
            continue;
        }
        let lot_area_m2 = k.area(&lot.geometry)?;
        if lot_area_m2 < 16.0 {
            continue;
        }
        let street_kind = link_kinds
            .get(&lot.street)
            .copied()
            .unwrap_or(StreetKind::Street);
        let tier_bonus = match street_kind {
            StreetKind::Principal => 160.0,
            StreetKind::Street => 100.0,
            StreetKind::Lane => 40.0,
            StreetKind::Alley | StreetKind::Track => 0.0,
        };
        let mut priority =
            tier_bonus + lot.standing * 120.0 + (lot_area_m2.min(500.0) / 500.0) * 40.0;
        if lot.square_facing {
            priority += 1000.0;
        }
        if lot.use_kind == HoldingUse::Civic {
            priority += 600.0;
        }
        if lot.corner {
            priority += if matches!(street_kind, StreetKind::Principal | StreetKind::Street) {
                280.0
            } else {
                120.0
            };
        }
        let anchor = lot.square_facing
            || lot.use_kind == HoldingUse::Civic
            || (lot.corner && street_kind == StreetKind::Principal && lot_area_m2 >= 95.0);
        ranked.push(RankedLot {
            lot,
            lot_area_m2,
            anchor,
            priority,
        });
    }
    ranked.sort_by(|a, b| {
        b.priority
            .total_cmp(&a.priority)
            .then_with(|| a.lot.id.cmp(&b.lot.id))
    });
    Ok(ranked)
}

fn is_buildable_use(use_kind: HoldingUse) -> bool {
    matches!(
        use_kind,
        HoldingUse::Dwelling
            | HoldingUse::Farmstead
            | HoldingUse::Trading
            | HoldingUse::WorkYard
            | HoldingUse::Civic
    )
}

pub(super) struct SitingContext<'a> {
    pub(super) inputs: &'a StreetInputs<'a>,
    pub(super) controls: &'a PremisesControls,
    pub(super) draw: Chance,
    pub(super) fields: &'a mut StreetFields,
    pub(super) out: &'a mut Premises,
}

pub(super) struct SiteTarget<'a> {
    pub(super) lot: &'a Holding,
    pub(super) lot_area_m2: f64,
    pub(super) area: &'a Neighborhood,
    pub(super) anchor: bool,
    pub(super) request: Option<&'a BuildingRequest>,
}

/// Site one holding (either an explicit `BuildingRequest` or a priority-walked lot),
/// updating `fields`, `area_siting`, and `out` (`buildings` + `foundations`).
pub(super) fn site_holding(
    ctx: &mut SitingContext<'_>,
    target: SiteTarget<'_>,
    area_siting: &mut AreaSiting,
) -> Result<bool, String> {
    let SiteTarget {
        lot,
        lot_area_m2,
        area,
        anchor,
        request,
    } = target;
    let c = ctx.controls;
    let k = ctx.inputs.urban.kernel;
    let local = ctx.draw.about(&lot.id.to_bytes());

    if request.is_none() {
        if c.density <= 0.0 || area_siting.rural_pace_reached(lot, anchor) {
            return Ok(false);
        }
        let needs_housing = area_siting
            .target_census
            .is_some_and(|pop| area_siting.placed_capacity < pop)
            && matches!(
                lot.use_kind,
                HoldingUse::Dwelling | HoldingUse::Farmstead | HoldingUse::Trading
            );
        if !needs_housing && !should_occupy(lot, area, area_siting.dense_urban, anchor, c, local) {
            return Ok(false);
        }
    }

    let local_standing =
        ctx.fields
            .local_standing(lot.street, lot.standing, area.posture.standing_segregation);
    let site_input = PremisesSiteInput {
        lot,
        area,
        lot_area_m2,
        local_standing,
        street_trades: ctx.fields.street_trades(lot.street),
        signatures: &area_siting.signatures,
        economy_trade: area_siting.economy_trade,
        anchor,
        dense_urban: area_siting.dense_urban,
    };
    let Some(choice) = select_premises(&site_input, c, request.map(|r| r.use_kind), local) else {
        return Ok(false);
    };

    let Some((size, geometry)) =
        build_footprint(ctx, lot, area, choice, area_siting.dense_urban, local)?
    else {
        return Ok(false);
    };

    let entrance = xy(k.nearest_points(&pt(lot.entry), &geometry)?[1]);
    let raw_approach = passage(lot.entry, entrance);
    let approach = if k.relation(&lot.geometry, &raw_approach, Predicate::Covers)? {
        raw_approach
    } else if distance(lot.entry, entrance) <= 1.6 {
        // Attached frontage on a slightly concave curved parcel edge: use a point approach at the threshold.
        pt(entrance)
    } else {
        return Ok(false);
    };

    let p = xy(k.interior_position(&geometry)?);
    let z = (ctx.inputs.urban.height)(p)?;
    let rise = site_grade(ctx.inputs.urban.height, lot.entry, &geometry)?;
    let ground = (ctx.inputs.ground)(p)?;
    if rise > MAX_BUILDING_SLOPE {
        return Ok(false);
    }

    // Small condition/hazard vacancy on non-anchor dense urban lots when hazard is severe.
    if request.is_none()
        && !anchor
        && area_siting.dense_urban
        && ground.hazard > 0.35
        && local.unit([0.7, 8.3]) < 0.25 * ground.hazard
    {
        return Ok(false);
    }

    let id = request.map_or_else(|| child(lot.id, "premises"), |r| r.id);
    if rise > GRADE_FOUNDATION_SLOPE || ground.woodland > CLEAR_WOODLAND_THRESHOLD {
        ctx.out.foundations.push(Foundation {
            building: id,
            support: geometry.clone(),
            height_m: (rise > GRADE_FOUNDATION_SLOPE).then_some(z),
            clear_cover: ground.woodland > CLEAR_WOODLAND_THRESHOLD,
        });
    }

    let eff_standing = (0.55 * lot.standing + 0.45 * local_standing).clamp(0.02, 0.98);
    let floors = compute_floors(
        choice,
        area,
        c,
        area_siting.dense_urban,
        eff_standing,
        local,
    );
    let capacity = compute_capacity(choice, size, floors, area, eff_standing);
    let condition = (0.36 * c.condition
        + 0.30 * area.wealth
        + 0.20 * eff_standing
        + 0.14 * local.unit([4.0, 0.0])
        - 0.12 * ground.hazard)
        .clamp(0.05, 1.0);

    let primary_geom = geometry.clone();
    ctx.out.buildings.push(Building {
        id,
        lot: lot.id,
        area: area.id,
        street: lot.street,
        published_way: lot.published_way,
        geometry,
        entrance,
        approach,
        use_kind: choice.occupation,
        form: choice.form,
        premises_kind: Some(choice.kind),
        trade: choice.trade,
        tier: choice.tier,
        standing: eff_standing,
        address_number: 0,
        floors,
        capacity,
        households: vec![],
        condition,
        culture: area.culture,
    });

    ctx.fields
        .record(lot.street, choice, area.posture.standing_segregation);
    area_siting.placed_count += 1;
    area_siting.placed_capacity += capacity;

    // On large rural farmsteads or estate lots, optionally site one compact rear outbuilding
    // (barn/shed/stable) cleanly separated from the main house.
    if request.is_none()
        && lot_area_m2 >= 550.0
        && (lot.use_kind == HoldingUse::Farmstead
            || (area.social == Some(SocialCharacter::Estates)
                && lot.use_kind == HoldingUse::Dwelling))
    {
        try_add_outbuilding(
            ctx,
            lot,
            area,
            &primary_geom,
            [eff_standing, condition],
            local,
        )?;
    }

    Ok(true)
}

fn should_occupy(
    lot: &Holding,
    area: &Neighborhood,
    dense_urban: bool,
    anchor: bool,
    c: &PremisesControls,
    local: Chance,
) -> bool {
    if anchor || lot.use_kind == HoldingUse::Farmstead {
        return true;
    }
    let roll = local.unit([0.0, 0.0]);
    if dense_urban {
        // Dense city blocks never drop 25-35% of buildable lots to coin flips:
        // at default c.density (0.82), ~94-97% of buildable urban holdings are occupied.
        let scale = (c.density / 0.82).clamp(0.0, 1.0);
        let prob = ((0.90 + 0.085 * area.demand.density - 0.06 * (1.0 - c.condition)) * scale)
            .clamp(0.0, 0.985);
        roll <= prob
    } else {
        let prob = (c.density * (0.74 + 0.26 * area.demand.density)).clamp(0.0, 0.96);
        roll <= prob
    }
}

fn build_footprint(
    ctx: &SitingContext<'_>,
    lot: &Holding,
    area: &Neighborhood,
    choice: PremisesChoice,
    dense_urban: bool,
    local: Chance,
) -> Result<Option<(f64, Geometry)>, String> {
    let k = ctx.inputs.urban.kernel;
    let c = ctx.controls;
    let spec = choice.kind.item();
    let detached = choice.form == Form::Detached
        || (!dense_urban
            && !matches!(
                choice.kind,
                PremisesKind::CourtyardHouse | PremisesKind::Manor
            ));
    let candidate = if detached {
        build_detached_footprint(k, lot, c, choice.kind, local)?
    } else {
        build_urban_footprint(k, lot, area, c, choice, spec.depth_share)?
    };
    let Some((size, geometry)) = candidate else {
        return Ok(None);
    };
    verify_inside_lot(k, lot, size, geometry)
}

fn build_urban_footprint(
    k: &dyn SpatialKernel,
    lot: &Holding,
    area: &Neighborhood,
    c: &PremisesControls,
    choice: PremisesChoice,
    base_depth_share: f64,
) -> Result<Option<(f64, Geometry)>, String> {
    let eave_inset = match choice.kind {
        PremisesKind::Manor => -0.45,
        PremisesKind::CourtyardHouse | PremisesKind::GrandInn | PremisesKind::AcademyHall => -0.22,
        PremisesKind::CivicHall
        | PremisesKind::Guildhall
        | PremisesKind::ShrineHall
        | PremisesKind::CraftSanctuary => -0.20,
        _ => -0.10,
    };
    let parcel = k
        .buffer(&lot.geometry, eave_inset)?
        .and_then(polygon)
        .unwrap_or_else(|| lot.geometry.clone());

    // Measure exact lot extent along `inward` so curved frontages and tapering Voronoi wedges
    // never clip off rear triangles or drop oblique lots.
    let center = xy(k.interior_position(&parcel)?);
    let mut inward = lot.inward;
    if (center[0] - lot.entry[0]) * inward[0] + (center[1] - lot.entry[1]) * inward[1] < 0.0 {
        inward = [-inward[0], -inward[1]];
    }
    let bearing = [-inward[1], inward[0]];
    let (y_min, y_max) = lot_depth_span(&parcel, lot.entry, inward, lot.depth_m);
    let real_depth = (y_max - y_min).max(lot.depth_m);

    let front_offset = match choice.kind {
        PremisesKind::Manor => (2.5 + 1.8 * (1.0 - area.demand.density)).min(real_depth * 0.24),
        PremisesKind::CivicHall
        | PremisesKind::Guildhall
        | PremisesKind::ShrineHall
        | PremisesKind::AcademyHall
        | PremisesKind::CraftSanctuary => 0.45,
        PremisesKind::CourtyardHouse | PremisesKind::GrandInn => 0.30,
        _ => 0.16,
    };
    let front = y_min + front_offset;
    let depth_frac = (base_depth_share * (0.90 + 0.16 * c.coverage)).clamp(0.60, 0.96);
    let back = (front + (y_max - front).max(0.0) * depth_frac).min(y_max - 0.10);

    // Wide slab spans irregular/trapezoidal Voronoi parcels fully before clipping to `parcel`.
    let slab_half = (lot.frontage_m * 1.85).max(real_depth * 1.45).max(32.0);
    let rect = |x, y| super::holdings::rectangle(lot.entry, bearing, inward, x, y);
    let mut clipped = if back - front >= 2.6 {
        let slab = rect([-slab_half, slab_half], [front, back]);
        match k
            .overlay(&slab, &parcel, Overlay::Intersection)?
            .and_then(polygon)
        {
            Some(g) => g,
            None => parcel.clone(),
        }
    } else {
        parcel.clone()
    };

    // Carve an authentic courtyard or rear light-well ONLY on courtyard archetypes or very deep lots,
    // keeping dense urban blocks tightly built (~82-92% of buildable lot area).
    let span_y = (back - front).max(0.0);
    let is_courtyard_type = matches!(
        choice.kind,
        PremisesKind::CourtyardHouse
            | PremisesKind::GrandInn
            | PremisesKind::AcademyHall
            | PremisesKind::Manor
            | PremisesKind::Foundry
    );
    if is_courtyard_type && lot.frontage_m >= 10.5 && span_y >= 11.0 {
        let cw = (lot.frontage_m * 0.23).clamp(2.4, 7.0);
        let cy0 = front + span_y * 0.36;
        let cy1 = (front + span_y * 0.78).min(back - 2.4);
        if cy1 - cy0 >= 2.8 {
            let court = rect([-cw, cw], [cy0, cy1]);
            if let Some(carved) = cut(k, clipped.clone(), &court)? {
                clipped = carved;
            }
        }
    } else if matches!(
        choice.kind,
        PremisesKind::RowTenement | PremisesKind::Townhouse
    ) && real_depth > 24.0
        && lot.frontage_m > 11.0
        && span_y > 18.0
    {
        // Modest rear light-court on unusually deep row lots -> authentic L/U wing.
        let cw = (lot.frontage_m * 0.18).clamp(2.0, 4.5);
        let light_well = rect([-cw, cw], [back - span_y * 0.22, back + 1.0]);
        if let Some(carved) = cut(k, clipped.clone(), &light_well)? {
            clipped = carved;
        }
    }

    if let Some(best) = pick_largest_part(k, clipped, 13.0)? {
        return Ok(Some(best));
    }
    // Fallback for tight oblique urban parcels: keep the inset parcel body itself.
    pick_largest_part(k, parcel, 13.0)
}

/// Steepest grade across a building site: between any two of its entry and footprint
/// corners, so a site cut across a slope reads as steep as one cut down it.
pub(super) fn site_grade(
    height: &dyn Fn(Point) -> Result<f64, String>,
    entry: Point,
    footprint: &Geometry,
) -> Result<f64, String> {
    let mut points = vec![entry];
    if let Geometry::Polygon { coordinates } = footprint {
        points.extend(coordinates.iter().take(1).flatten().map(|&pos| xy(pos)));
    }
    let heights = points
        .iter()
        .map(|&p| height(p))
        .collect::<Result<Vec<_>, _>>()?;
    let mut grade = 0_f64;
    for (i, (&a, za)) in points.iter().zip(&heights).enumerate() {
        for (&b, zb) in points.iter().zip(&heights).skip(i + 1) {
            grade = grade.max((za - zb).abs() / distance(a, b).max(1.0));
        }
    }
    Ok(grade)
}

fn lot_depth_span(
    poly: &Geometry,
    origin: Point,
    inward: Point,
    fallback_depth: f64,
) -> (f64, f64) {
    let mut y_min = f64::INFINITY;
    let mut y_max = f64::NEG_INFINITY;
    let mut scan_ring = |ring: &[atlas_map::Position]| {
        for &pos in ring {
            let p = xy(pos);
            let y = (p[0] - origin[0]) * inward[0] + (p[1] - origin[1]) * inward[1];
            y_min = y_min.min(y);
            y_max = y_max.max(y);
        }
    };
    match poly {
        Geometry::Polygon { coordinates } => {
            if let Some(ext) = coordinates.first() {
                scan_ring(ext);
            }
        }
        Geometry::MultiPolygon { coordinates } => {
            for poly_rings in coordinates {
                if let Some(ext) = poly_rings.first() {
                    scan_ring(ext);
                }
            }
        }
        _ => (),
    }
    if y_min.is_finite() && y_max.is_finite() && y_max - y_min >= 2.0 {
        (y_min, y_max)
    } else {
        (0.0, fallback_depth.max(3.0))
    }
}

fn build_detached_footprint(
    k: &dyn SpatialKernel,
    lot: &Holding,
    c: &PremisesControls,
    kind: PremisesKind,
    local: Chance,
) -> Result<Option<(f64, Geometry)>, String> {
    let cov = 0.78 + 0.36 * c.coverage;
    let (w_range, d_range, front_range) = match kind {
        PremisesKind::Farmhouse => ([9.0, 14.0], [7.0, 10.8], [3.5, 8.5]),
        PremisesKind::Manor => ([14.0, 21.0], [10.5, 16.0], [4.0, 9.0]),
        PremisesKind::TavernInn
        | PremisesKind::GrandInn
        | PremisesKind::CivicHall
        | PremisesKind::Guildhall
        | PremisesKind::ShrineHall
        | PremisesKind::AcademyHall
        | PremisesKind::CraftSanctuary => ([8.5, 14.5], [7.2, 12.0], [1.8, 4.2]),
        PremisesKind::Shopfront
        | PremisesKind::CountingHouse
        | PremisesKind::ArtisanWorkshop
        | PremisesKind::Foundry
        | PremisesKind::Storehouse => ([7.8, 13.0], [6.5, 10.5], [1.2, 3.2]),
        _ => ([6.5, 11.2], [5.5, 9.0], [2.2, 5.8]),
    };

    let raw_w = (w_range[0] + (w_range[1] - w_range[0]) * local.unit([1.3, 2.7])) * cov;
    let raw_d = (d_range[0] + (d_range[1] - d_range[0]) * local.unit([2.9, 1.1])) * cov;
    let width = raw_w.min((lot.frontage_m * 0.82).max(4.6)).max(4.2);
    let depth = raw_d.min((lot.depth_m * 0.68).max(4.2)).max(3.8);
    let max_front = (lot.depth_m - depth - 0.8).max(0.6);
    let front = (front_range[0] + (front_range[1] - front_range[0]) * local.unit([4.1, 3.3]))
        .min(max_front)
        .max(0.5);
    let lateral_slack = ((lot.frontage_m - width) * 0.25).clamp(0.0, 6.0);
    let shift = (local.unit([5.7, 0.9]) * 2.0 - 1.0) * lateral_slack;

    let rect = |x, y| super::holdings::rectangle(lot.entry, lot.bearing, lot.inward, x, y);
    let envelope = rect(
        [shift - width * 0.5, shift + width * 0.5],
        [front, front + depth],
    );
    let parcel = k
        .buffer(&lot.geometry, -0.20)?
        .and_then(polygon)
        .unwrap_or_else(|| lot.geometry.clone());

    if let Some(clipped) = k
        .overlay(&envelope, &parcel, Overlay::Intersection)?
        .and_then(polygon)
    {
        if let Some(best) = pick_largest_part(k, clipped, 14.0)? {
            return Ok(Some(best));
        }
    }

    // Fallback for strongly skewed rural parcels: center a compact box on the lot's interior point.
    let center = xy(k.interior_position(&parcel)?);
    let fallback = super::holdings::rectangle(
        center,
        lot.bearing,
        lot.inward,
        [-width * 0.45, width * 0.45],
        [-depth * 0.45, depth * 0.45],
    );
    let Some(clipped) = k
        .overlay(&fallback, &parcel, Overlay::Intersection)?
        .and_then(polygon)
    else {
        return Ok(None);
    };
    pick_largest_part(k, clipped, 13.0)
}

fn try_add_outbuilding(
    ctx: &mut SitingContext<'_>,
    lot: &Holding,
    area: &Neighborhood,
    primary_geom: &Geometry,
    standing_condition: [f64; 2],
    local: Chance,
) -> Result<(), String> {
    let [standing, condition] = standing_condition;
    if local.unit([6.1, 2.4]) > 0.72 {
        return Ok(());
    }
    let k = ctx.inputs.urban.kernel;
    let w = 5.0 + 3.8 * local.unit([6.3, 4.1]);
    let d = 4.2 + 3.2 * local.unit([6.7, 5.2]);
    let side = if local.unit([6.9, 1.3]) < 0.5 {
        -1.0
    } else {
        1.0
    };
    let cx = side * (lot.frontage_m * 0.20).clamp(4.0, 12.0);
    let y0 = (lot.depth_m * 0.52).clamp(11.0, (lot.depth_m - d - 1.5).max(11.0));
    if y0 + d >= lot.depth_m - 0.5 {
        return Ok(());
    }
    let candidate = super::holdings::rectangle(
        lot.entry,
        lot.bearing,
        lot.inward,
        [cx - w * 0.5, cx + w * 0.5],
        [y0, y0 + d],
    );
    let Some(clipped) = k
        .overlay(&candidate, &lot.geometry, Overlay::Intersection)?
        .and_then(polygon)
    else {
        return Ok(());
    };
    let Some((size, geom)) = pick_largest_part(k, clipped, 16.0)? else {
        return Ok(());
    };
    let Some((_, geometry)) = verify_inside_lot(k, lot, size, geom)? else {
        return Ok(());
    };
    if k.distance(primary_geom, &geometry)? < 2.8 {
        return Ok(());
    }
    let entrance = xy(k.nearest_points(&pt(lot.entry), &geometry)?[1]);
    let approach = passage(lot.entry, entrance);
    if !k.relation(&lot.geometry, &approach, Predicate::Covers)? {
        return Ok(());
    }
    if site_grade(ctx.inputs.urban.height, lot.entry, &geometry)? > MAX_BUILDING_SLOPE {
        return Ok(());
    }
    ctx.out.buildings.push(Building {
        id: child(lot.id, "outbuilding"),
        lot: lot.id,
        area: area.id,
        street: lot.street,
        published_way: lot.published_way,
        geometry,
        entrance,
        approach,
        use_kind: Occupation::Warehouse,
        form: Form::Detached,
        premises_kind: Some(PremisesKind::Outbuilding),
        trade: None,
        tier: 1,
        standing,
        address_number: 0,
        floors: 1,
        capacity: 0,
        households: vec![],
        condition: (condition * 0.92).clamp(0.05, 1.0),
        culture: area.culture,
    });
    Ok(())
}

fn pick_largest_part(
    k: &dyn SpatialKernel,
    candidate: Geometry,
    min_area: f64,
) -> Result<Option<(f64, Geometry)>, String> {
    let mut best = None;
    for part in parts(candidate) {
        let size = k.area(&part)?;
        if size > min_area && best.as_ref().is_none_or(|(a, _)| size > *a) {
            best = Some((size, part));
        }
    }
    Ok(best)
}

fn verify_inside_lot(
    k: &dyn SpatialKernel,
    lot: &Holding,
    mut size: f64,
    mut geometry: Geometry,
) -> Result<Option<(f64, Geometry)>, String> {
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
    if size < 13.0 {
        return Ok(None);
    }
    Ok(Some((size, geometry)))
}

fn compute_floors(
    choice: PremisesChoice,
    area: &Neighborhood,
    c: &PremisesControls,
    dense_urban: bool,
    eff_standing: f64,
    local: Chance,
) -> u16 {
    let d = area.demand.density;
    let roll = local.unit([3.0, 0.0]);
    match choice.kind {
        PremisesKind::Outbuilding => 1,
        PremisesKind::Cottage | PremisesKind::Farmhouse => {
            if c.height >= 0.35 && roll > 0.48 {
                2
            } else {
                1
            }
        }
        PremisesKind::RowTenement => {
            let extra = (c.height * (1.2 + 2.6 * d) * (0.45 + 0.55 * roll)).round() as u16;
            (2 + extra).min(5)
        }
        PremisesKind::Manor
        | PremisesKind::CourtyardHouse
        | PremisesKind::GrandInn
        | PremisesKind::CountingHouse
        | PremisesKind::CivicHall
        | PremisesKind::Guildhall
        | PremisesKind::AcademyHall => {
            let base = if dense_urban || c.height >= 0.35 {
                2
            } else {
                1
            };
            let extra = (c.height * (0.6 + 1.4 * d) * roll).round() as u16;
            (base + extra).min(4)
        }
        PremisesKind::Townhouse
        | PremisesKind::Shopfront
        | PremisesKind::ArtisanWorkshop
        | PremisesKind::TavernInn => {
            let base = if dense_urban && c.height >= 0.32 {
                2
            } else {
                1
            };
            let extra = (c.height * (0.6 + 2.0 * d + 0.45 * eff_standing) * roll).round() as u16;
            (base + extra).min(4)
        }
        _ => {
            let extra = (c.height * (0.6 + 1.8 * d) * roll).round() as u16;
            (1 + extra).min(3)
        }
    }
}

fn compute_capacity(
    choice: PremisesChoice,
    size: f64,
    floors: u16,
    area: &Neighborhood,
    eff_standing: f64,
) -> u64 {
    let mut res_share = choice.kind.item().residential_share;
    if let Some(tr) = choice.trade {
        res_share = 0.5 * (res_share + tr.item().residential_share);
    }
    // Single-story shops/workshops hold a small back-room household; multi-story ones carry
    // full mixed-use upper-floor dwellings.
    if matches!(choice.occupation, Occupation::Shop | Occupation::Workshop) && floors <= 1 {
        res_share *= 0.40;
    }
    if res_share <= 0.01 {
        return 0;
    }
    let ws = (0.55 * area.wealth + 0.45 * eff_standing).clamp(0.0, 1.0);
    let m2_per_person = match choice.kind {
        PremisesKind::Cottage | PremisesKind::Farmhouse | PremisesKind::RowTenement => {
            8.5 + ws * 8.0
        }
        PremisesKind::Manor => 20.0 + ws * 16.0,
        PremisesKind::CourtyardHouse => 14.5 + ws * 12.0,
        _ => 12.5 + ws * 11.0,
    };
    let cap = (size * f64::from(floors) * res_share / m2_per_person).floor() as u64;
    if choice.occupation == Occupation::Home {
        cap.max(2)
    } else {
        cap
    }
}

/// Assign deterministic odd/even street addresses grouped by `published_way`,
/// ordered along the street corridor axis (odd = left side, even = right side).
pub(super) fn assign_street_addresses(buildings: &mut [Building], links: &[Link]) {
    let link_map: BTreeMap<Id, &Link> = links.iter().map(|l| (l.id, l)).collect();
    let mut by_way: BTreeMap<Id, Vec<usize>> = BTreeMap::new();
    for (idx, b) in buildings.iter().enumerate() {
        by_way.entry(b.published_way).or_default().push(idx);
    }

    for (way_id, indices) in by_way {
        let dir = corridor_direction(way_id, &indices, buildings, links);
        let mut left: Vec<(f64, Id, usize)> = Vec::new();
        let mut right: Vec<(f64, Id, usize)> = Vec::new();

        for &idx in &indices {
            let b = &buildings[idx];
            let (along, is_left) =
                project_entrance(b.entrance, link_map.get(&b.street).copied(), dir);
            if is_left {
                left.push((along, b.id, idx));
            } else {
                right.push((along, b.id, idx));
            }
        }
        left.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        right.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

        for (rank, &(_, _, idx)) in left.iter().enumerate() {
            buildings[idx].address_number = (rank as u32) * 2 + 1;
        }
        for (rank, &(_, _, idx)) in right.iter().enumerate() {
            buildings[idx].address_number = (rank as u32) * 2 + 2;
        }
    }
}

fn corridor_direction(
    way_id: Id,
    indices: &[usize],
    buildings: &[Building],
    links: &[Link],
) -> Point {
    let mut pts: Vec<Point> = Vec::new();
    for l in links {
        if l.source == Some(way_id) || l.id == way_id {
            pts.push(l.from);
            pts.push(l.to);
        }
    }
    if pts.len() < 2 {
        for &idx in indices {
            pts.push(buildings[idx].entrance);
        }
    }
    if pts.len() < 2 {
        return [1.0, 0.0];
    }
    let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in &pts {
        min_x = min_x.min(p[0]);
        max_x = max_x.max(p[0]);
        min_y = min_y.min(p[1]);
        max_y = max_y.max(p[1]);
    }
    let (dx, dy) = (max_x - min_x, max_y - min_y);
    let mut v = if dx >= dy { [1.0, 0.0] } else { [0.0, 1.0] };
    // Refine along the actual vector from the minimum-projected endpoint to maximum-projected endpoint.
    let mut lo = pts[0];
    let mut hi = pts[0];
    let (mut lo_t, mut hi_t) = (f64::INFINITY, f64::NEG_INFINITY);
    for &p in &pts {
        let t = p[0] * v[0] + p[1] * v[1];
        if t < lo_t {
            lo_t = t;
            lo = p;
        }
        if t > hi_t {
            hi_t = t;
            hi = p;
        }
    }
    let len = distance(lo, hi);
    if len > 1e-3 {
        v = [(hi[0] - lo[0]) / len, (hi[1] - lo[1]) / len];
        // Orient consistently (eastward, or northward if near vertical) for deterministic numbering.
        if v[0] < -0.15 || (v[0].abs() <= 0.15 && v[1] < 0.0) {
            v = [-v[0], -v[1]];
        }
    }
    v
}

fn project_entrance(entrance: Point, link: Option<&Link>, corridor_dir: Point) -> (f64, bool) {
    let along_corridor = entrance[0] * corridor_dir[0] + entrance[1] * corridor_dir[1];
    let Some(link) = link else {
        let cross = corridor_dir[0] * entrance[1] - corridor_dir[1] * entrance[0];
        return (along_corridor, cross >= 0.0);
    };
    let mut best_d2 = f64::INFINITY;
    let mut best_foot = link.from;
    let mut best_tan = corridor_dir;
    for (a, b) in link.segments() {
        let (sx, sy) = (b[0] - a[0], b[1] - a[1]);
        let len2 = sx * sx + sy * sy;
        if len2 < 1e-9 {
            continue;
        }
        let t = (((entrance[0] - a[0]) * sx + (entrance[1] - a[1]) * sy) / len2).clamp(0.0, 1.0);
        let foot = [a[0] + t * sx, a[1] + t * sy];
        let dx = entrance[0] - foot[0];
        let dy = entrance[1] - foot[1];
        let d2 = dx * dx + dy * dy;
        if d2 < best_d2 {
            best_d2 = d2;
            best_foot = foot;
            let len = len2.sqrt();
            let mut tan = [sx / len, sy / len];
            // Align local link tangent with the overall corridor direction so odd/even sides
            // remain consistent across multi-link curved streets.
            if tan[0] * corridor_dir[0] + tan[1] * corridor_dir[1] < 0.0 {
                tan = [-tan[0], -tan[1]];
            }
            best_tan = tan;
        }
    }
    let cross =
        best_tan[0] * (entrance[1] - best_foot[1]) - best_tan[1] * (entrance[0] - best_foot[0]);
    (along_corridor, cross >= 0.0)
}
