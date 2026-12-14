//! Physical sampling and the coordinate frame inherited by every generation owner.
use crate::geology::LocalScale;
use atlas_catalogue::Closed;
use atlas_map::Bounds;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    Draft,
    #[default]
    Standard,
    Fine,
}
impl Quality {
    /// Default dyadic adaptive detail multiplier for continental, regional, and city maps.
    pub fn default_adaptive(self) -> u8 {
        match self {
            Self::Draft => 4,
            Self::Standard => 8,
            Self::Fine => 16,
        }
    }
}

/// Supported power-of-two adaptive detail multipliers (`1×` = off, up to `32×`).
pub const ADAPTIVE_MULTIPLIERS: [u8; 6] = [1, 2, 4, 8, 16, 32];

/// Regional area subdivision factor (`1/25` area ≈ `5×` linear refinement per step).
/// Matches the adaptive parent detail envelope (`4×` Draft/interiors, `8×` Standard triggers)
/// and steps from a continental world to real scale in 2–3 regional maps.
pub const REGION_SUBDIVISION: f64 = 25.0;

/// Reference continental world area (`6,000 × 3,000 km` = `18,000,000 km²`).
const WORLD_REFERENCE_AREA: f64 = 6e6 * 3e6;

/// Base cell area (`m²`) for a Standard-quality reference world (`90,000` cells ≈ `14.14 km` spacing).
const WORLD_CELL_AREA: f64 = 200e6;

/// Target base cell count for Standard-quality regional and city frames (`~300 × 250` cells).
const REGIONAL_TARGET_CELLS: f64 = 75_000.;

/// Authoring band of a map, determined by its physical extent and local map kind
/// rather than how many parent refinement hops led to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScaleBand {
    /// Root continental / planetary map.
    World,
    /// Country / realm / macro-region (`~1/25` of a world, `>= 120,000 km²`).
    Country,
    /// Province / duchy / march (`~1/625` of a world, `5,000..120,000 km²`).
    Province,
    /// Barony / valley / local campaign area (`< 5,000 km²`, non-local).
    Local,
    /// Urban composition map (`~5–18 km` across).
    City,
    /// Tabletop hex street map.
    Street,
    /// Tabletop hex outdoor ground map.
    Ground,
}

impl ScaleBand {
    /// Classify a map from its physical frame area (`km²`), local map kind, and whether it is regional.
    pub fn classify(frame_area_km2: f64, local: Option<LocalScale>, regional: bool) -> Self {
        match local {
            Some(LocalScale::City) => Self::City,
            Some(LocalScale::Street { .. }) => Self::Street,
            Some(LocalScale::Ground { .. }) => Self::Ground,
            None if !regional => Self::World,
            None if frame_area_km2 >= 120_000. => Self::Country,
            None if frame_area_km2 >= 5_000. => Self::Province,
            None => Self::Local,
        }
    }
}

/// Continuous physical-scale context shared across generation processes so regional
/// thresholds and feature tiers derive from map extent rather than hop count or binary flags.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaleContext {
    pub band: ScaleBand,
    pub frame: Bounds,
    pub frame_area_km2: f64,
    pub span_m: f64,
    pub diagonal_m: f64,
    pub spacing_m: f64,
    pub finest_m: f64,
    pub adaptive: u8,
    pub regional: bool,
    pub least_region_km2: f64,
    pub parent_least_km2: Option<f64>,
}

/// A map holds a feature as an individual once its renown reaches across this share of the
/// map's span: about the room its name takes on the sheet.
const NOTED_SHARE: f64 = 0.02;

impl ScaleContext {
    /// Build physical scale context from frame bounds, scale settings, local map kind,
    /// regional flag, and optional parent `least_region_km2`.
    pub fn of(
        frame: Bounds,
        scale: Scale,
        local: Option<LocalScale>,
        regional: bool,
        parent_least_km2: Option<f64>,
    ) -> Self {
        let w = (frame.2 - frame.0).abs().max(1.);
        let h = (frame.3 - frame.1).abs().max(1.);
        let frame_area_km2 = (w * h) / 1e6;
        let span_m = w.min(h);
        let diagonal_m = w.hypot(h);
        let measures = scale.measures(frame, local);
        let band = ScaleBand::classify(frame_area_km2, local, regional);
        let raw_least = match band {
            ScaleBand::World => 20_000.,
            ScaleBand::Country | ScaleBand::Province | ScaleBand::Local => {
                (frame_area_km2 * 0.002).clamp(0.5, 5_000.)
            }
            ScaleBand::City | ScaleBand::Street | ScaleBand::Ground => {
                (frame_area_km2 * 0.005).clamp(0.05, 5.)
            }
        };
        let least_region_km2 = match (band, parent_least_km2) {
            (ScaleBand::Country | ScaleBand::Province | ScaleBand::Local, Some(parent_least))
                if parent_least > 0. =>
            {
                raw_least.min(parent_least * 0.35).max(0.25)
            }
            _ => raw_least,
        };
        Self {
            band,
            frame,
            frame_area_km2,
            span_m,
            diagonal_m,
            spacing_m: measures.spacing,
            finest_m: measures.finest_spacing(),
            adaptive: measures.adaptive,
            regional,
            least_region_km2,
            parent_least_km2,
        }
    }

    /// Build a [`ScaleContext`] directly from an active sampling grid (`frame`, `spacing_m`,
    /// `adaptive`, whether the domain is a metric local map, and whether it refines a parent).
    pub fn from_sampling(
        frame: Bounds,
        spacing_m: f64,
        adaptive: u8,
        local_metric: bool,
        regional: bool,
    ) -> Self {
        let w = (frame.2 - frame.0).abs().max(1.);
        let h = (frame.3 - frame.1).abs().max(1.);
        let frame_area_km2 = (w * h) / 1e6;
        let span_m = w.min(h);
        let diagonal_m = w.hypot(h);
        let local = local_metric.then_some(LocalScale::City);
        let band = ScaleBand::classify(frame_area_km2, local, regional);
        let least_region_km2 = match band {
            ScaleBand::World => 20_000.,
            ScaleBand::Country | ScaleBand::Province | ScaleBand::Local => {
                (frame_area_km2 * 0.002).clamp(0.5, 5_000.)
            }
            ScaleBand::City | ScaleBand::Street | ScaleBand::Ground => {
                (frame_area_km2 * 0.005).clamp(0.05, 5.)
            }
        };
        let eff_adaptive = adaptive.max(1);
        let eff_spacing = spacing_m.max(0.5);
        Self {
            band,
            frame,
            frame_area_km2,
            span_m,
            diagonal_m,
            spacing_m: eff_spacing,
            finest_m: (eff_spacing / f64::from(eff_adaptive)).max(0.25),
            adaptive: eff_adaptive,
            regional,
            least_region_km2,
            parent_least_km2: None,
        }
    }

    /// True when a feature of physical width/span `extent_m` spans at least `1.5×` the finest
    /// resolved grid cell on this map and can therefore be shaped as an areal polygon/corridor.
    pub fn resolves_extent(self, extent_m: f64) -> bool {
        extent_m >= 1.5 * self.finest_m
    }

    /// Whether this map notes a feature known `renown_m` away, and so holds it as an
    /// individual. Renown is how far a feature is known, so it is measured against how much
    /// country the map covers, never against the mesh.
    pub fn notes_renown(self, renown_m: f64) -> bool {
        renown_m >= self.noted_m()
    }

    /// How far a feature must be known for this map to note it, which is also how far apart two
    /// features of one kind must stand for the map to tell them apart.
    pub fn noted_m(self) -> f64 {
        NOTED_SHARE * self.span_m
    }

    /// Characteristic linear length `sqrt(frame_area)` in metres.
    pub fn characteristic_m(self) -> f64 {
        (self.frame_area_km2 * 1e6).sqrt()
    }

    /// Characteristic side length `sqrt(least_region_km2)` in metres.
    pub fn least_side_m(self) -> f64 {
        (self.least_region_km2 * 1e6).sqrt()
    }

    pub fn is_world(self) -> bool {
        self.band == ScaleBand::World
    }

    pub fn is_regional(self) -> bool {
        matches!(
            self.band,
            ScaleBand::Country | ScaleBand::Province | ScaleBand::Local
        )
    }

    pub fn is_local(self) -> bool {
        matches!(
            self.band,
            ScaleBand::City | ScaleBand::Street | ScaleBand::Ground
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Projection {
    EqualArea,
    EvenDegrees,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Geography {
    pub cylindrical: bool,
    pub south: f64,
    pub north: f64,
    pub projection: Projection,
}
impl Default for Geography {
    fn default() -> Self {
        Self {
            cylindrical: true,
            south: -70.,
            north: 70.,
            projection: Projection::EqualArea,
        }
    }
}
impl Geography {
    pub fn validate(self) -> Result<(), &'static str> {
        if self.south >= -90. && self.north <= 90. && self.south < self.north {
            Ok(())
        } else {
            Err("Choose increasing latitude limits between −90 and 90 degrees")
        }
    }
    pub fn latitude(self, world: Bounds, y: f64) -> f64 {
        let t = ((y - world.1) / (world.3 - world.1)).clamp(0., 1.);
        let lerp = |a: f64, b: f64| a + t * (b - a);
        match self.projection {
            Projection::EvenDegrees => lerp(self.south, self.north),
            Projection::EqualArea => {
                lerp(self.south.to_radians().sin(), self.north.to_radians().sin())
                    .clamp(-1., 1.)
                    .asin()
                    .to_degrees()
            }
        }
    }
    pub fn northing(self, world: Bounds, latitude: f64) -> f64 {
        self.extended_northing(world, latitude.clamp(self.south, self.north))
    }
    /// Northing on this chart's projection, continued past its latitude limits.
    fn extended_northing(self, world: Bounds, latitude: f64) -> f64 {
        let ordinate = |v: f64| match self.projection {
            Projection::EvenDegrees => v,
            Projection::EqualArea => v.to_radians().sin(),
        };
        world.1
            + (world.3 - world.1) * (ordinate(latitude) - ordinate(self.south))
                / (ordinate(self.north) - ordinate(self.south))
    }
    /// The whole globe, pole to pole, on this chart's projection and coordinates: the
    /// chart is the band of it between its latitude limits.
    pub fn globe(self, world: Bounds) -> (Bounds, Self) {
        let bounds = Bounds(
            world.0,
            self.extended_northing(world, -90.),
            world.2,
            self.extended_northing(world, 90.),
        );
        (
            bounds,
            Self {
                south: -90.,
                north: 90.,
                ..self
            },
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WorldFrame {
    pub bounds: Bounds,
    pub geography: Option<Geography>,
}
impl WorldFrame {
    pub fn width(self) -> Option<f64> {
        self.geography
            .filter(|g| g.cylindrical)
            .map(|_| self.bounds.2 - self.bounds.0)
    }
    pub fn dx(self, x: f64) -> f64 {
        self.width().map_or(x, |w| x - (x / w).round() * w)
    }
    pub fn margin(self, [x, y]: [f64; 2]) -> f64 {
        let b = self.bounds;
        let horizontal = if self.width().is_some() {
            f64::INFINITY
        } else {
            (x - b.0).min(b.2 - x)
        };
        horizontal.min(y - b.1).min(b.3 - y)
    }
    pub fn ocean_margin(self, p: [f64; 2]) -> f64 {
        let b = self.bounds;
        let x = if self.width().is_some() {
            f64::INFINITY
        } else {
            (p[0] - b.0).min(b.2 - p[0])
        };
        let g = self.geography.unwrap_or_default();
        let south = if g.south == -90. {
            f64::INFINITY
        } else {
            p[1] - b.1
        };
        let north = if g.north == 90. {
            f64::INFINITY
        } else {
            b.3 - p[1]
        };
        x.min(south).min(north)
    }
    pub fn sample(self, p: [f64; 2], f: impl Fn([f64; 2]) -> f64) -> f64 {
        let Some(w) = self.width() else { return f(p) };
        let x = (p[0] - self.bounds.0).rem_euclid(w);
        let a = [self.bounds.0 + x, p[1]];
        crate::spatial::mix(f(a), f([a[0] - w, p[1]]), crate::spatial::smooth(x / w))
    }
    pub fn copies(self, g: &atlas_map::Geometry) -> Vec<atlas_map::Geometry> {
        match self.width() {
            Some(w) => vec![
                atlas_map::regions::translate(g, -w),
                g.clone(),
                atlas_map::regions::translate(g, w),
            ],
            None => vec![g.clone()],
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scale {
    pub quality: Quality,
    pub level: u32,
    /// Optional power-of-two adaptive resolution multiplier (`1, 2, 4, 8, 16, 32`);
    /// defaults by `Quality` (`Draft=4×`, `Standard=8×`, `Fine=16×`, or `1×` on tabletop hex maps).
    #[serde(default)]
    pub adaptive: Option<u8>,
}
/// Map-relative distances are fractions of the short axis. Areas use the full
/// rectangular footprint and volumes take a physical thickness in metres.
#[derive(Clone, Copy, Debug)]
pub struct Measures {
    pub bounds: Bounds,
    pub spacing: f64,
    pub adaptive: u8,
}
impl Measures {
    pub fn finest_spacing(self) -> f64 {
        self.spacing / f64::from(self.adaptive.max(1))
    }
    pub fn length(self, fraction: f64) -> f64 {
        crate::spatial::span(self.bounds) * fraction
    }
    pub fn area(self, fraction: f64) -> f64 {
        (self.bounds.2 - self.bounds.0) * (self.bounds.3 - self.bounds.1) * fraction
    }
    pub fn volume(self, area_fraction: f64, thickness: f64) -> f64 {
        self.area(area_fraction) * thickness
    }
    pub fn cells_in(self, area: f64) -> f64 {
        (area / self.spacing.powi(2)).ceil()
    }
    pub fn dimensions(self) -> [u32; 2] {
        [self.bounds.2 - self.bounds.0, self.bounds.3 - self.bounds.1]
            .map(|length| (length / self.spacing).ceil().max(1.) as u32)
    }
}
impl Scale {
    pub fn validate_adaptive(multiplier: Option<u8>) -> Result<Option<u8>, &'static str> {
        match multiplier {
            None => Ok(None),
            Some(m) if ADAPTIVE_MULTIPLIERS.contains(&m) => Ok(Some(m)),
            Some(_) => Err("Choose an adaptive detail multiplier of 1, 2, 4, 8, 16 or 32"),
        }
    }
    pub fn adaptive_multiplier(self, local: Option<LocalScale>) -> u8 {
        if matches!(
            local,
            Some(LocalScale::Ground { .. } | LocalScale::Street { .. })
        ) {
            return 1;
        }
        if let Some(m) = self.adaptive {
            return m.clamp(1, 32).next_power_of_two().min(32);
        }
        self.quality.default_adaptive()
    }
    pub fn measures(self, bounds: Bounds, local: Option<LocalScale>) -> Measures {
        let nominal = self.spacing(local);
        // Ground and street sampling follows the chosen tabletop hex exactly.
        // Regional and city frames derive base spacing continuously from physical frame area
        // so jumping directly to a 200 km province matches stepping World -> Country -> Province.
        let spacing = if matches!(
            local,
            Some(LocalScale::Ground { .. } | LocalScale::Street { .. })
        ) {
            nominal
        } else {
            let w = (bounds.2 - bounds.0).abs().max(1.);
            let h = (bounds.3 - bounds.1).abs().max(1.);
            let long = w.max(h);
            let stations = match self.quality {
                Quality::Draft => 96.,
                Quality::Standard => 192.,
                Quality::Fine => 384.,
            };
            if self.level == 0 && local.is_none() {
                nominal.min(long / stations)
            } else {
                let quality_factor = match self.quality {
                    Quality::Draft => 2.,
                    Quality::Standard => 1.,
                    Quality::Fine => 0.5,
                };
                let extent = ((w * h) / REGIONAL_TARGET_CELLS).sqrt() * quality_factor;
                extent.min(long / stations)
            }
        };
        let adaptive = self.adaptive_multiplier(local);
        Measures {
            bounds,
            spacing,
            adaptive,
        }
    }
    /// Build continuous physical-scale context for a map frame.
    pub fn context(
        self,
        frame: Bounds,
        local: Option<LocalScale>,
        regional: bool,
        parent_least_km2: Option<f64>,
    ) -> ScaleContext {
        ScaleContext::of(frame, self, local, regional, parent_least_km2)
    }
    pub fn child(self, area: f64, depth: usize, quality: Option<Quality>) -> Self {
        self.child_with_adaptive(area, depth, quality, None)
    }
    pub fn child_with_adaptive(
        self,
        area: f64,
        depth: usize,
        quality: Option<Quality>,
        adaptive: Option<u8>,
    ) -> Self {
        let extent_level = ((WORLD_REFERENCE_AREA / area.max(1.)).log(REGION_SUBDIVISION))
            .round()
            .max(0.) as u32;
        let inherited = if quality.is_some() && quality != Some(self.quality) {
            None
        } else {
            self.adaptive
        };
        Self {
            quality: quality.unwrap_or(self.quality),
            level: extent_level.max(self.level.saturating_add(depth.max(1) as u32)),
            adaptive: adaptive.or(inherited),
        }
    }
    pub fn hex_edges(self) -> u32 {
        match self.quality {
            Quality::Draft => 1,
            Quality::Standard => 2,
            Quality::Fine => 3,
        }
    }
    pub fn cell_area(self, local: Option<LocalScale>) -> f64 {
        self.spacing(local).powi(2)
    }
    pub fn spacing(self, local: Option<LocalScale>) -> f64 {
        if let Some(LocalScale::Street { hex_size } | LocalScale::Ground { hex_size }) = local {
            let triangles = 6. * f64::from(self.hex_edges()).powi(2);
            return (hex_size.item().across_flats.powi(2) * 3_f64.sqrt() / 2. / triangles).sqrt();
        }
        let standard = WORLD_CELL_AREA / REGION_SUBDIVISION.powf(f64::from(self.level));
        standard.sqrt()
            * match self.quality {
                Quality::Draft => 2.,
                Quality::Standard => 1.,
                Quality::Fine => 0.5,
            }
    }
    /// Keep enough samples to resolve the physical shape even in a coarse world.
    pub fn trace_step(self, reach: f64, minimum_segments: f64) -> f64 {
        let minimum = match self.quality {
            Quality::Draft => minimum_segments,
            Quality::Standard => minimum_segments * 1.5,
            Quality::Fine => minimum_segments * 2.,
        };
        (reach / minimum).min(self.spacing(None) * 0.5)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_publication::HexSize;

    #[test]
    fn street_and_ground_scales_never_inherit_adaptive_multiplier() {
        let scale = Scale {
            quality: Quality::Standard,
            level: 6,
            adaptive: Some(8),
        };
        assert_eq!(scale.adaptive_multiplier(None), 8);
        assert_eq!(scale.adaptive_multiplier(Some(LocalScale::City)), 8);
        assert_eq!(
            scale.adaptive_multiplier(Some(LocalScale::Street {
                hex_size: HexSize::TenMetres,
            })),
            1
        );
        assert_eq!(
            scale.adaptive_multiplier(Some(LocalScale::Ground {
                hex_size: HexSize::OneAndHalfMetres,
            })),
            1
        );
    }
}
