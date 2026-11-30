//! Distinct material systems share storage and questions, not interchangeable effects.
pub const PRESENTATION: &str = include_str!("presentation.json");
pub mod carriers;
pub mod channels;
mod checkpoint;
pub mod classification;
pub mod configuration;
pub mod confluences;
pub mod contact;
pub mod feedback;
pub mod hallowed;
pub mod inheritance;
pub mod inventory;
pub mod leakage;
pub mod material;
pub mod parameters;
pub mod place_effects;
pub mod projection;
pub mod propagation;
pub mod regions;
pub mod requirements;
pub mod responders;
pub mod salt;
pub mod sources;
pub mod state;
pub mod stocks;
pub mod surface;
pub mod veil;
pub mod weather;
pub mod workspace;

/// The systems of magic a map is configured with and the kinds of feature each makes, as
/// a finished map's catalogue lists them. What forms where systems meet is listed as a
/// system of its own.
pub fn published_kinds(
    systems: &[configuration::System],
    confluences: &[confluences::configuration::Confluence],
) -> Vec<crate::publication::catalogue::MagicSystem> {
    use crate::publication::catalogue::{MagicKind, MagicSystem};
    use atlas_map::MagicDepiction;
    use configuration::Cartography;
    let mut published: Vec<_> = systems
        .iter()
        .map(|system| MagicSystem {
            id: system.id.clone(),
            name: system.name.clone(),
            kinds: system
                .features
                .iter()
                .map(|rule| MagicKind {
                    id: rule.id.clone(),
                    name: rule.name.clone(),
                    interaction: rule
                        .seeds
                        .iter()
                        .flatten()
                        .any(|condition| condition.field.starts_with("system:")),
                    depiction: rule.cartography.map(|value| match value {
                        Cartography::Site => MagicDepiction::Site,
                        Cartography::Course => MagicDepiction::Course,
                        Cartography::Area => MagicDepiction::Area,
                    }),
                })
                .collect(),
        })
        .collect();
    published.push(MagicSystem {
        id: "confluence".into(),
        name: "Interactions".into(),
        kinds: confluences
            .iter()
            .map(|confluence| MagicKind {
                id: confluence.id.clone(),
                name: confluence.name.clone(),
                interaction: true,
                depiction: None,
            })
            .collect(),
    });
    published
}
