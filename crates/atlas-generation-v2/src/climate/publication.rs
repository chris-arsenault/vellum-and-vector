use super::{Moisture, Ocean, Thermal, Wind, MOISTURE, OCEAN, THERMAL, WIND};
use crate::{spatial::Point, stage::ProcessFeature};
use atlas_map::{DisplayUnit, Geometry, Position, RasterBand};
use serde_json::json;

fn line(points: &[Point]) -> Geometry {
    Geometry::LineString {
        coordinates: points.iter().copied().map(Position::XY).collect(),
    }
}
impl Wind {
    /// Streamlines along the prevailing wind, each with an arrowhead at its downwind end.
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.streamlines
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let (&tip, &before) = (s.points.last()?, s.points.get(s.points.len() - 2)?);
                let heading = (tip[1] - before[1]).atan2(tip[0] - before[0]);
                let barb = |turn: f64| {
                    let a = heading + std::f64::consts::PI + turn;
                    vec![
                        Position::XY(tip),
                        Position::XY([
                            tip[0] + a.cos() * s.head_metres,
                            tip[1] + a.sin() * s.head_metres,
                        ]),
                    ]
                };
                let line = s.points.iter().copied().map(Position::XY).collect();
                Some(ProcessFeature {
                    id: atlas_map::Id::v5(
                        atlas_map::Id::from_name("wind streamline"),
                        &(i as u64).to_be_bytes(),
                    ),
                    layer: "climate",
                    kind: "wind-streamline".into(),
                    geometry: Geometry::MultiLineString {
                        coordinates: vec![line, barb(0.45), barb(-0.45)],
                    },
                    attributes: json!({"relativeSpeed": s.speed, "product": WIND}),
                })
            })
            .collect()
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
    SeaTemperature,
    WindSpeed,
    Precipitation,
    Aridity,
}
impl ClimateBand {
    pub const ALL: [Self; 7] = [
        Self::Temperature,
        Self::SeasonalRange,
        Self::MarineExposure,
        Self::SeaTemperature,
        Self::WindSpeed,
        Self::Precipitation,
        Self::Aridity,
    ];
    pub fn owner(self) -> &'static str {
        match self {
            Self::Temperature | Self::SeasonalRange => THERMAL,
            Self::MarineExposure | Self::SeaTemperature => OCEAN,
            Self::WindSpeed => WIND,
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
            Self::SeaTemperature => (
                "sea-temperature",
                "Sea surface temperature",
                "°C",
                (-2., 32.),
            ),
            Self::WindSpeed => ("wind-speed", "Prevailing wind speed", "relative", (0., 1.6)),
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
            Self::SeaTemperature => o.sample(p)?.temperature_c,
            Self::WindSpeed => {
                let [x, y] = w.sample(p)?.vector;
                x.hypot(y)
            }
            Self::Precipitation => m.sample(p)?.annual_mm,
            Self::Aridity => m.sample(p)?.aridity,
        })
    }
}
