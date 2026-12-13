//! Scale-invariant progressive lifecycle runner (`refine_subjects`), carrier re-projection,
//! stay-put `slack_m` reconciliation, `WholePopulation` remainder accounting, and `Occupied`
//! exclusion tracking.
use super::container::{
    representative_point, Authority, BodyZone, CarrierAnchor, Locus, RoleSet, Salience,
    SemanticRelation, Subject, SubjectSet,
};
use crate::{
    scale::ScaleContext,
    spatial::{intersects, trace_paths, xy, Point},
    store::geometry_bounds,
};
use atlas_map::{
    spatial::{BoundsIndex, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use atlas_publication::identity::Lineage;
use serde::{de::DeserializeOwned, Serialize};

/// Deterministic cross-scale `place_id` derived solely from world seed + selection lineage,
/// causal anchor `cause`, domain `tag`, and discovery `ordinal` (never stored map UUIDs).
pub fn lineage_discovery_id(lineage: Lineage, cause: Id, tag: &str, ordinal: usize) -> Id {
    let mut key = Vec::with_capacity(24);
    key.extend_from_slice(&cause.to_bytes());
    key.extend_from_slice(&(ordinal as u64).to_le_bytes());
    lineage.made(tag.as_bytes(), &key)
}

/// Sample a point and unit tangent along a polyline at normalized arc-length `frac` in `[0, 1]`.
pub fn sample_line_fraction(line: &Geometry, frac: f64) -> Option<(Point, Point)> {
    let stations = flatten_line_stations(line);
    if stations.is_empty() {
        return None;
    }
    if stations.len() == 1 {
        return Some((stations[0].0, [1., 0.]));
    }
    let total = stations.last()?.1;
    if total <= 1e-6 {
        return Some((stations[0].0, [1., 0.]));
    }
    let target = frac.clamp(0., 1.) * total;
    let hi = stations
        .partition_point(|&(_, s)| s < target)
        .clamp(1, stations.len() - 1);
    let lo = hi - 1;
    let (p0, s0) = stations[lo];
    let (p1, s1) = stations[hi];
    let ds = (s1 - s0).max(1e-9);
    let t = ((target - s0) / ds).clamp(0., 1.);
    let pt = [p0[0] + (p1[0] - p0[0]) * t, p0[1] + (p1[1] - p0[1]) * t];
    let dx = p1[0] - p0[0];
    let dy = p1[1] - p0[1];
    let len = dx.hypot(dy).max(1e-9);
    Some((pt, [dx / len, dy / len]))
}

/// Extract the sub-polyline spanning normalized arc-length `[start_frac, end_frac]` in `[0, 1]`.
pub fn slice_line_fraction(line: &Geometry, start_frac: f64, end_frac: f64) -> Option<Geometry> {
    let stations = flatten_line_stations(line);
    if stations.len() < 2 {
        return None;
    }
    let total = stations.last()?.1;
    if total <= 1e-6 {
        return None;
    }
    let a = start_frac.clamp(0., 1.) * total;
    let b = end_frac.clamp(start_frac.clamp(0., 1.), 1.) * total;
    if (b - a) <= 1e-4 {
        let (pt, _) = sample_line_fraction(line, start_frac)?;
        return Some(Geometry::Point {
            coordinates: Position::XY(pt),
        });
    }
    let (start_pt, _) = sample_line_fraction(line, a / total)?;
    let (end_pt, _) = sample_line_fraction(line, b / total)?;
    let mut coords = Vec::new();
    coords.push(Position::XY(start_pt));
    for &(pt, s) in &stations {
        if s > a + 1e-4 && s < b - 1e-4 {
            coords.push(Position::XY(pt));
        }
    }
    coords.push(Position::XY(end_pt));
    coords.dedup();
    if coords.len() < 2 {
        Some(Geometry::Point {
            coordinates: coords[0],
        })
    } else {
        Some(Geometry::LineString {
            coordinates: coords,
        })
    }
}

/// Project a world-space point onto `line`, returning `(projected_point, arc_fraction, distance_m)`.
pub fn project_onto_line(line: &Geometry, target: Point) -> Option<(Point, f64, f64)> {
    let stations = flatten_line_stations(line);
    if stations.len() < 2 {
        return None;
    }
    let total = stations.last()?.1.max(1e-9);
    let mut best: Option<(Point, f64, f64)> = None;
    for w in stations.windows(2) {
        let (a, s0) = w[0];
        let (b, s1) = w[1];
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let seg2 = dx * dx + dy * dy;
        let t = if seg2 <= 1e-12 {
            0.
        } else {
            (((target[0] - a[0]) * dx + (target[1] - a[1]) * dy) / seg2).clamp(0., 1.)
        };
        let proj = [a[0] + dx * t, a[1] + dy * t];
        let dist = (target[0] - proj[0]).hypot(target[1] - proj[1]);
        let frac = ((s0 + (s1 - s0) * t) / total).clamp(0., 1.);
        if best.is_none_or(|(_, _, d)| dist < d) {
            best = Some((proj, frac, dist));
        }
    }
    best
}

fn flatten_line_stations(line: &Geometry) -> Vec<(Point, f64)> {
    let paths = trace_paths(line);
    let Some(longest) = paths.into_iter().max_by_key(|p| p.len()) else {
        return Vec::new();
    };
    let mut out: Vec<(Point, f64)> = Vec::with_capacity(longest.len());
    let mut s = 0.;
    for (idx, pos) in longest.into_iter().enumerate() {
        let pt = xy(pos);
        if idx > 0 {
            let prev: Point = out[idx - 1].0;
            s += (pt[0] - prev[0]).hypot(pt[1] - prev[1]);
        }
        out.push((pt, s));
    }
    out
}

/// Callback resolving a linear carrier (`course_id`) to its current refined geometry.
pub type CourseCarrierFn<'a> = &'a dyn Fn(Id) -> Option<Geometry>;

/// Callback resolving a host body (`host_id`) to `(center, characteristic_radius_m, geometry)`.
pub type BodyCarrierFn<'a> = &'a dyn Fn(Id) -> Option<(Point, f64, Geometry)>;

/// Domain merge callback invoked when an inherited subject reconciles with a local candidate.
pub type MergeDomainFn<'a, D> = &'a dyn Fn(&Subject<D>, &Candidate<D>) -> (String, D);

/// Optional magnitude extractor for inherited roots retained without a matching local candidate
/// (e.g. off-map or `parent_baked` giant volcanoes) so `WholePopulation` budgets still discount them.
pub type RetainedMagnitudeFn<'a, D> = &'a dyn Fn(&Subject<D>) -> f64;

/// Decomposition callback emitting constituent `PartOf` candidates for an open complex.
pub type DecomposeFn<'a, D> = &'a dyn Fn(&Subject<D>, ScaleContext) -> Vec<Candidate<D>>;

/// Carrier lookup callbacks supplied by a process so inherited subjects re-project onto
/// refined child polylines (`OnCourse`) or refined host bodies (`OnBody`).
#[derive(Default)]
pub struct CarrierLookup<'a> {
    pub course: Option<CourseCarrierFn<'a>>,
    pub body: Option<BodyCarrierFn<'a>>,
}

/// Spatial and 1D-course exclusion index populated by reconciled commitments before peer
/// discovery runs, preventing duplicate realizations over already-settled ground.
#[derive(Default)]
pub struct Occupied {
    bounds_index: BoundsIndex,
    boxes: Vec<(Bounds, Point, f64)>,
    course_spans: Vec<(Id, f64, f64)>,
}

impl Occupied {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_disc(&mut self, center: Point, radius_m: f64) {
        let r = radius_m.max(0.);
        let b = Bounds(center[0] - r, center[1] - r, center[0] + r, center[1] + r);
        self.bounds_index.push(b);
        self.boxes.push((b, center, r));
    }

    pub fn insert_bounds(&mut self, bounds: Bounds, clearance_m: f64) {
        let pad = clearance_m.max(0.);
        let padded = Bounds(
            bounds.0 - pad,
            bounds.1 - pad,
            bounds.2 + pad,
            bounds.3 + pad,
        );
        let center = [0.5 * (bounds.0 + bounds.2), 0.5 * (bounds.1 + bounds.3)];
        let half_diag = 0.5 * (bounds.2 - bounds.0).hypot(bounds.3 - bounds.1) + pad;
        self.bounds_index.push(padded);
        self.boxes.push((padded, center, half_diag));
    }

    pub fn insert_course_span(
        &mut self,
        course_id: Id,
        start_frac: f64,
        end_frac: f64,
        pad_frac: f64,
    ) {
        let lo = (start_frac.min(end_frac) - pad_frac.max(0.)).clamp(0., 1.);
        let hi = (start_frac.max(end_frac) + pad_frac.max(0.)).clamp(lo, 1.);
        self.course_spans.push((course_id, lo, hi));
    }

    pub fn blocks_point(&self, p: Point, min_clearance_m: f64) -> bool {
        let pad = min_clearance_m.max(0.);
        let q = Bounds(p[0] - pad, p[1] - pad, p[0] + pad, p[1] + pad);
        for idx in self.bounds_index.query(q) {
            let (b, center, radius) = self.boxes[idx];
            if intersects(b, q) {
                let d = (p[0] - center[0]).hypot(p[1] - center[1]);
                if d <= radius + pad {
                    return true;
                }
            }
        }
        false
    }

    pub fn blocks_course(&self, course_id: Id, start_frac: f64, end_frac: f64) -> bool {
        let a = start_frac.min(end_frac);
        let b = start_frac.max(end_frac);
        self.course_spans
            .iter()
            .any(|&(cid, lo, hi)| cid == course_id && a <= hi && b >= lo)
    }
}

/// A physical candidate proposed at the current map's [`ScaleContext`].
#[derive(Clone, Debug)]
pub struct Candidate<D> {
    pub kind: String,
    pub cause_id: Id,
    pub geometry: Geometry,
    pub anchor: CarrierAnchor,
    pub roles: RoleSet,
    pub salience: Salience,
    pub decomposable: bool,
    /// Physical magnitude used for ranking, stay-put tie-breaking, and `WholePopulation` accounting.
    pub magnitude: f64,
    /// Minimum separation in metres from peer discoveries of the same family.
    pub clearance_m: f64,
    pub domain: D,
}

impl<D> Candidate<D> {
    pub fn point(&self) -> Point {
        self.roles
            .locus
            .map_or_else(|| representative_point(&self.geometry), |l| l.point)
    }
}

/// Outcome record produced by [`refine_subjects`] for one reconciled or newly discovered subject.
#[derive(Clone, Debug)]
pub struct ReconciledSubject<D> {
    pub subject: Subject<D>,
    /// True when matched or carried forward from a parent `SubjectSet` or authored commitment.
    pub inherited: bool,
    /// True when an inherited/authored commitment had no matching local candidate within `slack_m`,
    /// signalling that the domain shaper should constructively carve/build physical support here.
    pub needs_constructive_shaping: bool,
}

/// Configuration and domain callbacks for [`refine_subjects`].
pub struct ProgressiveSpec<'a, D> {
    pub lineage: Lineage,
    pub scale: ScaleContext,
    pub tag: &'a str,
    pub carriers: CarrierLookup<'a>,
    /// Minimum physical `magnitude` required for a newly discovered peer to stand as `Salience::Landmark`.
    pub landmark_magnitude: f64,
    /// Minimum physical `magnitude` required for any newly discovered peer to be emitted at this scale.
    pub discovery_floor: f64,
    /// Normalized course-fraction clearance around each settled `OnCourse` subject.
    pub course_pad_frac: f64,
    /// Optional domain merge rule when an inherited subject matches a local `Candidate<D>`.
    /// Receives `(inherited_subject, matched_candidate)` and returns `(merged_kind, merged_domain)`.
    pub merge_domain: Option<MergeDomainFn<'a, D>>,
    /// Optional physical magnitude callback for inherited subjects retained without a matching local
    /// candidate so `WholePopulation` belt budgets still account for off-map / `parent_baked` giants.
    pub retained_magnitude: Option<RetainedMagnitudeFn<'a, D>>,
    /// Optional decomposition callback invoked on subjects with `decomposable == true`.
    pub decompose: Option<DecomposeFn<'a, D>>,
}

/// Complete output of one [`refine_subjects`] lifecycle pass.
pub struct RefinementOutcome<D: Clone + Serialize + DeserializeOwned + Send + Sync + 'static> {
    pub records: Vec<ReconciledSubject<D>>,
    pub persisted: SubjectSet<D>,
    pub occupied: Occupied,
    /// Remaining discovery budget for each parent distribution `(place_id, remaining_budget)`.
    pub distribution_remainders: Vec<(Id, f64)>,
}

/// Run the scale-invariant progressive resolution lifecycle:
/// 1. Slice parent `SubjectSet<D>` by `scale.frame` (capturing off-map aprons & influences).
/// 2. Re-project `CarrierAnchor::OnCourse` and `CarrierAnchor::OnBody` onto refined child carriers.
/// 3. Reconcile inherited and authored commitments with stay-put matching inside `slack_m`.
/// 4. Account for `WholePopulation` giants and populate `Occupied` exclusions.
/// 5. Accept non-overlapping local discoveries and decompose open complexes into `PartOf` members.
pub fn refine_subjects<D>(
    kernel: &dyn SpatialKernel,
    parent: Option<&SubjectSet<D>>,
    authored: Vec<Subject<D>>,
    candidates: Vec<Candidate<D>>,
    spec: &ProgressiveSpec<'_, D>,
) -> Result<RefinementOutcome<D>, String>
where
    D: Clone + PartialEq + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    let IncomingSubjects {
        roots,
        inherited_parts,
    } = collect_and_reproject_incoming(parent, authored, spec.scale.frame, &spec.carriers)?;

    let mut claimed_candidates = vec![false; candidates.len()];
    let mut records: Vec<ReconciledSubject<D>> = Vec::new();
    let mut occupied = Occupied::new();
    let mut settled_magnitudes: Vec<(Point, f64)> = Vec::new();
    let settled_slack_m = (0.45 * spec.scale.finest_m).max(4.);

    for subj in roots {
        let rec = reconcile_one_root(
            subj,
            &candidates,
            &mut claimed_candidates,
            &mut occupied,
            &mut settled_magnitudes,
            spec,
            settled_slack_m,
        );
        records.push(rec);
    }

    let distribution_remainders =
        compute_distribution_remainders(kernel, &records, &settled_magnitudes)?;

    discover_unclaimed_peers(
        &candidates,
        &claimed_candidates,
        &mut occupied,
        &mut records,
        spec,
        settled_slack_m,
    );

    if let Some(decompose_fn) = spec.decompose {
        decompose_open_complexes(
            decompose_fn,
            &inherited_parts,
            &mut records,
            spec,
            settled_slack_m,
        );
    }

    let persisted = SubjectSet::from_subjects(records.iter().map(|r| r.subject.clone()).collect());
    Ok(RefinementOutcome {
        records,
        persisted,
        occupied,
        distribution_remainders,
    })
}

struct IncomingSubjects<D> {
    roots: Vec<Subject<D>>,
    inherited_parts: Vec<(Id, Subject<D>)>,
}

fn collect_and_reproject_incoming<D>(
    parent: Option<&SubjectSet<D>>,
    authored: Vec<Subject<D>>,
    frame: Bounds,
    carriers: &CarrierLookup<'_>,
) -> Result<IncomingSubjects<D>, String>
where
    D: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    let mut incoming: Vec<Subject<D>> = match parent {
        Some(set) => set.query(frame)?,
        None => Vec::new(),
    };
    for auth in authored {
        if let Some(existing) = incoming.iter_mut().find(|s| s.place_id == auth.place_id) {
            if auth.authority >= existing.authority {
                *existing = auth;
            }
        } else {
            incoming.push(auth);
        }
    }

    let mut inherited_parts: Vec<(Id, Subject<D>)> = Vec::new();
    let mut roots: Vec<Subject<D>> = Vec::with_capacity(incoming.len());
    for mut subj in incoming {
        let carrier_alive = reproject_subject_onto_carrier(&mut subj, carriers);
        if !carrier_alive && !subj.authority.locks_existence() {
            continue;
        }
        if let Some(whole) = subj.relations.iter().find_map(|r| match r {
            SemanticRelation::PartOf { whole } => Some(*whole),
            _ => None,
        }) {
            inherited_parts.push((whole, subj));
        } else {
            roots.push(subj);
        }
    }
    roots.sort_by(|a, b| {
        b.authority
            .cmp(&a.authority)
            .then_with(|| a.place_id.cmp(&b.place_id))
    });
    Ok(IncomingSubjects {
        roots,
        inherited_parts,
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "Root reconciliation updates claimed candidates, occupied index, and settled magnitudes in one pass"
)]
fn reconcile_one_root<D: Clone>(
    mut subj: Subject<D>,
    candidates: &[Candidate<D>],
    claimed_candidates: &mut [bool],
    occupied: &mut Occupied,
    settled_magnitudes: &mut Vec<(Point, f64)>,
    spec: &ProgressiveSpec<'_, D>,
    settled_slack_m: f64,
) -> ReconciledSubject<D> {
    if subj.roles.distribution.is_some() {
        return ReconciledSubject {
            subject: subj,
            inherited: true,
            needs_constructive_shaping: false,
        };
    }

    let search_slack = if subj.authority.locks_position() {
        settled_slack_m
    } else {
        subj.slack_m().max(spec.scale.spacing_m * 0.75)
    };
    let subj_pt = subj.locus_point();
    let best_idx =
        find_best_candidate_within(&subj, subj_pt, search_slack, candidates, claimed_candidates);

    let needs_constructive_shaping = if let Some(idx) = best_idx {
        claimed_candidates[idx] = true;
        let cand = &candidates[idx];
        let (new_kind, new_domain) = match spec.merge_domain {
            Some(merge) => merge(&subj, cand),
            None => (subj.kind.clone(), cand.domain.clone()),
        };
        let parent_baked = subj.roles.body.as_ref().is_some_and(|b| b.parent_baked);
        subj.kind = new_kind;
        subj.domain = new_domain;
        subj.geometry = cand.geometry.clone();
        subj.anchor = cand.anchor;
        subj.roles = cand.roles.clone();
        if let Some(body) = &mut subj.roles.body {
            body.parent_baked |= parent_baked;
        }
        let pt = cand.point();
        subj.roles.locus = Some(Locus::new(pt, settled_slack_m));
        subj.decomposable = cand.decomposable;
        settled_magnitudes.push((pt, cand.magnitude));
        false
    } else {
        if let Some(mag_fn) = spec.retained_magnitude {
            let mag = mag_fn(&subj);
            if mag > 0. {
                settled_magnitudes.push((subj_pt, mag));
            }
        }
        subj.roles.locus = Some(Locus::new(subj_pt, settled_slack_m));
        true
    };

    register_occupied(
        occupied,
        &subj,
        spec.scale.spacing_m * 0.5,
        spec.course_pad_frac,
    );
    ReconciledSubject {
        subject: subj,
        inherited: true,
        needs_constructive_shaping,
    }
}

fn compute_distribution_remainders<D>(
    kernel: &dyn SpatialKernel,
    records: &[ReconciledSubject<D>],
    settled_magnitudes: &[(Point, f64)],
) -> Result<Vec<(Id, f64)>, String> {
    let mut distribution_remainders = Vec::new();
    for rec in records {
        if let Some(dist) = &rec.subject.roles.distribution {
            let mask = kernel.prepare_area(&dist.support)?;
            let mut established_sum = 0.;
            for &(pt, mag) in settled_magnitudes {
                if mask.covers(&Geometry::Point {
                    coordinates: Position::XY(pt),
                })? {
                    established_sum += mag.max(0.);
                }
            }
            let rem = dist
                .accounting
                .remaining_budget(dist.total_budget, established_sum);
            distribution_remainders.push((rec.subject.place_id, rem));
        }
    }
    Ok(distribution_remainders)
}

fn discover_unclaimed_peers<D: Clone>(
    candidates: &[Candidate<D>],
    claimed_candidates: &[bool],
    occupied: &mut Occupied,
    records: &mut Vec<ReconciledSubject<D>>,
    spec: &ProgressiveSpec<'_, D>,
    settled_slack_m: f64,
) {
    let mut order: Vec<usize> = (0..candidates.len())
        .filter(|&i| !claimed_candidates[i] && candidates[i].magnitude >= spec.discovery_floor)
        .collect();
    order.sort_by(|&a, &b| {
        candidates[b]
            .magnitude
            .total_cmp(&candidates[a].magnitude)
            .then_with(|| candidates[a].cause_id.cmp(&candidates[b].cause_id))
    });

    let mut ordinal_by_cause: std::collections::BTreeMap<Id, usize> =
        std::collections::BTreeMap::new();
    for idx in order {
        let cand = &candidates[idx];
        let pt = cand.point();
        let base_b = geometry_bounds(&cand.geometry);
        if !intersects(base_b, spec.scale.frame)
            && !intersects(cand.roles.capture_bounds(base_b), spec.scale.frame)
        {
            continue;
        }
        if occupied.blocks_point(pt, cand.clearance_m) {
            continue;
        }
        if let CarrierAnchor::OnCourse {
            course_id,
            start_frac,
            end_frac,
        } = cand.anchor
        {
            if occupied.blocks_course(course_id, start_frac, end_frac) {
                continue;
            }
        }

        let next_ord = ordinal_by_cause.entry(cand.cause_id).or_insert(0);
        let mut place_id = lineage_discovery_id(spec.lineage, cand.cause_id, spec.tag, *next_ord);
        *next_ord += 1;
        while records.iter().any(|r| r.subject.place_id == place_id) {
            place_id = lineage_discovery_id(spec.lineage, cand.cause_id, spec.tag, *next_ord);
            *next_ord += 1;
        }

        let salience =
            if cand.salience == Salience::Subordinate || cand.magnitude < spec.landmark_magnitude {
                Salience::Subordinate
            } else {
                Salience::Landmark
            };
        let mut roles = cand.roles.clone();
        if roles.locus.is_none() {
            roles.locus = Some(Locus::new(pt, settled_slack_m));
        }
        let subj = Subject {
            place_id,
            kind: cand.kind.clone(),
            geometry: cand.geometry.clone(),
            anchor: cand.anchor,
            roles,
            authority: Authority::Generated,
            salience,
            decomposable: cand.decomposable,
            relations: Vec::new(),
            domain: cand.domain.clone(),
        };
        register_occupied(occupied, &subj, cand.clearance_m, spec.course_pad_frac);
        records.push(ReconciledSubject {
            subject: subj,
            inherited: false,
            needs_constructive_shaping: false,
        });
    }
}

fn decompose_open_complexes<D: Clone>(
    decompose_fn: DecomposeFn<'_, D>,
    inherited_parts: &[(Id, Subject<D>)],
    records: &mut Vec<ReconciledSubject<D>>,
    spec: &ProgressiveSpec<'_, D>,
    settled_slack_m: f64,
) {
    let parents: Vec<Subject<D>> = records
        .iter()
        .filter(|r| r.subject.decomposable)
        .map(|r| r.subject.clone())
        .collect();
    for whole in parents {
        let part_candidates = decompose_fn(&whole, spec.scale);
        if part_candidates.is_empty() {
            continue;
        }
        let mut claimed_parts = vec![false; part_candidates.len()];
        let existing_for_whole: Vec<Subject<D>> = inherited_parts
            .iter()
            .filter(|(w, _)| *w == whole.place_id)
            .map(|(_, s)| s.clone())
            .collect();

        for mut part_subj in existing_for_whole {
            let pt = part_subj.locus_point();
            let slack = part_subj.slack_m().max(spec.scale.spacing_m * 0.5);
            if let Some(pidx) =
                find_best_candidate_within(&part_subj, pt, slack, &part_candidates, &claimed_parts)
            {
                claimed_parts[pidx] = true;
                let pc = &part_candidates[pidx];
                part_subj.geometry = pc.geometry.clone();
                part_subj.anchor = pc.anchor;
                part_subj.roles = pc.roles.clone();
                part_subj.roles.locus = Some(Locus::new(pc.point(), settled_slack_m));
                part_subj.domain = pc.domain.clone();
            }
            part_subj = part_subj.with_relation(SemanticRelation::PartOf {
                whole: whole.place_id,
            });
            records.push(ReconciledSubject {
                subject: part_subj,
                inherited: true,
                needs_constructive_shaping: false,
            });
        }

        let part_tag = format!("{}-part", spec.tag);
        for (pidx, pc) in part_candidates.into_iter().enumerate() {
            if claimed_parts[pidx] {
                continue;
            }
            let pid = lineage_discovery_id(spec.lineage, whole.place_id, &part_tag, pidx);
            let pt = pc.point();
            let mut roles = pc.roles;
            if roles.locus.is_none() {
                roles.locus = Some(Locus::new(pt, settled_slack_m));
            }
            let salience =
                if pc.salience == Salience::Landmark && pc.magnitude >= spec.landmark_magnitude {
                    Salience::Landmark
                } else {
                    Salience::Subordinate
                };
            let part_subj = Subject {
                place_id: pid,
                kind: pc.kind,
                geometry: pc.geometry,
                anchor: pc.anchor,
                roles,
                authority: Authority::Generated,
                salience,
                decomposable: false,
                relations: vec![SemanticRelation::PartOf {
                    whole: whole.place_id,
                }],
                domain: pc.domain,
            };
            records.push(ReconciledSubject {
                subject: part_subj,
                inherited: false,
                needs_constructive_shaping: false,
            });
        }
    }
}

fn reproject_subject_onto_carrier<D>(subj: &mut Subject<D>, carriers: &CarrierLookup<'_>) -> bool {
    match subj.anchor {
        CarrierAnchor::Free => true,
        CarrierAnchor::OnCourse {
            course_id,
            start_frac,
            end_frac,
        } => {
            let Some(lookup) = carriers.course else {
                return true;
            };
            let Some(course_geom) = lookup(course_id) else {
                return false;
            };
            // Re-project the parent's world-space endpoints onto the refined child course so
            // meanders and clipped child reach segments map by spatial proximity rather than
            // drifted parent-reach percentages.
            let old_pt = subj.locus_point();
            let span_frac = (end_frac - start_frac).max(0.);
            if span_frac <= 1e-4 {
                if let Some((proj_pt, proj_frac, _)) = project_onto_line(&course_geom, old_pt) {
                    subj.anchor = CarrierAnchor::course_point(course_id, proj_frac);
                    if matches!(subj.geometry, Geometry::Point { .. }) {
                        subj.geometry = Geometry::Point {
                            coordinates: Position::XY(proj_pt),
                        };
                    }
                    let slack = subj.slack_m();
                    subj.roles.locus = Some(Locus::new(proj_pt, slack));
                }
            } else {
                let (start_old, end_old) = stretch_endpoints(&subj.geometry, old_pt);
                if let (Some((_, f0, _)), Some((_, f1, _))) = (
                    project_onto_line(&course_geom, start_old),
                    project_onto_line(&course_geom, end_old),
                ) {
                    let lo = f0.min(f1);
                    let hi = f0.max(f1).max(lo + 1e-3).min(1.);
                    subj.anchor = CarrierAnchor::course_stretch(course_id, lo, hi);
                    if let Some(sliced) = slice_line_fraction(&course_geom, lo, hi) {
                        let mid = representative_point(&sliced);
                        if let Some(st) = &mut subj.roles.stretch {
                            st.geometry = sliced.clone();
                        }
                        subj.geometry = sliced;
                        let slack = subj.slack_m();
                        subj.roles.locus = Some(Locus::new(mid, slack));
                    }
                }
            }
            true
        }
        CarrierAnchor::OnBody {
            host_id,
            zone,
            azimuth_rad,
            radial_share,
        } => {
            let Some(lookup) = carriers.body else {
                return true;
            };
            let Some((center, radius_m, _)) = lookup(host_id) else {
                return false;
            };
            let r_scale = match zone {
                BodyZone::Interior => radial_share.clamp(0., 0.65),
                BodyZone::Rim => radial_share.clamp(0.75, 1.05),
                BodyZone::Flank => radial_share.clamp(1.0, 2.2),
                BodyZone::Margin => radial_share.clamp(0.85, 1.25),
            };
            let r = radius_m.max(1.) * r_scale;
            let pt = [
                center[0] + r * azimuth_rad.cos(),
                center[1] + r * azimuth_rad.sin(),
            ];
            if matches!(subj.geometry, Geometry::Point { .. }) {
                subj.geometry = Geometry::Point {
                    coordinates: Position::XY(pt),
                };
            }
            let slack = subj.slack_m();
            subj.roles.locus = Some(Locus::new(pt, slack));
            true
        }
    }
}

fn stretch_endpoints(g: &Geometry, fallback: Point) -> (Point, Point) {
    let paths = trace_paths(g);
    if let Some(first_path) = paths.first() {
        if let (Some(&a), Some(&b)) = (first_path.first(), first_path.last()) {
            return (xy(a), xy(b));
        }
    }
    (fallback, fallback)
}

fn find_best_candidate_within<D>(
    subj: &Subject<D>,
    subj_pt: Point,
    max_dist_m: f64,
    candidates: &[Candidate<D>],
    claimed: &[bool],
) -> Option<usize> {
    let required_course = match subj.anchor {
        CarrierAnchor::OnCourse { course_id, .. } => Some(course_id),
        _ => None,
    };
    let mut best: Option<(usize, f64)> = None;
    for (idx, cand) in candidates.iter().enumerate() {
        if claimed[idx] {
            continue;
        }
        if let Some(req_cid) = required_course {
            match cand.anchor {
                CarrierAnchor::OnCourse { course_id, .. } if course_id == req_cid => {}
                _ => continue,
            }
        }
        let cpt = cand.point();
        let dist = (cpt[0] - subj_pt[0]).hypot(cpt[1] - subj_pt[1]);
        if dist > max_dist_m {
            continue;
        }
        // Stay-put preference: nearby candidates strongly outweigh distant marginally larger peaks.
        let prox = 1. - 0.65 * (dist / max_dist_m.max(1.)).clamp(0., 1.);
        let utility = cand.magnitude.max(1e-3) * prox;
        if best.is_none_or(|(_, best_u)| utility > best_u) {
            best = Some((idx, utility));
        }
    }
    best.map(|(i, _)| i)
}

fn register_occupied<D>(
    occupied: &mut Occupied,
    subj: &Subject<D>,
    clearance_m: f64,
    course_pad_frac: f64,
) {
    if let Some(body) = &subj.roles.body {
        occupied.insert_bounds(body.capture_bounds(), clearance_m);
    } else {
        occupied.insert_disc(subj.locus_point(), clearance_m);
    }
    if let CarrierAnchor::OnCourse {
        course_id,
        start_frac,
        end_frac,
    } = subj.anchor
    {
        occupied.insert_course_span(course_id, start_frac, end_frac, course_pad_frac);
    }
}
