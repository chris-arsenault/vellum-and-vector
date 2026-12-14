//! Edifice forms: the kinds of footprint a volcano can stand on, each with the character
//! its outline is shaped by (ADR 0027, ADR 0032).
//!
//! A volcano's footprint is drawn as an oval about its vent, round below its own radius.
//! The edifice form shapes every length below that radius with the generic shaper, as a
//! rim form shapes a plateau's edge. The outline keeps the ground that stands on its left:
//! an edifice for a cone or shield, the surrounding ground for a collapse pit. Inlets cut
//! into what stands (gullies, collapse scallops), capes reach out from it (lava flows,
//! lahar fans), and bodies stand apart on the other side (debris-avalanche hummocks,
//! slump blocks, vents along a fissure).
use crate::chance::Chance;
use crate::figures::{k, ramp, Figured, IslandFigures, Knot, MotifFigures, RoughnessFigures};
use crate::figures::{NONE, ONE};
use crate::spatial::Point;
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_chance::profile::{shape, Course, Realization, Setting, Stretch, Variation};
use atlas_map::{Geometry, Position};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A kind of volcanic footprint.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum EdificeForm {
    LobateShield,
    GulliedCone,
    CollapseScalloped,
    FissureRow,
    ScoriaCone,
}
impl EdificeForm {
    pub const ALL: [Self; 5] = [
        Self::LobateShield,
        Self::GulliedCone,
        Self::CollapseScalloped,
        Self::FissureRow,
        Self::ScoriaCone,
    ];
}

/// What erupted or collapsed at a vent: the edifice whose footprint is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Vent {
    /// A broad low dome of fluid basalt flows.
    Shield,
    /// A steep cone of lava, ash and lahar deposits.
    Stratocone,
    /// An edifice whose summit has collapsed into a caldera.
    Caldera,
    /// A small cone of scoria about a single vent.
    ScoriaCone,
    /// A hollow: a summit crater or pit; its outline bounds the hollow.
    Pit,
}

/// How each vent weighs a form.
#[derive(Debug, Serialize, JsonSchema)]
pub struct VentFavour {
    pub shield: f64,
    pub stratocone: f64,
    pub caldera: f64,
    pub scoria_cone: f64,
    pub pit: f64,
}

/// The causes that favour a form.
#[derive(Debug, Serialize, JsonSchema)]
pub struct EdificeFavour {
    pub vent: VentFavour,
    /// Weight by the footprint's length over its width: a fissure feeds a long edifice.
    pub elongation: &'static [Knot],
    /// Weight by the years since the vent last erupted: fresh flows keep their lobes,
    /// and time cuts gullies into every cone.
    pub age: &'static [Knot],
}

/// One [`EdificeForm`] of [`EDIFICE_FORMS`].
#[derive(Debug, Serialize, JsonSchema)]
pub struct EdificeFormFacts {
    #[serde(flatten)]
    pub entry: Entry<EdificeForm>,
    pub roughness: RoughnessFigures,
    pub inlets: MotifFigures,
    pub capes: MotifFigures,
    /// What stands apart beyond the outline.
    pub outliers: IslandFigures,
    /// Spread of the log of one footprint's traits about the form's figures.
    pub spread: f64,
    /// From nought to one: how far a footprint's traits rise and fall together.
    pub coupling: f64,
    pub favour: EdificeFavour,
    /// Where the figures were read from.
    pub teachers: &'static str,
}

impl CatalogueItem for EdificeFormFacts {
    type Key = EdificeForm;
    fn entry(&self) -> &Entry<EdificeForm> {
        &self.entry
    }
}
impl CatalogueKey for EdificeForm {
    type Item = EdificeFormFacts;
    fn catalogue() -> &'static Catalogue<EdificeFormFacts> {
        &EDIFICE_FORMS
    }
}
impl Closed for EdificeForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

/// What is known where a footprint is drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EdificeGround {
    pub vent: Vent,
    /// The footprint's length over its width.
    pub elongation: f64,
    /// Years since the vent last erupted.
    pub last_eruption_years: f64,
}
impl Inputs for EdificeGround {
    fn typical() -> Self {
        Self {
            vent: Vent::Stratocone,
            elongation: 1.1,
            last_eruption_years: 5_000.,
        }
    }
}

impl Figured for EdificeFormFacts {
    fn roughness(&self) -> &RoughnessFigures {
        &self.roughness
    }
    fn inlets(&self) -> &MotifFigures {
        &self.inlets
    }
    fn capes(&self) -> &MotifFigures {
        &self.capes
    }
    fn bodies(&self) -> &IslandFigures {
        &self.outliers
    }
    fn variation(&self) -> Variation {
        Variation {
            spread: self.spread,
            coupling: self.coupling,
        }
    }
}

impl Weighed<EdificeGround> for EdificeFormFacts {
    fn weight(&self, g: &EdificeGround) -> f64 {
        let f = &self.favour;
        let vent = match g.vent {
            Vent::Shield => f.vent.shield,
            Vent::Stratocone => f.vent.stratocone,
            Vent::Caldera => f.vent.caldera,
            Vent::ScoriaCone => f.vent.scoria_cone,
            Vent::Pit => f.vent.pit,
        };
        vent * ramp(f.elongation, g.elongation) * ramp(f.age, g.last_eruption_years)
    }
}

pub static EDIFICE_FORMS: Catalogue<EdificeFormFacts> = Catalogue {
    id: "edifice-form",
    name: "Volcanic footprints",
    about: "The kinds of footprint a volcano can stand on: how each is organised at every \
        length below the edifice's own size, and what favours it.",
    items: &[
        EdificeFormFacts {
            entry: Entry::new(EdificeForm::LobateShield, "Lobate flow-fed shield").about(
                "A shield grows by fluid basalt flows that spill from its rifts and summit \
                 and run out over the plain: its foot is a fringe of long sinuous flow \
                 tongues, each ending in rounded lobes, with narrow re-entrants of older \
                 ground between them.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[
                    k(125., 0.1486),
                    k(500., 0.1486),
                    k(2_000., 0.1486),
                    k(8_000., 0.1486),
                    k(16_000., 0.1486),
                    k(32_000., 0.0323),
                    k(128_000., 0.0415),
                    k(256_000., 0.0470),
                ],
                cusp: NONE,
                skew: NONE,
                patchiness: &[k(1., 0.4)],
                grain: ONE,
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[
                    k(125., 0.8879),
                    k(500., 0.3176),
                    k(2_000., 0.1078),
                    k(8_000., 0.0363),
                    k(16_000., 0.0210),
                    k(32_000., 0.0971),
                    k(128_000., 0.0459),
                    k(256_000., 0.0315),
                ],
                aspect: &[k(1., 1.2)],
                spread: &[k(1., 0.3)],
                taper: &[k(1., 0.3)],
                wander: &[k(1., 0.2)],
                lean: NONE,
                grain: NONE,
            },
            capes: MotifFigures {
                rate: &[
                    k(125., 0.1902),
                    k(500., 0.1218),
                    k(2_000., 0.0844),
                    k(8_000., 0.0440),
                    k(16_000., 0.0293),
                    k(32_000., 0.1111),
                    k(128_000., 0.0409),
                    k(256_000., 0.0248),
                ],
                aspect: &[k(300., 1.6), k(5_000., 2.4)],
                spread: &[k(1., 0.5)],
                taper: &[k(1., 0.9)],
                wander: &[k(1., 0.4)],
                lean: &[k(1., 0.15)],
                grain: NONE,
            },
            outliers: IslandFigures {
                rate: NONE,
                members: ONE,
                offset: ONE,
                spread: ONE,
                elongation: ONE,
                parallel: NONE,
                grain: NONE,
            },
            spread: 0.3,
            coupling: 0.6,
            favour: EdificeFavour {
                vent: VentFavour {
                    shield: 1.5,
                    stratocone: 0.3,
                    caldera: 0.4,
                    scoria_cone: 0.3,
                    pit: 0.,
                },
                elongation: &[k(1., 1.), k(2.5, 0.6)],
                age: &[k(10_000., 1.), k(1_000_000., 0.4)],
            },
            teachers: "Synthetic: flows spilling from the margin as runs of discs that wander \
                and fork near their tips, broad fields at the broadest lengths and single \
                lobes at the finest (shape_forms teach); written after the flow fields of \
                Mauna Loa, Kilauea and Piton de la Fournaise and the Icelandic lava shields; \
                rates and roughness fitted to it",
        },
        EdificeFormFacts {
            entry: Entry::new(EdificeForm::GulliedCone, "Radially gullied cone").about(
                "A steep cone of lava, ash and lahar deposits, near round, cut by narrowing \
                 gullies that run down its flanks; lahars spread low fans from \
                 their mouths, and a debris avalanche left hummocks beyond the foot.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[k(200., 0.12), k(20_000., 0.08)],
                cusp: &[k(1., 0.2)],
                skew: NONE,
                patchiness: &[k(1., 0.4)],
                grain: ONE,
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[k(200., 0.04), k(2_000., 0.15), k(20_000., 0.05)],
                aspect: &[k(200., 1.5), k(2_000., 2.5), k(10_000., 1.)],
                spread: &[k(1., 0.4)],
                taper: &[k(1., 0.25)],
                wander: &[k(1., 0.25)],
                lean: NONE,
                grain: NONE,
            },
            capes: MotifFigures {
                rate: &[k(300., 0.08), k(30_000., 0.06)],
                aspect: &[k(1., 0.6)],
                spread: &[k(1., 0.3)],
                taper: &[k(1., 1.)],
                wander: &[k(1., 0.1)],
                lean: NONE,
                grain: NONE,
            },
            outliers: IslandFigures {
                rate: &[k(300., 0.03), k(3_000., 0.02), k(30_000., 0.)],
                members: &[k(1., 3.)],
                offset: &[k(1., 1.)],
                spread: &[k(1., 1.5)],
                elongation: &[k(1., 1.4)],
                parallel: &[k(1., 0.2)],
                grain: NONE,
            },
            spread: 0.3,
            coupling: 0.5,
            favour: EdificeFavour {
                vent: VentFavour {
                    shield: 0.4,
                    stratocone: 1.2,
                    caldera: 0.8,
                    scoria_cone: 0.3,
                    pit: 0.,
                },
                elongation: &[k(1., 1.), k(2.5, 0.5)],
                age: &[k(1_000., 0.6), k(100_000., 1.), k(1_000_000., 1.6)],
            },
            teachers: "Synthetic: straight narrowing gullies cut back into the cone at \
                every length, a lahar fan spread from the mouth of some, and one sector \
                collapse with a hummock field beyond it at the broadest length (shape_forms \
                teach); written after Taranaki's ring plain, Mayon, Fuji and Mount St \
                Helens; figures written, as a fit to it spread its hummocks into a halo of \
                islets",
        },
        EdificeFormFacts {
            entry: Entry::new(EdificeForm::CollapseScalloped, "Collapse-scalloped rim").about(
                "Ground that collapsed into a hollow: the rim of a caldera or pit crater, or \
                 the flank of an old edifice that slid away, bitten by arcuate scallops \
                 meeting at sharp spurs, with slump blocks left standing below the wall.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[k(200., 0.02), k(20_000., 0.02)],
                cusp: &[k(1., 0.6)],
                skew: NONE,
                patchiness: &[k(1., 0.3)],
                grain: ONE,
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[k(300., 0.25), k(3_000., 0.3), k(30_000., 0.2)],
                aspect: &[k(1., 0.5)],
                spread: &[k(1., 0.3)],
                taper: &[k(1., 1.)],
                wander: &[k(1., 0.05)],
                lean: NONE,
                grain: NONE,
            },
            capes: MotifFigures {
                rate: &[k(300., 0.02), k(30_000., 0.02)],
                aspect: &[k(1., 0.8)],
                spread: &[k(1., 0.3)],
                taper: &[k(1., 0.8)],
                wander: &[k(1., 0.1)],
                lean: NONE,
                grain: NONE,
            },
            outliers: IslandFigures {
                rate: &[k(300., 0.05), k(3_000., 0.04), k(30_000., 0.01)],
                members: &[k(1., 1.5)],
                offset: &[k(1., 0.6)],
                spread: &[k(1., 0.6)],
                elongation: &[k(1., 2.5)],
                parallel: &[k(1., 0.9)],
                grain: NONE,
            },
            spread: 0.25,
            coupling: 0.5,
            favour: EdificeFavour {
                vent: VentFavour {
                    shield: 0.15,
                    stratocone: 0.15,
                    caldera: 0.4,
                    scoria_cone: 0.,
                    pit: 1.5,
                },
                elongation: ONE,
                age: ONE,
            },
            teachers: "Synthetic: arcs bitten from the wall, contiguous at the broadest \
                lengths and fewer at the finest, with slump blocks set down inside some \
                (shape_forms teach); written after Kilauea's caldera and pit craters, \
                Crater Lake, Aso and the giant landslide embayments of El Hierro; figures \
                written, as its shallow arcs do not read as inlets",
        },
        EdificeFormFacts {
            entry: Entry::new(EdificeForm::FissureRow, "Fissure row").about(
                "An edifice fed along a fissure: long, its sides beaded by the spatter \
                 ramparts and cones of the row and spilled by short flows, with en-echelon \
                 segments of the fissure standing apart along its trend.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[k(200., 0.03), k(20_000., 0.03)],
                cusp: &[k(1., 0.3)],
                skew: NONE,
                patchiness: &[k(1., 0.5)],
                grain: &[k(1., 3.)],
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[k(300., 0.06), k(30_000., 0.04)],
                aspect: &[k(1., 0.8)],
                spread: &[k(1., 0.3)],
                taper: &[k(1., 0.5)],
                wander: &[k(1., 0.1)],
                lean: NONE,
                grain: NONE,
            },
            capes: MotifFigures {
                rate: &[k(300., 0.15), k(3_000., 0.2), k(30_000., 0.1)],
                aspect: &[k(1., 0.7)],
                spread: &[k(1., 0.4)],
                taper: &[k(1., 1.)],
                wander: &[k(1., 0.2)],
                lean: NONE,
                grain: NONE,
            },
            outliers: IslandFigures {
                rate: &[k(300., 0.08), k(3_000., 0.06), k(30_000., 0.02)],
                members: &[k(1., 3.)],
                offset: &[k(1., 0.8)],
                spread: &[k(1., 1.5)],
                elongation: &[k(1., 2.5)],
                parallel: &[k(1., 0.9)],
                grain: &[k(1., 0.9)],
            },
            spread: 0.3,
            coupling: 0.5,
            favour: EdificeFavour {
                vent: VentFavour {
                    shield: 0.5,
                    stratocone: 0.3,
                    caldera: 0.2,
                    scoria_cone: 0.6,
                    pit: 0.2,
                },
                elongation: &[k(1., 0.), k(1.25, 0.5), k(2., 2.), k(3., 3.)],
                age: ONE,
            },
            teachers: "Synthetic: a margin along the fissure beaded by overlapping rampart \
                discs, short flows spilled across it, and en-echelon segments set beside it \
                along the trend (shape_forms teach); written after Laki, Eldgjá and the \
                Krafla fissure swarm; figures written, as a fit to it ran the finest roughness \
                away",
        },
        EdificeFormFacts {
            entry: Entry::new(EdificeForm::ScoriaCone, "Breached scoria cone").about(
                "A small cone of loose scoria standing at its angle of repose: a smooth, \
                 near-round foot, broken where a lava flow breached the cone and ran out \
                 as a long tongue lobed at its front.",
            ),
            roughness: RoughnessFigures {
                amplitude: &[k(200., 0.015), k(20_000., 0.015)],
                cusp: NONE,
                skew: NONE,
                patchiness: &[k(1., 0.3)],
                grain: ONE,
                facet: NONE,
                facets: &[],
            },
            inlets: MotifFigures {
                rate: &[k(1., 0.01)],
                aspect: &[k(1., 0.6)],
                spread: &[k(1., 0.3)],
                taper: &[k(1., 0.6)],
                wander: &[k(1., 0.1)],
                lean: NONE,
                grain: NONE,
            },
            capes: MotifFigures {
                rate: &[k(200., 0.02), k(2_000., 0.08), k(20_000., 0.1)],
                aspect: &[k(1., 3.5)],
                spread: &[k(1., 0.5)],
                taper: &[k(1., 0.9)],
                wander: &[k(1., 0.4)],
                lean: &[k(1., 0.2)],
                grain: NONE,
            },
            outliers: IslandFigures {
                rate: NONE,
                members: ONE,
                offset: ONE,
                spread: ONE,
                elongation: ONE,
                parallel: NONE,
                grain: NONE,
            },
            spread: 0.3,
            coupling: 0.5,
            favour: EdificeFavour {
                vent: VentFavour {
                    shield: 0.,
                    stratocone: 0.1,
                    caldera: 0.,
                    scoria_cone: 1.5,
                    pit: 0.,
                },
                elongation: &[k(1., 1.), k(2., 0.4)],
                age: &[k(10_000., 1.), k(1_000_000., 0.5)],
            },
            teachers: "Synthetic: a smooth margin with a long flow tongue at the broadest \
                lengths and a few lobes on its front at the finer (shape_forms teach); \
                written after Parícutin, Sunset Crater and the cones of the Chaîne des Puys; figures written, as a fit to it notched the \
                foot more than a gullied cone's",
        },
    ],
};

/// Where and how a footprint is shaped.
#[derive(Clone, Copy, Debug)]
pub struct Footing<'a> {
    pub ground: &'a EdificeGround,
    /// The bearing the edifice is long along, which its grain follows.
    pub bearing: f64,
    /// The finest length shaped, in metres.
    pub finest_m: f64,
    /// The longest length shaped: the footprint is its outline as given above it.
    pub coarsest_m: f64,
    /// The draws of this footprint, named for the edifice it belongs to.
    pub draws: Chance,
}

/// The footprint `ring` (anticlockwise, without its closing point) shaped by a form drawn
/// for its ground. Where no form weighs anything, or the band holds no length to shape,
/// the ring stands as given.
pub fn footprint(ring: Vec<Point>, at: &Footing<'_>) -> Geometry {
    footprint_with_form(ring, at).1
}

/// Like [`footprint`], also returning the drawn [`EdificeForm`].
pub fn footprint_with_form(ring: Vec<Point>, at: &Footing<'_>) -> (Option<EdificeForm>, Geometry) {
    let form = at
        .draws
        .about(b"form")
        .item(&EDIFICE_FORMS, [0., 0.], at.ground)
        .map(|item| item.entry.key);
    match form {
        Some(f) => (Some(f), shaped(ring, f, at)),
        None => (None, polygon(vec![close(ring)])),
    }
}

/// The footprint `ring` shaped by `form`.
pub fn shaped(mut ring: Vec<Point>, form: EdificeForm, at: &Footing<'_>) -> Geometry {
    // Shaping needs at least one octave between the finest length and the coarsest.
    if ring.len() < 3 || at.coarsest_m < 2. * at.finest_m {
        return polygon(vec![close(ring)]);
    }
    // A pit's outline keeps the ground around it on its left, so collapse bites into the
    // wall and what slumps is set down inside the hollow.
    let pit = at.ground.vent == Vent::Pit;
    if pit {
        ring.reverse();
    }
    let character = form.item().character(1.);
    let length = perimeter(&ring);
    let course = Course {
        points: ring,
        closed: true,
        stretches: vec![Stretch {
            from: 0.,
            to: length,
            character: &character,
            realization: Realization::new(at.draws.about(b"character")),
            grain: Some(at.bearing),
        }],
    };
    let setting = Setting {
        finest: at.finest_m,
        coarsest: at.coarsest_m,
        blend: at.coarsest_m,
        field: at.draws.about(b"field"),
    };
    let mut out = shape(&[course], &[], &setting);
    let mut outline = out.courses.pop().unwrap_or_default();
    if pit {
        // The hollow is the polygon; blocks standing in it are its holes.
        outline.reverse();
        let mut rings = vec![close(outline)];
        rings.extend(out.bodies.into_iter().map(|b| {
            let mut r = b.ring;
            r.reverse();
            close(r)
        }));
        return polygon(rings);
    }
    if out.bodies.is_empty() {
        return polygon(vec![close(outline)]);
    }
    let mut parts = vec![vec![close(outline)]];
    parts.extend(out.bodies.into_iter().map(|b| vec![close(b.ring)]));
    Geometry::MultiPolygon { coordinates: parts }
}

/// An oval `rx` by `ry` about `centre`, its `rx` axis along `bearing`, anticlockwise,
/// with points about `spacing` apart.
pub fn oval(centre: Point, (rx, ry): (f64, f64), bearing: f64, spacing: f64) -> Vec<Point> {
    let around = std::f64::consts::TAU * (0.5 * (rx * rx + ry * ry)).sqrt();
    let n = (around / spacing.max(f64::MIN_POSITIVE)).ceil().max(3.) as usize;
    let (s, c) = bearing.sin_cos();
    (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            let (lx, ly) = (rx * a.cos(), ry * a.sin());
            [centre[0] + c * lx - s * ly, centre[1] + s * lx + c * ly]
        })
        .collect()
}

fn polygon(rings: Vec<Vec<Position>>) -> Geometry {
    Geometry::Polygon { coordinates: rings }
}

fn close(points: Vec<Point>) -> Vec<Position> {
    let mut ring: Vec<Position> = points.into_iter().map(Position::XY).collect();
    if let Some(&first) = ring.first() {
        ring.push(first);
    }
    ring
}

fn perimeter(ring: &[Point]) -> f64 {
    let n = ring.len();
    (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            (b[0] - a[0]).hypot(b[1] - a[1])
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::continents::polygons;
    use crate::spatial::xy;
    use atlas_chance::profile::{describe, Shore};

    fn ground(vent: Vent, elongation: f64, last_eruption_years: f64) -> EdificeGround {
        EdificeGround {
            vent,
            elongation,
            last_eruption_years,
        }
    }

    #[test]
    fn each_vent_favours_its_own_footprint() {
        let w = |f: EdificeForm, g: &EdificeGround| f.item().weight(g);
        let best = |g: &EdificeGround| {
            EdificeForm::ALL
                .into_iter()
                .max_by(|a, b| w(*a, g).total_cmp(&w(*b, g)))
                .unwrap()
        };
        assert_eq!(
            best(&ground(Vent::Shield, 1.1, 500.)),
            EdificeForm::LobateShield
        );
        assert_eq!(
            best(&ground(Vent::Stratocone, 1.1, 50_000.)),
            EdificeForm::GulliedCone
        );
        assert_eq!(
            best(&ground(Vent::Pit, 1.05, 500.)),
            EdificeForm::CollapseScalloped
        );
        assert_eq!(
            best(&ground(Vent::ScoriaCone, 1.05, 500.)),
            EdificeForm::ScoriaCone
        );
        assert_eq!(
            best(&ground(Vent::ScoriaCone, 2.5, 500.)),
            EdificeForm::FissureRow
        );
        // A pit has no flanks to gully or flows to spill.
        assert_eq!(w(EdificeForm::GulliedCone, &ground(Vent::Pit, 1., 1.)), 0.);
        assert_eq!(w(EdificeForm::LobateShield, &ground(Vent::Pit, 1., 1.)), 0.);
        // Time cuts gullies into a shield too.
        let shield = |years| ground(Vent::Shield, 1.1, years);
        assert!(
            w(EdificeForm::GulliedCone, &shield(2e6)) / w(EdificeForm::LobateShield, &shield(2e6))
                > 3. * w(EdificeForm::GulliedCone, &shield(500.))
                    / w(EdificeForm::LobateShield, &shield(500.))
        );
    }

    const R: f64 = 8_000.;

    fn footing(vent: Vent) -> (EdificeGround, f64) {
        (ground(vent, 1., 5_000.), 0.)
    }

    fn shape_as(form: EdificeForm, vent: Vent, seed: i32) -> Geometry {
        let (g, bearing) = footing(vent);
        let at = Footing {
            ground: &g,
            bearing,
            finest_m: 100.,
            coarsest_m: R,
            draws: Chance::named(seed, "edifice-form.test"),
        };
        shaped(oval([0., 0.], (R, R), 0., 50.), form, &at)
    }

    fn outer(g: &Geometry) -> Vec<Point> {
        polygons(g).unwrap()[0][0].iter().map(|&p| xy(p)).collect()
    }

    fn area(ring: &[Point]) -> f64 {
        let n = ring.len();
        0.5 * (0..n)
            .map(|i| {
                let (a, b) = (ring[i], ring[(i + 1) % n]);
                a[0] * b[1] - b[0] * a[1]
            })
            .sum::<f64>()
    }

    fn spread_of_radius(ring: &[Point]) -> f64 {
        let r: Vec<f64> = ring.iter().map(|p| p[0].hypot(p[1])).collect();
        let mean = r.iter().sum::<f64>() / r.len() as f64;
        (r.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / r.len() as f64).sqrt() / mean
    }

    /// Inlets and capes per km of a footprint's outline, read with the standing ground on
    /// its left, at rulers from a sixteenth to a quarter of its radius. The ring is read as
    /// two open halves: read whole, its own closure is one loop about the footprint that
    /// hides every feature of its kind inside it.
    fn runs(g: &Geometry, vent: Vent) -> (f64, f64) {
        let mut ring = outer(g);
        if vent == Vent::Pit {
            ring.reverse();
        }
        ring.push(ring[0]);
        let half = ring.len() / 2;
        let rulers: Vec<f64> = (0..3).map(|i| R / 16. * f64::from(1 << i)).collect();
        let d = describe(
            &Shore {
                courses: vec![ring[..=half].to_vec(), ring[half..].to_vec()],
                rings: vec![],
            },
            &rulers,
        );
        d.bands.iter().fold((0., 0.), |(i, c), b| {
            (i + b.inlets.per_km, c + b.capes.per_km)
        })
    }

    /// A shaped footprint keeps its place and size but loses the oval, and each form
    /// organises it its own way: gullies and collapse scallops cut into what stands more
    /// often than a scoria cone's smooth foot is cut, a shield's flows break its foot far
    /// more than a scoria cone's and reach out more often than a cone's fans do, and a
    /// pit's slump blocks stand in it as holes.
    #[test]
    fn a_footprint_takes_its_forms_organisation() {
        let mean = |form, vent| {
            let all: Vec<(f64, f64)> = (1..=3)
                .map(|s| runs(&shape_as(form, vent, s), vent))
                .collect();
            let n = all.len() as f64;
            (
                all.iter().map(|r| r.0).sum::<f64>() / n,
                all.iter().map(|r| r.1).sum::<f64>() / n,
            )
        };
        let gullied = mean(EdificeForm::GulliedCone, Vent::Stratocone);
        let scalloped = mean(EdificeForm::CollapseScalloped, Vent::Pit);
        let scoria = mean(EdificeForm::ScoriaCone, Vent::ScoriaCone);
        let shield = mean(EdificeForm::LobateShield, Vent::Shield);
        assert!(
            gullied.0 > 1.3 * scoria.0,
            "gullied {gullied:?}, scoria {scoria:?}"
        );
        assert!(
            scalloped.0 > 1.6 * scoria.0,
            "scalloped {scalloped:?}, scoria {scoria:?}"
        );
        assert!(
            shield.0 > 2. * scoria.0 && shield.1 > 2. * scoria.1,
            "shield {shield:?}, scoria {scoria:?}"
        );
        assert!(
            shield.1 > 1.5 * gullied.1,
            "shield {shield:?}, gullied {gullied:?}"
        );
        for (form, vent) in [
            (EdificeForm::GulliedCone, Vent::Stratocone),
            (EdificeForm::CollapseScalloped, Vent::Pit),
        ] {
            let ring = outer(&shape_as(form, vent, 1));
            // Still a footprint about its vent, not a new shape.
            assert!(spread_of_radius(&ring) < 0.35, "{form:?}");
            let r = (area(&ring).abs() / std::f64::consts::PI).sqrt();
            assert!(r > 0.6 * R && r < 1.4 * R, "{form:?} radius {r:.0} m");
        }
        let pit = shape_as(EdificeForm::CollapseScalloped, Vent::Pit, 1);
        let Geometry::Polygon { coordinates } = &pit else {
            panic!("a pit is one polygon");
        };
        // The hollow runs anticlockwise; any block in it is a clockwise hole.
        assert!(area(&outer(&pit)) > 0.);
        for hole in &coordinates[1..] {
            let h: Vec<Point> = hole.iter().map(|&p| xy(p)).collect();
            assert!(area(&h) < 0.);
        }
    }

    #[test]
    fn a_footprint_too_small_to_shape_stays_as_drawn() {
        let g = ground(Vent::Stratocone, 1., 1.);
        let at = Footing {
            ground: &g,
            bearing: 0.,
            finest_m: 1_000.,
            coarsest_m: 1_500.,
            draws: Chance::named(1, "edifice-form.test"),
        };
        let ring = oval([0., 0.], (1_500., 1_500.), 0., 500.);
        let n = ring.len();
        assert_eq!(outer(&footprint(ring, &at)).len(), n + 1);
    }
}
