//! Straits that join enclosed water to the world ocean. They are cut after the
//! continents have grown, along the cheapest crossing of land between the enclosed
//! water and the open sea. Land is dear where a rough field of cost is high, so a
//! strait finds a narrow neck and wanders across it instead of running straight.
use super::*;
use crate::chance::Noise;
use std::cmp::Reverse;

/// Enclosed water holding at least this share of the map is joined to the world
/// ocean. Smaller enclosed water stays an enclosed sea.
const JOINED: f64 = 0.005;

impl Mesh {
    fn water(&self, i: usize) -> bool {
        self.cells[i].is_some() && (self.owners[i] == FREE || self.owners[i] == OCEAN)
    }
    /// Labels each water site with its connected body of water; land is `u32::MAX`.
    fn basins(&self) -> Vec<u32> {
        let mut label = vec![u32::MAX; self.sites.len()];
        let mut next = 0;
        let mut stack = vec![];
        for start in 0..self.sites.len() {
            if label[start] != u32::MAX || !self.water(start) {
                continue;
            }
            label[start] = next;
            stack.push(start);
            while let Some(i) = stack.pop() {
                for n in self.neighbours(i) {
                    if label[n] == u32::MAX && self.water(n) {
                        label[n] = next;
                        stack.push(n);
                    }
                }
            }
            next += 1;
        }
        label
    }
    /// Which basins reach the map's edge and so belong to the world ocean, and the
    /// largest enclosed basin big enough to be joined to it.
    fn enclosed(&self, label: &[u32]) -> (Vec<bool>, Option<u32>) {
        let cell = self.cell_area.sqrt();
        let frame = self.world.bounds;
        let area = (frame.2 - frame.0) * (frame.3 - frame.1);
        let basins = label
            .iter()
            .filter(|&&l| l != u32::MAX)
            .fold(0, |m, &l| m.max(l as usize + 1));
        let mut size = vec![0_usize; basins];
        let mut open = vec![false; basins];
        for (i, &l) in label.iter().enumerate().filter(|(_, &l)| l != u32::MAX) {
            size[l as usize] += 1;
            open[l as usize] |= self.world.margin(self.sites[i]) < 1.5 * cell;
        }
        // A map ringed by land still has one world ocean: its largest water.
        if !open.iter().any(|&o| o) {
            if let Some(largest) = (0..basins).max_by_key(|&b| size[b]) {
                open[largest] = true;
            }
        }
        let enclosed = (0..basins)
            .filter(|&b| !open[b] && size[b] as f64 * self.cell_area >= JOINED * area)
            .max_by_key(|&b| size[b])
            .map(|b| b as u32);
        (open, enclosed)
    }
    /// Turns the land along a course into water across a physical strait width.
    fn cut(&mut self, course: &[usize], widen: Noise) {
        let widen_r = (span(self.world.bounds) * 0.0025)
            .clamp(12_000., 24_000.)
            .max(1.05 * self.cell_area.sqrt());
        for &i in course {
            if !self.water(i) {
                self.owners[i] = FREE;
            }
            let p = self.sites[i];
            let mut ring: Vec<usize> = self.neighbours(i).collect();
            let second: Vec<usize> = ring
                .iter()
                .flat_map(|&j| self.neighbours(j))
                .filter(|&k| {
                    let q = self.sites[k];
                    self.world.dx(q[0] - p[0]).hypot(q[1] - p[1]) <= widen_r
                })
                .collect();
            ring.extend(second);
            ring.sort_unstable();
            ring.dedup();
            for j in ring {
                let q = self.sites[j];
                if self.owners[j] < PINNED
                    && self.world.dx(q[0] - p[0]).hypot(q[1] - p[1]) <= widen_r
                    && self.world.sample(q, |pt| widen.unit(pt)) > 0.55
                {
                    self.owners[j] = FREE;
                }
            }
        }
    }
}

/// Cut straits until no large body of water is enclosed by land. Returns the cut
/// courses through the growth sites.
pub(super) fn open(mesh: &mut Mesh, draw: Chance) -> Vec<Vec<Point>> {
    let cost = draw.nth(77).noise(250_000., 5);
    let widen = draw.nth(78).noise(60_000., 3);
    let mut courses = vec![];
    for _ in 0..32 {
        let label = mesh.basins();
        let (open, Some(enclosed)) = mesh.enclosed(&label) else {
            break;
        };
        let Some(course) = crossing(mesh, &label, &open, enclosed, |p| {
            (1.2 * mesh.world.sample(p, |q| cost.signed(q))).exp()
        }) else {
            break;
        };
        mesh.cut(&course, widen);
        courses.push(course.iter().map(|&i| mesh.sites[i]).collect());
    }
    courses
}

/// The cheapest course from the enclosed basin to open water, over land at the
/// price `dear` per metre and through other water almost freely.
fn crossing(
    mesh: &Mesh,
    label: &[u32],
    open: &[bool],
    enclosed: u32,
    dear: impl Fn(Point) -> f64,
) -> Option<Vec<usize>> {
    let mut best = vec![f64::INFINITY; mesh.sites.len()];
    let mut from = vec![usize::MAX; mesh.sites.len()];
    let mut queue = BinaryHeap::new();
    for (i, _) in label.iter().enumerate().filter(|(_, &l)| l == enclosed) {
        best[i] = 0.;
        queue.push(Reverse((0_i64, i)));
    }
    while let Some(Reverse((c, i))) = queue.pop() {
        let c = c as f64 / 1e2;
        if c > best[i] {
            continue;
        }
        let l = label[i];
        if l != u32::MAX && l != enclosed && open[l as usize] {
            return Some(traced(&from, i));
        }
        let a = mesh.sites[i];
        let passable = mesh
            .neighbours(i)
            .filter(|&n| mesh.cells[n].is_some() && mesh.owners[n] != PINNED);
        for n in passable {
            let b = mesh.sites[n];
            let dist = mesh.world.dx(b[0] - a[0]).hypot(b[1] - a[1]).max(1.);
            let mid = [a[0] + 0.5 * mesh.world.dx(b[0] - a[0]), 0.5 * (a[1] + b[1])];
            let step = dist * if mesh.water(n) { 0.05 } else { dear(mid) };
            if c + step < best[n] {
                best[n] = c + step;
                from[n] = i;
                queue.push(Reverse((((c + step) * 1e2) as i64, n)));
            }
        }
    }
    None
}

/// The course back from `end` to where the search began.
fn traced(from: &[usize], end: usize) -> Vec<usize> {
    let mut course = vec![end];
    let mut at = end;
    while from[at] != usize::MAX {
        at = from[at];
        course.push(at);
    }
    course
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_spatial::geometry::NativeGeos;

    /// A ring of land about the frame's centre enclosing water of radius `inner`.
    fn ring(inner: f64) -> Mesh {
        let k = NativeGeos::new(0.01).unwrap();
        let world = WorldFrame {
            bounds: Bounds(0., 0., 1_600_000., 800_000.),
            geography: None,
        };
        let mut mesh = Mesh::new(&k, world, Chance::for_seed(4, "ring"), (80, 40)).unwrap();
        let centre = at(world.bounds, 0.5, 0.5);
        for i in 0..mesh.sites.len() {
            let d = (mesh.sites[i][0] - centre[0]).hypot(mesh.sites[i][1] - centre[1]);
            if (inner..inner + 110_000.).contains(&d) {
                mesh.owners[i] = 0;
            }
        }
        mesh
    }
    fn land(mesh: &Mesh) -> usize {
        mesh.owners.iter().filter(|&&o| o == 0).count()
    }

    #[test]
    fn a_large_enclosed_sea_is_opened_by_a_short_strait_and_a_small_one_is_kept() {
        let mut sea = ring(160_000.);
        let before = land(&sea);
        let courses = open(&mut sea, Chance::for_seed(4, "passages"));
        let label = sea.basins();
        let c = at(sea.world.bounds, 0.5, 0.5);
        let d = |i: usize| (sea.sites[i][0] - c[0]).hypot(sea.sites[i][1] - c[1]);
        let centre = (0..sea.sites.len())
            .min_by(|&a, &b| d(a).total_cmp(&d(b)))
            .unwrap();
        assert_eq!(courses.len(), 1);
        assert_eq!(label[centre], label[0], "the sea reaches open water");
        // The ring is about six cells thick; the strait takes a narrow crossing.
        let cut = before - land(&sea);
        assert!(cut > 0 && cut < 40, "{cut} cells cut");

        let mut pool = ring(30_000.);
        let before = land(&pool);
        assert!(open(&mut pool, Chance::for_seed(4, "passages")).is_empty());
        assert_eq!(land(&pool), before);
    }
}
