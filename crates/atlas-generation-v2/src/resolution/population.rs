//! The members of a [`Population`], as one fixed sequence drawn from the population's identity.
//!
//! Member `n` of a population has the same identity, the same magnitude and the same nominal
//! place whichever map asks, because all three are drawn from the population's own id and the
//! member's number. Nothing a map does changes what the next map finds, so maps of neighbouring
//! regions agree on who is where, and the budget is spent once.
//!
//! The support holds one member for each of its spacings, so the usual member is the budget
//! divided among them: a longer river holds more falls, not taller ones. Members come largest
//! first, and each stands out over the run of the support no greater member is expected in.
//! A coarse map establishes the few it can note and stops at the first it cannot; a finer map
//! walks the same sequence further. The greatest member of a larger population is
//! greater, as the tallest of a larger crowd is taller, and never more than the budget.
use super::container::Population;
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

/// A group of bunched members spans about this many of the population's spacings, so a support
/// holds one group for each such span along or across it.
const GROUP_SPACINGS: f64 = 6.0;
/// The least and greatest concentration a sequence is drawn with: at nought every member is
/// the usual size, at one the usual size has no meaning because a giant holds everything.
const CONCENTRATION_RANGE: [f64; 2] = [0.02, 0.98];
/// The places a member tries on a support of ground before it takes the ground's own interior
/// point: a draw in the ground's bounds misses a thin or ragged ground often.
const GROUND_TRIES: i32 = 24;
/// The sequence ends once less than this share of the open budget is left.
const SPENT_SHARE: f64 = 1e-6;

/// One member as the sequence has it, before any map has settled its place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawn {
    /// Its number in the sequence, from nought.
    pub number: u32,
    /// Its identity on every map.
    pub id: Id,
    /// Its share of the budget, in the family's measure.
    pub magnitude: f64,
    /// How far it stands out among its own: the run of the support over which no greater member
    /// of the population is expected. The tenth greatest of a river's falls is the greatest
    /// over about a tenth of the river, however tall the falls are.
    pub standing_m: f64,
    /// Roughly where it is: a place on the support that a map settles within the population's
    /// spacing.
    pub nominal: Point,
}

/// The identity of member `number` of the population `population`.
pub fn member_id(population: Id, number: u32) -> Id {
    let mut name = *b"member\0\0\0\0";
    name[6..].copy_from_slice(&number.to_le_bytes());
    Id::v5(population, &name)
}

/// One straight piece of a support of lines and how far along the whole it starts.
pub(crate) struct Piece {
    from: Point,
    to: Point,
    starts_m: f64,
    length_m: f64,
}

/// Where a population's members can be, ready to draw places on.
pub(crate) enum Support {
    /// Lines, measured end to end as one length.
    Lines { pieces: Vec<Piece>, total_m: f64 },
    /// Ground, with its bounds and a point certainly inside it.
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
            // A support of one point: every member's nominal place is that point.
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

    /// How many members the support holds at one to a spacing: never fewer than one.
    fn spacings(&self, spacing_m: f64) -> f64 {
        let spacing = spacing_m.max(1e-6);
        let count = match self {
            Self::Lines { total_m, .. } => total_m / spacing,
            Self::Ground { area_m2, .. } => area_m2 / (spacing * spacing),
        };
        count.max(1.)
    }

    /// The run of the support over which a member stands alone, when this share of the
    /// population's members exceed it.
    fn standing_m(&self, spacing_m: f64, exceeded: f64) -> f64 {
        let exceeded = exceeded.max(f64::MIN_POSITIVE);
        match self {
            Self::Lines { .. } => spacing_m / exceeded,
            Self::Ground { .. } => spacing_m / exceeded.sqrt(),
        }
    }

    /// How many groups of bunched members the support holds.
    fn groups(&self, spacing_m: f64) -> usize {
        let span = (GROUP_SPACINGS * spacing_m).max(1.);
        let count = match self {
            Self::Lines { total_m, .. } => total_m / span,
            Self::Ground { area_m2, .. } => area_m2 / (span * span),
        };
        (count.ceil() as usize).max(1)
    }

    /// A place anywhere on the support, each as likely as the next.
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

    /// A place near `centre`, about `spread_m` from it, still on the support.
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

/// The point `arc_m` along the pieces.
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

/// How far along the pieces the point of them nearest `p` lies.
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

/// The walk along one population's members, from the greatest.
pub struct Sequence {
    population: Id,
    support: Support,
    spacing_m: f64,
    clustering: f64,
    /// How unequal member sizes are: the population's concentration. The greatest of a
    /// hundred members is about a hundred to this power times the least.
    tail: f64,
    /// The size of the least member, set so the usual member is the budget divided among the
    /// support's spacings.
    least: f64,
    /// How many members the open budget makes at the usual size.
    members: f64,
    /// How far the walk has come: the members so far are those greater than the size this many
    /// of the whole population exceed.
    arrived: f64,
    open_budget: f64,
    left: f64,
    next: u32,
}

impl Sequence {
    pub fn of(
        kernel: &dyn SpatialKernel,
        population: Id,
        held: &Population,
    ) -> Result<Self, String> {
        let tail = held
            .concentration
            .clamp(CONCENTRATION_RANGE[0], CONCENTRATION_RANGE[1]);
        let support = Support::of(kernel, &held.support)?;
        let usual = held.budget / support.spacings(held.spacing_m);
        let open_budget = held.open_budget();
        Ok(Self {
            population,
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

    /// The next member, no greater than the one before, or none once the budget is spent.
    pub fn next_member(&mut self) -> Result<Option<Drawn>, String> {
        if self.left <= SPENT_SHARE * self.open_budget || self.left <= 0. {
            return Ok(None);
        }
        let number = self.next;
        let about = self.population.to_bytes();
        let turn = number as i32;
        // Sizes in falling order: each member lies a chance step further down the ranks of the
        // whole population than the last, and its size is the size that rank exceeds.
        let step = -Chance::named(0, "population member rank")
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

        let place = Chance::named(0, "population member place")
            .about(&about)
            .nth(turn);
        let nominal = if place.happens([2., 0.], self.clustering) {
            let groups = self.support.groups(self.spacing_m);
            let group = place.one_of([3., 0.], groups) as i32;
            let centre = self.support.anywhere(
                Chance::named(0, "population group centre")
                    .about(&about)
                    .nth(group),
            )?;
            self.support.near(centre, self.spacing_m, place)?
        } else {
            self.support.anywhere(place)?
        };
        Ok(Some(Drawn {
            number,
            id: member_id(self.population, number),
            magnitude,
            standing_m: self.support.standing_m(self.spacing_m, exceeded),
            nominal,
        }))
    }
}
