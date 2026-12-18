//! Directional transport on a cell grid with partially reflecting line interfaces.
//! Coordinates, attenuation and turning rates are in cell units. Origins are
//! measured from the lower left corner. No phase or medium is implicit here.

type Pair = [f64; 2];
pub type Launch = [f64; 6]; // x, y, unit direction x/y, integrated flux, tag
pub type Interface = [f64; 6]; // start x/y, end x/y, reflected and absorbed fractions
pub type Arrival = [f64; 7]; // cell, tag, intensity, flux x/y, volume and interface losses

const EPS: f64 = 1e-8;

fn cross(a: Pair, b: Pair) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

struct Medium<'a> {
    cols: usize,
    cells: &'a [[f64; 3]],
    lines: &'a [Interface],
    index: Vec<Vec<usize>>,
    periodic: bool,
}

impl Medium<'_> {
    fn build_index(&mut self) {
        // Feed short contour segments directly. Long, diagonal segments
        // visit only the columns covered by each row of their span.
        let rows = self.cells.len() / self.cols;
        for (i, &[x, y, u, v, ..]) in self.lines.iter().enumerate() {
            let col = |t: f64| (x + (u - x) * t.clamp(0., 1.)).floor();
            for r in (y.min(v) - EPS) as usize..=((y.max(v) + EPS) as usize).min(rows - 1) {
                let (a, b) = if y == v {
                    (x, u)
                } else {
                    (
                        col((r as f64 - y) / (v - y)),
                        col((r as f64 + 1. - y) / (v - y)),
                    )
                };
                for c in (a.min(b) - EPS) as usize..=((a.max(b) + EPS) as usize).min(self.cols - 1)
                {
                    self.index[r * self.cols + c].push(i);
                }
            }
        }
    }

    fn hit(&self, cell: usize, p: Pair, d: Pair, length: &mut f64) -> Option<(Pair, f64, f64)> {
        let mut hit = None;
        for &i in &self.index[cell] {
            let [x, y, u, v, reflect, absorb] = self.lines[i];
            let edge = [u - x, v - y];
            let det = cross(d, edge);
            if det.abs() < f64::EPSILON {
                continue;
            }
            let offset = [x - p[0], y - p[1]];
            let t = cross(offset, edge) / det;
            if t > EPS && t <= *length && (0.0..=1.).contains(&(cross(offset, d) / det)) {
                let normal = [-edge[1], edge[0]];
                let k = -2. * det / (edge[0] * edge[0] + edge[1] * edge[1]);
                let reflected = [d[0] - k * normal[0], d[1] - k * normal[1]];
                hit = Some((reflected, reflect, absorb));
                *length = t;
            }
        }
        hit
    }
}

// Merge almost parallel arrivals of one tag only for the stored field.
// Their trajectories always travel independently, even through a crossing.
struct Field {
    heads: Vec<usize>,
    next: Vec<usize>,
    values: Vec<Arrival>,
}

impl Field {
    fn record(&mut self, cell: usize, tag: f64, direction: Pair, weight: f64, losses: Pair) {
        let mut i = self.heads[cell];
        while i != usize::MAX {
            let v = &self.values[i];
            if v[1] == tag && v[3] * direction[0] + v[4] * direction[1] > 0.99 * v[2] {
                break;
            }
            i = self.next[i];
        }
        if i == usize::MAX {
            i = self.values.len();
            self.next.push(self.heads[cell]);
            self.heads[cell] = i;
            self.values.push([cell as f64, tag, 0., 0., 0., 0., 0.]);
        }
        let v = &mut self.values[i];
        v[2] += weight;
        v[3] += direction[0] * weight;
        v[4] += direction[1] * weight;
        v[5] += losses[0];
        v[6] += losses[1];
    }
}

fn exit_distance(x: f64, d: f64) -> f64 {
    if d > 0. {
        (x.floor() + 1. - x) / d
    } else if d < 0. {
        (x.ceil() - 1. - x) / d
    } else {
        f64::INFINITY
    }
}

fn trace(m: &Medium<'_>, start: Launch, minimum: f64, field: &mut Field) {
    let mut pending = vec![start];
    while let Some([mut x, mut y, mut dx, mut dy, mut power, tag]) = pending.pop() {
        while power > minimum {
            // Step just inside the next cell or across the last interface.
            x += dx * EPS;
            y += dy * EPS;
            if m.periodic {
                x = x.rem_euclid(m.cols as f64);
            }
            if x < 0. || x >= m.cols as f64 || y < 0. || y >= (m.cells.len() / m.cols) as f64 {
                break;
            }
            let cell = y as usize * m.cols + x as usize;
            let [gx, gy, loss] = m.cells[cell];
            let d = [dx, dy];
            let mut distance = exit_distance(x, dx).min(exit_distance(y, dy));
            let hit = m.hit(cell, [x, y], d, &mut distance);
            let absorbed = power * -(-loss * distance).exp_m1();
            power -= absorbed;
            x += distance * dx;
            y += distance * dy;
            let mut stopped = 0.;
            if let Some(([rx, ry], r, a)) = hit {
                stopped = power * a;
                if power * r > minimum {
                    pending.push([x, y, rx, ry, power * r, tag]);
                }
                power *= 1. - r - a;
            } else {
                let (s, c) = (cross(d, [gx, gy]) * distance).sin_cos();
                (dx, dy) = (dx * c - dy * s, dy * c + dx * s);
            }
            if absorbed > 0. {
                field.record(cell, tag, d, absorbed / loss, [absorbed, stopped]);
            }
        }
    }
}

/// Integrate attenuating rays, returning sparse directional moments per cell and tag.
/// A positive extinction and a flux tolerance bound even a closed reflecting cavity.
pub fn transport(
    shape: [usize; 2],
    cells: &[[f64; 3]],
    lines: &[Interface],
    launches: &[Launch],
    periodic: bool,
    tolerance: f64,
) -> Result<Vec<Arrival>, &'static str> {
    if cells.is_empty()
        || shape[0].checked_mul(shape[1]) != Some(cells.len())
        || !tolerance.is_finite()
        || tolerance <= 0.
        || cells
            .iter()
            .any(|v| v[2] <= 0. || !v.iter().all(|x| x.is_finite()))
        || lines
            .iter()
            .any(|v| v[4] < 0. || v[5] < 0. || v[4] + v[5] > 1. || !v.iter().all(|x| x.is_finite()))
        || launches.iter().any(|v| {
            v[4] < 0. || (v[2].hypot(v[3]) - 1.).abs() > EPS || !v.iter().all(|x| x.is_finite())
        })
    {
        return Err("Invalid transport grid, interface or launch");
    }
    let mut m = Medium {
        cols: shape[1],
        cells,
        lines,
        index: vec![Vec::new(); cells.len()],
        periodic,
    };
    m.build_index();
    let mut field = Field {
        heads: vec![usize::MAX; cells.len()],
        next: Vec::new(),
        values: Vec::new(),
    };
    for &start in launches {
        trace(&m, start, tolerance, &mut field);
    }
    // hpc-exempt: sparse arrivals have multiple tags and directions per visited cell.
    field.values.sort_unstable_by_key(|v| v[0] as usize);
    Ok(field.values)
}
