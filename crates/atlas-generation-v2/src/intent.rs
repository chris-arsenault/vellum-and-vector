//! Geographic declarations live in the same settings revision as exact edits.
use crate::chance::Chance;
use crate::processes::ProcessId;
use crate::spatial::{at, contains, xy, Point};
use atlas_catalogue::Closed;
use atlas_map::spatial::SpatialKernel;
use atlas_map::{Bounds, Geometry, Id, Position};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
mod realization;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum GeographicOutcome {
    Island,
    Shield,
    VolcanicBelt,
    Range,
    Plateau,
    Valley,
    Highland,
    Lowland,
    River,
}
impl GeographicOutcome {
    /// The process that realizes the outcome.
    pub fn owner(self) -> ProcessId {
        match self {
            Self::Island => ProcessId::LandmassTopology,
            Self::Shield | Self::VolcanicBelt => ProcessId::GeologicalProvinces,
            Self::Range | Self::Plateau | Self::Valley => ProcessId::LandformDefinitions,
            Self::Highland | Self::Lowland => ProcessId::Elevation,
            Self::River => ProcessId::RiversLakes,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Placement {
    Anywhere,
    /// Keep the bound formation's generated placement. Its former site is used if the
    /// upstream geology no longer produces it.
    Existing {
        point: Point,
    },
    At {
        point: Point,
    },
    Near {
        point: Point,
        radius: f64,
    },
    Within {
        outline: Vec<Point>,
    },
    Along {
        course: Vec<Point>,
    },
    Inside {
        #[ts(type = "string")]
        feature: Id,
    },
    Between {
        #[ts(type = "string")]
        first: Id,
        #[ts(type = "string")]
        second: Id,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GeographicIntent {
    #[ts(type = "string")]
    pub id: Id,
    pub name: String,
    pub outcome: GeographicOutcome,
    pub placement: Placement,
    pub required: bool,
    /// Try the specified location first; allow another suitable site if it is unavailable.
    #[serde(default)]
    pub prefer_location: bool,
    /// Physical reach of the formation in metres.
    pub reach: f64,
    /// Optional author-selected relief or target elevation in metres.
    pub height: Option<f64>,
    #[serde(default)]
    pub placement_roll: u32,
}
impl GeographicIntent {
    pub fn validate(&self) -> Result<(), String> {
        if self.id == Id::NIL
            || self.name.trim().is_empty()
            || !self.reach.is_finite()
            || self.reach <= 0.
        {
            return Err(
                "Give the instruction a name, identity and positive reach in metres".into(),
            );
        }
        if self.height.is_some_and(|h| {
            !h.is_finite()
                || h <= 0.
                || !matches!(
                    self.outcome.owner(),
                    ProcessId::LandformDefinitions | ProcessId::Elevation
                )
        }) {
            return Err("Height must be positive and applies to landforms or elevation".into());
        }
        let points = match &self.placement {
            Placement::At { point } | Placement::Existing { point } => std::slice::from_ref(point),
            Placement::Near { point, radius } if radius.is_finite() && *radius > 0. => {
                std::slice::from_ref(point)
            }
            Placement::Within { outline } if outline.len() >= 3 => outline,
            Placement::Along { course }
                if course.len() >= 2
                    && course.windows(2).all(|w| w[0] != w[1])
                    && matches!(
                        self.outcome,
                        GeographicOutcome::Range
                            | GeographicOutcome::Valley
                            | GeographicOutcome::VolcanicBelt
                            | GeographicOutcome::River
                    ) =>
            {
                course
            }
            Placement::Inside { feature } if *feature != self.id => return Ok(()),
            Placement::Between { first, second }
                if first != second && *first != self.id && *second != self.id =>
            {
                return Ok(())
            }
            Placement::Anywhere => return Ok(()),
            _ => return Err(
                "Choose a valid placement, distinct references, or a course for a linear feature"
                    .into(),
            ),
        };
        if !points.iter().flatten().all(|v| v.is_finite()) {
            return Err("Map coordinates must be finite".into());
        }
        Ok(())
    }
    pub fn references(&self) -> Vec<Id> {
        match self.placement {
            Placement::Inside { feature } => vec![feature],
            Placement::Between { first, second } => vec![first, second],
            _ => vec![],
        }
    }
}

/// Resolve geometric support before asking the owner whether a proposed site is suitable.
pub(crate) fn locate(
    k: &dyn SpatialKernel,
    domain: (Bounds, Option<&Geometry>),
    intent: &GeographicIntent,
    draw: Chance,
    lookup: impl Fn(Id) -> Option<Geometry>,
    mut eligible: impl FnMut(Point) -> Result<bool, String>,
) -> Result<Option<Point>, String> {
    let (frame, footprint) = domain;
    let mut window = frame;
    let mut mask = None;
    let mut fixed = None;
    match &intent.placement {
        Placement::Anywhere => (),
        Placement::At { point } | Placement::Existing { point } => fixed = Some(*point),
        Placement::Along { course } => fixed = Some(xy(k.line_at(&trace(course), 0.5)?)),
        Placement::Near {
            point: [x, y],
            radius: r,
        } => window = Bounds(x - r, y - r, x + r, y + r),
        Placement::Within { outline } => {
            let mut ring: Vec<_> = outline.iter().copied().map(Position::XY).collect();
            if ring.first() != ring.last() {
                ring.push(ring[0]);
            }
            mask = Some(k.canonical(&Geometry::Polygon {
                coordinates: vec![ring],
            })?);
        }
        Placement::Inside { feature } => {
            let Some(shape) = lookup(*feature) else {
                return Ok(None);
            };
            if crate::continents::polygons(&shape).is_err() {
                return Err("Inside requires a feature with an area".into());
            }
            // Prefer sites with room for a full realization across detail rerolls.
            // Narrow regions can still accommodate a suitably oriented formation.
            mask = k.buffer(&shape, -intent.reach * 1.6)?.or(Some(shape));
        }
        Placement::Between { first, second } => {
            let (Some(a), Some(b)) = (lookup(*first), lookup(*second)) else {
                return Ok(None);
            };
            let [p, q] = k.nearest_points(&a, &b)?.map(xy);
            if p == q {
                return Err("Between needs two features with a gap".into());
            }
            let fraction = draw.between([0., 0.], [0.35, 0.65]);
            fixed = Some([
                p[0] + (q[0] - p[0]) * fraction,
                p[1] + (q[1] - p[1]) * fraction,
            ]);
        }
    }
    if let Some(area) = &mask {
        window = k.bounds(area)?;
    }
    let mask = mask.as_ref().map(|g| k.prepare_area(g)).transpose()?;
    let boundary = footprint.map(|g| k.prepare_area(g)).transpose()?;
    let attempts = if fixed.is_some() { 1 } else { 192 };
    for i in 0..attempts {
        let p = fixed.unwrap_or_else(|| at(window, draw.indexed(i * 2), draw.indexed(i * 2 + 1)));
        if !contains(frame, p) {
            continue;
        }
        if let Placement::Near { point, radius } = intent.placement {
            if (point[0] - p[0]).hypot(point[1] - p[1]) > radius {
                continue;
            }
        }
        let point = Geometry::Point {
            coordinates: Position::XY(p),
        };
        if mask
            .iter()
            .chain(boundary.iter())
            .map(|m| m.covers(&point))
            .collect::<Result<Vec<_>, _>>()?
            .contains(&false)
        {
            continue;
        }
        if eligible(p)? {
            return Ok(Some(p));
        }
    }
    Ok(None)
}
pub(crate) fn trace(path: &[Point]) -> Geometry {
    Geometry::LineString {
        coordinates: path.iter().copied().map(Position::XY).collect(),
    }
}
