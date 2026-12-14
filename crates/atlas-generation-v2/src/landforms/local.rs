use super::*;
use crate::{geology::Geology, spatial::Boundary};
use atlas_map::spatial::SpatialKernel;

impl Landforms {
    /// Inherit parent geological landforms intersecting `frame` and synthesize scale-native
    /// bedrock formations; multi-scale `Orogens`, `Escarpments` (including local rock `Outcrop`s),
    /// and `Volcanics` resolve immediately afterward through [`crate::resolution::resolve`].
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
        let active_inherited = images.as_ref().unwrap_or(inherited);
        let mut forms: Vec<_> = active_inherited
            .forms
            .iter()
            .filter(|f| {
                intersects(f.support(), frame)
                    && (controls.density > 0.
                        || f.pinned
                        || !matches!(f.kind, Shape::Outcrop | Shape::Ledge))
            })
            .cloned()
            .collect();
        let source = parent.rock()?;
        let images = width
            .map(|w| source.in_chart(kernel, frame, w, false))
            .transpose()?;
        let structure = images.as_ref().unwrap_or(source);
        let source = parent.land()?;
        let images = width
            .map(|w| source.in_chart(kernel, frame, w, true))
            .transpose()?;
        let coasts = images.as_ref().unwrap_or(source).index(kernel)?;
        let ctx = crate::scale::ScaleContext::of(frame, settings.scale, settings.local, true, None);
        let step_m = ctx.spacing_m.max(1.);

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

        Ok(Self {
            forms,
            volcanics: active_inherited.volcanics.clone(),
            orogens: active_inherited.orogens.clone(),
            escarpments: active_inherited.escarpments.clone(),
        })
    }
}
