use super::*;
use atlas_map::{
    regions::{as_geometry, rectangle},
    spatial::BoundsIndex,
    Bounds,
};
pub(super) struct GroundMask {
    shapes: Vec<Geometry>,
    index: BoundsIndex,
}
impl GroundMask {
    pub(super) fn new(k: &dyn SpatialKernel, shapes: Vec<Geometry>) -> Result<Self, String> {
        let mut index = BoundsIndex::default();
        for g in &shapes {
            index.push(k.bounds(g)?);
        }
        Ok(Self { shapes, index })
    }
    pub(super) fn cut(
        &self,
        k: &dyn SpatialKernel,
        g: Geometry,
        inside: bool,
    ) -> Result<Option<Geometry>, String> {
        let b = k.bounds(&g)?;
        let mut parts = vec![];
        for i in self.index.query(b) {
            if let Some(p) = k
                .clip_by_rect(&self.shapes[i], b)?
                .and_then(atlas_map::regions::polygon)
            {
                parts.push(p);
            }
        }
        if parts.is_empty() {
            return Ok((!inside).then_some(g));
        }
        let Some(mask) = k.union_all(&parts)? else {
            return Ok((!inside).then_some(g));
        };
        overlay(
            k,
            &g,
            &mask,
            if inside {
                Overlay::Intersection
            } else {
                Overlay::Difference
            },
        )
    }
}
pub(super) struct Space<'a> {
    pub k: &'a dyn SpatialKernel,
    pub outline: Geometry,
    pub bounds: Bounds,
    pub wrap: Option<f64>,
    pub land: GroundMask,
    pub frozen: GroundMask,
    pub c: &'a ManifestationControls,
    pub seed: u64,
}
impl Space<'_> {
    pub(super) fn clip(&self, g: &Geometry) -> Result<Option<Geometry>, String> {
        let g = atlas_publication::features::chart::working(g, self.bounds, self.wrap, self.k)?;
        let Some(g) = self
            .k
            .clip_by_rect(&g, self.bounds)?
            .and_then(atlas_map::regions::polygon)
        else {
            return Ok(None);
        };
        overlay(self.k, &g, &self.outline, Overlay::Intersection)
    }
    #[expect(
        clippy::too_many_arguments,
        reason = "An influence is its kind, source, carrier, ground, reach and strength; the space clips, scales and records it"
    )]
    pub(super) fn push(
        &self,
        out: &mut Manifestations,
        kind: Landscape,
        source: Id,
        carrier: Id,
        g: Option<Geometry>,
        reach: f64,
        strength: f64,
    ) -> Result<(), String> {
        let ctrl = self.c.control(kind.domain());
        if !ctrl.enabled || strength * ctrl.strength <= 0. {
            return Ok(());
        }
        let Some(g) = g else { return Ok(()) };
        let Some(g) = self.clip(&g)? else {
            return Ok(());
        };
        let id = key(source, kind, carrier);
        // An inherited region holds its parent-facing edge; new carriers add finer detail.
        if out.supports.iter().any(|s| s.id == id) {
            return Ok(());
        }
        out.supports.push(Influence {
            id,
            source,
            carrier,
            kind,
            domain: kind.domain(),
            geometry: g,
            reach_m: reach,
            strength: (strength * ctrl.strength).clamp(0., 1.),
        });
        Ok(())
    }
}
pub(super) fn generate(
    k: &dyn SpatialKernel,
    i: &Inputs<'_>,
    seed: u64,
    c: &ManifestationControls,
    parent: Option<&Manifestations>,
) -> Result<Manifestations, String> {
    let frame = i.terrain.frame;
    let outline = i
        .terrain
        .footprint
        .as_ref()
        .map(as_geometry)
        .unwrap_or_else(|| rectangle(frame));
    let wrap = i.terrain.coordinates().width();
    let images = wrap
        .map(|width| i.terrain.continents.in_chart(k, frame, width, true))
        .transpose()?;
    let shapes = images
        .as_ref()
        .unwrap_or(&i.terrain.continents)
        .land
        .iter()
        .map(|s| s.geometry.clone())
        .collect();
    let frozen = i
        .ice
        .records
        .iter()
        .filter(|r| matches!(r.kind.as_str(), "ice-cap" | "snowfield" | "sea-ice"))
        .map(|r| r.geometry.clone())
        .collect();
    let space = Space {
        k,
        outline,
        bounds: frame,
        wrap,
        land: GroundMask::new(k, shapes)?,
        frozen: GroundMask::new(k, frozen)?,
        c,
        seed,
    };
    let mut out = Manifestations {
        scope: Some(Scope {
            outline: space.outline.clone(),
            bounds: frame,
            wrap,
            seed,
        }),
        ..Default::default()
    };
    if let Some(parent) = parent {
        out.capture(&space, parent)?;
    }
    super::media::realize(&space, i, &mut out)?;
    let mut practices = c.practices.clone();
    for src in &i.sources.records {
        if let crate::magic_foundations::SourceBody::Maintained { community } = src.body {
            practices.push(Practice {
                id: src.id,
                evidence: community,
                geometry: src.geometry.clone(),
                kind: PracticeKind::MaintainedBoundary,
                reach_m: src.radius_m,
                strength: 1.,
            });
        }
    }
    out.compose(&space, &practices)?;
    Ok(out)
}
impl Manifestations {
    pub fn apply_practices(
        &mut self,
        k: &dyn SpatialKernel,
        practices: &[Practice],
        c: &ManifestationControls,
    ) -> Result<(), String> {
        if practices.is_empty() {
            return Ok(());
        }
        c.validate()?;
        let scope = self
            .scope
            .as_ref()
            .ok_or("An accepted map extent is required for a late magical practice")?;
        let s = Space {
            k,
            outline: scope.outline.clone(),
            bounds: scope.bounds,
            wrap: scope.wrap,
            seed: scope.seed,
            c,
            land: GroundMask::new(k, vec![])?,
            frozen: GroundMask::new(k, vec![])?,
        };
        let mut candidate = self.clone();
        candidate.compose(&s, practices)?;
        *self = candidate;
        Ok(())
    }
    fn compose(&mut self, space: &Space<'_>, input: &[Practice]) -> Result<(), String> {
        let k = space.k;
        let c = space.c;
        let mut practices = vec![];
        for p in input {
            if p.id == Id::NIL
                || p.evidence == Id::NIL
                || !p.reach_m.is_finite()
                || p.reach_m <= 0.
                || !(0.0..=1.).contains(&p.strength)
            {
                return Err("A practice needs a real source, physical reach and strength".into());
            }
            let radius = if matches!(
                p.geometry,
                Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
            ) {
                0.
            } else {
                p.reach_m
                    * c.control(match p.kind {
                        PracticeKind::MaintainedBoundary => Domain::Hallowed,
                        PracticeKind::DeathSite => Domain::Salt,
                        PracticeKind::AncientGrove | PracticeKind::Peat => Domain::Greenwood,
                    })
                    .extent
            };
            if let Some(g) = area(k, &p.geometry, radius)?
                .map(|g| space.clip(&g))
                .transpose()?
                .flatten()
            {
                practices.push(Practice {
                    geometry: g,
                    ..p.clone()
                });
            }
        }
        self.add_practices(space, &practices)?;
        super::interference::meet(space, self)?;
        self.amendments.clear();
        self.notices.clear();
        self.finish(space)
    }
}
impl Manifestations {
    fn capture(&mut self, s: &Space<'_>, parent: &Self) -> Result<(), String> {
        for old in &parent.supports {
            if s.c.control(old.domain).enabled {
                if let Some(g) = s.clip(&old.geometry)? {
                    self.supports.push(Influence {
                        geometry: g,
                        ..old.clone()
                    });
                    if let Some(t) = parent.tears.iter().find(|t| t.id == old.id) {
                        self.tears.push(t.clone());
                    }
                }
            }
        }
        for m in &parent.meetings {
            if [m.first, m.second]
                .iter()
                .all(|id| self.supports.iter().any(|s| s.id == *id))
            {
                if let Some(g) = s.clip(&m.geometry)? {
                    self.meetings.push(Meeting {
                        geometry: g,
                        ..m.clone()
                    });
                }
            }
        }
        self.bindings.extend(
            parent
                .bindings
                .iter()
                .filter(|b| self.supports.iter().any(|s| s.source == b.id))
                .cloned(),
        );
        Ok(())
    }
    fn finish(&mut self, s: &Space<'_>) -> Result<(), String> {
        for r in &s.c.requests {
            if !self.satisfies(s.k, r)? {
                let reason="No matching magical landscape with supporting source and medium in the requested area";
                if r.required {
                    return Err(format!("{}: {reason}", r.id));
                }
                self.notices.insert(r.id, reason.into());
            }
        }
        if s.c.permit_changes {
            self.amend_ground(s)?;
        }
        self.earthworks = self.erosion(s.k)?;
        Ok(())
    }
    fn amend_ground(&mut self, s: &Space<'_>) -> Result<(), String> {
        for a in &self.supports {
            let effect = match a.kind {
                Landscape::ActiveVein => PhysicalEffect::Hardening,
                Landscape::WarmRiver => PhysicalEffect::WarmReach {
                    delta_c: 4. * a.strength,
                },
                Landscape::ChargedIce => PhysicalEffect::PreserveIce {
                    fraction: a.strength * 0.35,
                },
                Landscape::CrushShore => PhysicalEffect::ShoreScour {
                    depth_m: a.strength * 1.8,
                },
                Landscape::Springwood | Landscape::OasisChain => PhysicalEffect::RootedBanks,
                Landscape::GlassFlat | Landscape::SaltPan => PhysicalEffect::BrineCrust,
                _ => continue,
            };
            self.amendments.push(LandChange {
                cause: a.id,
                target: Some(a.carrier),
                geometry: a.geometry.clone(),
                effect,
            });
        }
        for m in &self.meetings {
            if matches!(
                m.reaction,
                Reaction::SteamShore | Reaction::ScaldedSpring | Reaction::CrackedRim
            ) {
                self.amendments.push(LandChange {
                    cause: m.id,
                    target: None,
                    geometry: m.geometry.clone(),
                    effect: PhysicalEffect::SteamFractures,
                });
            }
        }
        // Carve only the unprotected part of each typed operation.
        let mut allowed = vec![];
        for mut a in self.amendments.drain(..) {
            let mut g = Some(a.geometry);
            for mask in &s.c.protected {
                if let Some(shape) = g {
                    g = overlay(s.k, &shape, mask, Overlay::Difference)?;
                }
            }
            if let Some(g) = g {
                a.geometry = g;
                allowed.push(a);
            }
        }
        self.amendments = allowed;
        Ok(())
    }
    fn satisfies(&self, k: &dyn SpatialKernel, r: &Request) -> Result<bool, String> {
        let target = point(r.near);
        if let Some(reaction) = r.reaction {
            for m in self.meetings.iter().filter(|m| m.reaction == reaction) {
                if k.distance(&target, &m.geometry)? <= r.within_m {
                    return Ok(true);
                }
            }
        } else {
            for a in self.supports.iter().filter(|a| a.domain == r.domain) {
                if k.distance(&target, &a.geometry)? <= r.within_m
                    && (!r.paired_door
                        || self
                            .tears
                            .iter()
                            .any(|t| t.id == a.id && t.partner.is_some()))
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}
