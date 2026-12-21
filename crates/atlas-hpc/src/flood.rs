use crate::{Direction, KeyedHeap};

/// Multi-source growth on an undirected graph. Each link carries two orthogonal
/// costs, scaled independently by the winning front. Seeded sites keep their
/// label and accumulated cost, so a finer pass can reopen only disputed sites.
pub fn compete(
    sites: &mut [[f64; 2]],
    links: &[[f64; 4]],
    rates: &[[f64; 2]],
) -> Result<(), &'static str> {
    let mut graph = vec![vec![]; sites.len()];
    for &[a, b, x, y] in links {
        if a.fract() != 0. || b.fract() != 0. || a.min(b) < 0. || a.max(b) >= sites.len() as f64 {
            return Err("Invalid link");
        }
        graph[a as usize].push((b as usize, x, y));
        graph[b as usize].push((a as usize, x, y));
    }
    let mut fixed = vec![false; sites.len()];
    let mut heap = KeyedHeap::new([Direction::Ascending], Direction::Ascending);
    for (i, [label, cost]) in sites.iter_mut().enumerate() {
        if *label == -1. {
            *cost = f64::INFINITY;
        } else if label.fract() != 0. || *label < 0. || *label >= rates.len() as f64 {
            return Err("Invalid front");
        } else {
            fixed[i] = true;
            heap.push(i as u32, [*cost]);
        }
    }
    while let Some((index, [cost])) = heap.pop() {
        let i = index as usize;
        if cost > sites[i][1] {
            continue;
        }
        let label = sites[i][0];
        let [sx, sy] = rates[label as usize];
        for &(j, x, y) in &graph[i] {
            if fixed[j] {
                continue;
            }
            let candidate = cost + (x * sx).hypot(y * sy);
            if candidate < sites[j][1] {
                sites[j] = [label, candidate];
                heap.push(j as u32, [candidate]);
            }
        }
    }
    Ok(())
}

/// Steps to the eight neighbours of a raster cell, the four sides first and then the corners.
const STEPS: [f64; 8] = {
    let c = std::f64::consts::SQRT_2;
    [1., 1., 1., 1., c, c, c, c]
};

/// Neighbours of each cell in the order of [`STEPS`]. A missing one is negative.
fn neighbours(links: &[[f64; 8]]) -> Result<Vec<[u32; 8]>, &'static str> {
    links
        .iter()
        .map(|row| {
            let mut result = [u32::MAX; 8];
            for (to, &link) in result.iter_mut().zip(row) {
                if link >= links.len() as f64 || link.fract() != 0. {
                    return Err("Invalid neighbour");
                }
                if link >= 0. {
                    *to = link as u32;
                }
            }
            Ok(result)
        })
        .collect()
}

/// Fronts that each cross the ground at a pace of their own. `pace` holds one row
/// of cells for each front, and ground at nought is closed to it. A site is a front
/// and its accumulated cost, or a negative front where nothing stands yet.
/// Seeded sites keep their front. Sites no front reached stay negative.
pub fn contest(
    sites: &mut [[f64; 2]],
    links: &[[f64; 8]],
    pace: &[f64],
) -> Result<(), &'static str> {
    let count = sites.len();
    if count == 0 || links.len() != count || pace.is_empty() || !pace.len().is_multiple_of(count) {
        return Err("Fronts and ground differ in size");
    }
    let graph = neighbours(links)?;
    let mut fixed = vec![false; count];
    let mut heap = KeyedHeap::new([Direction::Ascending], Direction::Ascending);
    for (i, [front, cost]) in sites.iter_mut().enumerate() {
        if *front < 0. {
            *cost = f64::INFINITY;
        } else if front.fract() != 0. || *front >= (pace.len() / count) as f64 {
            return Err("Invalid front");
        } else {
            fixed[i] = true;
            heap.push(i as u32, [*cost]);
        }
    }
    while let Some((index, [cost])) = heap.pop() {
        let i = index as usize;
        let [front, best] = sites[i];
        if cost > best {
            continue;
        }
        let own = &pace[front as usize * count..][..count];
        for (&next, step) in graph[i].iter().zip(STEPS) {
            let j = next as usize;
            if next == u32::MAX || fixed[j] || own[j] <= 0. {
                continue;
            }
            let reach = cost + 0.5 * step * (own[i].max(0.) + own[j]);
            if reach < sites[j][1] {
                sites[j] = [front, reach];
                heap.push(next, [reach]);
            }
        }
    }
    for [front, cost] in sites {
        if *front < 0. {
            *cost = -1.;
        }
    }
    Ok(())
}

/// The cells one body takes from its seat outward, cheapest first, until it has `count`
/// of them or runs out of open ground. Ground at nought or less is closed.
pub fn claim(
    links: &[[f64; 8]],
    pace: &[f64],
    seat: usize,
    count: usize,
) -> Result<Vec<usize>, &'static str> {
    if links.len() != pace.len() || seat >= pace.len() {
        return Err("Choose a seat on the ground given");
    }
    let graph = neighbours(links)?;
    let mut best = vec![f64::INFINITY; pace.len()];
    let mut taken = Vec::with_capacity(count.min(pace.len()));
    let mut heap = KeyedHeap::new([Direction::Ascending], Direction::Ascending);
    best[seat] = 0.;
    heap.push(seat as u32, [0.]);
    while taken.len() < count {
        let Some((index, [cost])) = heap.pop() else {
            break;
        };
        let i = index as usize;
        if cost > best[i] {
            continue;
        }
        taken.push(i);
        for (&next, step) in graph[i].iter().zip(STEPS) {
            let j = next as usize;
            if next == u32::MAX || pace[j] <= 0. {
                continue;
            }
            let reach = cost + 0.5 * step * (pace[i].max(0.) + pace[j]);
            if reach < best[j] {
                best[j] = reach;
                heap.push(next, [reach]);
            }
        }
    }
    Ok(taken)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A strip of cells, each linked to the one before and after it.
    fn strip(count: usize) -> Vec<[f64; 8]> {
        (0..count as i64)
            .map(|i| {
                let mut row = [-1.; 8];
                row[0] = if i + 1 < count as i64 {
                    (i + 1) as f64
                } else {
                    -1.
                };
                row[2] = (i - 1) as f64;
                row
            })
            .collect()
    }

    #[test]
    fn a_front_with_an_easier_crossing_takes_more_ground() {
        let mut sites = vec![[-1., 0.]; 9];
        sites[0] = [0., 0.];
        sites[8] = [1., 0.];
        let pace: Vec<f64> = [vec![1.; 9], vec![3.; 9]].concat();
        contest(&mut sites, &strip(9), &pace).unwrap();
        let first = sites.iter().filter(|s| s[0] == 0.).count();
        assert!(first > 5, "{first}");
        assert_eq!(sites[8][0], 1.);
    }

    #[test]
    fn closed_ground_stops_one_front_and_lets_the_other_through() {
        let mut sites = vec![[-1., 0.]; 7];
        sites[0] = [0., 0.];
        sites[6] = [1., 0.];
        let mut pace = vec![1.; 14];
        pace[2] = 0.;
        pace[7 + 1] = 0.;
        contest(&mut sites, &strip(7), &pace).unwrap();
        let fronts: Vec<f64> = sites.iter().map(|s| s[0]).collect();
        assert_eq!(fronts, [0., 0., 1., 1., 1., 1., 1.]);
    }

    #[test]
    fn a_claim_takes_the_kindest_ground_first_and_stops_at_its_size() {
        let mut pace = vec![1.; 9];
        pace[..4].fill(9.);
        let taken = claim(&strip(9), &pace, 4, 4).unwrap();
        assert_eq!(taken, [4, 5, 6, 7]);
        pace[6] = 0.;
        pace[3] = 0.;
        assert_eq!(claim(&strip(9), &pace, 4, 4).unwrap(), [4, 5]);
    }
}
