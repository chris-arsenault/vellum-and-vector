//! Interactive geology candidates are private to the execution host. Accept publishes the
//! selected checkpoint through the ordinary GIS writer. Viewing only needs that publication.
mod edits;
mod naming;
mod publication;
mod storage;
use atlas_generation_v2::{
    continents::CoastControls,
    elevation::HeightAnchor,
    geology::{amend_form, Geology, LocalScale, Settings, Stage},
    intent::GeographicIntent,
    landforms::FormControls,
    processes::ProcessId,
    scale::{Geography, Quality, Scale},
    spatial::{contains as contains_point, valid, Point},
    structure::StructureControls,
    surface::Surface,
};
use atlas_gis::{geometry::NativeGeos, map_files::MapFiles, map_store::MapAccess};
use atlas_map::{
    spatial::SpatialKernel, Bounds, Geometry, Id, MapRef, RegionGeometry, RegionSelection,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, io, path::Path, sync::Arc};

fn error(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}
fn adaptive_surface_fidelity(frame: Bounds, settings: &Settings, pixel_fidelity: f64) -> f64 {
    if settings.geography.is_none() {
        return pixel_fidelity;
    }
    let measures = settings.scale.measures(frame, settings.local);
    if measures.adaptive > 1 {
        measures.spacing.max(pixel_fidelity)
    } else {
        pixel_fidelity
    }
}
fn new_id() -> Id {
    Id::from_bytes(*uuid::Uuid::new_v4().as_bytes())
}
#[derive(Clone)]
pub(super) enum PriorEntry {
    InMemory(Arc<(Geology, Settings)>),
    Stored(atlas_generation_v2::store::PriorRef),
}
impl PriorEntry {
    pub(super) fn checkpoint(&self) -> Id {
        match self {
            Self::InMemory(v) => v.0.id,
            Self::Stored(p) => p.checkpoint,
        }
    }
}
#[derive(Clone)]
struct Draft {
    viewer: bool,
    frame: Bounds,
    space: Id,
    world: Id,
    base: Option<MapRef>,
    base_checkpoint: Option<Id>,
    parent: Option<MapRef>,
    footprint: Option<RegionGeometry>,
    ancestor: Option<Arc<Geology>>,
    settings: Settings,
    geology: Geology,
    prior: Vec<PriorEntry>,
    surface: Option<Surface>,
    published: Option<Surface>,
    surface_key: Option<String>,
}
impl Draft {
    fn prepare_preview(&mut self, root: &Path) -> io::Result<()> {
        self.geology.ensure_all_loaded().map_err(error)?;
        if self.viewer {
            self.ensure_published_surface(root)?;
        }
        Ok(())
    }
    fn prior_entry(&self) -> PriorEntry {
        match (&self.base, self.base_checkpoint) {
            (Some(reference), Some(saved)) if saved == self.geology.id => {
                PriorEntry::Stored(atlas_generation_v2::store::PriorRef {
                    checkpoint: self.geology.id,
                    reference: reference.clone(),
                })
            }
            _ => PriorEntry::InMemory(Arc::new((self.geology.clone(), self.settings.clone()))),
        }
    }
    fn ensure_published_surface(&mut self, root: &Path) -> io::Result<()> {
        if self.published.is_none() {
            if let Some(key) = &self.surface_key {
                self.published = Some(storage::load_surface(root, key)?);
            }
        }
        Ok(())
    }
    fn restore_prior(&mut self, checkpoint: Id, root: &Path) -> io::Result<()> {
        let i = self
            .prior
            .iter()
            .position(|v| v.checkpoint() == checkpoint)
            .ok_or_else(|| error("Unknown earlier checkpoint"))?;
        match self.prior[i].clone() {
            PriorEntry::InMemory(snap) => {
                (self.geology, self.settings) = (*snap).clone();
                self.surface_key = None;
            }
            PriorEntry::Stored(prior_ref) => {
                let restored = storage::read(root, &prior_ref.reference)?;
                self.geology = restored.geology;
                self.settings = restored.settings;
                self.surface_key = restored.surface_key;
            }
        }
        self.prior.truncate(i);
        self.base_checkpoint = None;
        self.surface = None;
        self.published = None;
        self.update_processes()
    }
    fn stage(&self) -> Stage<'_> {
        Stage {
            frame: self.frame,
            footprint: self.footprint.as_ref(),
            parent: self.ancestor.as_deref(),
            settings: &self.settings,
        }
    }
    fn update_processes(&mut self) -> io::Result<()> {
        let previous = self.geology.clone();
        let mut candidate = self.geology.branch();
        self.stage()
            .generate_processes(&self.kernel()?, &mut candidate)
            .map_err(error)?;
        self.geology.accept(candidate).map_err(error)?;
        self.invalidate_earthworks(&previous)
    }
    fn invalidate_earthworks(&mut self, previous: &Geology) -> io::Result<()> {
        let k = self.kernel()?;
        for (from, to) in [(previous, &self.geology), (&self.geology, previous)] {
            for (owner, operations) in from.changed_surfaces() {
                if to
                    .revision_id(owner)
                    .is_some_and(|id| Some(id) == from.revision_id(owner))
                {
                    continue;
                }
                for (_, support) in operations {
                    let extent = k.bounds(support).map_err(error)?;
                    for surface in [&mut self.surface, &mut self.published]
                        .into_iter()
                        .flatten()
                    {
                        surface.invalidate(extent);
                    }
                    self.surface_key = None;
                }
            }
        }
        Ok(())
    }
    fn precision(&self) -> f64 {
        ((self.frame.2 - self.frame.0).max(self.frame.3 - self.frame.1) / 1e9).max(1e-6)
    }
    fn kernel(&self) -> io::Result<NativeGeos> {
        NativeGeos::new(self.precision()).map_err(error)
    }
    fn regenerate(&mut self, previous_settings: Option<&Settings>) -> io::Result<()> {
        let previous = self.geology.clone();
        let stage = self.stage();
        let kernel = self.kernel()?;
        let mut next = stage
            .generate(&kernel, &self.geology, previous_settings)
            .map_err(error)?;
        if self.geology.revision_id(ProcessId::Elevation)
            != next.checkpoint.revision_id(ProcessId::Elevation)
        {
            self.surface = None;
            self.published = None;
            self.surface_key = None;
        }
        self.stage()
            .generate_processes(&kernel, &mut next)
            .map_err(error)?;
        self.geology.accept(next).map_err(error)?;
        self.invalidate_earthworks(&previous)
    }
}
/// How a refined child map frames the ground around its selected subject.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SelectionFraming {
    /// Smart default: cities open on a surrounding-countryside sheet, districts open with
    /// modest cross-border context, and regions keep their framed selection without holes.
    #[default]
    Auto,
    /// Rectangular atlas sheet padded around the selection.
    Sheet,
    /// Tight hole-free outline of the selected subject (opt-out of city countryside).
    Outline,
}

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Action {
    Defaults {
        local: Option<LocalScale>,
    },
    Estimate {
        adopt: Option<MapRef>,
        quality: Option<Quality>,
        adaptive: Option<u8>,
        frame: Option<Bounds>,
        selection: Option<Box<RegionSelection>>,
        local: Option<LocalScale>,
        centered_width: Option<f64>,
        #[serde(default)]
        framing: SelectionFraming,
    },
    Available {
        map: MapRef,
    },
    Start {
        publish_as: Option<String>,
        controls: Option<Box<Controls>>,
        #[serde(default)]
        viewer: bool,
        local: Option<LocalScale>,
        centered_width: Option<f64>,
        #[serde(default)]
        framing: SelectionFraming,
        quality: Option<Quality>,
        adaptive: Option<u8>,
        geography: Option<Geography>,
        seed: Option<i32>,
        adopt: Option<MapRef>,
        frame: Option<Bounds>,
        map: Option<MapRef>,
        /// Optional newer revision of the same parent map to adopt when opening `map`
        /// (for example, rerunning a child stage after updating its parent without
        /// regenerating the child's geology).
        #[serde(default)]
        parent: Option<MapRef>,
        /// Open `map` as an independent copy so accepting creates a new map ID without mutating `map`.
        #[serde(default)]
        copy: bool,
        selection: Option<Box<RegionSelection>>,
        /// Run every stage of a new map instead of pausing after geology.
        #[serde(default)]
        all_stages: bool,
    },
    /// With `publish_as` the changed geology becomes the map's next revision at once and the
    /// reply's `published` names it; the candidate it came from closes.
    Vary {
        candidate: Id,
        change: Box<Edit>,
        publish_as: Option<String>,
    },
    Earlier {
        candidate: Id,
        checkpoint: Id,
        publish_as: Option<String>,
    },
    Accept {
        candidate: Id,
        name: String,
    },
    Discard {
        candidates: Vec<Id>,
    },
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Controls {
    coasts: CoastControls,
    structure: StructureControls,
    landforms: FormControls,
    roughness: f64,
}
impl Controls {
    pub(crate) fn for_scale(local: Option<LocalScale>) -> Self {
        let s = Settings::default();
        let mut landforms = s.landforms;
        if local.is_some() {
            landforms.prominence = 4.;
        }
        Self {
            coasts: s.coasts,
            structure: s.structure,
            landforms,
            roughness: s.roughness,
        }
    }
    fn install(self, settings: &mut Settings) {
        settings.coasts = self.coasts;
        settings.structure = self.structure;
        settings.landforms = self.landforms;
        settings.roughness = self.roughness;
    }
}
#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Edit {
    KeepHeight {
        feature: Id,
        height: f64,
    },
    /// Insert or replace related declarations together before the owning processes run.
    Declare {
        instructions: Vec<GeographicIntent>,
    },
    Forget {
        instruction: Id,
    },
    Seed {
        seed: i32,
    },
    Reroll {
        owner: String,
    },
    RerollStage {
        stage: String,
    },
    /// Re-run from a named stage or process onward, keeping all earlier containers untouched.
    /// Keeps exact seeds by default (`reroll: false`) for apples-to-apples code verification.
    Rerun {
        from: String,
        #[serde(default)]
        reroll: bool,
        #[serde(default)]
        through: Option<String>,
    },
    /// Run the next stage that has not been run.
    Advance,
    ProcessControls {
        owner: String,
        controls: Value,
    },
    Controls(Controls),
    Pin {
        feature: Id,
    },
    Coast {
        feature: Id,
        geometry: Geometry,
    },
    Structure {
        feature: Id,
        points: Vec<Point>,
    },
    Height {
        point: Point,
        radius: f64,
        height: f64,
    },
    Landform {
        #[serde(default)]
        points: Vec<Point>,
        feature: Id,
        height: f64,
        width: f64,
    },
}
/// Geology changed from the candidate `from`. Published under a name, it closes `from`.
struct Changed {
    draft: Draft,
    from: Id,
    publish_as: Option<String>,
}
fn selection_chart(
    selection: &RegionSelection,
    parent: &atlas_map::MapDescriptor,
    k: &dyn SpatialKernel,
    centered_width: Option<f64>,
    local: Option<LocalScale>,
    framing: SelectionFraming,
) -> io::Result<Geometry> {
    use atlas_publication::features::chart::{working, Chart};
    let space = parent
        .spaces
        .iter()
        .find(|s| s.id == selection.space_id && s.id == parent.primary_space_id)
        .ok_or_else(|| error("Region belongs to another map space"))?;
    let domain = atlas_map::regions::as_geometry(&parent.footprint);
    let chart = Chart {
        domain: &domain,
        bounds: space.bounds,
        cylindrical: space.periodic_width.is_some(),
    };
    let shape = atlas_map::regions::as_geometry(&selection.geometry);
    let shape = if chart.cylindrical {
        let b = k.bounds(&shape).map_err(error)?;
        if b.1 < space.bounds.1
            || b.3 > space.bounds.3
            || b.2 - b.0 > space.bounds.2 - space.bounds.0 + space.precision
        {
            return Err(error("Region extends beyond its parent map"));
        }
        chart.geometry(&shape, k).map_err(error)?
    } else {
        shape
    };
    if !atlas_map::regions::contains_outline(&domain, &shape, k).map_err(error)? {
        return Err(error("Region extends beyond its parent map"));
    }
    let shape = atlas_map::regions::without_holes(&shape, k).map_err(error)?;
    let bounds = chart.compact_bounds(&shape, k).map_err(error)?;
    let clip_rect = |frame: Bounds| -> io::Result<Geometry> {
        let mask = working(&domain, frame, space.periodic_width, k).map_err(error)?;
        let clipped = k
            .clip_by_rect(&mask, frame)
            .map_err(error)?
            .and_then(atlas_map::regions::polygon)
            .ok_or_else(|| error("Local frame lies outside parent"))?;
        atlas_map::regions::without_holes(&clipped, k).map_err(error)
    };
    if let Some(width) = centered_width {
        if !width.is_finite() || width <= 0. {
            return Err(error("Local frame width must be finite and positive"));
        }
        let (x, y) = ((bounds.0 + bounds.2) / 2., (bounds.1 + bounds.3) / 2.);
        return clip_rect(Bounds(
            x - width / 2.,
            y - width * 0.375,
            x + width / 2.,
            y + width * 0.375,
        ));
    }
    let span_x = bounds.2 - bounds.0;
    let span_y = bounds.3 - bounds.1;
    let span = span_x.max(span_y);
    let (cx, cy) = ((bounds.0 + bounds.2) / 2., (bounds.1 + bounds.3) / 2.);
    match (local, framing) {
        (Some(LocalScale::City), SelectionFraming::Sheet) => {
            let w = (span * 2.1).clamp(4_500., 18_000.);
            let h = (span * 1.85).clamp(3_800., 15_000.);
            return clip_rect(Bounds(cx - w / 2., cy - h / 2., cx + w / 2., cy + h / 2.));
        }
        (Some(LocalScale::City), SelectionFraming::Auto)
            if !selection.feature_ids.is_empty()
                || !selection.region_path.is_empty()
                || span < 4_200. =>
        {
            let w = (span * 2.1).clamp(4_500., 18_000.);
            let h = (span * 1.85).clamp(3_800., 15_000.);
            return clip_rect(Bounds(cx - w / 2., cy - h / 2., cx + w / 2., cy + h / 2.));
        }
        (Some(LocalScale::Street { .. }), SelectionFraming::Auto | SelectionFraming::Sheet)
            if !selection.region_path.is_empty() =>
        {
            let pad = (span * 0.14).clamp(60., 350.);
            return clip_rect(Bounds(
                bounds.0 - pad,
                bounds.1 - pad,
                bounds.2 + pad,
                bounds.3 + pad,
            ));
        }
        (_, SelectionFraming::Sheet) => {
            let pad = span_x.hypot(span_y) * 0.16;
            return clip_rect(Bounds(
                bounds.0 - pad,
                bounds.1 - pad,
                bounds.2 + pad,
                bounds.3 + pad,
            ));
        }
        _ => {}
    }
    let framed = working(&shape, bounds, space.periodic_width, k).map_err(error)?;
    atlas_map::regions::without_holes(&framed, k).map_err(error)
}
fn child_scale(
    prior: Scale,
    area: f64,
    depth: usize,
    quality: Option<Quality>,
    adaptive: Option<u8>,
    local: Option<LocalScale>,
) -> Scale {
    let mut scale = prior.child_with_adaptive(area, depth, quality, adaptive);
    if matches!(
        local,
        Some(LocalScale::Ground { .. } | LocalScale::Street { .. })
    ) {
        scale.adaptive = None;
    }
    scale
}

fn child_local(parent: Option<LocalScale>, requested: Option<LocalScale>) -> Option<LocalScale> {
    requested.or_else(|| {
        parent.map(|level| match level {
            LocalScale::City => LocalScale::Street {
                hex_size: atlas_publication::profile::HexSize::ThreeMetres,
            },
            other => other,
        })
    })
}

/// The ground an estimate is for: a selection of a parent map, a map adopted whole,
/// or a new world of the given frame.
enum EstimateGround<'a> {
    Selection {
        selection: &'a RegionSelection,
        centered_width: Option<f64>,
        framing: SelectionFraming,
    },
    Adopted(&'a MapRef),
    World(Option<Bounds>),
}
impl<'a> EstimateGround<'a> {
    /// A selection wins over an adopted map, which wins over a world frame.
    fn of(
        selection: Option<&'a RegionSelection>,
        centered_width: Option<f64>,
        framing: SelectionFraming,
        adopt: Option<&'a MapRef>,
        frame: Option<Bounds>,
    ) -> Self {
        match (selection, adopt) {
            (Some(selection), _) => Self::Selection {
                selection,
                centered_width,
                framing,
            },
            (None, Some(source)) => Self::Adopted(source),
            (None, None) => Self::World(frame),
        }
    }
}
fn sampling_estimate(
    store: &dyn MapAccess,
    root: &Path,
    quality: Option<Quality>,
    adaptive: Option<u8>,
    ground: EstimateGround<'_>,
    local: Option<LocalScale>,
) -> io::Result<Value> {
    let adaptive = Scale::validate_adaptive(adaptive).map_err(error)?;
    let (scale, area, bounds, local) = match ground {
        EstimateGround::Selection {
            selection,
            centered_width,
            framing,
        } => {
            let parent = store.open(&selection.parent)?;
            let kernel = NativeGeos::new(parent.spaces[0].precision).map_err(error)?;
            let (prior, parent_local) = storage::sampling(root, &selection.parent)?;
            let local = child_local(parent_local, local);
            let shape =
                selection_chart(selection, &parent, &kernel, centered_width, local, framing)?;
            let area = kernel.area(&shape).map_err(error)?;
            let scale = child_scale(
                prior,
                area,
                selection.region_path.len(),
                quality,
                adaptive,
                local,
            );
            (scale, area, kernel.bounds(&shape).map_err(error)?, local)
        }
        EstimateGround::Adopted(source) => {
            let map = store.open(source)?;
            let kernel = NativeGeos::new(map.spaces[0].precision).map_err(error)?;
            let area = kernel
                .area(&atlas_map::regions::as_geometry(&map.footprint))
                .map_err(error)?;
            (
                Scale {
                    quality: quality.unwrap_or_default(),
                    level: map.region_scale.level,
                    adaptive,
                },
                area,
                map.bounds,
                local,
            )
        }
        EstimateGround::World(frame) => {
            let frame = frame.unwrap_or(Bounds(0., 0., 6e6, 3e6));
            if !valid(frame) {
                return Err(error("Invalid world bounds"));
            }
            (
                Scale {
                    quality: quality.unwrap_or_default(),
                    level: 0,
                    adaptive,
                },
                (frame.2 - frame.0) * (frame.3 - frame.1),
                frame,
                local,
            )
        }
    };
    let measure = scale.measures(bounds, local);
    let spacing = measure.spacing;
    Ok(json!({
        "quality": scale.quality,
        "level": scale.level,
        "spacing": spacing,
        "adaptive": measure.adaptive,
        "finestSpacing": measure.finest_spacing(),
        "cellArea": spacing.powi(2),
        "cells": measure.cells_in(area),
    }))
}
#[derive(Default)]
pub struct Workspace {
    drafts: BTreeMap<Id, Draft>,
    scratch: publication::Scratch,
}
impl Workspace {
    pub fn execute(
        &mut self,
        action: Action,
        store: &mut dyn MapAccess,
        files: &MapFiles,
        root: &Path,
    ) -> io::Result<Value> {
        match action {
            Action::Defaults { local } => Ok(json!(Controls::for_scale(local))),
            Action::Estimate {
                adopt,
                quality,
                adaptive,
                frame,
                selection,
                local,
                centered_width,
                framing,
            } => sampling_estimate(
                store,
                root,
                quality,
                adaptive,
                EstimateGround::of(
                    selection.as_deref(),
                    centered_width,
                    framing,
                    adopt.as_ref(),
                    frame,
                ),
                local,
            ),
            Action::Available { map } => Ok(json!(storage::available(root, &map))),
            Action::Start {
                publish_as,
                controls,
                viewer,
                local,
                centered_width,
                framing,
                quality,
                adaptive,
                geography,
                seed,
                adopt,
                frame,
                map,
                parent,
                copy,
                selection,
                all_stages,
            } => {
                let adaptive = Scale::validate_adaptive(adaptive).map_err(error)?;
                if parent.is_some() && map.is_none() {
                    return Err(error("Parent refresh requires opening an existing map"));
                }
                if local.is_some() && selection.is_none()
                    || centered_width.is_some() && local.is_none()
                {
                    return Err(error("Choose a parent selection for local geology"));
                }
                if [map.is_some(), selection.is_some(), adopt.is_some()]
                    .into_iter()
                    .filter(|v| *v)
                    .count()
                    > 1
                {
                    return Err(error("Choose one geology source"));
                }
                let opened = map.is_some() && !copy;
                let mut draft = if let Some(r) = map {
                    let map = store.open(&r)?;
                    if map.real_scale.is_some_and(|grid| grid.edits > 0) {
                        return Err(error("This local map has authored ground edits"));
                    }
                    let mut d = storage::read_with_parent(root, &r, parent.as_ref())?;
                    if copy {
                        d.base = None;
                        d.base_checkpoint = None;
                    } else {
                        d.base = Some(r);
                        d.base_checkpoint = Some(d.geology.id);
                    }
                    d
                } else if let Some(mut selection) = selection {
                    let parent = store.open(&selection.parent)?;
                    if selection.space_id != parent.primary_space_id {
                        return Err(error("Region belongs to another map space"));
                    }
                    let mut ancestor = storage::read(root, &selection.parent)?;
                    ancestor.update_processes()?;
                    let local = child_local(ancestor.settings.local, local);
                    let kernel = ancestor.kernel()?;
                    let shape = selection_chart(
                        &selection,
                        &parent,
                        &kernel,
                        centered_width,
                        local,
                        framing,
                    )?;
                    let scale = child_scale(
                        ancestor.settings.scale,
                        kernel.area(&shape).map_err(error)?,
                        selection.region_path.len(),
                        quality,
                        adaptive,
                        local,
                    );
                    selection.geometry = atlas_map::regions::as_region(shape).map_err(error)?;
                    let frame = kernel
                        .bounds(&atlas_map::regions::as_geometry(&selection.geometry))
                        .map_err(error)?;
                    ancestor.geology.set_slice_bounds(
                        atlas_generation_v2::store::ledger::refinement_slice_bounds(frame),
                    );
                    ancestor.geology.ensure_all_loaded().map_err(error)?;
                    Draft {
                        viewer,
                        frame,
                        space: ancestor.space,
                        world: ancestor.world,
                        base: None,
                        base_checkpoint: None,
                        parent: Some(selection.parent),
                        footprint: Some(selection.geometry),
                        settings: Settings {
                            processes: ancestor
                                .stage()
                                .inherited_magic_settings()
                                .map_err(error)?,
                            local,
                            scale,
                            geography: Some(ancestor.settings.geography.unwrap_or(Geography {
                                cylindrical: false,
                                ..Default::default()
                            })),
                            instructions: atlas_generation_v2::geology::Instructions {
                                inherited: ancestor
                                    .settings
                                    .instructions
                                    .inherited
                                    .into_iter()
                                    .chain(ancestor.settings.instructions.declarations)
                                    .collect(),
                                ..Default::default()
                            },
                            landforms: Controls::for_scale(local).landforms,
                            seed: seed.unwrap_or(ancestor.settings.seed),
                            ..Default::default()
                        },
                        ancestor: Some(Arc::new(ancestor.geology)),
                        geology: Default::default(),
                        prior: vec![],
                        surface: None,
                        published: None,
                        surface_key: None,
                    }
                } else {
                    let frame = frame.unwrap_or(Bounds(0., 0., 6_000_000., 3_000_000.));
                    if !valid(frame) {
                        return Err(error("Invalid world bounds"));
                    }
                    let geography = geography.unwrap_or_default();
                    geography.validate().map_err(error)?;
                    Draft {
                        viewer,
                        frame,
                        space: new_id(),
                        world: new_id(),
                        base: None,
                        base_checkpoint: None,
                        parent: None,
                        footprint: None,
                        ancestor: None,
                        settings: Settings {
                            seed: seed.unwrap_or(42),
                            geography: Some(geography),
                            scale: Scale {
                                quality: quality.unwrap_or_default(),
                                level: 0,
                                adaptive,
                            },
                            ..Default::default()
                        },
                        geology: Default::default(),
                        prior: vec![],
                        surface: None,
                        published: None,
                        surface_key: None,
                    }
                };
                draft.viewer = viewer;
                if let Some(controls) = controls {
                    if !draft.geology.is_empty() {
                        return Err(error("Use a stage change to edit an existing map"));
                    }
                    controls.install(&mut draft.settings);
                }
                if let Some(source) = adopt {
                    adopt_coasts(&mut draft, store, source)?;
                }
                if all_stages && draft.geology.is_empty() {
                    draft.settings.through = draft.stage().parent_stage_limit();
                }
                if draft.geology.is_empty() {
                    draft.regenerate(None)?;
                } else {
                    draft.settings.through = draft
                        .settings
                        .through
                        .min(draft.stage().parent_stage_limit());
                    draft.update_processes()?;
                }
                if let Some(name) = publish_as {
                    return Ok(json!(self.publish(&mut draft, &name, store, files, root)?));
                }
                let published = draft.base.clone().filter(|_| opened);
                self.preview(draft, published, root)
            }
            Action::Vary {
                candidate,
                change,
                publish_as,
            } => {
                let mut draft = self.get(candidate)?.clone();
                let previous_settings = draft.settings.clone();
                let previous_id = draft.geology.id;
                let previous_entry = draft.prior_entry();
                edits::apply(&mut draft, *change, &previous_settings)?;
                if previous_id != draft.geology.id {
                    draft.prior.push(previous_entry);
                }
                let change = Changed {
                    draft,
                    from: candidate,
                    publish_as,
                };
                self.changed(change, store, files, root)
            }
            Action::Earlier {
                candidate,
                checkpoint,
                publish_as,
            } => {
                let mut draft = self.get(candidate)?.clone();
                draft.restore_prior(checkpoint, root)?;
                let change = Changed {
                    draft,
                    from: candidate,
                    publish_as,
                };
                self.changed(change, store, files, root)
            }
            Action::Accept { candidate, name } => {
                let mut draft = self.get(candidate)?.clone();
                let result = self.publish(&mut draft, &name, store, files, root)?;
                self.drafts.remove(&candidate);
                Ok(json!(result))
            }
            Action::Discard { candidates } => {
                for id in candidates {
                    self.drafts.remove(&id);
                }
                Ok(Value::Null)
            }
        }
    }
    /// A change made under a name is the map's next revision; one made without stays a candidate.
    fn changed(
        &mut self,
        change: Changed,
        store: &mut dyn MapAccess,
        files: &MapFiles,
        root: &Path,
    ) -> io::Result<Value> {
        let Changed {
            mut draft,
            from,
            publish_as,
        } = change;
        let Some(name) = publish_as else {
            return self.preview(draft, None, root);
        };
        let reference = self.publish(&mut draft, &name, store, files, root)?;
        draft.base = Some(reference.clone());
        draft.base_checkpoint = Some(draft.geology.id);
        let reply = self.preview(draft, Some(reference), root)?;
        self.drafts.remove(&from);
        Ok(reply)
    }
    fn publish(
        &mut self,
        draft: &mut Draft,
        name: &str,
        store: &mut dyn MapAccess,
        files: &MapFiles,
        root: &Path,
    ) -> io::Result<MapRef> {
        if name.trim().is_empty() {
            return Err(error("Name this map"));
        }
        draft.geology.ensure_all_loaded().map_err(error)?;
        draft.ensure_published_surface(root)?;
        let kernel = draft.kernel()?;
        let grid = publication::output_grid(draft.frame, &draft.settings, draft.parent.is_some());
        let fidelity = grid.pixel_span().into_iter().fold(f64::INFINITY, f64::min);
        let surface_fidelity = adaptive_surface_fidelity(draft.frame, &draft.settings, fidelity);
        if draft
            .published
            .as_ref()
            .is_some_and(|s| (s.fidelity() - surface_fidelity).abs() > surface_fidelity * 0.01)
        {
            draft.published = None;
        }
        let high = draft.published.get_or_insert(
            Surface::new(
                draft.frame,
                surface_fidelity,
                publication::tolerance(&draft.settings, fidelity, 12.),
            )
            .map_err(error)?,
        );
        draft
            .geology
            .effective_terrain(&kernel)
            .map_err(error)?
            .evaluator(&kernel)
            .map_err(error)?
            .fill(high, draft.frame, fidelity)
            .map_err(error)?;
        let reference = MapRef {
            map_id: draft.base.as_ref().map_or_else(new_id, |m| m.map_id),
            revision: new_id(),
        };
        storage::write(root, &reference, draft)?;
        let result = publication::publish(store, files, draft, &mut self.scratch, &reference, name);
        if let Err(e) = result {
            storage::remove_revision(root, &reference)?;
            return Err(e);
        }
        Ok(reference)
    }
    fn get(&self, id: Id) -> io::Result<&Draft> {
        self.drafts
            .get(&id)
            .ok_or_else(|| error("This geology candidate has closed"))
    }
    /// `published` is the map revision that already shows this geology, when one does.
    fn preview(
        &mut self,
        mut d: Draft,
        published: Option<MapRef>,
        root: &Path,
    ) -> io::Result<Value> {
        d.prepare_preview(root)?;
        let (size, tolerance) = if d.viewer { (512, 12.) } else { (144, 20.) };
        let grid = if d.viewer {
            publication::output_grid(d.frame, &d.settings, d.parent.is_some())
        } else {
            publication::grid(d.frame, size)
        };
        let fidelity = grid.pixel_span().into_iter().fold(f64::INFINITY, f64::min);
        let surface_fidelity = if d.viewer {
            adaptive_surface_fidelity(d.frame, &d.settings, fidelity)
        } else {
            fidelity
        };
        let kernel = d.kernel()?;
        let target = if d.viewer {
            &mut d.published
        } else {
            &mut d.surface
        };
        if target
            .as_ref()
            .is_some_and(|s| (s.fidelity() - surface_fidelity).abs() > surface_fidelity * 0.01)
        {
            *target = None;
        }
        let surface = target.get_or_insert(
            Surface::new(
                d.frame,
                surface_fidelity,
                publication::tolerance(&d.settings, fidelity, tolerance),
            )
            .map_err(error)?,
        );
        let terrain = d.geology.effective_terrain(&kernel).map_err(error)?;
        let evaluator = terrain.evaluator(&kernel).map_err(error)?;
        evaluator.fill(surface, d.frame, fidelity).map_err(error)?;
        drop(evaluator);
        surface.raster_into(grid, fidelity, &mut self.scratch.heights)?;
        let heights = &self.scratch.heights;
        let (tiles, reused, sample_bytes) = surface.storage();
        let coverage = publication::coverage(
            d.footprint.as_ref(),
            grid,
            &kernel,
            &mut self.scratch.points,
        )?;
        let id = new_id();
        let mut features = vec![];
        let mask = d.footprint.as_ref().map(atlas_map::regions::as_geometry);
        let world = d.geology.terrain().map_err(error)?.coordinates();
        let domain = atlas_map::regions::rectangle(d.frame);
        let chart = atlas_publication::features::chart::Chart {
            domain: &domain,
            bounds: d.frame,
            cylindrical: world.width().is_some() && d.parent.is_none(),
        };
        let clip = |geometry: &Geometry| -> io::Result<Option<Geometry>> {
            let working = if chart.cylindrical {
                chart.geometry(geometry, &kernel)
            } else {
                atlas_publication::features::chart::working(
                    geometry,
                    d.frame,
                    world.width(),
                    &kernel,
                )
            }
            .map_err(error)?;
            let geometry = &working;
            match &mask {
                Some(m) => kernel.overlay(geometry, m, atlas_map::spatial::Overlay::Intersection),
                None => kernel.clip_by_rect(geometry, d.frame),
            }
            .map_err(error)
        };
        let mut add = |id: Id,
                       owner: &str,
                       kind: &str,
                       geometry: &Geometry,
                       pin: bool,
                       (dimensions, attributes): (Option<[f64; 2]>, Value)|
         -> io::Result<()> {
            if let Some(shape) = clip(geometry)? {
                features.push(
                        json!({"id":id,"owner":owner,"kind":kind,"geometry":shape,"pinned":pin,"dimensions":dimensions,"attributes":attributes}),
                    );
            }
            Ok(())
        };
        for m in &d.geology.land().map_err(error)?.land {
            add(
                m.id,
                ProcessId::LandmassTopology.owner(),
                "Landmass",
                &m.geometry,
                m.pinned,
                (None, Value::Null),
            )?;
        }
        for p in &d.geology.rock().map_err(error)?.provinces {
            add(
                p.id,
                ProcessId::GeologicalProvinces.owner(),
                &format!("{:?}", p.crust),
                &p.geometry,
                p.pinned,
                (None, Value::Null),
            )?;
        }
        for f in &d.geology.forms().map_err(error)?.forms {
            add(
                f.id,
                ProcessId::LandformDefinitions.owner(),
                f.kind.name(),
                &f.geometry(),
                f.pinned,
                (Some([f.height, f.width]), Value::Null),
            )?;
        }
        for (owner, f) in process_features(&d.geology) {
            add(
                f.id,
                owner,
                &f.kind,
                &f.geometry,
                false,
                (None, f.attributes),
            )?;
        }
        let corridors = preview_corridors(&d, clip)?;
        let s = &d.settings;
        let mut lineage: Vec<_> = d
            .geology
            .products
            .values()
            .map(|r| json!({"id":r.id,"origin":r.origin}))
            .collect();
        for revision in d.geology.terrain_revisions(&kernel).map_err(error)? {
            lineage.push(json!({"id": revision.id, "origin": revision.origin}));
        }
        let magic = d.geology.published_magic();
        for revision in d
            .geology
            .geographic_amendments(&kernel, magic.as_ref())
            .map_err(error)?
        {
            lineage.push(json!({"id": revision.id, "origin": revision.origin}));
        }
        let prior = d
            .prior
            .iter()
            .map(PriorEntry::checkpoint)
            .collect::<Vec<_>>();
        let result = json!({"published":published,"coverage":coverage,"corridors":corridors,"candidate":id,"prior":prior,"materialization":{"tiles":tiles,"sharedTiles":reused,"sampleBytes":sample_bytes},"bounds":d.frame,"width":grid.width,"height":grid.height,"heights":heights,"features":features,"lineage":lineage,"seed":s.seed,"controls":{"coasts":s.coasts,"structure":s.structure,"landforms":s.landforms,"roughness":s.roughness}});
        let mut result = result;
        result["processes"] = json!(d.stage().panels(&d.geology).map_err(error)?);
        result["stages"] = json!(d.stage().stages());
        result["geography"] = json!(s.geography);
        result["scale"] = json!(s.scale);
        result["latitudeBounds"] = json!(s.geography.map(|g| [
            g.latitude(world.bounds, d.frame.1),
            g.latitude(world.bounds, d.frame.3)
        ]));
        result["instructions"] = json!(edits::instructions(&d));
        self.drafts.insert(id, d);
        Ok(result)
    }
}
/// Build a new `Draft` from a hosted job specification (world, refinement, or adopt)
/// against an arbitrary ADR 0026 [`ByteStore`].
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct HostedJobInit {
    pub controls: Option<Controls>,
    pub local: Option<LocalScale>,
    pub centered_width: Option<f64>,
    pub framing: SelectionFraming,
    pub quality: Option<Quality>,
    pub adaptive: Option<u8>,
    pub geography: Option<Geography>,
    pub seed: Option<i32>,
    pub adopt: Option<MapRef>,
    pub frame: Option<Bounds>,
    pub map: Option<MapRef>,
    pub selection: Option<RegionSelection>,
}

/// Result of running one stage group on a hosted worker Lambda.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct HostedStageOutcome {
    pub published: MapRef,
    pub stage_through: usize,
    pub total_stages: usize,
    pub restore_ms: u64,
    pub compute_ms: u64,
    pub publish_ms: u64,
    pub committed: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl Draft {
    fn ensure_published_surface_with(
        &mut self,
        store: Arc<dyn atlas_generation_v2::store::ByteStore>,
    ) -> io::Result<()> {
        if self.published.is_none() {
            if let Some(key) = &self.surface_key {
                self.published = Some(storage::load_surface_with(store, key)?);
            }
        }
        Ok(())
    }

    fn materialize_surface(
        &mut self,
        store: Arc<dyn atlas_generation_v2::store::ByteStore>,
    ) -> io::Result<()> {
        self.geology.ensure_all_loaded().map_err(error)?;
        self.ensure_published_surface_with(store)?;
        let kernel = self.kernel()?;
        let grid = publication::output_grid(self.frame, &self.settings, self.parent.is_some());
        let fidelity = grid.pixel_span().into_iter().fold(f64::INFINITY, f64::min);
        let surface_fidelity = adaptive_surface_fidelity(self.frame, &self.settings, fidelity);
        if self
            .published
            .as_ref()
            .is_some_and(|s| (s.fidelity() - surface_fidelity).abs() > surface_fidelity * 0.01)
        {
            self.published = None;
        }
        let high = self.published.get_or_insert(
            Surface::new(
                self.frame,
                surface_fidelity,
                publication::tolerance(&self.settings, fidelity, 12.),
            )
            .map_err(error)?,
        );
        let result = self
            .geology
            .effective_terrain(&kernel)
            .map_err(error)?
            .evaluator(&kernel)
            .map_err(error)?
            .fill(high, self.frame, fidelity)
            .map_err(error);
        result
    }
}

/// Input bundle for [`run_hosted_stage_step`] keeping the call boundary concise.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct HostedStageInput<'a> {
    pub init: HostedJobInit,
    pub name: &'a str,
    pub previous: Option<&'a MapRef>,
    pub edit: Option<Edit>,
    pub requested_target: Option<usize>,
    pub job_id: Id,
    pub subject: &'a str,
    pub attempt: i32,
}

/// Execute exactly one stage group of a hosted generation job:
/// - Before the first published boundary (`previous` is `None`), builds the initial draft and
///   runs stage group `0` (geology + terrain).
/// - After a completed boundary (`previous` is `Some(prev)`), restores `prev` lazily from
///   `byte_store` and advances to `next_through = (prev.through + 1).min(target)`.
/// - Optionally applies a `Vary` edit when `edit` is supplied on an existing `map`.
/// - Writes ADR 0026 packs to `byte_store`, writes pending GIS layers + assets, and commits
///   atomically via `PostgresMaps::finish_for_job` (refusing canceled/superseded attempts).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn run_hosted_stage_step(
    db: &mut atlas_gis::postgres_maps::PostgresMaps,
    files: &MapFiles,
    byte_store: Arc<dyn atlas_generation_v2::store::ByteStore>,
    input: HostedStageInput<'_>,
) -> io::Result<HostedStageOutcome> {
    use std::time::Instant;

    if input.name.trim().is_empty() {
        return Err(error("Name this map"));
    }

    let t_restore = Instant::now();
    let (mut draft, resumed) = match input.previous {
        Some(prev_ref) => (storage::read_with(byte_store.clone(), prev_ref)?, true),
        None => (
            build_hosted_initial_draft(db, byte_store.clone(), input.init)?,
            false,
        ),
    };
    let restore_ms = t_restore.elapsed().as_millis() as u64;

    let total_stages = draft.stage().parent_stage_limit();
    let target_through = input
        .requested_target
        .map(|t| t.min(total_stages))
        .unwrap_or(total_stages);

    let t_compute = Instant::now();
    advance_hosted_draft(&mut draft, resumed, input.edit, target_through)?;
    let stage_through = draft.settings.through;
    let done = stage_through >= target_through;
    let compute_ms = t_compute.elapsed().as_millis() as u64;

    let t_publish = Instant::now();
    let (reference, committed) = commit_hosted_stage(
        db,
        files,
        byte_store,
        &mut draft,
        input.name,
        atlas_gis::postgres_maps::JobCommitGuard {
            job_id: input.job_id,
            subject: input.subject.to_owned(),
            attempt: input.attempt,
            stage_through: stage_through as i32,
            target_through: target_through as i32,
            done,
        },
    )?;
    let publish_ms = t_publish.elapsed().as_millis() as u64;

    Ok(HostedStageOutcome {
        published: reference,
        stage_through,
        total_stages: target_through,
        restore_ms,
        compute_ms,
        publish_ms,
        committed,
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn advance_hosted_draft(
    draft: &mut Draft,
    resumed: bool,
    edit: Option<Edit>,
    target_through: usize,
) -> io::Result<()> {
    if let Some(change) = edit {
        let prev_settings = draft.settings.clone();
        let prev_id = draft.geology.id;
        let prev_entry = draft.prior_entry();
        edits::apply(draft, change, &prev_settings)?;
        if prev_id != draft.geology.id {
            draft.prior.push(prev_entry);
        }
        return Ok(());
    }
    if !resumed && draft.geology.is_empty() {
        draft.settings.through = 0;
        return draft.regenerate(None);
    }
    draft.settings.through = (draft.settings.through + 1).min(target_through);
    draft.update_processes()
}

#[cfg(not(target_arch = "wasm32"))]
fn commit_hosted_stage(
    db: &mut atlas_gis::postgres_maps::PostgresMaps,
    files: &MapFiles,
    byte_store: Arc<dyn atlas_generation_v2::store::ByteStore>,
    draft: &mut Draft,
    name: &str,
    guard: atlas_gis::postgres_maps::JobCommitGuard,
) -> io::Result<(MapRef, bool)> {
    draft.materialize_surface(byte_store.clone())?;
    let reference = MapRef {
        map_id: draft.base.as_ref().map_or_else(new_id, |m| m.map_id),
        revision: new_id(),
    };
    storage::write_with(byte_store.as_ref(), &reference, draft)?;

    let mut scratch = publication::Scratch::default();
    if let Err(err) = publication::write_pending(db, files, draft, &mut scratch, &reference, name) {
        let _ = storage::remove_revision_with(byte_store.as_ref(), &reference);
        return Err(err);
    }

    match db.finish_for_job(&reference, &guard) {
        Ok(true) => Ok((reference, true)),
        Ok(false) => {
            let _ = atlas_map::Publisher::discard(db, &reference);
            let _ = storage::remove_revision_with(byte_store.as_ref(), &reference);
            Ok((reference, false))
        }
        Err(err) => {
            let _ = atlas_map::Publisher::discard(db, &reference);
            let _ = storage::remove_revision_with(byte_store.as_ref(), &reference);
            Err(err)
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn build_hosted_initial_draft(
    store: &dyn MapAccess,
    byte_store: Arc<dyn atlas_generation_v2::store::ByteStore>,
    mut init: HostedJobInit,
) -> io::Result<Draft> {
    let adaptive = Scale::validate_adaptive(init.adaptive).map_err(error)?;
    validate_hosted_init(&init)?;
    let mut draft = if let Some(r) = init.map.take() {
        open_hosted_existing(store, byte_store, r)?
    } else if let Some(selection) = init.selection.take() {
        build_hosted_refinement_draft(store, byte_store, selection, &init, adaptive)?
    } else {
        build_hosted_world_draft(&init, adaptive)?
    };
    if let Some(controls) = init.controls {
        if !draft.geology.is_empty() {
            return Err(error("Use a stage change to edit an existing map"));
        }
        controls.install(&mut draft.settings);
    }
    if let Some(source) = init.adopt {
        adopt_coasts(&mut draft, store, source)?;
    }
    Ok(draft)
}

#[cfg(not(target_arch = "wasm32"))]
fn validate_hosted_init(init: &HostedJobInit) -> io::Result<()> {
    if init.local.is_some() && init.selection.is_none()
        || init.centered_width.is_some() && init.local.is_none()
    {
        return Err(error("Choose a parent selection for local geology"));
    }
    let sources = [
        init.map.is_some(),
        init.selection.is_some(),
        init.adopt.is_some(),
    ]
    .into_iter()
    .filter(|v| *v)
    .count();
    if sources > 1 {
        return Err(error("Choose one geology source"));
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn open_hosted_existing(
    store: &dyn MapAccess,
    byte_store: Arc<dyn atlas_generation_v2::store::ByteStore>,
    r: MapRef,
) -> io::Result<Draft> {
    let map = store.open(&r)?;
    if map.real_scale.is_some_and(|grid| grid.edits > 0) {
        return Err(error("This local map has authored ground edits"));
    }
    let mut d = storage::read_with(byte_store, &r)?;
    d.base = Some(r);
    d.base_checkpoint = Some(d.geology.id);
    Ok(d)
}

#[cfg(not(target_arch = "wasm32"))]
fn build_hosted_refinement_draft(
    store: &dyn MapAccess,
    byte_store: Arc<dyn atlas_generation_v2::store::ByteStore>,
    mut selection: RegionSelection,
    init: &HostedJobInit,
    adaptive: Option<u8>,
) -> io::Result<Draft> {
    let parent = store.open(&selection.parent)?;
    if selection.space_id != parent.primary_space_id {
        return Err(error("Region belongs to another map space"));
    }
    let mut ancestor = storage::read_with(byte_store, &selection.parent)?;
    ancestor.update_processes()?;
    let local = child_local(ancestor.settings.local, init.local);
    let kernel = ancestor.kernel()?;
    let shape = selection_chart(
        &selection,
        &parent,
        &kernel,
        init.centered_width,
        local,
        init.framing,
    )?;
    let scale = child_scale(
        ancestor.settings.scale,
        kernel.area(&shape).map_err(error)?,
        selection.region_path.len(),
        init.quality,
        adaptive,
        local,
    );
    selection.geometry = atlas_map::regions::as_region(shape).map_err(error)?;
    let frame = kernel
        .bounds(&atlas_map::regions::as_geometry(&selection.geometry))
        .map_err(error)?;
    ancestor
        .geology
        .set_slice_bounds(atlas_generation_v2::store::ledger::refinement_slice_bounds(
            frame,
        ));
    ancestor.geology.ensure_all_loaded().map_err(error)?;
    Ok(Draft {
        viewer: false,
        frame,
        space: ancestor.space,
        world: ancestor.world,
        base: None,
        base_checkpoint: None,
        parent: Some(selection.parent),
        footprint: Some(selection.geometry),
        settings: Settings {
            processes: ancestor.stage().inherited_magic_settings().map_err(error)?,
            local,
            scale,
            geography: Some(ancestor.settings.geography.unwrap_or(Geography {
                cylindrical: false,
                ..Default::default()
            })),
            instructions: atlas_generation_v2::geology::Instructions {
                inherited: ancestor
                    .settings
                    .instructions
                    .inherited
                    .into_iter()
                    .chain(ancestor.settings.instructions.declarations)
                    .collect(),
                ..Default::default()
            },
            landforms: Controls::for_scale(local).landforms,
            seed: init.seed.unwrap_or(ancestor.settings.seed),
            ..Default::default()
        },
        ancestor: Some(Arc::new(ancestor.geology)),
        geology: Default::default(),
        prior: vec![],
        surface: None,
        published: None,
        surface_key: None,
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn build_hosted_world_draft(init: &HostedJobInit, adaptive: Option<u8>) -> io::Result<Draft> {
    let frame = init.frame.unwrap_or(Bounds(0., 0., 6_000_000., 3_000_000.));
    if !valid(frame) {
        return Err(error("Invalid world bounds"));
    }
    let geography = init.geography.unwrap_or_default();
    geography.validate().map_err(error)?;
    Ok(Draft {
        viewer: false,
        frame,
        space: new_id(),
        world: new_id(),
        base: None,
        base_checkpoint: None,
        parent: None,
        footprint: None,
        ancestor: None,
        settings: Settings {
            seed: init.seed.unwrap_or(42),
            geography: Some(geography),
            scale: Scale {
                quality: init.quality.unwrap_or_default(),
                level: 0,
                adaptive,
            },
            ..Default::default()
        },
        geology: Default::default(),
        prior: vec![],
        surface: None,
        published: None,
        surface_key: None,
    })
}

pub use storage::{copy_saved, delete_map};

/// Each later process's features as it made them, so one stage's contribution can be
/// inspected on its own before later stages amend it.
fn process_features(g: &Geology) -> Vec<(&str, atlas_generation_v2::stage::ProcessFeature)> {
    g.products
        .iter()
        .filter_map(|(owner, revision)| match &revision.value {
            atlas_generation_v2::geology::Product::Geography(outcome) => {
                Some((owner.as_str(), outcome))
            }
            _ => None,
        })
        .flat_map(|(owner, outcome)| outcome.features().into_iter().map(move |f| (owner, f)))
        .collect()
}

fn adopt_coasts(d: &mut Draft, store: &dyn MapAccess, source: MapRef) -> io::Result<()> {
    let map = store.open(&source)?;
    if map
        .real_scale
        .as_ref()
        .is_none_or(|s| s.kind != atlas_map::RealScaleKind::Authored)
        || !matches!(map.profile.as_str(), "world" | "region")
    {
        return Err(error("Choose an authored continental map"));
    }
    d.frame = map.bounds;
    if let Some(g) = &mut d.settings.geography {
        g.cylindrical = map.spaces[0].periodic_width.is_some();
    }
    d.settings.scale.level = map.region_scale.level;
    d.settings.instructions.adopted_region = map.profile == "region";
    d.footprint = Some(map.footprint);
    d.settings.instructions.adopted_coasts = Some(source.clone());
    let mut query = atlas_gis::map_store::FeatureQuery {
        space_id: map.primary_space_id,
        layer_ids: Some(vec![crate::authored_terrain::LAND_LAYER.into()]),
        ..Default::default()
    };
    loop {
        let page = store.features(&source, &query)?;
        for f in page.items {
            atlas_generation_v2::continents::polygons(&f.geometry).map_err(error)?;
            d.settings.instructions.land.push(Arc::new(
                atlas_generation_v2::continents::Landmass {
                    origin: Default::default(),
                    id: f.id,
                    geometry: f.geometry,
                    pinned: true,
                    reaches: Vec::new(),
                },
            ));
        }
        if page.next.is_none() {
            return Ok(());
        }
        query.cursor = page.next;
    }
}

fn preview_corridors(
    d: &Draft,
    clip: impl Fn(&Geometry) -> io::Result<Option<Geometry>>,
) -> io::Result<Vec<Geometry>> {
    let mut corridors = vec![];
    for p in &d.geology.rock().map_err(error)?.provinces {
        if p.corridors.edges.is_empty() {
            continue;
        }
        let trace = p.corridors.geometry();
        if let Some(shape) = clip(&trace)? {
            corridors.push(shape);
        }
    }
    for belt in &d.geology.rock().map_err(error)?.belts {
        if let Some(shape) = clip(&belt.geometry())? {
            corridors.push(shape);
        }
    }
    Ok(corridors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_map::regions::{as_region, rectangle};
    use atlas_map::spatial::Overlay;

    fn parent_map(bounds: Bounds) -> (atlas_map::MapDescriptor, Id) {
        let space_id = Id::from_name("surface");
        let parent = serde_json::from_value(json!({
            "reference": {"mapId": Id::from_name("parent"), "revision": Id::from_name("r1")},
            "worldId": Id::from_name("world"),
            "name": "Parent",
            "primarySpaceId": space_id,
            "profile": "region",
            "footprint": rectangle(bounds),
            "bounds": bounds,
            "parent": null,
            "state": "complete",
            "layers": [],
            "regionScale": {"level": 1, "nextArea": 1e8, "subdivision": 7, "minimumWidth": 100.0, "enabled": true},
            "spaces": [{
                "id": space_id,
                "parentSpaceId": null,
                "bounds": bounds,
                "metresPerUnit": 1.0,
                "precision": 0.01,
                "periodicWidth": null,
                "frame": {"origin": [0, 0, 0], "rotation": 0, "floor": null}
            }]
        }))
        .unwrap();
        (parent, space_id)
    }

    #[test]
    fn city_selection_includes_countryside_by_default_and_allows_tight_outline_opt_out() {
        let (parent, space_id) = parent_map(Bounds(0., 0., 50_000., 50_000.));
        let kernel = NativeGeos::new(0.01).unwrap();
        // A 2.4 × 2.4 km settlement envelope selected as a polygon feature.
        let city_poly = rectangle(Bounds(20_000., 20_000., 22_400., 22_400.));
        let selection = RegionSelection {
            parent: parent.reference.clone(),
            space_id,
            geometry: as_region(city_poly.clone()).unwrap(),
            feature_ids: vec![Id::from_name("oswich")],
            region_path: vec![],
        };

        let auto_frame = selection_chart(
            &selection,
            &parent,
            &kernel,
            None,
            Some(LocalScale::City),
            SelectionFraming::Auto,
        )
        .unwrap();
        let auto_area = kernel.area(&auto_frame).unwrap();
        let city_area = kernel.area(&city_poly).unwrap();
        assert!(
            auto_area > city_area * 3.0,
            "default city framing must include generous surrounding countryside: city={city_area}, auto={auto_area}"
        );

        let tight = selection_chart(
            &selection,
            &parent,
            &kernel,
            None,
            Some(LocalScale::City),
            SelectionFraming::Outline,
        )
        .unwrap();
        let tight_area = kernel.area(&tight).unwrap();
        assert!(
            (tight_area - city_area).abs() < 10.0,
            "explicit Outline framing must opt out of countryside expansion: city={city_area}, tight={tight_area}"
        );

        // Interior holes in any selection are always filled.
        let donut = kernel
            .overlay(
                &rectangle(Bounds(10_000., 10_000., 16_000., 16_000.)),
                &rectangle(Bounds(12_000., 12_000., 14_000., 14_000.)),
                Overlay::Difference,
            )
            .unwrap()
            .unwrap();
        let donut_sel = RegionSelection {
            geometry: as_region(donut).unwrap(),
            feature_ids: vec![],
            ..selection
        };
        let framed = selection_chart(
            &donut_sel,
            &parent,
            &kernel,
            None,
            None,
            SelectionFraming::Outline,
        )
        .unwrap();
        assert!(
            (kernel.area(&framed).unwrap() - 36_000_000.0).abs() < 10.0,
            "selection_chart must never emit interior holes"
        );
    }
}
