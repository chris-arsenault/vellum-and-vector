//! Deterministic occurrence localization stream for an aggregate [`Distribution`] (Essay §05:
//! *From a distribution to individual occurrences*).
//!
//! Occurrence `n` of a [`Distribution`] derives its identity, physical magnitude, and nominal
//! search center deterministically from the distribution's own `Id` and `n`. Neighboring crops
//! and direct scale jumps therefore localize the exact same occurrences in rank order without
//! double-spending the aggregate budget.
use super::container::Distribution;
use crate::chance::Chance;
use crate::{
    spatial::{trace_paths, xy, Point},
    store::geometry_bounds,
};
use atlas_map::{
    spatial::{AreaMask, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use std::rc::Rc;

const GROUP_SPACINGS: f64 = 6.0;
const CONCENTRATION_RANGE: [f64; 2] = [0.02, 0.98];
const GROUND_TRIES: i32 = 24;
const SPENT_SHARE: f64 = 1e-6;

/// One rank-ordered occurrence drawn from a [`Distribution`] prior to local site settling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DrawnOccurrence {
    pub id: Id,
    pub magnitude: f64,
    pub nominal: Point,
}

pub(crate) fn occurrence_id(distribution: Id, ordinal: u32) -> Id {
    let mut name = *b"member\0\0\0\0";
    name[6..].copy_from_slice(&ordinal.to_le_bytes());
    Id::v5(distribution, &name)
}

pub(crate) struct Piece {
    from: Point,
    to: Point,
    starts_m: f64,
    length_m: f64,
}

pub(crate) enum Support {
    Lines {
        pieces: Vec<Piece>,
        total_m: f64,
    },
    Ground {
        mask: Rc<dyn AreaMask>,
        bounds: Bounds,
        interior: Point,
        area_m2: f64,
    },
}

impl Support {
    pub(crate) fn of(kernel: &dyn SpatialKernel, support: &Geometry) -> Result<Self, String> {
        if matches!(
            support,
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
        ) {
            return Ok(Self::Ground {
                mask: kernel.prepare_area(support)?,
                bounds: geometry_bounds(support),
                interior: xy(kernel.interior_position(support)?),
                area_m2: kernel.area(support)?,
            });
        }
        let mut pieces = Vec::new();
        let mut total_m = 0.;
        for path in trace_paths(support) {
            for pair in path.windows(2) {
                let (from, to) = (xy(pair[0]), xy(pair[1]));
                let length_m = (to[0] - from[0]).hypot(to[1] - from[1]);
                if length_m > 0. {
                    pieces.push(Piece {
                        from,
                        to,
                        starts_m: total_m,
                        length_m,
                    });
                    total_m += length_m;
                }
            }
        }
        if pieces.is_empty() {
            let at = super::container::representative_point(support);
            pieces.push(Piece {
                from: at,
                to: at,
                starts_m: 0.,
                length_m: 0.,
            });
        }
        Ok(Self::Lines { pieces, total_m })
    }

    fn spacings(&self, spacing_m: f64) -> f64 {
        let spacing = spacing_m.max(1e-6);
        let count = match self {
            Self::Lines { total_m, .. } => total_m / spacing,
            Self::Ground { area_m2, .. } => area_m2 / (spacing * spacing),
        };
        count.max(1.)
    }

    fn groups(&self, spacing_m: f64) -> usize {
        let span = (GROUP_SPACINGS * spacing_m).max(1.);
        let count = match self {
            Self::Lines { total_m, .. } => total_m / span,
            Self::Ground { area_m2, .. } => area_m2 / (span * span),
        };
        (count.ceil() as usize).max(1)
    }

    pub(crate) fn anywhere(&self, chance: Chance) -> Result<Point, String> {
        match self {
            Self::Lines { pieces, total_m } => Ok(along(pieces, chance.unit([0., 0.]) * total_m)),
            Self::Ground {
                mask,
                bounds,
                interior,
                ..
            } => {
                for attempt in 0..GROUND_TRIES {
                    let draw = chance.nth(attempt);
                    let p = [
                        draw.between([0., 0.], [bounds.0, bounds.2]),
                        draw.between([1., 0.], [bounds.1, bounds.3]),
                    ];
                    if covers(mask.as_ref(), p)? {
                        return Ok(p);
                    }
                }
                Ok(*interior)
            }
        }
    }

    fn near(&self, centre: Point, spread_m: f64, chance: Chance) -> Result<Point, String> {
        match self {
            Self::Lines { pieces, total_m } => {
                let at = arc_of(pieces, centre) + chance.bell([0., 0.]) * spread_m;
                Ok(along(pieces, at.clamp(0., *total_m)))
            }
            Self::Ground { mask, .. } => {
                let p = [
                    centre[0] + chance.bell([0., 0.]) * spread_m,
                    centre[1] + chance.bell([1., 0.]) * spread_m,
                ];
                Ok(if covers(mask.as_ref(), p)? { p } else { centre })
            }
        }
    }
}

fn covers(mask: &dyn AreaMask, p: Point) -> Result<bool, String> {
    mask.covers(&Geometry::Point {
        coordinates: Position::XY(p),
    })
}

fn along(pieces: &[Piece], arc_m: f64) -> Point {
    let at = pieces
        .partition_point(|piece| piece.starts_m <= arc_m)
        .clamp(1, pieces.len())
        - 1;
    let piece = &pieces[at];
    let t = if piece.length_m > 0. {
        ((arc_m - piece.starts_m) / piece.length_m).clamp(0., 1.)
    } else {
        0.
    };
    [
        piece.from[0] + (piece.to[0] - piece.from[0]) * t,
        piece.from[1] + (piece.to[1] - piece.from[1]) * t,
    ]
}

fn arc_of(pieces: &[Piece], p: Point) -> f64 {
    let mut best = (f64::INFINITY, 0.);
    for piece in pieces {
        let (dx, dy) = (piece.to[0] - piece.from[0], piece.to[1] - piece.from[1]);
        let t = if piece.length_m > 0. {
            (((p[0] - piece.from[0]) * dx + (p[1] - piece.from[1]) * dy)
                / (piece.length_m * piece.length_m))
                .clamp(0., 1.)
        } else {
            0.
        };
        let near = [piece.from[0] + dx * t, piece.from[1] + dy * t];
        let d = (p[0] - near[0]).hypot(p[1] - near[1]);
        if d < best.0 {
            best = (d, piece.starts_m + t * piece.length_m);
        }
    }
    best.1
}

/// Rank-ordered occurrence stream for one [`Distribution`], largest magnitude first.
pub(crate) struct Sequence {
    distribution: Id,
    support: Support,
    spacing_m: f64,
    clustering: f64,
    tail: f64,
    least: f64,
    members: f64,
    arrived: f64,
    open_budget: f64,
    left: f64,
    next: u32,
}

impl Sequence {
    pub(crate) fn of(
        kernel: &dyn SpatialKernel,
        distribution: Id,
        held: &Distribution,
    ) -> Result<Self, String> {
        let tail = held
            .concentration
            .clamp(CONCENTRATION_RANGE[0], CONCENTRATION_RANGE[1]);
        let support = Support::of(kernel, &held.support)?;
        let usual = held.budget / support.spacings(held.spacing_m);
        let open_budget = held.open_budget();
        Ok(Self {
            distribution,
            support,
            spacing_m: held.spacing_m,
            clustering: held.clustering.clamp(0., 1.),
            tail,
            least: usual * (1. - tail),
            members: if usual > 0. { open_budget / usual } else { 0. },
            arrived: 0.,
            open_budget,
            left: open_budget,
            next: 0,
        })
    }

    pub(crate) fn next_occurrence(&mut self) -> Result<Option<DrawnOccurrence>, String> {
        if self.left <= SPENT_SHARE * self.open_budget || self.left <= 0. {
            return Ok(None);
        }
        let ordinal = self.next;
        let about = self.distribution.to_bytes();
        let turn = ordinal as i32;
        let step = -Chance::named(0, "distribution occurrence rank")
            .about(&about)
            .nth(turn)
            .unit([0., 0.])
            .max(f64::MIN_POSITIVE)
            .ln();
        let arrived = self.arrived + step;
        if arrived >= self.members {
            return Ok(None);
        }
        self.arrived = arrived;
        self.next += 1;
        let exceeded = arrived / self.members;
        let magnitude = (self.least * exceeded.powf(-self.tail)).min(self.left);
        self.left -= magnitude;

        let place = Chance::named(0, "distribution occurrence place")
            .about(&about)
            .nth(turn);
        let nominal = if place.happens([2., 0.], self.clustering) {
            let groups = self.support.groups(self.spacing_m);
            let group = place.one_of([3., 0.], groups) as i32;
            let centre = self.support.anywhere(
                Chance::named(0, "distribution cluster centre")
                    .about(&about)
                    .nth(group),
            )?;
            self.support.near(centre, self.spacing_m, place)?
        } else {
            self.support.anywhere(place)?
        };
        Ok(Some(DrawnOccurrence {
            id: occurrence_id(self.distribution, ordinal),
            magnitude,
            nominal,
        }))
    }
}
