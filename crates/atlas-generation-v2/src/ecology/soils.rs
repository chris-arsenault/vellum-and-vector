use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SoilKind {
    Residual,
    Alluvial,
    Sand,
    Rock,
    Peat,
    Saline,
    Till,
    Organic,
    Volcanic,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoilSample {
    pub kind: SoilKind,
    pub fertility: f64,
    pub depth_m: f64,
    pub drainage: f64,
    pub salinity: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SoilControls {
    pub diversity: f64,
    pub fertility: f64,
    pub contrast: f64,
    pub patch_scale: f64,
    pub zones: Vec<Zone<SoilKind>>,
}
impl Default for SoilControls {
    fn default() -> Self {
        Self {
            diversity: 0.65,
            fertility: 0.55,
            contrast: 0.65,
            patch_scale: 0.55,
            zones: vec![],
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Soils {
    pub patches: Vec<Patch<SoilSample>>,
}
impl PatchQuery<'_, SoilSample> {
    pub fn at(&self, p: Point) -> Result<Option<SoilSample>, String> {
        Ok(self.patch(p)?.map(|s| {
            let n = perturb(s.seed, p, s.scale_m);
            SoilSample {
                fertility: (s.value.fertility + 0.09 * n).clamp(0., 1.),
                depth_m: (s.value.depth_m * (1. + 0.22 * n)).max(0.01),
                ..s.value
            }
        }))
    }
}
impl Soils {
    pub fn query<'a>(
        &'a self,
        k: &'a dyn SpatialKernel,
    ) -> Result<PatchQuery<'a, SoilSample>, String> {
        PatchQuery::new(k, &self.patches)
    }
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.patches
            .iter()
            .map(|p| feature(p, "soils", &class_name(p.value.kind)))
            .collect()
    }
    pub fn generate(
        d: &Domain<'_>,
        seed: u64,
        c: &SoilControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        finite_controls(&[c.diversity, c.contrast, c.fertility, c.patch_scale])?;
        let count = 3.7 + (1. - c.patch_scale) * 5.;
        let spacing = d.spacing(count);
        let parents = inherited(d, parent.map_or(&[][..], |s| s.patches.as_slice()))?;
        let previous = PatchQuery::new(d.k, &parents)?;
        let mut patches = vec![];
        let mut details = vec![];
        let draw = Chance::for_seed(seed, "weathered soil envelopes");
        for (i, g) in cells(d, seed, count)?.into_iter().enumerate() {
            let p = xy(d.k.interior_position(&g)?);
            let site = d.environment(p)?;
            let kind = classify(&site, c, perturb(seed, p, spacing * 2.));
            let sample = character(kind, &site, c);
            let id = d.id("soil province", i);
            let patch = Patch {
                id,
                source: None,
                geometry: g.clone(),
                value: sample,
                seed: seed ^ id_seed(id),
                scale_m: spacing,
                pinned: false,
            };
            if let Some(prior) = previous.patch(p)? {
                let local = lobe(
                    p,
                    [spacing * 0.52, spacing * 0.27],
                    draw.between(p, [0., std::f64::consts::PI]),
                    seed,
                    0.48,
                );
                if let Some(geometry) =
                    d.k.overlay(&local, &g, Overlay::Intersection)?
                        .and_then(polygon)
                {
                    let mut refined = sample;
                    refined.fertility = 0.55 * sample.fertility + 0.45 * prior.value.fertility;
                    details.push(Patch {
                        id: Id::v5(id, b"soil lens"),
                        source: Some(prior.id),
                        geometry,
                        value: refined,
                        ..patch.clone()
                    });
                }
            }
            patches.push(patch)
        }
        drop(previous);
        patches.extend(parents);
        patches.extend(details);
        for s in d.supports {
            let (kind, extra) = match s.kind {
                SupportKind::River => (SoilKind::Alluvial, s.width_m * 1.8),
                SupportKind::Floodplain | SupportKind::Alluvium => (SoilKind::Alluvial, 0.),
                SupportKind::GlacialTill => (SoilKind::Till, 0.),
                SupportKind::ShoreDeposit => (SoilKind::Sand, 0.),
                SupportKind::Greenwood => (SoilKind::Organic, 0.),
                SupportKind::Fire => (SoilKind::Volcanic, 0.),
                SupportKind::Salt => (SoilKind::Saline, 0.),
                SupportKind::Spring => (SoilKind::Peat, s.width_m),
                _ => continue,
            };
            if s.strength <= 0. {
                continue;
            }
            if let Some(g) = d
                .support_shape(s, extra)?
                .map(|g| d.dry(&g))
                .transpose()?
                .flatten()
            {
                let id = Id::v5(s.id, class_name(kind).as_bytes());
                let site = d.environment(xy(d.k.interior_position(&g)?))?;
                patches.retain(|v| v.id != id);
                patches.push(Patch {
                    id,
                    source: Some(s.id),
                    geometry: g,
                    value: character(kind, &site, c),
                    seed: seed ^ id_seed(id),
                    scale_m: s.width_m.max(spacing * 0.1),
                    pinned: false,
                })
            }
        }
        for zone in &c.zones {
            let g = d
                .dry(&zone.geometry)?
                .ok_or("Soil instruction needs dry ground")?;
            let site = d.environment(xy(d.k.interior_position(&g)?))?;
            patches.retain(|p| p.id != zone.id);
            patches.push(Patch {
                id: zone.id,
                source: None,
                geometry: g,
                value: character(zone.kind, &site, c),
                scale_m: spacing,
                seed: seed ^ id_seed(zone.id),
                pinned: true,
            });
        }
        Ok(Self { patches })
    }
}
fn classify(s: &Site, c: &SoilControls, n: f64) -> SoilKind {
    if s.slope > 0.14 - 0.06 * c.contrast || s.z > 2400. + 700. * n {
        return SoilKind::Rock;
    }
    if s.air.annual_mm > 1400. && s.slope < 0.025 && n > 0.35 - c.diversity * 0.3 {
        return SoilKind::Peat;
    }
    if s.air.aridity > 0.65 && (s.z < 120. || s.rock == Material::Sedimentary) {
        return SoilKind::Sand;
    }
    if s.rock == Material::Volcanic {
        return SoilKind::Volcanic;
    }
    SoilKind::Residual
}
fn character(kind: SoilKind, s: &Site, c: &SoilControls) -> SoilSample {
    let (base, drains, salinity): (f64, f64, f64) = match kind {
        SoilKind::Residual => (1.05, 0.55, 0.03),
        SoilKind::Alluvial => (2.1, 0.58, 0.01),
        SoilKind::Rock => (0.11, 0.85, 0.02),
        SoilKind::Peat => (1.8, 0.09, 0.01),
        SoilKind::Saline => (0.45, 0.36, 0.94),
        SoilKind::Organic => (2.6, 0.57, 0.02),
        SoilKind::Sand => (0.72, 0.95, 0.18),
        SoilKind::Till => (0.67, 0.41, 0.03),
        SoilKind::Volcanic => (0.75, 0.66, 0.035),
    };
    let wet = (s.air.annual_mm / 1700.).clamp(0., 1.);
    let depth_m = base * (0.76 + 0.43 * wet) / (1. + s.slope.min(3.) * 1.8 * c.contrast);
    let drainage = (drains + 0.16 * s.slope.min(1.) - 0.16 * wet * c.contrast).clamp(0., 1.);
    let rooting = depth_m / (0.45 + depth_m);
    let fertility = (rooting
        * (1. - (drainage - 0.52).abs() * 1.35)
        * (1. - salinity * 0.94)
        * (0.55 + 0.45 * wet)
        * (0.45 + 1.05 * c.fertility))
        .clamp(0., 1.);
    SoilSample {
        kind,
        depth_m,
        drainage,
        salinity,
        fertility,
    }
}
