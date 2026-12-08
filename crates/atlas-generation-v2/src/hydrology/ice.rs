use super::mesh::Mesh;
use super::*;
use crate::{chance::Chance, past::WorldPast};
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
    /// How the ice, today's and relict, wore down, laid on and pressed down the ground.
    #[serde(default)]
    pub reshaping: Option<std::sync::Arc<Reshaping>>,
    /// Adaptive resolution triggers along glaciers, fjords, and drowned troughs.
    #[serde(default)]
    pub detail_triggers: Vec<crate::detail::DetailTrigger>,
}
/// Labels a station takes: lasting ice, mountain ice relict from a colder past, sea ice
/// and seasonal sea ice.
const ICE: u8 = 1;
const RELICT: u8 = 2;
const SEA_ICE: u8 = 3;
const SEASONAL_SEA_ICE: u8 = 4;
/// The ice a station lies under: today's, from the snow it keeps, or relict glaciation of
/// the world's last great cold, which reached further toward the equator and covered
/// ground whatever its snowfall.
#[derive(Clone, Copy)]
struct Regime {
    freezing: f64,
    persistence: f64,
    marine: f64,
    /// Degrees colder the last great cold's summers were.
    glacial_c: f64,
    /// Relict glaciation: ice spread over the ground without needing snow to fall on it.
    relict_sheet: bool,
}
impl Regime {
    fn present(c: &IceControls, past: &WorldPast) -> Self {
        Self {
            freezing: -3. + c.extent * 8.,
            persistence: c.persistence,
            marine: c.marine,
            glacial_c: past.glacial_cooling_c(),
            relict_sheet: false,
        }
    }
    /// Relict glaciation: everywhere the great cold's summers were cold enough for ground
    /// ice, so ice-scoured ground extends far beyond today's ice.
    fn relict_sheet(c: &IceControls, past: &WorldPast) -> Self {
        let present = Self::present(c, past);
        Self {
            freezing: present.freezing + present.glacial_c,
            relict_sheet: true,
            ..present
        }
    }
    fn temperature(&self, t: &HydroClimate) -> f64 {
        t.temperature_c
    }
    fn summer(&self, t: &HydroClimate) -> f64 {
        self.temperature(t) + t.seasonal_range_c * (0.42 - 0.16 * self.persistence)
    }
    fn snowfall(&self, t: &HydroClimate) -> f64 {
        (t.rainfall_mm_year / 1000.).max(0.) * ((5. - self.temperature(t)) / 12.).clamp(0., 1.)
    }
    /// Ice a station melts each year from ice flowing into it, in cubic metres.
    fn ablation(&self, mesh: &Mesh, j: usize, c: &IceControls) -> f64 {
        mesh.area() * (self.temperature(&mesh.sites[j].climate) - self.freezing).max(0.) * 0.09
            / (0.3 + c.tongue_reach)
    }
    /// Ice gained each year, in metres of water: snow kept after the summer melt, or for
    /// relict glaciation, how far inside its reach the ground lies.
    fn balance(&self, t: &HydroClimate) -> f64 {
        if self.relict_sheet {
            ((self.freezing + 4. - self.summer(t)) * 0.05).max(0.)
        } else {
            self.snowfall(t) - ((self.summer(t) - self.freezing) * 0.075).max(0.)
        }
    }
    /// How far a site lies inside ice of `label`: positive inside, negative outside, and
    /// continuous across the edge so the edge can be found between stations.
    fn margin(&self, s: &Site, label: u8) -> f64 {
        let t = &s.climate;
        let sea = s.coast < 0.;
        match label {
            ICE if !sea && self.relict_sheet => (self.freezing + 4. - self.summer(t)) * 0.05,
            ICE if !sea => {
                (self.balance(t) - 0.06).min((self.freezing + 4. - self.summer(t)) * 0.05)
            }
            // Mountain glaciers of the great cold, where its summers left high ground cold.
            RELICT if !sea && self.glacial_c > 0. => ((s.height - 350.) / 1000.)
                .min((self.freezing + self.glacial_c / 6. - self.summer(t)) * 0.05)
                .min(self.snowfall(t) - 0.18),
            SEA_ICE if sea && self.marine > 0. => {
                (-0.8 + 1.4 * self.marine - t.marine_exposure * 2. - self.summer(t)) * 0.05
            }
            SEASONAL_SEA_ICE if sea && self.marine > 0. => {
                (-4. + 4. * self.marine
                    - t.marine_exposure * 3.
                    - (self.temperature(t) - t.seasonal_range_c * 0.43))
                    * 0.05
            }
            _ => -1.,
        }
    }
    fn label(&self, s: &Site) -> u8 {
        let order: &[u8] = if s.coast < 0. {
            &[SEA_ICE, SEASONAL_SEA_ICE]
        } else {
            &[ICE, RELICT]
        };
        order
            .iter()
            .copied()
            .find(|&l| self.margin(s, l) > 0.)
            .unwrap_or(0)
    }
}
struct Accumulation {
    regime: Regime,
    labels: Vec<u8>,
    supply: Vec<f64>,
    downhill: Vec<Option<usize>>,
}
/// Today's flowing ice, or the ground relict glaciation scarred.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Extent {
    Today,
    Relict,
}
struct IceBed {
    id: Id,
    path: Vec<Point>,
    /// Trough width at each station of the path, in metres.
    widths: Vec<f64>,
    terminal: bool,
}
impl IceBed {
    /// The width a fraction of the way along the path.
    fn width_at(&self, t: f64) -> f64 {
        let x = t.clamp(0., 1.) * (self.widths.len() - 1) as f64;
        let k = (x.floor() as usize).min(self.widths.len().saturating_sub(2));
        let f = x - k as f64;
        match self.widths.get(k + 1) {
            Some(next) => self.widths[k] * (1. - f) + next * f,
            None => self.widths[k],
        }
    }
}
/// Sections a trough is cut in, each as wide as the ice that flowed through it.
const SECTIONS: usize = 4;
impl IceGeography {
    pub fn features(&self) -> Vec<crate::stage::ProcessFeature> {
        self.records.iter().map(HydroFeature::published).collect()
    }
    /// Today's ice and the evidence the world's last great cold left, as `past` records it.
    pub fn generate(
        domain: &Domain<'_>,
        seed: u64,
        controls: &IceControls,
        past: &WorldPast,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        if [
            controls.extent,
            controls.persistence,
            controls.tongue_reach,
            controls.density,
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
            _ => ice.compose(domain, seed, controls, past)?,
        }
        for pin in &controls.pins {
            ice.adopt(domain, pin)?;
        }
        ice.populate_detail_triggers(domain);
        Ok(ice)
    }
    fn populate_detail_triggers(&mut self, domain: &Domain<'_>) {
        if domain.adaptive <= 1 {
            return;
        }
        let base_m = (domain.spacing / 3.).max(1.);
        for rec in &self.records {
            if matches!(
                rec.kind.as_str(),
                "glacier" | "drowned-ground" | "fjord" | "moraine"
            ) {
                self.detail_triggers
                    .extend(crate::detail::DetailTrigger::from_geometry(
                        &rec.geometry,
                        0.45 * base_m,
                        crate::detail::MAX_ADAPTIVE_OCTAVES,
                    ));
            }
        }
    }
    fn capture(&self, domain: &Domain<'_>) -> Result<Self, String> {
        let p = self;
        // A region stands on ground its world's ice already reshaped.
        let mut ice = Self {
            reshaping: p.reshaping.clone(),
            ..Self::default()
        };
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
    fn compose(
        &mut self,
        domain: &Domain<'_>,
        seed: u64,
        c: &IceControls,
        past: &WorldPast,
    ) -> Result<(), String> {
        let mesh = Mesh::sample(domain, seed)?;
        let now = Accumulation::new(&mesh, Regime::present(c, past));
        let relict = Accumulation::new(&mesh, Regime::relict_sheet(c, past));
        self.icefields(domain, &mesh, &now)?;
        self.scoured_ground(domain, &mesh, &now, &relict)?;
        let (field, forms) = reshape(domain, &mesh, &now, &relict, &c.shaping, seed)?;
        self.reshaping = Some(std::sync::Arc::new(field));
        self.records.extend(forms);
        let draw = Chance::for_seed(seed, "glacier widths");
        let today = IceFlow::route(&mesh, c, Regime::present(c, past), now)?;
        self.tongues(domain, &mesh, &today, Extent::Today, draw)?;
        let great_cold = IceFlow::route(&mesh, c, Regime::present(c, past), relict)?;
        self.tongues(domain, &mesh, &great_cold, Extent::Relict, draw.nth(1))
    }
    fn icefields(
        &mut self,
        domain: &Domain<'_>,
        mesh: &Mesh,
        snow: &Accumulation,
    ) -> Result<(), String> {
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
            self.icefield(domain, mesh, snow, label, &cells)?;
        }
        Ok(())
    }
    /// Ground relict glaciation scoured and today's ice does not cover.
    fn scoured_ground(
        &mut self,
        domain: &Domain<'_>,
        mesh: &Mesh,
        now: &Accumulation,
        relict: &Accumulation,
    ) -> Result<(), String> {
        let field = |s: &Site| relict.regime.margin(s, ICE).min(-now.regime.margin(s, ICE));
        let labels: Vec<u8> = (0..mesh.points.len())
            .map(|i| u8::from(mesh.active.has(i) && field(&mesh.sites[i]) > 0.))
            .collect();
        for (_, cells) in mesh.groups(&labels) {
            if cells.len() < 3 {
                continue;
            }
            let Some(outline) = mesh.field_outline(
                domain,
                &cells,
                &|j| field(&mesh.sites[j]),
                Some(&|p, _| Ok(field(&(domain.sample)(p)?))),
            )?
            else {
                continue;
            };
            let id = domain.id("glaciated-ground", cells[0]);
            self.records.push(HydroFeature::new(
                id,
                "geology",
                "relict-icefield",
                outline,
                id,
            ));
        }
        Ok(())
    }
}
/// Metres of rock ice wears from ground of unit erodibility, per square root of the
/// stations whose ice flows through, on gentle ground.
const ICE_WEAR_M: f64 = 25.;
/// Deepest a glacier or ice sheet wears ground, in metres.
const ICE_WEAR_LIMIT_M: f64 = 900.;
/// Share of the crust's full response to an ice load still felt: all of it under today's
/// ice, a remnant where relict ice has gone and the ground has mostly rebounded.
const LOAD_TODAY: f64 = 0.28;
const LOAD_RELICT: f64 = 0.05;
/// How ice, over the whole history of glaciation the relict reach covers, wore the ground
/// down where it flowed, laid till under itself and moraine and outwash at and beyond
/// its margin, and pressed the land down under its weight.
fn reshape(
    d: &Domain<'_>,
    mesh: &Mesh,
    now: &Accumulation,
    relict: &Accumulation,
    shaping: &Shaping,
    seed: u64,
) -> Result<(Reshaping, Vec<HydroFeature>), String> {
    let n = mesh.points.len();
    let mut ledger = super::work::Ledger::new(n);
    // Ice thickness, metres: deeper the further inside the reach of glaciation.
    let thickness = |i: usize, a: &Accumulation| {
        if !mesh.active.has(i) || mesh.sites[i].coast < 0. {
            return 0.;
        }
        (a.regime.margin(&mesh.sites[i], ICE) * 4000.).clamp(0., 3000.)
    };
    let ice: Vec<f64> = (0..n).map(|i| thickness(i, relict)).collect();
    let heights: Vec<f64> = mesh.sites.iter().map(|s| s.height).collect();
    let order =
        radix_order(&[NumericKey::Float(&heights)], Direction::Descending).unwrap_or_default();
    // Ice flows downhill: the stations whose ice passes through each one.
    let mut flux = vec![0f64; n];
    for &i in &order {
        if ice[i] > 0. {
            flux[i] += 1.;
            if let Some(j) = relict.downhill[i].filter(|&j| ice[j] > 0.) {
                flux[j] += flux[i];
            }
        }
    }
    let step = mesh.step[0].min(mesh.step[1]);
    let mut source = vec![0.; n];
    for i in 0..n {
        if ice[i] <= 50. {
            continue;
        }
        let s = mesh.sites[i];
        let erodible = 0.3 + 0.7 * s.permeability;
        let slope = relict.downhill[i].map_or(0., |j| (s.height - mesh.sites[j].height) / step);
        let worn = (ICE_WEAR_M * erodible * flux[i].sqrt() * (0.5 + (slope / 0.01).min(3.)))
            .min(ICE_WEAR_LIMIT_M);
        ledger.worn[i] = worn;
        if slope < 0.004 && ice[i] > 400. {
            // Under a thick sheet on low ground: knobs and rock basins, and a share of
            // the load moulded back down as drumlinised till.
            ledger.texture(i, (0.5 * worn).min(60.), Texture::Scour);
            let till = 0.3 * worn;
            ledger.lay(i, till, Deposit::Till);
            ledger.texture(i, (0.4 * till).min(25.), Texture::Drumlins);
            source[i] = worn - till;
        } else {
            // In mountains: troughs between ridges the ice left sharp.
            ledger.texture(i, (0.3 * worn).min(300.), Texture::Dissection);
            source[i] = worn;
        }
    }
    let margin = |i: usize| ice[i] > 0. && relict.downhill[i].is_none_or(|j| ice[j] <= 0.);
    let toward = |i: usize| relict.downhill[i].filter(|&j| mesh.sites[j].coast >= 0.);
    let capacity = |i: usize| {
        if ice[i] > 0. && !margin(i) {
            f64::INFINITY
        } else {
            // Meltwater beyond the ice carries on what the slope lets it.
            let slope =
                toward(i).map_or(0., |j| (mesh.sites[i].height - mesh.sites[j].height) / step);
            mesh.area() * 40. * (slope / 0.002).min(4.)
        }
    };
    let room = |i: usize| if margin(i) { 150. } else { 40. };
    let kind = |i: usize| {
        if ice[i] > 0. {
            Deposit::Till
        } else {
            Deposit::Outwash
        }
    };
    super::work::Carrier {
        order: &order,
        toward: &toward,
        capacity: &capacity,
        room: &room,
        kind: &kind,
    }
    .route(mesh, &source, &mut ledger);
    // The weight of the ice: full under today's, a remnant under ice that has gone.
    let load: Vec<f64> = (0..n)
        .map(|i| {
            let today = thickness(i, now);
            LOAD_TODAY * today + LOAD_RELICT * (ice[i] - today).max(0.)
        })
        .collect();
    ledger.pressed = super::work::spread(mesh, &load, 6.);
    let cause = d.id("ice work", 0);
    let mut forms = ledger.landforms(d, mesh, cause)?;
    forms.extend(ledger.drowned(d, mesh, cause)?);
    Ok((ledger.into_reshaping(d, mesh, seed, shaping), forms))
}
impl Accumulation {
    /// The cell of a group that gathers the most snow.
    fn peak(&self, cells: &[usize]) -> Option<usize> {
        cells
            .iter()
            .copied()
            .max_by(|&a, &b| self.supply[a].total_cmp(&self.supply[b]))
    }
    fn new(mesh: &Mesh, regime: Regime) -> Self {
        let n = mesh.points.len();
        let mut labels = vec![0; n];
        let mut supply = vec![0.; n];
        let mut downhill = vec![None; n];
        for i in 0..n {
            if !mesh.active.has(i) {
                continue;
            }
            let s = mesh.sites[i];
            labels[i] = regime.label(&s);
            if s.coast < 0. {
                continue;
            }
            if labels[i] == ICE {
                supply[i] = regime.balance(&s.climate) * mesh.area();
            }
            downhill[i] = mesh
                .neighbors(i)
                .filter(|&j| mesh.sites[j].height < s.height)
                .min_by(|&a, &b| mesh.sites[a].height.total_cmp(&mesh.sites[b].height));
        }
        Self {
            regime,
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
        mesh: &Mesh,
        snow: &Accumulation,
        label: u8,
        cells: &[usize],
    ) -> Result<(), String> {
        let Some(peak) = snow.peak(cells) else {
            return Ok(());
        };
        let kind = match label {
            ICE if cells.len() >= 16 => "ice-cap",
            ICE => "snowfield",
            RELICT => "relict-icefield",
            SEA_ICE => "sea-ice",
            _ => "seasonal-sea-ice",
        };
        let id = domain.id(kind, peak);
        let regime = snow.regime;
        let outline = mesh.field_outline(
            domain,
            cells,
            &|j| regime.margin(&mesh.sites[j], label),
            Some(&|p, _| Ok(regime.margin(&(domain.sample)(p)?, label))),
        )?;
        if let Some(g) = outline {
            self.records.push(HydroFeature::new(
                id,
                if label >= SEA_ICE {
                    "oceans"
                } else {
                    "geology"
                },
                kind,
                g,
                id,
            ));
            if label <= RELICT {
                self.bind_aurora(mesh, cells, id);
            }
            if label == RELICT {
                self.relict(domain, mesh, snow, cells, id)?;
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
        mesh: &Mesh,
        snow: &Accumulation,
        cells: &[usize],
        id: Id,
    ) -> Result<(), String> {
        let head = *cells
            .iter()
            .max_by(|&&a, &&b| mesh.sites[a].height.total_cmp(&mesh.sites[b].height))
            .unwrap();
        let mut path = vec![mesh.points[head]];
        let mut cell = head;
        while let Some(j) = snow.downhill[cell] {
            if snow.labels[j] != RELICT {
                break;
            }
            path.push(mesh.points[j]);
            cell = j;
        }
        if path.len() > 1 {
            // The relict ice carved a trough as wide as the ice it once held.
            let span = (cells.len() as f64 * mesh.area()).sqrt();
            let scale = Chance::for_seed(0, "relict trough").about(&id.to_bytes());
            let width = span * scale.between([0., 0.], [0.04, 0.14]);
            self.forms(
                domain,
                IceBed {
                    id,
                    widths: (0..path.len())
                        .map(|k| width * (0.4 + 0.6 * k as f64 / (path.len() - 1) as f64))
                        .collect(),
                    path: mesh.unwrapped(domain, &path),
                    terminal: true,
                },
            )?;
        }
        Ok(())
    }
    /// The glaciers and troughs of one extent of ice: each stem from its source down its
    /// main line, drawn as a glacier where today's ice flows, and its landforms named.
    fn tongues(
        &mut self,
        domain: &Domain<'_>,
        mesh: &Mesh,
        ice: &IceFlow,
        extent: Extent,
        draw: Chance,
    ) -> Result<(), String> {
        let inherited_axes: Vec<_> = self
            .records
            .iter()
            .filter(|f| f.kind == "glacier")
            .map(|f| f.geometry.clone())
            .collect();
        let axes = domain.kernel.index(&inherited_axes)?;
        for nodes in ice.stems(mesh, extent) {
            let head = nodes[0];
            // A region leaves stems crossing its edge, or already drawn by its world.
            if domain.detail != Detail::World
                && (nodes.iter().any(|&v| mesh.edge(v))
                    || axes
                        .nearest_with_distance(Position::XY(mesh.points[head]))?
                        .is_some_and(|(_, d)| d < domain.spacing))
            {
                continue;
            }
            let kind = if extent == Extent::Today {
                "glacier"
            } else {
                "glacial-trough"
            };
            // Troughs widen with the ice they carry; each also has its own rock to cut.
            let grain = draw.between([head as f64, 0.], [0.6, 1.6]);
            let stem = Stem {
                id: domain.id(kind, head),
                path: mesh.unwrapped(
                    domain,
                    &nodes.iter().map(|&v| mesh.points[v]).collect::<Vec<_>>(),
                ),
                widths: nodes
                    .iter()
                    .map(|&v| (ice.gathered[v].sqrt() * 0.15 * grain).max(1.))
                    .collect(),
                nodes,
            };
            if extent == Extent::Today {
                self.glacier(domain, mesh, ice, &stem)?;
            }
            let terminal = ice.flow[*stem.nodes.last().unwrap()].is_none();
            self.forms(
                domain,
                IceBed {
                    id: stem.id,
                    path: stem.path,
                    widths: stem.widths,
                    terminal,
                },
            )?;
        }
        Ok(())
    }
    /// Today's glacier along a stem, and the meltwater it sheds at its terminus.
    fn glacier(
        &mut self,
        domain: &Domain<'_>,
        mesh: &Mesh,
        ice: &IceFlow,
        stem: &Stem,
    ) -> Result<(), String> {
        let Some(axis) = domain.clip(&trace(&smooth(&stem.path)))? else {
            return Ok(());
        };
        let widest = stem.widths.iter().copied().fold(1., f64::max);
        let end = *stem.nodes.last().unwrap();
        let mut f = HydroFeature::new(stem.id, "geology", "glacier", axis, stem.id);
        f.attributes.insert("widthM".into(), widest.into());
        f.attributes
            .insert("thicknessM".into(), (widest.sqrt() * 3.).into());
        if ice.flow[end].is_some() {
            let joins = domain.id("glacier", stem_head(end, &ice.main));
            f.attributes
                .insert("joins".into(), serde_json::json!(joins));
        } else {
            self.meltwater.push(Meltwater {
                cause: stem.id,
                point: mesh.points[end],
                volume_m3_year: ice.supply[end],
            });
        }
        self.records.push(f);
        Ok(())
    }
    /// The landforms an ice stem left: the cirque it rose in, the trough it flowed
    /// down, widening with the ice it gathered, and the moraine at its end. The ground
    /// itself is reshaped by the ice's work over the whole map (`reshape`); these name
    /// the forms on it.
    fn forms(&mut self, d: &Domain<'_>, bed: IceBed) -> Result<(), String> {
        let id = bed.id;
        let path = smooth(&bed.path);
        if path.len() < 2 || bed.widths.is_empty() {
            return Ok(());
        }
        let [head, end] = [bed.width_at(0.), bed.width_at(1.)];
        if let Some(cirque) = d
            .kernel
            .buffer(&point(path[0]), head * 0.7)?
            .map(|g| d.clip(&g))
            .transpose()?
            .flatten()
        {
            self.records.push(HydroFeature::new(
                Id::v5(id, b"cirque"),
                "geology",
                "cirque",
                cirque,
                id,
            ));
        }
        let mut outlines = vec![];
        let sections = SECTIONS.max(bed.widths.len() / 2);
        let per = (path.len() - 1).div_ceil(sections).max(1);
        for start in (0..path.len() - 1).step_by(per) {
            let stop = (start + per).min(path.len() - 1);
            let w = bed.width_at((start + stop) as f64 / 2. / (path.len() - 1) as f64);
            outlines.extend(d.kernel.buffer(&trace(&path[start..=stop]), w * 0.55)?);
        }
        if let Some(g) = d
            .kernel
            .union_all(&outlines)?
            .map(|g| d.clip(&g))
            .transpose()?
            .flatten()
        {
            self.records.push(HydroFeature::new(
                Id::v5(id, b"glacial-trough"),
                "geology",
                "glacial-trough",
                g,
                id,
            ));
        }
        if bed.terminal {
            self.moraine(d, id, &path, end)?;
        }
        Ok(())
    }
    fn moraine(
        &mut self,
        d: &Domain<'_>,
        id: Id,
        path: &[Point],
        width: f64,
    ) -> Result<(), String> {
        let a = path[path.len() - 2];
        let p = path[path.len() - 1];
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
                g,
                id,
            ));
        }
        Ok(())
    }
}
/// Corner-cut a station path twice so ice follows the valley, not the station grid.
fn smooth(path: &[Point]) -> Vec<Point> {
    let mut pts = path.to_vec();
    for _ in 0..2 {
        if pts.len() < 3 {
            break;
        }
        let mut next = vec![pts[0]];
        for w in pts.windows(2) {
            let [a, b] = [w[0], w[1]];
            next.push([0.75 * a[0] + 0.25 * b[0], 0.75 * a[1] + 0.25 * b[1]]);
            next.push([0.25 * a[0] + 0.75 * b[0], 0.25 * a[1] + 0.75 * b[1]]);
        }
        next.push(*pts.last().unwrap());
        pts = next;
    }
    pts
}
#[cfg(test)]
#[path = "ice_tests.rs"]
mod tests;
/// One stem of flowing ice: its stations from source to terminus or junction, its path
/// and the width of trough it cut at each station.
struct Stem {
    id: Id,
    nodes: Vec<usize>,
    path: Vec<Point>,
    widths: Vec<f64>,
}
/// Ice gathering and flowing downhill over the drainage stations under one regime.
struct IceFlow {
    present: Regime,
    labels: Vec<u8>,
    /// Ice reaching each station after what melted upstream, and all that ever reached
    /// it from its source and tributaries, melt or not.
    supply: Vec<f64>,
    gathered: Vec<f64>,
    /// The station each flows to while it carries enough ice to count as a stem.
    flow: Vec<Option<usize>>,
    donors: Vec<usize>,
    /// The donor carrying the most ice into each station continues its stem.
    main: Vec<Option<usize>>,
    order: Vec<usize>,
}
impl IceFlow {
    /// How `snow`'s ice flows down the stations, melting as today's climate, `present`,
    /// melts it.
    fn route(
        mesh: &Mesh,
        c: &IceControls,
        present: Regime,
        snow: Accumulation,
    ) -> Result<Self, String> {
        let Accumulation {
            regime,
            mut supply,
            downhill,
            labels,
        } = snow;
        let n = mesh.points.len();
        let heights = mesh.sites.iter().map(|s| s.height).collect::<Vec<_>>();
        let order = radix_order(&[NumericKey::Float(&heights)], Direction::Descending)?;
        let mut flow = vec![None; n];
        let mut donors = vec![0usize; n];
        let mut main = vec![None::<usize>; n];
        let mut gathered = supply.clone();
        let threshold = mesh.area() * (4. - 3.5 * c.density);
        for &i in &order {
            let Some(j) = downhill[i].filter(|&j| mesh.sites[j].coast >= 0.) else {
                continue;
            };
            let carried = (supply[i] - regime.ablation(mesh, j, c)).max(0.);
            if carried <= 0. {
                continue;
            }
            supply[j] += carried;
            gathered[j] += gathered[i];
            if supply[i] > threshold {
                flow[i] = Some(j);
                donors[j] += 1;
                if main[j].is_none_or(|m| supply[m] < supply[i]) {
                    main[j] = Some(i);
                }
            }
        }
        Ok(Self {
            present,
            labels,
            supply,
            gathered,
            flow,
            donors,
            main,
            order,
        })
    }
    /// Each stem rising where no flowing ice enters. A relict stem that still ends under
    /// today's ice is today's glacier, not a relict trough.
    fn stems(&self, mesh: &Mesh, extent: Extent) -> Vec<Vec<usize>> {
        self.order
            .iter()
            .filter(|&&head| self.flow[head].is_some() && self.donors[head] == 0)
            .map(|&head| stem_nodes(head, &self.flow, &self.main))
            .filter(|nodes| {
                let end = *nodes.last().unwrap();
                extent == Extent::Today
                    || (self.labels[nodes[0]] == ICE && self.present.label(&mesh.sites[end]) != ICE)
            })
            .collect()
    }
}
/// A stem from its source down its main line, ending at its terminus or at the station
/// where it joins a larger stem.
fn stem_nodes(head: usize, flow: &[Option<usize>], main: &[Option<usize>]) -> Vec<usize> {
    let mut nodes = vec![head];
    let mut i = head;
    while let Some(j) = flow[i] {
        nodes.push(j);
        if main[j] != Some(i) {
            break;
        }
        i = j;
    }
    nodes
}
/// The source of the stem a station lies on.
fn stem_head(mut i: usize, main: &[Option<usize>]) -> usize {
    while let Some(up) = main[i] {
        i = up;
    }
    i
}
