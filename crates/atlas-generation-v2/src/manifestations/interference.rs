use super::construction::Space;
use super::*;
use crate::{chance::Chance, magic_foundations::SourceBody};
use atlas_map::spatial::BoundsIndex;

fn reaction(a: &Influence, b: &Influence) -> Option<Reaction> {
    use Domain::*;
    let (left, right) = if a.domain < b.domain { (a, b) } else { (b, a) };
    Some(match (left.domain, right.domain) {
        (Fire, Aurora) => Reaction::CrackedRim,
        (Fire, Pressure) => Reaction::SteamShore,
        (Fire, Greenwood) => Reaction::ScaldedSpring,
        (Fire, Salt) => Reaction::BurntClean,
        (Aurora, Pressure) => Reaction::BreachedCoast,
        (Aurora, Greenwood) => Reaction::FrozenForest,
        (Aurora, Salt) if right.kind == Landscape::BarrowHeath => Reaction::PreservedDead,
        (Pressure, Greenwood) => Reaction::SaltedSpring,
        (Pressure, Salt) => Reaction::FogSabkha,
        (Greenwood, Salt) => Reaction::DyingTrees,
        _ => return None,
    })
}
pub(super) fn meet(s: &Space<'_>, out: &mut Manifestations) -> Result<(), String> {
    let k = s.k;
    let mut index = BoundsIndex::default();
    let mut known: std::collections::BTreeSet<_> = out.meetings.iter().map(|m| m.id).collect();
    for a in &out.supports {
        let bounds = k.bounds(&a.geometry)?;
        for j in index.query(bounds) {
            let b = &out.supports[j];
            let Some(reaction) = reaction(a, b) else {
                continue;
            };
            let id = key(a.id.min(b.id), reaction, a.id.max(b.id));
            if known.contains(&id) {
                continue;
            }
            let Some(g) = overlay(k, &a.geometry, &b.geometry, Overlay::Intersection)? else {
                continue;
            };
            let reach = a.reach_m.min(b.reach_m);
            let area = k.area(&g)?;
            if area <= 0. {
                continue;
            }
            // Retain the meeting front when broad domains overlap across a wide interior.
            let core = k.buffer(&g, -reach * 0.10)?;
            let front = match core {
                Some(core) => overlay(k, &g, &core, Overlay::Difference)?.unwrap_or(g),
                None => g,
            };
            let strength =
                (a.strength * b.strength).sqrt() * (area.sqrt() / reach.max(0.1)).clamp(0.3, 1.);
            out.meetings.push(Meeting {
                id,
                first: a.id,
                second: b.id,
                reaction,
                geometry: front,
                strength,
            });
            known.insert(id);
        }
        index.push(bounds);
    }
    tears(s, out)
}
fn tears(s: &Space<'_>, out: &mut Manifestations) -> Result<(), String> {
    let k = s.k;
    if !s.c.control(Domain::Veil).enabled || s.c.control(Domain::Veil).strength == 0. {
        return Ok(());
    }
    let mut new = vec![];
    'fronts: for m in &out.meetings {
        if !matches!(
            m.reaction,
            Reaction::CrackedRim | Reaction::BreachedCoast | Reaction::DyingTrees
        ) || m.strength < 0.4
        {
            continue;
        }
        let id = Id::v5(m.id, b"tear in the front");
        if out.tears.iter().any(|t| t.id == id) {
            continue;
        }
        let p = center(k, &m.geometry)?;
        for ward in out
            .supports
            .iter()
            .filter(|a| a.kind == Landscape::WardInterior)
        {
            if k.relation(&ward.geometry, &point(p), Predicate::Covers)? {
                continue 'fronts;
            }
        }
        let mut extent =
            (k.area(&m.geometry)?.sqrt() * 0.12).max(0.2) * s.c.control(Domain::Veil).extent;
        let draw = Chance::for_seed(s.seed, "Veil survey").about(&id.to_bytes());
        extent *= draw.between(p, [0.7, 1.3]);
        let Some(local) = area(k, &point(p), extent)? else {
            continue;
        };
        let Some(geometry) = overlay(k, &m.geometry, &local, Overlay::Intersection)? else {
            continue;
        };
        let bearing = draw.angle(p);
        let next = [
            p[0] + extent * 0.38 * bearing.cos(),
            p[1] + extent * 0.38 * bearing.sin(),
        ];
        let alternate = area(k, &point(next), extent * 0.55)?
            .map(|g| s.clip(&g))
            .transpose()?
            .flatten();
        let source = Id::v5(id, b"Veil opening");
        out.bindings.push(Source {
            id: source,
            evidence: m.id,
            origin: p,
            geometry: geometry.clone(),
            radius_m: extent,
            body: SourceBody::Tear {
                first: m.first,
                second: m.second,
            },
            pinned: false,
        });
        out.supports.push(Influence {
            id,
            source,
            carrier: m.id,
            domain: Domain::Veil,
            kind: Landscape::WildZone,
            geometry,
            strength: (m.strength * s.c.control(Domain::Veil).strength).clamp(0., 1.),
            reach_m: extent,
        });
        out.tears.push(Tear {
            id,
            meeting: m.id,
            point: p,
            partner: None,
            alternate,
        });
        if m.strength >= 0.62 {
            new.push(out.tears.len() - 1);
        }
    }
    // Only new local tears can be paired; an inherited door retains its off-map endpoint.
    pair(k, out, new)
}
fn pair(
    k: &dyn SpatialKernel,
    out: &mut Manifestations,
    mut new: Vec<usize>,
) -> Result<(), String> {
    while let Some(left) = new.pop() {
        let start = out.tears[left].point;
        let mut far = None;
        for (slot, &right) in new.iter().enumerate() {
            let d = k.distance(&point(start), &point(out.tears[right].point))?;
            if far.is_none_or(|(_, best)| d > best) {
                far = Some((slot, d));
            }
        }
        if let Some((slot, _)) = far {
            let right = new.swap_remove(slot);
            let (a, b) = (out.tears[left].id, out.tears[right].id);
            for (index, partner) in [(left, b), (right, a)] {
                let tear = &mut out.tears[index];
                tear.partner = Some(partner);
                tear.alternate = None;
                if let Some(zone) = out.supports.iter_mut().find(|s| s.id == tear.id) {
                    zone.kind = Landscape::Door;
                }
            }
        }
    }
    Ok(())
}
impl Manifestations {
    pub(super) fn add_practices(
        &mut self,
        space: &Space<'_>,
        practices: &[Practice],
    ) -> Result<(), String> {
        let k = space.k;
        let c = space.c;
        for p in practices {
            let kind = match p.kind {
                PracticeKind::MaintainedBoundary => Landscape::WardInterior,
                PracticeKind::DeathSite => Landscape::BarrowHeath,
                PracticeKind::AncientGrove => Landscape::Springwood,
                PracticeKind::Peat => Landscape::Peatwood,
            };
            let ctrl = c.control(kind.domain());
            if !ctrl.enabled
                || ctrl.strength == 0.
                || self.supports.iter().any(|s| s.source == p.id)
            {
                continue;
            }
            let reach = p.reach_m * ctrl.extent;
            let is_area = matches!(
                p.geometry,
                Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
            );
            let Some(g) = area(k, &p.geometry, if is_area { 0. } else { reach })? else {
                continue;
            };
            let strength = (ctrl.strength * p.strength).clamp(0., 1.);
            let base = Influence {
                id: key(p.id, kind, p.evidence),
                source: p.id,
                carrier: p.evidence,
                domain: kind.domain(),
                kind,
                geometry: g.clone(),
                reach_m: reach,
                strength,
            };
            if kind == Landscape::WardInterior {
                let Some(outer) = area(k, &g, reach * 0.25)? else {
                    continue;
                };
                let Some(rim) = overlay(k, &outer, &g, Overlay::Difference)?
                    .map(|g| space.clip(&g))
                    .transpose()?
                    .flatten()
                else {
                    continue;
                };
                self.redirect(k, p.id, &g, &rim, strength)?;
                self.supports.push(Influence {
                    id: key(p.id, Landscape::WardRim, p.evidence),
                    kind: Landscape::WardRim,
                    geometry: rim,
                    ..base.clone()
                });
            }
            let body = match p.kind {
                PracticeKind::MaintainedBoundary => Some(SourceBody::Maintained {
                    community: p.evidence,
                }),
                PracticeKind::DeathSite => Some(SourceBody::BrineDeposit {
                    basin_or_burial: p.evidence,
                }),
                _ => None,
            };
            if let Some(body) = body {
                self.bindings.push(Source {
                    id: p.id,
                    evidence: p.evidence,
                    origin: center(k, &g)?,
                    geometry: g,
                    radius_m: reach,
                    body,
                    pinned: true,
                });
            }
            self.supports.push(base);
        }
        Ok(())
    }
    fn redirect(
        &mut self,
        k: &dyn SpatialKernel,
        ward: Id,
        inside: &Geometry,
        rim: &Geometry,
        strength: f64,
    ) -> Result<(), String> {
        let mut adjusted = vec![];
        let mut sealed = vec![];
        let mut changed = std::collections::BTreeSet::new();
        for mut a in self.supports.drain(..) {
            if a.domain == Domain::Hallowed {
                adjusted.push(a);
                continue;
            }
            let Some(overlap) = overlay(k, &a.geometry, inside, Overlay::Intersection)? else {
                adjusted.push(a);
                continue;
            };
            if a.domain == Domain::Veil {
                sealed.push(a.id);
                continue;
            }
            changed.insert(a.id);
            adjusted.push(Influence {
                id: key(a.id, "within ward", ward),
                geometry: overlap,
                strength: a.strength * (1. - strength),
                ..a.clone()
            });
            if let Some(r) = overlay(k, &a.geometry, rim, Overlay::Intersection)? {
                adjusted.push(Influence {
                    id: key(a.id, "ward rim", ward),
                    geometry: r,
                    strength: (a.strength * (1. + strength)).min(1.),
                    ..a.clone()
                });
            }
            if let Some(outside) = overlay(k, &a.geometry, inside, Overlay::Difference)?
                .map(|g| overlay(k, &g, rim, Overlay::Difference))
                .transpose()?
                .flatten()
            {
                a.geometry = outside;
                adjusted.push(a);
            }
        }
        let mut removed = std::collections::BTreeSet::new();
        self.meetings.retain(|m| {
            let keep = !changed.contains(&m.first) && !changed.contains(&m.second);
            if !keep {
                removed.insert(m.id);
            }
            keep
        });
        sealed.extend(
            self.tears
                .iter()
                .filter(|t| removed.contains(&t.meeting))
                .map(|t| t.id),
        );
        adjusted.retain(|a| !sealed.contains(&a.id));
        self.bindings.retain(|b| {
            !matches!(b.body, SourceBody::Tear { .. }) || adjusted.iter().any(|a| a.source == b.id)
        });
        self.supports = adjusted;
        self.tears.retain(|t| !sealed.contains(&t.id));
        for t in &mut self.tears {
            if t.partner.is_some_and(|id| sealed.contains(&id)) {
                t.partner = None;
                if let Some(s) = self.supports.iter_mut().find(|s| s.id == t.id) {
                    s.kind = Landscape::WildZone;
                    t.alternate = Some(s.geometry.clone());
                }
            }
        }
        Ok(())
    }
}
