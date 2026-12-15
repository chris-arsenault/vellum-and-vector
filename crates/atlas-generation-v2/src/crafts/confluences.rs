//! Inter-craft volatile fronts and anomalies: the `CraftMeetings` [`Family`] of
//! [`crate::resolution`].
//!
//! Where two crafts collide (or where an off-map craft's [`EffectMedium::CraftAura`] crosses into
//! another craft's territory), coarse maps mark the bounded anomaly front (`wild-zone`,
//! `sealed-door`, `steam-fractures`, `rot-halo`), while finer maps localize discrete fracture
//! vents, blast pockets, and spatial tears, carve physical fracture earthworks **once**, and
//! radiate [`EffectMedium::CraftAura`] through `Presences`.
use super::{Ground, Landscape, LandscapeKind, Meeting, Reaction, Tear};
use crate::{
    chance::Chance,
    forming::{corridor, halo, Edge},
    resolution::{
        draw_weighed, resolve, Articulation, Authority, Body, BodyZone, CarrierAnchor,
        Distribution, DistributionSpec, EarthworkPiece, Effect, EffectMedium, Family, FamilyKey,
        Occurrence, Radii, RoleSet, Salience, Search, SemanticRelation, Site, Subject, SubjectSet,
    },
    scale::ScaleContext,
    spatial::{intersects, xy, Point},
    stage::ProcessFeature,
    store::geometry_bounds,
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_map::{spatial::SpatialKernel, Geometry, Id, Position};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::f64::consts::PI;

// ---------------------------------------------------------------------------
// 1. Catalogue of Inter-Craft Confluence Forms (`CRAFT_MEETING_FORMS`)
// ---------------------------------------------------------------------------

/// Bounded published form of an inter-craft collision front or anomaly.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum CraftMeetingForm {
    WildZone,
    SealedDoor,
    SteamFractures,
    RotHalo,
}

/// Catalogue properties for one [`CraftMeetingForm`] in [`CRAFT_MEETING_FORMS`].
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CraftMeetingFormFacts {
    #[serde(flatten)]
    pub entry: Entry<CraftMeetingForm>,
    pub published_kind: &'static str,
    pub rule: &'static str,
    pub landmark: bool,
    pub decomposes: bool,
    pub elongation: f64,
    pub fracture_cut_share: f64,
}

impl CraftMeetingForm {
    pub const ALL: [Self; 4] = [
        Self::WildZone,
        Self::SealedDoor,
        Self::SteamFractures,
        Self::RotHalo,
    ];
}

impl CatalogueKey for CraftMeetingForm {
    type Item = CraftMeetingFormFacts;
    fn catalogue() -> &'static Catalogue<CraftMeetingFormFacts> {
        &CRAFT_MEETING_FORMS
    }
}
impl Closed for CraftMeetingForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for CraftMeetingFormFacts {
    type Key = CraftMeetingForm;
    fn entry(&self) -> &Entry<CraftMeetingForm> {
        &self.entry
    }
}

/// Physical and craft-pair conditions weighed when drawing a [`CraftMeetingForm`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConfluenceSetting {
    /// Thermal-quench intensity (Fire meeting Aurora, Pressure, or wet ground) in `[0, 1]`.
    pub thermal_quench: f64,
    /// Ecological blight/desiccation intensity (Greenwood meeting Salt, Fire, or Aurora) in `[0, 1]`.
    pub biotic_decay: f64,
    /// Spatial-veil tear strain in `[0, 1]`.
    pub veil_strain: f64,
    /// Hallowed ward containment over a Veil tear in `[0, 1]`.
    pub ward_seal: f64,
}

impl Inputs for ConfluenceSetting {
    fn typical() -> Self {
        Self {
            thermal_quench: 0.65,
            biotic_decay: 0.25,
            veil_strain: 0.30,
            ward_seal: 0.0,
        }
    }
}

impl Weighed<ConfluenceSetting> for CraftMeetingFormFacts {
    fn weight(&self, at: &ConfluenceSetting) -> f64 {
        match self.entry.key {
            CraftMeetingForm::SealedDoor => {
                if at.ward_seal < 0.35 {
                    0.0
                } else {
                    at.ward_seal * (0.6 + at.veil_strain) * 3.5
                }
            }
            CraftMeetingForm::SteamFractures => at.thermal_quench * 3.0,
            CraftMeetingForm::RotHalo => at.biotic_decay * 2.8,
            CraftMeetingForm::WildZone => (0.12 + at.veil_strain * 2.9).max(0.05),
        }
    }
}

pub static CRAFT_MEETING_FORMS: Catalogue<CraftMeetingFormFacts> = Catalogue {
    id: "craftMeetingForms",
    name: "Craft meeting and anomaly forms",
    about: "Volatile inter-craft fronts: wild spatial zones, sealed doors, steam-quench fractures, and biotic rot halos.",
    items: &[
        CraftMeetingFormFacts {
            entry: Entry::new(CraftMeetingForm::WildZone, "Wild zone").about(
                "Volatile ground where competing magical fields warp distance and footing.",
            ),
            published_kind: "wild-zone",
            rule: "wild",
            landmark: true,
            decomposes: true,
            elongation: 1.55,
            fracture_cut_share: 0.02,
        },
        CraftMeetingFormFacts {
            entry: Entry::new(CraftMeetingForm::SealedDoor, "Sealed door").about(
                "A Veil threshold bound shut inside a Hallowed ward perimeter.",
            ),
            published_kind: "sealed-door",
            rule: "door",
            landmark: false,
            decomposes: false,
            elongation: 1.15,
            fracture_cut_share: 0.0,
        },
        CraftMeetingFormFacts {
            entry: Entry::new(CraftMeetingForm::SteamFractures, "Steam fractures").about(
                "Shattered rock trenches and boiling vents where Fire collides with ice or sea pressure.",
            ),
            published_kind: "steam-fractures",
            rule: "steam",
            landmark: false,
            decomposes: true,
            elongation: 7.2,
            fracture_cut_share: 0.10,
        },
        CraftMeetingFormFacts {
            entry: Entry::new(CraftMeetingForm::RotHalo, "Rot halo").about(
                "Blighted or salt-pickled ground where living Greenwood sap meets Fire, Salt, or Aurora.",
            ),
            published_kind: "rot-halo",
            rule: "rot",
            landmark: false,
            decomposes: true,
            elongation: 1.75,
            fracture_cut_share: 0.0,
        },
    ],
};

// ---------------------------------------------------------------------------
// 2. Domain Payload & Family Implementation (`CraftMeetings`)
// ---------------------------------------------------------------------------

const MEETING_FRONT_KIND: &str = "craft-meeting-front";
const MEETING_GROUND_SHARE: f64 = 0.015;
const MEETING_SPACING_SHARE: f64 = 0.13;
const MIN_MEETING_SPACING_M: f64 = 65.;
const MEETING_CONSTITUENT_SHARE: f64 = 0.10;
const SITE_CANDIDATES: usize = 6;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CraftMeetingDomain {
    pub form: CraftMeetingForm,
    pub first: Id,
    pub second: Id,
    pub half_length_m: f64,
    pub half_width_m: f64,
    pub bearing_rad: f64,
    pub strength: f64,
    pub setting: ConfluenceSetting,
    #[serde(default = "default_true")]
    pub in_frame: bool,
}

fn default_true() -> bool {
    true
}

impl CraftMeetingDomain {
    fn ground_km2(&self) -> f64 {
        PI * self.half_length_m * self.half_width_m / 1e6
    }
}

pub struct CraftMeetingGround {
    pub place_id: Id,
    pub earthworks: Vec<EarthworkPiece>,
}

pub(super) struct CraftMeetingContext<'a> {
    pub ground: &'a Ground<'a>,
    pub scale: ScaleContext,
    pub seed: u64,
    pub meetings: &'a [Meeting],
    pub wild_zones: &'a [Landscape],
    pub parent: Option<&'a SubjectSet<CraftMeetingDomain>>,
}

fn form_and_setting_of_reaction(
    reaction: Reaction,
) -> Option<(CraftMeetingForm, ConfluenceSetting)> {
    use Reaction::*;
    match reaction {
        Warded | WardEdge => None,
        SealedDoor => Some((
            CraftMeetingForm::SealedDoor,
            ConfluenceSetting {
                thermal_quench: 0.0,
                biotic_decay: 0.0,
                veil_strain: 0.75,
                ward_seal: 0.95,
            },
        )),
        CrackedRim | SteamShore | ScaldedSpring | BreachedCoast => Some((
            CraftMeetingForm::SteamFractures,
            ConfluenceSetting {
                thermal_quench: 0.90,
                biotic_decay: 0.05,
                veil_strain: 0.20,
                ward_seal: 0.0,
            },
        )),
        RotHalo | BurntClean | FrozenForest | PreservedDead | SaltedSpring | FogSabkha
        | DyingTrees => Some((
            CraftMeetingForm::RotHalo,
            ConfluenceSetting {
                thermal_quench: 0.10,
                biotic_decay: 0.90,
                veil_strain: 0.15,
                ward_seal: 0.0,
            },
        )),
    }
}

fn meeting_axes(ground_km2: f64, elongation: f64) -> (f64, f64) {
    let e = elongation.max(1.);
    let hw = (ground_km2.max(0.) * 1e6 / (PI * e)).sqrt().max(6.);
    (hw * e, hw)
}

fn oval_reach(dir: Point, strike_rad: f64, along_m: f64, across_m: f64) -> f64 {
    let (sin, cos) = strike_rad.sin_cos();
    let (on, off) = (dir[0] * cos + dir[1] * sin, dir[1] * cos - dir[0] * sin);
    along_m * across_m / (across_m * on).hypot(along_m * off).max(f64::MIN_POSITIVE)
}

struct CraftMeetings<'a> {
    ground: &'a Ground<'a>,
    scale: ScaleContext,
    seed: u64,
    meetings: &'a [Meeting],
    wild_zones: &'a [Landscape],
}

impl<'a> CraftMeetings<'a> {
    fn kernel(&self) -> &'a dyn SpatialKernel {
        self.ground.k()
    }

    fn point_geom(p: Point) -> Geometry {
        Geometry::Point {
            coordinates: Position::XY(p),
        }
    }

    fn trace_geom(pts: &[Point]) -> Geometry {
        Geometry::LineString {
            coordinates: pts.iter().copied().map(Position::XY).collect(),
        }
    }

    fn build_occurrence(
        &self,
        form: CraftMeetingForm,
        (first, second): (Id, Id),
        (at, anchor): (Point, CarrierAnchor),
        (half_len_m, half_wid_m, bearing_rad): (f64, f64, f64),
        (strength, setting): (f64, ConfluenceSetting),
    ) -> Occurrence<CraftMeetingDomain> {
        let facts = form.item();
        let extent_m = 2. * half_wid_m;
        let localize_m = (2. * half_len_m).max(extent_m);
        let mut radii = Radii::of_extent(extent_m).with_localize(localize_m);
        if facts.decomposes {
            radii = radii.with_constituents((MEETING_CONSTITUENT_SHARE * extent_m).max(24.));
        }
        Occurrence {
            kind: facts.published_kind.into(),
            at,
            geometry: Self::point_geom(at),
            anchor,
            stretch: None,
            radii,
            salience: if facts.landmark {
                Salience::Landmark
            } else {
                Salience::Subordinate
            },
            domain: CraftMeetingDomain {
                form,
                first,
                second,
                half_length_m: half_len_m,
                half_width_m: half_wid_m,
                bearing_rad,
                strength: strength.clamp(0.18, 1.0),
                setting,
                in_frame: true,
            },
        }
    }

    fn known_from_geometry(
        &self,
        id: Id,
        form: CraftMeetingForm,
        (first, second): (Id, Id),
        geometry: &Geometry,
        (strength, setting): (f64, ConfluenceSetting),
    ) -> Result<Subject<CraftMeetingDomain>, String> {
        let facts = form.item();
        let b = self.kernel().bounds(geometry)?;
        let span_m = (b.2 - b.0).hypot(b.3 - b.1).max(20.);
        let area_m2 = self.kernel().area(geometry).unwrap_or(0.);
        let hw = if area_m2 > 0. {
            (area_m2 / PI).sqrt().max(10.)
        } else {
            (0.25 * span_m).max(10.)
        };
        let hl = (0.5 * span_m).max(hw);
        let center = xy(self.kernel().interior_position(geometry)?);
        let extent_m = 2. * hw;
        let mut radii = Radii::of_extent(extent_m).with_localize(2. * hl);
        if facts.decomposes {
            radii = radii.with_constituents((MEETING_CONSTITUENT_SHARE * extent_m).max(24.));
        }
        let articulated = matches!(
            geometry,
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
        );
        let mut roles = RoleSet::default().with_locus(center, 0.);
        if articulated {
            roles = roles.with_body(Body::new(geometry.clone(), hw));
        }
        Ok(Subject::new(
            id,
            facts.published_kind,
            geometry.clone(),
            CraftMeetingDomain {
                form,
                first,
                second,
                half_length_m: hl,
                half_width_m: hw,
                bearing_rad: 0.,
                strength: strength.clamp(0.18, 1.0),
                setting,
                in_frame: true,
            },
        )
        .with_roles(roles)
        .with_radii(radii)
        .with_articulated(articulated)
        .with_authority(Authority::Generated)
        .with_salience(if facts.landmark {
            Salience::Landmark
        } else {
            Salience::Subordinate
        }))
    }
}

impl Family for CraftMeetings<'_> {
    type Domain = CraftMeetingDomain;
    type Ground = CraftMeetingGround;
    const KEY: FamilyKey = FamilyKey::CraftMeetings;

    fn distributions(
        &self,
        scale: ScaleContext,
    ) -> Result<Vec<DistributionSpec<CraftMeetingDomain>>, String> {
        let mut out = Vec::new();
        for m in self.meetings {
            let Some((form, setting)) = form_and_setting_of_reaction(m.reaction) else {
                continue;
            };
            if !intersects(geometry_bounds(&m.geometry), scale.frame) {
                continue;
            }
            let Some(poly) = atlas_map::regions::polygon(m.geometry.clone()) else {
                continue;
            };
            let area_m2 = self.kernel().area(&poly)?;
            if area_m2 <= 0. {
                continue;
            }
            let span_m = area_m2.sqrt();
            let spacing_m = (MEETING_SPACING_SHARE * span_m).max(MIN_MEETING_SPACING_M);
            let budget_km2 = MEETING_GROUND_SHARE * m.strength.clamp(0.2, 1.2) * (area_m2 / 1e6);
            if budget_km2 <= 0. {
                continue;
            }
            out.push(DistributionSpec {
                id: Id::v5(m.id, b"meeting-front"),
                kind: MEETING_FRONT_KIND.into(),
                distribution: Distribution::new(poly, budget_km2, spacing_m)
                    .with_uncertainty((0.20 * span_m).max(scale.spacing_m * 1.2))
                    .with_character(0.74, 0.34),
                anchor: CarrierAnchor::Free,
                domain: CraftMeetingDomain {
                    form,
                    first: m.first,
                    second: m.second,
                    half_length_m: 0.,
                    half_width_m: 0.,
                    bearing_rad: 0.,
                    strength: m.strength,
                    setting,
                    in_frame: true,
                },
            });
        }
        for wz in self.wild_zones {
            if wz.kind != LandscapeKind::WildZone
                || !intersects(geometry_bounds(&wz.geometry), scale.frame)
            {
                continue;
            }
            let Some(poly) = atlas_map::regions::polygon(wz.geometry.clone()) else {
                continue;
            };
            let area_m2 = self.kernel().area(&poly)?;
            if area_m2 <= 0. {
                continue;
            }
            let span_m = area_m2.sqrt();
            let spacing_m = (MEETING_SPACING_SHARE * span_m).max(MIN_MEETING_SPACING_M);
            let budget_km2 = MEETING_GROUND_SHARE * wz.strength.clamp(0.2, 1.2) * (area_m2 / 1e6);
            out.push(DistributionSpec {
                id: Id::v5(wz.id, b"wild-zone-front"),
                kind: MEETING_FRONT_KIND.into(),
                distribution: Distribution::new(poly, budget_km2, spacing_m)
                    .with_uncertainty((0.20 * span_m).max(scale.spacing_m * 1.2))
                    .with_character(0.74, 0.34),
                anchor: CarrierAnchor::Free,
                domain: CraftMeetingDomain {
                    form: CraftMeetingForm::WildZone,
                    first: wz.source,
                    second: wz.carrier,
                    half_length_m: 0.,
                    half_width_m: 0.,
                    bearing_rad: 0.,
                    strength: wz.strength,
                    setting: ConfluenceSetting {
                        thermal_quench: 0.05,
                        biotic_decay: 0.05,
                        veil_strain: 0.92,
                        ward_seal: 0.0,
                    },
                    in_frame: true,
                },
            });
        }
        Ok(out)
    }

    fn radii(&self, _: &Subject<CraftMeetingDomain>, magnitude: f64) -> Radii {
        let (hl, hw) = meeting_axes(magnitude, 1.9);
        Radii::of_extent(2. * hw).with_localize(2. * hl)
    }

    fn sites(&self, search: &Search<'_, CraftMeetingDomain>) -> Result<Vec<Site>, String> {
        let (at, within_m) = (search.at, search.within_m);
        let scatter = Chance::for_seed(self.seed, "craft.meetings.sites")
            .about(&at[0].to_bits().to_le_bytes())
            .about(&at[1].to_bits().to_le_bytes());
        let spread = within_m.min(self.scale.span_m * 0.35);
        let mut out = Vec::new();
        for k in 0..SITE_CANDIDATES {
            let draw = scatter.nth(k as i32);
            let a = draw.angle([0., 0.]);
            let r = spread * draw.unit([1., 0.]).sqrt();
            let pt = [at[0] + r * a.cos(), at[1] + r * a.sin()];
            if !self.ground.d.holds(pt) || !self.ground.on_land(pt)? {
                continue;
            }
            let aura = self
                .ground
                .d
                .presences
                .strongest(self.kernel(), EffectMedium::CraftAura, pt)?
                .map_or(0., |(_, s)| s);
            let bearing = self.ground.downhill(pt)?.map_or(a, |d| d[1].atan2(d[0]));
            out.push(Site {
                point: pt,
                anchor: CarrierAnchor::Free,
                weight: 1.0 + 1.5 * aura,
                bearing_rad: bearing,
            });
        }
        Ok(out)
    }

    fn localize(
        &self,
        id: Id,
        distribution: &Subject<CraftMeetingDomain>,
        magnitude: f64,
        site: &Site,
    ) -> Result<Occurrence<CraftMeetingDomain>, String> {
        let d = &distribution.domain;
        let form = draw_weighed(
            &CRAFT_MEETING_FORMS,
            self.seed,
            "craft.meeting.form",
            id,
            &d.setting,
        )
        .map_or(d.form, |f| f.entry.key);
        let (half_len_m, half_wid_m) = meeting_axes(magnitude, form.item().elongation);
        Ok(self.build_occurrence(
            form,
            (d.first, d.second),
            (site.point, CarrierAnchor::Free),
            (half_len_m, half_wid_m, site.bearing_rad),
            (d.strength, d.setting),
        ))
    }

    fn settle(&self, subject: &mut Subject<CraftMeetingDomain>, site: &Site) -> Result<(), String> {
        subject.domain.bearing_rad = site.bearing_rad;
        if matches!(subject.geometry, Geometry::Point { .. }) {
            subject.geometry = Self::point_geom(site.point);
        }
        Ok(())
    }

    fn articulate(
        &self,
        subject: &mut Subject<CraftMeetingDomain>,
    ) -> Result<Articulation<CraftMeetingGround>, String> {
        let center = subject.locus_point();
        if !self.ground.d.holds(center) {
            return Ok(Articulation::default());
        }
        let d = &subject.domain;
        let facts = d.form.item();
        let mesh_m = self.scale.finest_m.max(0.08 * d.half_width_m).max(1.5);
        let edge = Edge::of_map(self.seed ^ 0x434f_4e46, "craft meeting", mesh_m);
        let mut earthworks = Vec::new();

        let raw = if d.form == CraftMeetingForm::SteamFractures {
            let draw = Chance::for_seed(self.seed, "steam.fracture")
                .about(&center[0].to_bits().to_le_bytes())
                .about(&center[1].to_bits().to_le_bytes());
            let steps = 7usize;
            let step_len = (2. * d.half_length_m) / steps as f64;
            let mut pts = Vec::with_capacity(steps + 1);
            let mut cur = center;
            let mut a_back = d.bearing_rad + PI;
            for idx in 0..(steps / 2) {
                a_back += (draw.nth(-(idx as i32) - 1).unit([0., 0.]) - 0.5) * 0.72;
                cur = [
                    cur[0] + step_len * a_back.cos(),
                    cur[1] + step_len * a_back.sin(),
                ];
                pts.push(cur);
            }
            pts.reverse();
            pts.push(center);
            cur = center;
            let mut a_fwd = d.bearing_rad;
            for idx in 0..(steps - steps / 2) {
                a_fwd += (draw.nth(idx as i32 + 1).unit([1., 0.]) - 0.5) * 0.72;
                cur = [
                    cur[0] + step_len * a_fwd.cos(),
                    cur[1] + step_len * a_fwd.sin(),
                ];
                pts.push(cur);
            }
            let line = Self::trace_geom(&pts);
            let total = (2. * d.half_length_m).max(1.);
            corridor(
                self.kernel(),
                &line,
                &|pt, along| {
                    let t = (along / total).clamp(0., 1.);
                    let pinch = 0.35 + 0.75 * draw.unit(pt);
                    d.half_width_m * pinch * (t * PI).sin().powf(0.48).max(0.16)
                },
                &edge,
            )?
        } else {
            halo(
                self.kernel(),
                center,
                &|dir| oval_reach(dir, d.bearing_rad, d.half_length_m, d.half_width_m),
                &edge,
            )?
        };
        let Some(geom) = raw.and_then(|g| self.ground.d.clip(&g).ok().flatten()) else {
            return Ok(Articulation::default());
        };
        if facts.fracture_cut_share > 0. {
            let cut = (d.half_width_m * facts.fracture_cut_share).clamp(2., 32.);
            earthworks.push(EarthworkPiece {
                axis: geom.clone(),
                radius_m: (0.60 * d.half_width_m).max(8.),
                displacement_m: -cut,
            });
        }
        subject.geometry = geom.clone();
        let body = Body::new(geom, d.half_width_m);
        Ok(Articulation {
            body: Some(body),
            ground: vec![CraftMeetingGround {
                place_id: subject.place_id,
                earthworks,
            }],
        })
    }

    fn decompose(
        &self,
        whole: &Subject<CraftMeetingDomain>,
    ) -> Result<Vec<Occurrence<CraftMeetingDomain>>, String> {
        let already_part = whole
            .relations
            .iter()
            .any(|rel| matches!(rel, SemanticRelation::PartOf { .. }));
        if !whole.domain.form.item().decomposes || already_part {
            return Ok(Vec::new());
        }
        let center = whole.locus_point();
        let hw = whole.domain.half_width_m;
        let roll =
            Chance::for_seed(self.seed, "craft.meeting.parts").about(&whole.place_id.to_bytes());
        let mut parts = Vec::with_capacity(2);
        for idx in 0..2usize {
            let draw = roll.nth(idx as i32);
            let az = draw.angle([0., 0.]);
            let radial = draw.between([1., 0.], [0.30, 0.74]);
            let pt = [
                center[0] + hw * radial * az.cos(),
                center[1] + hw * radial * az.sin(),
            ];
            if !self.ground.d.holds(pt) || !self.ground.on_land(pt)? {
                continue;
            }
            let strike = self.ground.downhill(pt)?.map_or_else(
                || draw.angle([3., 0.]),
                |d| d[1].atan2(d[0]) + (draw.unit([4., 0.]) - 0.5) * 1.6,
            );
            let part_hw = (hw * draw.between([2., 0.], [0.05, 0.10])).max(6.);
            let part_hl = part_hw * whole.domain.form.item().elongation;
            parts.push(self.build_occurrence(
                whole.domain.form,
                (whole.domain.first, whole.domain.second),
                (
                    pt,
                    CarrierAnchor::OnBody {
                        host_id: whole.place_id,
                        zone: BodyZone::Interior,
                        azimuth_rad: az,
                        radial_share: radial,
                    },
                ),
                (part_hl, part_hw, strike),
                (whole.domain.strength * 0.9, whole.domain.setting),
            ));
        }
        Ok(parts)
    }

    fn effects(&self, subject: &Subject<CraftMeetingDomain>) -> Result<Vec<Effect>, String> {
        if subject.is_distribution() || subject.domain.strength <= 0.05 {
            return Ok(Vec::new());
        }
        let reach_m = (3.0 * subject.domain.half_length_m).max(300.);
        Ok(vec![Effect::new(
            EffectMedium::CraftAura,
            subject.locus_point(),
            reach_m,
            subject.domain.strength,
        )])
    }

    fn effect_footprint(
        &self,
        subject: &Subject<CraftMeetingDomain>,
        effect: &Effect,
    ) -> Result<Option<Geometry>, String> {
        self.kernel()
            .buffer(&Self::point_geom(subject.locus_point()), effect.reach_m)
    }

    fn accounted_budget(&self, subject: &Subject<CraftMeetingDomain>) -> f64 {
        let part = subject
            .relations
            .iter()
            .any(|rel| matches!(rel, SemanticRelation::PartOf { .. }));
        if part {
            0.
        } else {
            subject.domain.ground_km2()
        }
    }
}

fn build_meeting_feature(
    subj: &Subject<CraftMeetingDomain>,
    geometry: Geometry,
    tears: &[Tear],
) -> ProcessFeature {
    let d = &subj.domain;
    let facts = d.form.item();
    let tear = tears.iter().find(|t| t.id == subj.place_id);
    ProcessFeature {
        id: subj.place_id,
        layer: "magic",
        kind: facts.published_kind.into(),
        geometry,
        attributes: json!({
            "rule": facts.rule,
            "first": d.first,
            "second": d.second,
            "strength": d.strength,
            "confluence": true,
            "tear": tear,
        }),
        subject: subj.to_meta(),
    }
}

pub(super) struct ResolvedCraftMeetings {
    pub set: SubjectSet<CraftMeetingDomain>,
    pub ground: Vec<CraftMeetingGround>,
}

pub(super) fn resolve_craft_meetings(
    ctx: CraftMeetingContext<'_>,
) -> Result<ResolvedCraftMeetings, String> {
    let family = CraftMeetings {
        ground: ctx.ground,
        scale: ctx.scale,
        seed: ctx.seed,
        meetings: ctx.meetings,
        wild_zones: ctx.wild_zones,
    };
    let mut known = Vec::new();
    for m in ctx.meetings {
        let Some((form, setting)) = form_and_setting_of_reaction(m.reaction) else {
            continue;
        };
        let held = match ctx.parent {
            Some(p) => p.get(m.id)?.is_some(),
            None => false,
        };
        if !held {
            known.push(family.known_from_geometry(
                m.id,
                form,
                (m.first, m.second),
                &m.geometry,
                (m.strength, setting),
            )?);
        }
    }
    for wz in ctx.wild_zones {
        if wz.kind != LandscapeKind::WildZone {
            continue;
        }
        let held = match ctx.parent {
            Some(p) => p.get(wz.id)?.is_some(),
            None => false,
        };
        if !held {
            known.push(family.known_from_geometry(
                wz.id,
                CraftMeetingForm::WildZone,
                (wz.source, wz.carrier),
                &wz.geometry,
                (
                    wz.strength,
                    ConfluenceSetting {
                        thermal_quench: 0.05,
                        biotic_decay: 0.05,
                        veil_strain: 0.92,
                        ward_seal: 0.0,
                    },
                ),
            )?);
        }
    }
    let resolved = resolve(&family, ctx.ground.k(), ctx.scale, ctx.parent, known)?;
    let mut subjects = resolved.set.all()?;
    for subj in &mut subjects {
        if subj.is_distribution() {
            continue;
        }
        let geom = subj
            .roles
            .body
            .as_ref()
            .map(|b| &b.geometry)
            .unwrap_or(&subj.geometry);
        if let Some(clipped) = ctx.ground.d.clip(geom)? {
            subj.geometry = clipped.clone();
            if let Some(ref mut body) = subj.roles.body {
                body.geometry = clipped;
            }
            subj.domain.in_frame = true;
        } else {
            subj.domain.in_frame = false;
        }
    }
    Ok(ResolvedCraftMeetings {
        set: SubjectSet::from_subjects(subjects),
        ground: resolved.ground,
    })
}

pub(super) fn features_from_meeting_set(
    set: &SubjectSet<CraftMeetingDomain>,
    tears: &[Tear],
) -> Vec<ProcessFeature> {
    let Ok(all) = set.all() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for subj in all {
        if subj.is_distribution() || !subj.domain.in_frame {
            continue;
        }
        let geom = subj
            .roles
            .body
            .as_ref()
            .map(|b| b.geometry.clone())
            .unwrap_or_else(|| subj.geometry.clone());
        out.push(build_meeting_feature(&subj, geom, tears));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crafts::testing;
    use atlas_map::{regions::rectangle, Bounds};
    use atlas_spatial::geometry::NativeGeos;

    #[test]
    fn thermal_quench_front_decomposes_steam_fractures_and_cuts_trench_earthworks() {
        let k = NativeGeos::new(0.01).unwrap();
        let bounds = Bounds(92_000., 92_000., 108_000., 108_000.);
        let mut d = testing::domain(&k, |p| testing::site(p, 220., Default::default()));
        d.bounds = bounds;
        d.outline = rectangle(bounds);
        let g = Ground::new(&d, 91, 400.).unwrap();
        let meet = Meeting {
            id: Id::from_name("fire-meets-ice"),
            first: Id::from_name("fire-vein"),
            second: Id::from_name("aurora-ice"),
            reaction: Reaction::CrackedRim,
            geometry: rectangle(Bounds(96_000., 96_000., 104_000., 104_000.)),
            strength: 0.85,
        };
        let coarse = resolve_craft_meetings(CraftMeetingContext {
            ground: &g,
            scale: ScaleContext::from_sampling(d.bounds, 2_500., 1, false, true),
            seed: 91,
            meetings: std::slice::from_ref(&meet),
            wild_zones: &[],
            parent: None,
        })
        .unwrap();
        assert!(
            coarse
                .set
                .all()
                .unwrap()
                .iter()
                .any(|s| s.kind == "steam-fractures"),
            "thermal-quench meeting must establish a steam-fractures subject"
        );

        let fine_g = Ground::new(&d, 91, 200.).unwrap();
        let fine = resolve_craft_meetings(CraftMeetingContext {
            ground: &fine_g,
            scale: ScaleContext::from_sampling(d.bounds, 200., 1, false, true),
            seed: 91,
            meetings: std::slice::from_ref(&meet),
            wild_zones: &[],
            parent: Some(&coarse.set),
        })
        .unwrap();
        assert!(
            fine.set.all().unwrap().iter().any(|s| {
                s.kind == "steam-fractures"
                    && s.relations
                        .iter()
                        .any(|r| matches!(r, SemanticRelation::PartOf { .. }))
            }),
            "finer scale must decompose steam-fractures front into PartOf fracture vents"
        );

        assert!(
            fine.ground
                .iter()
                .any(|gr| gr.earthworks.iter().any(|e| e.displacement_m < 0.)),
            "articulated PartOf steam-fractures must carve negative trench earthworks on fine scale"
        );

        let local_g = Ground::new(&d, 91, 60.).unwrap();
        let local = resolve_craft_meetings(CraftMeetingContext {
            ground: &local_g,
            scale: ScaleContext::from_sampling(d.bounds, 40., 1, false, true),
            seed: 91,
            meetings: std::slice::from_ref(&meet),
            wild_zones: &[],
            parent: Some(&fine.set),
        })
        .unwrap();
        assert!(
            local.ground.is_empty(),
            "already-articulated steam-fractures must never double-carve on a child map"
        );
    }
}
