use super::*;
use crate::chance::Chance;
use crate::intent::{GeographicIntent, GeographicOutcome, Placement};
#[cfg(test)]
#[path = "instruction_tests.rs"]
mod tests;

enum PlacementResult {
    Bound(Id),
    Unmet(String),
}
enum ReachLocation {
    Anywhere,
    Distance(Geometry, f64),
    Intersects(Geometry),
    Inside(Geometry),
}
impl ReachLocation {
    fn accepts(&self, k: &dyn SpatialKernel, shape: &Geometry) -> Result<bool, String> {
        match self {
            Self::Anywhere => Ok(true),
            Self::Distance(point, radius) => Ok(k.distance(point, shape)? <= *radius),
            Self::Intersects(target) => k.relation(target, shape, Predicate::Intersects),
            Self::Inside(target) => k.relation(target, shape, Predicate::Covers),
        }
    }
}
impl WaterNetwork {
    pub(super) fn capture_bindings(&mut self, parent: &Self) {
        for (&id, binding) in &parent.bindings {
            if self.reaches.iter().any(|r| r.id == binding.reach) {
                self.bindings.insert(id, binding.clone());
                if let Some(reason) = parent.notices.get(&id) {
                    self.notices.insert(id, reason.clone());
                }
            }
        }
    }
    pub(super) fn realize_rivers(
        &mut self,
        d: &Domain<'_>,
        seed: u64,
        (declarations, upstream): RiverDeclarations<'_>,
    ) -> Result<(), String> {
        let mut waiting = Vec::new();
        let mut ids = std::collections::BTreeSet::new();
        for intent in declarations {
            intent.validate()?;
            if intent.outcome != GeographicOutcome::River || !ids.insert(intent.id) {
                return Err(
                    "River instructions need distinct identities and a river outcome".into(),
                );
            }
            waiting.push(intent);
        }
        // Resolve constrained reaches ahead of free names. A drawn tributary
        // can join another newly drawn river once its receiving course exists.
        waiting.sort_by_key(|i| (!i.required, matches!(i.placement, Placement::Anywhere)));
        let mut reasons = BTreeMap::new();
        while !waiting.is_empty() {
            if let Some(slot) = self.next_binding(d, seed, &waiting, upstream, &mut reasons)? {
                waiting.remove(slot);
                continue;
            }
            // An explicit request may prefer its location while still requiring a river.
            let mut relaxed = None;
            for (slot, intent) in waiting
                .iter()
                .enumerate()
                .filter(|(_, i)| i.prefer_location)
            {
                if let Some(id) =
                    self.select_reach(d.kernel, seed, intent, &ReachLocation::Anywhere)?
                {
                    self.bind(intent, id);
                    let reason = reasons
                        .remove(&intent.id)
                        .unwrap_or_else(|| "Referenced geography was unavailable".into());
                    self.notices
                        .insert(intent.id, format!("Placed elsewhere. {reason}"));
                    relaxed = Some(slot);
                    break;
                }
            }
            if let Some(slot) = relaxed {
                waiting.remove(slot);
                continue;
            }
            for intent in waiting.drain(..) {
                let reason = reasons.remove(&intent.id).unwrap_or_else(|| {
                    "The referenced river instructions depend on each other".into()
                });
                if intent.required {
                    return Err(format!("{}: {reason}", intent.name));
                }
                self.notices.insert(intent.id, reason);
            }
        }
        Ok(())
    }
    fn next_binding(
        &mut self,
        d: &Domain<'_>,
        seed: u64,
        waiting: &[&GeographicIntent],
        upstream: &dyn Fn(Id) -> Option<Geometry>,
        reasons: &mut BTreeMap<Id, String>,
    ) -> Result<Option<usize>, String> {
        for (slot, intent) in waiting.iter().enumerate() {
            if intent
                .references()
                .iter()
                .any(|id| waiting.iter().any(|i| i.id == *id))
            {
                continue;
            }
            match self.place_declaration(d, seed, intent, upstream)? {
                PlacementResult::Bound(reach) => {
                    self.bind(intent, reach);
                    return Ok(Some(slot));
                }
                PlacementResult::Unmet(reason) => {
                    reasons.insert(intent.id, reason);
                }
            }
        }
        Ok(None)
    }
    fn bind(&mut self, instruction: &GeographicIntent, reach: Id) {
        self.notices.remove(&instruction.id);
        self.bindings.insert(
            instruction.id,
            RiverBinding {
                reach,
                name: instruction.name.clone(),
            },
        );
    }
    fn place_declaration(
        &mut self,
        d: &Domain<'_>,
        seed: u64,
        intent: &GeographicIntent,
        upstream: &dyn Fn(Id) -> Option<Geometry>,
    ) -> Result<PlacementResult, String> {
        if let Placement::Along { course } = &intent.placement {
            return self.draw_declared(d, intent, course);
        }
        let reference = |id| self.feature_geometry(id).or_else(|| upstream(id));
        let Some(location) = location(d.kernel, intent, &reference)? else {
            return Ok(PlacementResult::Unmet(
                "The referenced geography is unavailable or provides no separating gap".into(),
            ));
        };
        Ok(self
            .select_reach(d.kernel, seed, intent, &location)?
            .map(PlacementResult::Bound)
            .unwrap_or_else(|| {
                PlacementResult::Unmet(
                    "No unclaimed river reach satisfies the requested placement".into(),
                )
            }))
    }
    fn select_reach(
        &self,
        k: &dyn SpatialKernel,
        seed: u64,
        intent: &GeographicIntent,
        location: &ReachLocation,
    ) -> Result<Option<Id>, String> {
        let fixed = self.bindings.get(&intent.id).map(|b| b.reach).or_else(|| {
            self.reaches
                .iter()
                .find(|r| r.id == intent.id)
                .map(|r| r.id)
        });
        let draw = Chance::for_seed(seed, "river declaration placement")
            .about(&intent.id.to_bytes())
            .nth(intent.placement_roll as i32);
        let mut best = None;
        for reach in &self.reaches {
            if fixed.is_some_and(|id| id != reach.id) || self.claimed(reach.id, intent.id) {
                continue;
            }
            let existing =
                fixed == Some(reach.id) && matches!(intent.placement, Placement::Existing { .. });
            if !existing && !location.accepts(k, &reach.geometry)? {
                continue;
            }
            let length = k.length(&reach.geometry)?.max(0.01);
            let fit = (length / intent.reach).ln().abs();
            let score = fit + draw.about(&reach.id.to_bytes()).unit([0., 0.]) * 0.55;
            if best.is_none_or(|(prior, _)| score < prior) {
                best = Some((score, reach.id));
            }
        }
        Ok(best.map(|(_, id)| id))
    }
    fn claimed(&self, reach: Id, instruction: Id) -> bool {
        self.bindings
            .iter()
            .any(|(&id, binding)| id != instruction && binding.reach == reach)
    }
    fn draw_declared(
        &mut self,
        d: &Domain<'_>,
        intent: &GeographicIntent,
        course: &[Point],
    ) -> Result<PlacementResult, String> {
        let existing = self.native_reach_id(intent.id);
        if let Some(r) = self.reaches.iter().find(|r| r.id == existing) {
            return Ok(
                if same_course(d.kernel, &r.geometry, course)? && !self.claimed(r.id, intent.id) {
                    PlacementResult::Bound(r.id)
                } else {
                    PlacementResult::Unmet(
                        "The drawn course conflicts with an existing reach".into(),
                    )
                },
            );
        }
        let mut pin = RiverPin {
            id: intent.id,
            course: course.to_vec(),
            exact: !intent.prefer_location,
            joins: None,
            tolerance_m: if intent.prefer_location {
                intent.reach
            } else {
                0.
            },
        };
        let Err(reason) = self.adopt_course(d, &pin) else {
            return Ok(PlacementResult::Bound(intent.id));
        };
        let endpoint = point(*course.last().ok_or("A river course needs an outlet")?);
        let tolerance = if pin.exact { 0.001 } else { pin.tolerance_m };
        let mut recipient = None;
        for r in &self.reaches {
            let distance = d.kernel.distance(&endpoint, &r.geometry)?;
            if distance <= tolerance && recipient.is_none_or(|(_, best)| distance < best) {
                recipient = Some((r.id, distance));
            }
        }
        if let Some((target, _)) = recipient {
            pin.joins = Some(target);
            return Ok(match self.adopt_course(d, &pin) {
                Ok(()) => PlacementResult::Bound(intent.id),
                Err(message) => PlacementResult::Unmet(message),
            });
        }
        Ok(PlacementResult::Unmet(reason))
    }
}
fn same_course(k: &dyn SpatialKernel, shape: &Geometry, course: &[Point]) -> Result<bool, String> {
    let start = crate::spatial::trace_paths(shape)
        .first()
        .and_then(|p| p.first())
        .copied()
        .map(xy);
    let aligned = match (start, course.first()) {
        (Some(a), Some(&b)) => k.distance(&point(a), &point(b))? <= 0.001,
        _ => false,
    };
    let wanted = trace(course);
    Ok(aligned
        && k.relation(shape, &wanted, Predicate::Covers)?
        && k.relation(&wanted, shape, Predicate::Covers)?)
}
fn location(
    k: &dyn SpatialKernel,
    intent: &GeographicIntent,
    lookup: &dyn Fn(Id) -> Option<Geometry>,
) -> Result<Option<ReachLocation>, String> {
    Ok(Some(match &intent.placement {
        Placement::Anywhere => ReachLocation::Anywhere,
        Placement::Existing { point: p } => ReachLocation::Distance(point(*p), intent.reach),
        Placement::At { point: p } => ReachLocation::Distance(point(*p), 0.01),
        Placement::Near { point: p, radius } => ReachLocation::Distance(point(*p), *radius),
        Placement::Within { outline } => {
            let mut ring: Vec<_> = outline.iter().copied().map(Position::XY).collect();
            if ring.first() != ring.last() {
                ring.push(ring[0]);
            }
            ReachLocation::Intersects(k.canonical(&Geometry::Polygon {
                coordinates: vec![ring],
            })?)
        }
        Placement::Inside { feature } => {
            let Some(g) = lookup(*feature) else {
                return Ok(None);
            };
            if atlas_map::regions::polygon(g.clone()).is_none() {
                return Ok(None);
            }
            ReachLocation::Inside(g)
        }
        Placement::Between { first, second } => {
            let (Some(a), Some(b)) = (lookup(*first), lookup(*second)) else {
                return Ok(None);
            };
            let [a, b] = k.nearest_points(&a, &b)?.map(xy);
            if a == b {
                return Ok(None);
            }
            ReachLocation::Intersects(trace(&[a, b]))
        }
        Placement::Along { .. } => {
            return Err("A drawn course must be validated as a river pin".into())
        }
    }))
}
