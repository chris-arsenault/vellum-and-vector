//! Bodies: shapes earlier processes placed for a cause, which hold their own ground inside
//! or across the natural regions — a river's plains, a lake, a salt pan or an old lake
//! bed, a volcano, a craft's landscape. Each is a place of its own to every ecology
//! process, measured as a region is, and a point in it is the body's before the region's.
use super::*;
use crate::hydrology::WaterNetwork;

/// What made a body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BodyKind {
    /// Ground a river floods and lays its alluvium on.
    RiverPlain,
    Lake,
    SaltLake,
    /// A dry basin's floor where water dried and left its salt.
    SaltPan,
    /// The floor of a lake that has gone.
    LakeBed,
    /// A volcano's cone, shield or lava plain.
    Volcano,
    /// A craft's landscape.
    Craft(SupportKind),
    /// The sea over the continental shelf, shallower than its edge.
    Sea,
    /// The open ocean beyond the shelf's edge.
    DeepSea,
}
impl BodyKind {
    /// Whether the body is water rather than ground.
    pub fn water(self) -> bool {
        matches!(
            self,
            Self::Lake | Self::SaltLake | Self::Sea | Self::DeepSea
        )
    }
    /// Whether the body is the sea.
    pub fn sea(self) -> bool {
        matches!(self, Self::Sea | Self::DeepSea)
    }
}
/// Metres below the sea at which the continental shelf ends and the slope to the deep
/// ocean begins.
pub(super) const SHELF_EDGE_M: f64 = 200.;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Body {
    #[serde(with = "crate::store::compact_id")]
    pub id: Id,
    pub kind: BodyKind,
    /// The earlier feature that is this body.
    #[serde(with = "crate::store::compact_id")]
    pub cause: Id,
    #[serde(with = "crate::store::compact_geometry")]
    pub geometry: Geometry,
    pub area_km2: f64,
    /// The region holding most of it, by its place in the map's list.
    pub region: Option<u32>,
    pub conditions: Conditions,
}
/// This map's bodies, each at least one terrain reading across: smaller ground has no
/// conditions of its own on this map.
pub(super) fn bodies(
    d: &Domain<'_>,
    up: &Upstream<'_>,
    measure: &conditions::Measure<'_>,
    regions: &[NaturalRegion],
    seas: Vec<(BodyKind, Geometry)>,
) -> Result<Vec<Body>, String> {
    let k = d.k;
    let least_km2 = d.fidelity().powi(2) / 1e6;
    let region_bounds: Vec<Bounds> = regions
        .iter()
        .map(|r| k.bounds(&r.geometry))
        .collect::<Result<_, _>>()?;
    let simple_frame = d.terrain.footprint.is_none();
    let f = d.frame;
    let mut out = vec![];
    for (kind, cause, raw) in found(d, up, seas)? {
        let Some(g) = clip_to_outline(k, &raw, &d.outline, simple_frame, f)? else {
            continue;
        };
        let area_km2 = k.area(&g)? / 1e6;
        if area_km2 < least_km2 {
            continue;
        }
        let region = if kind.sea() || regions.is_empty() {
            None
        } else {
            dominant_region(k, &g, regions, &region_bounds)?
        };
        out.push(Body {
            id: d.lineage.own("ecological body", &cause.to_string()),
            kind,
            cause,
            area_km2,
            region,
            conditions: measure.of_body(&g, kind)?,
            geometry: g,
        });
    }
    Ok(out)
}
fn clip_to_outline(
    k: &dyn SpatialKernel,
    g: &Geometry,
    outline: &Geometry,
    simple_frame: bool,
    f: Bounds,
) -> Result<Option<Geometry>, String> {
    if simple_frame {
        let b = k.bounds(g)?;
        if b.0 >= f.0 && b.1 >= f.1 && b.2 <= f.2 && b.3 <= f.3 {
            return Ok(atlas_map::regions::polygon(g.clone()));
        }
    }
    areal(k, g, outline, Overlay::Intersection)
}
fn dominant_region(
    k: &dyn SpatialKernel,
    g: &Geometry,
    regions: &[NaturalRegion],
    region_bounds: &[Bounds],
) -> Result<Option<u32>, String> {
    let b = k.bounds(g)?;
    let mut indices = vec![];
    let mut shapes = vec![];
    for (i, rb) in region_bounds.iter().enumerate() {
        if b.2 >= rb.0 && rb.2 >= b.0 && b.3 >= rb.1 && rb.3 >= b.1 {
            indices.push(i);
            shapes.push(regions[i].geometry.clone());
        }
    }
    if shapes.is_empty() {
        return Ok(None);
    }
    let held = k.intersection_areas(g, &shapes)?;
    Ok((0..held.len())
        .filter(|&i| held[i] > 0.)
        .max_by(|&a, &b| held[a].total_cmp(&held[b]))
        .map(|i| indices[i] as u32))
}
/// The shapes earlier processes placed that are bodies: the sea, river plains, salt pans
/// and old lake beds, lakes, craft landscapes and volcanoes.
fn found(
    d: &Domain<'_>,
    up: &Upstream<'_>,
    seas: Vec<(BodyKind, Geometry)>,
) -> Result<Vec<(BodyKind, Id, Geometry)>, String> {
    let mut found: Vec<(BodyKind, Id, Geometry)> = vec![];
    for (n, (kind, g)) in seas.into_iter().enumerate() {
        found.push((kind, d.lineage.own("sea", &n.to_string()), g));
    }
    let water = up.optional::<WaterNetwork>()?;
    for f in water.map_or(&[][..], |w| &w.landforms) {
        let kind = match f.kind.as_str() {
            "floodplain" | "alluvial-plain" => BodyKind::RiverPlain,
            "salt-pan" => BodyKind::SaltPan,
            "pluvial-lake-bed" => BodyKind::LakeBed,
            _ => continue,
        };
        found.push((kind, f.id, f.geometry.clone()));
    }
    for s in d.supports(&[SupportKind::Lake]) {
        let kind = if s.saline {
            BodyKind::SaltLake
        } else {
            BodyKind::Lake
        };
        found.push((kind, s.id, s.geometry.clone()));
    }
    for s in d.supports(&conditions::CRAFTS) {
        found.push((BodyKind::Craft(s.kind), s.id, s.geometry.clone()));
    }
    let mut seen_volcanoes = std::collections::BTreeSet::new();
    for f in &d.terrain.forms.forms {
        if matches!(
            f.kind,
            Shape::Volcano | Shape::ShieldVolcano | Shape::LavaPlateau | Shape::Caldera
        ) {
            seen_volcanoes.insert(f.id);
            found.push((BodyKind::Volcano, f.id, f.geometry()));
        }
    }
    // Volcanic ground the landforms above do not draw: edifices beyond the map's edge whose
    // aprons reach in.
    let volcanic = crate::resolution::Presences::gather([d
        .terrain
        .forms
        .volcanics
        .presences(crate::resolution::FamilyKey::Volcanics)?]);
    for (volcano, ground) in volcanic.bodies(d.terrain.frame) {
        if seen_volcanoes.insert(volcano.place_id) {
            found.push((BodyKind::Volcano, volcano.place_id, ground.clone()));
        }
    }
    Ok(found)
}
