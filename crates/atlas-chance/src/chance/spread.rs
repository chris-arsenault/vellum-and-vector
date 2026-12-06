//! Things that spread over the lattice a cell at a time.
use super::Chance;
use std::{cmp::Reverse, collections::BinaryHeap};
/// An undirected spatial adjacency. Slots may be empty at a boundary.
/// Each occupied slot supplies a neighbour and a positive physical distance.
pub trait SpreadMesh {
    fn cell_count(&self) -> usize;
    fn slots(&self, cell: usize) -> usize;
    fn edge(&self, cell: usize, slot: usize) -> Option<(usize, f64)>;
}
impl SpreadMesh for [Vec<(usize, f64)>] {
    fn cell_count(&self) -> usize {
        self.len()
    }
    fn slots(&self, cell: usize) -> usize {
        self[cell].len()
    }
    fn edge(&self, cell: usize, slot: usize) -> Option<(usize, f64)> {
        self[cell].get(slot).copied()
    }
}

/// A front that sets out from some cells and spreads to their neighbours. Crossing into
/// a cell takes the time its distance and the front's pace there call for, stretched or
/// shortened by a wait drawn for that cell. At `roughness` nought the front keeps an
/// even edge; toward one it runs ahead where its waits are short and hangs back where
/// they are long, leaving tongues, bays and islands it fills in later.
///
/// A rule spreads something by asking when the front arrives everywhere, once, and
/// taking each round the cells it has reached by then: settlement over farmland, forest
/// over a burn, a quarter over open ground. The arrivals do not depend on the order
/// cells are visited in, and a later round's front contains an earlier one's.
/// When fronts from several sources reached each cell, and which source reached it
/// first: its position among the sources, or `u32::MAX` where none did.
#[derive(Clone, Debug)]
pub struct Claims {
    pub arrival: Vec<f64>,
    pub origin: Vec<u32>,
}
impl Claims {
    /// The source that holds `cell`, if any reached it.
    pub fn holder(&self, cell: usize) -> Option<usize> {
        let o = self.origin[cell];
        (o != u32::MAX).then_some(o as usize)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Front {
    pub chance: Chance,
    pub roughness: f64,
}
impl Front {
    /// When the front reaches each cell of `mesh`, starting at nought on `sources`.
    /// `pace` is how fast it crosses from one cell into a neighbour, in distance a unit
    /// of time, or nothing where it cannot enter. Cells it has not reached by `until`
    /// are left at infinity.
    pub fn arrivals(
        &self,
        mesh: &(impl SpreadMesh + ?Sized),
        sources: &[usize],
        until: f64,
        pace: impl Fn(usize, usize) -> Option<f64>,
    ) -> Vec<f64> {
        let starts: Vec<(usize, f64)> = sources.iter().map(|&s| (s, 0.0)).collect();
        self.arrivals_from(mesh, &starts, until, pace)
    }
    /// As `arrivals`, with each source setting out at its own time, nought or later: a
    /// cell takes the earliest arrival of any of them.
    pub fn arrivals_from(
        &self,
        mesh: &(impl SpreadMesh + ?Sized),
        sources: &[(usize, f64)],
        until: f64,
        pace: impl Fn(usize, usize) -> Option<f64>,
    ) -> Vec<f64> {
        self.claims(mesh, sources, until, |_, a, b| pace(a, b))
            .arrival
    }
    /// As `arrivals_from`, keeping which source's front reached each cell first, so
    /// spreading peoples, faiths or markets divide the land between them. `pace` is
    /// asked for the source whose front is crossing, so one can cross ground another
    /// cannot.
    pub fn claims(
        &self,
        mesh: &(impl SpreadMesh + ?Sized),
        sources: &[(usize, f64)],
        until: f64,
        pace: impl Fn(usize, usize, usize) -> Option<f64>,
    ) -> Claims {
        let mut arrival = vec![f64::INFINITY; mesh.cell_count()];
        let mut origin = vec![u32::MAX; mesh.cell_count()];
        let mut reached = BinaryHeap::new();
        for (n, &(source, start)) in sources.iter().enumerate() {
            let start = start.max(0.0);
            if start < arrival[source] && start <= until {
                arrival[source] = start;
                origin[source] = n as u32;
                reached.push(Reverse((start.to_bits(), source)));
            }
        }
        while let Some(Reverse((bits, cell))) = reached.pop() {
            // Arrival times are nonnegative. Their IEEE bits preserve numerical order.
            let at = f64::from_bits(bits);
            if at > arrival[cell] || at > until {
                continue;
            }
            let from = origin[cell];
            for (next, distance) in (0..mesh.slots(cell)).filter_map(|slot| mesh.edge(cell, slot)) {
                let Some(pace) = pace(from as usize, cell, next).filter(|pace| *pace > 0.0) else {
                    continue;
                };
                let then = at + distance / pace * self.stretch(next);
                if then < arrival[next] && then <= until {
                    arrival[next] = then;
                    origin[next] = from;
                    reached.push(Reverse((then.to_bits(), next)));
                }
            }
        }
        Claims { arrival, origin }
    }
    /// The first `cells` cells a front from `source` takes, in the order it reaches them,
    /// visiting no more of `mesh` than it takes and its edge: a patch of a given size
    /// grown out over the ground `pace` lets it cross, for many small spreads over a
    /// large mesh. Fewer where it runs out of ground it can cross.
    pub fn patch(
        &self,
        mesh: &(impl SpreadMesh + ?Sized),
        source: usize,
        cells: usize,
        pace: impl Fn(usize, usize) -> Option<f64>,
    ) -> Vec<usize> {
        let mut arrival = std::collections::BTreeMap::from([(source, 0.0f64)]);
        let mut reached = BinaryHeap::from([Reverse((0.0f64.to_bits(), source))]);
        let mut taken = vec![];
        let mut done = std::collections::BTreeSet::new();
        while let Some(Reverse((bits, cell))) = reached.pop() {
            if taken.len() >= cells {
                break;
            }
            let at = f64::from_bits(bits);
            if arrival.get(&cell).is_some_and(|&a| at > a) || !done.insert(cell) {
                continue;
            }
            taken.push(cell);
            for (next, distance) in (0..mesh.slots(cell)).filter_map(|slot| mesh.edge(cell, slot)) {
                let Some(pace) = pace(cell, next).filter(|pace| *pace > 0.0) else {
                    continue;
                };
                let then = at + distance / pace * self.stretch(next);
                if arrival.get(&next).is_none_or(|&a| then < a) {
                    arrival.insert(next, then);
                    reached.push(Reverse((then.to_bits(), next)));
                }
            }
        }
        taken
    }
    /// How much longer or shorter than its distance calls for the front takes to enter
    /// a cell: one on average.
    fn stretch(&self, cell: usize) -> f64 {
        let wait = self.chance.wait([cell as f64, 0.0], 1.0);
        (1.0 - self.roughness) + self.roughness * wait
    }
}

/// One round of a quantity seeping between neighbouring cells. Each pair of neighbours
/// evens out by the part `share` of their difference, as far as the less open of the two
/// lets it; `open` is how freely a cell lets the quantity through, from nought to one.
/// Where openness is patchy the quantity soaks along the open ground and pools behind
/// the closed, so repeated rounds leave tongues and pockets where an even blur would
/// leave a smooth mound. What leaves one cell enters another; nothing is made or lost.
pub fn seep(
    mesh: &(impl SpreadMesh + ?Sized),
    values: &mut [f64],
    share: f64,
    open: impl Fn(usize) -> f64,
) {
    let mut change = vec![0.0; values.len()];
    for cell in 0..mesh.cell_count() {
        for (next, _) in (0..mesh.slots(cell)).filter_map(|slot| mesh.edge(cell, slot)) {
            // Each pair is settled once, from its lower-numbered cell.
            if next <= cell {
                continue;
            }
            let lets = open(cell).min(open(next)).clamp(0.0, 1.0);
            let flow = share / mesh.slots(cell).max(mesh.slots(next)) as f64
                * lets
                * (values[cell] - values[next]);
            change[cell] -= flow;
            change[next] += flow;
        }
    }
    for (value, change) in values.iter_mut().zip(change) {
        *value += change;
    }
}
