use super::*;
use crate::{geology::Geology, spatial::Boundary};
use atlas_map::spatial::SpatialKernel;

impl Landforms {
    /// Inherit parent geological landforms intersecting `frame`; multi-scale `Orogens`,
    /// `Escarpments` (including local rock `Outcrop`s), `Volcanics`, and `Impacts` resolve
    /// immediately afterward through [`crate::resolution::resolve`].
    pub(crate) fn local(
        _kernel: &dyn SpatialKernel,
        frame: Bounds,
        _boundary: Option<&Boundary>,
        parent: &Geology,
        _seed: u64,
        settings: &crate::geology::Settings,
    ) -> Result<Self, String> {
        let controls = settings.landforms;
        let world = parent.terrain()?.coordinates();
        let width = world.width();
        let inherited = parent.forms()?;
        let images = width.map(|w| inherited.in_chart(frame, w, false));
        let active_inherited = images.as_ref().unwrap_or(inherited);
        let forms: Vec<_> = active_inherited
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

        Ok(Self {
            forms,
            volcanics: active_inherited.volcanics.clone(),
            orogens: active_inherited.orogens.clone(),
            escarpments: active_inherited.escarpments.clone(),
            impacts: active_inherited.impacts.clone(),
        })
    }
}
