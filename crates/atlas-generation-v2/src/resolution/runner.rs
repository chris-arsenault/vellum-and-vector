//! The scale step: what one map decides about a family's features.
//!
//! [`resolve`] runs the same step for every family at every scale. It carries what coarser maps
//! held, opens the populations this map has evidence for, walks each population's fixed member
//! sequence and establishes the members this map can show, settles each place among the
//! family's evidence sites without leaving the extent a coarser map searched, and asks for a
//! body and for parts once the sizes that go with them show. The family ([`Family`]) supplies
//! how; this file alone decides when, in [`shows`].
use super::{
    container::{Locus, RoleSet, SemanticRelation, Subject, SubjectSet},
    family::{Family, Member, Opening, Search, Site},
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

/// Sample a point and unit tangent along a course at normalized arc-length `frac` in `[0, 1]`.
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

/// Extract the piece of a course spanning normalized arc-length `[start_frac, end_frac]` in
/// `[0, 1]`. A piece never crosses a gap in its course: it ends where the part it starts on
/// ends.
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

/// Project a world-space point onto `line`, returning `(projected_point, arc_fraction, distance_m)`.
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

/// Every part of a course in order, each vertex with its distance along the course. A course
/// in several parts, as a river that a lake interrupts, is measured along its parts: a gap
/// between two parts has no length and nothing lies in it.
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

/// The length of a course along its parts.
fn course_length(parts: &[Vec<(Point, f64)>]) -> f64 {
    parts
        .last()
        .and_then(|part| part.last())
        .map_or(0., |&(_, s)| s)
}

/// Spatial and 1D-course exclusion index populated by reconciled commitments before peer
/// discovery runs, preventing duplicate realizations over already-settled ground.
#[derive(Default)]
pub struct Occupied {
    bounds_index: BoundsIndex,
    boxes: Vec<(Bounds, Point, f64)>,
    /// The feature each box is the ground of, for boxes that are one feature's own.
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

    /// Hold a disc as the ground of the feature `owner`, in place of any it held before.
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
        self.owners.push(None);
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

    /// Whether ground other than the feature `owner`'s own lies within the clearance of `p`.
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

/// Whether a map can draw something this size: the one place a physical extent meets a map's
/// mesh.
fn shows(scale: ScaleContext, size_m: f64) -> bool {
    scale.resolves_extent(size_m)
}

/// Whether a map notes a feature known this far, and so holds it as an individual: the one
/// place renown meets a map's scale.
fn notes(scale: ScaleContext, renown_m: f64) -> bool {
    scale.notes_renown(renown_m)
}

/// The slack a place is left with once this map has settled it: the finest ground the map reads.
/// A finer map settles it again inside that, so a place never leaves an earlier search.
fn settled_slack_m(scale: ScaleContext) -> f64 {
    scale.finest_m
}

/// The share of a feature's extent kept clear of other features of its family when a place is
/// chosen for it.
const CLEAR_SHARE: f64 = 0.5;
/// The places on an opening's support tested against inherited populations to find how much of
/// it a coarser map already holds.
const COVER_SAMPLES: i32 = 12;

/// What this map decided about a feature. A family shapes the ground for what was decided here
/// and leaves alone what a coarser map already built.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Decided {
    /// It became an individual on this map.
    pub established: bool,
    /// Its place was settled on this map, within the search a coarser map left open.
    pub settled: bool,
    /// It was given its body on this map.
    pub bodied: bool,
    /// Its parts became individuals on this map.
    pub parted: bool,
}

/// One feature after the step, with what this map decided about it.
#[derive(Clone, Debug)]
pub struct Record<D> {
    pub subject: Subject<D>,
    /// Held by a coarser map before this one.
    pub inherited: bool,
    /// Its place lies on this map. A feature off the map is carried unchanged: it is here only
    /// because its body or an effect reaches in.
    pub on_map: bool,
    pub decided: Decided,
}

/// Everything a family holds on a map after the step.
pub struct Resolved<
    D: Clone + serde::Serialize + serde::de::DeserializeOwned + Send + Sync + 'static,
> {
    pub records: Vec<Record<D>>,
    /// The same subjects as a set to store with the map and hand to finer maps.
    pub set: SubjectSet<D>,
}

/// Run the scale step for one family on one map.
///
/// `parent` is the family's set on the coarser map this one refines, if there is one. `known`
/// holds individuals that exist apart from any population: authored features, and features a
/// coarser process already built. A known individual replaces an inherited one of the same
/// identity when its authority is no lower.
pub fn resolve<F: Family>(
    family: &F,
    kernel: &dyn SpatialKernel,
    scale: ScaleContext,
    parent: Option<&SubjectSet<F::Domain>>,
    known: Vec<Subject<F::Domain>>,
) -> Result<Resolved<F::Domain>, String> {
    let mut step = Step {
        family,
        kernel,
        scale,
        parent,
        records: Vec::new(),
        by_id: BTreeMap::new(),
        occupied: Occupied::new(),
    };
    step.inherit(known)?;
    step.open()?;
    step.place()?;
    step.settle()?;
    step.articulate()?;
    let set = SubjectSet::from_subjects(step.records.iter().map(|r| r.subject.clone()).collect());
    Ok(Resolved {
        records: step.records,
        set,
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
}

impl<F: Family> Step<'_, F> {
    fn push(&mut self, record: Record<F::Domain>) -> usize {
        let at = self.records.len();
        if record.on_map && !record.subject.is_open() {
            self.occupied.hold_disc(
                record.subject.place_id,
                record.subject.locus_point(),
                CLEAR_SHARE * record.subject.sizes.extent_m,
            );
        }
        self.by_id.insert(record.subject.place_id, at);
        self.records.push(record);
        at
    }

    /// Carry what the coarser map held, and take in the individuals known apart from it.
    fn inherit(&mut self, known: Vec<Subject<F::Domain>>) -> Result<(), String> {
        let frame = self.scale.frame;
        if let Some(set) = self.parent {
            let mut carried = set.query(frame)?;
            carried.sort_by_key(|s| s.place_id);
            for subject in carried {
                let on_map = contains(frame, subject.locus_point());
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
                    if subject.authority >= self.records[at].subject.authority {
                        self.records[at].subject = subject;
                        self.records[at].on_map = on_map;
                    }
                }
                None => {
                    self.push(Record {
                        subject,
                        inherited: false,
                        on_map,
                        decided: Decided {
                            established: true,
                            ..Decided::default()
                        },
                    });
                }
            }
        }
        Ok(())
    }

    /// Open the populations this map has evidence for and no coarser map already holds.
    fn open(&mut self) -> Result<(), String> {
        let mut openings = self.family.openings(self.scale)?;
        openings.sort_by_key(|o| o.id);
        for opening in openings {
            if self.by_id.contains_key(&opening.id) {
                continue;
            }
            let covered = self.covered_share(&opening)?;
            if covered >= 1. {
                continue;
            }
            let Opening {
                id,
                kind,
                mut population,
                anchor,
                domain,
            } = opening;
            population.budget *= 1. - covered;
            population.claimed = self.claimed_on(&population)?;
            let support = population.support.clone();
            let subject = Subject::new(id, kind, support, domain)
                .with_anchor(anchor)
                .with_roles(RoleSet::default().with_population(population))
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

    /// The share of an opening's support that an inherited population of its kind already holds.
    fn covered_share(&self, opening: &Opening<F::Domain>) -> Result<f64, String> {
        let held: Vec<_> = self
            .records
            .iter()
            .filter(|r| r.inherited && r.subject.kind == opening.kind)
            .filter_map(|r| r.subject.roles.population.as_ref())
            .collect();
        if held.is_empty() {
            return Ok(0.);
        }
        let support = Support::of(self.kernel, &opening.population.support)?;
        let chance = Chance::named(0, "population cover").about(&opening.id.to_bytes());
        let mut covered = 0;
        for sample in 0..COVER_SAMPLES {
            let p = point(support.anywhere(chance.nth(sample))?);
            for population in &held {
                if self.kernel.distance(&p, &population.support)? <= population.search_m {
                    covered += 1;
                    break;
                }
            }
        }
        Ok(f64::from(covered) / f64::from(COVER_SAMPLES))
    }

    /// The budget individuals already on a new population's support hold.
    fn claimed_on(&self, population: &super::container::Population) -> Result<f64, String> {
        let mut claimed = 0.;
        for record in self.records.iter().filter(|r| !r.subject.is_open()) {
            let cost = self.family.cost(&record.subject);
            if cost <= 0. {
                continue;
            }
            let at = point(record.subject.locus_point());
            if self.kernel.distance(&at, &population.support)? <= population.search_m {
                claimed += cost;
            }
        }
        Ok(claimed.min(population.budget))
    }

    /// Walk each population's members and establish those this map shows and holds.
    fn place(&mut self) -> Result<(), String> {
        let frame = self.scale.frame;
        let open: Vec<usize> = (0..self.records.len())
            .filter(|&i| self.records[i].subject.is_open())
            .collect();
        for at in open {
            let whole = self.records[at].subject.clone();
            let Some(population) = whole.roles.population.as_ref() else {
                continue;
            };
            let mut sequence = Sequence::of(self.kernel, whole.place_id, population)?;
            // Where the members a map of this breadth marks are, on the map or beyond it, so
            // maps of neighbouring ground mark the same ones.
            let mut marked: Vec<Point> = Vec::new();
            while let Some(drawn) = sequence.next_member()? {
                // A member is known no further than it stands out among its own. Members come
                // largest first, a larger member is known further and stands out further, so
                // once one is not noted on this map none after it is.
                let sizes = self.family.sizes(&whole, drawn.magnitude);
                if !notes(self.scale, sizes.renown_m.min(drawn.standing_m)) {
                    break;
                }
                // A coarser map may have established this member, on this map or just off it.
                let inherited = self.by_id.contains_key(&drawn.id)
                    || match self.parent {
                        Some(set) => set.get(drawn.id)?.is_some(),
                        None => false,
                    };
                // Beside a greater one of its own a member does not stand apart on this map:
                // a flight of falls is one mark until a map can part them.
                let apart = marked.iter().all(|&greater| {
                    (greater[0] - drawn.nominal[0]).hypot(greater[1] - drawn.nominal[1])
                        >= self.scale.noted_m()
                });
                if inherited || apart {
                    marked.push(drawn.nominal);
                }
                if inherited || !apart || !contains(frame, drawn.nominal) {
                    continue;
                }
                let search = Search {
                    at: drawn.nominal,
                    within_m: population.search_m,
                    population: Some(&whole),
                    individual: None,
                };
                let Some(site) = self.choose(&search, drawn.id, sizes.extent_m)? else {
                    continue;
                };
                let member = self
                    .family
                    .member(drawn.id, &whole, drawn.magnitude, &site)?;
                // The form it took may make it less notable than its share promised, or need
                // more ground than the site has clear of its neighbours.
                if !notes(self.scale, member.sizes.renown_m.min(drawn.standing_m))
                    || self.occupied.blocks_other(
                        drawn.id,
                        member.at,
                        CLEAR_SHARE * member.sizes.extent_m,
                    )
                {
                    continue;
                }
                let subject = self.individual(drawn.id, member, settled_slack_m(self.scale));
                self.push(Record {
                    subject,
                    inherited: false,
                    on_map: true,
                    decided: Decided {
                        established: true,
                        settled: true,
                        ..Decided::default()
                    },
                });
            }
        }
        Ok(())
    }

    /// A member as an individual whose place is left `slack_m` open.
    fn individual(&self, id: Id, member: Member<F::Domain>, slack_m: f64) -> Subject<F::Domain> {
        let mut roles = RoleSet::default().with_locus(member.at, slack_m);
        roles.stretch = member.stretch;
        Subject::new(id, member.kind, member.geometry, member.domain)
            .with_anchor(member.anchor)
            .with_roles(roles)
            .with_salience(member.salience)
            .with_sizes(member.sizes)
    }

    /// The site chance favours for the feature `id` among those the family offers in the search.
    /// Each site draws for itself by its own position, so a site's draw does not change when
    /// other sites come or go, and nearer sites weigh more: at the edge of the search a site
    /// weighs nothing.
    fn choose(
        &self,
        search: &Search<'_, F::Domain>,
        id: Id,
        extent_m: f64,
    ) -> Result<Option<Site>, String> {
        let within = search.within_m.max(f64::MIN_POSITIVE);
        let nearness = |site: &Site| {
            let d = (site.point[0] - search.at[0]).hypot(site.point[1] - search.at[1]);
            1. - (d / within).powi(2)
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

    /// The site nearest the search's centre among those the family offers in the search: where
    /// a feature goes when the slack it was left holds no site, so that it moves no further
    /// than the ground it needs has moved.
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

    /// Settle every individual on this map whose place a coarser map left more open than this
    /// map can settle. One that already has its body stays where its ground was drawn. A pinned
    /// place is exact, so it is searched no further than that. Within the slack it was left,
    /// chance weighs the sites. Where that slack holds no site at all, as when a finer map
    /// traces its river a little way off, the feature goes to the nearest site there is: it is
    /// not dropped, and it moves no further than its ground has. An authored feature is never
    /// searched for beyond what its author allowed.
    fn settle(&mut self) -> Result<(), String> {
        let settled = settled_slack_m(self.scale);
        for at in 0..self.records.len() {
            let record = &self.records[at];
            let subject = &record.subject;
            if subject.is_open()
                || !record.on_map
                || subject.roles.body.is_some()
                || subject.slack_m() <= settled
            {
                continue;
            }
            let mut within_m = if subject.authority.locks_position() {
                settled
            } else {
                subject.slack_m()
            };
            let mut search = Search {
                at: subject.locus_point(),
                within_m,
                population: None,
                individual: Some(subject),
            };
            let mut site = self.choose(&search, subject.place_id, subject.sizes.extent_m)?;
            while site.is_none()
                && !subject.authority.is_authored()
                && within_m < self.scale.diagonal_m
            {
                within_m *= 2.;
                search.within_m = within_m;
                site = self.nearest(&search, subject.place_id, subject.sizes.extent_m)?;
            }
            let Some(site) = site else {
                continue;
            };
            let mut moved = subject.clone();
            moved.anchor = site.anchor;
            moved.roles.locus = Some(Locus::new(site.point, settled));
            self.family.reseat(&mut moved, &site)?;
            self.occupied.hold_disc(
                moved.place_id,
                site.point,
                CLEAR_SHARE * moved.sizes.extent_m,
            );
            let record = &mut self.records[at];
            record.subject = moved;
            record.decided.settled = true;
        }
        Ok(())
    }

    /// Give each individual on this map its body and its parts where their sizes show, and its
    /// effects. Parts are individuals, so they are articulated in turn.
    fn articulate(&mut self) -> Result<(), String> {
        let mut work: Vec<usize> = (0..self.records.len())
            .filter(|&i| self.records[i].on_map && !self.records[i].subject.is_open())
            .rev()
            .collect();
        while let Some(at) = work.pop() {
            let mut subject = self.records[at].subject.clone();
            let mut decided = self.records[at].decided;
            if subject.roles.body.is_none() && shows(self.scale, subject.sizes.extent_m) {
                if let Some(body) = self.family.body(&subject)? {
                    subject.roles.body = Some(body);
                    decided.bodied = true;
                }
            }
            // Its parts lie within it, so a part is known no further than its whole is broad:
            // a map holds them as individuals once it can tell them apart.
            let mut parts = Vec::new();
            let whole_m = subject.sizes.extent_m;
            if !subject.parted
                && subject
                    .sizes
                    .part_m
                    .is_some_and(|part_m| notes(self.scale, part_m.min(whole_m)))
            {
                parts = self.family.parts(&subject)?;
                subject.parted = true;
                decided.parted = true;
            }
            let mut effects = self.family.effects(&subject)?;
            for effect in &mut effects {
                if shows(self.scale, effect.reach_m) {
                    effect.footprint = self.family.outline(&subject, effect)?;
                }
            }
            subject.roles.effects = effects;
            let whole = subject.place_id;
            self.records[at].subject = subject;
            self.records[at].decided = decided;
            for (number, part) in parts.into_iter().enumerate() {
                let id = part_id(whole, number);
                if self.by_id.contains_key(&id) {
                    continue;
                }
                let on_map = contains(self.scale.frame, part.at);
                // A part sits where its whole put it: no finer map looks for a better place.
                let subject = self
                    .individual(id, part, 0.)
                    .with_relation(SemanticRelation::PartOf { whole });
                let made = self.push(Record {
                    subject,
                    inherited: false,
                    on_map,
                    decided: Decided {
                        established: true,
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

/// The identity of part `number` of `whole`.
fn part_id(whole: Id, number: usize) -> Id {
    let mut name = *b"part\0\0\0\0\0\0\0\0";
    name[4..].copy_from_slice(&(number as u64).to_le_bytes());
    Id::v5(whole, &name)
}

fn point(p: Point) -> Geometry {
    Geometry::Point {
        coordinates: Position::XY(p),
    }
}
