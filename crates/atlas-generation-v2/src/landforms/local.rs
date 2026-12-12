use super::*;
use crate::{geology::Geology, spatial::Boundary};
use atlas_map::spatial::SpatialKernel;

impl Landforms {
    /// Sample exposed rock at the working scale and extend ledges along the substrate grain.
    pub(crate) fn local(
        kernel: &dyn SpatialKernel,
        frame: Bounds,
        boundary: Option<&Boundary>,
        parent: &Geology,
        seed: u64,
        settings: &crate::geology::Settings,
    ) -> Result<Self, String> {
        let controls = settings.landforms;
        let width = parent.terrain()?.coordinates().width();
        let inherited = parent.forms()?;
        let images = width.map(|w| inherited.in_chart(frame, w, false));
        let mut forms: Vec<_> = images
            .as_ref()
            .unwrap_or(inherited)
            .forms
            .iter()
            .filter(|f| intersects(f.support(), frame))
            .cloned()
            .collect();
        let source = parent.rock()?;
        let images = width
            .map(|w| source.in_chart(kernel, frame, w, false))
            .transpose()?;
        let structure = images.as_ref().unwrap_or(source);
        let provinces = crate::structure::ProvinceLocator::new(kernel, &structure.provinces)?;
        let source = parent.land()?;
        let images = width
            .map(|w| source.in_chart(kernel, frame, w, true))
            .transpose()?;
        let coasts = images.as_ref().unwrap_or(source).index(kernel)?;
        let draw = Chance::for_seed(seed, "local exposures")
            .about(&frame.0.to_le_bytes())
            .about(&frame.1.to_le_bytes());
        let step_m = settings
            .scale
            .measures(frame, settings.local)
            .spacing
            .max(1.);
        let parent_finest_m = parent.terrain()?.detail().finest_m();
        let frame_span = (frame.2 - frame.0).min(frame.3 - frame.1).max(1.);

        // On direct World -> City or Country -> City jumps, bridge the parent's coarse
        // scale floor with intermediate hills, bluffs, and low ridges before adding
        // metre-scale rock exposures.
        if parent_finest_m > 200. && frame_span >= 1_500. {
            let bridge_draw = Chance::for_seed(seed, "local bridge landforms")
                .about(&frame.0.to_le_bytes())
                .about(&frame.1.to_le_bytes());
            let bridge_spacing = (frame_span * 0.24).clamp(600., 3_200.);
            let bridge_rate = (controls.density * 0.85) / bridge_spacing.powi(2);
            let bridge_sites =
                bridge_draw.poisson_points(0, frame, bridge_rate, |_| bridge_rate)?;
            for (i, center) in bridge_sites.into_iter().take(8).enumerate() {
                let Some(index) = provinces.containing(center)? else {
                    continue;
                };
                let province = &structure.provinces[index];
                if province.crust.item().marine {
                    continue;
                }
                let chance = bridge_draw
                    .about(&province.id.to_bytes())
                    .about(&(i as u64).to_le_bytes());
                let length =
                    (frame_span * chance.between([1., 0.], [0.05, 0.14])).clamp(220., 1_200.);
                let room = match boundary {
                    Some(b) => b.inside_distance(center)?,
                    None => edge_distance(frame, center),
                };
                if room.min(coasts.distance(center)?) <= length * 1.45 {
                    continue;
                }
                let bearing = province.bearing + (chance.indexed(2) - 0.5) * 1.1;
                let kind = Self::regional_secondary_shape(province.crust, chance);
                let location = [center[0].to_le_bytes(), center[1].to_le_bytes()].concat();
                let id = Id::v5(
                    province.id,
                    &[b"local bridge", location.as_slice()].concat(),
                );
                let width = length
                    * if kind.linear() {
                        chance.between([3., 0.], [0.32, 0.58])
                    } else {
                        chance.between([3., 0.], [0.65, 1.05])
                    };
                let relief_cap = (parent_finest_m / 40.).clamp(20., 80.);
                let height = (controls.prominence * 0.03 * chance.between([4., 0.], [0.45, 1.25]))
                    .clamp(14., relief_cap);
                let mut form = Form {
                    id,
                    framework: None,
                    center,
                    bearing,
                    length,
                    width,
                    height,
                    asymmetry: controls.asymmetry,
                    kind,
                    ridges: Graph::default(),
                    pinned: false,
                };
                if kind.linear() {
                    let steps: u8 = 3;
                    for (j, angle) in [bearing, bearing + PI].into_iter().enumerate() {
                        form.branch(
                            Node {
                                id,
                                position: center,
                            },
                            angle,
                            (length * 0.5) / f64::from(steps),
                            seed ^ (i as u64).wrapping_mul(31) ^ j as u64,
                            steps,
                        );
                    }
                }
                construction::framework(kernel, &mut form, province, chance.seed() as u32 as u64)?;
                forms.push(Arc::new(form));
            }
        }

        let spacing = 24_f64.hypot((frame.2 - frame.0).max(frame.3 - frame.1) / 8.);
        let rate = controls.density / spacing.powi(2);
        let sites = draw.poisson_points(0, frame, rate, |_| rate)?;
        for (i, center) in sites.into_iter().enumerate() {
            let Some(index) = provinces.containing(center)? else {
                continue;
            };
            let province = &structure.provinces[index];
            let chance = draw
                .about(&province.id.to_bytes())
                .about(&(i as u64).to_le_bytes());
            let Some(exposure) = province.crust.item().exposure() else {
                continue;
            };
            if chance.indexed(0) > exposure {
                continue;
            }
            let length =
                (2. + spacing.sqrt() * (0.7 + chance.indexed(1) * 2.)) * (0.6 + controls.width);
            let room = match boundary {
                Some(b) => b.inside_distance(center)?,
                None => edge_distance(frame, center),
            };
            if room.min(coasts.distance(center)?) <= length * 1.8 {
                continue;
            }
            let bearing = province.bearing + (chance.indexed(2) - 0.5) * 0.9;
            let ledge = chance.indexed(3) < (1. - exposure * 0.55) * (1. - controls.rarity * 0.4);
            let location = [center[0].to_le_bytes(), center[1].to_le_bytes()].concat();
            let id = Id::v5(province.id, &location);
            let mut form = Form {
                id,
                framework: None,
                center,
                bearing,
                length,
                width: length * (0.2 + 0.45 * chance.indexed(4)),
                height: controls.prominence * (0.35 + chance.indexed(5)) * exposure,
                asymmetry: controls.asymmetry,
                kind: if ledge { Shape::Ledge } else { Shape::Outcrop },
                ridges: Graph::default(),
                pinned: false,
            };
            if ledge {
                for (j, angle) in [bearing, bearing + PI].into_iter().enumerate() {
                    let expressible = (length / step_m).ceil().max(1.) as u8;
                    let steps = controls.branching.saturating_add(1).min(expressible);
                    form.branch(
                        Node {
                            id,
                            position: center,
                        },
                        angle,
                        length / f64::from(steps),
                        seed ^ i as u64 ^ j as u64,
                        steps,
                    );
                }
            }
            forms.push(Arc::new(form));
        }
        Ok(Self { forms })
    }
}
