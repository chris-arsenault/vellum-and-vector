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
        let world = parent.terrain()?.coordinates();
        let width = world.width();
        let inherited = parent.forms()?;
        let images = width.map(|w| inherited.in_chart(frame, w, false));
        let inherited_volcanics = images.as_ref().unwrap_or(inherited).volcanics.clone();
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
        let ctx = crate::scale::ScaleContext::of(frame, settings.scale, settings.local, true, None);
        let step_m = ctx.spacing_m.max(1.);

        // Synthesize scale-native generative geological formations coherent with the
        // world-fixed bedrock lithology, rock contacts, and local tectonic setting.
        if controls.density > 0. {
            let generated = generative::generate_formations(&generative::GenerationContext {
                kernel,
                frame,
                boundary,
                structure,
                world,
                coasts: Some(&coasts),
                existing: &forms,
                seed,
                controls,
                ctx,
                reference_prominence: 4.,
            })?;
            let mut gen_set = Self {
                forms: generated.into_iter().map(Arc::new).collect(),
                ..Default::default()
            };
            gen_set.resolve(step_m);
            forms.extend(gen_set.forms);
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
        Ok(Self {
            forms,
            volcanics: inherited_volcanics,
        })
    }
}
