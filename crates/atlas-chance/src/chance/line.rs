//! Lines that wander.
use super::Warp;

impl super::Chance {
    /// Refine a segment by a transverse Brownian bridge. Midpoint deviation is
    /// in map units. Increasing depth preserves all previous subdivision points.
    /// A node's binary-tree index names its own Gaussian innovation.
    pub fn brownian_bridge(
        self,
        start: [f64; 2],
        end: [f64; 2],
        depth: u32,
        midpoint_deviation: f64,
    ) -> Result<Vec<[f64; 2]>, &'static str> {
        let [dx, dy] = [end[0] - start[0], end[1] - start[1]];
        let length = dx.hypot(dy);
        if !length.is_finite()
            || length == 0.
            || !midpoint_deviation.is_finite()
            || midpoint_deviation < 0.
        {
            return Err(
                "Use distinct finite endpoints and a finite nonnegative midpoint deviation",
            );
        }
        let segments = 1usize
            .checked_shl(depth)
            .ok_or("Bridge depth exceeds addressable memory")?;
        let mut points = Vec::new();
        points
            .try_reserve_exact(segments + 1)
            .map_err(|_| "Bridge exceeds available memory")?;
        points.resize(segments + 1, start);
        points[segments] = end;
        let normal = [-dy / length, dx / length];
        for level in 0..depth {
            let count = 1usize << level;
            let stride = segments / count;
            let deviation = midpoint_deviation / (count as f64).sqrt();
            for i in 0..count {
                let left = i * stride;
                let right = left + stride;
                let offset = deviation * self.stream((count + i) as u64).normal_pair()[0];
                points[left + stride / 2] = std::array::from_fn(|k| {
                    0.5 * points[left][k] + 0.5 * points[right][k] + normal[k] * offset
                });
            }
        }
        Ok(points)
    }
}

/// A run of straight legs made to wander. The line is cut into steps of `spacing` and
/// each step is pulled by the warp, up to `reach` either way, less toward the two ends
/// so the line still begins and ends where it did and meets what it met. A boundary, a
/// track or a bank drawn between two known points gets its small turns from this; one
/// whose whole course is open is better walked by a [`super::Walker`].
pub fn wandering(line: &[[f64; 2]], warp: &Warp, spacing: f64, reach: f64) -> Vec<[f64; 2]> {
    let lengths: Vec<f64> = line
        .windows(2)
        .map(|pair| (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]))
        .collect();
    let whole: f64 = lengths.iter().sum();
    if line.len() < 2 || whole <= 0.0 || spacing <= 0.0 {
        return line.to_vec();
    }
    let mut out = Vec::new();
    let mut before = 0.0;
    for (pair, length) in line.windows(2).zip(&lengths) {
        let parts = (length / spacing).ceil().max(1.0) as usize;
        for part in 0..parts {
            let along = part as f64 / parts as f64;
            let point = [
                pair[0][0] + (pair[1][0] - pair[0][0]) * along,
                pair[0][1] + (pair[1][1] - pair[0][1]) * along,
            ];
            let travelled = before + length * along;
            // The pull fades over one reach from either end.
            let held = (travelled.min(whole - travelled) / reach.max(spacing)).min(1.0);
            let [east, north] = warp.pull(point);
            out.push([
                point[0] + east * reach * held,
                point[1] + north * reach * held,
            ]);
        }
        before += length;
    }
    out.push(line[line.len() - 1]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chance::Chance;

    fn warp(roll: i32) -> Warp {
        Warp::new(
            [
                Chance::named(roll, "test.line.east"),
                Chance::named(roll, "test.line.north"),
            ],
            400.,
            3,
        )
    }
    fn length(line: &[[f64; 2]]) -> f64 {
        line.windows(2)
            .map(|pair| (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]))
            .sum()
    }

    #[test]
    fn a_wandering_line_keeps_its_ends_strays_within_its_reach_and_runs_longer() {
        let straight = [[0., 0.], [3_000., 0.], [3_000., 2_000.]];
        let line = wandering(&straight, &warp(1), 50., 150.);
        assert_eq!(line[0], straight[0]);
        assert_eq!(line[line.len() - 1], straight[2]);
        assert!(line.len() > 90);
        // Every point lies within its reach of the straight run, and some lie well off.
        let off = |[x, y]: [f64; 2]| {
            if y <= 0. || x < 3_000. - 220. {
                y.abs().min((x - 3_000.).hypot(y))
            } else {
                (x - 3_000.).abs()
            }
        };
        assert!(line.iter().all(|p| off(*p) <= 150. * 1.5), "strays too far");
        assert!(line.iter().filter(|p| off(**p) > 30.).count() > 10);
        assert!(length(&line) > length(&straight) * 1.005);
        // Neighbouring steps move together: no step jumps.
        assert!(line
            .windows(2)
            .all(|pair| (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]) < 120.));
        // Another roll, another line; no reach, the same line.
        assert_ne!(line, wandering(&straight, &warp(2), 50., 150.));
        let still = wandering(&straight, &warp(1), 50., 0.);
        assert!(still.iter().all(|p| off(*p) < 1e-9));
    }
}
