pub use crate::town::{
    addresses, geometry, ground, growth, lanes, network, plots, seat, settings, story, wards,
};
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) mod bench;
pub mod development;
pub(crate) mod founding_site;
mod held_ground;
mod providers;
pub mod site;
use story::Layout;

/// The process's settings: a layout the creator forces, or none to let each settlement's
/// story choose.
#[derive(Clone, Copy)]
pub struct Settings {
    pub layout: Option<Layout>,
    pub seed: i32,
    pub template: Option<crate::town::templates::Template>,
    pub major_work: Option<crate::town::major_works::WorkFamily>,
    /// How each town the process founds is ordered, as the map's settings give it.
    pub order: crate::town::order::Order,
    /// A civic order the creator asks for, or none to let each settlement's site draw one.
    pub civic: Option<crate::town::templates::civic::Civic>,
    /// A craft, by code, the creator asks the settlements to practise everywhere, or none
    /// to let each site draw.
    pub craft: Option<i32>,
}

pub(super) const TEMPLATE: &str = "template";
pub(super) const MAJOR_WORK: &str = "majorWork";
pub(super) const CIVIC_ORDER: &str = "civicOrder";
pub(super) const CITY_CRAFT: &str = "cityCraft";
/// The craft a magic system's name stands for, by craft code.
pub(super) fn craft_named(system: &str) -> Option<i32> {
    crate::field::people::crafts::CRAFTS
        .iter()
        .find(|craft| craft.system == system)
        .map(|craft| craft.code)
}

pub(super) fn validate_choices(choices: &crate::parameters::Values) -> std::io::Result<()> {
    use crate::town::{
        major_works::WorkFamily,
        templates::{civic::Civic, Template},
    };
    for (key, value) in choices {
        let valid = value.as_str().is_some_and(|value| match key.as_str() {
            TEMPLATE => Template::from_name(value).is_some(),
            MAJOR_WORK => WorkFamily::from_key(value).is_some(),
            CIVIC_ORDER => Civic::from_name(value).is_some(),
            CITY_CRAFT => craft_named(value).is_some(),
            _ => false,
        });
        if !valid {
            return Err(std::io::Error::other(format!(
                "Invalid settlement choice {key}: {value}"
            )));
        }
    }
    Ok(())
}
/// The layout setting's choices; `story` lets each settlement's own story decide.
pub const LAYOUTS: [&str; 6] = ["story", "organic", "grid", "radial", "linear", "walled"];
/// A Street map's town: it is founded, develops round by round, and its fabric is fixed.
pub fn sequence(
    steps: &super::dispatch::Registry,
    context: &super::features::Context<'_>,
) -> crate::recipe::Sequence {
    use crate::{parameters::Values, processes::strategies::stage};
    let none = Values::new();
    let mut sequence = steps.stage(
        stage::STREET_OPEN,
        "town",
        &super::regional::sequence::settlement_choices(context),
    );
    for round in 0..settings::DEVELOPMENT_ROUNDS {
        sequence.extend(steps.stage(stage::STREET_ROUND, &format!("town/round-{round}"), &none));
    }
    sequence.extend(steps.stage(stage::STREET_FINAL, "town/final", &none));
    sequence
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn urban_rounds_compose_between_land_and_trails() {
        use crate::atlas::features::{Context, Selected, Selection};
        use crate::sequence::SequenceNode;
        let steps = crate::atlas::dispatch::registration::sittings(true).unwrap();
        let selection = Selection::from([(
            "built.layout".into(),
            Selected {
                enabled: true,
                ..Default::default()
            },
        )]);
        let context = Context {
            selection: &selection,
        };
        let urban = sequence(&steps, &context);
        let complete = crate::atlas::regional::sequence::real_scale(&steps, &context, urban);
        let calls: Vec<_> = complete
            .iter()
            .filter_map(|node| match node {
                SequenceNode::Process { operation, .. } => Some(operation.process.as_str()),
                _ => None,
            })
            .collect();
        let index = |name: &str| calls.iter().position(|call| *call == name).unwrap();
        assert!(index("atlas.names") < index("town.initialize"));
        assert!(index("town.initialize") < index("town.construction"));
        assert_eq!(
            calls
                .iter()
                .filter(|call| **call == "town.construction")
                .count(),
            settings::DEVELOPMENT_ROUNDS
        );
        assert!(index("real-scale.settlement") < index("real-scale.trails"));
    }
    #[test]
    fn every_layout_choice_parses() {
        for layout in &LAYOUTS[1..] {
            assert!(Layout::parse(layout).is_some());
        }
    }
}
