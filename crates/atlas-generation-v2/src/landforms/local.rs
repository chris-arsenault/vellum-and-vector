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
        let shapes: Vec<_> = structure
            .provinces
            .iter()
            .map(|p| p.geometry.clone())
            .collect();
        let provinces = kernel.index(&shapes)?;
        let source = parent.land()?;
        let images = width
            .map(|w| source.in_chart(kernel, frame, w, true))
            .transpose()?;
        let coasts = images.as_ref().unwrap_or(source).index(kernel)?;
        let draw = Chance::for_seed(seed, "local exposures")
            .about(&frame.0.to_le_bytes())
            .about(&frame.1.to_le_bytes());
        let spacing = 24_f64.hypot((frame.2 - frame.0).max(frame.3 - frame.1) / 8.);
        let rate = controls.density / spacing.powi(2);
        let sites = draw.poisson_points(0, frame, rate, |_| rate)?;
        for (i, center) in sites.into_iter().enumerate() {
            let Some((index, distance)) = provinces.nearest_with_distance(Position::XY(center))?
            else {
                continue;
            };
            if distance > 0. {
                continue;
            }
            let province = &structure.provinces[index];
            let chance = draw
                .about(&province.id.to_bytes())
                .about(&(i as u64).to_le_bytes());
            let exposure = match province.material {
                Material::Sedimentary => 0.32,
                Material::Shield => 0.72,
                Material::Volcanic => 0.85,
                Material::Metamorphic => 0.65,
                Material::ShelfSediment | Material::MarineSediment | Material::OceanBasalt => {
                    continue
                }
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
                    let expressible = (length / settings.scale.spacing(settings.local))
                        .ceil()
                        .max(1.) as u8;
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
