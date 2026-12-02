//! Clip linearly interpolated terrain triangles to the water datum. A second
//! signed value limits an emerged deposit to ground below the original datum.
use super::*;

#[derive(Clone, Copy)]
struct Vertex {
    p: Point,
    level: [f64; 2],
}
impl Vertex {
    fn crossing(self, other: Self, band: usize) -> Self {
        // Both neighbouring triangles must compute the same crossing, including
        // at world coordinates large enough for roundoff to affect GEOS noding.
        let (a, b) = if self.level[band] >= 0. {
            (self, other)
        } else {
            (other, self)
        };
        let t = a.level[band] / (a.level[band] - b.level[band]);
        Self {
            p: std::array::from_fn(|i| a.p[i] + t * (b.p[i] - a.p[i])),
            level: std::array::from_fn(|i| a.level[i] + t * (b.level[i] - a.level[i])),
        }
    }
}
fn clip(vertices: &[Vertex], band: usize) -> Vec<Vertex> {
    let mut result = Vec::with_capacity(vertices.len() + 1);
    let Some(mut previous) = vertices.last().copied() else {
        return result;
    };
    for &v in vertices {
        if (previous.level[band] > 0.) != (v.level[band] > 0.) {
            result.push(previous.crossing(v, band));
        }
        if v.level[band] > 0. {
            result.push(v);
        }
        previous = v;
    }
    result
}
fn face(vertices: [Vertex; 3], parts: &mut Vec<Geometry>) {
    let wet = clip(&vertices, 0);
    let selected = clip(&wet, 1);
    let mut ring: Vec<_> = selected.into_iter().map(|v| Position::XY(v.p)).collect();
    ring.dedup();
    if ring.len() > 2 {
        ring.push(ring[0]);
        parts.push(Geometry::Polygon {
            coordinates: vec![ring],
        });
    }
}

impl super::mesh::Mesh {
    pub(super) fn lake_outline(
        &self,
        d: &Domain<'_>,
        cells: &[usize],
        level: f64,
        bed: &CoastDistance<'_>,
    ) -> Result<Option<Geometry>, String> {
        let mut origins = atlas_hpc::BitSet::new(self.points.len());
        let mut flooded = atlas_hpc::BitSet::new(self.points.len());
        for &cell in cells {
            flooded.add(cell);
            for y in [-1, 0] {
                for x in [-1, 0] {
                    if let Some(i) = self.offset(cell, x, y) {
                        origins.add(i);
                    }
                }
            }
        }
        let mut parts = vec![];
        let mut next = origins.next_set(0);
        while let Some(i) = next {
            next = origins.next_set(i + 1);
            let Some(ids) = self.quad(i) else { continue };
            let vertices = self.basin_quad(d, ids, &flooded, level);
            refine_quad(vertices, level, bed, &mut parts)?;
        }
        if parts.is_empty() {
            return Ok(None);
        }
        match d.kernel.union_all(&parts)? {
            Some(g) => d.clip(&g),
            None => Ok(None),
        }
    }
    /// The outline of a group of stations where a continuous field is positive: `node`
    /// gives the field at a station, `at` at any point, given the value interpolated
    /// there between stations, when the field can be sampled. Squares the edge crosses
    /// are resampled at terrain resolution, or interpolated between stations, so the
    /// edge follows the field instead of cells.
    pub(super) fn field_outline(
        &self,
        d: &Domain<'_>,
        cells: &[usize],
        node: &dyn Fn(usize) -> f64,
        at: Option<&FieldAt<'_>>,
    ) -> Result<Option<Geometry>, String> {
        let mut origins = atlas_hpc::BitSet::new(self.points.len());
        let mut member = atlas_hpc::BitSet::new(self.points.len());
        for &cell in cells {
            member.add(cell);
            for y in [-1, 0] {
                for x in [-1, 0] {
                    if let Some(i) = self.offset(cell, x, y) {
                        origins.add(i);
                    }
                }
            }
        }
        let mut parts = vec![];
        let mut next = origins.next_set(0);
        while let Some(i) = next {
            next = origins.next_set(i + 1);
            let Some(ids) = self.quad(i) else { continue };
            let corners = ids.map(|j| {
                let mut p = self.points[j];
                if let Some(width) = d.wrap.filter(|_| self.wrap) {
                    p[0] -= ((p[0] - self.points[ids[0]][0]) / width).round() * width;
                }
                let value = if self.active.has(j) { node(j) } else { -1. };
                Vertex {
                    p,
                    level: [if member.has(j) { value } else { -value.abs() }, 1.],
                }
            });
            // A square wholly inside is laid on the same subdivision as a resampled
            // neighbour without sampling it, so their shared edges meet vertex for vertex.
            if corners.iter().all(|v| v.level[0] > 0.) {
                refine_field(corners, None, &mut parts)?;
            } else if corners.iter().any(|v| v.level[0] > 0.) {
                refine_field(corners, at, &mut parts)?;
            }
        }
        if parts.is_empty() {
            return Ok(None);
        }
        match d.kernel.union_all(&parts)? {
            Some(g) => d.clip(&g),
            None => Ok(None),
        }
    }
    fn offset(&self, i: usize, dx: isize, dy: isize) -> Option<usize> {
        let mut x = (i % self.nx) as isize + dx;
        let y = (i / self.nx) as isize + dy;
        if self.wrap {
            x = x.rem_euclid(self.nx as isize);
        }
        (x >= 0 && x < self.nx as isize && y >= 0 && y < self.ny as isize)
            .then(|| y as usize * self.nx + x as usize)
    }
    fn quad(&self, i: usize) -> Option<[usize; 4]> {
        Some([
            i,
            self.offset(i, 1, 0)?,
            self.offset(i, 1, 1)?,
            self.offset(i, 0, 1)?,
        ])
    }
    fn basin_quad(
        &self,
        d: &Domain<'_>,
        ids: [usize; 4],
        flooded: &atlas_hpc::BitSet,
        level: f64,
    ) -> [Vertex; 4] {
        let mut vertices = [Vertex {
            p: [0.; 2],
            level: [0.; 2],
        }; 4];
        for (v, &i) in vertices.iter_mut().zip(&ids) {
            let mut p = self.points[i];
            if let Some(width) = d.wrap.filter(|_| self.wrap) {
                p[0] -= ((p[0] - self.points[ids[0]][0]) / width).round() * width;
            }
            let s = self.sites[i];
            let depth = level - s.height;
            // Neighbouring outlets can lie below the same datum. They are on the
            // far side of the pass and cannot contribute a second flooded lobe.
            let included = flooded.has(i);
            let depth = if included { depth } else { -depth.abs() };
            let land = if self.active.has(i) {
                s.coast
            } else {
                -self.step[0]
            };
            *v = Vertex {
                p,
                level: [depth, land.clamp(-self.step[0], self.step[0])],
            };
        }
        vertices
    }
}
/// Resample a square the field's edge crosses at the terrain samples between stations.
/// Without `at`, the field between stations is interpolated from the corners.
/// A field at any point, given the value interpolated there between stations.
pub(super) type FieldAt<'a> = dyn Fn(Point, f64) -> Result<f64, String> + 'a;
fn refine_field(
    corners: [Vertex; 4],
    at: Option<&FieldAt<'_>>,
    parts: &mut Vec<Geometry>,
) -> Result<(), String> {
    const INTERVALS: usize = 3;
    let mut vertices = Vec::with_capacity((INTERVALS + 1).pow(2));
    for j in 0..=INTERVALS {
        for i in 0..=INTERVALS {
            let u = i as f64 / INTERVALS as f64;
            let v = j as f64 / INTERVALS as f64;
            let weights = [(1. - u) * (1. - v), u * (1. - v), u * v, (1. - u) * v];
            if let Some(k) = weights.iter().position(|w| *w == 1.) {
                vertices.push(corners[k]);
                continue;
            }
            let p = std::array::from_fn(|k| {
                weights
                    .iter()
                    .zip(corners)
                    .map(|(w, c)| w * c.p[k])
                    .sum::<f64>()
            });
            let blended = || {
                weights
                    .iter()
                    .zip(corners)
                    .map(|(w, c)| w * c.level[0])
                    .sum::<f64>()
            };
            let value = at.map_or_else(|| Ok(blended()), |at| at(p, blended()))?;
            // Only the group's own stations lend it ground; a neighbouring group's
            // field stays outside.
            let assigned = weights
                .iter()
                .zip(corners)
                .any(|(&w, c)| w > 0. && c.level[0] > 0.);
            vertices.push(Vertex {
                p,
                level: [if assigned { value } else { -value.abs() }, 1.],
            });
        }
    }
    for j in 0..INTERVALS {
        for i in 0..INTERVALS {
            let a = j * (INTERVALS + 1) + i;
            let b = a + 1;
            let c = b + INTERVALS + 1;
            let e = c - 1;
            face([vertices[a], vertices[b], vertices[c]], parts);
            face([vertices[a], vertices[c], vertices[e]], parts);
        }
    }
    Ok(())
}
fn refine_quad(
    corners: [Vertex; 4],
    level: f64,
    bed: &CoastDistance<'_>,
    parts: &mut Vec<Geometry>,
) -> Result<(), String> {
    // The drainage stations are spaced at three terrain samples. Recover those
    // intermediate elevations without changing the pass, basin or receiver.
    const INTERVALS: usize = 3;
    let mut vertices = Vec::with_capacity((INTERVALS + 1).pow(2));
    for j in 0..=INTERVALS {
        for i in 0..=INTERVALS {
            let u = i as f64 / INTERVALS as f64;
            let v = j as f64 / INTERVALS as f64;
            let weights = [(1. - u) * (1. - v), u * (1. - v), u * v, (1. - u) * v];
            if let Some(k) = weights.iter().position(|w| *w == 1.) {
                vertices.push(corners[k]);
                continue;
            }
            let blend =
                |values: [f64; 4]| weights.iter().zip(values).map(|(w, v)| w * v).sum::<f64>();
            let p = std::array::from_fn(|k| blend(corners.map(|c| c.p[k])));
            let land = blend(corners.map(|c| c.level[1]));
            let depth = level - bed(p)?;
            let assigned = weights
                .iter()
                .zip(corners)
                .any(|(&w, c)| w > 0. && c.level[0] > 0.);
            vertices.push(Vertex {
                p,
                level: [if assigned { depth } else { -depth.abs() }, land],
            });
        }
    }
    for j in 0..INTERVALS {
        for i in 0..INTERVALS {
            let a = j * (INTERVALS + 1) + i;
            let b = a + 1;
            let c = b + INTERVALS + 1;
            let e = c - 1;
            face([vertices[a], vertices[b], vertices[c]], parts);
            face([vertices[a], vertices[c], vertices[e]], parts);
        }
    }
    Ok(())
}
impl WaterNetwork {
    /// Contour the effective bed at each authorized mouth, then cut away accepted
    /// land and protected ground. A support polygon by itself says nothing about
    /// whether the deposited material breaks the water surface.
    pub fn emerged_shore(
        &self,
        k: &dyn SpatialKernel,
        accepted_land: &Geometry,
        base_bed: &dyn Fn(Point) -> Result<f64, String>,
    ) -> Result<Vec<(Id, Geometry)>, String> {
        let works = Earthworks::new(k, &self.amendments)?;
        let mut added = Vec::new();
        for op in self
            .amendments
            .iter()
            .filter(|a| a.kind == Earthwork::ShoreAccretion && a.displacement_m > 0.)
        {
            let Some(sea) = k
                .overlay(&op.support, accepted_land, Overlay::Difference)?
                .and_then(atlas_map::regions::polygon)
            else {
                continue;
            };
            for shore in atlas_map::regions::parts(&sea) {
                if let Some(g) = emergence(k, &works, &shore, op, base_bed)? {
                    added.push((op.cause, g));
                }
            }
        }
        Ok(added)
    }
}
fn emergence(
    k: &dyn SpatialKernel,
    works: &Earthworks<'_>,
    shore: &Geometry,
    op: &Amendment,
    base_bed: &dyn Fn(Point) -> Result<f64, String>,
) -> Result<Option<Geometry>, String> {
    let b = k.bounds(shore)?;
    let step = op.radius_m / 6.;
    if !step.is_finite() || step <= 0. {
        return Err("A deposit needs a finite positive radius".into());
    }
    let nx = ((b.2 - b.0) / step).ceil().max(1.) as usize;
    let ny = ((b.3 - b.1) / step).ceil().max(1.) as usize;
    let mut parts = vec![];
    let row = |j: usize| -> Result<Vec<Vertex>, String> {
        (0..=nx)
            .map(|i| {
                let p = crate::spatial::at(b, i as f64 / nx as f64, j as f64 / ny as f64);
                let z = base_bed(p)?;
                if !z.is_finite() {
                    return Err("Nonfinite coastal bed height".into());
                }
                Ok(Vertex {
                    p,
                    level: emergence_levels(works, p, z, op.cause)?,
                })
            })
            .collect()
    };
    let mut previous = row(0)?;
    for j in 1..=ny {
        let upper = row(j)?;
        for i in 0..nx {
            face([previous[i], previous[i + 1], upper[i + 1]], &mut parts);
            face([previous[i], upper[i + 1], upper[i]], &mut parts);
        }
        previous = upper;
    }
    if parts.is_empty() {
        return Ok(None);
    }
    let Some(g) = k.union_all(&parts)? else {
        return Ok(None);
    };
    Ok(k.overlay(&g, shore, Overlay::Intersection)?
        .and_then(atlas_map::regions::polygon))
}
fn emergence_levels(
    works: &Earthworks<'_>,
    p: Point,
    base: f64,
    cause: Id,
) -> Result<[f64; 2], String> {
    let (mut cut, mut fill, mut mouth) = (0_f64, 0_f64, 0_f64);
    works.visit(p, |a, v| {
        cut = cut.min(v);
        if a.kind != Earthwork::ShoreAccretion {
            fill = fill.max(v);
        } else if a.cause == cause {
            mouth = mouth.max(v);
        }
    })?;
    let before = base + cut + fill;
    Ok([base + cut + mouth.max(fill), -before.max(base)])
}
