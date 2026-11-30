use super::Feature;

const fn feature(id: &'static str, requires: &'static [&'static str]) -> Feature {
    Feature {
        id,
        domains: &["physical"],
        requires,
        absent: &[],
        parameters: &[],
        controls: &[],
    }
}
impl Feature {
    const fn absent(mut self, absent: &'static [&'static str]) -> Self {
        self.absent = absent;
        self
    }
    const fn parameters(mut self, parameters: &'static [&'static str]) -> Self {
        self.parameters = parameters;
        self
    }
}
pub(super) fn features() -> Vec<Feature> {
    vec![
        feature("physical.foundation", &["physical.lifecycle"]).parameters(&[
            "continents",
            "oceanicPlates",
            "provinces",
            "continentalCrustFraction",
            "landFraction",
            "mapBoundary",
        ]),
        feature("physical.tectonic-history", &["physical.foundation"]).parameters(&["plateDrift"]),
        feature("physical.mountains", &["physical.foundation"]).absent(&["OrogenicConstruction"]),
        feature("physical.volcanism", &["physical.foundation"])
            .parameters(&["volcanism"])
            .absent(&["MantlePlumeRoots", "VolcanicConstruction"]),
        feature("physical.impacts", &["physical.foundation"])
            .parameters(&["impacts", "impactSize"])
            .absent(&["Impacts"]),
        feature("physical.landmarks", &["physical.foundation"])
            .parameters(&["landscapeLandmarks", "magicLandmarks"]),
        feature("physical.hillslopes", &["physical.foundation"]),
        feature("material.load-response", &["physical.foundation"]),
        feature(
            "physical.continental-margins",
            &[
                "physical.foundation",
                "ocean.geography",
                "material.load-response",
            ],
        ),
        feature("physical.coastal-construction", &["physical.foundation"]),
        feature("physical.fractures", &["physical.foundation"]).absent(&["Fractures"]),
        feature("physical.geothermal", &["physical.foundation"]).absent(&["Geothermal"]),
        feature("ocean.geography", &["physical.foundation"]),
        feature("physical.ocean-circulation", &["ocean.geography"])
            .absent(&["OceanCurrents", "Warmth"]),
        feature("physical.climate", &["ocean.geography"]).parameters(&[
            "temperature",
            "rainfall",
            "seaLevel",
            "southLatitude",
            "northLatitude",
            "latitudeProjection",
        ]),
        feature("water.routing", &["physical.climate", "ocean.geography"]),
        feature(
            "physical.river-incision",
            &["water.routing", "material.fluvial-transport"],
        )
        .parameters(&["erosion"]),
        feature(
            "material.fluvial-transport",
            &["water.routing", "ocean.geography"],
        )
        .absent(&["SedimentTransport"]),
        feature(
            "physical.land-ice",
            &[
                "physical.climate",
                "water.routing",
                "material.load-response",
            ],
        )
        .absent(&["LandIce", "IceFlow", "GlacialMeltwater"]),
        feature("physical.glacial-sculpting", &["physical.land-ice"])
            .parameters(&["glaciers"])
            .absent(&["GlacialEvolution", "GlacialRelief"]),
        feature("physical.sea-ice", &["physical.climate", "ocean.geography"]).absent(&["SeaIce"]),
        feature(
            "physical.coastal-evolution",
            &["ocean.geography", "material.fluvial-transport"],
        )
        .parameters(&["coastalErosion"])
        .absent(&["CoastalEvolution"]),
        feature("physical.river-networks", &["water.routing"]).absent(&["RiverGeometry"]),
        feature("physical.floodplains", &["physical.river-networks"]).absent(&["Floodplains"]),
        feature(
            "physical.deltas",
            &["physical.floodplains", "material.fluvial-transport"],
        )
        .absent(&["Deltas"]),
        feature("physical.landforms", &["water.routing", "ocean.geography"]).absent(&["Landforms"]),
        feature("physical.lifecycle", &[]),
    ]
}
