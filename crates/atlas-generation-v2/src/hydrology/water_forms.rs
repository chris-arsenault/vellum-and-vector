use super::*;

impl WaterNetwork {
    pub(super) fn pin_courses(&mut self, d: &Domain<'_>, c: &WaterControls) -> Result<(), String> {
        let mut pending: Vec<_> = c.courses.iter().collect();
        let mut ids = std::collections::BTreeSet::new();
        if pending.iter().any(|p| p.id == Id::NIL || !ids.insert(p.id)) {
            return Err("River pins need distinct identities".into());
        }
        while !pending.is_empty() {
            let next = pending
                .iter()
                .position(|pin| !pending.iter().any(|p| Some(p.id) == pin.joins))
                .ok_or("The requested river connections form a cycle")?;
            let pin = pending.remove(next);
            self.adopt_course(d, pin)?;
        }
        Ok(())
    }
    pub(super) fn adopt_course(&mut self, d: &Domain<'_>, pin: &RiverPin) -> Result<(), String> {
        if pin.course.len() < 2
            || !pin.course.iter().flatten().all(|x| x.is_finite())
            || pin.course.windows(2).any(|s| s[0] == s[1])
            || !pin.tolerance_m.is_finite()
            || pin.tolerance_m < 0.
        {
            return Err(
                "A river course needs distinct finite stations and a nonnegative tolerance".into(),
            );
        }
        let mut path = pin.course.clone();
        let first = (d.sample)(path[0])?;
        if first.coast < 0. {
            return Err(format!("River {} begins in marine water", pin.id));
        }
        let mut previous = first.height;
        for i in 1..path.len() {
            let p = path[i];
            if !pin.exact && i + 1 < path.len() {
                let mut best = p;
                let mut low = (d.sample)(p)?.height;
                let a = path[i - 1];
                let b = path[i + 1];
                let length = (b[0] - a[0]).hypot(b[1] - a[1]).max(0.01);
                for t in [-1., -0.5, 0.5, 1.] {
                    let q = [
                        p[0] - (b[1] - a[1]) * t * pin.tolerance_m / length,
                        p[1] + (b[0] - a[0]) * t * pin.tolerance_m / length,
                    ];
                    let z = (d.sample)(q)?;
                    if z.height < low
                        && z.coast >= 0.
                        && d.kernel
                            .relation(&d.outline, &point(q), Predicate::Covers)?
                    {
                        best = q;
                        low = z.height;
                    }
                }
                path[i] = best;
            }
            let s = (d.sample)(path[i])?;
            if i + 1 < path.len() && s.coast < 0. {
                return Err(format!("River {} crosses the sea", pin.id));
            }
            if s.height > previous + 0.5 {
                return Err(format!("River {} climbs above its upstream stage", pin.id));
            }
            previous = s.height;
        }
        let tolerance = if pin.exact { 0.001 } else { pin.tolerance_m };
        let last = *path.last().unwrap();
        let (downstream, outlet) = if let Some(target) = pin.joins {
            let r = self
                .reaches
                .iter()
                .find(|r| r.id == target)
                .ok_or("The requested confluence reach has not been realized")?;
            if target == pin.id || self.downstream(target).iter().any(|v| v.id == pin.id) {
                return Err("The requested river connection forms a cycle".into());
            }
            let q = xy(d.kernel.nearest_points(&r.geometry, &point(last))?[0]);
            if d.kernel.distance(&point(last), &point(q))? > tolerance {
                return Err("The requested confluence falls outside the permitted course".into());
            }
            *path.last_mut().unwrap() = q;
            (Some(target), r.outlet.clone())
        } else {
            let s = (d.sample)(last)?;
            let lake = self
                .lakes
                .iter()
                .find_map(|l| {
                    match d
                        .kernel
                        .relation(&l.geometry, &point(last), Predicate::Covers)
                    {
                        Ok(true) => Some(Ok(l)),
                        Ok(false) => None,
                        Err(e) => Some(Err(e)),
                    }
                })
                .transpose()?;
            let kind = if s.coast.abs() <= tolerance.max(0.05) {
                if s.inland_sea {
                    OutletKind::InlandSea
                } else {
                    OutletKind::Ocean
                }
            } else if let Some(l) = lake {
                l.outlet.kind
            } else if d.detail == Detail::World
                && crate::spatial::edge_distance(d.bounds, last) <= tolerance
                && !(d.wrap.is_some()
                    && last[1] > d.bounds.1 + tolerance
                    && last[1] < d.bounds.3 - tolerance)
            {
                OutletKind::External
            } else {
                return Err(format!("River {} has no connected outlet", pin.id));
            };
            (
                None,
                lake.map(|l| l.outlet.clone()).unwrap_or(Outlet {
                    id: Id::v5(pin.id, b"outlet"),
                    position: last,
                    kind,
                }),
            )
        };
        let geometry = trace(&path);
        if !d
            .kernel
            .relation(&d.outline, &geometry, Predicate::Covers)?
        {
            return Err("A pinned river leaves its map".into());
        }
        let length = d.kernel.length(&geometry)?;
        let area = (length * 0.4).powf(1.8);
        let q = (first.climate.rainfall_mm_year * area / 1000. / 31_557_600. * 0.4).max(0.01);
        self.reaches.retain(|r| r.id != pin.id);
        self.reaches.push(Reach {
            id: pin.id,
            pinned: pin.exact,
            geometry,
            downstream,
            outlet,
            contributing_area_m2: area,
            runoff_m3_s: q,
            perennial: q > 0.02,
            width_m: 3.2 * q.powf(0.46),
            depth_m: 0.32 * q.powf(0.31),
            stages_m: [first.height, previous],
            slope: ((first.height - previous) / length).max(0.),
            metric: d.detail == Detail::Metric,
        });
        Ok(())
    }
    pub(super) fn reach_forms(
        &mut self,
        d: &Domain<'_>,
        c: &WaterControls,
        index: usize,
        dry_land: Option<&Geometry>,
    ) -> Result<(), String> {
        let r = &self.reaches[index];
        let Some(path) = crate::spatial::trace_paths(&r.geometry).into_iter().next() else {
            return Ok(());
        };
        let a = xy(path[0]);
        let upstream = (d.sample)(a)?;
        let mut forms = Vec::new();
        let mut works = Vec::new();
        let mut feature = |kind: &str, layer: &str, geometry: Geometry| {
            forms.push(HydroFeature::new(
                Id::v5(r.id, kind.as_bytes()),
                layer,
                kind,
                geometry,
                r.id,
            ));
        };
        if r.metric {
            if let Some(surface) = r.banks(d)? {
                feature("channel-surface", "rivers", surface);
            }
        }
        if let Some(plain) = floodplain_polygon(d, c, r, dry_land)? {
            feature("floodplain", "geology", plain);
        }
        if upstream.permeability > 0.65
            && upstream.climate.rainfall_mm_year > 300.
            && !self.reaches.iter().any(|t| t.downstream == Some(r.id))
        {
            feature("spring", "geology", point(a));
        }
        if let Some(p) = waterfall(d, &path)? {
            feature("waterfall", "geology", point(p));
        }
        // On a metric map a river's own channel is cut into the ground; at coarser scales
        // the ground water reshaped over the whole map (`reshaping`) carries its valley.
        if r.metric {
            if let Some(work) = c.shaping.amendment(
                d,
                r.id,
                Earthwork::ChannelBed,
                &r.geometry,
                r.width_m * (0.5 + 1.5 * c.incision),
                -r.depth_m * (0.4 + 1.6 * c.incision),
            )? {
                works.push(work);
            }
        }
        mouth(d, c, r, &path, &mut feature, &mut works)?;
        self.landforms
            .retain(|f| !forms.iter().any(|new| new.id == f.id));
        self.amendments.retain(|a| {
            !works
                .iter()
                .any(|new| new.cause == a.cause && new.kind == a.kind)
        });
        self.landforms.extend(forms);
        self.amendments.extend(works);
        Ok(())
    }
}
fn floodplain_polygon(
    d: &Domain<'_>,
    c: &WaterControls,
    r: &Reach,
    dry_land: Option<&Geometry>,
) -> Result<Option<Geometry>, String> {
    let min_flood_q = if d.spacing >= 1_000. {
        (d.spacing * d.spacing * 0.01 / 31_557_600.).max(0.05)
    } else {
        0.
    };
    if r.slope >= 0.015 || r.runoff_m3_s < min_flood_q || c.floodplains <= 0. {
        return Ok(None);
    }
    let flood_width = r.width_m * (1.3 + 4. * c.floodplains) / (1. + 80. * r.slope);
    let Some(plain) = d
        .kernel
        .buffer(&r.geometry, flood_width)?
        .map(|g| d.clip(&g))
        .transpose()?
        .flatten()
    else {
        return Ok(None);
    };
    let Some(land) = dry_land else {
        return Ok(Some(plain));
    };
    Ok(d
        .kernel
        .overlay(&plain, land, Overlay::Intersection)?
        .and_then(atlas_map::regions::polygon))
}

fn is_delta_mouth(d: &Domain<'_>, c: &WaterControls, r: &Reach, exposure: f64) -> bool {
    let min_delta_area = if d.spacing >= 1_000. {
        d.spacing * d.spacing * 12.
    } else {
        0.
    };
    r.contributing_area_m2 >= min_delta_area
        && r.slope < 0.006
        && exposure < (0.24 + 0.45 * c.deltas) / (1. + r.slope * 40.)
        && r.runoff_m3_s > 0.2
}

fn waterfall(d: &Domain<'_>, path: &[Position]) -> Result<Option<Point>, String> {
    let mut fall = None;
    for seg in path.windows(2) {
        let p = xy(seg[0]);
        let q = xy(seg[1]);
        let drop = (d.sample)(p)?.height - (d.sample)(q)?.height;
        let grade = drop / (p[0] - q[0]).hypot(p[1] - q[1]).max(0.1);
        if drop > 2. && grade > 0.075 && fall.is_none_or(|(_, max)| grade > max) {
            fall = Some((p, grade));
        }
    }
    Ok(fall.map(|(p, _)| p))
}
fn mouth(
    d: &Domain<'_>,
    c: &WaterControls,
    r: &Reach,
    path: &[Position],
    feature: &mut impl FnMut(&str, &str, Geometry),
    works: &mut Vec<Amendment>,
) -> Result<(), String> {
    let b = xy(*path.last().unwrap());
    if r.downstream.is_none()
        && matches!(r.outlet.kind, OutletKind::Ocean | OutletKind::InlandSea)
        && d.kernel.distance(&point(b), &point(r.outlet.position))? < d.spacing * 0.1
    {
        let s = (d.sample)(b)?;
        let p = xy(path[path.len() - 2]);
        let length = (b[0] - p[0]).hypot(b[1] - p[1]).max(0.1);
        let v = [(b[0] - p[0]) / length, (b[1] - p[1]) / length];
        let delta = is_delta_mouth(d, c, r, s.climate.marine_exposure);
        feature(if delta { "delta" } else { "estuary" }, "geology", point(b));
        if delta {
            let size = (r.width_m * (6. + 5. * c.deltas)).min(length * 0.32);
            if let Some(g) = distributaries(d, b, v, size)? {
                feature("distributary", "rivers", g.clone());
                if let Some(a) = c.shaping.amendment(
                    d,
                    r.id,
                    Earthwork::ShoreAccretion,
                    &g,
                    r.width_m * 1.4,
                    r.depth_m * 0.4,
                )? {
                    works.push(a);
                }
            }
        } else if r.slope > 0.04 {
            feature("cliff", "geology", point(b));
        } else {
            let extent = r.width_m * (2. + 3. * s.climate.marine_exposure);
            let tip = [b[0] - v[1] * extent, b[1] + v[0] * extent];
            if let Some(g) = d.clip(&trace(&[b, tip]))? {
                feature("shore-bar", "geology", g.clone());
                if let Some(a) = c.shaping.amendment(
                    d,
                    r.id,
                    Earthwork::Alluvium,
                    &g,
                    r.width_m * 0.6,
                    r.depth_m * 0.25,
                )? {
                    works.push(a);
                }
            }
        }
    }
    Ok(())
}
fn distributaries(
    d: &Domain<'_>,
    b: Point,
    v: Point,
    size: f64,
) -> Result<Option<Geometry>, String> {
    let head = [b[0] - v[0] * size, b[1] - v[1] * size];
    let mut branches = vec![];
    for side in [-1., 1.] {
        let tip = [
            b[0] + size * (v[0] * 0.3 - v[1] * side),
            b[1] + size * (v[1] * 0.3 + v[0] * side),
        ];
        if let Some(g) = d.clip(&trace(&[head, tip]))? {
            branches.push(g);
        }
    }
    if branches.is_empty() {
        Ok(None)
    } else {
        d.kernel.union_all(&branches)
    }
}
