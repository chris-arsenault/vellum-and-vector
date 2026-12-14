use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutletKind {
    Ocean,
    InlandSea,
    External,
    ClosedBasin,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Outlet {
    pub id: Id,
    pub kind: OutletKind,
    pub position: Point,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reach {
    #[serde(with = "crate::store::compact_id")]
    pub id: Id,
    #[serde(default)]
    pub pinned: bool,
    /// The next connected reach; an inherited reach may continue outside this map.
    pub downstream: Option<Id>,
    pub outlet: Outlet,
    #[serde(with = "crate::store::compact_geometry")]
    pub geometry: Geometry,
    pub contributing_area_m2: f64,
    pub runoff_m3_s: f64,
    pub perennial: bool,
    pub width_m: f64,
    pub depth_m: f64,
    pub stages_m: [f64; 2],
    pub slope: f64,
    pub metric: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Lake {
    #[serde(with = "crate::store::compact_id")]
    pub id: Id,
    #[serde(with = "crate::store::compact_geometry")]
    pub geometry: Geometry,
    pub stage_m: f64,
    pub bed_m: f64,
    pub outlet: Outlet,
    pub spill: Option<Point>,
    pub saline: bool,
    pub crater: bool,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WaterNetwork {
    pub reaches: Vec<Reach>,
    pub lakes: Vec<Lake>,
    pub landforms: Vec<HydroFeature>,
    pub amendments: Vec<Amendment>,
    /// How running and standing water wore down and laid on the ground.
    #[serde(default)]
    pub reshaping: Option<std::sync::Arc<Reshaping>>,
    /// Declaration identity and native reach identity both survive publication and capture.
    #[serde(default)]
    pub bindings: BTreeMap<Id, RiverBinding>,
    #[serde(default)]
    pub notices: BTreeMap<Id, String>,
    /// Adaptive resolution triggers along major rivers, gorges, waterfalls, and lake shores.
    #[serde(default)]
    pub detail_triggers: Vec<crate::detail::DetailTrigger>,
    /// Multiscale progressive waterfall, cataract, and rapids subjects persisted in `ByteStore`.
    #[serde(default)]
    pub cascades: crate::resolution::SubjectSet<super::waterfalls::CascadeDomain>,
    /// Multiscale `Lakes` subjects (`lake`, `salt-pan`, `spring`).
    #[serde(default)]
    pub lake_subjects: Box<crate::resolution::SubjectSet<super::lakes::LakeDomain>>,
    /// Multiscale `RiverMouths` subjects (`delta`, `estuary`).
    #[serde(default)]
    pub mouths: Box<crate::resolution::SubjectSet<super::mouths::RiverMouthDomain>>,
    /// Multiscale `Karst` subjects (`karst`, `sinkhole`, `caveMouth`).
    #[serde(default)]
    pub karst: Box<crate::resolution::SubjectSet<super::karst::KarstDomain>>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RiverBinding {
    pub reach: Id,
    pub name: String,
}
impl Reach {
    pub(super) fn clipped_stages(
        &self,
        d: &Domain<'_>,
        geometry: &Geometry,
    ) -> Result<[f64; 2], String> {
        let mut stages = self.stages_m;
        if !matches!(self.geometry, Geometry::LineString { .. }) {
            return Ok(stages);
        }
        let lines = crate::spatial::trace_paths(geometry);
        if let (Some(a), Some(b)) = (
            lines.first().and_then(|l| l.first()),
            lines.last().and_then(|l| l.last()),
        ) {
            for (i, x) in [*a, *b].iter().enumerate() {
                let mut at = xy(*x);
                if let Some(w) = d.wrap {
                    let reference = xy(d.kernel.line_at(&self.geometry, 0.5)?);
                    at[0] -= ((at[0] - reference[0]) / w).round() * w;
                }
                let t = d.kernel.line_fraction(&self.geometry, Position::XY(at))?;
                stages[i] = self.stages_m[0] + t * (self.stages_m[1] - self.stages_m[0]);
            }
        }
        Ok(stages)
    }
    /// Coarser reaches carry significance. True cross sections vary with the
    /// inherited river identity and physical station in the common map frame.
    pub fn section(&self, p: Point) -> Option<(f64, f64)> {
        if !self.metric {
            return None;
        }
        let draw =
            crate::chance::Chance::for_seed(0, "river cross sections").about(&self.id.to_bytes());
        let direction = draw.angle([0., 0.]);
        let (s, c) = direction.sin_cos();
        let station = (p[0] * c + p[1] * s) / (self.width_m * 7.).max(1.);
        let pool = (station + draw.angle([1., 0.])).sin();
        Some((
            self.width_m * (1. + 0.20 * pool),
            self.depth_m * (1. - 0.26 * pool),
        ))
    }
    pub(super) fn banks(&self, d: &Domain<'_>) -> Result<Option<Geometry>, String> {
        let mut bands = Vec::new();
        for path in crate::spatial::trace_paths(&self.geometry) {
            for seg in path.windows(2) {
                let a = xy(seg[0]);
                let b = xy(seg[1]);
                let dx = b[0] - a[0];
                let dy = b[1] - a[1];
                let len = dx.hypot(dy);
                let step = (self.width_m * 2.).max(d.spacing);
                let count = (len / step).ceil().max(1.) as usize;
                let mut left = vec![];
                let mut right = vec![];
                for i in 0..=count {
                    let f = i as f64 / count as f64;
                    let p = [a[0] + dx * f, a[1] + dy * f];
                    let radius = self.section(p).map_or(self.width_m, |s| s.0) * 0.5;
                    let n = [-dy / len * radius, dx / len * radius];
                    left.push(Position::xy(p[0] + n[0], p[1] + n[1]));
                    right.push(Position::xy(p[0] - n[0], p[1] - n[1]));
                }
                left.extend(right.into_iter().rev());
                left.push(left[0]);
                bands.push(Geometry::Polygon {
                    coordinates: vec![left],
                });
            }
        }
        match d.kernel.union_all(&bands)? {
            Some(g) => d.clip(&g),
            None => Ok(None),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum WaterRequirement {
    Source {
        reach: Id,
        point: Point,
        tolerance_m: f64,
    },
    Outlet {
        reach: Id,
        point: Point,
        tolerance_m: f64,
    },
    SameRiver {
        first: Id,
        second: Id,
    },
    Confluence {
        first: Id,
        second: Id,
        near: Point,
        tolerance_m: f64,
    },
    Flanking {
        first: Id,
        second: Id,
        site: Point,
        radius_m: f64,
    },
    Lake {
        point: Point,
    },
    Waterfall {
        near: Point,
        tolerance_m: f64,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RiverPin {
    pub id: Id,
    pub course: Vec<Point>,
    pub exact: bool,
    /// A requested reach may join the interior of an existing downstream reach.
    pub joins: Option<Id>,
    pub tolerance_m: f64,
}
impl WaterNetwork {
    pub fn native_reach_id(&self, id: Id) -> Id {
        self.bindings.get(&id).map_or(id, |binding| binding.reach)
    }
    pub fn feature_geometry(&self, id: Id) -> Option<Geometry> {
        let native = self.native_reach_id(id);
        self.reaches
            .iter()
            .find(|r| r.id == native)
            .map(|r| &r.geometry)
            .or_else(|| self.lakes.iter().find(|l| l.id == id).map(|l| &l.geometry))
            .or_else(|| {
                self.landforms
                    .iter()
                    .find(|f| f.id == id)
                    .map(|f| &f.geometry)
            })
            .cloned()
    }
    pub fn features(&self) -> Vec<crate::stage::ProcessFeature> {
        let mut out: Vec<_> = self
            .landforms
            .iter()
            .filter(|f| f.is_published())
            .map(HydroFeature::published)
            .collect();
        let surface_causes: std::collections::BTreeSet<Id> = self
            .landforms
            .iter()
            .filter(|f| f.kind == "channel-surface")
            .map(|f| f.cause)
            .collect();
        let reach_ranks = reach_hierarchies(&self.reaches);
        for (r, hierarchy) in self.reaches.iter().zip(reach_ranks) {
            let yield_m_yr = r.runoff_m3_s / r.contributing_area_m2.max(1.0) * 3.155_76e7;
            let regime = if r.perennial {
                "perennial"
            } else if r.outlet.kind == OutletKind::ClosedBasin
                && r.downstream.is_none()
                && yield_m_yr < 0.025
            {
                "dry"
            } else {
                "seasonal"
            };
            let mut attributes = serde_json::json!({
                "downstream": r.downstream,
                "outlet": r.outlet,
                "catchmentM2": r.contributing_area_m2,
                "perennial": r.perennial,
                "regime": regime,
                "hierarchy": hierarchy,
                "flowSignificance": r.runoff_m3_s.sqrt(),
                "upstreamStageM": r.stages_m[0],
                "downstreamStageM": r.stages_m[1],
                "widthM": r.width_m,
                "depthM": r.depth_m,
                "gradient": r.slope,
                "hasChannelSurface": surface_causes.contains(&r.id)
            });
            if let Some((id, binding)) = self.bindings.iter().find(|(_, b)| b.reach == r.id) {
                attributes["instructionId"] = serde_json::json!(id);
                attributes["name"] = serde_json::json!(binding.name);
            }
            let mut subject = crate::resolution::SubjectMeta::default();
            for lf in &self.landforms {
                if matches!(lf.kind.as_str(), "warm-water" | "root-bound-banks")
                    && lf.attributes.get("carrier").and_then(|v| v.as_str())
                        == serde_json::json!(r.id).as_str()
                {
                    attributes["craftManifestation"] = serde_json::json!(lf.kind);
                    if let Some(w) = lf.attributes.get("warmingC") {
                        attributes["warmingC"] = w.clone();
                    }
                    subject = subject.with_place_id(r.id).with_relation(
                        crate::resolution::SemanticRelation::ManifestationOf { cause: lf.cause },
                    );
                }
            }
            out.push(crate::stage::ProcessFeature {
                id: r.id,
                layer: "rivers",
                kind: "river".into(),
                geometry: r.geometry.clone(),
                attributes,
                subject,
            });
        }
        let lake_areas: Vec<f64> = self
            .lakes
            .iter()
            .map(|l| polygon_area_m2(&l.geometry))
            .collect();
        let is_metric = self.reaches.iter().any(|r| r.metric);
        let lake_ranks = lake_hierarchies(&lake_areas, is_metric);
        for ((lake, area), hierarchy) in self.lakes.iter().zip(lake_areas).zip(lake_ranks) {
            let subject = self
                .lake_subjects
                .get(lake.id)
                .ok()
                .flatten()
                .map(|s| s.to_meta())
                .unwrap_or_else(|| {
                    crate::resolution::SubjectMeta::default()
                        .with_place_id(lake.id)
                        .with_footprint(lake.geometry.clone())
                });
            out.push(crate::stage::ProcessFeature {
                id: lake.id,
                layer: "lakes",
                kind: "lake".into(),
                geometry: lake.geometry.clone(),
                attributes: serde_json::json!({
                    "waterStageM": lake.stage_m,
                    "bedM": lake.bed_m,
                    "outlet": lake.outlet,
                    "spill": lake.spill,
                    "saline": lake.saline,
                    "crater": lake.crater,
                    "areaM2": area,
                    "hierarchy": hierarchy
                }),
                subject,
            });
        }
        out
    }
    pub fn downstream(&self, start: Id) -> Vec<&Reach> {
        let index: BTreeMap<_, _> = self.reaches.iter().map(|r| (r.id, r)).collect();
        let mut path = Vec::new();
        let mut next = Some(self.native_reach_id(start));
        while let Some(r) = next.and_then(|id| index.get(&id).copied()) {
            if path.len() >= self.reaches.len() {
                break;
            }
            path.push(r);
            next = r.downstream;
        }
        path
    }
    pub fn satisfies(
        &self,
        k: &dyn SpatialKernel,
        requirement: &WaterRequirement,
    ) -> Result<bool, String> {
        let reach = |id: &Id| {
            self.reaches
                .iter()
                .find(|r| r.id == self.native_reach_id(*id))
        };
        let near = |p: Point, q: Point, r: f64| k.distance(&point(p), &point(q)).map(|d| d <= r);
        Ok(match requirement {
            WaterRequirement::SameRiver { first, second } => {
                self.downstream(*first)
                    .iter()
                    .any(|r| r.id == self.native_reach_id(*second))
                    || self
                        .downstream(*second)
                        .iter()
                        .any(|r| r.id == self.native_reach_id(*first))
            }
            WaterRequirement::Source {
                reach: id,
                point: p,
                tolerance_m,
            } => match reach(id).and_then(|r| {
                crate::spatial::trace_paths(&r.geometry)
                    .first()
                    .map(|line| xy(line[0]))
            }) {
                Some(q) => near(*p, q, *tolerance_m)?,
                None => false,
            },
            WaterRequirement::Outlet {
                reach: id,
                point: p,
                tolerance_m,
            } => match reach(id) {
                Some(r) => near(*p, r.outlet.position, *tolerance_m)?,
                None => false,
            },
            WaterRequirement::Confluence {
                first,
                second,
                near: p,
                tolerance_m,
            } => {
                let Some(a) = reach(first) else {
                    return Ok(false);
                };
                let Some(b) = reach(second) else {
                    return Ok(false);
                };
                if a.id == b.id {
                    return Ok(false);
                }
                let end = |r: &Reach| {
                    crate::spatial::trace_paths(&r.geometry)
                        .last()
                        .and_then(|q| q.last().copied())
                        .map(xy)
                };
                let meet = if a.downstream == Some(b.id) {
                    end(a)
                } else if b.downstream == Some(a.id) {
                    end(b)
                } else if a.downstream.is_some() && a.downstream == b.downstream {
                    match (end(a), end(b)) {
                        (Some(x), Some(y)) if near(x, y, 0.1)? => Some(x),
                        _ => None,
                    }
                } else {
                    None
                };
                match meet {
                    Some(q) => near(*p, q, *tolerance_m)?,
                    None => false,
                }
            }
            WaterRequirement::Flanking {
                first,
                second,
                site,
                radius_m,
            } => {
                let Some(a) = reach(first) else {
                    return Ok(false);
                };
                let Some(b) = reach(second) else {
                    return Ok(false);
                };
                let q = point(*site);
                let side = |r: &Reach| -> Result<Point, String> {
                    let v = xy(k.nearest_points(&r.geometry, &q)?[0]);
                    Ok([v[0] - site[0], v[1] - site[1]])
                };
                let u = side(a)?;
                let v = side(b)?;
                let du = u[0].hypot(u[1]);
                let dv = v[0].hypot(v[1]);
                a.id != b.id
                    && du <= *radius_m
                    && dv <= *radius_m
                    && u[0] * v[0] + u[1] * v[1] < -0.35 * du * dv
            }
            WaterRequirement::Lake { point: p } => {
                for lake in &self.lakes {
                    if k.relation(&lake.geometry, &point(*p), Predicate::Covers)? {
                        return Ok(true);
                    }
                }
                false
            }
            WaterRequirement::Waterfall {
                near: p,
                tolerance_m,
            } => {
                for f in self
                    .landforms
                    .iter()
                    .filter(|f| f.kind == "waterfall" || f.kind == "cataract")
                {
                    if k.distance(&f.geometry, &point(*p))? <= *tolerance_m {
                        return Ok(true);
                    }
                }
                false
            }
        })
    }
    pub fn crossings(
        &self,
        k: &dyn SpatialKernel,
        route: &Geometry,
    ) -> Result<Vec<Crossing>, String> {
        let mut out = Vec::new();
        for r in &self.reaches {
            if r.metric {
                if let Some(intersection) = k.overlay(&r.geometry, route, Overlay::Intersection)? {
                    let p = xy(k.interior_position(&intersection)?);
                    let (width_m, depth_m) = r.section(p).unwrap_or((r.width_m, r.depth_m));
                    out.push(Crossing {
                        reach: r.id,
                        geometry: intersection,
                        width_m,
                        depth_m,
                        slope: r.slope,
                    });
                }
            }
        }
        Ok(out)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Crossing {
    pub reach: Id,
    pub geometry: Geometry,
    pub width_m: f64,
    pub depth_m: f64,
    pub slope: f64,
}

fn percentile_sorted(sorted: &[f64], frac: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * frac.clamp(0.0, 1.0)).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn reach_hierarchies(reaches: &[Reach]) -> Vec<&'static str> {
    if reaches.is_empty() {
        return Vec::new();
    }
    let mut logs: Vec<f64> = reaches
        .iter()
        .map(|r| (1.0 + r.runoff_m3_s.max(0.0)).ln())
        .collect();
    logs.sort_by(f64::total_cmp);
    let lo = logs.first().copied().unwrap_or(0.0);
    let hi = logs.last().copied().unwrap_or(0.0);
    let span = hi - lo;
    let trunk_cut = percentile_sorted(&logs, 0.94).max(lo + 0.78 * span);
    let major_cut = percentile_sorted(&logs, 0.80).max(lo + 0.58 * span);
    let minor_cut = percentile_sorted(&logs, 0.42).max(lo + 0.28 * span);

    reaches
        .iter()
        .map(|r| {
            let lq = (1.0 + r.runoff_m3_s.max(0.0)).ln();
            if r.metric {
                if r.width_m >= 50.0 {
                    "trunk"
                } else if r.width_m >= 5.0
                    || r.runoff_m3_s >= 2.0
                    || (span > 0.5 && lq >= major_cut)
                {
                    "major"
                } else if r.width_m >= 1.5
                    || r.runoff_m3_s >= 0.25
                    || (span > 0.35 && lq >= minor_cut)
                {
                    "minor"
                } else {
                    "stream"
                }
            } else if r.width_m >= 50.0 && (span < 0.2 || lq >= trunk_cut) {
                "trunk"
            } else if span < 0.2 {
                if r.runoff_m3_s >= 10.0 || r.pinned {
                    "major"
                } else if r.runoff_m3_s >= 1.0 {
                    "minor"
                } else {
                    "stream"
                }
            } else if lq >= major_cut || (r.pinned && lq >= minor_cut) {
                "major"
            } else if lq >= minor_cut {
                "minor"
            } else {
                "stream"
            }
        })
        .collect()
}

fn lake_hierarchies(areas: &[f64], is_metric: bool) -> Vec<&'static str> {
    if areas.is_empty() {
        return Vec::new();
    }
    let mut logs: Vec<f64> = areas.iter().map(|a| (1.0 + a.max(0.0)).ln()).collect();
    logs.sort_by(f64::total_cmp);
    let lo = logs.first().copied().unwrap_or(0.0);
    let hi = logs.last().copied().unwrap_or(0.0);
    let span = hi - lo;
    let major_cut = percentile_sorted(&logs, 0.78).max(lo + 0.60 * span);
    let minor_cut = percentile_sorted(&logs, 0.35).max(lo + 0.25 * span);
    let min_major_area = if is_metric { 15_000.0 } else { 250_000.0 };
    let min_minor_area = if is_metric { 2_500.0 } else { 25_000.0 };

    areas
        .iter()
        .map(|&area| {
            let la = (1.0 + area.max(0.0)).ln();
            if area >= min_major_area && (span < 0.25 || la >= major_cut) {
                "major"
            } else if area >= min_minor_area && (span < 0.25 || la >= minor_cut) {
                "minor"
            } else {
                "pond"
            }
        })
        .collect()
}

fn ring_area_m2(ring: &[Position]) -> f64 {
    if ring.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for w in ring.windows(2) {
        let a = xy(w[0]);
        let b = xy(w[1]);
        sum += a[0] * b[1] - b[0] * a[1];
    }
    let first = xy(ring[0]);
    let last = xy(ring[ring.len() - 1]);
    if (first[0] - last[0]).abs() > 1e-6 || (first[1] - last[1]).abs() > 1e-6 {
        sum += last[0] * first[1] - first[0] * last[1];
    }
    (sum * 0.5).abs()
}

fn polygon_area_m2(g: &Geometry) -> f64 {
    match g {
        Geometry::Polygon { coordinates } => {
            let Some(outer) = coordinates.first() else {
                return 0.0;
            };
            let holes: f64 = coordinates.iter().skip(1).map(|r| ring_area_m2(r)).sum();
            (ring_area_m2(outer) - holes).max(0.0)
        }
        Geometry::MultiPolygon { coordinates } => coordinates
            .iter()
            .map(|poly| {
                let Some(outer) = poly.first() else {
                    return 0.0;
                };
                let holes: f64 = poly.iter().skip(1).map(|r| ring_area_m2(r)).sum();
                (ring_area_m2(outer) - holes).max(0.0)
            })
            .sum(),
        Geometry::GeometryCollection { geometries } => geometries.iter().map(polygon_area_m2).sum(),
        _ => 0.0,
    }
}
