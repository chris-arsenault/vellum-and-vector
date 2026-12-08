//! Bands about a course whose width wanders as they go: broad in one reach, thin or
//! absent in the next, with a rough edge. Margins, shelves and deformation belts are
//! this shape, never a fixed offset of the line they follow.
use super::*;

/// How a band's width varies along its course.
#[derive(Clone, Copy)]
pub(super) struct Reach {
    /// Typical half-width in metres.
    pub base: f64,
    /// How far the width strays from the typical one, from steady (0) to very
    /// uneven (1). The band vanishes where the width falls under a fifth of `base`.
    pub spread: f64,
    /// Finest adaptive edge resolution in metres (`0.` uses the coarse `0.4 * base` step).
    pub detail_m: f64,
    pub chance: Chance,
}
impl Reach {
    pub fn width(&self, p: Point) -> f64 {
        let broad = self.chance.noise(self.base * 5., 3);
        let rough = self.chance.nth(1).noise(self.base * 0.9, 3);
        let fine = if self.detail_m > 0. && self.detail_m < self.base * 0.35 {
            let f = crate::chance::Fractal::new(
                self.chance.nth(2),
                (self.base * 0.35).max(1.),
                5,
                2.,
                0.5,
                crate::chance::FractalShape::Fbm,
            )
            .expect("positive ragged fine spectrum");
            0.18 * f.sample(p, self.detail_m.max(self.base * 0.02)) / 0.08
        } else {
            0.
        };
        (self.base * (3.2 * self.spread * broad.signed(p)).exp()).min(4. * self.base)
            * (1. + 0.45 * rough.signed(p) + fine).max(0.15)
    }
}

/// The band about `courses`: a union of short buffered steps, each as wide as the
/// width at its ends.
pub(super) fn band(
    k: &dyn SpatialKernel,
    courses: &[Vec<Point>],
    reach: Reach,
) -> Result<Option<Geometry>, String> {
    let coarse = reach.base * 0.4;
    let step = if reach.detail_m > 0. {
        coarse.min(reach.detail_m.max(reach.base * 0.08))
    } else {
        coarse
    };
    let mut pieces = vec![];
    for course in courses {
        let mut points = vec![];
        for w in course.windows(2) {
            let length = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            let n = (length / step).ceil().max(1.) as usize;
            points.extend((0..n).map(|i| {
                let t = i as f64 / n as f64;
                [
                    w[0][0] + (w[1][0] - w[0][0]) * t,
                    w[0][1] + (w[1][1] - w[0][1]) * t,
                ]
            }));
        }
        points.extend(course.last().copied());
        for w in points.windows(2) {
            let r = 0.5 * (reach.width(w[0]) + reach.width(w[1]));
            if r < 0.2 * reach.base || w[0] == w[1] {
                continue;
            }
            let step = Geometry::LineString {
                coordinates: vec![Position::XY(w[0]), Position::XY(w[1])],
            };
            pieces.extend(k.buffer(&step, r)?);
        }
    }
    if pieces.is_empty() {
        return Ok(None);
    }
    k.union_all(&pieces)
}

/// The part of `host` within a band about a traced contact, and the rest of it; none
/// when the trace is empty or the band leaves nothing on either side.
pub(super) fn split_about<A>(
    k: &dyn SpatialKernel,
    host: &Geometry,
    trace: &Graph<A>,
    reach: Reach,
) -> Result<Option<(Geometry, Geometry)>, String> {
    if trace.edges.is_empty() {
        return Ok(None);
    }
    let Some(zone) = band(k, &paths(&trace.geometry()), reach)? else {
        return Ok(None);
    };
    let inside = k
        .overlay(host, &zone, Overlay::Intersection)?
        .and_then(polygon);
    let outside = k
        .overlay(host, &zone, Overlay::Difference)?
        .and_then(polygon);
    Ok(inside.zip(outside))
}

/// The rings of a polygonal shape as courses.
pub(super) fn rings(shape: &Geometry) -> Result<Vec<Vec<Point>>, String> {
    Ok(crate::continents::polygons(shape)?
        .iter()
        .flatten()
        .map(|ring| ring.iter().copied().map(xy).collect())
        .collect())
}

/// The paths of a traced shape as courses.
pub(super) fn paths(trace: &Geometry) -> Vec<Vec<Point>> {
    crate::spatial::trace_paths(trace)
        .into_iter()
        .map(|path| path.into_iter().map(xy).collect())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_gis::geometry::NativeGeos;

    #[test]
    fn a_band_varies_in_width_along_its_course_where_a_buffer_does_not() {
        let k = NativeGeos::new(0.01).unwrap();
        let course = vec![vec![[0., 0.], [2_000_000., 0.]]];
        let widths = |spread| {
            let reach = Reach {
                base: 60_000.,
                spread,
                detail_m: 0.,
                chance: Chance::for_seed(3, "band"),
            };
            let shape = band(&k, &course, reach).unwrap().unwrap();
            // Width of the band across the course every 50 km.
            (1..40)
                .map(|i| {
                    let x = f64::from(i) * 50_000.;
                    let cut = Geometry::LineString {
                        coordinates: vec![Position::xy(x, -1e6), Position::xy(x, 1e6)],
                    };
                    k.clip_trace(&cut, &shape)
                        .unwrap()
                        .map_or(0., |g| k.length(&g).unwrap())
                })
                .collect::<Vec<_>>()
        };
        let spread = |w: &[f64]| {
            let max = w.iter().copied().fold(0., f64::max);
            let min = w.iter().copied().fold(f64::INFINITY, f64::min);
            max / min.max(1.)
        };
        let uneven = widths(0.8);
        let steady = widths(0.);
        assert!(
            spread(&uneven) > 4.,
            "uneven band spread {}",
            spread(&uneven)
        );
        assert!(
            spread(&steady) < 2.5,
            "steady band spread {}",
            spread(&steady)
        );
    }
}
