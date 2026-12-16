//! The ledger of what ice or water did on the drainage stations, and the routing that
//! carries what they wore away to where it is laid down. Material is conserved: every
//! cubic metre worn from one station is laid on another or leaves the land.
use super::mesh::Mesh;
use super::*;

/// Per-station account of the work done on the ground.
pub(super) struct Ledger {
    /// Metres worn away (positive) at each station.
    pub worn: Vec<f64>,
    /// Metres the ground was pressed down by load, without any material leaving.
    pub pressed: Vec<f64>,
    /// Metres laid down at each station and the kind that dominates there.
    pub laid: Vec<f64>,
    pub deposit: Vec<Option<Deposit>>,
    /// Metres of relief left below station spacing, and its kind.
    pub relief: Vec<f64>,
    pub texture: Vec<Texture>,
    /// Cubic metres that left the land at the coast or the edge of the map.
    pub exported: f64,
    /// Cubic metres the flow carried off the land at each station it left from.
    pub left: Vec<f64>,
}
impl Ledger {
    pub fn new(n: usize) -> Self {
        Self {
            worn: vec![0.; n],
            pressed: vec![0.; n],
            laid: vec![0.; n],
            deposit: vec![None; n],
            relief: vec![0.; n],
            texture: vec![Texture::None; n],
            exported: 0.,
            left: vec![0.; n],
        }
    }
    /// Lay `metres` of `kind` at a station; the thicker deposit names the ground.
    pub fn lay(&mut self, i: usize, metres: f64, kind: Deposit) {
        if metres <= 0. {
            return;
        }
        if self.deposit[i].is_none() || metres > 0.5 * self.laid[i] {
            self.deposit[i] = Some(kind);
        }
        self.laid[i] += metres;
    }
    /// Leave relief of `kind` below station spacing, the stronger work naming it.
    pub fn texture(&mut self, i: usize, metres: f64, kind: Texture) {
        if metres > self.relief[i] {
            self.relief[i] = metres;
            self.texture[i] = kind;
        }
    }
    /// The landforms the work left on ground that is still land, outlined where each
    /// deposit lies thick enough or each texture is strong enough to name: alluvial
    /// plains and fans, filled basin flats, till and outwash plains, karst, scoured
    /// lowlands and drumlin fields. Their edges stop at the coast.
    pub fn landforms(
        &self,
        d: &Domain<'_>,
        m: &Mesh,
        cause: Id,
    ) -> Result<Vec<HydroFeature>, String> {
        let mut sea = atlas_hpc::BitSet::new(m.points.len());
        for cells in self.drowned_groups(m) {
            for i in cells {
                sea.add(i);
            }
        }
        let ashore = |p: Point, value: f64| -> Result<f64, String> {
            Ok(if d.coast(p)? < 0. {
                -value.abs().max(1.)
            } else {
                value
            })
        };
        let laid = [
            (Deposit::Alluvium, "alluvial-plain", 3.),
            (Deposit::Fan, "alluvial-fan", 5.),
            (Deposit::LakeBed, "lake-flat", 3.),
            (Deposit::Till, "till-plain", 5.),
            (Deposit::Outwash, "outwash-plain", 3.),
        ];
        let left = [
            (Texture::Karst, "karst", 15.),
            (Texture::Scour, "scoured-lowland", 15.),
            (Texture::Drumlins, "drumlin-field", 8.),
        ];
        let mut fields: Vec<(&str, Vec<f64>)> = vec![];
        for (kind, name, least) in laid {
            let values = (0..m.points.len())
                .map(|i| {
                    if self.deposit[i] == Some(kind) && !sea.has(i) {
                        self.laid[i] - least
                    } else {
                        -least
                    }
                })
                .collect();
            fields.push((name, values));
        }
        for (kind, name, least) in left {
            let values = (0..m.points.len())
                .map(|i| {
                    if self.texture[i] == kind && !sea.has(i) {
                        self.relief[i] - least
                    } else {
                        -least
                    }
                })
                .collect();
            fields.push((name, values));
        }
        let mut out = vec![];
        for (name, values) in fields {
            let labels: Vec<u8> = values.iter().map(|&v| u8::from(v > 0.)).collect();
            for (_, cells) in m.groups(&labels) {
                if cells.len() < 2 {
                    continue;
                }
                if let Some(g) = m.field_outline(d, &cells, &|j| values[j], Some(&ashore))? {
                    let id = Id::v5(cause, format!("{name} {}", cells[0]).as_bytes());
                    out.push(HydroFeature::new(id, "geology", name, g, cause));
                }
            }
        }
        Ok(out)
    }
    /// Ground the work left below sea level where it opens onto the sea: fjords where ice
    /// wore its troughs below the coast, seas where its weight pressed the land down.
    /// Hollows below sea level shut off from it stay dry land.
    pub fn drowned(
        &self,
        d: &Domain<'_>,
        m: &Mesh,
        cause: Id,
    ) -> Result<Vec<HydroFeature>, String> {
        let depth = self.depth(m);
        let mut out = vec![];
        for cells in self.drowned_groups(m) {
            if let Some(g) = m.field_outline(d, &cells, &|j| depth[j], None)? {
                let id = Id::v5(cause, format!("drowned {}", cells[0]).as_bytes());
                out.push(HydroFeature::new(id, "geology", "drowned-ground", g, cause));
            }
        }
        Ok(out)
    }
    /// Metres below sea level the work left each land station, less a margin of two;
    /// negative above it and off the land.
    fn depth(&self, m: &Mesh) -> Vec<f64> {
        (0..m.points.len())
            .map(|i| {
                if !m.active.has(i) || m.sites[i].coast < 0. {
                    return -1.;
                }
                -(m.sites[i].height + self.laid[i] - self.worn[i] - self.pressed[i]) - 2.
            })
            .collect()
    }
    /// The groups of land stations the work left below sea level that open onto the sea.
    fn drowned_groups(&self, m: &Mesh) -> Vec<Vec<usize>> {
        let labels: Vec<u8> = self.depth(m).iter().map(|&v| u8::from(v > 0.)).collect();
        m.groups(&labels)
            .into_iter()
            .map(|(_, cells)| cells)
            .filter(|cells| {
                cells
                    .iter()
                    .any(|&i| m.neighbors(i).any(|j| m.sites[j].coast < 0.))
            })
            .collect()
    }
    /// The field of this work, leaving untouched the ground the map protects and the
    /// ground `shaping` protects or confines it from.
    pub fn into_reshaping(
        self,
        d: &Domain<'_>,
        m: &Mesh,
        seed: u64,
        shaping: &Shaping,
    ) -> Reshaping {
        let mut r = Reshaping::empty(d.bounds, m.nx, m.ny, d.wrap.filter(|_| m.wrap), seed);
        r.protected = d
            .protected
            .iter()
            .chain(&shaping.protected)
            .cloned()
            .collect();
        r.footprint = shaping.footprint.clone();
        for i in 0..m.points.len() {
            r.moved[i] = (self.laid[i] - self.worn[i] - self.pressed[i]) as f32;
            r.laid[i] = self.laid[i] as f32;
            r.deposit[i] = self.deposit[i];
            r.relief[i] = self.relief[i] as f32;
            r.texture[i] = self.texture[i];
        }
        r
    }
}
/// What carries material from one station to the next, and where it must drop it.
pub(super) struct Carrier<'a> {
    /// Stations in the order material reaches them: every station before the one it
    /// passes its load to.
    pub order: &'a [usize],
    pub toward: &'a dyn Fn(usize) -> Option<usize>,
    /// Cubic metres the flow at a station can carry on.
    pub capacity: &'a dyn Fn(usize) -> f64,
    /// Metres a station can take before it is built up as high as it can stand.
    pub room: &'a dyn Fn(usize) -> f64,
    /// What a station's deposit is.
    pub kind: &'a dyn Fn(usize) -> Deposit,
}
impl Carrier<'_> {
    /// Carry `metres` of material from each station down the flow, laying the excess
    /// over what the flow can carry, and everything at a station it cannot pass on from.
    /// What reaches an outlet leaves the land.
    pub fn route(&self, m: &Mesh, metres: &[f64], ledger: &mut Ledger) {
        let area = m.area();
        let mut load = vec![0.; m.points.len()];
        for &i in self.order {
            load[i] += metres[i] * area;
            let carry = (self.capacity)(i).max(0.);
            let next = (self.toward)(i);
            let excess = if next.is_some() {
                (load[i] - carry).max(0.)
            } else {
                load[i]
            };
            let metres = (excess / area).min((self.room)(i).max(0.));
            ledger.lay(i, metres, (self.kind)(i));
            let passed = load[i] - metres * area;
            match next {
                Some(j) => load[j] += passed,
                None => {
                    ledger.exported += passed;
                    ledger.left[i] += passed;
                }
            }
        }
    }
}
/// A Gaussian spread of station values over `stations` of spacing, renormalised at the
/// edge of the ground: the broad response of the crust to a load.
pub(super) fn spread(m: &Mesh, values: &[f64], stations: f64) -> Vec<f64> {
    let reach = (3. * stations).ceil() as isize;
    let weights: Vec<f64> = (-reach..=reach)
        .map(|k| (-0.5 * (k as f64 / stations).powi(2)).exp())
        .collect();
    let pass = |values: &[f64], horizontal: bool| -> Vec<f64> {
        (0..values.len())
            .map(|i| {
                let (x, y) = ((i % m.nx) as isize, (i / m.nx) as isize);
                let mut sum = 0.;
                let mut weight = 0.;
                for (k, w) in (-reach..=reach).zip(&weights) {
                    let (mut nx, ny) = if horizontal { (x + k, y) } else { (x, y + k) };
                    if m.wrap {
                        nx = nx.rem_euclid(m.nx as isize);
                    }
                    if nx < 0 || ny < 0 || nx >= m.nx as isize || ny >= m.ny as isize {
                        continue;
                    }
                    let j = ny as usize * m.nx + nx as usize;
                    if m.active.has(j) {
                        sum += values[j] * w;
                        weight += w;
                    }
                }
                if weight > 0. {
                    sum / weight
                } else {
                    0.
                }
            })
            .collect()
    };
    pass(&pass(values, true), false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_publication::identity::Lineage;
    use atlas_spatial::geometry::NativeGeos;

    /// Material carried down a slope is laid where the flow slackens or ends, or leaves
    /// at the outlet: none is made or lost on the way.
    #[test]
    fn carried_material_is_laid_or_leaves_never_lost() {
        let k = NativeGeos::new(0.01).unwrap();
        let bounds = Bounds(0., 0., 100_000., 50_000.);
        let d = Domain {
            kernel: &k,
            bounds,
            outline: atlas_map::regions::rectangle(bounds),
            spacing: 10_000.,
            adaptive: 1,
            scale: crate::scale::ScaleContext::from_lengths(bounds, 10_000., 1, false, false),
            lineage: Lineage::of_world(3),
            detail: Detail::World,
            wrap: None,
            protected: vec![],
            coast_distance: None,
            bed_height: None,
            fine_height: None,
            presences: Default::default(),
            sample: Box::new(|[x, _]| {
                Ok(Site {
                    height: 1000. - x * 0.009,
                    coast: 1e6,
                    inland_sea: false,
                    permeability: 0.5,
                    hardness: 0.5,
                    crater: false,
                    climate: Default::default(),
                    ..Site::default()
                })
            }),
        };
        let m = Mesh::sample(&d, 1).unwrap();
        let n = m.points.len();
        // Flow runs east along each row; the eastmost column is the outlet.
        let toward = |i: usize| (i % m.nx + 1 < m.nx).then_some(i + 1);
        let order: Vec<usize> = (0..m.nx)
            .flat_map(|x| (0..m.ny).map(move |y| y * m.nx + x))
            .collect();
        // The slope slackens half way: the flow carries less beyond it.
        let capacity = |i: usize| {
            if i % m.nx < m.nx / 2 {
                m.area() * 1e6
            } else {
                m.area() * 5.
            }
        };
        let mut ledger = Ledger::new(n);
        let worn: Vec<f64> = (0..n)
            .map(|i| if i % m.nx < 3 { 200. } else { 0. })
            .collect();
        ledger.worn.clone_from(&worn);
        Carrier {
            order: &order,
            toward: &toward,
            capacity: &capacity,
            room: &|_| 20.,
            kind: &|_| Deposit::Alluvium,
        }
        .route(&m, &worn, &mut ledger);
        let taken: f64 = worn.iter().sum::<f64>() * m.area();
        let laid: f64 = ledger.laid.iter().sum::<f64>() * m.area();
        assert!(laid > 0.);
        assert!(ledger.exported > 0.);
        assert!(((laid + ledger.exported) - taken).abs() < 1e-6 * taken);
        // More is laid where the flow slackens than where it runs fast.
        let laid_in = |range: std::ops::Range<usize>| -> f64 {
            (0..n)
                .filter(|i| range.contains(&(i % m.nx)))
                .map(|i| ledger.laid[i])
                .sum()
        };
        assert!(laid_in(m.nx / 2..m.nx) > laid_in(0..m.nx / 2));
    }

    /// A landform lies on land: its edge stops at the coast, and ground the work wore
    /// below sea level against the coast is drowned rather than named a plain.
    #[test]
    fn landforms_stop_at_the_coast_and_leave_drowned_ground_to_the_sea() {
        use atlas_map::spatial::SpatialKernel;
        let k = NativeGeos::new(0.01).unwrap();
        let bounds = Bounds(0., 0., 200_000., 100_000.);
        // Sea west of 50 km, flat land at 100 m east of it.
        let shore = 50_000.;
        let d = Domain {
            kernel: &k,
            bounds,
            outline: atlas_map::regions::rectangle(bounds),
            spacing: 10_000.,
            adaptive: 1,
            scale: crate::scale::ScaleContext::from_lengths(bounds, 10_000., 1, false, false),
            lineage: Lineage::of_world(3),
            detail: Detail::World,
            wrap: None,
            protected: vec![],
            coast_distance: None,
            bed_height: None,
            fine_height: None,
            presences: Default::default(),
            sample: Box::new(move |[x, _]| {
                Ok(Site {
                    height: if x < shore { -100. } else { 100. },
                    coast: x - shore,
                    inland_sea: false,
                    permeability: 0.5,
                    hardness: 0.5,
                    crater: false,
                    climate: Default::default(),
                    ..Site::default()
                })
            }),
        };
        let m = Mesh::sample(&d, 1).unwrap();
        let mut ledger = Ledger::new(m.points.len());
        // Along the southern half of the coast a strip is worn far below sea level; plains
        // are laid on all the land, reaching the coast directly in the north.
        let worn_below = |[x, y]: Point| y < 50_000. && x >= shore && x < shore + 30_000.;
        for i in 0..m.points.len() {
            if m.sites[i].coast < 0. {
                continue;
            }
            if worn_below(m.points[i]) {
                ledger.worn[i] = 600.;
            }
            // Thick, so an edge interpolated between stations would run far out to sea.
            ledger.lay(i, 200., Deposit::Alluvium);
        }
        let cause = d.id("test work", 0);
        let forms = ledger.landforms(&d, &m, cause).unwrap();
        let plains: Vec<_> = forms
            .iter()
            .filter(|f| f.kind == "alluvial-plain")
            .collect();
        assert!(!plains.is_empty(), "the land inland is a plain");
        let drowned = ledger.drowned(&d, &m, cause).unwrap();
        assert!(!drowned.is_empty(), "the worn strip is drowned");
        // Nothing of the plain lies at sea or on the drowned strip, beyond a sliver under
        // two kilometres wide where its edge is drawn between samples; stations lie ten
        // kilometres apart.
        let sea = atlas_map::regions::rectangle(Bounds(0., 0., shore, 100_000.));
        let strip = atlas_map::regions::rectangle(Bounds(shore, 0., shore + 20_000., 40_000.));
        for (name, area, length) in [("sea", &sea, 100_000.), ("drowned strip", &strip, 40_000.)] {
            let over: f64 = plains
                .iter()
                .filter_map(|plain| {
                    k.overlay(
                        &plain.geometry,
                        area,
                        atlas_map::spatial::Overlay::Intersection,
                    )
                    .unwrap()
                })
                .map(|g| k.area(&g).unwrap())
                .sum();
            assert!(
                over < length * 2_000.,
                "{:.0} km² of plain lies on the {name}",
                over / 1e6
            );
        }
    }
}
