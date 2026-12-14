//! Progressive volcanic province, edifice, caldera, and fracture-vent resolution built on the
//! four-pillar [`crate::resolution`] library (ADR 0030).
//!
//! Follows the 5-section reference pattern of [`crate::hydrology::waterfalls`]:
//! 1. **Persisted domain payload (`SubjectSet<VolcanicDomain>`):** Physical volcanic parameters live
//!    on `D` while cross-scale `place_id`, `CarrierAnchor`, `RoleSet` (`Locus`, `Body` apron with
//!    `parent_baked`, geothermal `Influence`, `DistributionRole`), `Salience`, and `PartOf`
//!    relations live on [`Subject<D>`] in `ByteStore`.
//! 2. **Continuous scale derivation (`ScaleContext`):** Spacing, fracture sampling, vent floors,
//!    and complex decomposition thresholds derive continuously from `scale.spacing_m` and
//!    `scale.finest_m`.
//! 3. **Network discovery (`organize_on_network`):** Independent volcanic centers and fissure rows
//!    localize along volcanic corridors and tectonic fault belts with junction boosting and
//!    anisotropic along-strike vs. cross-strike competition after `WholePopulation` giant
//!    discounting.
//! 4. **Multi-scale reconciliation & decomposition (`refine_subjects`):** Captures off-map parent
//!    volcanoes by apron + thermal `Influence` bounds, suppresses macro relief double-application
//!    via `parent_baked`, and decomposes open calderas/edifices into `PartOf` interior domes,
//!    summit craters, rim cones, and fracture-aligned flank vents.
//! 5. **Physical realization (`sculpt_edifice_form`, `sculpt_sub_edifice_form`):** Emits real
//!    terrain-deforming [`Form`]s for newly discovered vents and constituents without duplicating
//!    or mutating inherited parent edifices.
use super::edifice_form::{footprint, oval, EdificeGround, Footing, Vent};
use super::*;
use crate::{
    chance::Chance,
    continents::polygons,
    resolution::{
        organize_on_network, refine_subjects, sculpt_edifice_form, sculpt_sub_edifice_form,
        Authority, Body, BodyZone, Candidate, CarrierAnchor, CarrierLookup, DistributionRole,
        EdificeProfile, Influence, NetworkOrganizeSpec, NetworkSegment, Occupied,
        PopulationAccounting, ProgressiveSpec, RoleSet, Salience, SemanticRelation, Subject,
        SubjectSet,
    },
    scale::ScaleContext,
    spatial::{contains, intersects, trace_paths, xy, Point},
    store::geometry_bounds,
    structure::{BeltKind, Corridor, Crust, Structure},
};
use atlas_map::{spatial::SpatialKernel, Bounds, Geometry, Id, Position};
use atlas_publication::identity::Lineage;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    f64::consts::PI,
    sync::Arc,
};

// ---------------------------------------------------------------------------
// 1. Persisted Domain Payload (`SubjectSet<VolcanicDomain>`)
// ---------------------------------------------------------------------------

/// Domain-specific physical state persisted in [`Landforms::volcanics`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VolcanicDomain {
    pub shape: Shape,
    pub radius_m: f64,
    pub elongation: f64,
    pub height_m: f64,
    pub bearing_rad: f64,
    pub asymmetry: f64,
    pub flat_floor_share: f64,
    pub wall_steepness: f64,
    pub polarity: f64,
    pub last_eruption_years: f64,
    pub thermal_power: f64,
    #[serde(default)]
    pub is_belt: bool,
}

impl VolcanicDomain {
    fn from_form(f: &Form) -> Self {
        let radius_m = 0.5 * f.width.max(f.length * 0.5).max(10.);
        let elongation = (f.length / f.width.max(1.)).clamp(0.8, 3.0);
        let (last_eruption_years, flat_floor_share, wall_steepness, polarity) = match &f.framework {
            Some(Framework::Edifice {
                summit,
                last_eruption_years,
                ..
            }) => (
                *last_eruption_years,
                (1. - *summit).clamp(0., 0.8),
                0.62,
                1.,
            ),
            Some(Framework::Sculpted {
                polarity,
                wall,
                flat,
                ..
            }) => (2_500., *flat, *wall, *polarity),
            _ => (
                15_000.,
                if f.kind == Shape::Caldera { 0.45 } else { 0.12 },
                0.58,
                1.,
            ),
        };
        let thermal_power = thermal_power_from_age(f.kind, last_eruption_years);
        Self {
            shape: f.kind,
            radius_m,
            elongation,
            height_m: f.height,
            bearing_rad: f.bearing,
            asymmetry: f.asymmetry,
            flat_floor_share,
            wall_steepness,
            polarity,
            last_eruption_years,
            thermal_power,
            is_belt: false,
        }
    }

    fn belt(bearing_rad: f64, characteristic_m: f64) -> Self {
        Self {
            shape: Shape::Volcano,
            radius_m: characteristic_m,
            elongation: 1.0,
            height_m: 0.,
            bearing_rad,
            asymmetry: 0.,
            flat_floor_share: 0.,
            wall_steepness: 0.5,
            polarity: 1.,
            last_eruption_years: 2_000.,
            thermal_power: 0.,
            is_belt: true,
        }
    }

    fn to_edifice_profile(
        &self,
        id: Id,
        center: Point,
        pinned: bool,
        parent_baked: bool,
    ) -> EdificeProfile {
        EdificeProfile {
            id,
            center,
            kind: self.shape,
            radius_m: self.radius_m,
            elongation: self.elongation,
            height_m: self.height_m,
            bearing_rad: self.bearing_rad,
            asymmetry: self.asymmetry,
            flat_floor_share: self.flat_floor_share,
            wall_steepness: self.wall_steepness,
            polarity: self.polarity,
            last_eruption_years: self.last_eruption_years,
            pinned,
            parent_baked,
        }
    }

    /// Physical share counted against a volcanic belt's `WholePopulation` edifice budget.
    fn population_weight(&self) -> f64 {
        if self.is_belt {
            return 0.;
        }
        match self.shape {
            Shape::Caldera => 2.2,
            Shape::ShieldVolcano => 1.8,
            Shape::Volcano => 1.4,
            Shape::CinderCone => 0.45,
            _ => 0.25,
        }
    }
}

/// Inputs for one scale-invariant volcanic resolution pass.
pub struct VolcanicContext<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub structure: &'a Structure,
    pub coasts: Option<&'a crate::continents::CoastIndex>,
    pub boundary: Option<&'a crate::spatial::Boundary>,
    pub parent: Option<&'a SubjectSet<VolcanicDomain>>,
    pub parent_baked_relief: bool,
    pub lineage: Lineage,
    pub scale: ScaleContext,
    pub seed: u64,
    pub controls: FormControls,
}

// ---------------------------------------------------------------------------
// 2. Continuous Scale Parameters from `ScaleContext`
// ---------------------------------------------------------------------------

struct VolcanicScaleParams {
    scale: ScaleContext,
    sample_step_m: f64,
    along_strike_spacing_m: f64,
    cross_strike_spacing_m: f64,
    min_vent_radius_m: f64,
    max_new_radius_m: f64,
    decompose_min_radius_m: f64,
    discovery_floor: f64,
    landmark_magnitude: f64,
    prominence_factor: f64,
}

impl VolcanicScaleParams {
    fn of(scale: ScaleContext, controls: FormControls) -> Self {
        let s = scale.spacing_m.max(1.);
        let f = scale.finest_m.max(1.);
        let along_strike_spacing_m = (3.4 * s).max(240.);
        let cross_strike_spacing_m = 2.2 * along_strike_spacing_m;
        let min_vent_radius_m = (1.6 * f).max(28.);
        let max_new_radius_m = (0.14 * scale.span_m).max(min_vent_radius_m * 2.5);
        Self {
            scale,
            sample_step_m: (0.75 * f).max(24.),
            along_strike_spacing_m,
            cross_strike_spacing_m,
            min_vent_radius_m,
            max_new_radius_m,
            decompose_min_radius_m: (4.5 * f).max(220.),
            discovery_floor: 0.30,
            landmark_magnitude: 1.15,
            prominence_factor: (controls.prominence / FormControls::default().prominence)
                .max(0.25)
                .sqrt(),
        }
    }
}

// ---------------------------------------------------------------------------
// 3–5. Discovery, Reconciliation, Decomposition, and Physical Realization
// ---------------------------------------------------------------------------

impl Landforms {
    /// Query the strongest volcanic geothermal influence at `p` across all volcanic subjects
    /// (including off-map inherited parent volcanoes whose `Influence` reaches into this map).
    pub fn volcanic_thermal_at(&self, p: Point) -> Option<(Id, f64)> {
        let query = Bounds(p[0], p[1], p[0], p[1]);
        let subjects = self.volcanics.query(query).ok()?;
        let mut best: Option<(Id, f64)> = None;
        for subj in subjects {
            if subj.domain.is_belt {
                continue;
            }
            let heat = subj
                .roles
                .influences
                .iter()
                .map(|inf| inf.weight_at(p))
                .fold(0.0_f64, f64::max);
            if heat > 0.02 && best.is_none_or(|(_, bh)| heat > bh) {
                best = Some((subj.place_id, heat));
            }
        }
        best
    }

    /// Look up persisted multiscale metadata for a volcanic landform by its `Form.id` / `place_id`.
    pub fn volcanic_subject(&self, id: Id) -> Option<Subject<VolcanicDomain>> {
        self.volcanics.get(id).ok().flatten()
    }

    /// Return all persisted volcanic subjects (including off-map parent aprons/influences).
    pub fn volcanic_subjects(&self) -> Vec<Subject<VolcanicDomain>> {
        self.volcanics.all().unwrap_or_default()
    }

    /// Progressively resolve volcanic belts, edifices, calderas, and fracture-aligned flank vents
    /// at the current map's [`ScaleContext`].
    pub fn resolve_volcanics(&mut self, ctx: VolcanicContext<'_>) -> Result<(), String> {
        let params = VolcanicScaleParams::of(ctx.scale, ctx.controls);
        let footprints = Footprints::of(&ctx);

        // Root pass (no parent volcanic SubjectSet): seed macro volcanic forms and volcanic
        // province/belt WholePopulation envelopes from the forms already constructed.
        let Some(parent_set) = ctx.parent else {
            self.volcanics =
                seed_root_volcanics(ctx.kernel, &self.forms, ctx.structure, &params, &footprints)?;
            return Ok(());
        };

        // Slice parent volcanics (automatically capturing off-map giants whose Body apron or
        // geothermal Influence reaches into `ctx.scale.frame`).
        let mut incoming_parent = parent_set.query(ctx.scale.frame)?;
        if incoming_parent.is_empty() {
            // Legacy/parentless fallback: seed from inherited volcanic forms in `self.forms`.
            let fallback =
                seed_root_volcanics(ctx.kernel, &self.forms, ctx.structure, &params, &footprints)?;
            incoming_parent = fallback.query(ctx.scale.frame)?;
        }

        // Mark inherited macro edifices as `parent_baked` when parent elevation is baked into
        // `BakedParent` (or keep existing inherited `Form`s intact on regional maps) so macro
        // relief is never double-applied.
        for subj in &mut incoming_parent {
            if !subj.domain.is_belt {
                if let Some(body) = &mut subj.roles.body {
                    body.parent_baked |= ctx.parent_baked_relief;
                }
            }
        }
        let prepared_parent = SubjectSet::from_subjects(incoming_parent.clone());

        // Index inherited giants and volcanic belt envelopes for fracture network discovery and
        // `WholePopulation` accounting.
        let mut inherited_giants: Vec<Subject<VolcanicDomain>> = Vec::new();
        let mut belt_envelopes: Vec<Subject<VolcanicDomain>> = Vec::new();
        let mut body_index: BTreeMap<Id, (Point, f64, Geometry)> = BTreeMap::new();
        let mut existing_ids: BTreeSet<Id> = self.forms.iter().map(|f| f.id).collect();

        for subj in &incoming_parent {
            if subj.domain.is_belt {
                belt_envelopes.push(subj.clone());
                continue;
            }
            let is_part = subj
                .relations
                .iter()
                .any(|r| matches!(r, SemanticRelation::PartOf { .. }));
            if !is_part {
                if let Some(body) = &subj.roles.body {
                    body_index.insert(
                        subj.place_id,
                        (
                            subj.locus_point(),
                            body.characteristic_m,
                            body.geometry.clone(),
                        ),
                    );
                }
                inherited_giants.push(subj.clone());
            }
        }

        // Also register any authored/pinned volcanic forms newly present on this map.
        let authored: Vec<Subject<VolcanicDomain>> = self
            .forms
            .iter()
            .filter(|f| f.pinned && is_edifice_shape(f.kind))
            .map(|f| form_to_subject(f, params.scale.spacing_m, false, &footprints))
            .collect();

        // Stage 3: Independent regional fracture/fault discovery outside existing giant aprons,
        // governed by `WholePopulation` belt remainders and anisotropic `organize_on_network`.
        let candidates =
            discover_belt_fracture_candidates(&ctx, &params, &inherited_giants, &belt_envelopes)?;

        // Stage 4: Multi-scale reconciliation + `PartOf` decomposition (caldera domes/rim cones
        // and fracture-aligned flank vents via `organize_on_network` on radial rifts).
        let body_lookup = |hid: Id| body_index.get(&hid).cloned();
        let retained_mag = |s: &Subject<VolcanicDomain>| s.domain.population_weight();
        let ctx_ref = &ctx;
        let decompose_fn = |whole: &Subject<VolcanicDomain>, scale: ScaleContext| {
            decompose_volcanic_complex(whole, scale, &params, ctx_ref)
        };
        let merge_fn = |prev: &Subject<VolcanicDomain>, cand: &Candidate<VolcanicDomain>| {
            (
                prev.kind.clone(),
                prev.domain.clone().merged_with(&cand.domain),
            )
        };

        let prog_spec = ProgressiveSpec {
            lineage: ctx.lineage,
            scale: ctx.scale,
            tag: "volcanic",
            carriers: CarrierLookup {
                course: None,
                body: Some(&body_lookup),
            },
            landmark_magnitude: params.landmark_magnitude,
            discovery_floor: params.discovery_floor,
            course_pad_frac: 0.05,
            merge_domain: Some(&merge_fn),
            retained_magnitude: Some(&retained_mag),
            decompose: Some(&decompose_fn),
        };

        let outcome = refine_subjects(
            ctx.kernel,
            Some(&prepared_parent),
            authored,
            candidates,
            &prog_spec,
        )?;

        // Stage 5: Realize physical `Form` relief for newly discovered vents and `PartOf`
        // constituents while strictly skipping `parent_baked` and already-present parent forms.
        let mut new_forms: Vec<Arc<Form>> = Vec::new();
        for rec in &outcome.records {
            let subj = &rec.subject;
            if subj.domain.is_belt {
                continue;
            }
            if existing_ids.contains(&subj.place_id) {
                continue;
            }
            let is_part = subj
                .relations
                .iter()
                .any(|r| matches!(r, SemanticRelation::PartOf { .. }));
            let parent_baked = subj.roles.body.as_ref().is_some_and(|b| b.parent_baked);

            // Inherited macro edifices are either already baked into `BakedParent` (on Local maps)
            // or already preserved in `self.forms` (on Regional maps); never re-apply their relief.
            if rec.inherited && !is_part {
                continue;
            }
            // Skip sculpting off-map constituents whose support does not intersect this map frame.
            let pt = subj.locus_point();
            let r = subj.domain.radius_m.max(10.);
            let approx_support = Bounds(
                pt[0] - r * 1.5,
                pt[1] - r * 1.5,
                pt[0] + r * 1.5,
                pt[1] + r * 1.5,
            );
            if !intersects(approx_support, ctx.scale.frame) {
                continue;
            }

            let profile = subj.domain.to_edifice_profile(
                subj.place_id,
                pt,
                subj.authority.locks_position(),
                parent_baked,
            );
            let sculpted =
                if is_part || matches!(subj.domain.shape, Shape::CinderCone | Shape::Crater) {
                    sculpt_sub_edifice_form(&profile)?
                } else {
                    sculpt_edifice_form(&profile)?
                };
            if let Some(form) = sculpted {
                existing_ids.insert(form.id);
                new_forms.push(Arc::new(form));
            }
        }

        self.forms.extend(new_forms);
        self.volcanics = outcome.persisted;
        Ok(())
    }
}

impl VolcanicDomain {
    fn merged_with(mut self, cand: &Self) -> Self {
        self.thermal_power = self.thermal_power.max(cand.thermal_power);
        self
    }
}

// ---------------------------------------------------------------------------
// Root Seeding & Helper Builders
// ---------------------------------------------------------------------------

fn is_edifice_shape(kind: Shape) -> bool {
    matches!(
        kind,
        Shape::Volcano | Shape::Caldera | Shape::ShieldVolcano | Shape::CinderCone
    )
}

fn thermal_power_from_age(kind: Shape, last_eruption_years: f64) -> f64 {
    let base = match kind {
        Shape::Caldera => 1.0,
        Shape::Volcano => 0.85,
        Shape::ShieldVolcano => 0.78,
        Shape::CinderCone => 0.55,
        _ => 0.35,
    };
    match volcanic_state(last_eruption_years) {
        "active" => base,
        "dormant" => base * 0.65,
        _ => base * 0.18,
    }
}

fn thermal_reach_m(kind: Shape, radius_m: f64, last_eruption_years: f64) -> f64 {
    let mult = match volcanic_state(last_eruption_years) {
        "active" => match kind {
            Shape::Caldera => 2.8,
            Shape::Volcano | Shape::ShieldVolcano => 2.4,
            _ => 1.8,
        },
        "dormant" => 1.9,
        _ => 0.85,
    };
    (radius_m * mult).max(radius_m)
}

fn form_to_subject(
    f: &Form,
    spacing_m: f64,
    parent_baked: bool,
    footprints: &Footprints,
) -> Subject<VolcanicDomain> {
    let dom = VolcanicDomain::from_form(f);
    let reach = thermal_reach_m(f.kind, dom.radius_m, dom.last_eruption_years);
    let body = footprints.of_form(f, dom.last_eruption_years);
    let roles = RoleSet::default()
        .with_locus(f.center, (0.5 * spacing_m).max(dom.radius_m * 0.12))
        .with_body(Body::new(body, dom.radius_m).with_parent_baked(parent_baked))
        .with_influence(Influence::new(f.center, reach, dom.thermal_power));
    Subject::new(
        f.id,
        f.kind.name(),
        Geometry::Point {
            coordinates: Position::XY(f.center),
        },
        dom,
    )
    .with_roles(roles)
    .with_authority(if f.pinned {
        Authority::Pinned
    } else {
        Authority::Generated
    })
    .with_salience(if f.kind == Shape::CinderCone {
        Salience::Subordinate
    } else {
        Salience::Landmark
    })
    .with_decomposable(matches!(
        f.kind,
        Shape::Caldera | Shape::Volcano | Shape::ShieldVolcano
    ))
}

fn seed_root_volcanics(
    kernel: &dyn SpatialKernel,
    forms: &[Arc<Form>],
    structure: &Structure,
    params: &VolcanicScaleParams,
    footprints: &Footprints,
) -> Result<SubjectSet<VolcanicDomain>, String> {
    let mut subjects: Vec<Subject<VolcanicDomain>> = Vec::new();
    for f in forms {
        if is_edifice_shape(f.kind) {
            subjects.push(form_to_subject(
                f,
                params.scale.spacing_m,
                false,
                footprints,
            ));
        }
    }

    // Emit WholePopulation volcanic province/belt envelopes so regional refinement discounts
    // established giants before nucleating additional independent volcanic centers.
    for p in &structure.provinces {
        if p.crust.item().marine {
            continue;
        }
        let is_volcanic = p.crust == Crust::Volcanic
            || p.corridors
                .edges
                .iter()
                .any(|e| e.attribute == Corridor::Rift);
        if !is_volcanic {
            continue;
        }
        let area_m2 = kernel.area(&p.geometry)?.max(1.);
        let characteristic_m = area_m2.sqrt().max(params.scale.spacing_m * 2.);
        let total_budget =
            ((area_m2 / 2.2e9).powf(0.75) * (0.6 + 0.8 * params.prominence_factor)).max(2.0);
        let belt_id = Id::v5(p.id, b"volcanic-belt");
        let roles = RoleSet::default()
            .with_locus(p.center, 0.)
            .with_distribution(DistributionRole {
                support: p.geometry.clone(),
                characteristic_spacing_m: (0.14 * characteristic_m)
                    .max(params.scale.spacing_m * 2.),
                accounting: PopulationAccounting::WholePopulation,
                total_budget,
            });
        subjects.push(
            Subject::new(
                belt_id,
                "volcanic-belt",
                p.geometry.clone(),
                VolcanicDomain::belt(p.bearing, characteristic_m),
            )
            .with_roles(roles)
            .with_salience(Salience::Subordinate),
        );
    }

    Ok(SubjectSet::from_subjects(subjects))
}

// ---------------------------------------------------------------------------
// Section 3 Implementation: Fracture/Belt Discovery with WholePopulation Accounting
// ---------------------------------------------------------------------------

fn collect_belt_fracture_segments(
    structure: &Structure,
    frame: Bounds,
    pad_m: f64,
) -> Vec<NetworkSegment> {
    let padded = Bounds(
        frame.0 - pad_m,
        frame.1 - pad_m,
        frame.2 + pad_m,
        frame.3 + pad_m,
    );
    let mut segments = Vec::new();
    for p in &structure.provinces {
        if p.crust.item().marine {
            continue;
        }
        let volcanic_prov = p.crust == Crust::Volcanic;
        for edge in &p.corridors.edges {
            if !volcanic_prov && edge.attribute != Corridor::Rift {
                continue;
            }
            let (Some(&a), Some(&b)) = (
                p.corridors.nodes.get(&edge.from),
                p.corridors.nodes.get(&edge.to),
            ) else {
                continue;
            };
            let eb = Bounds(
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[0].max(b[0]),
                a[1].max(b[1]),
            );
            if !intersects(eb, padded) {
                continue;
            }
            segments.push(NetworkSegment {
                id: edge.id,
                points: vec![a, b],
                weight: if edge.attribute == Corridor::Rift {
                    1.2
                } else {
                    0.9
                },
            });
        }
    }
    for belt in &structure.belts {
        if !matches!(
            belt.kind,
            BeltKind::VolcanicArc | BeltKind::ContinentalRift | BeltKind::OceanicTrack
        ) {
            continue;
        }
        let geom = belt.geometry();
        if !intersects(geometry_bounds(&geom), padded) {
            continue;
        }
        for (idx, path) in trace_paths(&geom).into_iter().enumerate() {
            let pts: Vec<Point> = path.into_iter().map(xy).collect();
            if pts.len() >= 2 {
                segments.push(NetworkSegment {
                    id: Id::v5(belt.id, &(idx as u64).to_le_bytes()),
                    points: pts,
                    weight: if belt.kind == BeltKind::VolcanicArc {
                        1.3
                    } else {
                        1.0
                    },
                });
            }
        }
    }
    segments
}

fn discover_belt_fracture_candidates(
    ctx: &VolcanicContext<'_>,
    params: &VolcanicScaleParams,
    inherited_giants: &[Subject<VolcanicDomain>],
    belt_envelopes: &[Subject<VolcanicDomain>],
) -> Result<Vec<Candidate<VolcanicDomain>>, String> {
    let segments = collect_belt_fracture_segments(
        ctx.structure,
        ctx.scale.frame,
        params.along_strike_spacing_m * 1.5,
    );
    if segments.is_empty() {
        return Ok(Vec::new());
    }

    // Compute remaining WholePopulation budget per volcanic belt after subtracting established
    // parent giants inside each belt support.
    let mut belt_budgets: Vec<(std::rc::Rc<dyn atlas_map::spatial::AreaMask>, f64)> = Vec::new();
    for belt in belt_envelopes {
        let Some(dist) = &belt.roles.distribution else {
            continue;
        };
        let mask = ctx.kernel.prepare_area(&dist.support)?;
        let mut established_sum = 0.;
        for g in inherited_giants {
            let pt = g.locus_point();
            if mask.covers(&Geometry::Point {
                coordinates: Position::XY(pt),
            })? {
                established_sum += g.domain.population_weight();
            }
        }
        let rem = dist
            .accounting
            .remaining_budget(dist.total_budget, established_sum);
        belt_budgets.push((mask, rem));
    }

    // Block only established giant aprons here; flank vents on giant bodies are decomposed
    // separately as `PartOf` constituents so they follow radial rifts without apron blocking.
    let mut occupied = Occupied::new();
    for g in inherited_giants {
        occupied.insert_disc(
            g.locus_point(),
            (0.95 * g.domain.radius_m).max(params.along_strike_spacing_m * 0.5),
        );
    }

    let net_spec = NetworkOrganizeSpec {
        seed: ctx.seed,
        purpose: "volcanic belt fracture vents",
        sample_step_m: params.sample_step_m,
        along_strike_spacing_m: params.along_strike_spacing_m,
        cross_strike_spacing_m: params.cross_strike_spacing_m,
        junction_boost: 0.55,
        min_score: 0.35,
    };

    let org = organize_on_network(&segments, &occupied, &net_spec, &|pt, _| {
        if !contains(ctx.scale.frame, pt) {
            return Ok(0.);
        }
        if let Some(b) = ctx.boundary {
            if b.inside_distance(pt)? <= params.min_vent_radius_m * 2. {
                return Ok(0.);
            }
        }
        if let Some(coasts) = ctx.coasts {
            if coasts.distance(pt)? <= params.min_vent_radius_m * 1.5 {
                return Ok(0.);
            }
        }
        // Check WholePopulation belt remainder: if inside a belt whose established giants already
        // exhausted its budget, suppress extra independent giants there.
        if !belt_budgets.is_empty() {
            let mut inside_any = false;
            let mut best_rem = 0.0_f64;
            for (mask, rem) in &belt_budgets {
                if mask.covers(&Geometry::Point {
                    coordinates: Position::XY(pt),
                })? {
                    inside_any = true;
                    best_rem = best_rem.max(*rem);
                }
            }
            if inside_any && best_rem <= 0.25 {
                return Ok(0.);
            }
        }
        Ok(0.75 * ctx.controls.density.clamp(0.15, 1.0))
    })?;

    // Accept candidates while decrementing remaining WholePopulation budget per belt.
    let mut candidates = Vec::new();
    for (idx, site) in org.sites.into_iter().enumerate() {
        let mut allowed_budget = true;
        for (mask, rem) in &mut belt_budgets {
            if mask.covers(&Geometry::Point {
                coordinates: Position::XY(site.point),
            })? {
                if *rem < 0.35 {
                    allowed_budget = false;
                } else {
                    let cost = if site.at_junction { 1.1 } else { 0.45 };
                    *rem = (*rem - cost).max(0.);
                }
                break;
            }
        }
        if !allowed_budget {
            continue;
        }
        let roll = Chance::for_seed(ctx.seed, "volcanic belt vent")
            .about(&site.segment_id.to_bytes())
            .nth(idx as i32);
        let is_junction_cone = site.at_junction && site.score >= 1.05;
        let shape = if is_junction_cone {
            Shape::Volcano
        } else {
            Shape::CinderCone
        };
        let radius_m = (params.min_vent_radius_m
            * if is_junction_cone {
                roll.between([0., 0.], [2.4, 4.2])
            } else {
                roll.between([0., 0.], [1.3, 2.4])
            })
        .min(params.max_new_radius_m);
        let height_m = generative::physical_relief(radius_m * 2., 0.82, params.prominence_factor)
            * if is_junction_cone { 1.15 } else { 0.85 };
        let bearing_rad = site.strike[1].atan2(site.strike[0]);
        let age = if is_junction_cone {
            roll.between([1., 0.], [200., 4_000.])
        } else {
            roll.between([1., 0.], [500., 9_000.])
        };
        let thermal = thermal_power_from_age(shape, age);
        let dom = VolcanicDomain {
            shape,
            radius_m,
            elongation: if is_junction_cone { 1.15 } else { 1.38 },
            height_m,
            bearing_rad,
            asymmetry: roll.signed([2., 0.]) * 0.25,
            flat_floor_share: if is_junction_cone { 0.14 } else { 0.20 },
            wall_steepness: if is_junction_cone { 0.62 } else { 0.70 },
            polarity: 1.0,
            last_eruption_years: age,
            thermal_power: thermal,
            is_belt: false,
        };
        let reach = thermal_reach_m(shape, radius_m, age);
        let footprint = Footprints::of(ctx).draw(
            Chance::for_seed(ctx.seed, "volcanic.footprint")
                .about(&site.segment_id.to_bytes())
                .nth(idx as i32),
            &Outline::of(&dom, site.point),
        );
        let roles = RoleSet::default()
            .with_locus(site.point, (0.4 * params.scale.spacing_m).max(20.))
            .with_body(Body::new(footprint, radius_m))
            .with_influence(Influence::new(site.point, reach, thermal));
        candidates.push(Candidate {
            kind: shape.name().into(),
            cause_id: site.segment_id,
            geometry: Geometry::Point {
                coordinates: Position::XY(site.point),
            },
            anchor: CarrierAnchor::Free,
            roles,
            salience: if is_junction_cone {
                Salience::Landmark
            } else {
                Salience::Subordinate
            },
            decomposable: is_junction_cone && radius_m >= params.decompose_min_radius_m,
            magnitude: if is_junction_cone {
                site.score * 1.35
            } else {
                site.score * 0.65
            },
            clearance_m: params.along_strike_spacing_m * 0.45,
            domain: dom,
        });
    }
    Ok(candidates)
}

// ---------------------------------------------------------------------------
// Section 4 Implementation: Complex Decomposition (Caldera & Radial Rift Vents)
// ---------------------------------------------------------------------------

fn decompose_volcanic_complex(
    whole: &Subject<VolcanicDomain>,
    scale: ScaleContext,
    params: &VolcanicScaleParams,
    ctx: &VolcanicContext<'_>,
) -> Vec<Candidate<VolcanicDomain>> {
    let structure = ctx.structure;
    let coasts = ctx.coasts;
    let boundary = ctx.boundary;
    let seed = ctx.seed;
    if whole.domain.is_belt || whole.domain.radius_m < params.decompose_min_radius_m {
        return Vec::new();
    }
    let center = whole.locus_point();
    let r = whole.domain.radius_m;
    let h = whole.domain.height_m.max(80.);
    let bearing = whole.domain.bearing_rad;
    let roll = Chance::for_seed(seed, "volcanic complex parts").about(&whole.place_id.to_bytes());
    let mut parts: Vec<Candidate<VolcanicDomain>> = Vec::new();

    // 1. Interior structural feature: resurgent intracaldera dome for Caldera, summit collapse
    //    crater for stratovolcano / shield volcano.
    let (interior_shape, interior_r, interior_h, polarity, flat_share, wall) = if whole.domain.shape
        == Shape::Caldera
    {
        let dome_r = (r * 0.22).clamp(params.min_vent_radius_m, params.max_new_radius_m);
        let dome_h = (h * 0.34)
            .min(generative::physical_relief(dome_r * 2., 0.82, params.prominence_factor) * 1.35);
        (Shape::CinderCone, dome_r, dome_h, 1.0, 0.16, 0.66)
    } else {
        let pit_r = (r * 0.17).clamp(params.min_vent_radius_m, params.max_new_radius_m * 0.6);
        let pit_d = (h * 0.22).min(pit_r * 0.45);
        (Shape::Crater, pit_r, pit_d, -1.0, 0.42, 0.78)
    };
    let int_az = bearing + roll.signed([0., 0.]) * 0.4;
    let int_radial = if whole.domain.shape == Shape::Caldera {
        0.14
    } else {
        0.0
    };
    let int_pt = [
        center[0] + r * int_radial * int_az.cos(),
        center[1] + r * int_radial * int_az.sin(),
    ];
    if site_valid_in_frame(int_pt, interior_r, scale.frame, coasts, boundary) {
        parts.push(build_part_candidate(
            whole,
            interior_shape,
            int_pt,
            BodyZone::Interior,
            (int_az, int_radial),
            (interior_r, interior_h, polarity, flat_share, wall),
            bearing,
            scale.spacing_m,
            &Footprints::of(ctx),
        ));
    }

    // 2. Ring-fracture rim cones (Caldera) or radial-rift fracture-aligned flank vents via
    //    `organize_on_network` (anisotropic along-strike vs cross-strike competition, zero
    //    uniform circular exclusion!).
    let mut rift_segments: Vec<NetworkSegment> = Vec::new();
    let arm_angles = if whole.domain.shape == Shape::Caldera {
        vec![
            bearing,
            bearing + PI,
            bearing + 0.5 * PI,
            bearing - 0.5 * PI,
        ]
    } else {
        // Primary rift axis aligned with tectonic strike + one conjugate radial flank rift.
        let conj_sign = if roll.unit([1., 0.]) < 0.5 { 1. } else { -1. };
        vec![bearing, bearing + PI, bearing + conj_sign * (2. * PI / 3.)]
    };
    let inner_share = if whole.domain.shape == Shape::Caldera {
        0.82
    } else {
        0.65
    };
    let outer_share = if whole.domain.shape == Shape::Caldera {
        1.75
    } else {
        1.95
    };
    for (a_idx, angle) in arm_angles.into_iter().enumerate() {
        let dir = [angle.cos(), angle.sin()];
        let p0 = [
            center[0] + dir[0] * (r * inner_share),
            center[1] + dir[1] * (r * inner_share),
        ];
        let p1 = [
            center[0] + dir[0] * (r * outer_share),
            center[1] + dir[1] * (r * outer_share),
        ];
        let sb = Bounds(
            p0[0].min(p1[0]),
            p0[1].min(p1[1]),
            p0[0].max(p1[0]),
            p0[1].max(p1[1]),
        );
        if intersects(sb, scale.frame) {
            rift_segments.push(NetworkSegment {
                id: Id::v5(whole.place_id, &(a_idx as u64).to_le_bytes()),
                points: vec![p0, p1],
                weight: if a_idx < 2 { 1.15 } else { 0.85 },
            });
        }
    }
    // Include any structural corridors intersecting this edifice's flanks so flank vents lock
    // preferentially onto real fault-rift intersections!
    let flank_box = Bounds(
        center[0] - r * 2.1,
        center[1] - r * 2.1,
        center[0] + r * 2.1,
        center[1] + r * 2.1,
    );
    for seg in collect_belt_fracture_segments(structure, flank_box, r * 0.25) {
        rift_segments.push(seg);
    }

    if !rift_segments.is_empty() {
        // Block ONLY the central summit/caldera core (`0.38 * r`), NEVER the full apron!
        let mut core_occ = Occupied::new();
        core_occ.insert_disc(center, r * 0.38);

        let along = (r * 0.28)
            .max(params.min_vent_radius_m * 3.2)
            .max(scale.spacing_m * 2.6);
        let cross = along * 2.3;
        let org = organize_on_network(
            &rift_segments,
            &core_occ,
            &NetworkOrganizeSpec {
                seed: seed ^ (whole.place_id.0 as u64),
                purpose: "volcanic flank rift vents",
                sample_step_m: (along * 0.32).max(params.sample_step_m),
                along_strike_spacing_m: along,
                cross_strike_spacing_m: cross,
                junction_boost: 0.60,
                min_score: 0.35,
            },
            &|pt, _| {
                let d = (pt[0] - center[0]).hypot(pt[1] - center[1]);
                let share = d / r.max(1.);
                if share < inner_share * 0.92 || share > outer_share * 1.05 {
                    return Ok(0.);
                }
                if !site_valid_in_frame(pt, params.min_vent_radius_m, scale.frame, coasts, boundary)
                {
                    return Ok(0.);
                }
                // Peak probability near caldera ring fault (`0.9 R`) or mid-flank rift (`1.0-1.4 R`).
                let ideal = if whole.domain.shape == Shape::Caldera {
                    0.95
                } else {
                    1.15
                };
                let falloff = (-((share - ideal) / 0.55).powi(2)).exp();
                Ok((0.55 + 0.55 * falloff).clamp(0., 1.2))
            },
        );
        if let Ok(net) = org {
            for (s_idx, site) in net.sites.into_iter().enumerate() {
                let s_roll = roll.nth((s_idx + 10) as i32);
                let dx = site.point[0] - center[0];
                let dy = site.point[1] - center[1];
                let az = dy.atan2(dx);
                let radial_share = (dx.hypot(dy) / r.max(1.)).clamp(0.6, 2.1);
                let zone = if whole.domain.shape == Shape::Caldera && radial_share <= 1.08 {
                    BodyZone::Rim
                } else {
                    BodyZone::Flank
                };
                let vent_r = (r * s_roll.between([0., 0.], [0.11, 0.18]))
                    .clamp(params.min_vent_radius_m, params.max_new_radius_m * 0.75);
                let vent_h =
                    (generative::physical_relief(vent_r * 2., 0.82, params.prominence_factor)
                        * s_roll.between([1., 0.], [0.85, 1.25]))
                    .min(h * 0.38);
                let strike_rad = site.strike[1].atan2(site.strike[0]);
                parts.push(build_part_candidate(
                    whole,
                    Shape::CinderCone,
                    site.point,
                    zone,
                    (az, radial_share),
                    (vent_r, vent_h, 1.0, 0.20, 0.70),
                    strike_rad,
                    scale.spacing_m,
                    &Footprints::of(ctx),
                ));
            }
        }
    }

    parts
}

#[expect(
    clippy::too_many_arguments,
    reason = "Part construction maps host, zone, coordinates, physical profile, strike, and spacing cleanly"
)]
fn build_part_candidate(
    whole: &Subject<VolcanicDomain>,
    shape: Shape,
    pt: Point,
    zone: BodyZone,
    (azimuth_rad, radial_share): (f64, f64),
    (radius_m, height_m, polarity, flat_floor_share, wall_steepness): (f64, f64, f64, f64, f64),
    bearing_rad: f64,
    spacing_m: f64,
    footprints: &Footprints,
) -> Candidate<VolcanicDomain> {
    let elongation = if shape == Shape::Crater { 1.08 } else { 1.32 };
    let age = (whole.domain.last_eruption_years * 0.6).max(50.);
    let thermal = thermal_power_from_age(shape, age);
    let dom = VolcanicDomain {
        shape,
        radius_m,
        elongation,
        height_m,
        bearing_rad,
        asymmetry: 0.18,
        flat_floor_share,
        wall_steepness,
        polarity,
        last_eruption_years: age,
        thermal_power: thermal,
        is_belt: false,
    };
    let footprint = footprints.draw(
        Chance::for_seed(footprints.seed, "volcanic.footprint")
            .about(&whole.place_id.to_bytes())
            .about(&[pt[0].to_le_bytes(), pt[1].to_le_bytes()].concat()),
        &Outline::of(&dom, pt),
    );
    let reach = thermal_reach_m(shape, radius_m, age);
    let roles = RoleSet::default()
        .with_locus(pt, (0.35 * spacing_m).max(16.))
        .with_body(Body::new(footprint, radius_m))
        .with_influence(Influence::new(pt, reach, thermal));
    Candidate {
        kind: shape.name().into(),
        cause_id: whole.place_id,
        geometry: Geometry::Point {
            coordinates: Position::XY(pt),
        },
        anchor: CarrierAnchor::OnBody {
            host_id: whole.place_id,
            zone,
            azimuth_rad,
            radial_share,
        },
        roles,
        salience: Salience::Subordinate,
        decomposable: false,
        magnitude: 0.65,
        clearance_m: radius_m * 1.4,
        domain: dom,
    }
}

fn site_valid_in_frame(
    pt: Point,
    radius_m: f64,
    frame: Bounds,
    coasts: Option<&crate::continents::CoastIndex>,
    boundary: Option<&crate::spatial::Boundary>,
) -> bool {
    let b = Bounds(
        pt[0] - radius_m,
        pt[1] - radius_m,
        pt[0] + radius_m,
        pt[1] + radius_m,
    );
    if !intersects(b, frame) {
        return false;
    }
    if let Some(bound) = boundary {
        if bound.inside_distance(pt).unwrap_or(-1.) <= radius_m * 0.4 {
            return false;
        }
    }
    if let Some(c) = coasts {
        if c.distance(pt).unwrap_or(-1.) <= radius_m * 0.5 {
            return false;
        }
    }
    true
}

/// How this map draws edifice footprints: the seed their draws come from and the finest
/// length it shapes. A footprint is an oval about its vent, shaped below its lesser radius
/// by the edifice form drawn for it (`edifice_form`).
#[derive(Clone, Copy, Debug)]
struct Footprints {
    seed: u64,
    finest_m: f64,
}

/// The oval an edifice stands on, and what erupted there and when.
struct Outline {
    shape: Shape,
    last_eruption_years: f64,
    center: Point,
    /// Radii along and across `bearing`, in metres.
    radii: [f64; 2],
    bearing: f64,
}

impl Outline {
    fn of(dom: &VolcanicDomain, center: Point) -> Self {
        Self {
            shape: dom.shape,
            last_eruption_years: dom.last_eruption_years,
            center,
            radii: [dom.radius_m * dom.elongation, dom.radius_m],
            bearing: dom.bearing_rad,
        }
    }
}

/// What a landform's shape erupted or collapsed as, where it is volcanic.
fn vent(shape: Shape) -> Option<Vent> {
    match shape {
        Shape::ShieldVolcano => Some(Vent::Shield),
        Shape::Volcano | Shape::Seamount => Some(Vent::Stratocone),
        Shape::Caldera => Some(Vent::Caldera),
        Shape::CinderCone => Some(Vent::ScoriaCone),
        Shape::Crater => Some(Vent::Pit),
        _ => None,
    }
}

impl Footprints {
    fn of(ctx: &VolcanicContext<'_>) -> Self {
        Self {
            seed: ctx.seed,
            finest_m: ctx.scale.finest_m,
        }
    }

    /// The footprint of an edifice on `outline`, shaped by a form `draws` picks for it.
    fn draw(&self, draws: Chance, outline: &Outline) -> Geometry {
        let [rx, ry] = outline.radii;
        let ring = oval(
            outline.center,
            (rx, ry),
            outline.bearing,
            self.finest_m / 2.,
        );
        self.shaped(ring, outline, draws)
    }

    /// A landform's own outline shaped as its footprint; an authored one stays as drawn.
    fn of_form(&self, f: &Form, last_eruption_years: f64) -> Geometry {
        let outline = f.geometry();
        if f.pinned {
            return outline;
        }
        let Some(ring) = polygons(&outline)
            .ok()
            .and_then(|p| p.first())
            .and_then(|p| p.first())
        else {
            return outline;
        };
        let mut ring: Vec<Point> = ring.iter().map(|&p| xy(p)).collect();
        if ring.len() > 1 && ring.first() == ring.last() {
            ring.pop();
        }
        if signed_area(&ring) < 0. {
            ring.reverse();
        }
        let outline = Outline {
            shape: f.kind,
            last_eruption_years,
            center: f.center,
            radii: [f.length, f.width],
            bearing: f.bearing,
        };
        self.shaped(
            ring,
            &outline,
            Chance::for_seed(self.seed, "volcanic.footprint").about(&f.id.to_bytes()),
        )
    }

    /// `ring`, drawn about `outline`, shaped by the form `draws` picks for it.
    fn shaped(&self, ring: Vec<Point>, outline: &Outline, draws: Chance) -> Geometry {
        let [a, b] = outline.radii;
        let Some(vent) = vent(outline.shape) else {
            let mut closed: Vec<Position> = ring.into_iter().map(Position::XY).collect();
            if let Some(&first) = closed.first() {
                closed.push(first);
            }
            return Geometry::Polygon {
                coordinates: vec![closed],
            };
        };
        let ground = EdificeGround {
            vent,
            elongation: a.max(b) / a.min(b).max(f64::MIN_POSITIVE),
            last_eruption_years: outline.last_eruption_years,
        };
        // The oval is the edifice's shape at its own size; its form shapes every length
        // below its lesser radius.
        footprint(
            ring,
            &Footing {
                ground: &ground,
                bearing: outline.bearing,
                finest_m: self.finest_m,
                coarsest_m: a.min(b),
                draws,
            },
        )
    }
}

fn signed_area(points: &[Point]) -> f64 {
    let n = points.len();
    (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        scale::{Quality, Scale},
        structure::Province,
    };
    use atlas_gis::geometry::NativeGeos;

    fn test_scale(frame: Bounds, level: u32, regional: bool) -> ScaleContext {
        ScaleContext::of(
            frame,
            Scale {
                quality: Quality::Standard,
                level,
                adaptive: None,
            },
            None,
            regional,
            None,
        )
    }

    fn make_caldera_form(id: Id, center: Point, radius_m: f64, height_m: f64) -> Arc<Form> {
        let form = sculpt_edifice_form(&EdificeProfile {
            id,
            center,
            kind: Shape::Caldera,
            radius_m,
            elongation: 1.12,
            height_m,
            bearing_rad: 0.25,
            asymmetry: 0.15,
            flat_floor_share: 0.45,
            wall_steepness: 0.65,
            polarity: 1.0,
            last_eruption_years: 350.,
            pinned: false,
            parent_baked: false,
        })
        .unwrap()
        .unwrap();
        Arc::new(form)
    }

    #[test]
    fn off_map_parent_volcano_contributes_thermal_influence_and_flank_vents_without_relief_doubling(
    ) {
        let k = NativeGeos::new(0.01).unwrap();
        let caldera_id = Id::from_name("motala-caldera");
        // Giant caldera summit sits OFF-MAP to the west at x = -18 km, radius = 26 km!
        // Its apron reaches x = +8 km and its geothermal Influence reaches x = +54 km.
        let caldera = make_caldera_form(caldera_id, [-18_000., 0.], 26_000., 2_400.);
        let world_frame = Bounds(-100_000., -100_000., 100_000., 100_000.);
        let world_struct = Structure {
            provinces: vec![Arc::new(Province {
                pinned: false,
                id: Id::from_name("volc-prov"),
                parent: Id::NIL,
                geometry: atlas_map::regions::rectangle(world_frame),
                center: [0., 0.],
                crust: Crust::Volcanic,
                bearing: 0.25,
                length: 160_000.,
                corridors: Graph::default(),
            })],
            belts: vec![],
        };

        let mut world_forms = Landforms {
            forms: vec![caldera.clone()],
            volcanics: SubjectSet::default(),
        };
        world_forms
            .resolve_volcanics(VolcanicContext {
                kernel: &k,
                structure: &world_struct,
                coasts: None,
                boundary: None,
                parent: None,
                parent_baked_relief: false,
                lineage: Lineage::of_world(77),
                scale: test_scale(world_frame, 0, false),
                seed: 77,
                controls: FormControls::default(),
            })
            .unwrap();
        assert!(world_forms.volcanic_subject(caldera_id).is_some());

        // Child local frame lies wholly EAST of the caldera center (x in [4 km, 28 km]).
        let child_frame = Bounds(4_000., -12_000., 28_000., 12_000.);
        let mut child_forms = Landforms {
            forms: vec![caldera.clone()],
            volcanics: SubjectSet::default(),
        };
        child_forms
            .resolve_volcanics(VolcanicContext {
                kernel: &k,
                structure: &world_struct,
                coasts: None,
                boundary: None,
                parent: Some(&world_forms.volcanics),
                parent_baked_relief: true,
                lineage: Lineage::of_world(77).refined(b"east-flank-city"),
                scale: test_scale(child_frame, 3, true),
                seed: 77,
                controls: FormControls::default(),
            })
            .unwrap();

        // 1. Off-map giant captured with parent_baked = true, NEVER duplicated in child_forms.forms!
        let inherited = child_forms
            .volcanic_subject(caldera_id)
            .expect("off-map caldera must be captured via apron/influence bounds");
        assert!(
            inherited.roles.body.as_ref().unwrap().parent_baked,
            "inherited parent volcano must carry parent_baked = true on BakedParent child"
        );
        assert_eq!(
            child_forms
                .forms
                .iter()
                .filter(|f| f.id == caldera_id)
                .count(),
            1,
            "must never duplicate the inherited parent giant form"
        );

        // 2. Off-map geothermal Influence reaches across the child map frame.
        let (cause, heat) = child_forms
            .volcanic_thermal_at([14_000., 0.])
            .expect("off-map caldera thermal influence must be queryable inside child frame");
        assert_eq!(cause, caldera_id);
        assert!(heat > 0.1);

        // 3. Flank vents decompose as PartOf the off-map caldera along its east radial rift!
        let parts: Vec<_> = child_forms
            .volcanic_subjects()
            .into_iter()
            .filter(|s| {
                s.relations
                    .contains(&SemanticRelation::PartOf { whole: caldera_id })
            })
            .collect();
        assert!(
            !parts.is_empty(),
            "off-map caldera's east flank inside child frame must decompose into PartOf flank vents"
        );
        assert!(
            parts
                .iter()
                .all(|p| child_forms.forms.iter().any(|f| f.id == p.place_id)),
            "every on-frame PartOf flank vent must sculpt a real terrain Form"
        );
    }

    #[test]
    fn whole_population_belt_discounts_established_giants_before_localizing_fault_junction_vents() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 120_000., 120_000.);
        let mut corridors = Graph::default();
        let n0 = Node {
            id: Id::from_name("n0"),
            position: [15_000., 60_000.],
        };
        let n1 = Node {
            id: Id::from_name("n1"),
            position: [60_000., 60_000.],
        };
        let n2 = Node {
            id: Id::from_name("n2"),
            position: [105_000., 60_000.],
        };
        let n3 = Node {
            id: Id::from_name("n3"),
            position: [60_000., 105_000.],
        };
        corridors.connect(n0, n1.clone(), Corridor::Rift);
        corridors.connect(n1.clone(), n2, Corridor::Rift);
        corridors.connect(n1, n3, Corridor::Rift);

        let prov_id = Id::from_name("rift-belt");
        let structure = Structure {
            provinces: vec![Arc::new(Province {
                pinned: false,
                id: prov_id,
                parent: Id::NIL,
                geometry: atlas_map::regions::rectangle(frame),
                center: [60_000., 60_000.],
                crust: Crust::Volcanic,
                bearing: 0.,
                length: 100_000.,
                corridors,
            })],
            belts: vec![],
        };

        // Case A: Empty volcanic belt with WholePopulation budget = 4.0 -> discovers vents along rift & junction!
        let belt_subj = Subject::new(
            Id::v5(prov_id, b"volcanic-belt"),
            "volcanic-belt",
            atlas_map::regions::rectangle(frame),
            VolcanicDomain::belt(0., 120_000.),
        )
        .with_roles(RoleSet::default().with_distribution(DistributionRole {
            support: atlas_map::regions::rectangle(frame),
            characteristic_spacing_m: 15_000.,
            accounting: PopulationAccounting::WholePopulation,
            total_budget: 4.0,
        }));

        let parent_open = SubjectSet::from_subjects(vec![belt_subj.clone()]);
        let mut open_forms = Landforms::default();
        open_forms
            .resolve_volcanics(VolcanicContext {
                kernel: &k,
                structure: &structure,
                coasts: None,
                boundary: None,
                parent: Some(&parent_open),
                parent_baked_relief: false,
                lineage: Lineage::of_world(19).refined(b"open-belt"),
                scale: test_scale(frame, 2, true),
                seed: 19,
                controls: FormControls::default(),
            })
            .unwrap();
        let discovered_open = open_forms
            .volcanic_subjects()
            .into_iter()
            .filter(|s| !s.domain.is_belt)
            .count();
        assert!(
            discovered_open >= 2,
            "unfilled volcanic belt must nucleate vents along rift/junction, got {discovered_open}"
        );

        // Case B: Saturated belt where two established calderas (2 * 2.2 = 4.4 > 4.0) already
        // exhaust the WholePopulation budget -> zero extra independent belt giants nucleate!
        let g1 = make_caldera_form(
            Id::from_name("giant-1"),
            [25_000., 25_000.],
            10_000.,
            1_600.,
        );
        let g2 = make_caldera_form(
            Id::from_name("giant-2"),
            [95_000., 25_000.],
            10_000.,
            1_600.,
        );
        let footprints = Footprints {
            seed: 1,
            finest_m: 1_000.,
        };
        let parent_full = SubjectSet::from_subjects(vec![
            belt_subj,
            form_to_subject(&g1, 2_000., false, &footprints),
            form_to_subject(&g2, 2_000., false, &footprints),
        ]);
        let mut full_forms = Landforms {
            forms: vec![g1, g2],
            volcanics: SubjectSet::default(),
        };
        full_forms
            .resolve_volcanics(VolcanicContext {
                kernel: &k,
                structure: &structure,
                coasts: None,
                boundary: None,
                parent: Some(&parent_full),
                parent_baked_relief: false,
                lineage: Lineage::of_world(19).refined(b"full-belt"),
                scale: test_scale(frame, 2, true),
                seed: 19,
                controls: FormControls::default(),
            })
            .unwrap();
        let independent_new = full_forms
            .volcanic_subjects()
            .into_iter()
            .filter(|s| {
                !s.domain.is_belt
                    && s.place_id != Id::from_name("giant-1")
                    && s.place_id != Id::from_name("giant-2")
                    && !s
                        .relations
                        .iter()
                        .any(|r| matches!(r, SemanticRelation::PartOf { .. }))
            })
            .count();
        assert_eq!(
            independent_new, 0,
            "saturated WholePopulation belt must not spawn extra independent giants once established giants exhaust its budget"
        );
    }

    #[test]
    fn flank_vents_align_along_radial_rifts_preserve_ids_and_separate_from_independent_neighbors() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 120_000., 120_000.);
        let host_id = Id::from_name("stratovolcano-host");
        let host = Arc::new(
            sculpt_edifice_form(&EdificeProfile {
                id: host_id,
                center: [40_000., 60_000.],
                kind: Shape::Volcano,
                radius_m: 12_000.,
                elongation: 1.15,
                height_m: 2_600.,
                bearing_rad: 0.,
                asymmetry: 0.1,
                flat_floor_share: 0.12,
                wall_steepness: 0.65,
                polarity: 1.0,
                last_eruption_years: 400.,
                pinned: false,
                parent_baked: false,
            })
            .unwrap()
            .unwrap(),
        );
        // Distant independent volcanic rift fault 55 km to the east (outside host apron).
        let mut corridors = Graph::default();
        corridors.connect(
            Node {
                id: Id::from_name("f0"),
                position: [95_000., 25_000.],
            },
            Node {
                id: Id::from_name("f1"),
                position: [95_000., 95_000.],
            },
            Corridor::Rift,
        );
        let structure = Structure {
            provinces: vec![Arc::new(Province {
                pinned: false,
                id: Id::from_name("arc-prov"),
                parent: Id::NIL,
                geometry: atlas_map::regions::rectangle(frame),
                center: [60_000., 60_000.],
                crust: Crust::Volcanic,
                bearing: 0.,
                length: 120_000.,
                corridors,
            })],
            belts: vec![],
        };

        let mut world_forms = Landforms {
            forms: vec![host.clone()],
            ..Default::default()
        };
        world_forms
            .resolve_volcanics(VolcanicContext {
                kernel: &k,
                structure: &structure,
                coasts: None,
                boundary: None,
                parent: None,
                parent_baked_relief: false,
                lineage: Lineage::of_world(51),
                scale: test_scale(frame, 0, false),
                seed: 51,
                controls: FormControls::default(),
            })
            .unwrap();

        let mut prov_forms = Landforms {
            forms: vec![host.clone()],
            ..Default::default()
        };
        prov_forms
            .resolve_volcanics(VolcanicContext {
                kernel: &k,
                structure: &structure,
                coasts: None,
                boundary: None,
                parent: Some(&world_forms.volcanics),
                parent_baked_relief: false,
                lineage: Lineage::of_world(51).refined(b"arc-region"),
                scale: test_scale(frame, 2, true),
                seed: 51,
                controls: FormControls::default(),
            })
            .unwrap();

        let flank_parts: Vec<_> = prov_forms
            .volcanic_subjects()
            .into_iter()
            .filter(|s| {
                s.relations
                    .contains(&SemanticRelation::PartOf { whole: host_id })
                    && matches!(
                        s.anchor,
                        CarrierAnchor::OnBody {
                            zone: BodyZone::Flank,
                            ..
                        }
                    )
            })
            .collect();
        assert!(
            !flank_parts.is_empty(),
            "stratovolcano must decompose fracture-aligned PartOf flank cones"
        );
        // Flank cones must align along the primary E-W rift (y ≈ 60 km) or conjugate ±120° rift.
        for part in &flank_parts {
            let p = part.locus_point();
            let az = (p[1] - 60_000.).atan2(p[0] - 40_000.);
            let aligned_primary = az.sin().abs() < 0.2;
            let aligned_conj = ((az.abs() - (2. * PI / 3.)).abs()) < 0.25;
            assert!(
                aligned_primary || aligned_conj,
                "flank vent at {p:?} (az={az:.2}) must align along radial rift fracture"
            );
        }

        let independent_east: Vec<_> = prov_forms
            .volcanic_subjects()
            .into_iter()
            .filter(|s| {
                !s.domain.is_belt
                    && s.place_id != host_id
                    && !s
                        .relations
                        .iter()
                        .any(|r| matches!(r, SemanticRelation::PartOf { .. }))
                    && s.locus_point()[0] > 80_000.
            })
            .collect();
        assert!(
            !independent_east.is_empty(),
            "distant east rift fault must nucleate independent volcanic neighbors"
        );

        // Refining a second pass preserves existing PartOf vent identities without duplicating them.
        let part_ids_before: BTreeSet<Id> = flank_parts.iter().map(|s| s.place_id).collect();
        let mut child_forms = Landforms {
            forms: prov_forms.forms.clone(),
            ..Default::default()
        };
        child_forms
            .resolve_volcanics(VolcanicContext {
                kernel: &k,
                structure: &structure,
                coasts: None,
                boundary: None,
                parent: Some(&prov_forms.volcanics),
                parent_baked_relief: true,
                lineage: Lineage::of_world(51).refined(b"arc-local"),
                scale: test_scale(frame, 3, true),
                seed: 51,
                controls: FormControls::default(),
            })
            .unwrap();
        for pid in &part_ids_before {
            assert!(
                child_forms.volcanic_subject(*pid).is_some(),
                "existing flank vent {pid} must preserve its place_id on further refinement"
            );
        }
    }

    #[test]
    fn bytestore_slices_off_map_volcano_and_emits_manifestation_of_thermal_spring() {
        use crate::{
            hydrology::{
                Domain, HydroClimate, Outlet, OutletKind, Reach, Site, WaterControls, WaterNetwork,
            },
            store::{products::geology_climate, MemoryStore},
        };
        let k = NativeGeos::new(0.01).unwrap();
        let volcano_id = Id::from_name("off-map-fire-peak");
        let volcano = make_caldera_form(volcano_id, [-10_000., 5_000.], 16_000., 2_200.);
        let world_frame = Bounds(-50_000., -50_000., 50_000., 50_000.);
        let mut world_forms = Landforms {
            forms: vec![volcano],
            ..Default::default()
        };
        world_forms
            .resolve_volcanics(VolcanicContext {
                kernel: &k,
                structure: &Structure {
                    provinces: vec![],
                    belts: vec![],
                },
                coasts: None,
                boundary: None,
                parent: None,
                parent_baked_relief: false,
                lineage: Lineage::of_world(9),
                scale: test_scale(world_frame, 0, false),
                seed: 9,
                controls: FormControls::default(),
            })
            .unwrap();

        let store = Arc::new(MemoryStore::default());
        geology_climate::write_landforms(
            store.as_ref(),
            "m/products/landforms/r1.avpk",
            &world_forms,
        )
        .unwrap();

        let child_frame = Bounds(10_000., 0., 25_000., 10_000.);
        let sliced = Arc::new(
            geology_climate::load_landforms(
                store,
                "m/products/landforms/r1.avpk".into(),
                Some(child_frame),
            )
            .unwrap(),
        );
        // Volcano summit (-10 km) and body edge (+6 km) are wholly west of child_frame (10..25 km),
        // yet its geothermal Influence (reach = 2.8 * 16 km = 44.8 km) is captured by ByteStore slice!
        let (cause, heat) = sliced
            .volcanic_thermal_at([12_000., 5_000.])
            .expect("ByteStore slice must capture off-map volcano thermal influence");
        assert_eq!(cause, volcano_id);
        assert!(heat > 0.1);

        // Downstream Hydrology emits a thermal spring carrying ManifestationOf { cause: volcano_id }.
        let reach_id = Id::from_name("thermal-creek");
        let mut net = WaterNetwork {
            reaches: vec![Reach {
                id: reach_id,
                pinned: false,
                geometry: Geometry::LineString {
                    coordinates: vec![
                        Position::XY([12_000., 5_000.]),
                        Position::XY([15_000., 5_000.]),
                    ],
                },
                downstream: None,
                outlet: Outlet {
                    id: Id::from_name("out"),
                    kind: OutletKind::External,
                    position: [15_000., 5_000.],
                },
                contributing_area_m2: 1e6,
                runoff_m3_s: 2.,
                perennial: true,
                width_m: 6.,
                depth_m: 0.8,
                stages_m: [200., 180.],
                slope: 0.006,
                metric: false,
            }],
            ..Default::default()
        };
        let sliced_ref = sliced.clone();
        let dom = Domain {
            kernel: &k,
            bounds: child_frame,
            outline: atlas_map::regions::rectangle(child_frame),
            spacing: 250.,
            adaptive: 1,
            lineage: Lineage::of_world(9).refined(b"thermal-child"),
            detail: crate::hydrology::Detail::Region,
            wrap: None,
            protected: vec![],
            coast_distance: None,
            bed_height: None,
            fine_height: None,
            volcanic_thermal: Some(Box::new(move |p| sliced_ref.volcanic_thermal_at(p))),
            sample: Box::new(|_| {
                Ok(Site {
                    height: 200.,
                    coast: 20_000.,
                    inland_sea: false,
                    permeability: 0.50,
                    hardness: 0.6,
                    crater: false,
                    climate: HydroClimate {
                        temperature_c: 10.,
                        seasonal_range_c: 8.,
                        rainfall_mm_year: 900.,
                        ..Default::default()
                    },
                })
            }),
        };
        net.reach_forms(&dom, &WaterControls::default(), 0, None)
            .unwrap();
        let spring = net
            .landforms
            .iter()
            .find(|f| f.kind == "spring")
            .expect("thermal spring must emerge over off-map volcanic heat");
        assert_eq!(
            spring.attributes.get("thermal").and_then(|v| v.as_bool()),
            Some(true)
        );
        assert!(
            spring
                .subject
                .relations
                .contains(&SemanticRelation::ManifestationOf { cause: volcano_id }),
            "thermal spring must link back to off-map parent volcano via ManifestationOf"
        );
    }

    fn vent_domain(shape: Shape, radius_m: f64, elongation: f64) -> VolcanicDomain {
        VolcanicDomain {
            shape,
            radius_m,
            elongation,
            height_m: 600.,
            bearing_rad: 0.4,
            asymmetry: 0.,
            flat_floor_share: 0.2,
            wall_steepness: 0.6,
            polarity: 1.,
            last_eruption_years: 3_000.,
            thermal_power: 0.5,
            is_belt: false,
        }
    }

    /// Each point of `g`'s outer ring as a share of the oval's radius in its direction.
    fn oval_shares(g: &Geometry, dom: &VolcanicDomain) -> Vec<f64> {
        let (s, c) = dom.bearing_rad.sin_cos();
        polygons(g).unwrap()[0][0]
            .iter()
            .map(|&p| {
                let [x, y] = xy(p);
                let (along, across) = (c * x + s * y, -s * x + c * y);
                (along / (dom.radius_m * dom.elongation)).hypot(across / dom.radius_m)
            })
            .collect()
    }

    /// A vent's footprint is its oval shaped by the form drawn for it: it wanders from the
    /// oval at lengths below the vent's radius, is drawn again the same for the same vent,
    /// and stays an oval where the map's finest length leaves nothing to shape.
    #[test]
    fn vent_footprints_take_an_edifice_form_instead_of_an_oval() {
        let fine = Footprints {
            seed: 3,
            finest_m: 40.,
        };
        let draws = || Chance::for_seed(3, "test vent").about(b"one");
        for shape in [Shape::Volcano, Shape::CinderCone, Shape::Crater] {
            let dom = vent_domain(shape, 2_500., 1.2);
            let g = fine.draw(draws(), &Outline::of(&dom, [0., 0.]));
            let shares = oval_shares(&g, &dom);
            let mean = shares.iter().sum::<f64>() / shares.len() as f64;
            let sd = (shares.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / shares.len() as f64)
                .sqrt();
            assert!(sd > 0.02, "{shape:?} footprint is still an oval: {sd:.3}");
            assert!(
                (0.7..1.3).contains(&mean),
                "{shape:?} footprint left its oval: {mean:.2}"
            );
            assert_eq!(g, fine.draw(draws(), &Outline::of(&dom, [0., 0.])));
        }
        let coarse = Footprints {
            seed: 3,
            finest_m: 2_000.,
        };
        let dom = vent_domain(Shape::Volcano, 2_500., 1.2);
        let g = coarse.draw(draws(), &Outline::of(&dom, [0., 0.]));
        assert!(oval_shares(&g, &dom).iter().all(|s| (s - 1.).abs() < 1e-6));
    }

    /// A generated edifice's body is its outline shaped; an authored one keeps its outline.
    #[test]
    fn root_bodies_are_shaped_unless_authored() {
        let footprints = Footprints {
            seed: 5,
            finest_m: 200.,
        };
        let form = make_caldera_form(Id::from_name("shaped-caldera"), [0., 0.], 12_000., 900.);
        let body = |f: &Form| {
            form_to_subject(f, 500., false, &footprints)
                .roles
                .body
                .unwrap()
                .geometry
        };
        assert_ne!(body(&form), form.geometry());
        let mut pinned = (*form).clone();
        pinned.pinned = true;
        assert_eq!(body(&pinned), pinned.geometry());
    }
}
