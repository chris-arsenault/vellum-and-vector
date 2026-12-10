//! Living resources and hazards a map draws, each placed where its cause lies and shaped
//! as that cause shapes it:
//!
//! - fishing banks: the shelf where upwelling brings cold, rich water up, by the `level`
//!   of its upwelling;
//! - volcanic fields: a `halo` about the vent of each volcano that still stirs and erupts
//!   with force, as far as its kind of eruption runs out, on land, fields that meet joined;
//! - flood country: a river's plain where its ground floods, the plain itself;
//! - avalanche country: a range's ground above where its winters turn hard on steep
//!   slopes, by the `level` of its height;
//! - storm coasts: the land's `shore` under a storm track, as deep inland as storms
//!   reach;
//! - magic blights: `around` the landscapes where the Veil tears or magics meet.
//!
//! A refined map adds the ground a reader walks: landslide ground on steep, soiled slopes
//! and the beds of stone, clay, gravel, salt and peat at the levels of each place that
//! hold them.
use super::formation::{Formation, Record, Site};
use super::*;
use crate::climate::Ocean;
use crate::forming::{around, band, corridor, halo, level, Contour};
use crate::landforms::Shape;
use atlas_map::spatial::Overlay;

/// Upwelling, as a share of its strongest, from which a shelf's water is rich enough to
/// hold a fishing bank.
const BANK_UPWELLING: f64 = 0.25;
/// How far from its vent a volcano's eruptions threaten the ground, in metres, by how it
/// erupts: a cinder cone's lava and ash about its own small cone, a stratovolcano's
/// pyroclastic flows and lahars down its flanks, a caldera's ignimbrite sheets farthest,
/// a shield's lava flows between. A world's volcano is often a whole massif; the danger
/// is set by the eruption, not the massif.
fn runout(kind: Shape, width_m: f64) -> f64 {
    match kind {
        Shape::CinderCone => 2. * width_m,
        Shape::ShieldVolcano => 20_000.,
        Shape::Caldera => 60_000.,
        _ => 30_000.,
    }
}
/// The share of a river plain's ground that floods from which it is flood country.
const FLOOD_SHARE: f64 = 0.5;
/// The share of a range's ground in steep, hard-wintered levels from which it is
/// avalanche country.
const AVALANCHE_SHARE: f64 = 0.25;
/// How far inland storms off the sea reach, in a storm track's widths.
const STORM_INLAND: f64 = 0.15;
/// How far a blight reaches beyond its landscape, in metres at full strength.
const BLIGHT_M: f64 = 20_000.;

fn site(cause: Id, ground: Geometry, at: Point, size_m: f64, strength: f64) -> Site {
    Site {
        cause,
        ground,
        line: None,
        at,
        size_m,
        strength,
        width_m: 0.,
        setting: None,
        commodity: None,
    }
}
fn drawn(kind: ResourceKind, site: &Site, grade: f64) -> Record {
    Record {
        kind,
        source: Id::v5(site.cause, class_name(kind).as_bytes()),
        grade,
        commodity: None,
        species: None,
        drawn: true,
    }
}

/// Fishing banks over shelves where upwelling brings rich water up.
pub(super) struct Banks<'a>(pub Option<&'a Ocean>);
impl Formation for Banks<'_> {
    fn settings(&self, w: &Formations<'_>) -> Result<Vec<Site>, String> {
        let Some(_) = self.0 else { return Ok(vec![]) };
        let k = w.d.k;
        let mut out = vec![];
        for b in w.natural.bodies.iter().filter(|b| b.kind == BodyKind::Sea) {
            let at = crate::spatial::xy(k.interior_position(&b.geometry)?);
            out.push(site(
                b.cause,
                b.geometry.clone(),
                at,
                (b.area_km2 * 1e6).sqrt(),
                1.,
            ));
        }
        Ok(out)
    }
    fn richness(&self, w: &Formations<'_>, _: &mut Site) -> f64 {
        0.4 + w.c.fish
    }
    fn shape(&self, w: &Formations<'_>, s: &Site, _: f64) -> Result<Option<Geometry>, String> {
        let Some(ocean) = self.0 else { return Ok(None) };
        let upwelling = |p: Point| Ok(ocean.sample(p).map_or(0., |m| m.upwelling));
        let contour = Contour {
            level: BANK_UPWELLING,
            above: true,
            mesh_m: w.d.fidelity().max(ocean.spacing_m() * 0.5),
        };
        level(
            w.d.k,
            &s.ground,
            &upwelling,
            contour,
            &w.edge("fishing banks"),
        )
    }
    fn record(&self, _: &Formations<'_>, s: &Site, richness: f64) -> Record {
        drawn(ResourceKind::Fish, s, (richness / 1.4).min(1.))
    }
}

/// Volcanic fields about the volcanoes that still stir and erupt with force.
pub(super) struct VolcanicFields;
impl Formation for VolcanicFields {
    fn settings(&self, w: &Formations<'_>) -> Result<Vec<Site>, String> {
        let k = w.d.k;
        let mut fields = vec![];
        let mut causes = vec![];
        let b = w.d.frame;
        let base_edge = w.edge("volcanic fields");
        for f in &w.d.terrain.forms.forms {
            let volcano = matches!(
                f.kind,
                Shape::Volcano | Shape::Caldera | Shape::ShieldVolcano | Shape::CinderCone
            );
            if !volcano || f.extinct() {
                continue;
            }
            // Shield volcanoes erupt gently; half threaten the ground around them.
            let explosive = f.kind != Shape::ShieldVolcano
                || w.draw(f.id, ResourceKind::Volcanic).unit([0., 0.]) < 0.5;
            if !explosive {
                continue;
            }
            let reach = runout(f.kind, f.width);
            let margin = reach + base_edge.pull_m;
            if f.center[0] + margin < b.0
                || b.2 < f.center[0] - margin
                || f.center[1] + margin < b.1
                || b.3 < f.center[1] - margin
            {
                continue;
            }
            let edge = crate::forming::Edge {
                mesh_m: base_edge.mesh_m.max(reach / 64.),
                ..base_edge
            };
            if let Some(g) = halo(k, f.center, &|_| reach, &edge)? {
                fields.push(g);
                causes.push(f.id);
            }
        }
        // Fields that meet are one, known by their first volcano.
        let field_bounds: Vec<Bounds> = fields
            .iter()
            .map(|g| k.bounds(g))
            .collect::<Result<_, _>>()?;
        let mut out = vec![];
        if let Some(all) = union(k, &fields)? {
            for part in parts(all) {
                let pb = k.bounds(&part)?;
                let at = crate::spatial::xy(k.interior_position(&part)?);
                let cause = causes
                    .iter()
                    .zip(&fields)
                    .zip(&field_bounds)
                    .find(|((_, g), fb)| {
                        pb.2 >= fb.0
                            && fb.2 >= pb.0
                            && pb.3 >= fb.1
                            && fb.3 >= pb.1
                            && k.relation(g, &part, atlas_map::spatial::Predicate::Intersects)
                                .unwrap_or(false)
                    })
                    .map_or(
                        Id::v5(w.d.lineage.own("volcanic field", "0"), &[]),
                        |((c, _), _)| *c,
                    );
                let size = k.area(&part)?.sqrt();
                out.push(site(cause, part, at, size, 1.));
            }
        }
        Ok(out)
    }
    fn richness(&self, _: &Formations<'_>, _: &mut Site) -> f64 {
        1.
    }
    /// The field on land: the sea over an island arc's flanks is not ground anyone holds.
    fn shape(&self, w: &Formations<'_>, s: &Site, _: f64) -> Result<Option<Geometry>, String> {
        let Some(land) = &w.land else {
            return Ok(None);
        };
        Ok(w.d
            .k
            .overlay(&s.ground, land, Overlay::Intersection)?
            .and_then(atlas_map::regions::polygon))
    }
    fn record(&self, _: &Formations<'_>, s: &Site, _: f64) -> Record {
        drawn(ResourceKind::Volcanic, s, 0.9)
    }
}

/// Flood country: the river plains whose ground floods.
pub(super) struct FloodCountry;
impl Formation for FloodCountry {
    fn settings(&self, w: &Formations<'_>) -> Result<Vec<Site>, String> {
        let k = w.d.k;
        let mut out = vec![];
        for (b, body) in w.natural.bodies.iter().enumerate() {
            if body.kind != BodyKind::RiverPlain {
                continue;
            }
            // The share under the river's floods that hydrology laid: a long plain falls
            // far along its course, so its catena levels cannot say which ground floods.
            let floods = w.natural.conditions(Place::Body(b)).floodplain;
            if floods >= FLOOD_SHARE {
                let at = crate::spatial::xy(k.interior_position(&body.geometry)?);
                // Known by the plain's own identity, as its place's record is.
                out.push(site(
                    body.id,
                    body.geometry.clone(),
                    at,
                    (body.area_km2 * 1e6).sqrt(),
                    floods,
                ));
            }
        }
        Ok(out)
    }
    fn richness(&self, _: &Formations<'_>, s: &mut Site) -> f64 {
        s.strength
    }
    fn shape(&self, _: &Formations<'_>, s: &Site, _: f64) -> Result<Option<Geometry>, String> {
        Ok(Some(s.ground.clone()))
    }
    fn record(&self, _: &Formations<'_>, s: &Site, richness: f64) -> Record {
        drawn(ResourceKind::Flood, s, richness)
    }
}

/// Avalanche country: a range's ground above where its winters turn hard. A mountain place
/// is one a range, fold belt or fault blocks raised, so its slopes are steep by what made
/// it; a catena level's mean slope on a coarse mesh cannot show that.
pub(super) struct AvalancheCountry;
/// The lowest catena level of a place whose winters are hard, and the share of the place
/// from there to its crest.
fn hard_winters(c: &Conditions) -> Option<(usize, f64)> {
    let l = (0..5).find(|&l| c.catena[l].air.winter_c() < HARD_WINTER_C)?;
    Some((l, c.catena[l..].iter().map(|v| v.share).sum()))
}
impl Formation for AvalancheCountry {
    fn settings(&self, w: &Formations<'_>) -> Result<Vec<Site>, String> {
        let k = w.d.k;
        let mut out = vec![];
        for (r, region) in w.natural.regions.iter().enumerate() {
            if region.character.relief != Relief::Mountain {
                continue;
            }
            let c = w.natural.conditions(Place::Region(r));
            let Some((_, share)) = hard_winters(c) else {
                continue;
            };
            if share >= AVALANCHE_SHARE {
                let at = crate::spatial::xy(k.interior_position(&region.geometry)?);
                out.push(site(
                    region.id,
                    region.geometry.clone(),
                    at,
                    region.area_km2.sqrt() * 1e3,
                    share,
                ));
            }
        }
        Ok(out)
    }
    fn richness(&self, _: &Formations<'_>, s: &mut Site) -> f64 {
        s.strength
    }
    fn shape(&self, w: &Formations<'_>, s: &Site, _: f64) -> Result<Option<Geometry>, String> {
        let Some(r) = w.natural.regions.iter().position(|g| g.id == s.cause) else {
            return Ok(None);
        };
        let c = w.natural.conditions(Place::Region(r));
        // From where the first level of hard winters begins.
        let Some((l, _)) = hard_winters(c) else {
            return Ok(None);
        };
        let from = c.level_floor_m(l);
        let terrain = w.d.terrain.evaluator(w.d.k)?;
        let mesh_m = w.d.fidelity();
        let height = |p: Point| terrain.height(p, w.d.detail_map().at(p));
        let contour = Contour {
            level: from,
            above: true,
            mesh_m,
        };
        level(
            w.d.k,
            &s.ground,
            &height,
            contour,
            &w.edge("avalanche country"),
        )
    }
    fn record(&self, _: &Formations<'_>, s: &Site, richness: f64) -> Record {
        drawn(ResourceKind::Avalanche, s, richness)
    }
}
/// The coldest month below which winters are hard.
const HARD_WINTER_C: f64 = -3.;

/// Storm coasts: the land's shore under each storm track.
pub(super) struct StormCoasts<'a>(pub Option<&'a Ocean>);
impl Formation for StormCoasts<'_> {
    fn settings(&self, w: &Formations<'_>) -> Result<Vec<Site>, String> {
        let Some(ocean) = self.0 else {
            return Ok(vec![]);
        };
        let k = w.d.k;
        let mut out = vec![];
        let b = w.d.frame;
        for t in &ocean.storms {
            if t.points.len() < 2 {
                continue;
            }
            let (mut x0, mut y0, mut x1, mut y1) = (
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            );
            for p in &t.points {
                x0 = x0.min(p[0]);
                y0 = y0.min(p[1]);
                x1 = x1.max(p[0]);
                y1 = y1.max(p[1]);
            }
            let margin = t.width_metres * (0.5 + STORM_INLAND);
            if x1 + margin < b.0 || b.2 < x0 - margin || y1 + margin < b.1 || b.3 < y0 - margin {
                continue;
            }
            let line = Geometry::LineString {
                coordinates: t.points.iter().map(|&p| Position::XY(p)).collect(),
            };
            let Some(track) = k.buffer(&line, t.width_metres / 2.)? else {
                continue;
            };
            let mut s = site(t.id, track, t.points[0], t.width_metres, 1.);
            s.width_m = t.width_metres;
            out.push(s);
        }
        Ok(out)
    }
    fn richness(&self, _: &Formations<'_>, _: &mut Site) -> f64 {
        1.
    }
    fn shape(&self, w: &Formations<'_>, s: &Site, _: f64) -> Result<Option<Geometry>, String> {
        let k = w.d.k;
        let Some(land) = &w.land else {
            return Ok(None);
        };
        let Some(under) = k
            .overlay(land, &s.ground, Overlay::Intersection)?
            .and_then(atlas_map::regions::polygon)
        else {
            return Ok(None);
        };
        let depth = STORM_INLAND * s.width_m;
        let edge = w.edge("storm coasts");
        let Some(coast) = k.boundary(land)? else {
            return Ok(None);
        };
        let Some(reach) = k.buffer(&s.ground, depth + edge.pull_m)? else {
            return Ok(None);
        };
        let Some(local_coast) = k.overlay(&coast, &reach, Overlay::Intersection)? else {
            return Ok(None);
        };
        let Some(band) = corridor(k, &local_coast, &|_, _| depth, &edge)? else {
            return Ok(None);
        };
        Ok(k.overlay(&band, &under, Overlay::Intersection)?
            .and_then(atlas_map::regions::polygon))
    }
    fn record(&self, _: &Formations<'_>, s: &Site, _: f64) -> Record {
        drawn(ResourceKind::Storm, s, 0.8)
    }
}

/// Magic blights about the landscapes where the Veil tears or magics meet.
pub(super) struct Blights;
impl Formation for Blights {
    fn settings(&self, w: &Formations<'_>) -> Result<Vec<Site>, String> {
        let k = w.d.k;
        let mut out = vec![];
        for s in w.d.supports(&[SupportKind::Veil, SupportKind::Confluence]) {
            let g = match &s.geometry {
                g @ (Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }) => g.clone(),
                g => match k.buffer(g, SPRING_M)? {
                    Some(g) => g,
                    None => continue,
                },
            };
            let at = crate::spatial::xy(k.interior_position(&g)?);
            out.push(site(s.id, g, at, 0., s.strength.min(1.)));
        }
        Ok(out)
    }
    fn richness(&self, _: &Formations<'_>, s: &mut Site) -> f64 {
        s.strength
    }
    fn shape(
        &self,
        w: &Formations<'_>,
        s: &Site,
        richness: f64,
    ) -> Result<Option<Geometry>, String> {
        let reach = BLIGHT_M * richness;
        let base_edge = w.edge("blights");
        let margin = reach + base_edge.pull_m;
        let b = w.d.frame;
        let sb = w.d.k.bounds(&s.ground)?;
        if sb.2 + margin < b.0 || b.2 < sb.0 - margin || sb.3 + margin < b.1 || b.3 < sb.1 - margin
        {
            return Ok(None);
        }
        let clipped =
            w.d.k
                .clip_by_rect(
                    &s.ground,
                    Bounds(b.0 - margin, b.1 - margin, b.2 + margin, b.3 + margin),
                )?
                .and_then(atlas_map::regions::polygon);
        let Some(local_ground) = clipped else {
            return Ok(None);
        };
        around(w.d.k, &local_ground, &|_, _| reach, &base_edge)
    }
    fn record(&self, _: &Formations<'_>, s: &Site, richness: f64) -> Record {
        drawn(ResourceKind::MagicalHazard, s, richness)
    }
}

/// A refined map's landslide ground: within each place, its ground at the levels whose
/// slopes slide and hold soil to slide.
pub(super) struct SlideGround;
impl Formation for SlideGround {
    fn settings(&self, w: &Formations<'_>) -> Result<Vec<Site>, String> {
        if w.d.detail == Detail::World {
            return Ok(vec![]);
        }
        place_sites(w, |w, place| w.threatened(place)[1].1)
    }
    fn richness(&self, _: &Formations<'_>, s: &mut Site) -> f64 {
        s.strength
    }
    fn shape(&self, w: &Formations<'_>, s: &Site, _: f64) -> Result<Option<Geometry>, String> {
        let Some(place) = w.place_of(s.cause) else {
            return Ok(None);
        };
        let catena = w.soils.catena(w.natural, place);
        let c = w.natural.conditions(place);
        let held: Vec<usize> = (0..5)
            .filter(|&l| {
                catena.levels[l]
                    .is_some_and(|soil| c.catena[l].slope > SLIDING && soil.depth_m > 0.3)
            })
            .collect();
        bands(w, &s.ground, place, &held, "landslide ground")
    }
    fn record(&self, _: &Formations<'_>, s: &Site, richness: f64) -> Record {
        drawn(ResourceKind::Landslide, s, richness)
    }
}

/// A refined map's beds of everyday ground: within each place, its ground at the levels
/// whose soil holds stone, clay, gravel, salt or peat.
pub(super) struct Beds(pub ResourceKind);
impl Formation for Beds {
    fn settings(&self, w: &Formations<'_>) -> Result<Vec<Site>, String> {
        if w.d.detail == Detail::World {
            return Ok(vec![]);
        }
        let kind = self.0;
        place_sites(w, |w, place| w.ground_share(place, kind))
    }
    fn richness(&self, _: &Formations<'_>, s: &mut Site) -> f64 {
        s.strength
    }
    fn shape(&self, w: &Formations<'_>, s: &Site, _: f64) -> Result<Option<Geometry>, String> {
        let Some(place) = w.place_of(s.cause) else {
            return Ok(None);
        };
        let held = w.ground_levels(place, self.0);
        bands(w, &s.ground, place, &held, "ground beds")
    }
    fn record(&self, _: &Formations<'_>, s: &Site, richness: f64) -> Record {
        let mut r = drawn(self.0, s, richness);
        r.source = Id::v5(s.cause, class_name(self.0).as_bytes());
        r.commodity = ground_commodity(self.0);
        r
    }
}

/// Every land place with a share above nought by `share`, as a site keyed by its id.
fn place_sites(
    w: &Formations<'_>,
    share: impl Fn(&Formations<'_>, Place) -> f64,
) -> Result<Vec<Site>, String> {
    let k = w.d.k;
    let mut out = vec![];
    for place in w.natural.every_place() {
        if matches!(place, Place::Body(b) if w.natural.bodies[b].kind.water()) {
            continue;
        }
        let s = share(w, place);
        if s <= 0. {
            continue;
        }
        let (g, km2, id) = w.natural.shape(place);
        let at = crate::spatial::xy(k.interior_position(g)?);
        out.push(site(id, g.clone(), at, (km2 * 1e6).sqrt(), s));
    }
    Ok(out)
}
/// The ground of a place at the catena levels `held`, each the `band` of height its level
/// stands in.
fn bands(
    w: &Formations<'_>,
    ground: &Geometry,
    place: Place,
    held: &[usize],
    purpose: &'static str,
) -> Result<Option<Geometry>, String> {
    let k = w.d.k;
    let c = w.natural.conditions(place);
    let terrain = w.d.terrain.evaluator(k)?;
    let mesh_m = w.d.fidelity();
    let height = |p: Point| terrain.height(p, w.d.detail_map().at(p));
    let edge = w.edge(purpose);
    let mut shapes = vec![];
    for &l in held {
        let from = (l > 0).then(|| c.level_floor_m(l));
        let to = (l < 4).then(|| c.level_floor_m(l + 1));
        shapes.extend(band(k, ground, &height, [from, to], mesh_m, &edge)?);
    }
    union(k, &shapes)
}
/// The commodity of a kind of everyday ground.
fn ground_commodity(kind: ResourceKind) -> Option<Commodity> {
    match kind {
        ResourceKind::Quarry => Some(Commodity::BuildingStone),
        ResourceKind::Clay => Some(Commodity::Clay),
        ResourceKind::Gravel => Some(Commodity::SandGravel),
        ResourceKind::Evaporite => Some(Commodity::Salt),
        ResourceKind::Peat => Some(Commodity::Peat),
        _ => None,
    }
}
fn parts(g: Geometry) -> Vec<Geometry> {
    match g {
        Geometry::Polygon { .. } => vec![g],
        Geometry::MultiPolygon { coordinates } => coordinates
            .into_iter()
            .map(|coordinates| Geometry::Polygon { coordinates })
            .collect(),
        _ => vec![],
    }
}
