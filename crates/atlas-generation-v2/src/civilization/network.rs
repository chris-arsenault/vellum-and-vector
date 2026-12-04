//! The network of places: which settlements are neighbours and the way between them.
//! One search by travel cost from every settlement at once divides the country between
//! them; wherever two places' shares of it touch, the two are neighbours, joined by the
//! cheapest way through that touching ground, by road, river, sea or door. Journeys
//! between any two places follow these links, so trade, rule and pilgrimage all travel
//! the same ways and the busiest links become the trunk roads and sea lanes.
use super::country::{Country, Link, Mode, Reach};
use super::*;
use atlas_hpc::{Direction, MultiKeyHeap};

/// A link between two neighbouring places.
#[derive(Clone, Debug)]
pub struct Edge {
    pub a: usize,
    pub b: usize,
    pub cost: f64,
    /// The stations the way passes, from `a` to `b`.
    pub path: Vec<usize>,
    /// The way's cost by each mode: land, river, sea, door.
    pub by_mode: [f64; 4],
    /// Stations where the way crosses a river too large to wade.
    pub crossings: Vec<usize>,
}
impl Edge {
    /// The mode most of the way's cost is spent in.
    pub fn mode(&self) -> Mode {
        let modes = [Mode::Land, Mode::River, Mode::Sea, Mode::Door];
        if self.by_mode[3] > 0. {
            return Mode::Door;
        }
        let k = (0..3)
            .max_by(|x, y| self.by_mode[*x].total_cmp(&self.by_mode[*y]))
            .unwrap_or(0);
        modes[k]
    }
    pub fn other(&self, k: usize) -> usize {
        if self.a == k {
            self.b
        } else {
            self.a
        }
    }
}
pub struct Network {
    /// The station of each settlement, in the order of the settlements.
    pub at: Vec<usize>,
    pub edges: Vec<Edge>,
    around: Vec<Vec<usize>>,
}
/// The cheapest journeys from one place to every other over the network.
pub struct Journeys {
    pub cost: Vec<f64>,
    /// The edge each place is reached by.
    pub via: Vec<usize>,
}
impl Journeys {
    /// The edges of the journey to place `k`, from the source outward.
    pub fn route(&self, net: &Network, mut k: usize) -> Vec<usize> {
        let mut out = vec![];
        while self.via[k] != usize::MAX {
            let e = self.via[k];
            out.push(e);
            k = net.edges[e].other(k);
        }
        out.reverse();
        out
    }
}
/// The way through the touching stations `i` and `j`: back along the search to the
/// place that reached `i`, and on from `j` to the place that reached it, with its cost by
/// mode and its crossings.
fn way(c: &Country<'_>, reach: &Reach, i: usize, j: usize) -> Edge {
    let mut path = reach.path(i);
    let mut back = reach.path(j);
    back.reverse();
    path.extend(back);
    let mut by_mode = [0f64; 4];
    let mut crossings = vec![];
    for w in path.windows(2) {
        let Some(l) = c
            .link_between(w[0], w[1])
            .or_else(|| c.link_between(w[1], w[0]))
        else {
            continue;
        };
        let slot = match l.mode {
            Mode::Land => 0,
            Mode::River => 1,
            Mode::Sea => 2,
            Mode::Door => 3,
        };
        by_mode[slot] += f64::from(l.cost);
        if l.crossing {
            crossings.push(w[1]);
        }
    }
    Edge {
        a: 0,
        b: 0,
        cost: 0.,
        path,
        by_mode,
        crossings,
    }
}
impl Network {
    /// The network of `places`, each at a station of the country.
    pub fn build(c: &Country<'_>, at: Vec<usize>, open: &dyn Fn(&Link) -> bool) -> Self {
        let sources: Vec<(usize, f64)> = at.iter().map(|&i| (i, 0.)).collect();
        let reach = c.reach(&sources, f64::INFINITY, open);
        let mut best: BTreeMap<(usize, usize), (f64, usize, usize)> = BTreeMap::new();
        for i in 0..c.len() {
            let Some(a) = reach.holder(i) else { continue };
            for l in c.links(i) {
                let j = l.to as usize;
                if !open(l) {
                    continue;
                }
                let Some(b) = reach.holder(j) else { continue };
                if a == b {
                    continue;
                }
                let cost = reach.cost[i] + f64::from(l.cost) + reach.cost[j];
                let key = (a.min(b), a.max(b));
                let (i0, j0) = if a < b { (i, j) } else { (j, i) };
                if best.get(&key).is_none_or(|v| cost < v.0) {
                    best.insert(key, (cost, i0, j0));
                }
            }
        }
        let mut edges = vec![];
        let mut around = vec![vec![]; at.len()];
        for ((a, b), (cost, i, j)) in best {
            around[a].push(edges.len());
            around[b].push(edges.len());
            edges.push(Edge {
                a,
                b,
                cost,
                ..way(c, &reach, i, j)
            });
        }
        Self { at, edges, around }
    }
    pub fn len(&self) -> usize {
        self.at.len()
    }
    pub fn is_empty(&self) -> bool {
        self.at.is_empty()
    }
    pub fn around(&self, k: usize) -> &[usize] {
        &self.around[k]
    }
    /// The cheapest journeys from place `from` over edges `open` allows.
    pub fn journeys(&self, from: usize, open: &dyn Fn(&Edge) -> bool) -> Journeys {
        let n = self.len();
        let mut cost = vec![f64::INFINITY; n];
        let mut via = vec![usize::MAX; n];
        let mut heap = MultiKeyHeap::new([Direction::Ascending], Direction::Ascending);
        cost[from] = 0.;
        heap.push(from as u32, [0.]);
        while let Some((q, [at])) = heap.pop() {
            let k = q as usize;
            if at > cost[k] {
                continue;
            }
            for &e in &self.around[k] {
                let edge = &self.edges[e];
                if !open(edge) {
                    continue;
                }
                let next = edge.other(k);
                let then = at + edge.cost;
                if then < cost[next] {
                    cost[next] = then;
                    via[next] = e;
                    heap.push(next as u32, [then]);
                }
            }
        }
        Journeys { cost, via }
    }
}
