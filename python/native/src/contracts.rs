//! Type metadata for the Python contract generator. Each declaration and its
//! dependencies come from the same ts-rs implementation as its wire type.
use atlas_generation_v2::{geography, intent, processes, scale};
use atlas_host::catalogues;
use atlas_map::{self as map, authoring, structure};
use pyo3::prelude::*;
use std::collections::BTreeMap;
use ts_rs::{Config, TS};

type Declaration = (String, String, Vec<String>);

fn describe<T: TS + 'static>(cfg: &Config) -> Declaration {
    let dependencies = T::dependencies(cfg)
        .into_iter()
        .map(|d| d.ts_name)
        .collect();
    (T::ident(cfg), T::decl(cfg), dependencies)
}

#[pyfunction]
pub fn contract_types() -> BTreeMap<&'static str, Vec<Declaration>> {
    let cfg = Config::default();
    macro_rules! group {
        ($($ty:ty),+ $(,)?) => { vec![$(describe::<$ty>(&cfg)),+] };
    }
    BTreeMap::from([
        (
            "map",
            group![
                serde_json::Value,
                map::MapRef,
                map::MapDescriptor,
                map::RealScaleKind,
                map::RealScale,
                map::CreatorLayer,
                map::RegionScale,
                map::MapRegion,
                map::MapView,
                map::MapNavigationState,
                map::NavigationChange,
                map::RegionQuery,
                map::RegionCandidate,
                map::RegionChoices,
                map::RegionDrawing,
                map::RegionDrawingResult,
                map::regions::RegionInput,
                map::PublicationState,
                map::Position,
                map::Bounds,
                map::MapSpace,
                map::MapFrame,
                map::Geometry,
                map::GeometryQuery,
                map::GeometryResult,
                map::CoverageRequest,
                map::RegionGeometry,
                map::RegionSelection,
                map::MapLayer,
                map::LayerCatalog,
                map::DisplayUnit,
                map::MapFeatureType,
                map::KindSize,
                map::MagicDepiction,
                map::GeometryType,
                map::PropertyType,
                map::MapProperty,
                map::MapVectorStyle,
                map::MapFeatureTypeStyle,
                map::LayerSource,
                map::RasterSource,
                map::RasterBand,
                map::VectorSource,
                map::Category,
                map::SurfaceAppearance,
                map::MapFeature,
                map::MapFeatureCatalog,
                map::MapColumn,
                map::MapEntity,
                map::LanguageShare,
                map::PopulationGroup,
                map::MapRelation,
                map::IllustrationGeometry,
                map::Inspection,
                map::BandValue,
                map::MapSample,
                map::SampleWindow,
                map::InspectionSection,
                map::HistoryEntry,
            ],
        ),
        (
            "authoring",
            group![
                map::town::AddressMatch,
                authoring::EditCommand,
                authoring::Transform,
                authoring::EditOutcome,
                authoring::EditHistory,
                authoring::EditStep,
                authoring::AuthoringChoices,
                authoring::HexClass,
            ],
        ),
        (
            "structure",
            group![
                structure::StructureSite,
                structure::ConnectionTarget,
                structure::ConnectionCandidate,
                structure::SiteContext,
                structure::MagicShare,
                structure::NearbyFeature,
                structure::PlaceRecord,
            ],
        ),
        (
            "geography",
            group![
                atlas_publication::HexSize,
                scale::Quality,
                scale::Projection,
                scale::Geography,
                intent::GeographicOutcome,
                intent::Placement,
                processes::ProcessPanel,
                geography::StageStatus,
                intent::GeographicIntent,
            ],
        ),
        (
            "catalogues",
            group![
                catalogues::CatalogueGroup,
                catalogues::CatalogueListing,
                catalogues::ListedItem,
                catalogues::CatalogueInputs,
                catalogues::OddsRequest,
                catalogues::ItemOdds,
            ],
        ),
    ])
}
