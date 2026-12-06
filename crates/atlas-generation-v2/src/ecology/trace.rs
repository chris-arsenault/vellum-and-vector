//! Contours of a field where the field alone makes an edge: the treeline and the dry
//! margins of the climate, a range's foot in the terrain, a loess sheet's thinning edge
//! in the dust the wind lays. The field is read at the terrain's sampling over the
//! ground the contour is wanted on, and the line is placed where the field crosses its
//! level, read again there, so it follows the field and not the reading points. Nothing
//! is kept at the reading points once the line is drawn.
use super::*;

/// Points along `line` no more than `step` metres apart, its vertices among them.
pub(super) fn along(line: &Geometry, step: f64) -> Vec<Point> {
    let mut out = vec![];
    for path in crate::spatial::trace_paths(line) {
        let course: Vec<Point> = path.into_iter().map(crate::spatial::xy).collect();
        out.extend(course.first().copied());
        for w in course.windows(2) {
            let length = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            let n = (length / step).ceil().max(1.) as usize;
            for s in 1..=n {
                let t = s as f64 / n as f64;
                out.push([
                    w[0][0] + t * (w[1][0] - w[0][0]),
                    w[0][1] + t * (w[1][1] - w[0][1]),
                ]);
            }
        }
    }
    out
}
pub(super) struct Tracer<'a> {
    mesh: Mesh,
    hd: crate::hydrology::Domain<'a>,
}
impl<'a> Tracer<'a> {
    /// A tracer over `d`'s map at its terrain's sampling.
    pub fn over(d: &'a Domain<'a>) -> Result<Self, String> {
        fn calm(_: Point, _: f64) -> Result<crate::hydrology::HydroClimate, String> {
            Ok(crate::hydrology::HydroClimate::default())
        }
        let still: &'static (dyn Fn(Point, f64) -> Result<crate::hydrology::HydroClimate, String>
                      + 'static) = &calm;
        let mut hd = crate::hydrology::Domain::at_fidelity(
            d.k,
            d.terrain,
            d.fidelity(),
            d.detail.metric() || d.detail == Detail::City,
            d.lineage,
            still,
        )?;
        hd.sample = Box::new(|_| Err("A tracer reads its field only where asked".into()));
        let mut mesh = Mesh::layout(
            hd.bounds,
            hd.spacing,
            d.station_seed(),
            hd.wrap.is_some() && d.detail == Detail::World,
        )?;
        let probes: Vec<Position> = mesh.points.iter().map(|&p| Position::XY(p)).collect();
        for (i, inside) in
            d.k.covers_points(&hd.outline, &probes)?
                .into_iter()
                .enumerate()
        {
            if inside {
                mesh.active.add(i);
            }
        }
        Ok(Self { mesh, hd })
    }
    /// The reading points inside `bounds` grown by `margin` reading steps.
    fn within(&self, bounds: Bounds, margin: f64) -> Vec<usize> {
        let m = margin * self.hd.spacing;
        (0..self.mesh.points.len())
            .filter(|&i| self.mesh.active.has(i))
            .filter(|&i| {
                let [x, y] = self.mesh.points[i];
                x >= bounds.0 - m && x <= bounds.2 + m && y >= bounds.1 - m && y <= bounds.3 + m
            })
            .collect()
    }
    /// The field read at the points in and just around `bounds`, and the points inside.
    fn read(
        &self,
        bounds: Bounds,
        value: &dyn Fn(Point) -> Result<f64, String>,
    ) -> Result<(Vec<usize>, Vec<f64>), String> {
        let mut read = vec![f64::NAN; self.mesh.points.len()];
        // The squares at the edge read their outer corners too.
        for i in self.within(bounds, 2.) {
            read[i] = value(self.mesh.points[i])?;
        }
        Ok((self.within(bounds, 0.), read))
    }
    /// The ground within `bounds` where `value` is above `level`, edged by the contour
    /// at `level`, or by `bounds` where the field stays above it there.
    pub fn above(
        &self,
        bounds: Bounds,
        value: &dyn Fn(Point) -> Result<f64, String>,
        level: f64,
    ) -> Result<Option<Geometry>, String> {
        Ok(self.above_each(bounds, value, &[level])?.remove(0))
    }
    /// The same for several levels of one field read once: the ground above each.
    pub fn above_each(
        &self,
        bounds: Bounds,
        value: &dyn Fn(Point) -> Result<f64, String>,
        levels: &[f64],
    ) -> Result<Vec<Option<Geometry>>, String> {
        let (cells, read) = self.read(bounds, value)?;
        self.above_from(&cells, &read, value, levels)
    }
    /// Sample a shared value once at every tracer point in `bounds`, returning the inside
    /// cell indices and the full vector of sampled values indexed by mesh point.
    pub fn read_shared<T: Default + Clone>(
        &self,
        bounds: Bounds,
        sample: &dyn Fn(Point) -> Result<T, String>,
    ) -> Result<(Vec<usize>, Vec<T>), String> {
        let mut read = vec![T::default(); self.mesh.points.len()];
        for i in self.within(bounds, 2.) {
            read[i] = sample(self.mesh.points[i])?;
        }
        Ok((self.within(bounds, 0.), read))
    }
    /// Trace contours for `levels` from pre-sampled values `read` over `cells`.
    pub fn above_from(
        &self,
        cells: &[usize],
        read: &[f64],
        value: &dyn Fn(Point) -> Result<f64, String>,
        levels: &[f64],
    ) -> Result<Vec<Option<Geometry>>, String> {
        levels
            .iter()
            .map(|&level| {
                let shifted: Vec<f64> = read.iter().map(|v| v - level).collect();
                self.outline(cells, &shifted, &|p| Ok(value(p)? - level))
            })
            .collect()
    }
    fn outline(
        &self,
        cells: &[usize],
        read: &[f64],
        at: &dyn Fn(Point) -> Result<f64, String>,
    ) -> Result<Option<Geometry>, String> {
        if cells.is_empty() {
            return Ok(None);
        }
        let again = |p: Point, _: f64| at(p);
        Ok(self
            .mesh
            .field_outline(&self.hd, cells, &|j| read[j], Some(&again))?
            .and_then(atlas_map::regions::polygon))
    }
}
