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
