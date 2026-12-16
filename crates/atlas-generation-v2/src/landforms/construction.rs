use super::crater_form::{CraterForm, CraterGround, CRATER_FORMS};
use super::edifice_form::{oval, EdificeForm};
use super::mountain_form::{MountainBelt, MountainForm, MountainGround, MOUNTAIN_FORMS};
use super::rim_form::{Platform as RimPlatform, RimForm, RimGround, RIM_FORMS};
use super::rims::corridor_ring;
use super::*;
use crate::{
    continents::polygons,
    spatial::{smooth, trace_paths, xy},
    structure::{BeltKind, Corridor, TectonicBelt},
};
use atlas_map::{
    regions::polygon,
    spatial::{Overlay, SpatialKernel},
};

/// What feeds a vent, which sets how long ago it last erupted: the evidence its cone keeps
/// of the past, fresh or worn.
enum Setting {
    /// Over a slab still sinking or a structure still moving.
    Live,
    /// Where the structure that fed it has stopped.
    Spent,
    /// On a hot spot's track, this share of the way from its head.
    Track { along: f64 },
}
const LIVE_ERUPTION_DECADES: [f64; 2] = [1., 6.];
const SPENT_ERUPTION_DECADES: [f64; 2] = [4.3, 7.3];
const TRACK_SPAN_YEARS: f64 = 3.0e7;
impl Setting {
    fn last_eruption(&self, roll: Chance) -> f64 {
        let decades = |range: [f64; 2]| 10f64.powf(roll.between([7., 1.], range));
        match *self {
            Self::Live => decades(LIVE_ERUPTION_DECADES),
            Self::Spent => decades(SPENT_ERUPTION_DECADES),
            Self::Track { along } => {
                decades(LIVE_ERUPTION_DECADES)
                    + TRACK_SPAN_YEARS * along * roll.between([7., 2.], [0.8, 1.2])
            }
        }
    }
}
/// A vent's state by the years since it last erupted: active within the present warm
/// age, dormant within the last glacial cycle, extinct before it.
pub fn volcanic_state(last_eruption_years: f64) -> &'static str {
    if last_eruption_years < POSTGLACIAL_YEARS {
        "active"
    } else if last_eruption_years < GLACIAL_CYCLE_YEARS {
        "dormant"
    } else {
        "extinct"
    }
}
const POSTGLACIAL_YEARS: f64 = 11_700.;
const GLACIAL_CYCLE_YEARS: f64 = 100_000.;
const WEAR_DECADES: [f64; 2] = [4., 7.];
/// How far a cone has worn since its last eruption, from nought (fresh) to one.
pub(super) fn wear(last_eruption_years: f64) -> f64 {
    let [fresh, worn] = WEAR_DECADES;
    ((last_eruption_years.max(1.).log10() - fresh) / (worn - fresh)).clamp(0., 1.)
}

fn default_branching() -> u8 {
    3
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Framework {
    Crests {
        stations: std::collections::BTreeMap<Id, [f64; 2]>,
    },
    Orogen {
        outline: Geometry,
        bounds: Bounds,
        form: MountainForm,
        coarsest_m: f64,
        tilt: f64,
        #[serde(default = "default_branching")]
        branching: u8,
        #[serde(default)]
        stations: std::collections::BTreeMap<Id, [f64; 2]>,
    },
    Platform {
        outline: Geometry,
        bounds: Bounds,
        shoulder: f64,
        tilt: f64,
        steps: f64,
        #[serde(default)]
        fill_metres: f64,
        /// The form the outline's edge is shaped by, where it has one.
        #[serde(default)]
        rim: Option<Rim>,
    },
    Impact {
        #[serde(default)]
        outline: Option<Geometry>,
        #[serde(default)]
        bounds: Option<Bounds>,
        #[serde(default)]
        crater_form: Option<CraterForm>,
        #[serde(default)]
        coarsest_m: f64,
        fill: f64,
        complex: bool,
        preservation: f64,
    },
    Edifice {
        #[serde(default)]
        outline: Option<Geometry>,
        #[serde(default)]
        bounds: Option<Bounds>,
        #[serde(default)]
        form: Option<EdificeForm>,
        #[serde(default)]
        coarsest_m: f64,
        summit: f64,
        apron_bearing: f64,
        /// Years since the vent last erupted.
        last_eruption_years: f64,
    },
    Axis {
        system: Id,
        polarity: f64,
    },
    Sculpted {
        polarity: f64,
        wall: f64,
        flat: f64,
        steps: u8,
        tilt: f64,
        #[serde(default)]
        stations: std::collections::BTreeMap<Id, [f64; 2]>,
    },
}

/// A platform's rim: its form, and the longest length its outline is shaped at. Above
/// that length the outline is the platform's ground; below it, the rim form's.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rim {
    pub form: RimForm,
    pub coarsest_m: f64,
}

/// Build a landform's framework, a platform following its province's whole block.
pub(super) fn framework(
    k: &dyn SpatialKernel,
    f: &mut Form,
    p: &Province,
    key: u64,
    branching: u8,
) -> Result<(), String> {
    framework_on(k, f, p, key, &p.geometry, p.length, branching)
}

/// Build a companion's framework: a rift's basin or a suture's plateau stands on its own
/// footprint at its corridor's node, not on the block its province's primary fills.
pub(super) fn companion_framework(
    k: &dyn SpatialKernel,
    f: &mut Form,
    p: &Province,
    key: u64,
    branching: u8,
) -> Result<(), String> {
    let own = f.geometry();
    let length = f.length;
    framework_on(k, f, p, key, &own, length, branching)
}

fn close_ring(points: Vec<Point>) -> Geometry {
    let mut ring: Vec<Position> = points.into_iter().map(Position::XY).collect();
    if let Some(&first) = ring.first() {
        ring.push(first);
    }
    Geometry::Polygon {
        coordinates: vec![ring],
    }
}

/// The framework of a landform whose platform follows `block`, a footprint `length` long.
#[expect(
    clippy::too_many_arguments,
    reason = "Macro framework construction reads kernel, form, host province, seed key, block geometry, characteristic length, and branching control"
)]
fn framework_on(
    k: &dyn SpatialKernel,
    f: &mut Form,
    p: &Province,
    key: u64,
    block: &Geometry,
    length: f64,
    branching: u8,
) -> Result<(), String> {
    let roll = Chance::for_seed(key, "formation profile").about(&f.id.to_bytes());
    match f.kind {
        Shape::Range
        | Shape::Hill
        | Shape::FoldBelt
        | Shape::FaultBlocks
        | Shape::StructuralDome => {
            let (comp, ext): (f64, f64) = match p.corridors.edges.first().map(|e| e.attribute) {
                Some(Corridor::Margin) => (0.95, 0.05),
                Some(Corridor::Suture) => (0.88, 0.08),
                Some(Corridor::Fault) => (0.30, 0.78),
                Some(Corridor::Rift) => (0.05, 0.92),
                None => (0.35, 0.25),
            };
            let bedding: f64 = match p.crust {
                Crust::Sedimentary => 0.82,
                Crust::Metamorphic => 0.32,
                _ => 0.18,
            };
            let ground = MountainGround {
                belt: MountainBelt::TerrestrialRange,
                relief_m: f.height,
                compression: if f.kind == Shape::FoldBelt {
                    comp.max(0.75)
                } else {
                    comp
                },
                extension: if f.kind == Shape::FaultBlocks {
                    ext.max(0.82)
                } else {
                    ext
                },
                bedding: if f.kind == Shape::FoldBelt {
                    bedding.max(0.75)
                } else {
                    bedding
                },
                cold_c: None,
            };
            let mf = Chance::for_seed(key, "landform.mountain.form")
                .about(&f.id.to_bytes())
                .item(&MOUNTAIN_FORMS, [0., 0.], &ground)
                .map_or(
                    match f.kind {
                        Shape::FoldBelt => MountainForm::FoldThrustBelt,
                        Shape::FaultBlocks => MountainForm::FaultBlockFront,
                        Shape::StructuralDome => MountainForm::WornMassif,
                        _ => MountainForm::CordilleranDissected,
                    },
                    |item| item.entry.key,
                );
            let tilt = if f.kind == Shape::FaultBlocks {
                roll.signed([3., 0.]).signum() * (0.48 + 0.34 * f.asymmetry)
            } else {
                roll.signed([3., 0.]).signum() * 0.16 * f.asymmetry
            };
            let spine_pts: Vec<Point> = trace_paths(&f.ridges.geometry())
                .into_iter()
                .max_by_key(|path| path.len())
                .map(|path| path.into_iter().map(xy).collect())
                .unwrap_or_default();
            let stations = if !f.pinned {
                let style = super::synthesizer::MountainStyle::from_orogen(
                    f.kind,
                    mf,
                    tilt,
                    f.asymmetry,
                    branching,
                    0.65,
                );
                let (draped_graph, draped_stations) =
                    super::synthesizer::build_draped_orogen_graph(
                        f.id,
                        key,
                        super::synthesizer::OrogenDims {
                            center: f.center,
                            bearing: f.bearing,
                            half_len: f.length.max(f.width),
                            half_wid: f.width,
                            height_m: f.height,
                        },
                        &spine_pts,
                        style,
                        |_| Ok(true),
                    )?;
                f.ridges = draped_graph;
                draped_stations
            } else {
                let field = roll.noise((f.length * 0.43).max(80.), 3);
                let value = |id: Id| {
                    let pt = f.ridges.nodes[&id];
                    let saddle = if f.ridges.incident(id).count() > 2 {
                        0.22
                    } else {
                        0.
                    };
                    (0.92 + 0.44 * field.signed(pt) - saddle).max(0.26)
                };
                f.ridges
                    .edges
                    .iter()
                    .map(|e| {
                        (
                            e.id,
                            [value(e.from) * e.attribute, value(e.to) * e.attribute],
                        )
                    })
                    .collect()
            };
            let step_m = (f.width * 0.08).max(200.);
            let base_ring = if f.kind == Shape::StructuralDome || spine_pts.len() < 2 {
                oval(f.center, (f.length, f.width), f.bearing, step_m)
            } else {
                corridor_ring(k, &spine_pts, f.width, step_m)?
                    .unwrap_or_else(|| oval(f.center, (f.length, f.width), f.bearing, step_m))
            };
            let outline = close_ring(base_ring);
            let bounds = k.bounds(&outline)?;
            f.framework = Some(Framework::Orogen {
                outline,
                bounds,
                form: mf,
                coarsest_m: f.width * 0.85,
                tilt,
                branching,
                stations,
            });
        }
        Shape::Escarpment | Shape::Cuesta | Shape::Mesa | Shape::Inselberg | Shape::Outcrop => {
            let step_m = (f.width * 0.08).max(50.);
            let spine_pts: Vec<Point> = trace_paths(&f.ridges.geometry())
                .into_iter()
                .max_by_key(|path| path.len())
                .map(|path| path.into_iter().map(xy).collect())
                .unwrap_or_default();
            let base_ring = if f.kind.linear() && spine_pts.len() >= 2 {
                corridor_ring(k, &spine_pts, f.width, step_m)?
                    .unwrap_or_else(|| oval(f.center, (f.length, f.width), f.bearing, step_m))
            } else {
                oval(f.center, (f.length, f.width), f.bearing, step_m)
            };
            let outline = close_ring(base_ring);
            let bounds = k.bounds(&outline)?;
            let ground = RimGround {
                platform: if p.crust == Crust::Volcanic {
                    RimPlatform::LavaPlateau
                } else {
                    RimPlatform::Plateau
                },
                relief_m: f.height,
            };
            let rim_form = Chance::for_seed(key, "landform.rim.form")
                .about(&f.id.to_bytes())
                .item(&RIM_FORMS, [0., 0.], &ground)
                .map_or(RimForm::MesaAndButte, |item| item.entry.key);
            let coarsest_m = f.width * 0.85;
            f.framework = Some(Framework::Platform {
                outline,
                bounds,
                shoulder: (f.width * 0.45).max(8.),
                tilt: if f.kind.linear() { 0.72 } else { 0.06 },
                steps: if p.crust == Crust::Sedimentary {
                    3.
                } else {
                    1.
                },
                fill_metres: 0.,
                rim: Some(Rim {
                    form: rim_form,
                    coarsest_m,
                }),
            });
        }
        Shape::Basin | Shape::Plateau | Shape::LavaPlateau => {
            let inset = (length * 0.10).min(f.width * 0.45);
            let interior = k.buffer(block, -inset)?.and_then(polygon);
            let Some(interior) = interior else {
                return Ok(());
            };
            let mut largest = None;
            for rings in polygons(&interior)? {
                let g = Geometry::Polygon {
                    coordinates: rings.clone(),
                };
                let area = k.area(&g)?;
                if largest.as_ref().is_none_or(|(v, _)| area > *v) {
                    largest = Some((area, g));
                }
            }
            if let Some((area, core)) = largest {
                let ground = RimGround {
                    platform: match f.kind {
                        Shape::Basin => RimPlatform::Basin,
                        Shape::LavaPlateau => RimPlatform::LavaPlateau,
                        _ => RimPlatform::Plateau,
                    },
                    relief_m: f.height,
                };
                let rim = Chance::for_seed(key, "landform.rim.form")
                    .about(&f.id.to_bytes())
                    .item(&RIM_FORMS, [0., 0.], &ground)
                    .map(|item| Rim {
                        form: item.entry.key,
                        coarsest_m: inset * 0.8,
                    });
                let Some(expanded) = k.buffer(&core, inset * 0.8)? else {
                    return Ok(());
                };
                let Some(outline) = k
                    .overlay(block, &expanded, Overlay::Intersection)?
                    .and_then(polygon)
                else {
                    return Ok(());
                };
                let bounds = k.bounds(&outline)?;
                f.center = xy(k.interior_position(&outline)?);
                f.framework = Some(Framework::Platform {
                    outline,
                    bounds,
                    shoulder: area.sqrt() * roll.between([0., 0.], [0.055, 0.14]),
                    tilt: roll.signed([1., 0.]) * (0.04 + 0.08 * f.asymmetry),
                    fill_metres: roll.between([5., 1.], [42., 175.]),
                    steps: if f.kind == Shape::LavaPlateau {
                        1.0
                    } else if p.crust == Crust::Sedimentary {
                        3.5 + roll.one_of([6., 0.], 2) as f64
                    } else if p.crust == Crust::Volcanic {
                        1.0
                    } else {
                        2.5
                    },
                    rim,
                });
            }
        }
        Shape::Crater => {
            let complex = f.width > 4_500. && p.crust != Crust::ShelfSediment;
            let preservation = roll.between([1., 0.], [0.45, 1.]);
            let ground = CraterGround {
                diameter_m: 2. * f.width,
                preservation,
                marine: p.crust.properties().marine,
            };
            let cf = Chance::for_seed(key, "landform.crater.form")
                .about(&f.id.to_bytes())
                .item(&CRATER_FORMS, [0., 0.], &ground)
                .map(|i| i.entry.key);
            let ring = oval(
                f.center,
                (f.length, f.width),
                f.bearing,
                (f.width * 0.08).max(20.),
            );
            let outline = close_ring(ring);
            let bounds = k.bounds(&outline)?;
            f.framework = Some(Framework::Impact {
                outline: Some(outline),
                bounds: Some(bounds),
                crater_form: cf,
                coarsest_m: f.width,
                fill: roll.between([0., 0.], [0.06, 0.81]),
                complex,
                preservation,
            });
        }
        Shape::Caldera | Shape::Volcano | Shape::ShieldVolcano | Shape::Seamount => {
            let setting = if p.corridors.edges.is_empty() {
                Setting::Spent
            } else {
                Setting::Live
            };
            f.framework = Some(Framework::Edifice {
                outline: None,
                bounds: None,
                form: None,
                coarsest_m: f.width.min(f.length),
                summit: roll.between([0., 0.], [0.12, 0.33]),
                apron_bearing: p.bearing + roll.signed([1., 0.]) * 0.65,
                last_eruption_years: setting.last_eruption(roll),
            });
        }
        _ => (),
    }
    Ok(())
}

impl Form {
    /// A vent that last erupted before the last glacial cycle.
    pub fn extinct(&self) -> bool {
        matches!(
            self.framework,
            Some(Framework::Edifice { last_eruption_years, .. })
                if volcanic_state(last_eruption_years) == "extinct"
        )
    }

    pub(super) fn ocean_section(&self, p: Point, index: &LineIndex, fidelity: f64) -> f64 {
        let Some((_, distance, t)) = index.section(p) else {
            return 0.;
        };
        let polarity = match self.framework {
            Some(Framework::Axis { polarity, .. }) => polarity,
            _ => 1.,
        };
        let x = distance * polarity / self.width.max(1.);
        if x.abs() >= 1. {
            return 0.;
        }
        let envelope = smooth(1. - x.abs());
        let key = self.id.0 as u64;
        let blocks = sampled_band(key ^ 0x51a7, p, (self.width * 0.22).max(20.), fidelity);
        let fine = sampled_band(key ^ 0x9b31, p, (self.width * 0.08).max(10.), fidelity);
        match self.kind {
            Shape::SpreadingRidge => {
                let rift = smooth((0.18 - x.abs()) / 0.18);
                envelope * (0.82 + 0.22 * blocks + 0.10 * fine - 0.34 * rift)
            }
            Shape::Trench => {
                let rise = 0.20 * smooth(1. - ((x - 0.58) / 0.28).abs());
                let foredeep =
                    smooth(1. - ((x + 0.14) / 0.46).abs()) * (0.88 + 0.18 * blocks.abs());
                envelope * (rise - foredeep)
            }
            Shape::Transform => -envelope * (0.62 + 0.12 * t + 0.14 * blocks),
            Shape::RiftFloor => {
                let shoulders = smooth(1. - ((x.abs() - 0.66) / 0.26).abs());
                envelope * (-0.62 + 0.82 * shoulders + 0.14 * blocks)
            }
            _ => 0.,
        }
    }
}

fn constituent(b: &TectonicBelt, i: usize, kind: Shape, p: Point, width: f64, height: f64) -> Form {
    let id = Id::v5(b.id, &(i as u64).to_be_bytes());
    Form {
        id,
        center: p,
        kind,
        width,
        length: width,
        bearing: 0.,
        height,
        ridges: Graph::default(),
        asymmetry: 0.26,
        pinned: false,
        framework: Some(Framework::Axis {
            system: b.system,
            polarity: 1.,
        }),
    }
}

fn belt_forms(b: &TectonicBelt, seed: u64, c: FormControls) -> Result<Vec<Form>, String> {
    let width = b.width * (0.58 + c.width * 1.3);
    if matches!(b.kind, BeltKind::OceanicTrack | BeltKind::VolcanicArc) {
        return Ok(edifice_belt_forms(b, seed, c, width));
    }
    // Submarine spreading ridges and subduction trenches are owned by `Orogens`
    // (`FamilyKey::Orogens`), which clips them strictly to ocean water and shapes them
    // across scales with `MOUNTAIN_FORMS`.
    if matches!(b.kind, BeltKind::SpreadingRidge | BeltKind::Trench) {
        return Ok(vec![]);
    }
    let (kind, factor) = match b.kind {
        BeltKind::Transform => (Shape::Transform, 0.35),
        _ => (Shape::RiftFloor, 0.6),
    };
    let mut f = constituent(
        b,
        0,
        kind,
        b.axis[b.axis.len() / 2],
        width,
        c.prominence * factor,
    );
    f.ridges = Graph::drawn(b.id, &b.axis, 1.)?;
    Ok(vec![f])
}

fn edifice_belt_forms(b: &TectonicBelt, seed: u64, c: FormControls, width: f64) -> Vec<Form> {
    let roll = Chance::for_seed(seed, "belt profiles").about(&b.id.to_bytes());
    let track = b.kind == BeltKind::OceanicTrack;
    let min_spacing = width * if track { 0.85 } else { 1.15 };
    let mut forms = vec![];
    let mut distance = f64::INFINITY;
    for (i, pair) in b.axis.windows(2).enumerate() {
        let (a, z) = (pair[0], pair[1]);
        distance += (z[0] - a[0]).hypot(z[1] - a[1]);
        if distance < min_spacing {
            continue;
        }
        distance = 0.;
        let heading = (z[1] - a[1]).atan2(z[0] - a[0]);
        forms.push(belt_edifice(
            b,
            i,
            a,
            heading,
            (track, width),
            (c, roll.nth(i as i32)),
        ));
    }
    forms
}

fn belt_edifice(
    b: &TectonicBelt,
    i: usize,
    a: Point,
    heading: f64,
    (track, width): (bool, f64),
    (c, local): (FormControls, Chance),
) -> Form {
    let kind = if track {
        Shape::Seamount
    } else if local.indexed(1) < c.rarity {
        Shape::Caldera
    } else {
        Shape::Volcano
    };
    let along = i as f64 / b.axis.len() as f64;
    let taper = if track { 1. - 0.63 * along } else { 1. };
    let radius = if track {
        width * local.between([1., 1.], [0.18, 0.36])
    } else {
        width * local.between([1., 1.], [0.16, 0.34])
    };
    let mut f = constituent(
        b,
        i,
        kind,
        a,
        radius,
        c.prominence * local.between([2., 0.], [1.30, 2.65]) * taper,
    );
    f.length *= 1.22;
    f.bearing = heading;
    let setting = if track {
        Setting::Track { along }
    } else {
        Setting::Live
    };
    f.framework = Some(Framework::Edifice {
        outline: None,
        bounds: None,
        form: None,
        coarsest_m: radius,
        summit: 0.23,
        apron_bearing: heading + local.signed([4., 0.]),
        last_eruption_years: setting.last_eruption(local),
    });
    f
}

pub(super) fn systems(
    k: &dyn SpatialKernel,
    rock: &Structure,
    seed: u64,
    c: FormControls,
) -> Result<Vec<Form>, String> {
    let mut forms = vec![];
    if c.density <= 0. {
        return Ok(forms);
    }
    for b in &rock.belts {
        forms.extend(belt_forms(b, seed, c)?);
    }
    forms.extend(platforms(k, rock, seed, c)?);
    for p in &rock.provinces {
        forms.extend(discrete_sites(k, p, seed, c)?);
    }
    Ok(forms)
}

fn platforms(
    k: &dyn SpatialKernel,
    rock: &Structure,
    seed: u64,
    c: FormControls,
) -> Result<Vec<Form>, String> {
    let mut continents = std::collections::BTreeMap::<Id, Vec<&Province>>::new();
    for p in rock
        .provinces
        .iter()
        .filter(|p| !p.crust.properties().marine && p.corridors.edges.is_empty())
    {
        continents.entry(p.parent).or_default().push(p);
    }
    let mut forms = vec![];
    for (mainland, blocks) in continents {
        if blocks.len() < 2 {
            continue;
        }
        let draw = Chance::for_seed(seed, "continental platforms").about(&mainland.to_bytes());
        if draw.indexed(0) >= c.density {
            continue;
        }
        let shapes: Vec<_> = blocks.iter().map(|p| p.geometry.clone()).collect();
        let Some(rock) = k.union_all(&shapes)? else {
            continue;
        };
        let mut host = (*blocks[0]).clone();
        host.id = Id::v5(mainland, b"continental platform");
        host.length = k.area(&rock)?.sqrt() * 0.5;
        host.center = xy(k.interior_position(&rock)?);
        let mut spine = Walker {
            point: host.center,
            heading: host.bearing + draw.signed([2., 1.]),
        };
        let mut path = vec![Position::XY(spine.point)];
        for i in 0..5 {
            spine.advance(0.55 * draw.signed([i as f64, 3.]), host.length * 0.17);
            path.push(Position::XY(spine.point));
        }
        let Some(reach) = k.buffer(
            &Geometry::LineString { coordinates: path },
            host.length * draw.between([3., 1.], [0.3, 0.68]),
        )?
        else {
            continue;
        };
        let Some(support) = k
            .overlay(&rock, &reach, Overlay::Intersection)?
            .and_then(polygon)
        else {
            continue;
        };
        host.geometry = support;
        let key = draw.seed() as u32 as u64;
        let mut f = Form::new(&host, key, c);
        f.ridges = Graph::default();
        f.kind = if draw.indexed(1) < 0.44 {
            Shape::Basin
        } else {
            Shape::Plateau
        };
        framework(k, &mut f, &host, key, c.branching)?;
        if f.framework.is_some() {
            forms.push(f);
        }
    }
    Ok(forms)
}

pub(super) fn allocate(mut candidates: Vec<Form>, pins: &[Arc<Form>]) -> Vec<Arc<Form>> {
    let mut out = pins.to_vec();
    candidates.sort_by(|a, b| b.width.total_cmp(&a.width).then_with(|| a.id.cmp(&b.id)));
    for f in candidates {
        if out.iter().any(|p| {
            p.id == f.id
                || (p.pinned
                    || p.kind == f.kind
                        && matches!(
                            f.kind,
                            Shape::Plateau
                                | Shape::Basin
                                | Shape::Crater
                                | Shape::LavaPlateau
                                | Shape::StructuralDome
                        ))
                    && (p.center[0] - f.center[0]).hypot(p.center[1] - f.center[1])
                        < 0.55 * (p.width + f.width)
        }) {
            continue;
        }
        out.push(Arc::new(f));
    }
    out
}

fn select_site(
    mask: &dyn atlas_map::spatial::AreaMask,
    bounds: Bounds,
    site: Chance,
) -> Result<Option<Point>, String> {
    for j in 0..18 {
        let q = crate::spatial::at(bounds, site.unit([j as f64, 0.]), site.unit([j as f64, 1.]));
        if mask.covers(&Geometry::Point {
            coordinates: Position::XY(q),
        })? {
            return Ok(Some(q));
        }
    }
    Ok(None)
}

fn discrete_sites(
    k: &dyn SpatialKernel,
    p: &Province,
    seed: u64,
    c: FormControls,
) -> Result<Vec<Form>, String> {
    if p.crust.properties().marine {
        return Ok(vec![]);
    }
    let mut forms = vec![];
    let roll = Chance::for_seed(seed, "formation sites").about(&p.id.to_bytes());
    let area = k.area(&p.geometry)?;
    if area <= 0. {
        return Ok(vec![]);
    }
    let bounds = k.bounds(&p.geometry)?;
    let rate = c.density * (0.28 + c.rarity) * (1. + area.sqrt() / 850_000.).ln_1p() / area;
    let count = roll
        .poisson_points(0, Bounds(0., 0., 1., 1.), rate * area, |_| rate * area)?
        .len();
    let mask = k.prepare_area(&p.geometry)?;
    for i in 0..count {
        let site = roll.nth(i as i32);
        let center = select_site(mask.as_ref(), bounds, site)?;
        let Some(center) = center.or((i == 0).then_some(p.center)) else {
            continue;
        };
        let span = area.sqrt();
        let radius = (span * site.between([2., 2.], [0.010, 0.032])) / (1.0 + span / 1_300_000.0)
            * (0.7 + c.width);
        let volcanic = matches!(p.crust, Crust::Volcanic)
            || p.corridors
                .edges
                .first()
                .is_some_and(|e| e.attribute == Corridor::Rift)
                && site.indexed(6) < 0.55;
        if !volcanic {
            continue;
        }
        let group = Group {
            k,
            p,
            mask: mask.as_ref(),
            c,
            id: Id::v5(
                Id::v5(p.id, b"discrete formation"),
                &(i as u64).to_be_bytes(),
            ),
        };
        group.vents(&mut forms, center, radius, site)?;
    }
    Ok(forms)
}

/// The formations of one discrete volcanic fissure site in a province.
struct Group<'a> {
    k: &'a dyn SpatialKernel,
    p: &'a Province,
    mask: &'a dyn atlas_map::spatial::AreaMask,
    c: FormControls,
    id: Id,
}
impl Group<'_> {
    fn form(&self, j: usize, kind: Shape, center: Point, radius: f64, height: f64) -> Form {
        Form {
            id: Id::v5(self.id, &(j as u64).to_be_bytes()),
            center,
            kind,
            width: radius,
            length: radius,
            asymmetry: self.c.asymmetry,
            height,
            bearing: self.p.bearing,
            pinned: false,
            ridges: Graph::default(),
            framework: None,
        }
    }
    fn vents(
        &self,
        forms: &mut Vec<Form>,
        center: Point,
        radius: f64,
        site: Chance,
    ) -> Result<(), String> {
        let c = self.c;
        let mut fissure = Walker {
            point: center,
            heading: self.p.bearing + site.signed([3., 2.]) * 0.62,
        };
        for j in 0..2 + site.one_of([5., 2.], 4) {
            let vent = site.nth(j as i32);
            let kind = match vent.indexed(3) {
                v if v < c.rarity => Shape::Caldera,
                v if v > 0.75 => Shape::ShieldVolcano,
                _ => Shape::Volcano,
            };
            let width = radius * vent.between([2., 3.], [0.68, 1.]);
            let height = c.prominence * (radius / 14_000.).sqrt() * 1.35;
            let mut f = self.form(j, kind, fissure.point, width, height);
            f.length = radius;
            f.bearing = fissure.heading;
            if kind == Shape::ShieldVolcano {
                f.width *= 1.6;
                f.length *= 1.6;
                f.height *= 0.6;
            }
            framework(
                self.k,
                &mut f,
                self.p,
                vent.seed() as u32 as u64,
                c.branching,
            )?;
            forms.push(f);
            fissure.advance(
                0.5 * vent.signed([3., 3.]),
                radius * vent.between([3., 4.], [0.65, 1.6]),
            );
            if !self.mask.covers(&Geometry::Point {
                coordinates: Position::XY(fissure.point),
            })? {
                break;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cone(last_eruption_years: f64) -> Form {
        Form {
            id: Id::v5(Id::NIL, b"cone"),
            center: [0., 0.],
            kind: Shape::Volcano,
            width: 10_000.,
            length: 10_000.,
            bearing: 0.,
            height: 1_000.,
            ridges: Graph::default(),
            asymmetry: 0.,
            pinned: false,
            framework: Some(Framework::Edifice {
                outline: None,
                bounds: None,
                form: None,
                coarsest_m: 10_000.,
                summit: 0.2,
                apron_bearing: 0.,
                last_eruption_years,
            }),
        }
    }

    #[test]
    fn vents_age_with_their_setting_and_old_cones_wear_down() {
        let rolls = |n: i32| Chance::for_seed(5, "vents").nth(n);
        let live: Vec<f64> = (0..40)
            .map(|n| Setting::Live.last_eruption(rolls(n)))
            .collect();
        let spent: Vec<f64> = (0..40)
            .map(|n| Setting::Spent.last_eruption(rolls(n)))
            .collect();
        let median = |v: &[f64]| {
            let mut v = v.to_vec();
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        };
        assert!(median(&spent) > 100. * median(&live));
        assert!(live.iter().any(|&y| volcanic_state(y) == "active"));
        assert!(spent.iter().all(|&y| volcanic_state(y) != "active"));
        let along = |a: f64| {
            median(
                &(0..40)
                    .map(|n| Setting::Track { along: a }.last_eruption(rolls(n)))
                    .collect::<Vec<_>>(),
            )
        };
        assert!(along(0.9) > 3. * along(0.2) && along(0.2) > 100. * along(0.));
        let height = |years: f64| {
            let f = cone(years);
            let idx = f.ridges.index();
            (1..8)
                .map(|i| f.sample_profile([f64::from(i) * 1_000., 0.], &idx, 50.))
                .sum::<f64>()
        };
        assert!(
            height(1e7) < 0.8 * height(500.),
            "{} against {}",
            height(1e7),
            height(500.)
        );
    }

    #[test]
    fn a_companion_basin_takes_its_own_footprint_as_its_platform() {
        let k = atlas_spatial::geometry::NativeGeos::new(0.01).unwrap();
        let side = 1_000_000.;
        let province = Province {
            pinned: false,
            id: Id::from_name("rift-province"),
            parent: Id::NIL,
            geometry: atlas_map::regions::rectangle(Bounds(0., 0., side, side)),
            center: [side / 2., side / 2.],
            crust: Crust::Sedimentary,
            bearing: 0.,
            length: side,
            corridors: Graph::default(),
        };
        let basin = |center: Point| Form {
            id: Id::from_name("rift basin"),
            center,
            kind: Shape::Basin,
            width: 40_000.,
            length: 72_000.,
            bearing: 0.4,
            height: 1_500.,
            ridges: Graph::default(),
            asymmetry: 0.3,
            pinned: false,
            framework: None,
        };
        let mut companion = basin([300_000., 300_000.]);
        let footprint = k.area(&companion.geometry()).unwrap();
        companion_framework(&k, &mut companion, &province, 11, 3).unwrap();
        let Some(Framework::Platform { outline, rim, .. }) = &companion.framework else {
            panic!("the companion has no platform");
        };
        let area = k.area(outline).unwrap();
        assert!(rim.is_some());
        assert!(
            area > 0.3 * footprint && area < 1.2 * footprint,
            "{area} against {footprint}"
        );
        let [x, y] = companion.center;
        assert!((x - 300_000.).hypot(y - 300_000.) < 72_000.);
        let mut primary = basin([500_000., 500_000.]);
        framework(&k, &mut primary, &province, 11, 3).unwrap();
        let Some(Framework::Platform { outline, .. }) = &primary.framework else {
            panic!("the primary has no platform");
        };
        assert!(k.area(outline).unwrap() > 20. * footprint);
    }

    #[test]
    fn oceanic_tracks_space_seamount_edifices_without_stacking_belt_wide_discs() {
        let axis: Vec<Point> = (0..=20).map(|i| [i as f64 * 40_000., 0.]).collect();
        let belt = TectonicBelt {
            id: Id::from_name("hotspot-track"),
            system: Id::from_name("system"),
            kind: BeltKind::OceanicTrack,
            axis,
            width: 240_000.,
        };
        let mounts = belt_forms(&belt, 17, FormControls::default()).unwrap();
        assert!(
            mounts.len() >= 2 && mounts.len() <= 6,
            "expected spaced seamount chain along 800 km track, got {}",
            mounts.len()
        );
        for m in &mounts {
            assert_eq!(m.kind, Shape::Seamount);
            assert!(
                m.width <= 85_000.,
                "seamount radius {:.0} m should stay at edifice scale",
                m.width
            );
        }
    }
}
