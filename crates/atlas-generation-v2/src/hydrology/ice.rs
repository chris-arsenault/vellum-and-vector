use super::mesh::Mesh;
use super::*;
use atlas_hpc::{radix_order, Direction, NumericKey};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IcePin {
    pub id: Id,
    /// A required ice edge encloses an area; a glacier route is directed downhill.
    pub geometry: Geometry,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct IceControls {
    pub extent: f64,
    pub persistence: f64,
    pub tongue_reach: f64,
    pub density: f64,
    pub relict: f64,
    pub marine: f64,
    pub shaping: Shaping,
    pub pins: Vec<IcePin>,
}
impl Default for IceControls {
    fn default() -> Self {
        Self {
            extent: 0.5,
            persistence: 0.5,
            tongue_reach: 0.5,
            density: 0.5,
            relict: 0.35,
            marine: 0.5,
            shaping: Default::default(),
            pins: vec![],
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Meltwater {
    pub cause: Id,
    pub point: Point,
    /// Long-term annual melt volume at the terminus in cubic metres per year.
    pub volume_m3_year: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuroraBinding {
    pub ice: Id,
    pub source: Id,
    pub point: Point,
    pub charge: f64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct IceGeography {
    pub records: Vec<HydroFeature>,
    pub meltwater: Vec<Meltwater>,
    pub aurora: Vec<AuroraBinding>,
    pub amendments: Vec<Amendment>,
}
struct Accumulation {
    mesh: Mesh,
    labels: Vec<u8>,
    supply: Vec<f64>,
    downhill: Vec<Option<usize>>,
}
struct IceBed<'a> {
    id: Id,
    axis: &'a Geometry,
    width: f64,
    terminal: bool,
}
impl IceGeography {
    pub fn features(&self) -> Vec<crate::stage::ProcessFeature> {
        self.records.iter().map(HydroFeature::published).collect()
    }
    pub fn generate(
        domain: &Domain<'_>,
        seed: u64,
        controls: &IceControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        if [
            controls.extent,
            controls.persistence,
            controls.tongue_reach,
            controls.density,
            controls.relict,
            controls.marine,
        ]
        .iter()
        .any(|v| !(0. ..=1.).contains(v))
        {
            return Err("Ice controls must lie between zero and one".into());
        }
        let mut ice = Self::default();
        if let Some(p) = parent {
            ice = p.capture(domain)?;
        }
        match domain.detail {
            Detail::Metric => ice.contacts(domain)?,
            _ => ice.compose(domain, seed, controls)?,
        }
        for pin in &controls.pins {
            ice.adopt(domain, pin)?;
        }
        Ok(ice)
    }
    fn capture(&self, domain: &Domain<'_>) -> Result<Self, String> {
        let p = self;
        let mut ice = Self::default();
        for f in &p.records {
            if let Some(local) = f.capture(domain)? {
                ice.records.push(local);
            }
        }
        for melt in &p.meltwater {
            if domain
                .kernel
                .relation(&domain.outline, &point(melt.point), Predicate::Covers)?
            {
                ice.meltwater.push(melt.clone());
            }
        }
        for a in &p.aurora {
            if domain
                .kernel
                .relation(&domain.outline, &point(a.point), Predicate::Covers)?
            {
                ice.aurora.push(a.clone());
            }
        }
        for a in &p.amendments {
            if let Some(support) = domain.clip(&a.support)? {
                ice.amendments.push(Amendment {
                    support,
                    ..a.clone()
                });
            }
        }
        Ok(ice)
    }
    fn contacts(&mut self, domain: &Domain<'_>) -> Result<(), String> {
        let tongues: Vec<_> = self
            .records
            .iter()
            .filter(|f| f.kind == "glacier")
            .cloned()
            .collect();
        for f in tongues {
            if let Some(width) = f.attributes.get("widthM").and_then(|v| v.as_f64()) {
                let banks = domain.kernel.buffer(&f.geometry, width * 0.5)?;
                if let Some(g) = banks.map(|g| domain.clip(&g)).transpose()?.flatten() {
                    self.records.push(HydroFeature::new(
                        Id::v5(f.id, b"metric ice contact"),
                        "geology",
                        "ice-edge",
                        g,
                        f.id,
                    ));
                }
            }
        }
        Ok(())
    }
    fn adopt(&mut self, domain: &Domain<'_>, pin: &IcePin) -> Result<(), String> {
        let kind = match &pin.geometry {
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. } => "ice-cap",
            Geometry::LineString { coordinates } if coordinates.len() >= 2 => {
                for segment in coordinates.windows(2) {
                    if (domain.sample)(xy(segment[1]))?.height
                        > (domain.sample)(xy(segment[0]))?.height + 2.
                    {
                        return Err(format!("Pinned glacier {} climbs uphill", pin.id));
                    }
                }
                "glacier"
            }
            _ => return Err("An ice pin requires a polygon or downhill route".into()),
        };
        if !domain
            .kernel
            .relation(&domain.outline, &pin.geometry, Predicate::Covers)?
        {
            return Err("A required ice pin leaves the map".into());
        }
        self.records.retain(|f| f.id != pin.id);
        self.records.push(HydroFeature::new(
            pin.id,
            "geology",
            kind,
            pin.geometry.clone(),
            pin.id,
        ));
        Ok(())
    }
    fn compose(&mut self, domain: &Domain<'_>, seed: u64, c: &IceControls) -> Result<(), String> {
        let mesh = Mesh::sample(domain, seed)?;
        let snow = Accumulation::new(mesh, c);
        self.icefields(domain, c, &snow)?;
        self.tongues(domain, c, snow)
    }
    fn icefields(
        &mut self,
        domain: &Domain<'_>,
        c: &IceControls,
        snow: &Accumulation,
    ) -> Result<(), String> {
        let mesh = &snow.mesh;
        let inherited: Vec<_> = self
            .records
            .iter()
            .filter(|f| {
                matches!(
                    f.kind.as_str(),
                    "ice-cap" | "snowfield" | "sea-ice" | "seasonal-sea-ice"
                )
            })
            .map(|f| domain.kernel.prepare_area(&f.geometry))
            .collect::<Result<_, _>>()?;
        for (label, cells) in mesh.groups(&snow.labels) {
            if cells.len() < 2
                || (domain.detail != Detail::World && cells.iter().any(|&i| mesh.edge(i)))
            {
                continue;
            }
            let Some(peak) = snow.peak(&cells) else {
                continue;
            };
            let mut prior = false;
            for mask in &inherited {
                if mask.covers(&point(mesh.points[peak]))? {
                    prior = true;
                    break;
                }
            }
            if prior {
                continue;
            }
            self.icefield(domain, c, snow, label, &cells)?;
        }
        Ok(())
    }
}
impl Accumulation {
    /// The cell of a group that gathers the most snow.
    fn peak(&self, cells: &[usize]) -> Option<usize> {
        cells
            .iter()
            .copied()
            .max_by(|&a, &b| self.supply[a].total_cmp(&self.supply[b]))
    }
    fn new(mesh: Mesh, c: &IceControls) -> Self {
        let n = mesh.points.len();
        let mut labels = vec![0; n];
        let mut supply = vec![0.; n];
        let mut downhill = vec![None; n];
        let freezing = -3. + c.extent * 8.;
        for i in 0..n {
            if !mesh.active.has(i) {
                continue;
            }
            let s = mesh.sites[i];
            let t = s.climate;
            let summer = t.temperature_c + t.seasonal_range_c * (0.42 - 0.16 * c.persistence);
            if s.coast < 0. {
                if c.marine > 0. && summer < -0.8 + 1.4 * c.marine - t.marine_exposure * 2. {
                    labels[i] = 3;
                } else if c.marine > 0.
                    && t.temperature_c - t.seasonal_range_c * 0.43
                        < -4. + 4. * c.marine - t.marine_exposure * 3.
                {
                    labels[i] = 4;
                }
                continue;
            }
            let snowfall =
                (t.rainfall_mm_year / 1000.).max(0.) * ((5. - t.temperature_c) / 12.).clamp(0., 1.);
            let balance = snowfall - ((summer - freezing) * 0.075).max(0.);
            if balance > 0.06 && summer < freezing + 4. {
                labels[i] = 1;
                supply[i] = balance * mesh.area();
            } else if c.relict > 0.
                && s.height > 350.
                && summer < freezing + 10. * c.relict
                && snowfall > 0.18
            {
                labels[i] = 2;
            }
            downhill[i] = mesh
                .neighbors(i)
                .filter(|&j| mesh.sites[j].height < s.height)
                .min_by(|&a, &b| mesh.sites[a].height.total_cmp(&mesh.sites[b].height));
        }
        Self {
            mesh,
            labels,
            supply,
            downhill,
        }
    }
}
impl IceGeography {
    fn icefield(
        &mut self,
        domain: &Domain<'_>,
        c: &IceControls,
        snow: &Accumulation,
        label: u8,
        cells: &[usize],
    ) -> Result<(), String> {
        let Some(peak) = snow.peak(cells) else {
            return Ok(());
        };
        let mesh = &snow.mesh;
        let kind = match label {
            1 if cells.len() >= 16 => "ice-cap",
            1 => "snowfield",
            2 => "relict-icefield",
            3 => "sea-ice",
            _ => "seasonal-sea-ice",
        };
        let id = domain.id(kind, peak);
        if let Some(g) = mesh.area_shape(domain, cells)? {
            self.records.push(HydroFeature::new(
                id,
                if label >= 3 { "oceans" } else { "geology" },
                kind,
                g,
                id,
            ));
            if label <= 2 {
                self.bind_aurora(mesh, cells, id);
            }
            if label == 2 {
                self.relict(domain, c, snow, cells, id)?;
            }
        }
        Ok(())
    }
    fn bind_aurora(&mut self, mesh: &Mesh, cells: &[usize], id: Id) {
        let best = cells
            .iter()
            .copied()
            .filter(|&i| mesh.sites[i].climate.aurora_source.is_some())
            .max_by(|&a, &b| {
                mesh.sites[a]
                    .climate
                    .aurora_potential
                    .total_cmp(&mesh.sites[b].climate.aurora_potential)
            });
        if let Some(i) = best {
            let t = mesh.sites[i].climate;
            if t.aurora_potential > 0. {
                self.aurora.push(AuroraBinding {
                    ice: id,
                    source: t.aurora_source.unwrap(),
                    point: mesh.points[i],
                    charge: t.aurora_potential,
                });
            }
        }
    }
    fn relict(
        &mut self,
        domain: &Domain<'_>,
        c: &IceControls,
        snow: &Accumulation,
        cells: &[usize],
        id: Id,
    ) -> Result<(), String> {
        let mesh = &snow.mesh;
        let head = *cells
            .iter()
            .max_by(|&&a, &&b| mesh.sites[a].height.total_cmp(&mesh.sites[b].height))
            .unwrap();
        let mut path = vec![mesh.points[head]];
        let mut cell = head;
        while let Some(j) = snow.downhill[cell] {
            if snow.labels[j] != 2 {
                break;
            }
            path.push(mesh.points[j]);
            cell = j;
        }
        if path.len() > 1 {
            if let Some(g) = mesh.trace(domain, &path)? {
                self.forms(
                    domain,
                    c,
                    IceBed {
                        id,
                        axis: &g,
                        width: mesh.step[0].min(mesh.step[1]) * 0.32,
                        terminal: true,
                    },
                )?;
            }
        }
        Ok(())
    }
    fn tongues(
        &mut self,
        domain: &Domain<'_>,
        c: &IceControls,
        snow: Accumulation,
    ) -> Result<(), String> {
        let Accumulation {
            mesh,
            mut supply,
            downhill,
            ..
        } = snow;
        let freezing = -3. + c.extent * 8.;
        let n = mesh.points.len();
        let inherited_axes: Vec<_> = self
            .records
            .iter()
            .filter(|f| f.kind == "glacier")
            .map(|f| f.geometry.clone())
            .collect();
        let axes = domain.kernel.index(&inherited_axes)?;
        let heights = mesh.sites.iter().map(|s| s.height).collect::<Vec<_>>();
        let order = radix_order(&[NumericKey::Float(&heights)], Direction::Descending)?;
        let mut flow = vec![None; n];
        let mut donors = vec![0usize; n];
        let threshold = mesh.area() * (4. - 3.5 * c.density);
        for &i in &order {
            let Some(j) = downhill[i] else { continue };
            if mesh.sites[j].coast < 0. {
                continue;
            }
            let ablation =
                mesh.area() * (mesh.sites[j].climate.temperature_c - freezing).max(0.) * 0.09
                    / (0.3 + c.tongue_reach);
            let carried = (supply[i] - ablation).max(0.);
            if carried > 0. {
                supply[j] += carried;
                if supply[i] > threshold {
                    flow[i] = Some(j);
                    donors[j] += 1;
                }
            }
        }
        for &head in &order {
            if flow[head].is_none() || donors[head] == 1 {
                continue;
            }
            let nodes = tongue_nodes(head, &flow, &donors);
            let i = *nodes.last().unwrap();
            if domain.detail != Detail::World
                && (nodes.iter().any(|&v| mesh.edge(v))
                    || axes
                        .nearest_with_distance(Position::XY(mesh.points[head]))?
                        .is_some_and(|(_, d)| d < domain.spacing))
            {
                continue;
            }
            let Some(axis) = mesh.trace(
                domain,
                &nodes.iter().map(|&v| mesh.points[v]).collect::<Vec<_>>(),
            )?
            else {
                continue;
            };
            let id = domain.id("glacier", head);
            let width = (supply[i].max(supply[head]).sqrt() * 0.15).max(1.);
            let mut f = HydroFeature::new(id, "geology", "glacier", axis.clone(), id);
            f.attributes.insert("widthM".into(), width.into());
            f.attributes
                .insert("thicknessM".into(), (width.sqrt() * 3.).into());
            if flow[i].is_some() {
                f.attributes
                    .insert("joins".into(), serde_json::json!(domain.id("glacier", i)));
            }
            self.records.push(f);
            self.forms(
                domain,
                c,
                IceBed {
                    id,
                    axis: &axis,
                    width,
                    terminal: flow[i].is_none(),
                },
            )?;
            if flow[i].is_none() {
                self.meltwater.push(Meltwater {
                    cause: id,
                    point: mesh.points[i],
                    volume_m3_year: supply[i],
                });
            }
        }
        Ok(())
    }
    fn forms(
        &mut self,
        d: &Domain<'_>,
        c: &IceControls,
        IceBed {
            id,
            axis,
            width,
            terminal,
        }: IceBed<'_>,
    ) -> Result<(), String> {
        let Some(path) = crate::spatial::trace_paths(axis).into_iter().next() else {
            return Ok(());
        };
        let center = point(xy(path[0]));
        for (kind, g, r, earth, depth) in [
            (
                "cirque",
                center,
                width * 0.7,
                Earthwork::Cirque,
                -width.sqrt(),
            ),
            (
                "glacial-trough",
                axis.clone(),
                width * 0.55,
                Earthwork::GlacialTrough,
                -width.sqrt() * 1.7,
            ),
        ] {
            if let Some(outline) = d
                .kernel
                .buffer(&g, r)?
                .map(|g| d.clip(&g))
                .transpose()?
                .flatten()
            {
                self.records.push(HydroFeature::new(
                    Id::v5(id, kind.as_bytes()),
                    "geology",
                    kind,
                    outline,
                    id,
                ));
                if let Some(a) = c.shaping.amendment(d, id, earth, &g, r, depth)? {
                    self.amendments.push(a);
                }
            }
        }
        if terminal {
            let a = xy(path[path.len() - 2]);
            let p = xy(path[path.len() - 1]);
            let len = (p[0] - a[0]).hypot(p[1] - a[1]).max(0.01);
            let v = [(p[0] - a[0]) / len, (p[1] - a[1]) / len];
            let arc: Vec<_> = (-4..=4)
                .map(|i| {
                    let t = f64::from(i) / 4.;
                    let cross = t * width * 0.65;
                    let along = width * (0.15 - 0.36 * t * t);
                    [
                        p[0] + v[0] * along - v[1] * cross,
                        p[1] + v[1] * along + v[0] * cross,
                    ]
                })
                .collect();
            if let Some(g) = d.clip(&trace(&arc))? {
                self.records.push(HydroFeature::new(
                    Id::v5(id, b"moraine"),
                    "geology",
                    "moraine",
                    g.clone(),
                    id,
                ));
                if let Some(a) = c.shaping.amendment(
                    d,
                    id,
                    Earthwork::Till,
                    &g,
                    width * 0.14,
                    width.sqrt() * 0.4,
                )? {
                    self.amendments.push(a);
                }
            }
        }
        Ok(())
    }
}
fn tongue_nodes(head: usize, flow: &[Option<usize>], donors: &[usize]) -> Vec<usize> {
    let mut nodes = vec![head];
    let mut i = head;
    while let Some(j) = flow[i] {
        nodes.push(j);
        i = j;
        if donors[j] != 1 {
            break;
        }
    }
    nodes
}
