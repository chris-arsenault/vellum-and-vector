//! Impact craters, terraced complex craters, and eroded cratonic astroblemes: the `Impacts`
//! [`Family`] of [`crate::resolution`].
//!
//! Ancient cratonic shield provinces preserve bolide impact scars over geological eras, whereas
//! young volcanic and active tectonic provinces rapidly bury or erode them. Each province opens a
//! rough spatial intensity distribution weighted by crustal survival; [`resolve`] localizes
//! impact sites as `ScaleContext` refines, draws a [`CraterForm`] from [`CRATER_FORMS`] weighed on
//! diameter, preservation, and marine setting, shapes the crater outline and outlier rings with
//! [`atlas_chance::profile::shape`], and decomposes large complex craters into `PartOf` central
//! peak uplifts or eroded ring hills once constituent scale resolves.
use super::crater_form::{CraterForm, CraterGround, CRATER_FORMS};
use super::edifice_form::oval;
use super::rims::shape_closed_ring;
use super::*;
use crate::{
    chance::Chance,
    continents::CoastIndex,
    figures::Figured,
    resolution::{
        draw_weighed, resolve, Articulation, Authority, Body, BodyZone, CarrierAnchor,
        Distribution, DistributionSpec, Effect, Family, FamilyKey, Occurrence, Radii, RoleSet,
        Salience, Search, SemanticRelation, Site, Subject, SubjectSet,
    },
    scale::ScaleContext,
    spatial::{edge_distance, intersects, mix, Boundary, Point},
    store::geometry_bounds,
    structure::{Corridor, Crust, Province, Structure},
};
use atlas_catalogue::Closed;
use atlas_map::{spatial::SpatialKernel, Bounds, Geometry, Id, Position};
use serde::{Deserialize, Serialize};
use std::{f64::consts::PI, sync::Arc};

/// Persisted domain payload for an impact crater or decomposed central peak / ring remnant.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImpactDomain {
    pub crater_form: CraterForm,
    pub shape: Shape,
    pub radius_m: f64,
    pub elongation: f64,
    pub height_m: f64,
    pub bearing_rad: f64,
    pub preservation: f64,
    pub fill: f64,
    pub complex: bool,
    pub marine: bool,
}

impl ImpactDomain {
    fn tract(bearing_rad: f64, marine: bool) -> Self {
        Self {
            crater_form: CraterForm::ErodedAstrobleme,
            shape: Shape::Crater,
            radius_m: 0.,
            elongation: 1.,
            height_m: 0.,
            bearing_rad,
            preservation: 0.5,
            fill: 0.4,
            complex: false,
            marine,
        }
    }

    fn from_form(f: &Form) -> Option<Self> {
        if f.kind != Shape::Crater {
            return None;
        }
        // Volcanic summit/pit craters belong to `FamilyKey::Volcanics`, not `Impacts`.
        if matches!(f.framework, Some(Framework::Edifice { .. })) {
            return None;
        }
        let radius_m = f.width.max(10.);
        let elongation = (f.length / radius_m).clamp(0.85, 1.5);
        let (crater_form, fill, complex, preservation) = match &f.framework {
            Some(Framework::Impact {
                crater_form,
                fill,
                complex,
                preservation,
                ..
            }) => (
                crater_form.unwrap_or(if *complex {
                    CraterForm::TerracedComplex
                } else {
                    CraterForm::FreshEjecta
                }),
                *fill,
                *complex,
                *preservation,
            ),
            _ => {
                let complex = radius_m > 4_500.;
                (
                    if complex {
                        CraterForm::TerracedComplex
                    } else {
                        CraterForm::FreshEjecta
                    },
                    0.25,
                    complex,
                    0.7,
                )
            }
        };
        Some(Self {
            crater_form,
            shape: Shape::Crater,
            radius_m,
            elongation,
            height_m: f.height,
            bearing_rad: f.bearing,
            preservation,
            fill,
            complex,
            marine: false,
        })
    }

    fn published_kind(&self) -> &'static str {
        self.shape.published_kind().unwrap_or("crater")
    }
}

/// Inputs for resolving impact craters across one map.
pub struct ImpactContext<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub structure: &'a Structure,
    pub coasts: Option<&'a CoastIndex>,
    pub boundary: Option<&'a Boundary>,
    pub parent: Option<&'a SubjectSet<ImpactDomain>>,
    pub scale: ScaleContext,
    pub seed: u64,
    pub controls: FormControls,
    pub has_parent: bool,
}

const IMPACT_TRACT: &str = "impact-tract";
const IMPACT_BASE_SHARE: f64 = 0.0078;
const IMPACT_CONCENTRATION: f64 = 0.62;
const IMPACT_CLUSTERING: f64 = 0.12;
const IMPACT_SPACING_SHARE: f64 = 0.16;
const MIN_IMPACT_SPACING_M: f64 = 1_400.;
const IMPACT_SEARCH_SHARE: f64 = 0.28;
const COMPLEX_TRANSITION_RADIUS_M: f64 = 2_400.;
const CONSTITUENT_SHARE: f64 = 0.24;
const SITE_CANDIDATES: usize = 7;

fn radius_of_ground(ground_km2: f64) -> f64 {
    (ground_km2.max(0.) * 1e6 / PI).sqrt().max(18.)
}

struct Impacts<'a> {
    kernel: &'a dyn SpatialKernel,
    structure: &'a Structure,
    coasts: Option<&'a CoastIndex>,
    boundary: Option<&'a Boundary>,
    tectonic_belts: LineIndex,
    scale: ScaleContext,
    seed: u64,
    prominence: f64,
    intensity: f64,
    has_parent: bool,
}

impl<'a> Impacts<'a> {
    fn new(ctx: &ImpactContext<'a>) -> Self {
        let usual = FormControls::default();
        let density_scale = ctx.controls.density / usual.density.max(1e-3);
        let rarity_scale = (0.20 + 1.55 * ctx.controls.rarity) / (0.20 + 1.55 * usual.rarity);
        let mut belt_segs = Vec::new();
        for b in &ctx.structure.belts {
            if !matches!(
                b.kind,
                crate::structure::BeltKind::VolcanicArc
                    | crate::structure::BeltKind::ContinentalRift
            ) {
                continue;
            }
            for w in b.axis.windows(2) {
                belt_segs.push((b.id, w[0], w[1]));
            }
        }
        for p in &ctx.structure.provinces {
            for e in &p.corridors.edges {
                if matches!(
                    e.attribute,
                    Corridor::Suture | Corridor::Margin | Corridor::Rift
                ) {
                    belt_segs.push((e.id, p.corridors.nodes[&e.from], p.corridors.nodes[&e.to]));
                }
            }
        }
        Self {
            kernel: ctx.kernel,
            structure: ctx.structure,
            coasts: ctx.coasts,
            boundary: ctx.boundary,
            tectonic_belts: LineIndex::new(belt_segs),
            scale: ctx.scale,
            seed: ctx.seed,
            prominence: (ctx.controls.prominence / usual.prominence).max(0.).sqrt(),
            intensity: (density_scale * rarity_scale).max(0.),
            has_parent: ctx.has_parent,
        }
    }

    /// Crustal survival factor and preservation range `[min_pres, max_pres]` for impact scars.
    /// Ancient stable shield cratons accumulate and retain astroblemes far longer than active
    /// volcanic or young oceanic crust.
    fn crust_survival(&self, p: &Province) -> (f64, [f64; 2]) {
        let deformed = p.corridors.edges.iter().any(|e| {
            matches!(
                e.attribute,
                Corridor::Suture | Corridor::Margin | Corridor::Rift
            )
        });
        let (mut survival, mut pres): (f64, [f64; 2]) = match p.crust {
            Crust::Shield => (1.55, [0.35, 0.96]),
            Crust::Sedimentary => (0.58, [0.40, 0.88]),
            Crust::Metamorphic => (0.44, [0.24, 0.72]),
            Crust::ShelfSediment => (0.22, [0.22, 0.65]),
            Crust::Volcanic => (0.12, [0.55, 0.95]),
            Crust::MarineSediment => (0.10, [0.18, 0.55]),
            _ => (0.06, [0.20, 0.60]),
        };
        if deformed {
            survival *= 0.52;
            pres[1] = (pres[1] * 0.82).max(pres[0] + 0.08);
        }
        (survival, pres)
    }

    fn open_ground(&self, p: Point, clear_m: f64, allow_marine: bool) -> Result<bool, String> {
        if let Some(edge) = self.boundary {
            if edge.inside_distance(p)? <= clear_m {
                return Ok(false);
            }
        } else if self.has_parent && edge_distance(self.scale.frame, p) <= clear_m {
            return Ok(false);
        }
        if let Some(coasts) = self.coasts {
            let d = coasts.distance(p)?;
            // Avoid straddling the immediate surf line unless the crater is large enough to drown as a bay,
            // and keep dry-province craters on dry land well clear of drowned embayments.
            if !allow_marine && d <= clear_m * 1.05 {
                return Ok(false);
            }
            if allow_marine && d.abs() <= clear_m * 0.35 {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn preservation_range_at(&self, p: Point) -> Result<([f64; 2], bool), String> {
        let pt = Geometry::Point {
            coordinates: Position::XY(p),
        };
        for prov in &self.structure.provinces {
            if !intersects(
                geometry_bounds(&prov.geometry),
                Bounds(p[0], p[1], p[0], p[1]),
            ) {
                continue;
            }
            if self.kernel.prepare_area(&prov.geometry)?.covers(&pt)? {
                let (_, pres) = self.crust_survival(prov);
                let marine = match self.coasts {
                    Some(c) => c.distance(p)? < 0.,
                    None => prov.crust.properties().marine,
                };
                return Ok((pres, marine));
            }
        }
        let marine = match self.coasts {
            Some(c) => c.distance(p)? < 0.,
            None => false,
        };
        Ok(([0.30, 0.85], marine))
    }

    fn known(&self, f: &Form) -> Option<Subject<ImpactDomain>> {
        let domain = ImpactDomain::from_form(f)?;
        let extent_m = 2. * domain.radius_m;
        let mut radii = Radii::of_extent(extent_m);
        if domain.complex {
            radii = radii.with_constituents(CONSTITUENT_SHARE * extent_m);
        }
        let geom = f.geometry();
        let roles = RoleSet::default()
            .with_locus(f.center, 0.)
            .with_body(Body::new(geom.clone(), domain.radius_m));
        Some(
            Subject::new(f.id, domain.published_kind(), geom, domain)
                .with_roles(roles)
                .with_radii(radii)
                .with_articulated(true)
                .with_authority(if f.pinned {
                    Authority::Pinned
                } else {
                    Authority::Generated
                })
                .with_salience(Salience::Landmark),
        )
    }
}

impl Family for Impacts<'_> {
    type Domain = ImpactDomain;
    type Ground = Arc<Form>;
    const KEY: FamilyKey = FamilyKey::Impacts;

    fn distributions(
        &self,
        scale: ScaleContext,
    ) -> Result<Vec<DistributionSpec<ImpactDomain>>, String> {
        if self.intensity <= 0. {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for p in &self.structure.provinces {
            if p.crust.properties().marine || !intersects(geometry_bounds(&p.geometry), scale.frame)
            {
                continue;
            }
            let (survival, _) = self.crust_survival(p);
            if survival <= 0.08 {
                continue;
            }
            let area_m2 = self.kernel.area(&p.geometry)?;
            if area_m2 <= 0. {
                continue;
            }
            let span_m = area_m2.sqrt();
            let spacing_m = (IMPACT_SPACING_SHARE * span_m).max(MIN_IMPACT_SPACING_M);
            let budget_km2 = IMPACT_BASE_SHARE * survival * self.intensity * (area_m2 / 1e6);
            if budget_km2 <= 0. {
                continue;
            }
            out.push(DistributionSpec {
                id: Id::v5(p.id, b"impact-tract"),
                kind: IMPACT_TRACT.into(),
                distribution: Distribution::new(p.geometry.clone(), budget_km2, spacing_m)
                    .with_uncertainty(IMPACT_SEARCH_SHARE * span_m)
                    .with_character(IMPACT_CONCENTRATION, IMPACT_CLUSTERING),
                anchor: CarrierAnchor::Free,
                domain: ImpactDomain::tract(p.bearing, p.crust.properties().marine),
            });
        }
        Ok(out)
    }

    fn radii(&self, _: &Subject<ImpactDomain>, magnitude: f64) -> Radii {
        let r = radius_of_ground(magnitude);
        Radii::of_extent(2. * r)
    }

    fn sites(&self, search: &Search<'_, ImpactDomain>) -> Result<Vec<Site>, String> {
        let (at, within_m) = (search.at, search.within_m);
        let allow_marine = search
            .established
            .or(search.distribution)
            .is_some_and(|s| s.domain.marine);
        let clear_m = (self.scale.detail_m * 2.0).max(16.);
        let scatter = Chance::for_seed(self.seed, "impact.sites")
            .about(&at[0].to_bits().to_le_bytes())
            .about(&at[1].to_bits().to_le_bytes());
        let spread = within_m.min(self.scale.span_m * 0.35);
        let mut sites = Vec::new();
        for k in 0..SITE_CANDIDATES {
            let draw = scatter.nth(k as i32);
            let pt = if k == 0 {
                at
            } else {
                let a = draw.angle([0., 0.]);
                let r = spread * draw.unit([1., 0.]).sqrt();
                [at[0] + r * a.cos(), at[1] + r * a.sin()]
            };
            if self.open_ground(pt, clear_m, allow_marine)? {
                let belt_reach = (self.scale.span_m * 0.08).max(18_000.);
                let belt_clear = self.tectonic_belts.nearest(pt).map_or(1.0, |(_, d)| {
                    crate::spatial::smooth((d / belt_reach).clamp(0.0, 1.0))
                });
                sites.push(Site {
                    point: pt,
                    anchor: CarrierAnchor::Free,
                    weight: 0.14 + 0.86 * belt_clear,
                    bearing_rad: draw.angle([2., 0.]),
                });
            }
        }
        Ok(sites)
    }

    fn localize(
        &self,
        id: Id,
        distribution: &Subject<ImpactDomain>,
        magnitude: f64,
        site: &Site,
    ) -> Result<Occurrence<ImpactDomain>, String> {
        let roll = Chance::for_seed(self.seed, "impact.localize").about(&id.to_bytes());
        let (pres_range, marine_here) = self
            .preservation_range_at(site.point)
            .unwrap_or(([0.30, 0.88], distribution.domain.marine));
        let marine = marine_here || distribution.domain.marine;
        let preservation = roll.between([0., 0.], pres_range);
        let radius_m = radius_of_ground(magnitude);
        let diameter_m = 2. * radius_m;
        let ground = CraterGround {
            diameter_m,
            preservation,
            marine,
        };
        let facts = draw_weighed(&CRATER_FORMS, self.seed, "impact.crater.form", id, &ground)
            .unwrap_or(CraterForm::FreshEjecta.item());
        let crater_form = facts.entry.key;
        let complex = matches!(
            crater_form,
            CraterForm::TerracedComplex | CraterForm::PeakRingBasin | CraterForm::ErodedAstrobleme
        ) && radius_m >= COMPLEX_TRANSITION_RADIUS_M;
        let elongation = match crater_form {
            CraterForm::FreshEjecta => roll.between([1., 0.], [1.0, 1.12]),
            CraterForm::TerracedComplex | CraterForm::PeakRingBasin => {
                roll.between([1., 0.], [1.0, 1.16])
            }
            CraterForm::ErodedAstrobleme => roll.between([1., 0.], [1.04, 1.26]),
        };
        let fill = if marine {
            roll.between([2., 0.], [0.48, 0.85])
        } else {
            mix(0.68, 0.08, preservation) * roll.between([2., 1.], [0.75, 1.18])
        }
        .clamp(0.05, 0.88);
        let relief_scale = match crater_form {
            CraterForm::FreshEjecta => 1.05,
            CraterForm::TerracedComplex => 0.92,
            CraterForm::PeakRingBasin => 0.86,
            CraterForm::ErodedAstrobleme => 0.56,
        };
        // Gravity rebound flattens large complex craters relative to simple bowls (`h ∝ R^0.38`).
        let rebound_relief = 18.5 * radius_m.max(20.).powf(0.38) * self.prominence;
        let height_m = rebound_relief * relief_scale * (0.55 + 0.55 * preservation);
        let mut radii = Radii::of_extent(diameter_m);
        if complex {
            radii = radii.with_constituents(CONSTITUENT_SHARE * diameter_m);
        }
        let domain = ImpactDomain {
            crater_form,
            shape: Shape::Crater,
            radius_m,
            elongation,
            height_m,
            bearing_rad: site.bearing_rad,
            preservation,
            fill,
            complex,
            marine,
        };
        Ok(Occurrence {
            kind: domain.published_kind().into(),
            at: site.point,
            geometry: Geometry::Point {
                coordinates: Position::XY(site.point),
            },
            anchor: CarrierAnchor::Free,
            stretch: None,
            radii,
            salience: if radius_m >= 320. {
                Salience::Landmark
            } else {
                Salience::Subordinate
            },
            domain,
        })
    }

    fn settle(&self, subject: &mut Subject<ImpactDomain>, site: &Site) -> Result<(), String> {
        subject.domain.bearing_rad = site.bearing_rad;
        subject.geometry = Geometry::Point {
            coordinates: Position::XY(site.point),
        };
        Ok(())
    }

    fn articulate(
        &self,
        subject: &mut Subject<ImpactDomain>,
    ) -> Result<Articulation<Arc<Form>>, String> {
        let d = &subject.domain;
        let center = subject.locus_point();
        let clear_m = (d.radius_m * 1.15).min(self.scale.span_m * 0.14);
        if !self.open_ground(center, clear_m, d.marine)? {
            return Ok(Articulation::default());
        }
        let finest_m = self.scale.detail_m.max(d.radius_m / 48.).max(4.);
        // Constituent central peak outcrops or residual ring hills emitted by `decompose`.
        if d.shape != Shape::Crater {
            let ring = oval(
                center,
                (d.radius_m * d.elongation, d.radius_m),
                d.bearing_rad,
                (finest_m * 0.5).max(4.),
            );
            let coarsest_m = d.radius_m * 0.85;
            let character = super::mountain_form::MountainForm::WornMassif
                .item()
                .character(1.);
            let outline = shape_closed_ring(
                &ring,
                &character,
                self.seed,
                subject.place_id,
                d.bearing_rad,
                (finest_m, coarsest_m),
                "impact.part",
            );
            subject.geometry = outline.clone();
            let body = Some(Body::new(outline, d.radius_m));
            // `synthesize_impact_patch` on the host `Framework::Impact` already sculpts the 3D
            // central peak, peak-ring massifs, and astrobleme ring hills with annular moat
            // clearance; avoid stacking a second broad `Orogen` dome across the crater floor.
            return Ok(Articulation {
                body,
                ground: Vec::new(),
            });
        }

        let ring = oval(
            center,
            (d.radius_m * d.elongation, d.radius_m),
            d.bearing_rad,
            (finest_m * 0.5).max(4.),
        );
        let coarsest_m = if matches!(
            d.crater_form,
            CraterForm::TerracedComplex | CraterForm::PeakRingBasin
        ) {
            (d.radius_m * 0.46).max(finest_m * 2.)
        } else {
            d.radius_m
        };
        let character = d.crater_form.item().character(1.);
        let outline = shape_closed_ring(
            &ring,
            &character,
            self.seed,
            subject.place_id,
            d.bearing_rad,
            (finest_m, coarsest_m),
            "impact.crater",
        );
        let bounds = self.kernel.bounds(&outline)?;
        subject.geometry = outline.clone();
        let body = Some(Body::new(outline.clone(), d.radius_m));
        let form = Form {
            framework: Some(Framework::Impact {
                outline: Some(outline),
                bounds: Some(bounds),
                crater_form: Some(d.crater_form),
                coarsest_m,
                fill: d.fill,
                complex: d.complex,
                preservation: d.preservation,
            }),
            id: subject.place_id,
            kind: Shape::Crater,
            center,
            bearing: d.bearing_rad,
            length: d.radius_m * d.elongation,
            width: d.radius_m,
            asymmetry: 0.16,
            height: d.height_m,
            ridges: Graph::default(),
            pinned: subject.authority.locks_position(),
        };
        Ok(Articulation {
            body,
            ground: vec![Arc::new(form)],
        })
    }

    fn decompose(
        &self,
        whole: &Subject<ImpactDomain>,
    ) -> Result<Vec<Occurrence<ImpactDomain>>, String> {
        let already_part = whole
            .relations
            .iter()
            .any(|rel| matches!(rel, SemanticRelation::PartOf { .. }));
        if !whole.domain.complex || already_part || whole.domain.shape != Shape::Crater {
            return Ok(Vec::new());
        }
        let d = &whole.domain;
        let center = whole.locus_point();
        let roll =
            Chance::for_seed(self.seed, "impact.decompose").about(&whole.place_id.to_bytes());
        let mut parts = Vec::new();
        match d.crater_form {
            CraterForm::TerracedComplex => {
                // Rebound central peak uplift inside a large terraced complex crater.
                let off_share = roll.between([0., 0.], [0.02, 0.11]);
                let az = roll.angle([0., 1.]);
                let at = [
                    center[0] + d.radius_m * off_share * az.cos(),
                    center[1] + d.radius_m * off_share * az.sin(),
                ];
                let peak_r = d.radius_m * roll.between([1., 0.], [0.16, 0.24]);
                let peak_h = d.height_m * roll.between([1., 1.], [0.42, 0.68]);
                let dom = ImpactDomain {
                    crater_form: d.crater_form,
                    shape: Shape::Outcrop,
                    radius_m: peak_r,
                    elongation: roll.between([2., 0.], [1.05, 1.35]),
                    height_m: peak_h,
                    bearing_rad: d.bearing_rad + roll.signed([2., 1.]) * 0.5,
                    preservation: d.preservation,
                    fill: 0.,
                    complex: false,
                    marine: d.marine,
                };
                parts.push(Occurrence {
                    kind: dom.published_kind().into(),
                    at,
                    geometry: Geometry::Point {
                        coordinates: Position::XY(at),
                    },
                    anchor: CarrierAnchor::OnBody {
                        host_id: whole.place_id,
                        zone: BodyZone::Interior,
                        azimuth_rad: az,
                        radial_share: off_share,
                    },
                    stretch: None,
                    radii: Radii::of_extent(2. * peak_r),
                    salience: Salience::Subordinate,
                    domain: dom,
                });
            }
            CraterForm::PeakRingBasin => {
                // Broken unequal inner peak-ring massifs at ~0.46 * R inside a peak-ring basin.
                let count = 2 + roll.one_of([0., 0.], 3);
                let base_az = roll.angle([0., 1.]);
                for i in 0..count {
                    let ir = roll.nth(20 + i as i32);
                    let az = base_az
                        + (i as f64 / count as f64) * PI * 1.75
                        + ir.signed([0., 0.]) * 0.28;
                    let radial_share = ir.between([1., 0.], [0.40, 0.52]);
                    let at = [
                        center[0] + d.radius_m * radial_share * az.cos(),
                        center[1] + d.radius_m * radial_share * az.sin(),
                    ];
                    if !self.open_ground(at, d.radius_m * 0.14, d.marine)? {
                        continue;
                    }
                    let ring_r = d.radius_m * ir.between([2., 0.], [0.12, 0.20]);
                    let ring_h = d.height_m * ir.between([2., 1.], [0.38, 0.64]);
                    let dom = ImpactDomain {
                        crater_form: d.crater_form,
                        shape: Shape::Outcrop,
                        radius_m: ring_r,
                        elongation: ir.between([3., 0.], [1.4, 2.2]),
                        height_m: ring_h,
                        bearing_rad: az + PI * 0.5,
                        preservation: d.preservation,
                        fill: 0.,
                        complex: false,
                        marine: d.marine,
                    };
                    parts.push(Occurrence {
                        kind: dom.published_kind().into(),
                        at,
                        geometry: Geometry::Point {
                            coordinates: Position::XY(at),
                        },
                        anchor: CarrierAnchor::OnBody {
                            host_id: whole.place_id,
                            zone: BodyZone::Interior,
                            azimuth_rad: az,
                            radial_share,
                        },
                        stretch: None,
                        radii: Radii::of_extent(2. * ring_r),
                        salience: Salience::Subordinate,
                        domain: dom,
                    });
                }
            }
            CraterForm::ErodedAstrobleme => {
                // Discontinuous surviving arc hills along an ancient astrobleme ring.
                let count = 2 + roll.one_of([0., 0.], 2);
                let base_az = roll.angle([0., 1.]);
                for i in 0..count {
                    let ir = roll.nth(10 + i as i32);
                    let az = base_az
                        + (i as f64 / count as f64) * PI * 1.45
                        + ir.signed([0., 0.]) * 0.25;
                    let radial_share = ir.between([1., 0.], [0.68, 0.88]);
                    let at = [
                        center[0] + d.radius_m * radial_share * az.cos(),
                        center[1] + d.radius_m * radial_share * az.sin(),
                    ];
                    if !self.open_ground(at, d.radius_m * 0.18, d.marine)? {
                        continue;
                    }
                    let hill_r = d.radius_m * ir.between([2., 0.], [0.14, 0.22]);
                    let hill_h = d.height_m * ir.between([2., 1.], [0.45, 0.78]);
                    let dom = ImpactDomain {
                        crater_form: d.crater_form,
                        shape: Shape::Hill,
                        radius_m: hill_r,
                        elongation: ir.between([3., 0.], [1.5, 2.3]),
                        height_m: hill_h,
                        bearing_rad: az + PI * 0.5,
                        preservation: d.preservation,
                        fill: 0.,
                        complex: false,
                        marine: d.marine,
                    };
                    parts.push(Occurrence {
                        kind: dom.published_kind().into(),
                        at,
                        geometry: Geometry::Point {
                            coordinates: Position::XY(at),
                        },
                        anchor: CarrierAnchor::OnBody {
                            host_id: whole.place_id,
                            zone: BodyZone::Rim,
                            azimuth_rad: az,
                            radial_share,
                        },
                        stretch: None,
                        radii: Radii::of_extent(2. * hill_r),
                        salience: Salience::Subordinate,
                        domain: dom,
                    });
                }
            }
            CraterForm::FreshEjecta => {}
        }
        Ok(parts)
    }

    fn effects(&self, _: &Subject<ImpactDomain>) -> Result<Vec<Effect>, String> {
        Ok(Vec::new())
    }

    fn effect_footprint(
        &self,
        _: &Subject<ImpactDomain>,
        _: &Effect,
    ) -> Result<Option<Geometry>, String> {
        Ok(None)
    }

    fn accounted_budget(&self, subject: &Subject<ImpactDomain>) -> f64 {
        if subject
            .relations
            .iter()
            .any(|r| matches!(r, SemanticRelation::PartOf { .. }))
        {
            return 0.;
        }
        let d = &subject.domain;
        PI * d.radius_m * d.radius_m * d.elongation.max(1.) / 1e6
    }
}

impl Landforms {
    pub fn impact_subject(&self, id: Id) -> Option<Subject<ImpactDomain>> {
        self.impacts.get(id).ok().flatten()
    }

    pub fn impact_subjects(&self) -> Vec<Subject<ImpactDomain>> {
        self.impacts.all().unwrap_or_default()
    }

    pub fn resolve_impacts(&mut self, ctx: ImpactContext<'_>) -> Result<(), String> {
        if ctx.controls.density <= 0. {
            self.impacts = SubjectSet::default();
            return Ok(());
        }
        let family = Impacts::new(&ctx);
        let mut known = Vec::new();
        for f in &self.forms {
            let held = match ctx.parent {
                Some(set) => set.get(f.id)?.is_some(),
                None => false,
            };
            if !held {
                known.extend(family.known(f));
            }
        }
        let resolved = resolve(&family, ctx.kernel, ctx.scale, ctx.parent, known)?;
        self.forms.extend(resolved.ground);
        self.impacts = resolved.set;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_spatial::geometry::NativeGeos;

    fn map_of(frame: Bounds, finest_m: f64) -> ScaleContext {
        ScaleContext::from_lengths(frame, finest_m, 1, false, true)
    }

    fn province_structure(frame: Bounds, crust: Crust) -> Structure {
        Structure {
            provinces: vec![Arc::new(Province {
                pinned: false,
                id: Id::from_name("impact-prov"),
                parent: Id::NIL,
                geometry: atlas_map::regions::rectangle(frame),
                center: [0.5 * (frame.0 + frame.2), 0.5 * (frame.1 + frame.3)],
                crust,
                bearing: 0.,
                length: frame.2 - frame.0,
                corridors: Graph::default(),
            })],
            belts: vec![],
        }
    }

    #[test]
    fn shield_cratons_preserve_more_impacts_than_volcanic_crust_and_shape_crater_footprints() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 280_000., 280_000.);
        let scale = map_of(frame, 800.);
        let controls = FormControls {
            rarity: 0.85,
            density: 1.0,
            ..FormControls::default()
        };

        let mut shield = Landforms::default();
        shield
            .resolve_impacts(ImpactContext {
                kernel: &k,
                structure: &province_structure(frame, Crust::Shield),
                coasts: None,
                boundary: None,
                parent: None,
                scale,
                seed: 41,
                controls,
                has_parent: false,
            })
            .unwrap();
        let mut volcanic = Landforms::default();
        volcanic
            .resolve_impacts(ImpactContext {
                kernel: &k,
                structure: &province_structure(frame, Crust::Volcanic),
                coasts: None,
                boundary: None,
                parent: None,
                scale,
                seed: 41,
                controls,
                has_parent: false,
            })
            .unwrap();

        let shield_craters: Vec<_> = shield
            .impact_subjects()
            .into_iter()
            .filter(|s| !s.is_distribution())
            .collect();
        let volcanic_craters: Vec<_> = volcanic
            .impact_subjects()
            .into_iter()
            .filter(|s| !s.is_distribution())
            .collect();
        assert!(
            shield_craters.len() > volcanic_craters.len(),
            "shield craters {} must exceed resurfaced volcanic craters {}",
            shield_craters.len(),
            volcanic_craters.len()
        );
        assert!(
            shield
                .forms
                .iter()
                .filter(|f| f.kind == Shape::Crater)
                .all(|f| matches!(
                    f.framework,
                    Some(Framework::Impact {
                        outline: Some(_),
                        crater_form: Some(_),
                        ..
                    })
                )),
            "every articulated impact crater carries a shaped CRATER_FORMS polygon outline"
        );
    }
}
