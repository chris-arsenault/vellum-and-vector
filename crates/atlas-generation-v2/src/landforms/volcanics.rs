//! Volcanic edifices, calderas, summit craters, and flank fissure vents: the `Volcanics`
//! [`Family`] of [`crate::resolution`] (Essay §08).
//!
//! Each active volcanic or rifted province opens an aggregate [`Distribution`] whose budget is the
//! area of ground under edifices. Existing giants raised by the macro landform builder account for
//! their footprint first; [`resolve`] localizes additional centers along fractures and junctions
//! as `ScaleContext` refines, articulates each edifice's [`Body`] (shaped below its radius by an
//! [`super::edifice_form::EDIFICE_FORMS`] profile) and [`Form`] relief **once**, decomposes
//! resolved edifices into summit craters/resurgent cones and anisotropic flank fissure vents
//! (`PartOf`), and manifests conductive `Heat` along fracture strike via [`Presences`].
use super::edifice_form::{footprint_with_form, oval, EdificeForm, EdificeGround, Footing, Vent};
use super::*;
use crate::{
    chance::Chance,
    continents::polygons,
    forming::{halo, Edge},
    resolution::{
        draw_weighed, organize_on_network, project_onto_line, resolve, sample_line_fraction,
        sculpt_edifice_form, sculpt_sub_edifice_form, Articulation, Authority, Body, BodyZone,
        CarrierAnchor, Distribution, DistributionSpec, EdificeProfile, Effect, EffectMedium,
        Family, FamilyKey, NetworkOrganizeSpec, NetworkSegment, Occupied, Occurrence, Radii,
        RoleSet, Salience, Search, SemanticRelation, Site, Subject, SubjectSet,
    },
    scale::ScaleContext,
    spatial::{contains, intersects, trace_paths, xy, Point},
    store::geometry_bounds,
    structure::{BeltKind, Corridor, Crust, Structure},
};
use atlas_catalogue::{
    Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Span, Weighed,
};
use atlas_map::{spatial::SpatialKernel, Bounds, Geometry, Id, Position};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{f64::consts::PI, sync::Arc};

// ---------------------------------------------------------------------------
// 1. The forms a volcanic centre takes
// ---------------------------------------------------------------------------

/// A form of volcanic edifice.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum Edifice {
    Stratovolcano,
    Shield,
    Caldera,
    CinderCone,
    SummitPit,
    Seamount,
}

/// One form of [`EDIFICES`]: what the family and the library need to know of it, so no code asks
/// which form a centre is.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EdificeFacts {
    #[serde(flatten)]
    pub entry: Entry<Edifice>,
    /// The landform it is raised as.
    #[serde(skip)]
    pub shape: Shape,
    /// Whether a belt's member can take this form; otherwise it only occurs as a part.
    pub stands_alone: bool,
    /// Whether it is built as a central edifice with its apron, rather than as a cone or pit.
    pub central: bool,
    /// Whether one stands as a place of its own rather than as texture of its belt.
    pub landmark: bool,
    /// Its height as a share of what the relief law gives ground of its breadth.
    pub relief: f64,
    /// Its length along its fracture for each unit of breadth.
    pub elongation: f64,
    pub flat_floor_share: f64,
    pub wall_steepness: f64,
    /// One where it builds up, minus one where it sinks.
    pub polarity: f64,
    /// The years since it last erupted, from the youngest to the oldest a member is drawn at.
    pub ages: Span,
    /// The heat at its vent while it is active.
    pub heat: f64,
    /// How many of its radii its heat reaches while it is active.
    pub heat_reach: f64,
    /// What stands within it once a map can show its parts.
    pub interior: Option<Edifice>,
    /// How far off centre its interior feature sits, as a share of its radius.
    pub interior_offset: f64,
    /// The shares of its radius between which vents open on its flanks; none where both are nought.
    pub flank: Span,
    /// The share of its radius within which a flank vent sits on its rim.
    pub rim: f64,
}

impl Edifice {
    pub const ALL: [Self; 6] = [
        Self::Stratovolcano,
        Self::Shield,
        Self::Caldera,
        Self::CinderCone,
        Self::SummitPit,
        Self::Seamount,
    ];
}
impl CatalogueKey for Edifice {
    type Item = EdificeFacts;
    fn catalogue() -> &'static Catalogue<EdificeFacts> {
        &EDIFICES
    }
}
impl Closed for Edifice {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for EdificeFacts {
    type Key = Edifice;
    fn entry(&self) -> &Entry<Edifice> {
        &self.entry
    }
}

/// Where a belt's member breaks ground, and how much ground it takes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VentSetting {
    /// From nought on a single fracture to one where three or more meet.
    pub junction: f64,
    /// One on a volcanic arc, nought on a rift or a hot spot's track.
    pub arc: f64,
    /// From nought for the least vent toward one for a great centre.
    pub great: f64,
    /// One on a submerged seafloor track, nought on dry land.
    #[serde(default)]
    pub submarine: f64,
}

impl Inputs for VentSetting {
    fn typical() -> Self {
        Self {
            junction: 0.,
            arc: 0.,
            great: 0.5,
            submarine: 0.,
        }
    }
}

impl Weighed<VentSetting> for EdificeFacts {
    fn weight(&self, at: &VentSetting) -> f64 {
        let dry = (1. - at.submarine).max(0.);
        match self.entry.key {
            Edifice::Stratovolcano => dry * at.great * (0.4 + 1.2 * at.junction + 0.8 * at.arc),
            Edifice::Shield => dry * at.great * (0.9 - 0.6 * at.arc) * (1. - 0.5 * at.junction),
            Edifice::Caldera => dry * at.great * at.great * (0.15 + 0.5 * at.junction),
            Edifice::CinderCone => dry * (1. - at.great) * (1.3 - 0.7 * at.junction),
            Edifice::SummitPit => 0.,
            Edifice::Seamount => at.submarine.max(0.) * (0.35 + 1.15 * at.great),
        }
    }
}

pub static EDIFICES: Catalogue<EdificeFacts> = Catalogue {
    id: "edifices",
    name: "Volcanic edifices",
    about: "The forms a volcanic centre takes, weighed on where it breaks ground and how much ground it takes.",
    items: &[
        EdificeFacts {
            entry: Entry::new(Edifice::Stratovolcano, "Stratovolcano").about(
                "A steep central cone of ash and lava, at home where fractures meet and along an arc.",
            ),
            shape: Shape::Volcano,
            stands_alone: true,
            central: true,
            landmark: true,
            relief: 1.15,
            elongation: 1.15,
            flat_floor_share: 0.14,
            wall_steepness: 0.62,
            polarity: 1.,
            ages: Span::new(200., 4_000.),
            heat: 0.85,
            heat_reach: 2.4,
            interior: Some(Edifice::SummitPit),
            interior_offset: 0.,
            flank: Span::new(0.52, 1.65),
            rim: 0.,
        },
        EdificeFacts {
            entry: Entry::new(Edifice::Shield, "Shield volcano").about(
                "A broad low dome of fluid lava, at home on a rift or a hot spot's track.",
            ),
            shape: Shape::ShieldVolcano,
            stands_alone: true,
            central: true,
            landmark: true,
            relief: 0.6,
            elongation: 1.3,
            flat_floor_share: 0.2,
            wall_steepness: 0.4,
            polarity: 1.,
            ages: Span::new(200., 6_000.),
            heat: 0.78,
            heat_reach: 2.4,
            interior: Some(Edifice::SummitPit),
            interior_offset: 0.,
            flank: Span::new(0.52, 1.65),
            rim: 0.,
        },
        EdificeFacts {
            entry: Entry::new(Edifice::Caldera, "Caldera").about(
                "A great centre collapsed into its emptied chamber, ringed by its rim and often holding a new cone.",
            ),
            shape: Shape::Caldera,
            stands_alone: true,
            central: true,
            landmark: true,
            relief: 0.7,
            elongation: 1.12,
            flat_floor_share: 0.45,
            wall_steepness: 0.65,
            polarity: 1.,
            ages: Span::new(300., 12_000.),
            heat: 1.,
            heat_reach: 2.8,
            interior: Some(Edifice::CinderCone),
            interior_offset: 0.18,
            flank: Span::new(0.78, 1.75),
            rim: 1.08,
        },
        EdificeFacts {
            entry: Entry::new(Edifice::CinderCone, "Cinder cone").about(
                "A small steep cone of scoria over one vent, on an open fracture or a greater centre's flank.",
            ),
            shape: Shape::CinderCone,
            stands_alone: true,
            central: false,
            landmark: false,
            relief: 0.85,
            elongation: 1.38,
            flat_floor_share: 0.2,
            wall_steepness: 0.7,
            polarity: 1.,
            ages: Span::new(500., 9_000.),
            heat: 0.55,
            heat_reach: 1.8,
            interior: None,
            interior_offset: 0.,
            flank: Span::new(0., 0.),
            rim: 0.,
        },
        EdificeFacts {
            entry: Entry::new(Edifice::SummitPit, "Summit crater").about(
                "The pit a centre's summit collapsed into; it occurs only as part of a greater edifice.",
            ),
            shape: Shape::Crater,
            stands_alone: false,
            central: false,
            landmark: false,
            relief: 0.,
            elongation: 1.08,
            flat_floor_share: 0.42,
            wall_steepness: 0.78,
            polarity: -1.,
            ages: Span::new(0., 0.),
            heat: 0.35,
            heat_reach: 1.8,
            interior: None,
            interior_offset: 0.,
            flank: Span::new(0., 0.),
            rim: 0.,
        },
        EdificeFacts {
            entry: Entry::new(Edifice::Seamount, "Seamount").about(
                "A submerged volcanic cone built over an oceanic hot spot track or seafloor fracture.",
            ),
            shape: Shape::Seamount,
            stands_alone: true,
            central: true,
            landmark: true,
            relief: 0.95,
            elongation: 1.15,
            flat_floor_share: 0.16,
            wall_steepness: 0.58,
            polarity: 1.,
            ages: Span::new(800., 50_000.),
            heat: 0.45,
            heat_reach: 1.6,
            interior: None,
            interior_offset: 0.,
            flank: Span::new(0., 0.),
            rim: 0.,
        },
    ],
};

/// The form a landform of `shape` is an edifice of.
fn edifice_of(shape: Shape) -> Option<&'static EdificeFacts> {
    EDIFICES.iter().find(|form| form.shape == shape)
}

/// What is left of a vent's heat once it has gone quiet, and the most of its radii it still
/// warms.
fn waning(last_eruption_years: f64) -> (f64, f64) {
    match volcanic_state(last_eruption_years) {
        "active" => (1., f64::INFINITY),
        "dormant" => (0.65, 1.9),
        _ => (0.18, 0.85),
    }
}

// ---------------------------------------------------------------------------
// 2. What is stored of a centre
// ---------------------------------------------------------------------------

/// Domain-specific physical state persisted in [`Landforms::volcanics`]. An open belt holds only
/// the strike its members follow.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VolcanicDomain {
    pub shape: Shape,
    pub radius_m: f64,
    pub elongation: f64,
    pub height_m: f64,
    pub bearing_rad: f64,
    pub asymmetry: f64,
    pub flat_floor_share: f64,
    pub wall_steepness: f64,
    pub polarity: f64,
    pub last_eruption_years: f64,
    pub thermal_power: f64,
}

impl VolcanicDomain {
    fn from_form(f: &Form, form: &EdificeFacts) -> Self {
        let radius_m = 0.5 * f.width.max(f.length * 0.5).max(10.);
        let elongation = (f.length / f.width.max(1.)).clamp(0.8, 3.0);
        let (last_eruption_years, flat_floor_share, wall_steepness, polarity) = match &f.framework {
            Some(Framework::Edifice {
                summit,
                last_eruption_years,
                ..
            }) => (
                *last_eruption_years,
                (1. - *summit).clamp(0., 0.8),
                form.wall_steepness,
                1.,
            ),
            Some(Framework::Sculpted {
                polarity,
                wall,
                flat,
                ..
            }) => (2_500., *flat, *wall, *polarity),
            _ => (15_000., form.flat_floor_share, form.wall_steepness, 1.),
        };
        Self {
            shape: f.kind,
            radius_m,
            elongation,
            height_m: f.height,
            bearing_rad: f.bearing,
            asymmetry: f.asymmetry,
            flat_floor_share,
            wall_steepness,
            polarity,
            last_eruption_years,
            thermal_power: form.heat * waning(last_eruption_years).0,
        }
    }

    fn belt(bearing_rad: f64) -> Self {
        Self {
            shape: Shape::Volcano,
            radius_m: 0.,
            elongation: 1.,
            height_m: 0.,
            bearing_rad,
            asymmetry: 0.,
            flat_floor_share: 0.,
            wall_steepness: 0.,
            polarity: 1.,
            last_eruption_years: 0.,
            thermal_power: 0.,
        }
    }

    fn to_edifice_profile(&self, id: Id, center: Point, pinned: bool) -> EdificeProfile {
        EdificeProfile {
            id,
            center,
            kind: self.shape,
            radius_m: self.radius_m,
            elongation: self.elongation,
            height_m: self.height_m,
            bearing_rad: self.bearing_rad,
            asymmetry: self.asymmetry,
            flat_floor_share: self.flat_floor_share,
            wall_steepness: self.wall_steepness,
            polarity: self.polarity,
            last_eruption_years: self.last_eruption_years,
            pinned,
        }
    }

    /// The ground the edifice stands on, in square kilometres.
    fn ground_km2(&self) -> f64 {
        PI * self.radius_m * self.radius_m * self.elongation / 1e6
    }
}

/// Inputs for resolving the volcanics of one map.
pub struct VolcanicContext<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub structure: &'a Structure,
    pub coasts: Option<&'a crate::continents::CoastIndex>,
    pub boundary: Option<&'a crate::spatial::Boundary>,
    pub parent: Option<&'a SubjectSet<VolcanicDomain>>,
    pub scale: ScaleContext,
    pub seed: u64,
    pub controls: FormControls,
}

// ---------------------------------------------------------------------------
// 3. The volcanics family
// ---------------------------------------------------------------------------

/// Physical Radius Test extents for an edifice of diameter `extent_m`: an areal edifice localizes
/// once its outer footprint spans the map's base sampling lattice.
fn edifice_radii(extent_m: f64) -> Radii {
    Radii::of_extent(extent_m)
}

const VOLCANIC_BELT: &str = "volcanic-belt";
const EDIFICE_GROUND_SHARE: f64 = 0.01;
const VOLCANIC_CONCENTRATION: f64 = 0.4;
const RIFT_CONCENTRATION: f64 = 0.25;
const BELT_CLUSTERING: f64 = 0.6;
const CENTRE_SPACING_M: f64 = 12_000.;
/// How far from its drawn position a member looks for a fracture, as a share of its province's
/// breadth.
const BELT_SEARCH_SHARE: f64 = 0.14;
/// The ground at which a member is as likely a great centre as a lesser vent, in square
/// kilometres.
const GREAT_GROUND_KM2: f64 = 12.;
/// How much a site where fractures meet is favoured over one along a single fracture.
const JUNCTION_FAVOUR: f64 = 1.5;
/// The favour of a member's drawn position itself, off every mapped fracture.
const OFF_FRACTURE_FAVOUR: f64 = 0.2;
/// The favour of a fracture by what it is: a rift, a volcanic arc, another belt, another fracture
/// of volcanic crust.
const RIFT_FAVOUR: f64 = 1.2;
const ARC_FAVOUR: f64 = 1.3;
const BELT_FAVOUR: f64 = 1.0;
const FRACTURE_FAVOUR: f64 = 0.9;
/// The most readings a search takes of a fracture each way from where it passes nearest.
const SEARCH_READINGS: f64 = 48.;
/// A centre's parts are this share of its breadth: its summit crater or cone and the vents on
/// its flanks. A part is known no further than it is broad, since it is its host that is
/// known, so a map holds them once the host fills a good part of the sheet.
const PART_SHARE: f64 = 0.1;
/// The competence of the rock an edifice is built of, for the relief law.
const EDIFICE_WALL: f64 = 0.82;
/// The share of its reach along its fracture that a centre's heat has across it.
const HEAT_ACROSS_SHARE: f64 = 0.6;
/// A centre's interior feature and its flank vents as shares of its radius, and the flank vent
/// that is cut off nearest the summit as a share of the radius kept clear about it.
const INTERIOR_RADIUS_SHARE: f64 = 0.16;
const FLANK_VENT_RADIUS_SHARES: [f64; 2] = [0.065, 0.105];
const SUMMIT_CLEAR_SHARE: f64 = 0.42;

fn point_at(p: Point) -> Geometry {
    Geometry::Point {
        coordinates: Position::XY(p),
    }
}

/// The physical radius of an edifice standing on `ground_km2`, saturating smoothly at
/// magma-chamber structural limits (~34 km radius) so regional volcanic belts build distinct
/// steep edifices and calderas rather than continent-wide pancakes.
fn radius_of(ground_km2: f64, elongation: f64) -> f64 {
    let raw = (ground_km2.max(0.) * 1e6 / (PI * elongation)).sqrt();
    raw / (1.0 + raw / 34_000.0)
}

/// A line of weakness a vent can open on.
struct Fracture {
    id: Id,
    line: Geometry,
    points: Vec<Point>,
    length_m: f64,
    bounds: Bounds,
    favour: f64,
    arc: bool,
}

/// The volcanics family on one map.
struct Volcanics<'a> {
    kernel: &'a dyn SpatialKernel,
    structure: &'a Structure,
    coasts: Option<&'a crate::continents::CoastIndex>,
    boundary: Option<&'a crate::spatial::Boundary>,
    scale: ScaleContext,
    seed: u64,
    /// How tall and how many the controls ask for, against their defaults.
    prominence: f64,
    density: f64,
    width_bias: f64,
    asymmetry: f64,
    rarity: f64,
    fractures: Vec<Fracture>,
}

impl<'a> Volcanics<'a> {
    fn new(ctx: &VolcanicContext<'a>) -> Self {
        let usual = FormControls::default();
        let mut fractures = Vec::new();
        let mut add = |id: Id, points: Vec<Point>, favour: f64, arc: bool| {
            let line = Geometry::LineString {
                coordinates: points.iter().copied().map(Position::XY).collect(),
            };
            let length_m: f64 = points
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum();
            if length_m > 0. {
                fractures.push(Fracture {
                    id,
                    bounds: geometry_bounds(&line),
                    line,
                    points,
                    length_m,
                    favour,
                    arc,
                });
            }
        };
        for p in &ctx.structure.provinces {
            if p.crust.properties().marine {
                continue;
            }
            let volcanic = p.crust == Crust::Volcanic;
            for edge in &p.corridors.edges {
                let rift = edge.attribute == Corridor::Rift;
                if !volcanic && !rift {
                    continue;
                }
                let (Some(&a), Some(&b)) = (
                    p.corridors.nodes.get(&edge.from),
                    p.corridors.nodes.get(&edge.to),
                ) else {
                    continue;
                };
                let favour = if rift { RIFT_FAVOUR } else { FRACTURE_FAVOUR };
                add(edge.id, vec![a, b], favour, false);
            }
        }
        for belt in &ctx.structure.belts {
            let arc = belt.kind == BeltKind::VolcanicArc;
            if !arc
                && !matches!(
                    belt.kind,
                    BeltKind::ContinentalRift | BeltKind::OceanicTrack
                )
            {
                continue;
            }
            for (n, path) in trace_paths(&belt.geometry()).into_iter().enumerate() {
                let favour = if arc { ARC_FAVOUR } else { BELT_FAVOUR };
                add(
                    Id::v5(belt.id, &(n as u64).to_le_bytes()),
                    path.into_iter().map(xy).collect(),
                    favour,
                    arc,
                );
            }
        }
        Self {
            kernel: ctx.kernel,
            structure: ctx.structure,
            coasts: ctx.coasts,
            boundary: ctx.boundary,
            scale: ctx.scale,
            seed: ctx.seed,
            prominence: (ctx.controls.prominence / usual.prominence).max(0.).sqrt(),
            density: ctx.controls.density / usual.density,
            width_bias: (0.68 + ctx.controls.width) / (0.68 + usual.width),
            asymmetry: ctx.controls.asymmetry,
            rarity: ctx.controls.rarity,
            fractures,
        }
    }

    /// Whether a vent can open at `p`: clear of the map's edge and on the right side of the shore.
    fn open_ground_for(&self, p: Point, clear_m: f64, submarine: bool) -> Result<bool, String> {
        if let Some(edge) = self.boundary {
            if edge.inside_distance(p)? <= clear_m {
                return Ok(false);
            }
        }
        if let Some(coasts) = self.coasts {
            let d = coasts.distance(p)?;
            if submarine {
                if d >= -clear_m {
                    return Ok(false);
                }
            } else if d <= clear_m {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn open_ground(&self, p: Point, clear_m: f64) -> Result<bool, String> {
        self.open_ground_for(p, clear_m, false)
    }

    /// The ends of fractures in a window, each with the fracture it ends.
    fn ends_in(&self, window: Bounds) -> Vec<(usize, Point)> {
        let mut ends = Vec::new();
        for (n, fracture) in self.fractures.iter().enumerate() {
            if !intersects(fracture.bounds, window) {
                continue;
            }
            for end in [fracture.points.first(), fracture.points.last()] {
                if let Some(&end) = end.filter(|&&end| contains(window, end)) {
                    ends.push((n, end));
                }
            }
        }
        ends
    }

    /// How much of a junction `p` is: nought on a single fracture or where one runs on into the
    /// next, one where three or more end together.
    fn junction(&self, ends: &[(usize, Point)], p: Point) -> f64 {
        let near_m = self.scale.detail_m;
        let mut meeting: Vec<usize> = Vec::new();
        for &(n, end) in ends {
            if (end[0] - p[0]).hypot(end[1] - p[1]) <= near_m && !meeting.contains(&n) {
                meeting.push(n);
            }
        }
        (meeting.len() as f64 - 2.).clamp(0., 1.)
    }

    /// Where a member of this much ground breaks ground at `p`.
    fn setting_at(&self, p: Point, ground_km2: f64, submarine: bool) -> VentSetting {
        let near_m = self.scale.detail_m;
        let window = Bounds(p[0] - near_m, p[1] - near_m, p[0] + near_m, p[1] + near_m);
        let on_arc = self.fractures.iter().any(|fracture| {
            fracture.arc
                && intersects(fracture.bounds, window)
                && project_onto_line(&fracture.line, p).is_some_and(|(_, _, off)| off <= near_m)
        });
        VentSetting {
            junction: self.junction(&self.ends_in(window), p),
            arc: f64::from(u8::from(on_arc)),
            great: ground_km2 / (ground_km2 + GREAT_GROUND_KM2),
            submarine: if submarine { 1. } else { 0. },
        }
    }

    fn footprints(&self) -> Footprints {
        Footprints {
            seed: self.seed,
            finest_m: self.scale.detail_m,
        }
    }

    fn raised(
        &self,
        form: &EdificeFacts,
        draws_as: Id,
        (at, anchor): (Point, CarrierAnchor),
        (radius_m, height_m): (f64, f64),
        (bearing_rad, last_eruption_years): (f64, f64),
    ) -> Occurrence<VolcanicDomain> {
        let roll = Chance::for_seed(self.seed, "volcanic edifice").about(&draws_as.to_bytes());
        let extent_m = 2. * radius_m;
        let mut radii = edifice_radii(extent_m);
        if form.interior.is_some() {
            radii = radii.with_constituents(PART_SHARE * extent_m);
        }
        Occurrence {
            kind: form.shape.name().into(),
            at,
            geometry: point_at(at),
            anchor,
            stretch: None,
            radii,
            salience: if form.landmark {
                Salience::Landmark
            } else {
                Salience::Subordinate
            },
            domain: VolcanicDomain {
                shape: form.shape,
                radius_m,
                elongation: form.elongation,
                height_m,
                bearing_rad,
                asymmetry: (0.14 + 0.68 * self.asymmetry * roll.unit([2., 0.]))
                    + if roll.unit([3., 0.]) < 0.18 * self.rarity {
                        0.28
                    } else {
                        0.0
                    },
                flat_floor_share: form.flat_floor_share,
                wall_steepness: form.wall_steepness,
                polarity: form.polarity,
                last_eruption_years,
                thermal_power: form.heat * waning(last_eruption_years).0,
            },
        }
    }

    /// Wrap an edifice already raised by the macro landform builder as an articulated `Subject`
    /// so `resolve` accounts for its footprint and never rebuilds its `Form`.
    fn known(&self, f: &Form) -> Option<Subject<VolcanicDomain>> {
        let form = edifice_of(f.kind).filter(|form| form.stands_alone)?;
        let domain = VolcanicDomain::from_form(f, form);
        let extent_m = 2. * domain.radius_m;
        let mut radii = edifice_radii(extent_m);
        if form.interior.is_some() {
            radii = radii.with_constituents(PART_SHARE * extent_m);
        }
        let body = self.footprints().of_form(f, domain.last_eruption_years);
        let roles = RoleSet::default()
            .with_locus(f.center, 0.)
            .with_body(Body::new(body, domain.radius_m));
        let mut subject = Subject::new(f.id, f.kind.name(), point_at(f.center), domain)
            .with_roles(roles)
            .with_radii(radii)
            .with_articulated(true)
            .with_authority(if f.pinned {
                Authority::Pinned
            } else {
                Authority::Generated
            })
            .with_salience(if form.landmark {
                Salience::Landmark
            } else {
                Salience::Subordinate
            });
        subject.roles.effects = heat_of(&subject);
        Some(subject)
    }

    /// The rifts vents open along on a centre's flanks: its own radial rifts, the first pair
    /// along its fracture and a third set off from them, and any mapped fracture that crosses
    /// its flanks.
    fn flank_rifts(
        &self,
        whole: &Subject<VolcanicDomain>,
        (inner, outer): (f64, f64),
        roll: Chance,
    ) -> Vec<NetworkSegment> {
        let (center, r) = (whole.locus_point(), whole.domain.radius_m);
        let turn = if roll.unit([1., 0.]) < 0.5 { 1. } else { -1. };
        let first = whole.domain.bearing_rad + roll.signed([3., 0.]) * 0.16;
        let arms = [
            first,
            first + PI,
            first + turn * roll.between([2., 0.], [2.0, 2.7]),
        ];
        let mut rifts = Vec::new();
        for (n, angle) in arms.into_iter().enumerate() {
            let dir = [angle.cos(), angle.sin()];
            let at = |share: f64| {
                [
                    center[0] + dir[0] * r * share,
                    center[1] + dir[1] * r * share,
                ]
            };
            rifts.push(NetworkSegment {
                id: Id::v5(whole.place_id, &(n as u64).to_le_bytes()),
                points: vec![at(inner), at(outer)],
                weight: if n < 2 { 1.15 } else { 0.85 },
            });
        }
        let flanks = Bounds(
            center[0] - r * outer,
            center[1] - r * outer,
            center[0] + r * outer,
            center[1] + r * outer,
        );
        for fracture in &self.fractures {
            if intersects(fracture.bounds, flanks) {
                rifts.push(NetworkSegment {
                    id: fracture.id,
                    points: fracture.points.clone(),
                    weight: fracture.favour,
                });
            }
        }
        rifts
    }
}

/// The heat an edifice gives the ground about it.
fn heat_of(individual: &Subject<VolcanicDomain>) -> Vec<Effect> {
    let domain = &individual.domain;
    let Some(form) = edifice_of(domain.shape).filter(|_| domain.thermal_power > 0.) else {
        return Vec::new();
    };
    let radii = form
        .heat_reach
        .min(waning(domain.last_eruption_years).1)
        .max(1.);
    vec![Effect::new(
        EffectMedium::Heat,
        individual.locus_point(),
        radii * domain.radius_m,
        domain.thermal_power,
    )]
}

/// How far an oval of half-length `along_m` on the strike and half-breadth `across_m` reaches in
/// the direction `dir`.
fn oval_reach(dir: Point, strike_rad: f64, along_m: f64, across_m: f64) -> f64 {
    let (sin, cos) = strike_rad.sin_cos();
    let (on, off) = (dir[0] * cos + dir[1] * sin, dir[1] * cos - dir[0] * sin);
    along_m * across_m / (across_m * on).hypot(along_m * off).max(f64::MIN_POSITIVE)
}

impl Family for Volcanics<'_> {
    type Domain = VolcanicDomain;
    type Ground = Arc<Form>;
    const KEY: FamilyKey = FamilyKey::Volcanics;

    fn distributions(
        &self,
        scale: ScaleContext,
    ) -> Result<Vec<DistributionSpec<VolcanicDomain>>, String> {
        let mut found = Vec::new();
        for p in &self.structure.provinces {
            if p.crust.properties().marine || !intersects(geometry_bounds(&p.geometry), scale.frame)
            {
                continue;
            }
            let volcanic = p.crust == Crust::Volcanic;
            let rifted = p
                .corridors
                .edges
                .iter()
                .any(|edge| edge.attribute == Corridor::Rift);
            if !volcanic && !rifted {
                continue;
            }
            let area_m2 = self.kernel.area(&p.geometry)?;
            if area_m2 <= 0. {
                continue;
            }
            let concentration = if volcanic {
                VOLCANIC_CONCENTRATION
            } else {
                RIFT_CONCENTRATION
            };
            found.push(DistributionSpec {
                id: Id::v5(p.id, b"volcanic-belt"),
                kind: VOLCANIC_BELT.into(),
                distribution: Distribution::new(
                    p.geometry.clone(),
                    EDIFICE_GROUND_SHARE * self.density * area_m2 / 1e6,
                    CENTRE_SPACING_M,
                )
                .with_uncertainty(BELT_SEARCH_SHARE * area_m2.sqrt())
                .with_character(concentration, BELT_CLUSTERING),
                anchor: CarrierAnchor::Free,
                domain: VolcanicDomain::belt(p.bearing),
            });
        }
        for belt in &self.structure.belts {
            if belt.kind != BeltKind::OceanicTrack || !intersects(belt.support(), scale.frame) {
                continue;
            }
            let geom = belt.geometry();
            let len_m = self.kernel.length(&geom)?;
            if len_m <= 0. {
                continue;
            }
            let corridor_area_km2 = len_m * belt.width.max(12_000.) / 1e6;
            let mut domain = VolcanicDomain::belt(0.);
            domain.shape = Shape::Seamount;
            found.push(DistributionSpec {
                id: Id::v5(belt.id, b"seamount-track"),
                kind: VOLCANIC_BELT.into(),
                distribution: Distribution::new(
                    geom,
                    EDIFICE_GROUND_SHARE * 2.4 * self.density * corridor_area_km2,
                    CENTRE_SPACING_M * 1.5,
                )
                .with_uncertainty(belt.width.max(18_000.))
                .with_character(VOLCANIC_CONCENTRATION, BELT_CLUSTERING),
                anchor: CarrierAnchor::Free,
                domain,
            });
        }
        Ok(found)
    }

    fn radii(&self, _: &Subject<VolcanicDomain>, magnitude: f64) -> Radii {
        edifice_radii(2. * radius_of(magnitude, 1.))
    }

    fn sites(&self, search: &Search<'_, VolcanicDomain>) -> Result<Vec<Site>, String> {
        let (at, within_m) = (search.at, search.within_m);
        let window = Bounds(
            at[0] - within_m,
            at[1] - within_m,
            at[0] + within_m,
            at[1] + within_m,
        );
        let clear_m = self.scale.detail_m;
        let step_m = clear_m.max(within_m / SEARCH_READINGS);
        let ends = self.ends_in(window);
        let mut sites = Vec::new();
        let submarine = search
            .established
            .or(search.distribution)
            .is_some_and(|s| s.domain.shape == Shape::Seamount);
        for fracture in &self.fractures {
            if !intersects(fracture.bounds, window) {
                continue;
            }
            let Some((_, nearest, off_m)) = project_onto_line(&fracture.line, at) else {
                continue;
            };
            if off_m > within_m {
                continue;
            }
            let last = (fracture.length_m / step_m).ceil().max(1.);
            let middle = nearest * fracture.length_m / step_m;
            let each_way = within_m / step_m;
            let (from, to) = (
                (middle - each_way).floor().max(0.),
                (middle + each_way).ceil().min(last),
            );
            let mut n = from;
            while n <= to {
                let frac = (n * step_m / fracture.length_m).min(1.);
                n += 1.;
                let Some((pt, strike)) = sample_line_fraction(&fracture.line, frac) else {
                    continue;
                };
                if (pt[0] - at[0]).hypot(pt[1] - at[1]) > within_m
                    || !self.open_ground_for(pt, clear_m, submarine)?
                {
                    continue;
                }
                sites.push(Site {
                    point: pt,
                    anchor: CarrierAnchor::Free,
                    weight: fracture.favour * (1. + JUNCTION_FAVOUR * self.junction(&ends, pt)),
                    bearing_rad: strike[1].atan2(strike[0]),
                });
            }
        }
        if self.open_ground_for(at, clear_m, submarine)? {
            let strike = search
                .established
                .or(search.distribution)
                .map_or(0., |held| held.domain.bearing_rad);
            sites.push(Site {
                point: at,
                anchor: CarrierAnchor::Free,
                weight: OFF_FRACTURE_FAVOUR,
                bearing_rad: strike,
            });
        }
        Ok(sites)
    }

    fn localize(
        &self,
        id: Id,
        distribution: &Subject<VolcanicDomain>,
        magnitude: f64,
        site: &Site,
    ) -> Result<Occurrence<VolcanicDomain>, String> {
        let submarine = distribution.domain.shape == Shape::Seamount;
        let mut setting = self.setting_at(site.point, magnitude, submarine);
        setting.great = (setting.great + 0.18 * (self.rarity - 0.35)).clamp(0., 1.);
        let form = draw_weighed(&EDIFICES, self.seed, "volcanic.form", id, &setting)
            .unwrap_or(Edifice::CinderCone.item());
        let radius_m = radius_of(magnitude * self.width_bias, form.elongation);
        let height_m =
            generative::physical_relief(2. * radius_m, EDIFICE_WALL, self.prominence) * form.relief;
        let age = Chance::for_seed(self.seed, "volcanic age")
            .about(&id.to_bytes())
            .between([0., 0.], [form.ages.low, form.ages.high]);
        Ok(self.raised(
            form,
            id,
            (site.point, CarrierAnchor::Free),
            (radius_m, height_m),
            (site.bearing_rad, age),
        ))
    }

    fn settle(&self, subject: &mut Subject<VolcanicDomain>, site: &Site) -> Result<(), String> {
        subject.geometry = point_at(site.point);
        subject.domain.bearing_rad = site.bearing_rad;
        Ok(())
    }

    fn articulate(
        &self,
        subject: &mut Subject<VolcanicDomain>,
    ) -> Result<Articulation<Arc<Form>>, String> {
        let domain = &subject.domain;
        let (edifice_form, footprint_geom, coarsest_m) = self.footprints().draw_with_form(
            Chance::for_seed(self.seed, "volcanic.footprint").about(&subject.place_id.to_bytes()),
            &Outline::of(domain, subject.locus_point()),
        );
        let bounds = self.kernel.bounds(&footprint_geom)?;
        subject.geometry = footprint_geom.clone();
        let body = Some(Body::new(footprint_geom.clone(), domain.radius_m));

        let mut ground = Vec::new();
        if let Some(form) = edifice_of(domain.shape) {
            let profile = domain.to_edifice_profile(
                subject.place_id,
                subject.locus_point(),
                subject.authority.locks_position(),
            );
            let mut built = if form.central {
                sculpt_edifice_form(&profile)?
            } else {
                sculpt_sub_edifice_form(&profile)?
            };
            if let Some(f) = &mut built {
                f.framework = Some(Framework::Edifice {
                    outline: Some(footprint_geom),
                    bounds: Some(bounds),
                    form: edifice_form,
                    coarsest_m,
                    summit: (1. - domain.flat_floor_share.clamp(0., 0.85)).clamp(0.15, 1.),
                    apron_bearing: domain.bearing_rad,
                    last_eruption_years: domain.last_eruption_years.max(1.),
                });
            }
            ground.extend(built.map(Arc::new));
        }

        Ok(Articulation { body, ground })
    }

    fn decompose(
        &self,
        whole: &Subject<VolcanicDomain>,
    ) -> Result<Vec<Occurrence<VolcanicDomain>>, String> {
        let Some(form) = edifice_of(whole.domain.shape) else {
            return Ok(Vec::new());
        };
        let (center, r, h) = (
            whole.locus_point(),
            whole.domain.radius_m,
            whole.domain.height_m,
        );
        let roll =
            Chance::for_seed(self.seed, "volcanic complex parts").about(&whole.place_id.to_bytes());
        let age = 0.6 * whole.domain.last_eruption_years;
        let on_whole = |zone, azimuth_rad, radial_share| CarrierAnchor::OnBody {
            host_id: whole.place_id,
            zone,
            azimuth_rad,
            radial_share,
        };
        let mut parts = Vec::new();

        if let Some(interior) = form.interior.map(Edifice::item) {
            let radius_m = INTERIOR_RADIUS_SHARE * r;
            let height_m = if interior.polarity > 0. {
                (0.44 * radius_m).max(0.55 * h).min(0.90 * h)
            } else {
                (0.28 * h).min(0.55 * radius_m)
            };
            let azimuth = whole.domain.bearing_rad + roll.signed([0., 0.]) * 1.2;
            let at = [
                center[0] + r * form.interior_offset * azimuth.cos(),
                center[1] + r * form.interior_offset * azimuth.sin(),
            ];
            parts.push(self.raised(
                interior,
                Id::v5(whole.place_id, b"interior"),
                (
                    at,
                    on_whole(BodyZone::Interior, azimuth, form.interior_offset),
                ),
                (radius_m, height_m),
                (whole.domain.bearing_rad, age),
            ));
        }

        let (inner, outer) = (form.flank.low, form.flank.high);
        if outer <= inner {
            return Ok(parts);
        }
        let cone = Edifice::CinderCone.item();
        let rifts = self.flank_rifts(whole, (inner, outer), roll);
        let mut summit = Occupied::new();
        summit.insert_disc(center, SUMMIT_CLEAR_SHARE * r);
        let greatest_m = FLANK_VENT_RADIUS_SHARES[1] * r;
        let along_m = (3.4 * greatest_m).max(0.38 * r);
        let organized = organize_on_network(
            &rifts,
            &summit,
            &NetworkOrganizeSpec {
                seed: self.seed ^ (whole.place_id.0 as u64),
                purpose: "volcanic flank rift vents",
                sample_step_m: 0.30 * along_m,
                along_strike_spacing_m: along_m,
                cross_strike_spacing_m: 2.3 * along_m,
                junction_boost: 0.60,
                min_score: 0.38,
            },
            &|pt, _| {
                let share = (pt[0] - center[0]).hypot(pt[1] - center[1]) / r.max(1.);
                if share < inner * 0.94 || share > outer * 1.05 {
                    return Ok(0.);
                }
                if !self.open_ground(pt, greatest_m)? {
                    return Ok(0.);
                }
                let falloff = (-((share - 0.95) / 0.55).powi(2)).exp();
                Ok(0.50 + 0.60 * falloff)
            },
        )?;
        for (n, site) in organized.sites.into_iter().enumerate() {
            let vent = roll.nth((n + 10) as i32);
            let (dx, dy) = (site.point[0] - center[0], site.point[1] - center[1]);
            let radial_share = dx.hypot(dy) / r.max(1.);
            let zone = if radial_share <= form.rim {
                BodyZone::Rim
            } else {
                BodyZone::Flank
            };
            let taper = 1.15 - 0.35 * ((radial_share - inner) / (outer - inner)).clamp(0., 1.);
            let radius_m = r * taper * vent.between([0., 0.], FLANK_VENT_RADIUS_SHARES);
            let height_m = (radius_m * vent.between([1., 0.], [0.38, 0.52])).min(0.45 * h);
            parts.push(self.raised(
                cone,
                Id::v5(whole.place_id, &(n as u64).to_le_bytes()),
                (site.point, on_whole(zone, dy.atan2(dx), radial_share)),
                (radius_m, height_m),
                (site.strike[1].atan2(site.strike[0]), age),
            ));
        }
        Ok(parts)
    }

    fn effects(&self, subject: &Subject<VolcanicDomain>) -> Result<Vec<Effect>, String> {
        Ok(heat_of(subject))
    }

    fn effect_footprint(
        &self,
        subject: &Subject<VolcanicDomain>,
        effect: &Effect,
    ) -> Result<Option<Geometry>, String> {
        let strike = subject.domain.bearing_rad;
        let (along_m, across_m) = (effect.reach_m, HEAT_ACROSS_SHARE * effect.reach_m);
        let edge = Edge::of_map(
            self.seed ^ 0x4ea7_ed00,
            "volcanic heat",
            self.scale.detail_m.min(0.25 * across_m),
        );
        let reach = |dir: Point| oval_reach(dir, strike, along_m, across_m);
        halo(self.kernel, effect.origin, &reach, &edge)
    }

    fn accounted_budget(&self, subject: &Subject<VolcanicDomain>) -> f64 {
        let part = subject
            .relations
            .iter()
            .any(|relation| matches!(relation, SemanticRelation::PartOf { .. }));
        if part {
            0.
        } else {
            subject.domain.ground_km2()
        }
    }
}

// ---------------------------------------------------------------------------
// 4. Relief
// ---------------------------------------------------------------------------

impl Landforms {
    pub fn volcanic_subject(&self, id: Id) -> Option<Subject<VolcanicDomain>> {
        self.volcanics.get(id).ok().flatten()
    }

    pub fn volcanic_subjects(&self) -> Vec<Subject<VolcanicDomain>> {
        self.volcanics.all().unwrap_or_default()
    }

    /// Resolve multiscale volcanics and append newly articulated `Form` relief once.
    pub fn resolve_volcanics(&mut self, ctx: VolcanicContext<'_>) -> Result<(), String> {
        let family = Volcanics::new(&ctx);
        let mut known = Vec::new();
        for f in &mut self.forms {
            let held = match ctx.parent {
                Some(set) => set.get(f.id)?.is_some(),
                None => false,
            };
            if !held {
                if let Some(facts) = edifice_of(f.kind).filter(|ef| ef.stands_alone) {
                    let dom = VolcanicDomain::from_form(f, facts);
                    let needs_outline = matches!(
                        &f.framework,
                        None | Some(Framework::Edifice { outline: None, .. })
                    );
                    if needs_outline && !f.pinned {
                        let (ef_form, geom, coarsest_m) = family
                            .footprints()
                            .of_form_with_profile(f, dom.last_eruption_years);
                        let bounds = ctx.kernel.bounds(&geom)?;
                        let f_mut = Arc::make_mut(f);
                        f_mut.framework = Some(Framework::Edifice {
                            outline: Some(geom),
                            bounds: Some(bounds),
                            form: ef_form,
                            coarsest_m,
                            summit: (1. - dom.flat_floor_share.clamp(0., 0.85)).clamp(0.15, 1.),
                            apron_bearing: dom.bearing_rad,
                            last_eruption_years: dom.last_eruption_years.max(1.),
                        });
                    }
                }
                known.extend(family.known(f));
            }
        }
        let resolved = resolve(&family, ctx.kernel, ctx.scale, ctx.parent, known)?;
        self.forms.extend(resolved.ground);
        self.volcanics = resolved.set;
        Ok(())
    }
}

/// How this map draws edifice footprints: the seed their draws come from and the finest
/// length it shapes. A footprint is an oval about its vent, shaped below its lesser radius
/// by the edifice form drawn for it (`edifice_form`).
#[derive(Clone, Copy, Debug)]
struct Footprints {
    seed: u64,
    finest_m: f64,
}

/// The oval an edifice stands on, and what erupted there and when.
struct Outline {
    shape: Shape,
    last_eruption_years: f64,
    center: Point,
    /// Radii along and across `bearing`, in metres.
    radii: [f64; 2],
    bearing: f64,
}

impl Outline {
    fn of(dom: &VolcanicDomain, center: Point) -> Self {
        Self {
            shape: dom.shape,
            last_eruption_years: dom.last_eruption_years,
            center,
            radii: [dom.radius_m * dom.elongation, dom.radius_m],
            bearing: dom.bearing_rad,
        }
    }
}

/// What a landform's shape erupted or collapsed as, where it is volcanic.
fn vent(shape: Shape) -> Option<Vent> {
    match shape {
        Shape::ShieldVolcano => Some(Vent::Shield),
        Shape::Volcano | Shape::Seamount => Some(Vent::Stratocone),
        Shape::Caldera => Some(Vent::Caldera),
        Shape::CinderCone => Some(Vent::ScoriaCone),
        Shape::Crater => Some(Vent::Pit),
        _ => None,
    }
}

impl Footprints {
    #[cfg(test)]
    fn draw(&self, draws: Chance, outline: &Outline) -> Geometry {
        self.draw_with_form(draws, outline).1
    }

    /// The footprint of an edifice on `outline`, shaped by a form `draws` picks for it.
    fn draw_with_form(
        &self,
        draws: Chance,
        outline: &Outline,
    ) -> (Option<EdificeForm>, Geometry, f64) {
        let [rx, ry] = outline.radii;
        let ring = oval(
            outline.center,
            (rx, ry),
            outline.bearing,
            (self.finest_m / 2.).max(4.),
        );
        self.shaped(ring, outline, draws)
    }

    /// A landform's own outline shaped as its footprint; an authored one stays as drawn.
    fn of_form(&self, f: &Form, last_eruption_years: f64) -> Geometry {
        if let Some(Framework::Edifice {
            outline: Some(existing),
            ..
        }) = &f.framework
        {
            return existing.clone();
        }
        self.of_form_with_profile(f, last_eruption_years).1
    }

    fn of_form_with_profile(
        &self,
        f: &Form,
        last_eruption_years: f64,
    ) -> (Option<EdificeForm>, Geometry, f64) {
        let outline = f.geometry();
        let coarsest_m = f.length.min(f.width);
        if f.pinned {
            return (None, outline, coarsest_m);
        }
        let Some(ring) = polygons(&outline)
            .ok()
            .and_then(|p| p.first())
            .and_then(|p| p.first())
        else {
            return (None, outline, coarsest_m);
        };
        let mut ring: Vec<Point> = ring.iter().map(|&p| xy(p)).collect();
        if ring.len() > 1 && ring.first() == ring.last() {
            ring.pop();
        }
        if signed_area(&ring) < 0. {
            ring.reverse();
        }
        let outline = Outline {
            shape: f.kind,
            last_eruption_years,
            center: f.center,
            radii: [f.length, f.width],
            bearing: f.bearing,
        };
        self.shaped(
            ring,
            &outline,
            Chance::for_seed(self.seed, "volcanic.footprint").about(&f.id.to_bytes()),
        )
    }

    /// `ring`, drawn about `outline`, shaped by the form `draws` picks for it.
    fn shaped(
        &self,
        ring: Vec<Point>,
        outline: &Outline,
        draws: Chance,
    ) -> (Option<EdificeForm>, Geometry, f64) {
        let [a, b] = outline.radii;
        let coarsest_m = a.min(b);
        let Some(vent) = vent(outline.shape) else {
            let mut closed: Vec<Position> = ring.into_iter().map(Position::XY).collect();
            if let Some(&first) = closed.first() {
                closed.push(first);
            }
            return (
                None,
                Geometry::Polygon {
                    coordinates: vec![closed],
                },
                coarsest_m,
            );
        };
        let ground = EdificeGround {
            vent,
            elongation: a.max(b) / a.min(b).max(f64::MIN_POSITIVE),
            last_eruption_years: outline.last_eruption_years,
        };
        let (ef, geom) = footprint_with_form(
            ring,
            &Footing {
                ground: &ground,
                bearing: outline.bearing,
                finest_m: self.finest_m.max(coarsest_m / 48.).max(4.),
                coarsest_m,
                draws,
            },
        );
        (ef, geom, coarsest_m)
    }
}

fn signed_area(points: &[Point]) -> f64 {
    let n = points.len();
    (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        resolution::Presences,
        spatial::{Graph, Node},
        structure::Province,
    };
    use atlas_spatial::geometry::NativeGeos;

    /// A map of `frame` whose finest reading is `finest_m`.
    fn map_of(frame: Bounds, finest_m: f64) -> ScaleContext {
        ScaleContext::from_lengths(frame, finest_m, 1, false, true)
    }

    /// The rifts of a province over `frame`: three across and three up it, meeting in nine
    /// junctions, so no ground is far from one.
    fn rift_net(frame: Bounds) -> Graph<Corridor> {
        let at = |i: usize, j: usize| Node {
            id: Id::from_name(&format!("rift-node-{i}-{j}")),
            position: [
                frame.0 + (frame.2 - frame.0) * i as f64 / 4.,
                frame.1 + (frame.3 - frame.1) * j as f64 / 4.,
            ],
        };
        let mut rifts = Graph::default();
        for line in 1..4 {
            for step in 0..4 {
                rifts.connect(at(step, line), at(step + 1, line), Corridor::Rift);
                rifts.connect(at(line, step), at(line, step + 1), Corridor::Rift);
            }
        }
        rifts
    }

    fn volcanic_province(frame: Bounds, corridors: Graph<Corridor>) -> Structure {
        Structure {
            provinces: vec![Arc::new(Province {
                pinned: false,
                id: Id::from_name("fire-province"),
                parent: Id::NIL,
                geometry: atlas_map::regions::rectangle(frame),
                center: [0.5 * (frame.0 + frame.2), 0.5 * (frame.1 + frame.3)],
                crust: Crust::Volcanic,
                bearing: 0.,
                length: frame.2 - frame.0,
                corridors,
            })],
            belts: vec![],
        }
    }

    fn on<'a>(
        k: &'a NativeGeos,
        structure: &'a Structure,
        parent: Option<&'a SubjectSet<VolcanicDomain>>,
        scale: ScaleContext,
    ) -> VolcanicContext<'a> {
        VolcanicContext {
            kernel: k,
            structure,
            coasts: None,
            boundary: None,
            parent,
            scale,
            seed: 19,
            controls: FormControls::default(),
        }
    }

    fn is_part(subject: &Subject<VolcanicDomain>) -> bool {
        subject
            .relations
            .iter()
            .any(|r| matches!(r, SemanticRelation::PartOf { .. }))
    }

    /// The centres a map holds: its individuals that are not parts of another.
    fn centres(forms: &Landforms) -> Vec<Subject<VolcanicDomain>> {
        forms
            .volcanic_subjects()
            .into_iter()
            .filter(|s| !s.is_distribution() && !is_part(s))
            .collect()
    }

    fn great_centre(id: Id, kind: Shape, center: Point, radius_m: f64) -> Arc<Form> {
        let form = sculpt_edifice_form(&EdificeProfile {
            id,
            center,
            kind,
            radius_m,
            elongation: 1.12,
            height_m: 0.16 * radius_m,
            bearing_rad: 0.25,
            asymmetry: 0.15,
            flat_floor_share: 0.45,
            wall_steepness: 0.65,
            polarity: 1.0,
            last_eruption_years: 350.,
            pinned: false,
        })
        .unwrap()
        .unwrap();
        Arc::new(form)
    }

    fn off_every_rift(structure: &Structure, p: Point) -> bool {
        let province = &structure.provinces[0];
        !province.corridors.edges.iter().any(|edge| {
            let (a, b) = (
                province.corridors.nodes[&edge.from],
                province.corridors.nodes[&edge.to],
            );
            let line = Geometry::LineString {
                coordinates: vec![Position::XY(a), Position::XY(b)],
            };
            project_onto_line(&line, p).is_some_and(|(_, _, off)| off <= 1.)
        })
    }

    #[test]
    fn a_belt_places_its_centres_on_its_fractures_and_a_spent_belt_places_none() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 120_000., 120_000.);
        let structure = volcanic_province(frame, rift_net(frame));
        let scale = map_of(frame, 1_000.);

        let mut open = Landforms::default();
        open.resolve_volcanics(on(&k, &structure, None, scale))
            .unwrap();
        let belt = open
            .volcanic_subjects()
            .into_iter()
            .find(|s| s.is_distribution())
            .expect("the province holds an open belt");
        let budget = belt.roles.distribution.as_ref().unwrap().budget;
        let placed = centres(&open);
        assert!(
            placed.len() >= 3,
            "the belt placed {} centres",
            placed.len()
        );
        let ground: f64 = placed.iter().map(|s| s.domain.ground_km2()).sum();
        assert!(
            ground <= budget,
            "centres stand on {ground:.0} of {budget:.0} km²"
        );
        let astray = placed
            .iter()
            .filter(|s| off_every_rift(&structure, s.locus_point()))
            .count();
        assert!(
            2 * astray < placed.len(),
            "{astray} of {} centres stand off every rift",
            placed.len()
        );
        // Every centre the map drew has its landform, once.
        for centre in &placed {
            assert_eq!(
                open.forms
                    .iter()
                    .filter(|f| f.id == centre.place_id)
                    .count(),
                1
            );
        }

        // Two great calderas already stand on more ground than the belt holds.
        let giants = vec![
            great_centre(
                Id::from_name("giant-1"),
                Shape::Caldera,
                [25_000., 25_000.],
                10_000.,
            ),
            great_centre(
                Id::from_name("giant-2"),
                Shape::Caldera,
                [95_000., 25_000.],
                10_000.,
            ),
        ];
        let mut spent = Landforms {
            forms: giants,
            ..Default::default()
        };
        spent
            .resolve_volcanics(on(&k, &structure, None, scale))
            .unwrap();
        let belt = spent
            .volcanic_subjects()
            .into_iter()
            .find(|s| s.is_distribution())
            .unwrap();
        assert!(belt.roles.distribution.as_ref().unwrap().open_budget() <= 0.);
        assert_eq!(
            centres(&spent).len(),
            2,
            "a belt whose ground its giants already hold places no further centre"
        );
    }

    #[test]
    fn a_finer_map_keeps_the_coarse_maps_centres_where_they_stand_and_adds_lesser_ones() {
        let k = NativeGeos::new(0.01).unwrap();
        // A province on a map of the country about it, then a map of part of the province.
        let province = Bounds(0., 0., 600_000., 600_000.);
        let country = Bounds(-450_000., -450_000., 1_050_000., 1_050_000.);
        let frame = Bounds(100_000., 100_000., 500_000., 500_000.);
        let structure = volcanic_province(province, rift_net(province));

        let mut coarse = Landforms::default();
        coarse
            .resolve_volcanics(on(&k, &structure, None, map_of(country, 4_000.)))
            .unwrap();
        let first: Vec<_> = centres(&coarse)
            .into_iter()
            .filter(|s| contains(frame, s.locus_point()))
            .collect();
        assert!(
            !first.is_empty(),
            "the map of the country shows the belt's great centres"
        );

        // The finer map starts, as a refined map does, from the coarse map's landforms and set.
        let mut fine = Landforms {
            forms: coarse.forms.clone(),
            ..Default::default()
        };
        fine.resolve_volcanics(on(
            &k,
            &structure,
            Some(&coarse.volcanics),
            map_of(frame, 500.),
        ))
        .unwrap();
        let second: Vec<_> = centres(&fine)
            .into_iter()
            .filter(|s| contains(frame, s.locus_point()))
            .collect();
        assert!(
            second.len() > first.len(),
            "the finer map shows {} centres against {}",
            second.len(),
            first.len()
        );
        for before in &first {
            let after = second
                .iter()
                .find(|s| s.place_id == before.place_id)
                .expect("a centre the coarse map placed is still there");
            assert_eq!(after.locus_point(), before.locus_point());
            assert_eq!(after.domain.shape, before.domain.shape);
            assert_eq!(after.domain.radius_m, before.domain.radius_m);
        }
        let least_before = first
            .iter()
            .map(|s| s.domain.radius_m)
            .fold(f64::MAX, f64::min);
        let least_after = second
            .iter()
            .map(|s| s.domain.radius_m)
            .fold(f64::MAX, f64::min);
        assert!(least_after < least_before);
        // No landform is built twice, and the centres the coarse map built are not rebuilt.
        let mut ids: Vec<Id> = fine.forms.iter().map(|f| f.id).collect();
        ids.sort();
        let built = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), built);
        for form in &coarse.forms {
            assert!(fine.forms.iter().any(|f| Arc::ptr_eq(f, form)));
        }
    }

    #[test]
    fn a_great_centre_gains_its_interior_and_flank_vents_once_a_map_can_show_them() {
        let k = NativeGeos::new(0.01).unwrap();
        // The caldera on a map of the country about it, then on a map it fills a quarter of.
        let country = Bounds(-160_000., -160_000., 240_000., 240_000.);
        let frame = Bounds(0., 0., 80_000., 80_000.);
        let nothing = Structure {
            provinces: vec![],
            belts: vec![],
        };
        let whole = Id::from_name("old-caldera");
        let caldera = great_centre(whole, Shape::Caldera, [40_000., 40_000.], 10_000.);

        let mut coarse = Landforms {
            forms: vec![caldera.clone()],
            ..Default::default()
        };
        coarse
            .resolve_volcanics(on(&k, &nothing, None, map_of(country, 3_000.)))
            .unwrap();
        assert_eq!(
            coarse.volcanic_subjects().len(),
            1,
            "on a map of the country the caldera is too small a part of the sheet for its parts"
        );
        assert!(!coarse.volcanic_subject(whole).unwrap().decomposed);

        let mut fine = Landforms {
            forms: coarse.forms.clone(),
            ..Default::default()
        };
        fine.resolve_volcanics(on(
            &k,
            &nothing,
            Some(&coarse.volcanics),
            map_of(frame, 400.),
        ))
        .unwrap();
        assert!(fine.volcanic_subject(whole).unwrap().decomposed);
        let parts: Vec<_> = fine
            .volcanic_subjects()
            .into_iter()
            .filter(is_part)
            .collect();
        let zone_of = |s: &Subject<VolcanicDomain>| match s.anchor {
            CarrierAnchor::OnBody { host_id, zone, .. } if host_id == whole => Some(zone),
            _ => None,
        };
        assert_eq!(
            parts
                .iter()
                .filter(|s| zone_of(s) == Some(BodyZone::Interior))
                .count(),
            1,
            "a caldera holds one cone risen from its floor"
        );
        let vents: Vec<_> = parts
            .iter()
            .filter(|s| matches!(zone_of(s), Some(BodyZone::Rim | BodyZone::Flank)))
            .collect();
        assert!(
            vents.len() >= 2,
            "{} vents on its rim and flanks",
            vents.len()
        );
        for vent in &vents {
            let from_centre =
                (vent.locus_point()[0] - 40_000.).hypot(vent.locus_point()[1] - 40_000.);
            assert!(from_centre > SUMMIT_CLEAR_SHARE * 10_000.);
            assert!(vent.domain.radius_m < 0.15 * 10_000.);
        }
        // Each part the map can draw has its landform; the caldera's own is not built again.
        assert_eq!(fine.forms.iter().filter(|f| f.id == whole).count(), 1);
        for part in &parts {
            assert!(fine.forms.iter().any(|f| f.id == part.place_id));
        }

        // A still finer map does not part it a second time.
        let mut finest = Landforms {
            forms: fine.forms.clone(),
            ..Default::default()
        };
        finest
            .resolve_volcanics(on(&k, &nothing, Some(&fine.volcanics), map_of(frame, 100.)))
            .unwrap();
        let again = finest
            .volcanic_subjects()
            .into_iter()
            .filter(is_part)
            .count();
        assert_eq!(again, parts.len());
        assert_eq!(finest.forms.len(), fine.forms.len());
    }

    #[test]
    fn a_volcano_beyond_the_map_warms_ground_on_it_further_along_its_fracture_than_across() {
        use crate::{
            hydrology::{
                Domain, HydroClimate, Outlet, OutletKind, Reach, Site, WaterControls, WaterNetwork,
            },
            store::{products::geology_climate, MemoryStore},
        };
        use atlas_publication::identity::Lineage;
        let k = NativeGeos::new(0.01).unwrap();
        let volcano_id = Id::from_name("off-map-fire-peak");
        let centre = [-10_000., 5_000.];
        let volcano = great_centre(volcano_id, Shape::Caldera, centre, 16_000.);
        let world_frame = Bounds(-60_000., -60_000., 60_000., 60_000.);
        let nothing = Structure {
            provinces: vec![],
            belts: vec![],
        };
        let mut world = Landforms {
            forms: vec![volcano],
            ..Default::default()
        };
        world
            .resolve_volcanics(on(&k, &nothing, None, map_of(world_frame, 2_000.)))
            .unwrap();

        // Its heat reaches 35 km along its fracture and not 35 km across it.
        let seen = Presences::gather([world.volcanics.presences(FamilyKey::Volcanics).unwrap()]);
        let strike: f64 = world
            .volcanic_subject(volcano_id)
            .unwrap()
            .domain
            .bearing_rad;
        let off = |along: f64, across: f64| {
            [
                centre[0] + along * strike.cos() - across * strike.sin(),
                centre[1] + along * strike.sin() + across * strike.cos(),
            ]
        };
        let warm = |p: Point| seen.strongest(&k, EffectMedium::Heat, p).unwrap();
        assert_eq!(
            warm(off(35_000., 0.)).map(|(from, _)| from),
            Some(volcano_id)
        );
        assert_eq!(warm(off(0., 35_000.)), None);

        // A map east of the volcano and of its ground still loads it, by its heat.
        let store = Arc::new(MemoryStore::default());
        let key = "m/products/landforms/r1.avpk";
        geology_climate::write_landforms(store.as_ref(), key, &world).unwrap();
        let child_frame = Bounds(10_000., 0., 25_000., 10_000.);
        let sliced = geology_climate::load_landforms(store, key.into(), Some(child_frame)).unwrap();
        let reaching = std::rc::Rc::new(Presences::gather([sliced
            .volcanics
            .presences(FamilyKey::Volcanics)
            .unwrap()]));
        let (cause, heat) = reaching
            .strongest(&k, EffectMedium::Heat, [12_000., 5_000.])
            .unwrap()
            .expect("the map loads the volcano beyond its edge by its heat");
        assert_eq!(cause, volcano_id);
        assert!(heat > 0.25);

        // A spring on that warm ground is a thermal spring, and says which volcano warms it.
        let mut net = WaterNetwork {
            reaches: vec![Reach {
                id: Id::from_name("thermal-creek"),
                pinned: false,
                geometry: Geometry::LineString {
                    coordinates: vec![
                        Position::XY([12_000., 5_000.]),
                        Position::XY([15_000., 5_000.]),
                    ],
                },
                downstream: None,
                outlet: Outlet {
                    id: Id::from_name("out"),
                    kind: OutletKind::External,
                    position: [15_000., 5_000.],
                },
                contributing_area_m2: 1e6,
                runoff_m3_s: 2.,
                perennial: true,
                width_m: 6.,
                depth_m: 0.8,
                stages_m: [200., 180.],
                slope: 0.006,
                metric: false,
            }],
            ..Default::default()
        };
        let dom = Domain {
            kernel: &k,
            bounds: child_frame,
            outline: atlas_map::regions::rectangle(child_frame),
            spacing: 250.,
            adaptive: 1,
            scale: crate::scale::ScaleContext::from_lengths(child_frame, 250., 1, false, true),
            lineage: Lineage::of_world(9).refined(b"thermal-child"),
            detail: crate::hydrology::Detail::Region,
            wrap: None,
            protected: vec![],
            coast_distance: None,
            bed_height: None,
            fine_height: None,
            presences: reaching,
            sample: Box::new(|_| {
                Ok(Site {
                    height: 200.,
                    coast: 20_000.,
                    inland_sea: false,
                    permeability: 0.50,
                    hardness: 0.6,
                    crater: false,
                    climate: HydroClimate {
                        temperature_c: 10.,
                        seasonal_range_c: 8.,
                        rainfall_mm_year: 900.,
                        ..Default::default()
                    },
                    ..Site::default()
                })
            }),
        };
        net.reach_forms(&dom, &WaterControls::default(), 0, None)
            .unwrap();
        let spring = net
            .landforms
            .iter()
            .find(|f| f.kind == "spring")
            .expect("a spring rises on the warm ground");
        assert_eq!(
            spring.attributes.get("thermal").and_then(|v| v.as_bool()),
            Some(true)
        );
        assert!(spring
            .subject
            .relations
            .contains(&SemanticRelation::ManifestationOf { cause: volcano_id }));
    }

    #[test]
    fn parasitic_cinder_cone_and_summit_crater_visibly_deform_host_volcano_elevation() {
        use crate::{
            continents::{Continents, LandOrigin, Landmass},
            elevation::Terrain,
            structure::Province,
        };
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 60_000., 60_000.);
        let host_id = Id::from_name("active-stratovolcano");
        let host = Arc::new(
            sculpt_edifice_form(&EdificeProfile {
                id: host_id,
                center: [30_000., 30_000.],
                kind: Shape::Volcano,
                radius_m: 14_000.,
                elongation: 1.08,
                height_m: 2_400.,
                bearing_rad: 0.,
                asymmetry: 0.08,
                flat_floor_share: 0.10,
                wall_steepness: 0.65,
                polarity: 1.0,
                last_eruption_years: 300.,
                pinned: false,
            })
            .unwrap()
            .unwrap(),
        );
        let cone_center = [41_000., 30_000.];
        let cone = Arc::new(
            sculpt_sub_edifice_form(&EdificeProfile {
                id: Id::from_name("flank-scoria-cone"),
                center: cone_center,
                kind: Shape::CinderCone,
                radius_m: 1_400.,
                elongation: 1.15,
                height_m: 520.,
                bearing_rad: 0.,
                asymmetry: 0.15,
                flat_floor_share: 0.16,
                wall_steepness: 0.72,
                polarity: 1.0,
                last_eruption_years: 200.,
                pinned: false,
            })
            .unwrap()
            .unwrap(),
        );
        let crater = Arc::new(
            sculpt_sub_edifice_form(&EdificeProfile {
                id: Id::from_name("summit-crater"),
                center: [30_000., 30_000.],
                kind: Shape::Crater,
                radius_m: 2_000.,
                elongation: 1.05,
                height_m: 550.,
                bearing_rad: 0.,
                asymmetry: 0.10,
                flat_floor_share: 0.42,
                wall_steepness: 0.78,
                polarity: -1.0,
                last_eruption_years: 200.,
                pinned: false,
            })
            .unwrap()
            .unwrap(),
        );

        let land = Arc::new(Continents {
            land: vec![Arc::new(Landmass {
                id: Id::from_name("island"),
                origin: LandOrigin::Continental,
                geometry: atlas_map::regions::rectangle(Bounds(
                    -20_000., -20_000., 80_000., 80_000.,
                )),
                pinned: false,
                reaches: Vec::new(),
            })],
            ..Default::default()
        });
        let structure = Arc::new(Structure {
            provinces: vec![Arc::new(Province {
                pinned: false,
                id: Id::from_name("volc-prov"),
                parent: Id::NIL,
                geometry: atlas_map::regions::rectangle(Bounds(
                    -20_000., -20_000., 80_000., 80_000.,
                )),
                center: [30_000., 30_000.],
                crust: Crust::Volcanic,
                bearing: 0.,
                length: 80_000.,
                corridors: Graph::default(),
            })],
            belts: vec![],
        });
        let make_terrain = |forms: Vec<Arc<Form>>| Terrain {
            earthworks: vec![],
            belt_width: None,
            wavelength: 60_000.,
            sampling_metres: Some(120.),
            adaptive_multiplier: Some(1),
            geography: None,
            constructed: true,
            local: false,
            frame,
            footprint: None,
            seed: 42,
            roughness: 0.1,
            continents: land.clone(),
            structure: structure.clone(),
            forms: Arc::new(Landforms {
                forms,
                ..Default::default()
            }),
            anchors: vec![],
            grades: vec![],
            ..Terrain::default()
        };

        let host_only = make_terrain(vec![host.clone()]);
        let with_parts = make_terrain(vec![host, cone, crater]);
        let ev_host = host_only.evaluator(&k).unwrap();
        let ev_parts = with_parts.evaluator(&k).unwrap();

        // 1. Flank cinder cone must rise clearly ABOVE the host volcano flank (never swallowed by max!).
        let flank_without = ev_host.height([41_000., 30_350.], 40.).unwrap();
        let flank_with_rim = ev_parts.height([41_000., 30_350.], 40.).unwrap();
        assert!(
            flank_with_rim - flank_without > 180.,
            "parasitic flank cone rim must rise >180 m above host flank slope (host={flank_without:.0}, with_cone={flank_with_rim:.0})"
        );
        // 2. Summit collapse crater must carve a deep crater bowl into the stratovolcano peak!
        let peak_without = ev_host.height([30_000., 30_000.], 40.).unwrap();
        let peak_with_crater = ev_parts.height([30_000., 30_000.], 40.).unwrap();
        assert!(
            peak_without - peak_with_crater > 200.,
            "summit crater must carve >200 m into host volcano peak (without={peak_without:.0}, with_crater={peak_with_crater:.0})"
        );
    }

    fn vent_domain(shape: Shape, radius_m: f64, elongation: f64) -> VolcanicDomain {
        VolcanicDomain {
            shape,
            radius_m,
            elongation,
            height_m: 600.,
            bearing_rad: 0.4,
            asymmetry: 0.,
            flat_floor_share: 0.2,
            wall_steepness: 0.6,
            polarity: 1.,
            last_eruption_years: 3_000.,
            thermal_power: 0.5,
        }
    }

    /// Each point of `g`'s outer ring as a share of the oval's radius in its direction.
    fn oval_shares(g: &Geometry, dom: &VolcanicDomain) -> Vec<f64> {
        let (s, c) = dom.bearing_rad.sin_cos();
        polygons(g).unwrap()[0][0]
            .iter()
            .map(|&p| {
                let [x, y] = xy(p);
                let (along, across) = (c * x + s * y, -s * x + c * y);
                (along / (dom.radius_m * dom.elongation)).hypot(across / dom.radius_m)
            })
            .collect()
    }

    /// A vent's footprint is its oval shaped by the form drawn for it: it wanders from the
    /// oval at lengths below the vent's radius, is drawn again the same for the same vent,
    /// and stays an oval where the map's finest length leaves nothing to shape.
    #[test]
    fn vent_footprints_take_an_edifice_form_instead_of_an_oval() {
        let fine = Footprints {
            seed: 3,
            finest_m: 40.,
        };
        let draws = || Chance::for_seed(3, "test vent").about(b"one");
        for shape in [Shape::Volcano, Shape::CinderCone, Shape::Crater] {
            let dom = vent_domain(shape, 2_500., 1.2);
            let g = fine.draw(draws(), &Outline::of(&dom, [0., 0.]));
            let shares = oval_shares(&g, &dom);
            let mean = shares.iter().sum::<f64>() / shares.len() as f64;
            let sd = (shares.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / shares.len() as f64)
                .sqrt();
            assert!(sd > 0.02, "{shape:?} footprint is still an oval: {sd:.3}");
            assert!(
                (0.7..1.3).contains(&mean),
                "{shape:?} footprint left its oval: {mean:.2}"
            );
            assert_eq!(g, fine.draw(draws(), &Outline::of(&dom, [0., 0.])));
        }
        let coarse = Footprints {
            seed: 3,
            finest_m: 2_000.,
        };
        let dom = vent_domain(Shape::Volcano, 2_500., 1.2);
        let g = coarse.draw(draws(), &Outline::of(&dom, [0., 0.]));
        assert!(oval_shares(&g, &dom).iter().all(|s| (s - 1.).abs() < 1e-6));
    }

    /// A generated edifice's body is its outline shaped; an authored one keeps its outline.
    #[test]
    fn root_bodies_are_shaped_unless_authored() {
        let k = NativeGeos::new(0.01).unwrap();
        let nothing = Structure {
            provinces: vec![],
            belts: vec![],
        };
        let ctx = VolcanicContext {
            kernel: &k,
            structure: &nothing,
            coasts: None,
            boundary: None,
            parent: None,
            scale: map_of(Bounds(-40_000., -40_000., 40_000., 40_000.), 200.),
            seed: 5,
            controls: FormControls::default(),
        };
        let family = Volcanics::new(&ctx);
        let form = great_centre(
            Id::from_name("shaped-caldera"),
            Shape::Caldera,
            [0., 0.],
            12_000.,
        );
        let body = |f: &Form| family.known(f).unwrap().roles.body.unwrap().geometry;
        assert_ne!(body(&form), form.geometry());
        let mut pinned = (*form).clone();
        pinned.pinned = true;
        assert_eq!(body(&pinned), pinned.geometry());
    }
}
