//! Field-draped Diffusion-Limited Aggregation (`DLA`) on a square lattice, driven by [`Chance`].
//!
//! Walkers spawn from an importance distribution over cells (`spawn_weights`) and attach to an
//! occupied cluster neighbour with probability `stick_prob[cell]`, draping dendritic ridge knots
//! or branching structures preferentially onto high base-potential ground.
use super::Chance;

const DX: [isize; 8] = [1, 1, 0, -1, -1, -1, 0, 1];
const DY: [isize; 8] = [0, 1, 1, 1, 0, -1, -1, -1];

/// Realized DLA tree over an `n × n` grid in unit `[0, 1] × [0, 1]` coordinates.
#[derive(Clone, Debug)]
pub struct DlaTree {
    /// Smoothed `[u, v]` positions in `[0, 1]²` for each occupied node `0..positions.len()`.
    pub positions: Vec<[f64; 2]>,
    /// Parent node index in `0..positions.len()`, or `None` for seed roots.
    pub parent: Vec<Option<usize>>,
    /// Normalized leaf-distance hierarchy weight in `(0, 1]` per node (`1.0` on primary trunk).
    pub hierarchy: Vec<f64>,
    /// Indices of significant branch junctions (`>= 2` children with leaf depth `>= 3`).
    pub junctions: Vec<usize>,
}

fn spawn_distribution(spawn_weights: &[f64]) -> Vec<f64> {
    let total_cells = spawn_weights.len();
    let mut cdf = Vec::with_capacity(total_cells);
    let mut running = 0.0_f64;
    for &w in spawn_weights {
        if w.is_finite() && w > 0. {
            running += w;
        }
        cdf.push(running);
    }
    if running <= 1e-15 {
        running = total_cells as f64;
        for (i, slot) in cdf.iter_mut().enumerate() {
            *slot = (i + 1) as f64;
        }
    }
    for slot in &mut cdf {
        *slot /= running;
    }
    cdf
}

/// Grow a field-biased DLA tree on an `n × n` lattice.
#[expect(
    clippy::too_many_arguments,
    reason = "Separate lattice fields and walk limits match the native and V2 callers"
)]
pub fn dla_tree(
    chance: Chance,
    n: usize,
    stick_prob: &[f64],
    spawn_weights: &[f64],
    seeds: &[usize],
    particles: usize,
    max_steps: usize,
) -> Result<DlaTree, &'static str> {
    let total_cells = n.checked_mul(n).ok_or("DLA grid overflow")?;
    if n < 4
        || stick_prob.len() != total_cells
        || spawn_weights.len() != total_cells
        || seeds.is_empty()
    {
        return Err("DLA grid requires n >= 4, matching n*n field slices, and at least one seed");
    }

    let cdf = spawn_distribution(spawn_weights);

    // -2 = empty, -1 = seed root, >= 0 = parent cell index
    let mut cell_parent = vec![-2_i32; total_cells];
    let mut order: Vec<usize> = Vec::with_capacity(particles + seeds.len());
    for &s in seeds {
        if s < total_cells && cell_parent[s] == -2 {
            cell_parent[s] = -1;
            order.push(s);
        }
    }
    if order.is_empty() {
        return Err("DLA seeds out of range");
    }

    let mut draws = chance.stream(0xD1A0_7BEE_u64);
    let mut stuck = 0usize;
    let max_attempts = particles.saturating_mul(55).max(64);
    let mut attempts = 0usize;
    let ni = n as isize;

    while stuck < particles && attempts < max_attempts {
        attempts += 1;
        let r = draws.uniform();
        let start = cdf.partition_point(|&c| c < r).min(total_cells - 1);
        if cell_parent[start] != -2 {
            continue;
        }
        let mut x = (start % n) as isize;
        let mut y = (start / n) as isize;
        for _ in 0..max_steps {
            let mut nb = [0usize; 8];
            let mut k = 0usize;
            for d in 0..8 {
                let xx = x + DX[d];
                let yy = y + DY[d];
                if xx < 0 || yy < 0 || xx >= ni || yy >= ni {
                    continue;
                }
                let j = (yy as usize) * n + (xx as usize);
                if cell_parent[j] != -2 {
                    nb[k] = j;
                    k += 1;
                }
            }
            let idx = (y as usize) * n + (x as usize);
            if k > 0 && draws.uniform() < stick_prob[idx].clamp(0.01, 1.0) {
                let pick = ((draws.uniform() * k as f64) as usize).min(k - 1);
                cell_parent[idx] = nb[pick] as i32;
                order.push(idx);
                stuck += 1;
                break;
            }
            let dir = ((draws.uniform() * 8.0) as usize).min(7);
            let xx = x + DX[dir];
            let yy = y + DY[dir];
            if xx < 0 || yy < 0 || xx >= ni || yy >= ni {
                break;
            }
            if cell_parent[(yy as usize) * n + (xx as usize)] != -2 {
                continue;
            }
            x = xx;
            y = yy;
        }
    }

    let cnt = order.len();
    let mut node_of_cell = vec![usize::MAX; total_cells];
    for (nid, &cell) in order.iter().enumerate() {
        node_of_cell[cell] = nid;
    }

    let mut parent: Vec<Option<usize>> = Vec::with_capacity(cnt);
    let mut positions: Vec<[f64; 2]> = Vec::with_capacity(cnt);
    let inv_n = 1.0 / n as f64;
    for &cell in &order {
        let p = cell_parent[cell];
        parent.push(if p >= 0 {
            let pid = node_of_cell[p as usize];
            (pid < cnt).then_some(pid)
        } else {
            None
        });
        let jx = (draws.uniform() - 0.5) * 0.70;
        let jy = (draws.uniform() - 0.5) * 0.70;
        let u = ((cell % n) as f64 + 0.5 + jx).clamp(0.0, n as f64) * inv_n;
        let v = ((cell / n) as f64 + 0.5 + jy).clamp(0.0, n as f64) * inv_n;
        positions.push([u, v]);
    }

    // 4-pass tree-Laplacian fairing removes square-grid stair-stepping while preserving topology.
    let mut acc = vec![[0.0_f64; 2]; cnt];
    let mut deg = vec![1.0_f64; cnt];
    for _ in 0..4 {
        acc.copy_from_slice(&positions);
        deg.fill(1.0);
        for k in 0..cnt {
            if let Some(p) = parent[k] {
                acc[k][0] += positions[p][0];
                acc[k][1] += positions[p][1];
                deg[k] += 1.0;
                acc[p][0] += positions[k][0];
                acc[p][1] += positions[k][1];
                deg[p] += 1.0;
            }
        }
        for k in 0..cnt {
            positions[k][0] = 0.5 * positions[k][0] + 0.5 * (acc[k][0] / deg[k]);
            positions[k][1] = 0.5 * positions[k][1] + 0.5 * (acc[k][1] / deg[k]);
        }
    }

    let mut leaf_depth = vec![0_u32; cnt];
    for k in (0..cnt).rev() {
        if let Some(p) = parent[k] {
            leaf_depth[p] = leaf_depth[p].max(leaf_depth[k] + 1);
        }
    }
    let max_depth = (*leaf_depth.iter().max().unwrap_or(&1)).max(1) as f64;
    let hierarchy: Vec<f64> = leaf_depth
        .iter()
        .map(|&d| 0.06 + 0.94 * (d as f64 / (0.30 * max_depth)).min(1.0).powf(0.60))
        .collect();

    let mut sig_children = vec![0_u16; cnt];
    for k in 0..cnt {
        if leaf_depth[k] >= 3 {
            if let Some(p) = parent[k] {
                sig_children[p] = sig_children[p].saturating_add(1);
            }
        }
    }
    let junctions: Vec<usize> = (0..cnt).filter(|&k| sig_children[k] >= 2).collect();

    Ok(DlaTree {
        positions,
        parent,
        hierarchy,
        junctions,
    })
}
