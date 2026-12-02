use super::{Moisture, Ocean, Thermal, Wind, MOISTURE, OCEAN, THERMAL, WIND};
use crate::{spatial::Point, stage::ProcessFeature};
use atlas_map::{DisplayUnit, Geometry, Position, RasterBand};
use serde_json::json;

fn line(points: &[Point]) -> Geometry {
    Geometry::LineString {
        coordinates: points.iter().copied().map(Position::XY).collect(),
    }
}
impl Ocean {
    pub fn features(&self) -> Vec<ProcessFeature> {
        let routes = self.routes.iter().map(|r| ProcessFeature {
            id: r.id,
            layer: "climate",
            kind: if r.pressure_source.is_some() {
                "pressure-current"
            } else if r.deep {
                "deep-current"
            } else {
                "surface-current"
            }
            .into(),
            geometry: line(&r.points),
            attributes: json!({"basin":r.basin,"widthMetres":r.width_metres,
            "relativeStrength":r.strength,"pressureSource":r.pressure_source,"product":OCEAN}),
        });
        let storms = self.storms.iter().map(|s| ProcessFeature {
            id: s.id,
            layer: "climate",
            kind: "pressure-storm-track".into(),
            geometry: line(&s.points),
            attributes: json!({
                "pressureSource": s.source,
                "widthMetres": s.width_metres,
                "product": OCEAN
            }),
        });
        routes.chain(storms).collect()
    }
}
#[derive(Clone, Copy, Debug)]
pub enum ClimateBand {
    Temperature,
    SeasonalRange,
    MarineExposure,
    WindEast,
    WindNorth,
    Precipitation,
    Aridity,
}
impl ClimateBand {
    pub const ALL: [Self; 7] = [
        Self::Temperature,
        Self::SeasonalRange,
        Self::MarineExposure,
        Self::WindEast,
        Self::WindNorth,
        Self::Precipitation,
        Self::Aridity,
    ];
    pub fn owner(self) -> &'static str {
        match self {
            Self::Temperature | Self::SeasonalRange => THERMAL,
            Self::MarineExposure => OCEAN,
            Self::WindEast | Self::WindNorth => WIND,
            Self::Precipitation | Self::Aridity => MOISTURE,
        }
    }
    pub fn definition(self) -> RasterBand {
        let (id, name, unit, range) = match self {
            Self::Temperature => ("temperature", "Mean temperature", "°C", (-45., 40.)),
            Self::SeasonalRange => (
                "seasonal-range",
                "Seasonal temperature range",
                "°C",
                (0., 55.),
            ),
            Self::MarineExposure => ("marine-exposure", "Marine exposure", "relative", (0., 1.)),
            Self::WindEast => (
                "wind-east",
                "Prevailing wind east component",
                "relative",
                (-1., 1.),
            ),
            Self::WindNorth => (
                "wind-north",
                "Prevailing wind north component",
                "relative",
                (-1., 1.),
            ),
            Self::Precipitation => (
                "precipitation",
                "Annual precipitation",
                "mm/year",
                (0., 3500.),
            ),
            Self::Aridity => ("aridity", "Climatic aridity", "fraction", (0., 1.)),
        };
        RasterBand {
            id: id.into(),
            name: name.into(),
            unit: unit.into(),
            display: DisplayUnit {
                unit: unit.into(),
                factor: 1.,
            },
            nodata: Some(-9999.),
            categories: vec![],
            range: Some(range),
        }
    }
    pub fn sample_products(
        self,
        t: &Thermal,
        o: &Ocean,
        w: &Wind,
        m: &Moisture,
        p: Point,
    ) -> Option<f64> {
        Some(match self {
            Self::Temperature => t.sample(p)?.mean_c,
            Self::SeasonalRange => t.sample(p)?.seasonal_range_c,
            Self::MarineExposure => o.sample(p)?.exposure,
            Self::WindEast => w.sample(p)?.vector[0],
            Self::WindNorth => w.sample(p)?.vector[1],
            Self::Precipitation => m.sample(p)?.annual_mm,
            Self::Aridity => m.sample(p)?.aridity,
        })
    }
}
