use super::{Moisture, Ocean, Thermal, Wind, OCEAN, WIND};
use crate::{processes::ProcessId, spatial::Point, stage::ProcessFeature};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Span};
use atlas_map::{DisplayUnit, Geometry, Position, RasterBand};
use serde::Serialize;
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
                    subject: Default::default(),
                })
            })
            .collect()
    }
}
impl Ocean {
    pub fn features(&self) -> Vec<ProcessFeature> {
        let routes = self.routes.iter().map(|r| ProcessFeature {
            id: r.id,
            layer: "oceans",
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
            subject: Default::default(),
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
            subject: Default::default(),
        });
        routes.chain(storms).collect()
    }
}
/// A climate field published as a raster band.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ClimateBand {
    Temperature,
    SeasonalRange,
    MarineExposure,
    SeaTemperature,
    WindSpeed,
    Precipitation,
    Aridity,
}
/// One [`ClimateBand`] of [`CLIMATE_BANDS`].
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ClimateBandFacts {
    #[serde(flatten)]
    pub entry: Entry<ClimateBand>,
    /// The process whose product the band samples.
    pub process: ProcessId,
    pub unit: &'static str,
    /// The values the band's display range spans, in its unit.
    pub range: Span,
}
impl CatalogueItem for ClimateBandFacts {
    type Key = ClimateBand;
    fn entry(&self) -> &Entry<ClimateBand> {
        &self.entry
    }
}
impl CatalogueKey for ClimateBand {
    type Item = ClimateBandFacts;
    fn catalogue() -> &'static Catalogue<ClimateBandFacts> {
        &CLIMATE_BANDS
    }
}
impl Closed for ClimateBand {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
const fn band(
    key: ClimateBand,
    name: &'static str,
    process: ProcessId,
    unit: &'static str,
    range: Span,
) -> ClimateBandFacts {
    ClimateBandFacts {
        entry: Entry::new(key, name),
        process,
        unit,
        range,
    }
}
pub static CLIMATE_BANDS: Catalogue<ClimateBandFacts> = Catalogue {
    id: "climate-band",
    name: "Climate bands",
    about: "The climate fields a map publishes as raster bands, each sampled from the \
            product of one climate process.",
    items: &[
        band(
            ClimateBand::Temperature,
            "Mean temperature",
            ProcessId::Temperature,
            "°C",
            Span::new(-45., 40.),
        ),
        band(
            ClimateBand::SeasonalRange,
            "Seasonal temperature range",
            ProcessId::Temperature,
            "°C",
            Span::new(0., 55.),
        ),
        band(
            ClimateBand::MarineExposure,
            "Marine exposure",
            ProcessId::OceanCirculation,
            "relative",
            Span::new(0., 1.),
        ),
        band(
            ClimateBand::SeaTemperature,
            "Sea surface temperature",
            ProcessId::OceanCirculation,
            "°C",
            Span::new(-2., 32.),
        ),
        band(
            ClimateBand::WindSpeed,
            "Prevailing wind speed",
            ProcessId::Wind,
            "relative",
            Span::new(0., 1.6),
        ),
        band(
            ClimateBand::Precipitation,
            "Annual precipitation",
            ProcessId::Moisture,
            "mm/year",
            Span::new(0., 3500.),
        ),
        band(
            ClimateBand::Aridity,
            "Climatic aridity",
            ProcessId::Moisture,
            "fraction",
            Span::new(0., 1.),
        ),
    ],
};
impl ClimateBandFacts {
    /// The band as a published raster declares it.
    pub fn definition(&self) -> RasterBand {
        RasterBand {
            id: self.id(),
            name: self.entry.name.into(),
            unit: self.unit.into(),
            display: DisplayUnit {
                unit: self.unit.into(),
                factor: 1.,
            },
            nodata: Some(-9999.),
            categories: vec![],
            range: Some((self.range.low, self.range.high)),
        }
    }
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
    /// The band's value at `p`, read from the climate products.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_climate_band_is_published_under_its_id_from_a_climate_process() {
        assert_eq!(atlas_catalogue::check_closed::<ClimateBand>(), Ok(()));
        let ids: Vec<_> = CLIMATE_BANDS.iter().map(|b| b.definition().id).collect();
        assert_eq!(
            ids,
            [
                "temperature",
                "seasonal-range",
                "marine-exposure",
                "sea-temperature",
                "wind-speed",
                "precipitation",
                "aridity"
            ]
        );
        for band in CLIMATE_BANDS.iter() {
            assert_eq!(band.process.item().stage, "Climate", "{}", band.id());
        }
    }
}
