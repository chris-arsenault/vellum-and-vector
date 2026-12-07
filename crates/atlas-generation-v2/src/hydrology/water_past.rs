//! What the sea's past levels left on the coasts. No history is run: the past's episodes
//! say where the sea stood, and the ground keeps what it would keep. When the great cold
//! lowered the sea, rivers ran on across the bare shelf and cut their valleys down toward
//! it; the risen sea drowned them, and they lie on the sea floor beyond today's mouths.
//! When the old warm sea stood higher, it washed the low land along the coast, and its
//! beaches lie stranded above today's shore.
use super::*;
use crate::past::{EpisodeKind, WorldPast};

/// Headings a drowned valley may take at each step, either side of straight on.
const TURNS: [f64; 5] = [-0.7, -0.35, 0., 0.35, 0.7];
/// Steps a drowned valley may run before giving up on finding the old shore.
const VALLEY_STEPS: usize = 240;

impl WaterNetwork {
    /// The evidence the past's seas left: drowned valleys off the mouths of rivers that
    /// reached the sea, and raised shores where the old high sea washed the land.
    pub(super) fn past_shores(
        &mut self,
        d: &Domain<'_>,
        m: &Mesh,
        past: &WorldPast,
    ) -> Result<(), String> {
        if let Some(low) = past.episode(EpisodeKind::GlacialMaximum) {
            if low.sea_level_m < 0. {
                self.drowned_valleys(d, low.sea_level_m)?;
            }
        }
        if let Some(high) = past.episode(EpisodeKind::HighStand) {
            if high.sea_level_m > 0. {
                self.raised_shores(d, m, high.sea_level_m)?;
            }
        }
        Ok(())
    }
    /// Each river that reaches the open sea ran on, at the low stand, down the sea floor
    /// beyond its mouth: steepest down at each step, until it met the old shore or a sill
    /// it could not cross.
    fn drowned_valleys(&mut self, d: &Domain<'_>, low: f64) -> Result<(), String> {
        let mut valleys = vec![];
        let mut carvings = vec![];
        // A region keeps the valleys its world drew.
        let kept: std::collections::BTreeSet<Id> = self.landforms.iter().map(|f| f.id).collect();
        // Only substantial coastal trunks carve submerged shelf canyons; small test slabs
        // (spacing < 1 km) still carve from any ocean-mouth reach.
        let min_area = if d.spacing >= 1_000. {
            d.spacing * d.spacing * 4.
        } else {
            0.
        };
        for r in &self.reaches {
            // A river a region took from its world may reach the sea beyond the region.
            if r.downstream.is_some()
                || !matches!(r.outlet.kind, OutletKind::Ocean)
                || !d.holds(r.outlet.position)
                || r.contributing_area_m2 < min_area
                || kept.contains(&Id::v5(r.id, b"drowned valley"))
            {
                continue;
            }
            let Some(path) = crate::spatial::trace_paths(&r.geometry).into_iter().last() else {
                continue;
            };
            let [.., a, b] = path.as_slice() else {
                continue;
            };
            let (a, b) = (xy(*a), xy(*b));
            let heading = (b[1] - a[1]).atan2(b[0] - a[0]);
            let course = seaward(d, r.outlet.position, heading, low)?;
            if course.len() > 2 {
                if let Some(g) = d.clip(&trace(&course))? {
                    let id = Id::v5(r.id, b"drowned valley");
                    // Carve the submerged canyon into seafloor bathymetry so underwater
                    // river structures exist as terrain deformation rather than active
                    // published river features.
                    let radius_m = (r.width_m * 4.0).clamp(d.spacing * 0.12, d.spacing * 0.5);
                    if let Some(support) = d
                        .kernel
                        .buffer(&g, radius_m)?
                        .map(|s| d.clip(&s))
                        .transpose()?
                        .flatten()
                    {
                        let depth_m = (10. + 5. * (1. + r.runoff_m3_s.max(0.)).log10())
                            .clamp(10., 25.);
                        carvings.push(Amendment {
                            cause: id,
                            kind: Earthwork::ChannelBed,
                            axis: g.clone(),
                            support,
                            radius_m,
                            displacement_m: -depth_m,
                        });
                    }
                    valleys.push(HydroFeature::new(
                        id,
                        "geology",
                        "drowned-valley",
                        g,
                        r.id,
                    ));
                }
            }
        }
        self.amendments.extend(carvings);
        self.landforms.extend(valleys);
        Ok(())
    }
}
/// The course a river ran from its mouth across the bared shelf: steepest down the sea
/// floor at each step, from turns either side of its heading, until it reaches the low
/// sea at `low` metres or a sill it could not cross.
fn seaward(d: &Domain<'_>, mouth: Point, heading: f64, low: f64) -> Result<Vec<Point>, String> {
    let step = d.spacing * 0.5;
    let (mut at, mut heading) = (mouth, heading);
    let mut height = (d.sample)(at)?.height;
    let mut course = vec![at];
    while height > low && course.len() <= VALLEY_STEPS {
        let mut best: Option<(f64, Point, f64)> = None;
        for h in TURNS.map(|turn| heading + turn) {
            let p = [at[0] + step * h.cos(), at[1] + step * h.sin()];
            if !d.holds(p) {
                continue;
            }
            let s = (d.sample)(p)?;
            let open = s.coast < 0. && !s.inland_sea;
            if open && best.is_none_or(|(z, _, _)| s.height < z) {
                best = Some((s.height, p, h));
            }
        }
        let Some((z, p, h)) = best.filter(|&(z, _, _)| z < height) else {
            break;
        };
        (height, at, heading) = (z, p, h);
        course.push(at);
    }
    Ok(course)
}
impl WaterNetwork {
    /// Low land along the open coast that the old high sea covered: its stranded beaches
    /// and the platform it wore.
    fn raised_shores(&mut self, d: &Domain<'_>, m: &Mesh, high: f64) -> Result<(), String> {
        let open_sea = |j: usize| m.sites[j].coast < 0. && !m.sites[j].inland_sea;
        let under: Vec<u8> = m
            .sites
            .iter()
            .enumerate()
            .map(|(i, s)| u8::from(m.active.has(i) && s.coast >= 0. && s.height <= high))
            .collect();
        let ashore = |p: Point, value: f64| -> Result<f64, String> {
            Ok(if d.coast(p)? < 0. {
                -value.abs().max(1.)
            } else {
                value
            })
        };
        for (_, cells) in m.groups(&under) {
            if !cells.iter().any(|&i| m.neighbors(i).any(open_sea)) {
                continue;
            }
            let depth = |j: usize| high - m.sites[j].height;
            if let Some(g) = m.field_outline(d, &cells, &depth, Some(&ashore))? {
                let cause = d.id("high stand", cells[0]);
                self.landforms.push(HydroFeature::new(
                    d.id("raised shore", cells[0]),
                    "geology",
                    "raised-shore",
                    g,
                    cause,
                ));
            }
        }
        Ok(())
    }
}
