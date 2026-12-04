//! The expansions that overran older speech, and the pockets too small to survive them.
use super::*;

/// Homeland-widths of easy ground an expansion carries its speech over.
pub(super) const EXPANSION_REACH: f64 = 1.5;
/// How much harder rough ground and sea are for an expanding people than for speech
/// spreading at first: its pace is the first spread's raised to this power, so ground
/// the first spread crossed at half pace an expansion crosses at under a fifth.
pub(super) const EXPANSION_CONTRAST: f64 = 2.5;
/// Years ago the world's oldest and youngest expansions began; those between are
/// spaced evenly.
const EXPANSION_YEARS: [f64; 2] = [6_500., 2_500.];
/// Square kilometres a speech needs to survive among others: a smaller pocket's
/// speakers took up the speech around them.
pub(super) const SPEECH_KM2: f64 = 15_000.;

/// Small pockets of one family's speech inside another's ground join the speech around
/// them; islands of a family's own stay its.
pub(super) fn absorb(l: &Lattice<'_, '_>, ground: &mut [Option<u16>]) {
    let least = least_stations(l);
    let families: std::collections::BTreeSet<u16> = ground.iter().flatten().copied().collect();
    for f in families {
        for group in components(l, |i| ground[i] == Some(f)) {
            if group.len() >= least {
                continue;
            }
            let mut around: std::collections::BTreeMap<u16, usize> = Default::default();
            for &i in &group {
                for (j, _) in l.neighbors(i) {
                    if let Some(g) = ground[j].filter(|&g| g != f && l.land(j)) {
                        *around.entry(g).or_default() += 1;
                    }
                }
            }
            if let Some((&g, _)) = around.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))) {
                for &i in &group {
                    ground[i] = Some(g);
                }
            }
        }
    }
}
/// The world's expansions, oldest first. Before each, every family that has not yet
/// expanded weighs the livable ground of other families its expansion could reach; the
/// heaviest is likeliest to expand next. A world where no family could reach another's
/// ground has fewer expansions than asked.
pub(super) fn expand(
    l: &Lattice<'_, '_>,
    rivers: &[bool],
    ground: &mut [Option<u16>],
    families: &mut [Family],
    c: &LanguageControls,
    share: f64,
) {
    let n = families.len();
    let count = (c.expansions as usize).min(n.saturating_sub(1));
    let e = Expanding::new(l, rivers, EXPANSION_REACH * share.sqrt(), count);
    let first_held = held(ground, n);
    for k in 0..count {
        let weight: Vec<f64> = (0..n)
            .map(|f| {
                if families[f].expansion.is_some() {
                    return 0.;
                }
                let arrival = e.front(ground, f, k);
                (0..l.len())
                    .filter(|&i| {
                        arrival[i] <= e.reach && ground[i].is_some_and(|g| g as usize != f)
                    })
                    .map(|i| habitable(l, rivers, i))
                    .sum()
            })
            .collect();
        let Some(f) = ranked(&weight, e.draw.nth(-(k as i32) - 1))
            .into_iter()
            .find(|&f| weight[f] > 0.)
        else {
            break;
        };
        e.take(ground, families, f, k);
    }
    e.settle(ground, families, &first_held);
}
/// The expansions of the families `chosen`, oldest first, each carrying its speech
/// `reach` metres of easy ground over older speech.
#[cfg(test)]
pub(super) fn overrun(
    l: &Lattice<'_, '_>,
    rivers: &[bool],
    ground: &mut [Option<u16>],
    families: &mut [Family],
    chosen: &[usize],
    reach: f64,
) {
    let e = Expanding::new(l, rivers, reach, chosen.len());
    let first_held = held(ground, families.len());
    for (k, &f) in chosen.iter().enumerate() {
        e.take(ground, families, f, k);
    }
    e.settle(ground, families, &first_held);
}
/// The expansions of one world: how far each carries and how many there are.
struct Expanding<'a, 'l, 'g> {
    l: &'a Lattice<'l, 'g>,
    rivers: &'a [bool],
    reach: f64,
    count: usize,
    draw: Chance,
}
impl<'a, 'l, 'g> Expanding<'a, 'l, 'g> {
    fn new(l: &'a Lattice<'l, 'g>, rivers: &'a [bool], reach: f64, count: usize) -> Self {
        Self {
            l,
            rivers,
            reach,
            count,
            draw: Chance::for_seed(l.g.seed, "language expansions"),
        }
    }
    /// When the `k`th expansion, family `f`'s, would reach each station from all the
    /// ground the family holds.
    fn front(&self, ground: &[Option<u16>], f: usize, k: usize) -> Vec<f64> {
        let front = Front {
            chance: self.draw.nth(k as i32 + 1),
            roughness: ROUGHNESS,
        };
        let sources: Vec<usize> = (0..self.l.len())
            .filter(|&i| self.l.land(i) && ground[i] == Some(f as u16))
            .collect();
        front.arrivals(self.l, &sources, self.reach, |_, j| {
            pace(self.l, self.rivers, j).map(|p| p.powf(EXPANSION_CONTRAST))
        })
    }
    /// Family `f`'s expansion, the `k`th: it takes the land it reaches and keeps whose
    /// speech it overran.
    fn take(&self, ground: &mut [Option<u16>], families: &mut [Family], f: usize, k: usize) {
        let n = families.len();
        let before = held(ground, n);
        let arrival = self.front(ground, f, k);
        let mut taken = vec![0usize; n];
        for i in (0..self.l.len()).filter(|&i| self.l.land(i) && arrival[i] <= self.reach) {
            if let Some(o) = ground[i].filter(|&o| o as usize != f) {
                taken[o as usize] += 1;
                ground[i] = Some(f as u16);
            }
        }
        let overran = (0..n)
            .filter(|&o| taken[o] > 0)
            .map(|o| Overrun {
                family: families[o].id,
                share: taken[o] as f64 / before[o].max(1) as f64,
            })
            .collect();
        let t = if self.count > 1 {
            k as f64 / (self.count - 1) as f64
        } else {
            0.
        };
        let years = EXPANSION_YEARS[0] + t * (EXPANSION_YEARS[1] - EXPANSION_YEARS[0]);
        families[f].expansion = Some(Expansion {
            order: k as u32 + 1,
            years_ago: (years * self.draw.between([k as f64, 3.], [0.92, 1.08])).round(),
            reach_m: self.reach,
            overran,
        });
    }
    /// Pockets too small to survive join the speech around them, and each family keeps
    /// the share of the land it first held that it holds now.
    fn settle(&self, ground: &mut [Option<u16>], families: &mut [Family], first_held: &[usize]) {
        absorb(self.l, ground);
        let now = held(ground, families.len());
        for (f, family) in families.iter_mut().enumerate() {
            family.kept = (now[f] as f64 / first_held[f].max(1) as f64).min(1.);
        }
    }
}
/// The land stations each family holds.
fn held(ground: &[Option<u16>], n: usize) -> Vec<usize> {
    let mut out = vec![0; n];
    for f in ground.iter().flatten() {
        out[*f as usize] += 1;
    }
    out
}
