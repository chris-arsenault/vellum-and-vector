//! The rock at any point of the world: each province lays its crust's rocks as the
//! catalogue arranges them, in bands along a fold belt's strike or as bodies within a
//! basin, shield or lava field, each rock holding its share of the province.
//!
//! The rock is read from fields fixed to the world and keyed to each province's own
//! identity and strike, so a refined region reads the same rock as the world beneath it.
use super::*;
use crate::chance::{Noise, Patches};
use crate::materials::{Arrangement, Rock};

/// Octaves of the fields that lay rock: their finest swells are a few hundred times
/// smaller than their broadest, so contacts stay ragged at any map's spacing.
const OCTAVES: usize = 9;
/// How far a band contact wanders across strike, as a share of the band sequence.
const BAND_WANDER: f64 = 0.35;

enum Layout {
    /// The point's place along the suite is its rank in a field of `Patches`.
    Ranked(Patches),
    /// The point's place along the suite is its distance across strike, wandered.
    Banded {
        across: [f64; 2],
        repeat_m: f64,
        wander: Noise,
    },
}
pub struct Lithology<'a> {
    locator: ProvinceLocator<'a>,
    provinces: Vec<(Crust, Layout)>,
}
impl<'a> Lithology<'a> {
    pub fn new(
        k: &'a dyn SpatialKernel,
        structure: &Structure,
        seed: u64,
        world: crate::scale::WorldFrame,
    ) -> Result<Self, String> {
        let provinces = structure
            .provinces
            .iter()
            .map(|p| {
                let draw = Chance::for_seed(seed, "lithology").about(&p.id.to_bytes());
                let layout = match p.crust.properties().arrangement {
                    Arrangement::Bodies { scale_m } => {
                        Layout::Ranked(Patches::of(draw.noise(scale_m, OCTAVES)))
                    }
                    Arrangement::Bands { repeat_m } => {
                        let (s, c) = p.bearing.sin_cos();
                        Layout::Banded {
                            across: [-s, c],
                            repeat_m,
                            wander: draw.nth(1).noise(repeat_m * 1.5, OCTAVES),
                        }
                    }
                };
                (p.crust, layout)
            })
            .collect();
        Ok(Self {
            locator: ProvinceLocator::new(k, &structure.provinces)?.wrapping(world),
            provinces,
        })
    }
    /// The crust and rock at `p`, where a province holds it.
    pub fn at(&self, p: Point) -> Result<Option<(Crust, Rock)>, String> {
        Ok(self.locator.at(p)?.map(|i| {
            let (crust, layout) = &self.provinces[i];
            let along = match layout {
                Layout::Ranked(field) => field.rank(p),
                Layout::Banded {
                    across,
                    repeat_m,
                    wander,
                } => {
                    let d = across[0] * p[0] + across[1] * p[1];
                    (d / repeat_m + BAND_WANDER * wander.signed(p)).rem_euclid(1.)
                }
            };
            let intervals = crust.properties().intervals;
            let index = intervals.partition_point(|&(end, _)| along >= end);
            (*crust, intervals[index.min(intervals.len() - 1)].1)
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_map::regions::rectangle;
    use atlas_spatial::geometry::NativeGeos;

    fn province(crust: Crust, x: [f64; 2], bearing: f64) -> Arc<Province> {
        let geometry = rectangle(Bounds(x[0], 0., x[1], 400_000.));
        Arc::new(Province {
            id: Id::v5(Id::NIL, &x[0].to_be_bytes()),
            pinned: false,
            parent: Id::NIL,
            geometry,
            center: [(x[0] + x[1]) / 2., 200_000.],
            crust,
            bearing,
            length: 160_000.,
            corridors: Graph::default(),
        })
    }
    fn shares(l: &Lithology<'_>, x: [f64; 2]) -> std::collections::BTreeMap<Rock, f64> {
        let mut out = std::collections::BTreeMap::new();
        let n = 80;
        for i in 0..n {
            for j in 0..n {
                let p = [
                    x[0] + (x[1] - x[0]) * (f64::from(i) + 0.5) / f64::from(n),
                    400_000. * (f64::from(j) + 0.5) / f64::from(n),
                ];
                let (_, rock) = l.at(p).unwrap().unwrap();
                *out.entry(rock).or_insert(0.) += 1. / f64::from(n * n);
            }
        }
        out
    }

    /// A basin holds its suite's rocks near their shares, and a fold belt beside it lays
    /// its own suite in bands that repeat across its strike.
    #[test]
    fn each_province_lays_its_crusts_rocks_near_their_shares() {
        let k = NativeGeos::new(0.01).unwrap();
        let structure = Structure {
            provinces: vec![
                province(Crust::Sedimentary, [0., 400_000.], 0.),
                province(Crust::Metamorphic, [400_000., 800_000.], 0.),
            ],
            belts: vec![],
        };
        let world = crate::scale::WorldFrame {
            bounds: Bounds(0., 0., 800_000., 400_000.),
            geography: None,
        };
        let l = Lithology::new(&k, &structure, 7, world).unwrap();
        let basin = shares(&l, [0., 400_000.]);
        let mut start = 0.;
        for &(end, rock) in Crust::Sedimentary.properties().intervals {
            let share = end - start;
            start = end;
            let got = basin.get(&rock).copied().unwrap_or(0.);
            assert!(
                (got - share).abs() < 0.15,
                "{rock:?} {got} vs {share}: {basin:?}"
            );
        }
        let belt = shares(&l, [400_000., 800_000.]);
        assert!(belt.keys().all(|r| Crust::Metamorphic
            .properties()
            .intervals
            .iter()
            .any(|&(_, rock)| rock == *r)));
        // With a bearing of nought the strike runs east, so the bands change northward:
        // a line north across the belt crosses the whole sequence more than once.
        let mut changes = 0;
        let mut last = None;
        for j in 0..400 {
            let (_, r) = l.at([600_000., f64::from(j) * 1_000.]).unwrap().unwrap();
            if last.is_some_and(|l| l != r) {
                changes += 1;
            }
            last = Some(r);
        }
        assert!(changes >= 8, "{changes} contacts across the belt");
    }
}
