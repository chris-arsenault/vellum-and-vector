use super::rim_form::{Platform as RimPlatform, RimForm, RimGround, RIM_FORMS};
use super::*;
use crate::{
    continents::polygons,
    spatial::{smooth, xy},
    structure::{BeltKind, TectonicBelt},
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
/// Orders of magnitude of years since a vent over a live setting last erupted: from
/// decades to a million years, for even a live arc has cones gone quiet.
const LIVE_ERUPTION_DECADES: [f64; 2] = [1., 6.];
/// Orders of magnitude for a spent vent: from tens of thousands to tens of millions.
const SPENT_ERUPTION_DECADES: [f64; 2] = [4.3, 7.3];
/// Years a hot spot's track spans from its head to its far end.
const TRACK_SPAN_YEARS: f64 = 3.0e7;
impl Setting {
    fn last_eruption(&self, roll: Chance) -> f64 {
        let decades = |range: [f64; 2]| 10f64.powf(roll.between([7., 1.], range));
        match *self {
            Self::Live => decades(LIVE_ERUPTION_DECADES),
            Self::Spent => decades(SPENT_ERUPTION_DECADES),
            // The head is live; down the track the age grows with distance, a little
            // ragged from vent to vent.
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
/// Years of the present warm age, since the great cold ended.
const POSTGLACIAL_YEARS: f64 = 11_700.;
/// Years of one glacial cycle.
const GLACIAL_CYCLE_YEARS: f64 = 100_000.;
/// Orders of magnitude of years over which a quiet cone wears from fresh to stumps.
const WEAR_DECADES: [f64; 2] = [4., 7.];
/// How far a cone has worn since its last eruption, from nought (fresh) to one.
fn wear(last_eruption_years: f64) -> f64 {
    let [fresh, worn] = WEAR_DECADES;
    ((last_eruption_years.max(1.).log10() - fresh) / (worn - fresh)).clamp(0., 1.)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Framework {
    Crests {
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
        fill: f64,
        complex: bool,
        preservation: f64,
    },
    Edifice {
        summit: f64,
        apron_bearing: f64,
        /// Years since the vent last erupted.
        last_eruption_years: f64,
    },
    Axis {
        system: Id,
        polarity: f64,
    },
    /// Composable parametric profile for scale-invariant geological formations:
    /// polarity (+1 uplift/residual, -1 incision/collapse), wall steepness,
    /// flat-top/flat-floor ratio, horizontal bedding steps, cross-slope tilt,
    /// and optional per-edge station heights for linear skeletons.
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
) -> Result<(), String> {
    framework_on(k, f, p, key, &p.geometry, p.length)
}

/// Build a companion's framework: a rift's basin or a suture's plateau stands on its own
/// footprint at its corridor's node, not on the block its province's primary fills.
pub(super) fn companion_framework(
    k: &dyn SpatialKernel,
    f: &mut Form,
    p: &Province,
    key: u64,
) -> Result<(), String> {
    let own = f.geometry();
    let length = f.length;
    framework_on(k, f, p, key, &own, length)
}

/// The framework of a landform whose platform follows `block`, a footprint `length` long.
fn framework_on(
    k: &dyn SpatialKernel,
    f: &mut Form,
    p: &Province,
    key: u64,
    block: &Geometry,
    length: f64,
) -> Result<(), String> {
    let roll = Chance::for_seed(key, "formation profile").about(&f.id.to_bytes());
    match f.kind {
        kind if kind.crested() => {
            let field = roll.noise(f.length * 0.43, 3);
            let value = |id: Id| {
                let p = f.ridges.nodes[&id];
                let saddle = if f.ridges.incident(id).count() > 2 {
                    0.24
                } else {
                    0.
                };
                (0.94 + 0.48 * field.signed(p) - saddle).max(0.24)
            };
            let stations = f
                .ridges
                .edges
                .iter()
                .map(|e| {
                    (
                        e.id,
                        [value(e.from) * e.attribute, value(e.to) * e.attribute],
                    )
                })
                .collect();
            f.framework = Some(Framework::Crests { stations });
        }
        Shape::Basin | Shape::Plateau | Shape::LavaPlateau => {
            // Follow the available block. A connected interior surviving the inset
            // supplies the nucleus, with slopes reaching into the surrounding platform.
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
                // Growing the core back rounds the outline at the growth's radius: the rim
                // form shapes every length below it.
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
                    tilt: roll.signed([1., 0.]) * 0.045,
                    fill_metres: roll.between([5., 1.], [42., 175.]),
                    // Stacked flows of a lava plateau end in a stair of terraces.
                    steps: if f.kind == Shape::LavaPlateau {
                        4. + roll.one_of([6., 0.], 4) as f64
                    } else if p.crust == Crust::Volcanic {
                        3.
                    } else {
                        1.
                    },
                    rim,
                });
            }
        }
        Shape::Crater => {
            f.framework = Some(Framework::Impact {
                fill: roll.between([0., 0.], [0.06, 0.81]),
                complex: f.width > 9_000. && p.crust != Crust::ShelfSediment,
                preservation: roll.between([1., 0.], [0.45, 1.]),
            })
        }
        Shape::Caldera | Shape::Volcano | Shape::Seamount => {
            // A province whose structure still moves feeds its vents; elsewhere they are
            // the relics of a setting that has passed.
            let setting = if p.corridors.edges.is_empty() {
                Setting::Spent
            } else {
                Setting::Live
            };
            f.framework = Some(Framework::Edifice {
                summit: roll.between([0., 0.], [0.12, 0.33]),
                apron_bearing: p.bearing + roll.signed([1., 0.]) * 0.65,
                last_eruption_years: setting.last_eruption(roll),
            })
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
    pub(super) fn ocean_section(&self, p: Point, index: &LineIndex, grain: f64) -> f64 {
        let Some((_, distance, t)) = index.section(p) else {
            return 0.;
        };
        let polarity = match self.framework {
            Some(Framework::Axis { polarity, .. }) => polarity,
            _ => 1.,
        };
        let x = distance * polarity / self.width;
        let envelope = smooth(1. - x.abs());
        match self.kind {
            Shape::SpreadingRidge => {
                envelope
                    * (0.96 + 0.09 * grain - 0.24 * (-(x / 0.09).powi(2)).exp()
                        + 0.065 * (x * 28.).cos())
            }
            Shape::Trench => {
                envelope
                    * (0.22 * (-((x - 0.57) / 0.16).powi(2)).exp()
                        - (-((x + 0.14) / if x > -0.14 { 0.38 } else { 0.19 }).powi(2)).exp())
            }
            Shape::Transform => -envelope * (0.65 + 0.12 * t),
            Shape::RiftFloor => {
                envelope * (-0.65 + 0.86 * (-((x.abs() - 0.66) / 0.21).powi(2)).exp())
            }
            _ => 0.,
        }
    }
    pub(super) fn radial_profile(
        &self,
        p: Point,
        r: f64,
        direction: f64,
        fidelity: f64,
    ) -> Option<f64> {
        let roll = self.id.0 as u64;
        match self.framework.as_ref()? {
            Framework::Impact {
                complex,
                fill,
                preservation,
            } => {
                let sector = sampled_band(roll, [direction.cos(), direction.sin()], 0.58, 0.025);
                let rim = (-((r - 0.64) / 0.066).powi(2)).exp()
                    * (preservation + 0.38 * sector).clamp(0., 1.);
                let bowl = smooth((0.64 - r) / 0.24);
                let terrace = if *complex {
                    0.14 * smooth((0.53 - r) / 0.035) - 0.17 * smooth((0.43 - r) / 0.03)
                        + 0.36 * (-(r / 0.12).powi(2)).exp()
                } else {
                    0.
                };
                Some(
                    0.62 * rim - bowl * (1. - fill)
                        + terrace
                        + 0.12 * smooth((1. - r) / 0.27) * smooth((r - 0.66) / 0.08),
                )
            }
            Framework::Edifice {
                summit,
                apron_bearing,
                last_eruption_years,
            } => {
                // Time since the last eruption wears the cone: lower, rounder, cut by
                // radial gullies (barrancos), its crater notched and partly filled.
                let worn = wear(*last_eruption_years);
                let dir_vec = [direction.cos(), direction.sin()];
                let apron_align = (direction + self.bearing - apron_bearing).cos();
                let apron = apron_align.max(0.).powi(3);
                let flank = (1. - r).powf(1.8 - 0.7 * worn)
                    + 0.17 * apron * smooth((1. - r) * 2.) * smooth(r * 4.);
                // Multi-octave radial flank ribs and fine lava crags unlock progressively as
                // fidelity tightens on Province/City/Ground zooms without distorting coarse views.
                let radial_fid = (fidelity / self.width.max(1.)).min(1.);
                let barranco = sampled_band(roll ^ 0x41c6, dir_vec, 0.28, radial_fid)
                    + 0.48 * sampled_band(roll ^ 0x9e37, dir_vec, 0.11, radial_fid);
                let grain = sampled_band(roll, p, self.width * 0.38, fidelity);
                let mid_rib = sampled_band(roll ^ 0x51a7, p, self.width * 0.12, fidelity);
                let crag = sampled_band(roll ^ 0x9b31, p, self.width * 0.038, fidelity);
                let flank_mod = 1.
                    + (0.14 + 0.28 * worn) * r * grain
                    + (0.12 + 0.16 * worn) * smooth(r * 2.5) * (1. - r) * barranco
                    + 0.10 * mid_rib
                    + 0.045 * crag;
                let hollow = if self.kind == Shape::Caldera {
                    let rim_var = sampled_band(roll ^ 0x7f4a, dir_vec, 0.45, radial_fid);
                    let summit_r = (summit * (1. + 0.16 * rim_var)).clamp(0.08, 0.72);
                    let breach = 1. - 0.28 * apron;
                    let rim_crest = (-((r - summit_r) / 0.065).powi(2)).exp()
                        * (0.28 + 0.12 * rim_var)
                        * breach;
                    0.85 * (1. - 0.55 * worn) * smooth((summit_r - r) / 0.055) - rim_crest
                } else {
                    0.
                };
                Some((1. - 0.4 * worn) * flank * flank_mod - hollow)
            }
            _ => None,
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
    let (kind, factor) = match b.kind {
        BeltKind::SpreadingRidge => (Shape::SpreadingRidge, 1.1),
        BeltKind::Trench => (Shape::Trench, 1.7),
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
        (width * local.between([1., 1.], [0.22, 0.45])).clamp(18_000., 85_000.)
    } else {
        width * local.between([1., 1.], [0.65, 1.3])
    };
    let mut f = constituent(
        b,
        i,
        kind,
        a,
        radius,
        c.prominence * local.between([2., 0.], [0.6, 1.65]) * taper,
    );
    f.length *= 1.22;
    f.bearing = heading;
    let setting = if track {
        Setting::Track { along }
    } else {
        Setting::Live
    };
    f.framework = Some(Framework::Edifice {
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
        .filter(|p| !p.crust.item().marine && p.corridors.edges.is_empty())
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
        framework(k, &mut f, &host, key)?;
        if f.framework.is_some() {
            forms.push(f);
        }
    }
    Ok(forms)
}

pub(super) fn allocate(mut candidates: Vec<Form>, pins: &[Arc<Form>]) -> Vec<Arc<Form>> {
    // Keep a pinned site, then give each independent major formation first claim
    // on its own type of ground. Vents may share their host's apron.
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
    let mut forms = vec![];
    let roll = Chance::for_seed(seed, "formation sites").about(&p.id.to_bytes());
    let area = k.area(&p.geometry)?;
    if area <= 0. {
        return Ok(vec![]);
    }
    let bounds = k.bounds(&p.geometry)?;
    let rate = c.density * (0.33 + c.rarity) * (1. + area.sqrt() / 700_000.).ln_1p() / area;
    // Very thin shelves have a large bounding box. Select from the province
    // interior if sampled candidates all fall beyond that fragmented outline.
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
        let radius =
            (area.sqrt() * site.between([2., 2.], [0.018, 0.075])).min(220_000.) * (0.7 + c.width);
        let volcanic = matches!(p.crust, Crust::Volcanic)
            || p.corridors
                .edges
                .first()
                .is_some_and(|e| e.attribute == Corridor::Rift)
                && site.indexed(6) < 0.55;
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
        if volcanic && site.indexed(7) < 0.45 {
            group.field(&mut forms, center, radius, site, Shape::CinderCone)?;
        } else if volcanic {
            group.vents(&mut forms, center, radius, site)?;
        } else if p.crust.item().marine || site.indexed(8) < c.rarity * 0.5 {
            // An impact lands on any rock; elsewhere the rock decides what stands out.
            group.field(&mut forms, center, radius, site, Shape::Crater)?;
        } else if p.crust == Crust::Sedimentary {
            group.field(&mut forms, center, radius, site, Shape::Mesa)?;
        } else {
            group.field(&mut forms, center, radius, site, Shape::Inselberg)?;
        }
    }
    Ok(forms)
}

/// The formations of one discrete site in a province.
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
            asymmetry: self.c.asymmetry * if kind == Shape::Crater { 0.18 } else { 1. },
            height,
            bearing: self.p.bearing,
            pinned: false,
            ridges: Graph::default(),
            framework: None,
        }
    }
    /// A chain of central vents along a fissure: stratovolcanoes, calderas and shields.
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
        for j in 0..2 + site.one_of([5., 2.], 6) {
            let vent = site.nth(j as i32);
            let kind = match vent.indexed(3) {
                v if v < c.rarity => Shape::Caldera,
                v if v > 0.75 => Shape::ShieldVolcano,
                _ => Shape::Volcano,
            };
            let width = radius * vent.between([2., 3.], [0.68, 1.]);
            let height = c.prominence * (radius / 25_000.).sqrt().clamp(0.12, 1.3);
            let mut f = self.form(j, kind, fissure.point, width, height);
            f.length = radius;
            f.bearing = fissure.heading;
            if kind == Shape::ShieldVolcano {
                f.width *= 1.6;
                f.length *= 1.6;
                f.height *= 0.6;
            }
            framework(self.k, &mut f, self.p, vent.seed() as u32 as u64)?;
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
    /// A scatter of one kind about a site: a swarm of cinder cones, a group of
    /// inselbergs, a mesa with its buttes, or a single impact.
    fn field(
        &self,
        forms: &mut Vec<Form>,
        center: Point,
        radius: f64,
        site: Chance,
        kind: Shape,
    ) -> Result<(), String> {
        let c = self.c;
        let (count, sizes, heights, reach) = match kind {
            Shape::CinderCone => (6 + site.one_of([9., 0.], 10), [0.08, 0.2], [0.03, 0.1], 1.8),
            Shape::Inselberg => (
                3 + site.one_of([9., 0.], 7),
                [0.12, 0.35],
                [0.07, 0.25],
                1.6,
            ),
            Shape::Mesa => (3 + site.one_of([9., 0.], 6), [0.1, 0.25], [0.05, 0.16], 1.6),
            _ => (1, [1., 1.], [0., 0.], 0.),
        };
        if kind == Shape::Crater {
            let height = c.prominence * (radius / 25_000.).sqrt().clamp(0.12, 1.3);
            let mut f = self.form(0, kind, center, radius, height);
            framework(self.k, &mut f, self.p, site.seed() as u32 as u64)?;
            forms.push(f);
            return Ok(());
        }
        for j in 0..count {
            let r = site.nth(100 + j as i32);
            // The first mesa is the parent table; the rest are buttes left as it wasted.
            let size = if kind == Shape::Mesa && j == 0 {
                r.between([0., 0.], [0.4, 0.7])
            } else {
                r.between([0., 0.], sizes)
            };
            let (a, d) = (r.angle([1., 0.]), radius * reach * r.unit([2., 0.]).sqrt());
            let at = [center[0] + d * a.cos(), center[1] + d * a.sin()];
            if j > 0
                && !self.mask.covers(&Geometry::Point {
                    coordinates: Position::XY(at),
                })?
            {
                continue;
            }
            let at = if j == 0 { center } else { at };
            let height = c.prominence * r.between([3., 0.], heights);
            forms.push(self.form(j, kind, at, radius * size, height));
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
                summit: 0.2,
                apron_bearing: 0.,
                last_eruption_years,
            }),
        }
    }

    /// Live vents erupted lately and spent ones long ago; down a hot spot's track the vents
    /// grow older; and time wears a cone: an old one stands lower on its upper flanks than
    /// a fresh one.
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
            (1..8)
                .map(|i| {
                    cone(years)
                        .radial_profile([0., 0.], f64::from(i) * 0.1, 0., 1.)
                        .unwrap()
                })
                .sum::<f64>()
        };
        assert!(
            height(1e7) < 0.8 * height(500.),
            "{} against {}",
            height(1e7),
            height(500.)
        );
    }

    /// A rift's companion basin stands on its own footprint with a rim to shape, while the
    /// province's primary platform follows the whole block.
    #[test]
    fn a_companion_basin_takes_its_own_footprint_as_its_platform() {
        let k = atlas_gis::geometry::NativeGeos::new(0.01).unwrap();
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
        companion_framework(&k, &mut companion, &province, 11).unwrap();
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
        framework(&k, &mut primary, &province, 11).unwrap();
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
