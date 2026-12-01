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

struct Lattice {
    sites: Vec<Point>,
    cells: Vec<Option<Geometry>>,
    links: Vec<Vec<u32>>,
    spacing: f64,
}
impl Lattice {
    fn over(k: &dyn SpatialKernel, b: Bounds, draw: Chance) -> Result<Self, String> {
        let (w, h) = (b.2 - b.0, b.3 - b.1);
        // About 2,500 sites whatever the continent's size: boundaries are drawn at a
        // fortieth to a sixtieth of its extent.
        let spacing = (w * h / 2_500.).sqrt().max(1.);
        let cols = (w / spacing).ceil().max(3.) as usize;
        let rows = (h / spacing).ceil().max(3.) as usize;
        let sites: Vec<_> = (0..cols * rows)
            .map(|i| {
                let (x, y) = ((i % cols) as f64, (i / cols) as f64);
                at(
                    b,
                    (x + draw.between([x, y], [0.1, 0.9])) / cols as f64,
                    (y + draw.between([x, y + 977.], [0.1, 0.9])) / rows as f64,
                )
            })
            .collect();
        let positions: Vec<_> = sites.iter().copied().map(Position::XY).collect();
        let cells = k.voronoi_cells(&positions, b)?;
        let mut links = vec![vec![]; sites.len()];
        for [a, c] in k.delaunay_edges(&positions)? {
            if a != c && !links[a].contains(&(c as u32)) {
                links[a].push(c as u32);
                links[c].push(a as u32);
            }
        }
        Ok(Self {
            sites,
            cells,
            links,
            spacing,
        })
    }
}

/// Divide `rock` into `count` terranes about the regional `bearing`.
pub(super) fn partition(
    k: &dyn SpatialKernel,
    rock: &Geometry,
    (bearing, scale): (f64, f64),
    count: usize,
    draw: Chance,
) -> Result<Vec<Terrane>, String> {
    let lattice = Lattice::over(k, k.bounds(rock)?, draw.nth(1))?;
    let positions: Vec<_> = lattice.sites.iter().copied().map(Position::XY).collect();
    let inside = k.covers_points(rock, &positions)?;
    let seeds = seeds(&lattice, &inside, count, draw);
    if seeds.is_empty() {
        return Ok(vec![]);
    }
    let grain = draw.nth(2).noise(scale * 0.9, 2);
    let strike = |p: Point| bearing + 1.1 * grain.signed(p);
    let rough = draw.nth(3).noise(lattice.spacing * 7., 4);
    let shares: Vec<f64> = (0..seeds.len())
        .map(|t| draw.nth(4).long_tail([t as f64, 0.], 1.2))
        .collect();
    let stretch: Vec<f64> = (0..seeds.len())
        .map(|t| draw.nth(5).between([t as f64, 0.], [1.2, 3.6]))
        .collect();
    // Each block claims the sites it reaches first; a larger block travels faster.
    let mut owner = vec![usize::MAX; lattice.sites.len()];
    let mut best = vec![f64::INFINITY; lattice.sites.len()];
    let mut queue = BinaryHeap::new();
    for (t, &s) in seeds.iter().enumerate() {
        best[s] = 0.;
        queue.push(Reverse((0_i64, s, t)));
    }
    while let Some(Reverse((c, i, t))) = queue.pop() {
        let c = c as f64 / 1e3;
        if owner[i] != usize::MAX {
            continue;
        }
        owner[i] = t;
        for &j in &lattice.links[i] {
            let j = j as usize;
            if owner[j] != usize::MAX {
                continue;
            }
            let (a, b) = (lattice.sites[i], lattice.sites[j]);
            let mid = [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.];
            let (s, co) = strike(mid).sin_cos();
            let d = [b[0] - a[0], b[1] - a[1]];
            let along = (d[0] * co + d[1] * s).abs() / stretch[t];
            let across = (-d[0] * s + d[1] * co).abs();
            let step = along.hypot(across) * (1.1 * rough.signed(mid)).exp() / shares[t].sqrt();
            if c + step < best[j] {
                best[j] = c + step;
                queue.push(Reverse((((c + step) * 1e3) as i64, j, t)));
            }
        }
    }
    let total: f64 = shares.iter().sum();
    let mut terranes = vec![];
    for (t, &seed) in seeds.iter().enumerate() {
        let cells: Vec<_> = (0..lattice.sites.len())
            .filter(|&i| owner[i] == t)
            .filter_map(|i| lattice.cells[i].clone())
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
                strike: strike(lattice.sites[seed]),
            });
        }
    }
    Ok(terranes)
}

/// Seeds scattered over the rock, each the farthest of a few drawn candidates from
/// those already placed, so blocks spread without lining up.
fn seeds(lattice: &Lattice, inside: &[bool], count: usize, draw: Chance) -> Vec<usize> {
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
                            let (p, q) = (lattice.sites[i], lattice.sites[s]);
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
    use atlas_gis::geometry::NativeGeos;
    use atlas_map::regions::rectangle;

    #[test]
    fn terranes_differ_in_size_and_lie_along_the_grain() {
        let k = NativeGeos::new(0.01).unwrap();
        let rock = rectangle(Bounds(0., 0., 2_000_000., 1_200_000.));
        let blocks = partition(
            &k,
            &rock,
            (0., 1_500_000.),
            9,
            Chance::for_seed(8, "terranes"),
        )
        .unwrap();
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
            let blocks = partition(
                &k,
                &rock,
                (bearing, 1_500_000.),
                9,
                Chance::for_seed(8, "terranes"),
            )
            .unwrap();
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
}
