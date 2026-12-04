//! The branches a family's speech parted into: dialects set apart by distance, water,
//! heights or the refuge that kept them.
use super::*;

/// The share of an old family's land one branch speaks over: a family parts into about
/// one branch for this much of its ground.
pub(super) const SHARE: f64 = 0.3;
/// A relict's refuge is the hardship of its ground: where the mean going of one kind
/// falls below this, height, drought or cold kept the expansion out.
const REFUGE_GOING: f64 = 0.6;

/// Each family's branches and the branch each land station speaks. A family has about
/// one branch for every `per_branch_m2` of its land, and one more for each piece of its
/// ground its speech cannot reach overland or by sea from the rest. Centres are taken one
/// at a time: the homeland first, then the ground farthest in travel from every centre
/// so far, so branches part where travel is longest, across water and heights; ground
/// goes to the centre whose speech reaches it first. A centre left holding less than a
/// speech needs gives its ground to its neighbours.
pub(super) fn part(
    l: &Lattice<'_, '_>,
    rivers: &[bool],
    ground: &[Option<u16>],
    oldest: &[Option<u16>],
    families: &[Family],
    per_branch_m2: f64,
) -> (Vec<Branch>, Vec<Option<u16>>) {
    let landmass = landmasses(l);
    let expanders: Vec<bool> = families.iter().map(|f| f.expansion.is_some()).collect();
    let mut branches = vec![];
    let mut speech = vec![None; l.len()];
    for f in 0..families.len() {
        let own = |i: usize| ground[i] == Some(f as u16);
        let land: Vec<usize> = (0..l.len()).filter(|&i| l.land(i) && own(i)).collect();
        // The homeland, while the family still holds it.
        let home = l.station(families[f].homeland).filter(|&h| own(h));
        let Some(seed) = home.or_else(|| {
            land.iter()
                .copied()
                .max_by(|a, b| habitable(l, rivers, *a).total_cmp(&habitable(l, rivers, *b)))
        }) else {
            continue;
        };
        let part = Part {
            l,
            rivers,
            ground,
            f: f as u16,
            chance: Chance::for_seed(l.g.seed, "language branches").nth(f as i32),
        };
        let wanted = ((land.len() as f64 * l.g.m.area() / per_branch_m2).round() as usize).max(1);
        let (centres, holder) = part.centres(seed, &land, wanted);
        let pieces = components(l, own);
        let piece_of = |i: usize| pieces.iter().position(|p| p.contains(&i));
        // Ground joined to a homeland the family still holds is its own; any other ground
        // it holds is what an expansion left it.
        let core_piece = home.and_then(piece_of);
        for (k, &c) in centres.iter().enumerate() {
            let members: Vec<usize> = land
                .iter()
                .copied()
                .filter(|&i| holder[i] == Some(k))
                .collect();
            let cause = Cause {
                l,
                ground,
                f: f as u16,
                members: &members,
                expanders: &expanders,
                overran: families[f].kept < 1. - 1e-9,
            };
            let cause = if Some(c) == home {
                BranchCause::Core
            } else if cause.overran && piece_of(c) != core_piece && cause.enclosed() {
                BranchCause::Relict {
                    refuge: cause.refuge(),
                }
            } else if landmass[c] != landmass[seed] {
                BranchCause::AcrossSea
            } else if let Some(height_m) = cause.range(&holder, k) {
                BranchCause::Range { height_m }
            } else {
                BranchCause::Frontier {
                    over: oldest[c]
                        .filter(|&o| o as usize != f)
                        .map(|o| families[o as usize].id),
                }
            };
            let id = l.g.d.id("language branch", c);
            let index = branches.len() as u16;
            for &i in &members {
                speech[i] = Some(index);
            }
            branches.push(Branch {
                id,
                family: f as u16,
                centre: l.g.m.points[c],
                voice: Voice {
                    culture: families[f].voice.culture.clone(),
                    seed: (id.0 >> 64) as u64,
                },
                cause,
            });
        }
    }
    (branches, speech)
}
/// One family's ground as its speech parts.
struct Part<'a, 'l, 'g> {
    l: &'a Lattice<'l, 'g>,
    rivers: &'a [bool],
    ground: &'a [Option<u16>],
    f: u16,
    chance: Chance,
}
impl Part<'_, '_, '_> {
    /// Which centre's speech reaches each station of the family first, over its own
    /// ground and across the sea, and when.
    fn claim(&self, centres: &[usize]) -> (Vec<Option<usize>>, Vec<f64>) {
        let front = Front {
            chance: self.chance,
            roughness: ROUGHNESS,
        };
        let sources: Vec<(usize, f64)> = centres.iter().map(|&c| (c, 0.)).collect();
        let claims = front.claims(self.l, &sources, f64::INFINITY, |_, _, j| {
            if self.l.sea(j) || self.ground[j] == Some(self.f) {
                pace(self.l, self.rivers, j)
            } else {
                None
            }
        });
        let holder = (0..self.l.len()).map(|i| claims.holder(i)).collect();
        (holder, claims.arrival)
    }
    /// The branch centres, `wanted` of them and one for each piece no centre's speech
    /// can reach, and each station's centre.
    fn centres(
        &self,
        seed: usize,
        land: &[usize],
        wanted: usize,
    ) -> (Vec<usize>, Vec<Option<usize>>) {
        let mut centres = vec![seed];
        loop {
            let (_, arrival) = self.claim(&centres);
            let far = land
                .iter()
                .copied()
                .max_by(|a, b| arrival[*a].total_cmp(&arrival[*b]).then(b.cmp(a)));
            match far {
                Some(i) if centres.len() < wanted || arrival[i].is_infinite() => centres.push(i),
                _ => break,
            }
        }
        let least = least_stations(self.l);
        let mut kept = vec![false; centres.len()];
        kept[0] = true;
        loop {
            let (holder, _) = self.claim(&centres);
            let mut size = vec![0usize; centres.len()];
            for &i in land {
                if let Some(k) = holder[i] {
                    size[k] += 1;
                }
            }
            let small = (1..centres.len())
                .filter(|&k| !kept[k] && size[k] < least)
                .min_by_key(|&k| (size[k], k));
            let Some(k) = small else {
                return (centres, holder);
            };
            // A small branch gives its ground to its neighbours, unless none can reach it.
            let mut without = centres.clone();
            without.remove(k);
            let (after, _) = self.claim(&without);
            if land.iter().all(|&i| after[i].is_some()) {
                centres = without;
                kept.remove(k);
            } else {
                kept[k] = true;
            }
        }
    }
}
/// What set one branch apart.
struct Cause<'a, 'l, 'g> {
    l: &'a Lattice<'l, 'g>,
    ground: &'a [Option<u16>],
    f: u16,
    members: &'a [usize],
    expanders: &'a [bool],
    /// Whether an expansion took some of the family's ground.
    overran: bool,
}
impl Cause<'_, '_, '_> {
    /// Families holding the land just outside the branch.
    fn outside(&self) -> Vec<u16> {
        let mut out = vec![];
        for &i in self.members {
            for (j, _) in self.l.neighbors(i) {
                if let Some(g) = self.ground[j].filter(|&g| g != self.f && self.l.land(j)) {
                    out.push(g);
                }
            }
        }
        out
    }
    /// Whether only expanding speech surrounds it by land.
    fn enclosed(&self) -> bool {
        self.outside().iter().all(|&g| self.expanders[g as usize])
    }
    /// What kept the expansion out: water all round, or the hardship of the ground.
    fn refuge(&self) -> Refuge {
        if self.outside().is_empty() {
            return Refuge::Island;
        }
        let n = self.members.len().max(1) as f64;
        let mean = |pick: fn(&Going) -> f64| {
            self.members
                .iter()
                .map(|&i| pick(&Going::of(&self.l.g.m.sites[i])))
                .sum::<f64>()
                / n
        };
        let hardest = [
            (mean(|g| g.high), Refuge::Highland),
            (mean(|g| g.dry), Refuge::Desert),
            (mean(|g| g.cold), Refuge::Cold),
        ]
        .into_iter()
        .min_by(|a, b| a.0.total_cmp(&b.0));
        match hardest {
            Some((going, refuge)) if going < REFUGE_GOING => refuge,
            _ => Refuge::Holdout,
        }
    }
    /// The mean height along the branch's border with the rest of its family, where
    /// that is high ground.
    fn range(&self, holder: &[Option<usize>], k: usize) -> Option<f64> {
        let mut heights = vec![];
        for &i in self.members {
            let border = self
                .l
                .neighbors(i)
                .any(|(j, _)| self.ground[j] == Some(self.f) && holder[j].is_some_and(|h| h != k));
            if border {
                heights.push(self.l.g.m.sites[i].height.max(0.));
            }
        }
        let mean = heights.iter().sum::<f64>() / heights.len().max(1) as f64;
        (!heights.is_empty() && mean >= HIGH_GROUND_M).then_some(mean.round())
    }
}
/// Each land station's landmass, an index shared by stations joined over land.
fn landmasses(l: &Lattice<'_, '_>) -> Vec<usize> {
    let mut out = vec![usize::MAX; l.len()];
    for (k, group) in components(l, |_| true).into_iter().enumerate() {
        for i in group {
            out[i] = k;
        }
    }
    out
}
