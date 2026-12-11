use super::*;
use crate::{
    civilization::{
        catalogues::places::{place_spec, UrbanPlaceRole, UrbanSitePreference},
        PlaceKind,
    },
    crafts::Craft,
};

/// Maximum distance (m) from dry urban ground within which a waterfront regional place
/// (e.g., Harbor or FerryLanding sited on the water edge) is snapped to the nearest dry bank.
const WATERFRONT_SNAP_M: f64 = 250.;
/// Minimum spacing (m) between hotspot POIs inside the same city.
const HOTSPOT_SPACING_M: f64 = 120.;

/// Structural kind of an intended city destination.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DestinationKind {
    /// Wonder-scale or monumental city-wide work that reserves its own footprint.
    #[default]
    MajorWork,
    /// Prominent everyday or specialized POI anchor (route/street focus, no city-scale void).
    Hotspot,
    /// Principal city park or green common.
    Park,
}

/// Construction / preservation state of a major city work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CompletionState {
    #[default]
    Standing,
    UnderConstruction,
    Ruined,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DistrictProgram {
    pub id: Id,
    pub settlement: Id,
    pub name: Option<String>,
    pub center: Point,
    pub catchment_m: f64,
    pub role: EconomicRole,
    pub social: SocialCharacter,
    pub traits: Vec<SupportedTrait>,
    pub civic_order: CivicOrder,
    pub posture: OrderPosture,
    pub demand: Demand,
    #[serde(default)]
    pub causes: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Destination {
    pub id: Id,
    pub settlement: Id,
    pub center: Point,
    pub area_m2: f64,
    #[serde(default)]
    pub kind: DestinationKind,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub influence_m: f64,
    #[serde(default)]
    pub completion: CompletionState,
    #[serde(default)]
    pub park: bool,
    pub source: Option<Id>,
    #[serde(default)]
    pub cause: String,
}
impl Destination {
    pub fn is_park(&self) -> bool {
        self.kind == DestinationKind::Park || self.park
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CityProgram {
    #[serde(default)]
    pub charters: Vec<CityCharter>,
    pub districts: Vec<DistrictProgram>,
    pub destinations: Vec<Destination>,
}
impl CityProgram {
    pub fn charter(&self, settlement: Id) -> Option<&CityCharter> {
        self.charters.iter().find(|c| c.settlement == settlement)
    }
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
    /// Dimensionless multiplier on physical city-scaled ward reach (default `1.0`).
    /// Values above `1.0` pack more wards into the same city; below `1.0` yield fewer, broader wards.
    pub catchment_scale: f64,
    /// Optional explicit author override for ward catchment in metres.
    pub catchment_m: Option<f64>,
    pub density: f64,
    pub use_mix: f64,
    pub diversity: f64,
    pub trait_prevalence: f64,
    /// Optional author lock on the city's civic order.
    pub civic_order: Option<CivicOrder>,
    /// Optional author lock on the city's practised magical craft.
    pub practised_craft: Option<Craft>,
    pub districts: Vec<DistrictRequest>,
    pub pins: Vec<DistrictProgram>,
    pub destinations: Vec<Destination>,
    pub trait_evidence: Vec<TraitEvidence>,
}
impl Default for ProgramControls {
    fn default() -> Self {
        Self {
            catchment_scale: 1.0,
            catchment_m: None,
            density: 0.58,
            use_mix: 0.65,
            diversity: 0.72,
            trait_prevalence: 0.45,
            civic_order: None,
            practised_craft: None,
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
        shares(&[c.density, c.use_mix, c.diversity, c.trait_prevalence])?;
        if !c.catchment_scale.is_finite() || c.catchment_scale <= 0. {
            return Err("Choose a positive district catchment scale".into());
        }
        if let Some(m) = c.catchment_m {
            if !m.is_finite() || m <= 0. {
                return Err("Choose a positive district catchment in metres".into());
            }
        }
        let mut result = Self::default();
        for s in &input.settlements.centers {
            let Some(body) = input.body(s)? else { continue };
            if s.census == Some(0) {
                continue;
            }
            let authored = c.pins.iter().any(|d| d.settlement == s.id)
                || c.districts.iter().any(|d| d.settlement == s.id);
            if !s.warrants_city_map() && !authored {
                continue;
            }
            let wet_parts = input.selected_water(&body)?;
            let wet = union(
                input.kernel,
                &wet_parts.into_iter().map(|(_, g)| g).collect::<Vec<_>>(),
            )?;
            let dry = match &wet {
                Some(w) => area_only(
                    input.kernel,
                    input.kernel.overlay(&body, w, Overlay::Difference)?,
                )?,
                None => Some(body),
            };
            let Some(dry) = dry else { continue };
            result.found(
                input,
                s,
                &dry,
                wet.as_ref(),
                c,
                seed,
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

    #[expect(
        clippy::too_many_arguments,
        reason = "City founding orchestrates charter, physical catchment, terrain/noise siting, and separated works/hotspots for one settlement"
    )]
    fn found(
        &mut self,
        input: &UrbanInputs<'_>,
        s: &Settlement,
        body: &Geometry,
        wet: Option<&Geometry>,
        c: &ProgramControls,
        seed: u64,
        draw: Chance,
    ) -> Result<(), String> {
        let k = input.kernel;
        let area = k.area(body)?;
        let radius = (area / std::f64::consts::PI).sqrt();
        let reach = c
            .catchment_m
            .unwrap_or_else(|| ward_reach_m(area, c.catchment_scale));
        let charter = character::charter(input, s, radius, c, seed)?;
        self.charters.push(charter.clone());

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
            self.add(input, s, &charter, reach, c, req, draw)?;
        }
        let center = if mask.covers(&point(s.center))? {
            s.center
        } else {
            xy(k.interior_position(body)?)
        };
        let area_target = area / (std::f64::consts::PI * reach.powi(2));
        let coverage = (area / k.area(&s.envelope)?.max(area)).clamp(0., 1.);
        let pop_target = s.census.map_or(area_target, |n| {
            n as f64 * coverage / (16_000. * (reach / BASE_WARD_REACH_M).powi(2))
        });
        let weight = 0.65 * area_target + 0.35 * pop_target;
        let target = weight.round().max(1.) as usize;

        let coast_pts = detect_ocean_coast(input, body, radius)?;
        let (mut eligible, site_heights) = survey_district_sites(
            input,
            body,
            (center, radius, reach),
            (wet, &coast_pts),
            target,
            draw,
        )?;

        let mut ordinal = 0;
        while self.districts.len() - first < target {
            let founded = &self.districts[first..];
            let Some(p) =
                next_district_center(founded, reach, &mut eligible, draw.nth(ordinal + 10))
            else {
                break;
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
                &charter,
                reach,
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

        let inherited_kinds =
            self.capture_destinations(input, s, body, mask.as_ref(), center, area, c)?;
        self.found_major_works(
            input,
            s,
            &charter,
            (center, area, reach),
            (wet, &coast_pts),
            &site_heights,
            &inherited_kinds,
            seed,
        )?;
        // Site parks BEFORE everyday hotspots so parks can occupy interior neighborhood,
        // waterfront, hillside, and woodland sites instead of being exiled to the outer rim.
        self.found_parks(
            input,
            s,
            first,
            (center, area, reach),
            (wet, &coast_pts),
            &site_heights,
            seed,
        )?;
        self.found_hotspots(
            input,
            s,
            first,
            &charter,
            reach,
            (wet, &coast_pts),
            &site_heights,
            seed,
        )?;
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Varied park siting reads climate/ecology ground, water/coasts, terrain sites, and existing works to place 0-3 off-center greens"
    )]
    fn found_parks(
        &mut self,
        input: &UrbanInputs<'_>,
        s: &Settlement,
        first: usize,
        (center, area, reach): (Point, f64, f64),
        (wet, coast_pts): (Option<&Geometry>, &[Point]),
        sites: &[(Point, f64, f64)],
        seed: u64,
    ) -> Result<(), String> {
        if self
            .destinations
            .iter()
            .any(|d| d.settlement == s.id && d.is_park())
            || !(self.districts.len() - first > 1 || area > 250_000.)
            || sites.is_empty()
        {
            return Ok(());
        }
        let g_center = (input.ground)(center)?;
        let mean_green: f64 = self.districts[first..]
            .iter()
            .map(|d| d.demand.green)
            .sum::<f64>()
            / (self.districts.len() - first).max(1) as f64;
        let climate_green = (1.0
            - 0.65 * (g_center.aridity - 0.45).max(0.0)
            - 0.45 * ((4.0 - g_center.mean_temp_c) / 16.0).clamp(0.0, 1.0))
        .clamp(0.15, 1.15);
        let draw = Chance::for_seed(seed, "city parks").about(&s.id.to_bytes());
        let expected_parks =
            ((0.35 + 2.2 * mean_green + 0.55 * g_center.woodland) * climate_green).clamp(0.0, 2.8);
        let base_count = expected_parks.floor() as usize
            + usize::from(draw.unit([0., 1.]) < expected_parks.fract());
        // Larger temperate cities carry 1-3 varied parks; arid/tundra or cramped cities can have 0.
        let count = base_count.min(3);
        if count == 0 {
            return Ok(());
        }
        let min_sep = (reach * 0.45).max(180.);
        let core_clear = (reach * 0.28).max(130.);
        let k = input.kernel;
        for slot in 0..count {
            let slot_draw = draw.nth(slot as i32 + 1);
            let mut best: Option<(Point, f64)> = None;
            for &(p, h, margin) in sites {
                if distance(p, center) < core_clear {
                    continue;
                }
                if self
                    .destinations
                    .iter()
                    .any(|d| d.settlement == s.id && distance(d.center, p) < min_sep)
                {
                    continue;
                }
                let g = (input.ground)(p)?;
                let water_bonus = waterfront_bonus(k, p, wet, coast_pts, reach)?;
                let center_h = (input.height)(center)?;
                let relief_bonus = ((h - center_h).abs() / 45.).min(1.0) * 0.55;
                // Reward well-seated interior ground (`margin`) alongside woodlands, waterfronts,
                // wetlands, and hillsides so parks sit naturally inside wards instead of glued to the rim.
                let score = 0.75 * g.woodland
                    + 0.65 * g.wetness
                    + 0.50 * g.fertility
                    + 0.75 * water_bonus
                    + relief_bonus
                    + 0.55 * margin.min(0.85)
                    + 0.50 * slot_draw.unit(p);
                if best.is_none_or(|(_, b)| score > b) {
                    best = Some((p, score));
                }
            }
            let Some((p, _)) = best else {
                break;
            };
            let role_weight = if count == 1 {
                1.0
            } else if slot == 0 {
                1.20
            } else {
                0.62
            };
            let share = ((0.0085 + 0.011 * mean_green + 0.005 * slot_draw.unit([2., 3.]))
                * climate_green
                * role_weight
                / (count as f64).powf(0.45))
            .clamp(0.004, 0.022);
            self.destinations.push(Destination {
                id: child(s.id, &format!("city green {slot}")),
                settlement: s.id,
                center: p,
                area_m2: (area * share).max(18_000.),
                kind: DestinationKind::Park,
                label: if slot == 0 {
                    "city-common".into()
                } else {
                    "ward-green".into()
                },
                influence_m: (reach * 0.42).max(140.),
                completion: CompletionState::Standing,
                park: true,
                source: None,
                cause: "site-shaped urban green space".into(),
            });
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Capturing regional places validates dry ground, snaps water-edge harbors to dry banks, and applies city-scale sizing"
    )]
    fn capture_destinations(
        &mut self,
        input: &UrbanInputs<'_>,
        s: &Settlement,
        body: &Geometry,
        mask: &dyn atlas_map::spatial::AreaMask,
        center: Point,
        body_area: f64,
        c: &ProgramControls,
    ) -> Result<Vec<PlaceKind>, String> {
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
            let mut d = req.clone();
            if d.park {
                d.kind = DestinationKind::Park;
            } else if d.kind == DestinationKind::Park {
                d.park = true;
            }
            self.destinations.push(d);
        }
        let mut inherited_works = Vec::new();
        let dev = s.development.clamp(0., 1.);
        for place in input.places.sites.iter().filter(|p| p.settlement == s.id) {
            let spec = place_spec(place.kind);
            let kind = match spec.urban_role {
                UrbanPlaceRole::Outskirt => continue,
                UrbanPlaceRole::MajorWork => DestinationKind::MajorWork,
                UrbanPlaceRole::Hotspot => DestinationKind::Hotspot,
            };
            let Some(site_center) =
                resolve_place_site(k, body, mask, center, place.center, spec.site_preference)?
            else {
                continue;
            };
            let [lo, hi] = spec.urban_area_m2;
            let raw_area = lo + (hi - lo) * dev;
            let area_m2 = if kind == DestinationKind::MajorWork {
                inherited_works.push(place.kind);
                raw_area.min((body_area * MAX_WORK_BODY_SHARE).max(lo * 0.5))
            } else {
                raw_area
            };
            let completion = if place.condition < 0.35 {
                CompletionState::Ruined
            } else if place.condition < 0.60 {
                CompletionState::UnderConstruction
            } else {
                CompletionState::Standing
            };
            let cause = if place.purpose.is_empty() {
                format!("inherited {}", spec.name)
            } else {
                format!("inherited {} ({})", spec.name, place.purpose)
            };
            self.destinations.push(Destination {
                id: child(place.id, "city reservation"),
                settlement: s.id,
                center: site_center,
                area_m2,
                kind,
                label: place.name.clone().unwrap_or_else(|| spec.name.to_string()),
                influence_m: spec.urban_influence_m,
                completion,
                park: false,
                source: Some(place.id),
                cause,
            });
        }
        Ok(inherited_works)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Founding city-scale major works deduplicates against inherited places, respects population bands, and sites by terrain/water preference"
    )]
    fn found_major_works(
        &mut self,
        input: &UrbanInputs<'_>,
        s: &Settlement,
        charter: &CityCharter,
        (center, body_area, reach): (Point, f64, f64),
        (wet, coast_pts): (Option<&Geometry>, &[Point]),
        sites: &[(Point, f64, f64)],
        inherited_kinds: &[PlaceKind],
        seed: u64,
    ) -> Result<(), String> {
        let Some(census) = s.census else {
            return Ok(());
        };
        let has_water = wet.is_some() || !coast_pts.is_empty();
        let existing_works = self
            .destinations
            .iter()
            .filter(|d| d.settlement == s.id && d.kind == DestinationKind::MajorWork)
            .count();
        let expected = expected_major_works(census);
        let remaining = (expected - existing_works as f64).max(0.);
        if remaining <= 0. || sites.is_empty() {
            return Ok(());
        }
        let work_draw = Chance::for_seed(seed, "city major works").about(&s.id.to_bytes());
        let extra =
            remaining.floor() as usize + usize::from(work_draw.unit([1., 0.]) < remaining.fract());
        if extra == 0 {
            return Ok(());
        }
        let dev = s.development.clamp(0., 1.);
        let min_sep = (reach * 0.35).max(160.);
        let mut chosen_kinds: Vec<UrbanWorkKind> = Vec::new();
        for slot in 0..extra {
            let slot_draw = work_draw.nth(slot as i32 + 1);
            let eligible_works: Vec<&UrbanWorkSpec> = URBAN_WORKS
                .iter()
                .filter(|spec| {
                    !chosen_kinds.contains(&spec.kind)
                        && (!spec.requires_water || has_water)
                        && (!spec.requires_craft || charter.practised_craft.is_some())
                        && !work_duplicates_inherited(spec.kind, inherited_kinds)
                })
                .collect();
            let Some(spec) = slot_draw.weighted(
                eligible_works,
                |spec| [spec.kind as u8 as f64, slot as f64],
                |spec| {
                    let order_match = if spec.orders.contains(&charter.civic_order) {
                        2.2
                    } else {
                        0.
                    };
                    let craft_match = if spec.requires_craft { 1.5 } else { 0. };
                    1.0 + order_match + craft_match
                },
            ) else {
                break;
            };
            let Some(p) = site_for_preference(
                input,
                spec.site_preference,
                center,
                (wet, coast_pts),
                sites,
                (&self.destinations, s.id),
                (min_sep, None),
                slot_draw,
            )?
            else {
                continue;
            };
            chosen_kinds.push(spec.kind);
            let [lo, hi] = spec.area_m2;
            let area_m2 =
                (lo + (hi - lo) * dev).min((body_area * MAX_WORK_BODY_SHARE).max(lo * 0.5));
            let state_u = slot_draw.unit([3., 1.]);
            let completion = if state_u < RUINED_WORK_SHARE {
                CompletionState::Ruined
            } else if state_u < RUINED_WORK_SHARE + UNDER_CONSTRUCTION_SHARE {
                CompletionState::UnderConstruction
            } else {
                CompletionState::Standing
            };
            self.destinations.push(Destination {
                id: child(s.id, &format!("major work {}", spec.label)),
                settlement: s.id,
                center: p,
                area_m2,
                kind: DestinationKind::MajorWork,
                label: spec.label.into(),
                influence_m: spec.influence_m,
                completion,
                park: false,
                source: None,
                cause: format!(
                    "city {} under {}",
                    spec.label,
                    civic_order_spec(charter.civic_order).label
                ),
            });
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Founding district hotspot POIs assigns 1-2 role- and craft-aligned focal anchors per ward without carving voids"
    )]
    fn found_hotspots(
        &mut self,
        input: &UrbanInputs<'_>,
        s: &Settlement,
        first_district: usize,
        charter: &CityCharter,
        reach: f64,
        (wet, coast_pts): (Option<&Geometry>, &[Point]),
        sites: &[(Point, f64, f64)],
        seed: u64,
    ) -> Result<(), String> {
        if sites.is_empty() {
            return Ok(());
        }
        let has_water = wet.is_some() || !coast_pts.is_empty();
        let dev = s.development.clamp(0., 1.);
        let districts: Vec<DistrictProgram> = self.districts[first_district..].to_vec();
        let base_draw = Chance::for_seed(seed, "district hotspots").about(&s.id.to_bytes());
        for d in &districts {
            let d_draw = base_draw.about(&d.id.to_bytes());
            let count =
                1 + usize::from(d_draw.unit([0., 0.]) < 0.45 * (0.5 + d.demand.trade.min(1.)));
            let mut used_kinds: Vec<HotspotKind> = Vec::new();
            for slot in 0..count {
                let slot_draw = d_draw.nth(slot as i32 + 1);
                let pool: Vec<&HotspotSpec> = HOTSPOT_SPECS
                    .iter()
                    .filter(|spec| {
                        !used_kinds.contains(&spec.kind)
                            && (!spec.requires_craft || charter.practised_craft.is_some())
                            && (spec.site_preference != UrbanSitePreference::Waterfront
                                || has_water)
                    })
                    .collect();
                let Some(spec) = slot_draw.weighted(
                    pool,
                    |spec| [spec.kind as u8 as f64, slot as f64],
                    |spec| {
                        let role_match = if spec.roles.contains(&d.role) {
                            2.4
                        } else {
                            0.
                        };
                        let craft_match = if spec.requires_craft { 1.6 } else { 0. };
                        0.25 + role_match + craft_match
                    },
                ) else {
                    break;
                };
                let Some(p) = site_for_preference(
                    input,
                    spec.site_preference,
                    d.center,
                    (wet, coast_pts),
                    sites,
                    (&self.destinations, s.id),
                    (HOTSPOT_SPACING_M, Some((d.center, reach * 0.85))),
                    slot_draw,
                )?
                else {
                    continue;
                };
                used_kinds.push(spec.kind);
                let [lo, hi] = spec.area_m2;
                self.destinations.push(Destination {
                    id: child(d.id, &format!("hotspot {}", spec.label)),
                    settlement: s.id,
                    center: p,
                    area_m2: lo + (hi - lo) * dev,
                    kind: DestinationKind::Hotspot,
                    label: spec.label.into(),
                    influence_m: spec.influence_m,
                    completion: CompletionState::Standing,
                    park: false,
                    source: Some(d.id),
                    cause: format!(
                        "{} serving {} district",
                        spec.label,
                        economic_role_spec(d.role).label
                    ),
                });
            }
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Adding one district composes character, orthogonal civic posture, and European mixed-use demand"
    )]
    fn add(
        &mut self,
        input: &UrbanInputs<'_>,
        s: &Settlement,
        charter: &CityCharter,
        reach: f64,
        c: &ProgramControls,
        req: &DistrictRequest,
        draw: Chance,
    ) -> Result<(), String> {
        let resolved = character::character(
            input,
            s,
            req.center,
            charter,
            reach,
            c,
            &self.districts,
            draw.about(&req.id.to_bytes()),
        )?;
        let ground = (input.ground)(req.center)?;
        let role = req.role.unwrap_or(resolved.role);
        let social = req.social.unwrap_or(resolved.social);
        self.districts.push(DistrictProgram {
            id: req.id,
            settlement: s.id,
            name: req.name.clone(),
            center: req.center,
            catchment_m: reach,
            role,
            social,
            demand: Demand::compose(
                role,
                social,
                &resolved.traits,
                charter,
                ground,
                (c.density, c.use_mix),
            ),
            traits: resolved.traits,
            civic_order: charter.civic_order,
            posture: charter.posture,
            causes: resolved.causes,
        });
        Ok(())
    }

    pub fn features(&self) -> Vec<ProcessFeature> {
        let mut out: Vec<_> = self
            .districts
            .iter()
            .map(|d| {
                let mut attrs = json!(d);
                if let (Some(map), Some(ch)) = (attrs.as_object_mut(), self.charter(d.settlement)) {
                    map.insert("charter".into(), json!(ch));
                }
                feature(
                    child(d.id, "program anchor"),
                    "settlements",
                    "district-program",
                    point(d.center),
                    attrs,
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

type SurveyedSites = (Vec<(Point, f64)>, Vec<(Point, f64, f64)>);

/// Detect ocean/sea shoreline samples around `body` where `height <= 0.0`, so coastal
/// cities recognize waterfronts even when no river reach is present.
fn detect_ocean_coast(
    input: &UrbanInputs<'_>,
    body: &Geometry,
    radius: f64,
) -> Result<Vec<Point>, String> {
    let bounds = input.kernel.bounds(body)?;
    let cx = 0.5 * (bounds.0 + bounds.2);
    let cy = 0.5 * (bounds.1 + bounds.3);
    let mut coast = Vec::new();
    for ring in [0.75, 1.05, 1.35] {
        let r = radius * ring;
        for i in 0..24 {
            let a = std::f64::consts::TAU * i as f64 / 24.0;
            let p = [cx + r * a.cos(), cy + r * a.sin()];
            if (input.height)(p)? <= 0.0 {
                coast.push(p);
            }
        }
    }
    Ok(coast)
}

fn waterfront_bonus(
    k: &dyn SpatialKernel,
    p: Point,
    wet: Option<&Geometry>,
    coast_pts: &[Point],
    reach: f64,
) -> Result<f64, String> {
    let mut best = f64::INFINITY;
    if let Some(w) = wet {
        best = best.min(k.distance(&point(p), w)?);
    }
    for &c in coast_pts {
        best = best.min(distance(p, c));
    }
    if best.is_finite() {
        Ok((1. - best / (reach * 0.55)).max(0.))
    } else {
        Ok(0.)
    }
}

fn survey_district_sites(
    input: &UrbanInputs<'_>,
    body: &Geometry,
    (center, radius, reach): (Point, f64, f64),
    (wet, coast_pts): (Option<&Geometry>, &[Point]),
    target: usize,
    draw: Chance,
) -> Result<SurveyedSites, String> {
    let k = input.kernel;
    let sites = survey(input, body, target.saturating_mul(20).max(32), draw)?;
    let edge = k.boundary(body)?.ok_or("City body needs an exterior")?;
    let center_h = (input.height)(center)?;
    let siting_noise = draw
        .about(b"district siting")
        .noise((radius * 0.42).max(120.), 3);
    let mut eligible = Vec::with_capacity(sites.len());
    let mut site_heights = Vec::with_capacity(sites.len());
    for p in sites {
        let h = (input.height)(p)?;
        if h <= 0.0 {
            continue;
        }
        let margin = (k.distance(&point(p), &edge)? / reach).min(1.);
        site_heights.push((p, h, margin));
        let g = (input.ground)(p)?;
        let relief = (h - center_h).abs() / distance(p, center).max(1.);
        let support = input.settlements.intensity(p).clamp(0., 1.);
        let core_bias = 0.65 + 0.35 * support;
        let mut approach_bonus = 0_f64;
        for way in &input.ways.segments {
            let d = k.distance(&point(p), &way.geometry)?;
            approach_bonus = approach_bonus.max(0.35 * (1. - d / (reach * 0.65)).max(0.));
        }
        let water_bonus = 0.32 * waterfront_bonus(k, p, wet, coast_pts, reach)?;
        let ground_fit = 1.0 / (1.0 + 1.8 * g.wetness + 2.0 * g.hazard);
        let noise_factor = (1.0 + 0.38 * siting_noise.signed(p)).max(0.35);
        let score = (0.30 + 0.75 * margin)
            * core_bias
            * (1. + approach_bonus + water_bonus)
            * ground_fit
            * noise_factor
            / (1. + 3. * relief);
        eligible.push((p, score));
    }
    Ok((eligible, site_heights))
}

/// Site districts as an organic neighborhood mosaic anchored to real physical/historical
/// nuclei (waterfronts, crossings, road bends, dry shoulders) — never forcing District #0
/// onto the geometric center with a radial farthest-point wedge ring.
fn next_district_center(
    founded: &[DistrictProgram],
    reach: f64,
    eligible: &mut Vec<(Point, f64)>,
    draw: Chance,
) -> Option<Point> {
    if eligible.is_empty() {
        return None;
    }
    let best = if founded.is_empty() {
        eligible
            .iter()
            .enumerate()
            .map(|(i, (p, w))| (i, w * (0.82 + 0.36 * draw.unit(*p))))
            .max_by(|a, b| a.1.total_cmp(&b.1))?
    } else {
        let min_gap = reach * 0.45;
        eligible
            .iter()
            .enumerate()
            .map(|(i, (p, w))| {
                let nearest = founded
                    .iter()
                    .map(|d| distance(*p, d.center))
                    .fold(f64::INFINITY, f64::min);
                // Sub-linear distance weighting avoids pushing every later ward onto a uniform perimeter ring.
                let crowd = if nearest < min_gap {
                    (nearest / min_gap).powi(2) * 0.35
                } else {
                    (nearest / reach.max(1.)).powf(0.62)
                };
                (i, crowd * w * (0.78 + 0.44 * draw.unit(*p)))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))?
    };
    if best.1 < 0.005 {
        return None;
    }
    Some(eligible.swap_remove(best.0).0)
}

fn resolve_place_site(
    k: &dyn SpatialKernel,
    body: &Geometry,
    mask: &dyn atlas_map::spatial::AreaMask,
    center: Point,
    place_center: Point,
    pref: UrbanSitePreference,
) -> Result<Option<Point>, String> {
    if mask.covers(&point(place_center))? {
        return Ok(Some(place_center));
    }
    if pref != UrbanSitePreference::Waterfront
        || k.distance(body, &point(place_center))? > WATERFRONT_SNAP_M
    {
        return Ok(None);
    }
    let bank = xy(k.nearest_points(body, &point(place_center))?[0]);
    if mask.covers(&point(bank))? {
        return Ok(Some(bank));
    }
    let dx = center[0] - bank[0];
    let dy = center[1] - bank[1];
    let len = dx.hypot(dy).max(1.);
    let nudged = [bank[0] + dx / len, bank[1] + dy / len];
    Ok(mask.covers(&point(nudged))?.then_some(nudged))
}

fn work_duplicates_inherited(work: UrbanWorkKind, inherited: &[PlaceKind]) -> bool {
    match work {
        UrbanWorkKind::GrandPalace => inherited.contains(&PlaceKind::Palace),
        UrbanWorkKind::Citadel => inherited.contains(&PlaceKind::Fortress),
        UrbanWorkKind::GrandHarbor => inherited.contains(&PlaceKind::Harbor),
        UrbanWorkKind::Cathedral => {
            inherited.contains(&PlaceKind::Temple) || inherited.contains(&PlaceKind::Sanctuary)
        }
        UrbanWorkKind::GreatLibrary => inherited.contains(&PlaceKind::Academy),
        UrbanWorkKind::Colossus | UrbanWorkKind::ArcaneSanctum => false,
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Siting selects a seeded-varied dry site matching UrbanSitePreference, coastal/river water, and separation from existing destinations"
)]
fn site_for_preference(
    input: &UrbanInputs<'_>,
    pref: UrbanSitePreference,
    anchor: Point,
    water_ctx: (Option<&Geometry>, &[Point]),
    sites: &[(Point, f64, f64)],
    (existing, settlement): (&[Destination], Id),
    (min_sep, within): (f64, Option<(Point, f64)>),
    draw: Chance,
) -> Result<Option<Point>, String> {
    let mut best: Option<(Point, f64)> = None;
    for &(p, h, margin) in sites {
        if let Some((origin, max_d)) = within {
            if distance(p, origin) > max_d {
                continue;
            }
        }
        if existing
            .iter()
            .any(|d| d.settlement == settlement && distance(d.center, p) < min_sep)
        {
            continue;
        }
        let score = score_site_preference(input, pref, anchor, water_ctx, (p, h, margin), draw)?;
        if best.is_none_or(|(_, s)| score > s) {
            best = Some((p, score));
        }
    }
    Ok(best.map(|(p, _)| p))
}

fn score_site_preference(
    input: &UrbanInputs<'_>,
    pref: UrbanSitePreference,
    anchor: Point,
    (wet, coast_pts): (Option<&Geometry>, &[Point]),
    (p, h, margin): (Point, f64, f64),
    draw: Chance,
) -> Result<f64, String> {
    let k = input.kernel;
    let g = (input.ground)(p)?;
    let hazard_pen = 120. * g.hazard + 80. * g.wetness;
    let base = match pref {
        UrbanSitePreference::HighGround => h + 15. * margin.min(0.6) - hazard_pen * 0.25,
        UrbanSitePreference::Waterfront => {
            let mut dist = f64::INFINITY;
            if let Some(w) = wet {
                dist = dist.min(k.distance(&point(p), w)?);
            }
            for &c in coast_pts {
                dist = dist.min(distance(p, c));
            }
            if dist.is_finite() {
                -dist
            } else {
                -distance(p, anchor)
            }
        }
        UrbanSitePreference::Central => -distance(p, anchor) + 120. * margin.min(0.5) - hazard_pen,
        UrbanSitePreference::Edge => {
            let mut road_near = 0_f64;
            for way in &input.ways.segments {
                let d = k.distance(&point(p), &way.geometry)?;
                road_near = road_near.max(250. / (1. + d / 120.));
            }
            road_near - (margin - 0.25).abs() * 300. - distance(p, anchor) * 0.2 - hazard_pen
        }
    };
    let jitter = match pref {
        UrbanSitePreference::HighGround => 18. * draw.unit(p),
        _ => 110. * draw.unit(p),
    };
    Ok(base + jitter)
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
