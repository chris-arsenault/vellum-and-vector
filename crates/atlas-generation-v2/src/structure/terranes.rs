//! The interior of a continent as an assembly of terranes: blocks of very different
//! size grown from scattered seeds over a small partition of the rock. Growth runs
//! cheaper along a structural grain that curves across the continent and dearer
//! through rough ground, so blocks are elongated, interlocking and irregular rather
//! than ordered bands.
use super::*;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

pub(super) struct Terrane {
    pub geometry: Geometry,
    /// The block's share of the interior, before clipping.
    pub share: f64,
    pub strike: f64,
}

#[derive(Clone, Copy)]
pub(super) struct TerraneSpec {
    pub bearing: f64,
    pub scale: f64,
    pub count: usize,
    pub octaves: usize,
    pub floor_m: f64,
}

#[derive(Clone, Copy)]
struct SiteCell {
    point: Point,
    origin: Point,
    step: Point,
    grid: [u32; 2],
    depth: u8,
}

struct GraphMesh {
    cells: Vec<SiteCell>,
    links: Vec<Vec<u32>>,
    base_spacing: f64,
}

fn delaunay_links(k: &dyn SpatialKernel, cells: &[SiteCell]) -> Result<Vec<Vec<u32>>, String> {
    let positions: Vec<_> = cells.iter().map(|c| Position::XY(c.point)).collect();
    let mut links = vec![vec![]; cells.len()];
    for [a, c] in k.delaunay_edges(&positions)? {
        if a != c && !links[a].contains(&(c as u32)) {
            links[a].push(c as u32);
            links[c].push(a as u32);
        }
    }
    Ok(links)
}

impl GraphMesh {
    fn over(k: &dyn SpatialKernel, b: Bounds, draw: Chance) -> Result<Self, String> {
        let (w, h) = (b.2 - b.0, b.3 - b.1);
        // About 2,500 initial sites set the macro terrane blocks before dyadic contact passes.
        let spacing = (w * h / 2_500.).sqrt().max(1.);
        let cols = (w / spacing).ceil().max(3.) as usize;
        let rows = (h / spacing).ceil().max(3.) as usize;
        let step = [w / cols as f64, h / rows as f64];
        let cells: Vec<_> = (0..cols * rows)
            .map(|i| {
                let (gx, gy) = ((i % cols) as u32, (i / cols) as u32);
                let (x, y) = (f64::from(gx), f64::from(gy));
                let origin = [b.0 + x * step[0], b.1 + y * step[1]];
                let point = [
                    origin[0] + draw.between([x, y], [0.1, 0.9]) * step[0],
                    origin[1] + draw.between([x, y + 977.], [0.1, 0.9]) * step[1],
                ];
                SiteCell {
                    point,
                    origin,
                    step,
                    grid: [gx, gy],
                    depth: 0,
                }
            })
            .collect();
        let links = delaunay_links(k, &cells)?;
        Ok(Self {
            cells,
            links,
            base_spacing: spacing,
        })
    }
}

struct GrowthField<'a> {
    strike: &'a dyn Fn(Point) -> f64,
    macro_rough: &'a crate::chance::Noise,
    fine_rough: Option<(&'a crate::chance::Fractal, f64)>,
    shares: &'a [f64],
    stretch: &'a [f64],
}

impl GrowthField<'_> {
    fn edge_cost(&self, a: Point, b: Point, t: usize) -> f64 {
        let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
        let (s, co) = (self.strike)(mid).sin_cos();
        let d = [b[0] - a[0], b[1] - a[1]];
        let along = (d[0] * co + d[1] * s).abs() / self.stretch[t];
        let across = (-d[0] * s + d[1] * co).abs();
        let fine = self.fine_rough.map_or(0., |(f, fid)| {
            (0.45 * f.sample(mid, fid) / 0.08).clamp(-0.9, 0.9)
        });
        along.hypot(across) * (1.1 * self.macro_rough.signed(mid) + fine).exp()
            / self.shares[t].sqrt()
    }
}

fn seed_locked_rim(
    mesh: &GraphMesh,
    owner: &[usize],
    best: &mut [f64],
    field: &GrowthField<'_>,
) -> BinaryHeap<Reverse<(i64, usize, usize)>> {
    let mut queue = BinaryHeap::new();
    for (i, &t) in owner.iter().enumerate() {
        if t == usize::MAX {
            continue;
        }
        let base_c = best[i];
        for &j in &mesh.links[i] {
            let j = j as usize;
            if owner[j] != usize::MAX {
                continue;
            }
            let c = base_c + field.edge_cost(mesh.cells[i].point, mesh.cells[j].point, t);
            if c < best[j] {
                best[j] = c;
                queue.push(Reverse(((c * 1e3) as i64, j, t)));
            }
        }
    }
    queue
}

fn flood_from_locked(
    mesh: &GraphMesh,
    owner: &mut [usize],
    best: &mut [f64],
    field: &GrowthField<'_>,
) {
    let mut queue = seed_locked_rim(mesh, owner, best, field);
    while let Some(Reverse((c, i, t))) = queue.pop() {
        let c = c as f64 / 1e3;
        if owner[i] != usize::MAX {
            continue;
        }
        owner[i] = t;
        for &j in &mesh.links[i] {
            let j = j as usize;
            if owner[j] != usize::MAX {
                continue;
            }
            let next = c + field.edge_cost(mesh.cells[i].point, mesh.cells[j].point, t);
            if next < best[j] {
                best[j] = next;
                queue.push(Reverse(((next * 1e3) as i64, j, t)));
            }
        }
    }
}

fn contact_split_mask(mesh: &GraphMesh, owner: &[usize]) -> (Vec<bool>, Vec<bool>) {
    let mut on_contact = vec![false; mesh.cells.len()];
    for (i, &ti) in owner.iter().enumerate() {
        if ti != usize::MAX
            && mesh.links[i]
                .iter()
                .any(|&j| owner[j as usize] != usize::MAX && owner[j as usize] != ti)
        {
            on_contact[i] = true;
        }
    }
    let mut split = on_contact.clone();
    // Enforce 2:1 grading across Delaunay neighbors while keeping grading-only cells locked.
    loop {
        let mut added = false;
        for i in 0..mesh.cells.len() {
            if !split[i] {
                continue;
            }
            let d = mesh.cells[i].depth;
            for &j in &mesh.links[i] {
                let j = j as usize;
                if !split[j] && mesh.cells[j].depth < d {
                    split[j] = true;
                    added = true;
                }
            }
        }
        if !added {
            break;
        }
    }
    (on_contact, split)
}

fn split_contact_cells(
    cells: &[SiteCell],
    owner: &[usize],
    best: &[f64],
    (on_contact, split): (&[bool], &[bool]),
    draw: Chance,
) -> (Vec<SiteCell>, Vec<usize>, Vec<f64>) {
    let extra = split.iter().filter(|&&s| s).count() * 3;
    let mut next_cells = Vec::with_capacity(cells.len() + extra);
    let mut next_owner = Vec::with_capacity(cells.len() + extra);
    let mut next_best = Vec::with_capacity(cells.len() + extra);
    for (i, &cell) in cells.iter().enumerate() {
        if !split[i] {
            next_cells.push(cell);
            next_owner.push(owner[i]);
            next_best.push(best[i]);
            continue;
        }
        let free = on_contact[i];
        let half = [cell.step[0] * 0.5, cell.step[1] * 0.5];
        for sy in 0..2u32 {
            for sx in 0..2u32 {
                let gx = cell.grid[0] * 2 + sx;
                let gy = cell.grid[1] * 2 + sy;
                let (kx, ky) = (f64::from(gx), f64::from(gy));
                let origin = [
                    cell.origin[0] + f64::from(sx) * half[0],
                    cell.origin[1] + f64::from(sy) * half[1],
                ];
                let point = [
                    origin[0] + draw.between([kx, ky], [0.14, 0.86]) * half[0],
                    origin[1] + draw.between([kx, ky + 977.], [0.14, 0.86]) * half[1],
                ];
                next_cells.push(SiteCell {
                    point,
                    origin,
                    step: half,
                    grid: [gx, gy],
                    depth: cell.depth + 1,
                });
                next_owner.push(if free { usize::MAX } else { owner[i] });
                next_best.push(if free { f64::INFINITY } else { best[i] });
            }
        }
    }
    (next_cells, next_owner, next_best)
}

/// Divide `rock` into `spec.count` terranes about the regional `bearing`, refining
/// contacts dyadically over `spec.octaves` telescoping passes.
pub(super) fn partition(
    k: &dyn SpatialKernel,
    rock: &Geometry,
    spec: TerraneSpec,
    draw: Chance,
) -> Result<Vec<Terrane>, String> {
    let bounds = k.bounds(rock)?;
    let mut mesh = GraphMesh::over(k, bounds, draw.nth(1))?;
    let positions: Vec<_> = mesh.cells.iter().map(|c| Position::XY(c.point)).collect();
    let inside = k.covers_points(rock, &positions)?;
    let seed_ids = seeds(&mesh, &inside, spec.count, draw);
    if seed_ids.is_empty() {
        return Ok(vec![]);
    }
    let seed_points: Vec<Point> = seed_ids.iter().map(|&s| mesh.cells[s].point).collect();
    let grain = draw.nth(2).noise(spec.scale * 0.9, 2);
    let strike = |p: Point| spec.bearing + 1.1 * grain.signed(p);
    let macro_rough = draw.nth(3).noise((spec.scale * 0.145).max(35_000.), 4);
    let fine_rough = crate::chance::Fractal::new(
        draw.nth(7),
        (mesh.base_spacing * 1.6).max(1_000.),
        7,
        2.,
        0.55,
        crate::chance::FractalShape::Fbm,
    )
    .expect("positive terrane fine roughness spectrum");
    let shares: Vec<f64> = (0..seed_points.len())
        .map(|t| draw.nth(4).long_tail([t as f64, 0.], 1.2))
        .collect();
    let stretch: Vec<f64> = (0..seed_points.len())
        .map(|t| draw.nth(5).between([t as f64, 0.], [1.2, 3.6]))
        .collect();
    let mut owner = vec![usize::MAX; mesh.cells.len()];
    let mut best = vec![f64::INFINITY; mesh.cells.len()];
    for (t, &s) in seed_ids.iter().enumerate() {
        owner[s] = t;
        best[s] = 0.;
    }
    let mut current_h = mesh.base_spacing;
    flood_from_locked(
        &mesh,
        &mut owner,
        &mut best,
        &GrowthField {
            strike: &strike,
            macro_rough: &macro_rough,
            fine_rough: None,
            shares: &shares,
            stretch: &stretch,
        },
    );
    for pass in 1..=spec.octaves.min(5) {
        if current_h * 0.5 < spec.floor_m {
            break;
        }
        let (on_contact, split) = contact_split_mask(&mesh, &owner);
        if !on_contact.iter().any(|&s| s) {
            break;
        }
        let (next_cells, mut next_owner, mut next_best) = split_contact_cells(
            &mesh.cells,
            &owner,
            &best,
            (&on_contact, &split),
            draw.nth(10 + pass as i32),
        );
        let links = delaunay_links(k, &next_cells)?;
        mesh.cells = next_cells;
        mesh.links = links;
        current_h *= 0.5;
        flood_from_locked(
            &mesh,
            &mut next_owner,
            &mut next_best,
            &GrowthField {
                strike: &strike,
                macro_rough: &macro_rough,
                fine_rough: Some((&fine_rough, current_h * 1.4)),
                shares: &shares,
                stretch: &stretch,
            },
        );
        owner = next_owner;
        best = next_best;
    }
    assemble_terranes(
        k,
        rock,
        bounds,
        &mesh,
        &owner,
        (&seed_points, &shares, &strike, current_h * 0.75),
    )
}

#[expect(
    clippy::type_complexity,
    reason = "Internal helper grouping per-seed metadata and final rounding reach"
)]
fn assemble_terranes(
    k: &dyn SpatialKernel,
    rock: &Geometry,
    bounds: Bounds,
    mesh: &GraphMesh,
    owner: &[usize],
    (seed_points, shares, strike, reach): (&[Point], &[f64], &dyn Fn(Point) -> f64, f64),
) -> Result<Vec<Terrane>, String> {
    let final_positions: Vec<_> = mesh.cells.iter().map(|c| Position::XY(c.point)).collect();
    let voronoi = k.voronoi_cells(&final_positions, bounds)?;
    let total: f64 = shares.iter().sum();
    let mut terranes = vec![];
    for (t, &seed_pt) in seed_points.iter().enumerate() {
        let cells: Vec<_> = (0..mesh.cells.len())
            .filter(|&i| owner[i] == t)
            .filter_map(|i| voronoi.get(i).and_then(Clone::clone))
            .collect();
        let Some(block) = (if cells.is_empty() {
            None
        } else {
            k.union_all(&cells)?
        }) else {
            continue;
        };
        if let Some(geometry) = k
            .overlay(&block, rock, Overlay::Intersection)?
            .and_then(polygon)
        {
            terranes.push(Terrane {
                geometry,
                share: shares[t] / total,
                strike: strike(seed_pt),
            });
        }
    }
    rounded(k, rock, terranes, reach)
}

/// Contacts drawn through lattice cells step from cell to cell. Close and then open
/// each block by `reach` so its contacts curve, carving the blocks from the rock in
/// turn so they still divide it exactly. Ground no rounded block claims goes back to
/// the block it came from.
fn rounded(
    k: &dyn SpatialKernel,
    rock: &Geometry,
    blocks: Vec<Terrane>,
    reach: f64,
) -> Result<Vec<Terrane>, String> {
    let smooth = |g: &Geometry| -> Result<Option<Geometry>, String> {
        let Some(closed) = k
            .buffer(g, reach)?
            .and_then(|g| k.buffer(&g, -reach).ok().flatten())
        else {
            return Ok(None);
        };
        Ok(k.buffer(&closed, -reach)?
            .and_then(|g| k.buffer(&g, reach).ok().flatten()))
    };
    let mut remaining = Some(rock.clone());
    let mut shapes: Vec<Vec<Geometry>> = vec![vec![]; blocks.len()];
    for (t, b) in blocks.iter().enumerate() {
        let (Some(rest), Some(round)) = (remaining.clone(), smooth(&b.geometry)?) else {
            continue;
        };
        if let Some(shape) = k
            .overlay(&rest, &round, Overlay::Intersection)?
            .and_then(polygon)
        {
            remaining = k
                .overlay(&rest, &shape, Overlay::Difference)?
                .and_then(polygon);
            shapes[t].push(shape);
        }
    }
    if let Some(rest) = remaining {
        for part in crate::continents::polygons(&rest)? {
            let piece = Geometry::Polygon {
                coordinates: part.clone(),
            };
            let at = k.interior_position(&piece)?;
            let home = blocks
                .iter()
                .position(|b| k.covers_points(&b.geometry, &[at]).is_ok_and(|c| c[0]))
                .unwrap_or(0);
            shapes[home].push(piece);
        }
    }
    let mut out = vec![];
    for (b, parts) in blocks.into_iter().zip(shapes) {
        if let Some(geometry) = (if parts.is_empty() {
            None
        } else {
            k.union_all(&parts)?
        })
        .and_then(polygon)
        {
            out.push(Terrane { geometry, ..b });
        }
    }
    Ok(out)
}

/// Seeds scattered over the rock, each the farthest of a few drawn candidates from
/// those already placed, so blocks spread without lining up.
fn seeds(mesh: &GraphMesh, inside: &[bool], count: usize, draw: Chance) -> Vec<usize> {
    let eligible: Vec<usize> = (0..inside.len()).filter(|&i| inside[i]).collect();
    if eligible.is_empty() {
        return vec![];
    }
    let mut chosen: Vec<usize> = vec![];
    for t in 0..count {
        let pick = (0..6)
            .map(|c| eligible[draw.nth(6).one_of([t as f64, c as f64], eligible.len())])
            .max_by(|&a, &b| {
                let room = |i: usize| {
                    chosen
                        .iter()
                        .map(|&s| {
                            let (p, q) = (mesh.cells[i].point, mesh.cells[s].point);
                            (p[0] - q[0]).hypot(p[1] - q[1])
                        })
                        .fold(f64::INFINITY, f64::min)
                };
                room(a).total_cmp(&room(b))
            });
        if let Some(p) = pick.filter(|p| !chosen.contains(p)) {
            chosen.push(p);
        }
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_map::regions::rectangle;
    use atlas_spatial::geometry::NativeGeos;

    #[test]
    fn terranes_differ_in_size_and_lie_along_the_grain() {
        let k = NativeGeos::new(0.01).unwrap();
        let rock = rectangle(Bounds(0., 0., 2_000_000., 1_200_000.));
        let spec = |bearing, octaves| TerraneSpec {
            bearing,
            scale: 1_500_000.,
            count: 9,
            octaves,
            floor_m: 1_000.,
        };
        let blocks = partition(&k, &rock, spec(0., 0), Chance::for_seed(8, "terranes")).unwrap();
        assert!(blocks.len() >= 7, "{} terranes", blocks.len());
        let areas: Vec<f64> = blocks
            .iter()
            .map(|b| k.area(&b.geometry).unwrap())
            .collect();
        let total: f64 = areas.iter().sum();
        assert!(
            (total - k.area(&rock).unwrap()).abs() < 0.01 * total,
            "blocks cover the rock"
        );
        let largest = areas.iter().copied().fold(0., f64::max);
        let smallest = areas.iter().copied().fold(f64::INFINITY, f64::min);
        assert!(largest > 4. * smallest, "sizes {largest} vs {smallest}");
        // Turning the grain a quarter turn turns the blocks with it.
        let aspect = |bearing: f64| {
            let blocks =
                partition(&k, &rock, spec(bearing, 0), Chance::for_seed(8, "terranes")).unwrap();
            blocks
                .iter()
                .map(|b| {
                    let g = k.bounds(&b.geometry).unwrap();
                    ((g.2 - g.0) / (g.3 - g.1)).ln()
                })
                .sum::<f64>()
                / blocks.len() as f64
        };
        let (east, north) = (aspect(0.), aspect(std::f64::consts::FRAC_PI_2));
        assert!(
            east > north + 0.3,
            "log aspect along east {east}, along north {north}"
        );
    }

    #[test]
    fn adaptive_terrane_contacts_refine_boundary_detail_while_preserving_macro_block_areas() {
        let k = NativeGeos::new(0.01).unwrap();
        let rock = rectangle(Bounds(0., 0., 2_000_000., 1_200_000.));
        let run = |octaves| {
            partition(
                &k,
                &rock,
                TerraneSpec {
                    bearing: 0.3,
                    scale: 1_500_000.,
                    count: 8,
                    octaves,
                    floor_m: 1_200.,
                },
                Chance::for_seed(21, "terranes"),
            )
            .unwrap()
        };
        let coarse = run(0);
        let fine = run(3);
        assert_eq!(coarse.len(), fine.len());
        let total_perimeter = |blocks: &[Terrane]| -> f64 {
            blocks
                .iter()
                .map(|b| {
                    let boundary = k.boundary(&b.geometry).unwrap().unwrap();
                    k.length(&boundary).unwrap()
                })
                .sum()
        };
        let p_coarse = total_perimeter(&coarse);
        let p_fine = total_perimeter(&fine);
        assert!(
            p_fine > p_coarse * 1.12,
            "8x dyadic terrane contacts ({p_fine:.0} m) must resolve finer interlocking sutures than 1x ({p_coarse:.0} m)"
        );
        for (c, f) in coarse.iter().zip(&fine) {
            let ac = k.area(&c.geometry).unwrap();
            let af = k.area(&f.geometry).unwrap();
            assert!(
                (ac - af).abs() < 0.12 * ac.max(af),
                "macro terrane block area drifted: 1x {ac:.0} vs 8x {af:.0}"
            );
        }
    }
}
