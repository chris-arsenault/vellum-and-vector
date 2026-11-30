use super::Feature;

const fn feature(id: &'static str, domains: &'static [&'static str]) -> Feature {
    Feature {
        id,
        domains,
        requires: &[],
        absent: &[],
        parameters: &[],
        controls: &[],
    }
}
pub(super) fn features() -> Vec<Feature> {
    let mut ecology = feature("ecology.living", &["physical"]);
    ecology.requires = &["physical.climate", "water.routing"];
    ecology.parameters = &["vegetation", "grazing"];
    let mut cultures = feature("human.cultures", &["cultural"]);
    cultures.parameters = &["cultureCount", "culturalMobility"];
    let mut politics = feature("human.politics", &["political"]);
    politics.parameters = &["polityCount", "politicalReach"];
    let mut built = feature("built.layout", &["built"]);
    built.parameters = &[
        "townThreshold",
        "cityReach",
        "districtCatchmentScale",
        "roadTraffic",
        "highways",
    ];
    built.controls = &BUILT_CONTROLS;
    vec![
        ecology,
        feature("magic.configured", &["magic"]),
        feature("magic.local", &["magic"]),
        cultures,
        politics,
        built,
    ]
}
/// The settings a map may choose for its settlements: the terms of a town's order, and
/// how readily towns wall themselves.
const BUILT_CONTROLS: [crate::parameters::NumericParameter;
    crate::town::order::CONTROLS.len() + 1] = {
    let order = crate::town::order::CONTROLS;
    let mut all = [crate::town::walls::READINESS; crate::town::order::CONTROLS.len() + 1];
    let mut at = 0;
    while at < order.len() {
        all[at] = order[at];
        at += 1;
    }
    all
};
