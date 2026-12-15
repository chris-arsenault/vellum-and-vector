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
        (self.base * (3.2 * self.spread * broad.signed(p)).exp()).min(4. * self.base)
            * (1. + 0.45 * rough.signed(p)).max(0.15)
    }
}

/// The band about `courses`: a union of short buffered steps, each as wide as the
/// width at its ends. When `reach.detail_m` is finer than the coarse step, a bounded
/// zero-mean boundary warp adds sub-width edge serration without inflating band area.
pub(super) fn band(
    k: &dyn SpatialKernel,
    courses: &[Vec<Point>],
    reach: Reach,
) -> Result<Option<Geometry>, String> {
    let step = reach.base * 0.4;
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
    let Some(base_band) = k.union_all(&pieces)? else {
        return Ok(None);
    };
    if reach.detail_m <= 0. || reach.detail_m >= reach.base * 0.35 {
        return Ok(Some(base_band));
    }
    warp_band_boundary(k, base_band, reach)
}

/// Zero-mean fine serration on a band's polygon boundary rings so adaptive passes sharpen
/// crustal contact lines without inflating the buffered union envelope. Uses Lipschitz-bounded
/// octave amplitudes (`amp_k ∝ λ_k`) so the warp stays injective and never folds thin necks.
fn warp_band_boundary(
    k: &dyn SpatialKernel,
    base_band: Geometry,
    reach: Reach,
) -> Result<Option<Geometry>, String> {
    let fine_step = reach.detail_m.max(reach.base * 0.04);
    let mut wavelength = (reach.base * 0.45).max(fine_step * 2.5);
    let mut octaves = Vec::new();
    let seed = u64::from(reach.chance.seed() as u32);
    for idx in 0..5u64 {
        if wavelength < fine_step * 1.8 {
            break;
        }
        octaves.push((
            seed.wrapping_add(0x9e37_79b9_u64.wrapping_mul(idx + 1)),
            wavelength,
            wavelength * 0.16,
        ));
        wavelength *= 0.5;
    }
    if octaves.is_empty() {
        return Ok(Some(base_band));
    }
    let warp_pt = |p: Point, scale: f64| {
        let mut dx = 0.;
        let mut dy = 0.;
        for &(s, wl, amp) in &octaves {
            dx += amp * crate::chance::sampled_band(s, p, wl, fine_step * 0.5);
            dy += amp * crate::chance::sampled_band(s ^ 0x5bf0_3635, p, wl, fine_step * 0.5);
        }
        Position::XY([p[0] + dx * scale, p[1] + dy * scale])
    };
    let mut resampled = crate::continents::polygons(&base_band)?.to_vec();
    for poly in &mut resampled {
        for ring in poly {
            let line = Geometry::LineString {
                coordinates: std::mem::take(ring),
            };
            let Geometry::LineString { coordinates } =
                k.resample_trace(&line, 0., Some(fine_step))?
            else {
                return Ok(Some(base_band));
            };
            *ring = coordinates;
        }
    }
    for scale in [1.0, 0.5] {
        let coords: Vec<Vec<Vec<Position>>> = resampled
            .iter()
            .map(|poly| {
                poly.iter()
                    .map(|ring| {
                        let mut warped: Vec<Position> =
                            ring.iter().map(|&p| warp_pt(xy(p), scale)).collect();
                        if let Some(&first) = warped.first() {
                            if warped.last() != Some(&first) {
                                warped.push(first);
                            }
                        }
                        warped
                    })
                    .collect()
            })
            .collect();
        if let Ok(valid) = k.canonical(&Geometry::MultiPolygon {
            coordinates: coords,
        }) {
            return Ok(Some(valid));
        }
    }
    Ok(Some(base_band))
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
    use atlas_spatial::geometry::NativeGeos;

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

    #[test]
    fn adaptive_band_serrates_boundary_without_inflating_area() {
        let k = NativeGeos::new(0.01).unwrap();
        let course = vec![vec![[0., 0.], [2_000_000., 0.]]];
        let coarse = band(
            &k,
            &course,
            Reach {
                base: 60_000.,
                spread: 0.8,
                detail_m: 0.,
                chance: Chance::for_seed(7, "margin"),
            },
        )
        .unwrap()
        .unwrap();
        let fine = band(
            &k,
            &course,
            Reach {
                base: 60_000.,
                spread: 0.8,
                detail_m: 3_000.,
                chance: Chance::for_seed(7, "margin"),
            },
        )
        .unwrap()
        .unwrap();
        let a_coarse = k.area(&coarse).unwrap();
        let a_fine = k.area(&fine).unwrap();
        let drift = ((a_fine - a_coarse) / a_coarse).abs();
        assert!(
            drift < 0.08,
            "adaptive band area drifted {:.1}% ({a_coarse:.0} -> {a_fine:.0})",
            drift * 100.
        );
        let p_coarse = k.length(&k.boundary(&coarse).unwrap().unwrap()).unwrap();
        let p_fine = k.length(&k.boundary(&fine).unwrap().unwrap()).unwrap();
        assert!(
            p_fine > p_coarse * 1.015,
            "adaptive band boundary ({p_fine:.0} m) must add fine serration over coarse ({p_coarse:.0} m)"
        );
    }
}
