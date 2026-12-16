//! Library-owned progressive geographic resolution step (`resolve`, Essay §§02–06).
//!
//! [`resolve`] executes the same five-operation pass for every [`Family`] at every map scale:
//! 1. **Inherit:** Carry intersecting and off-map-reaching parent subjects, merging `known` /
//!    authored subjects by [`super::container::Authority`].
//! 2. **Open distributions:** Register new aggregate [`Distribution`]s discovered on this map,
//!    discounting overlapping parent distributions and accounting for established subjects.
//! 3. **Localize:** Draw rank-ordered occurrences from each distribution down to what this map's
//!    observable extent physically resolves (`radii.localize_m >= scale.resolve_m`).
//! 4. **Settle:** Narrow positional uncertainty (`uncertainty_m`) of un-articulated inherited
//!    subjects onto finer physical sites while keeping identities put.
//! 5. **Articulate, Decompose & Manifest:** Build `Body` and physical `Ground` **once** when a
//!    map's fine mesh first resolves `radii.extent_m`, recursively decompose complexes into
//!    `PartOf` constituents when `radii.constituent_m` resolves, and shape `Effect` footprints
//!    when `effect.reach_m` resolves.
use super::{
    container::{Distribution, Locus, RoleSet, SemanticRelation, Subject, SubjectSet},
    family::{DistributionSpec, Family, Occurrence, Search, Site},
    population::{Sequence, Support},
};
use crate::chance::Chance;
use crate::{
    scale::ScaleContext,
    spatial::{contains, intersects, trace_paths, xy, Point},
};
use atlas_map::{
    spatial::{BoundsIndex, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use std::collections::BTreeMap;

/// Sample a point and unit tangent along a multi-part course at normalized arc-length `frac` in `[0, 1]`.
pub fn sample_line_fraction(line: &Geometry, frac: f64) -> Option<(Point, Point)> {
    let parts = course_parts(line);
    let first = parts.first()?.first()?.0;
    let total = course_length(&parts);
    if total <= 1e-6 {
        return Some((first, [1., 0.]));
    }
    let target = frac.clamp(0., 1.) * total;
    let part = parts
        .iter()
        .filter(|part| part.len() >= 2)
        .find(|part| part.last().is_some_and(|&(_, s)| s >= target))
        .or_else(|| parts.iter().rfind(|part| part.len() >= 2))?;
    let hi = part
        .partition_point(|&(_, s)| s < target)
        .clamp(1, part.len() - 1);
    let (p0, s0) = part[hi - 1];
    let (p1, s1) = part[hi];
    let ds = (s1 - s0).max(1e-9);
    let t = ((target - s0) / ds).clamp(0., 1.);
    let pt = [p0[0] + (p1[0] - p0[0]) * t, p0[1] + (p1[1] - p0[1]) * t];
    let dx = p1[0] - p0[0];
    let dy = p1[1] - p0[1];
    let len = dx.hypot(dy).max(1e-9);
    Some((pt, [dx / len, dy / len]))
}

/// Extract the continuous sub-interval of `line` spanning normalized arc-length `[start_frac, end_frac]`.
pub fn slice_line_fraction(line: &Geometry, start_frac: f64, end_frac: f64) -> Option<Geometry> {
    let parts = course_parts(line);
    let total = course_length(&parts);
    if total <= 1e-6 {
        return None;
    }
    let a = start_frac.clamp(0., 1.) * total;
    let part = parts
        .iter()
        .filter(|part| part.len() >= 2)
        .find(|part| part.last().is_some_and(|&(_, s)| s >= a))?;
    let b = (end_frac.clamp(start_frac.clamp(0., 1.), 1.) * total).min(part.last()?.1);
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
    for &(pt, s) in part {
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

/// Project `target` onto `line`, returning `(projected_point, arc_fraction, distance_m)`.
pub fn project_onto_line(line: &Geometry, target: Point) -> Option<(Point, f64, f64)> {
    let parts = course_parts(line);
    let total = course_length(&parts).max(1e-9);
    let mut best: Option<(Point, f64, f64)> = None;
    for w in parts.iter().flat_map(|part| part.windows(2)) {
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

pub(crate) fn course_total_length_m(line: &Geometry) -> f64 {
    course_length(&course_parts(line))
}

fn course_parts(line: &Geometry) -> Vec<Vec<(Point, f64)>> {
    let mut along = 0.;
    trace_paths(line)
        .into_iter()
        .filter(|path| !path.is_empty())
        .map(|path| {
            let mut part: Vec<(Point, f64)> = Vec::with_capacity(path.len());
            for pos in path {
                let pt = xy(pos);
                if let Some(&(prev, _)) = part.last() {
                    along += (pt[0] - prev[0]).hypot(pt[1] - prev[1]);
                }
                part.push((pt, along));
            }
            part
        })
        .collect()
}

fn course_length(parts: &[Vec<(Point, f64)>]) -> f64 {
    parts
        .last()
        .and_then(|part| part.last())
        .map_or(0., |&(_, s)| s)
}

/// Spatial and 1D-course exclusion index keeping newly localized occurrences off already-occupied
/// ground.
#[derive(Default)]
pub struct Occupied {
    bounds_index: BoundsIndex,
    boxes: Vec<(Bounds, Point, f64)>,
    owners: Vec<Option<Id>>,
    owned: BTreeMap<Id, usize>,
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
        self.owners.push(None);
    }

    pub fn hold_disc(&mut self, owner: Id, center: Point, radius_m: f64) {
        let r = radius_m.max(0.);
        let b = Bounds(center[0] - r, center[1] - r, center[0] + r, center[1] + r);
        match self.owned.get(&owner) {
            Some(&at) => {
                self.bounds_index.replace(at, b);
                self.boxes[at] = (b, center, r);
            }
            None => {
                self.owned.insert(owner, self.boxes.len());
                self.bounds_index.push(b);
                self.boxes.push((b, center, r));
                self.owners.push(Some(owner));
            }
        }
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
        self.blocks(None, p, min_clearance_m)
    }

    pub fn blocks_other(&self, owner: Id, p: Point, min_clearance_m: f64) -> bool {
        self.blocks(Some(owner), p, min_clearance_m)
    }

    fn blocks(&self, owner: Option<Id>, p: Point, min_clearance_m: f64) -> bool {
        let pad = min_clearance_m.max(0.);
        let q = Bounds(p[0] - pad, p[1] - pad, p[0] + pad, p[1] + pad);
        for idx in self.bounds_index.query(q) {
            if owner.is_some() && self.owners[idx] == owner {
                continue;
            }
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

/// Sole localization scale test: true when an occurrence or constituent of anomaly scale
/// `localize_m` reaches the map's physical localization length (`resolve_m`).
fn resolves_localization(scale: ScaleContext, localize_m: f64) -> bool {
    localize_m >= scale.resolve_m
}

/// Sole articulation scale test: true when an occupied `Body`, `Ground` landform, or `Effect`
/// footprint of span `extent_m` reaches the map's physical detail length (`detail_m`).
fn resolves_articulation(scale: ScaleContext, extent_m: f64) -> bool {
    extent_m >= scale.detail_m
}

fn settled_uncertainty_m(scale: ScaleContext) -> f64 {
    scale.detail_m
}

const CLEAR_SHARE: f64 = 0.5;
const COVER_SAMPLES: i32 = 12;

/// Transitions decided by [`resolve`] on this map pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Decided {
    pub localized: bool,
    pub settled: bool,
    pub articulated: bool,
    pub decomposed: bool,
}

/// One resolved subject record after [`resolve`].
#[derive(Clone, Debug)]
pub struct Record<D> {
    pub subject: Subject<D>,
    pub inherited: bool,
    pub on_map: bool,
    pub(crate) decided: Decided,
}

impl<D> Record<D> {
    /// True when this map localized the occurrence for the first time.
    pub fn localized_here(&self) -> bool {
        self.decided.localized
    }

    /// True when this map articulated the subject's `Body` and `Ground` for the first time.
    pub fn articulated_here(&self) -> bool {
        self.decided.articulated
    }
}

/// Output of [`resolve`]: all carried/localized records, the persisted [`SubjectSet`] for
/// `ByteStore` and `Presences`, and the physical `ground` items emitted once by newly articulated
/// subjects on this map.
pub struct Resolved<
    D: Clone + serde::Serialize + serde::de::DeserializeOwned + Send + Sync + 'static,
    G,
> {
    pub records: Vec<Record<D>>,
    pub set: SubjectSet<D>,
    pub ground: Vec<G>,
}

/// Execute the progressive geographic resolution step for `family` on one map.
pub fn resolve<F: Family>(
    family: &F,
    kernel: &dyn SpatialKernel,
    scale: ScaleContext,
    parent: Option<&SubjectSet<F::Domain>>,
    known: Vec<Subject<F::Domain>>,
) -> Result<Resolved<F::Domain, F::Ground>, String> {
    let mut step = Step {
        family,
        kernel,
        scale,
        parent,
        records: Vec::new(),
        by_id: BTreeMap::new(),
        occupied: Occupied::new(),
        ground: Vec::new(),
    };
    step.inherit(known)?;
    step.open_distributions()?;
    step.localize()?;
    step.settle()?;
    step.articulate_decompose_manifest()?;
    let set = SubjectSet::from_subjects(step.records.iter().map(|r| r.subject.clone()).collect());
    Ok(Resolved {
        records: step.records,
        set,
        ground: step.ground,
    })
}

struct Step<'a, F: Family> {
    family: &'a F,
    kernel: &'a dyn SpatialKernel,
    scale: ScaleContext,
    parent: Option<&'a SubjectSet<F::Domain>>,
    records: Vec<Record<F::Domain>>,
    by_id: BTreeMap<Id, usize>,
    occupied: Occupied,
    ground: Vec<F::Ground>,
}

impl<F: Family> Step<'_, F> {
    fn push(&mut self, record: Record<F::Domain>) -> usize {
        let at = self.records.len();
        if record.on_map && !record.subject.is_distribution() {
            self.occupied.hold_disc(
                record.subject.place_id,
                record.subject.locus_point(),
                CLEAR_SHARE * record.subject.radii.extent_m,
            );
        }
        self.by_id.insert(record.subject.place_id, at);
        self.records.push(record);
        at
    }

    fn inherit(&mut self, known: Vec<Subject<F::Domain>>) -> Result<(), String> {
        let frame = self.scale.frame;
        if let Some(set) = self.parent {
            let mut carried = set.query(frame)?;
            carried.sort_by_key(|s| s.place_id);
            for subject in carried {
                let on_map = if subject.is_distribution() {
                    intersects(crate::store::geometry_bounds(&subject.geometry), frame)
                } else {
                    contains(frame, subject.locus_point())
                };
                self.push(Record {
                    subject,
                    inherited: true,
                    on_map,
                    decided: Decided::default(),
                });
            }
        }
        for subject in known {
            let on_map = contains(frame, subject.locus_point());
            match self.by_id.get(&subject.place_id) {
                Some(&at) => {
                    let held = &mut self.records[at].subject;
                    if subject.authority > held.authority {
                        held.authority = subject.authority;
                        if subject.authority.locks_position() && !held.articulated {
                            held.geometry = subject.geometry;
                            held.roles.locus = subject.roles.locus;
                        }
                    }
                    self.records[at].on_map = contains(frame, held.locus_point());
                }
                None => {
                    self.push(Record {
                        subject,
                        inherited: false,
                        on_map,
                        decided: Decided {
                            localized: true,
                            ..Decided::default()
                        },
                    });
                }
            }
        }
        Ok(())
    }

    fn open_distributions(&mut self) -> Result<(), String> {
        let mut specs = self.family.distributions(self.scale)?;
        specs.sort_by_key(|o| o.id);
        for spec in specs {
            if self.by_id.contains_key(&spec.id) {
                continue;
            }
            let covered = self.covered_share(&spec)?;
            if covered >= 1. {
                continue;
            }
            let DistributionSpec {
                id,
                kind,
                mut distribution,
                anchor,
                domain,
            } = spec;
            // Ground no finer than this map places features is all it can say about where the
            // ones it has not placed lie.
            distribution.uncertainty_m = distribution.uncertainty_m.max(self.scale.resolve_m);
            distribution.budget *= 1. - covered;
            distribution.claimed = self.claimed_on(&distribution)?;
            let support = distribution.support.clone();
            let subject = Subject::new(id, kind, support, domain)
                .with_anchor(anchor)
                .with_roles(RoleSet::default().with_distribution(distribution))
                .with_salience(super::container::Salience::Subordinate);
            let on_map = intersects(
                crate::store::geometry_bounds(&subject.geometry),
                self.scale.frame,
            );
            self.push(Record {
                subject,
                inherited: false,
                on_map,
                decided: Decided::default(),
            });
        }
        Ok(())
    }

    fn covered_share(&self, spec: &DistributionSpec<F::Domain>) -> Result<f64, String> {
        let held: Vec<_> = self
            .records
            .iter()
            .filter(|r| r.inherited && r.subject.kind == spec.kind)
            .filter_map(|r| r.subject.roles.distribution.as_ref())
            .collect();
        if held.is_empty() {
            return Ok(0.);
        }
        let support = Support::of(self.kernel, &spec.distribution.support)?;
        let chance = Chance::named(0, "distribution cover").about(&spec.id.to_bytes());
        let mut covered = 0;
        for sample in 0..COVER_SAMPLES {
            let p = point(support.anywhere(chance.nth(sample))?);
            for dist in &held {
                if self.kernel.distance(&p, &dist.support)? <= dist.uncertainty_m {
                    covered += 1;
                    break;
                }
            }
        }
        Ok(f64::from(covered) / f64::from(COVER_SAMPLES))
    }

    fn claimed_on(&self, distribution: &Distribution) -> Result<f64, String> {
        let mut claimed = 0.;
        for record in self.records.iter().filter(|r| !r.subject.is_distribution()) {
            if record
                .subject
                .relations
                .iter()
                .any(|rel| matches!(rel, SemanticRelation::PartOf { .. }))
            {
                continue;
            }
            let cost = self.family.accounted_budget(&record.subject);
            if cost <= 0. {
                continue;
            }
            let at = point(record.subject.locus_point());
            if self.kernel.distance(&at, &distribution.support)? <= distribution.uncertainty_m {
                claimed += cost;
            }
        }
        Ok(claimed.min(distribution.budget))
    }

    fn localize(&mut self) -> Result<(), String> {
        let frame = self.scale.frame;
        let dists: Vec<usize> = (0..self.records.len())
            .filter(|&i| self.records[i].subject.is_distribution())
            .collect();
        for at in dists {
            let whole = self.records[at].subject.clone();
            let Some(distribution) = whole.roles.distribution.as_ref() else {
                continue;
            };
            let mut sequence = Sequence::of(self.kernel, whole.place_id, distribution)?;
            while let Some(drawn) = sequence.next_occurrence()? {
                let radii = self.family.radii(&whole, drawn.magnitude);
                if !resolves_localization(self.scale, radii.localize_m) {
                    break;
                }
                let inherited = self.by_id.contains_key(&drawn.id)
                    || self.parent.is_some_and(|set| set.contains_id(drawn.id));
                if inherited || !contains(frame, drawn.nominal) {
                    continue;
                }
                let search = Search {
                    at: drawn.nominal,
                    within_m: distribution.uncertainty_m,
                    distribution: Some(&whole),
                    established: None,
                };
                let Some(site) = self.choose(&search, drawn.id, radii.extent_m)? else {
                    continue;
                };
                let occ = self
                    .family
                    .localize(drawn.id, &whole, drawn.magnitude, &site)?;
                if !resolves_localization(self.scale, occ.radii.localize_m)
                    || self.occupied.blocks_other(
                        drawn.id,
                        occ.at,
                        CLEAR_SHARE * occ.radii.extent_m,
                    )
                {
                    continue;
                }
                let subject = self.established(drawn.id, occ, settled_uncertainty_m(self.scale));
                self.push(Record {
                    subject,
                    inherited: false,
                    on_map: true,
                    decided: Decided {
                        localized: true,
                        settled: true,
                        ..Decided::default()
                    },
                });
            }
        }
        Ok(())
    }

    fn established(
        &self,
        id: Id,
        occ: Occurrence<F::Domain>,
        uncertainty_m: f64,
    ) -> Subject<F::Domain> {
        let mut roles = RoleSet::default().with_locus(occ.at, uncertainty_m);
        roles.stretch = occ.stretch;
        Subject::new(id, occ.kind, occ.geometry, occ.domain)
            .with_anchor(occ.anchor)
            .with_roles(roles)
            .with_salience(occ.salience)
            .with_radii(occ.radii)
    }

    fn choose(
        &self,
        search: &Search<'_, F::Domain>,
        id: Id,
        extent_m: f64,
    ) -> Result<Option<Site>, String> {
        let within = search.within_m.max(f64::MIN_POSITIVE);
        let nearness = |site: &Site| {
            let d = (site.point[0] - search.at[0]).hypot(site.point[1] - search.at[1]);
            (1. - (d / within).powi(2)).max(0.)
        };
        let clear = CLEAR_SHARE * extent_m;
        let sites = self.family.sites(search)?.into_iter().filter(|site| {
            contains(self.scale.frame, site.point)
                && !self.occupied.blocks_other(id, site.point, clear)
        });
        Ok(Chance::named(0, "settle a place")
            .about(&id.to_bytes())
            .weighted(
                sites,
                |site| site.point,
                |site| site.weight * nearness(site),
            ))
    }

    fn nearest(
        &self,
        search: &Search<'_, F::Domain>,
        id: Id,
        extent_m: f64,
    ) -> Result<Option<Site>, String> {
        let off = |site: &Site| (site.point[0] - search.at[0]).hypot(site.point[1] - search.at[1]);
        let clear = CLEAR_SHARE * extent_m;
        Ok(self
            .family
            .sites(search)?
            .into_iter()
            .filter(|site| {
                contains(self.scale.frame, site.point)
                    && !self.occupied.blocks_other(id, site.point, clear)
            })
            .min_by(|a, b| off(a).total_cmp(&off(b))))
    }

    fn settle(&mut self) -> Result<(), String> {
        let settled = settled_uncertainty_m(self.scale);
        for at in 0..self.records.len() {
            let record = &self.records[at];
            let subject = &record.subject;
            if subject.is_distribution()
                || !record.on_map
                || subject.articulated
                || subject.uncertainty_m() <= settled
            {
                continue;
            }
            let mut within_m = if subject.authority.locks_position() {
                settled
            } else {
                subject.uncertainty_m()
            };
            let mut search = Search {
                at: subject.locus_point(),
                within_m,
                distribution: None,
                established: Some(subject),
            };
            let mut site = self.choose(&search, subject.place_id, subject.radii.extent_m)?;
            while site.is_none()
                && !subject.authority.is_authored()
                && within_m < self.scale.diagonal_m
            {
                within_m *= 2.;
                search.within_m = within_m;
                site = self.nearest(&search, subject.place_id, subject.radii.extent_m)?;
            }
            let Some(site) = site else {
                continue;
            };
            let mut moved = subject.clone();
            moved.anchor = site.anchor;
            moved.roles.locus = Some(Locus::new(site.point, settled));
            self.family.settle(&mut moved, &site)?;
            self.occupied.hold_disc(
                moved.place_id,
                site.point,
                CLEAR_SHARE * moved.radii.extent_m,
            );
            let record = &mut self.records[at];
            record.subject = moved;
            record.decided.settled = true;
        }
        Ok(())
    }

    fn articulate_decompose_manifest(&mut self) -> Result<(), String> {
        let mut work: Vec<usize> = (0..self.records.len())
            .filter(|&i| self.records[i].on_map && !self.records[i].subject.is_distribution())
            .rev()
            .collect();
        while let Some(at) = work.pop() {
            let mut subject = self.records[at].subject.clone();
            let mut decided = self.records[at].decided;
            if !subject.articulated && resolves_articulation(self.scale, subject.radii.extent_m) {
                let art = self.family.articulate(&mut subject)?;
                if !art.is_empty() {
                    if let Some(body) = art.body {
                        subject.roles.body = Some(body);
                    }
                    subject.articulated = true;
                    decided.articulated = true;
                    self.ground.extend(art.ground);
                }
            }
            let mut parts = Vec::new();
            if !subject.decomposed
                && subject
                    .radii
                    .constituent_m
                    .is_some_and(|m| resolves_localization(self.scale, m))
            {
                parts = self.family.decompose(&subject)?;
                subject.decomposed = true;
                decided.decomposed = true;
            }
            let mut effects = self.family.effects(&subject)?;
            for effect in &mut effects {
                if resolves_articulation(self.scale, effect.reach_m) {
                    effect.footprint = self.family.effect_footprint(&subject, effect)?;
                }
            }
            subject.roles.effects = effects;
            let whole = subject.place_id;
            self.records[at].subject = subject;
            self.records[at].decided = decided;
            for (number, part) in parts.into_iter().enumerate() {
                let id = constituent_id(whole, number);
                if self.by_id.contains_key(&id)
                    || self.parent.is_some_and(|set| set.contains_id(id))
                {
                    continue;
                }
                let on_map = contains(self.scale.frame, part.at);
                let uncertainty = settled_uncertainty_m(self.scale);
                let subject = self
                    .established(id, part, uncertainty)
                    .with_relation(SemanticRelation::PartOf { whole });
                let made = self.push(Record {
                    subject,
                    inherited: false,
                    on_map,
                    decided: Decided {
                        localized: true,
                        settled: true,
                        ..Decided::default()
                    },
                });
                if on_map {
                    work.push(made);
                }
            }
        }
        Ok(())
    }
}

fn constituent_id(whole: Id, number: usize) -> Id {
    let mut name = *b"part\0\0\0\0\0\0\0\0";
    name[4..].copy_from_slice(&(number as u64).to_le_bytes());
    Id::v5(whole, &name)
}

fn point(p: Point) -> Geometry {
    Geometry::Point {
        coordinates: Position::XY(p),
    }
}
