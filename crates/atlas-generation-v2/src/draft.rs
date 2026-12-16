//! A single packed generation draft. Python selects inputs, edit plans and publication boundaries.
mod checkpoint;
mod edits;
mod features;
use crate::store::ledger;
use crate::store::ByteStore;
use crate::{
    continents::CoastControls,
    elevation::HeightAnchor,
    geology::{amend_form, parent_reads_of, Geology, LocalScale, Settings, Stage},
    intent::GeographicIntent,
    landforms::FormControls,
    processes::ProcessId,
    scale::{Geography, Quality, Scale},
    spatial::{contains as contains_point, valid, Point},
    structure::StructureControls,
    surface::Surface,
};
use atlas_catalogue::Closed as _;
use atlas_map::{
    spatial::SpatialKernel, Bounds, Geometry, Id, MapRef, RegionGeometry, RegionSelection,
};
pub use features::Vectors;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, io, sync::Arc};

/// The published facts needed to frame a selection or adopt authored outlines.
/// Terrain and process products come exclusively from the private generation store.
pub struct GenerationFrame {
    pub space_id: Id,
    pub precision: f64,
    pub periodic_width: Option<f64>,
    pub bounds: Bounds,
    pub space_bounds: Bounds,
    pub footprint: RegionGeometry,
    pub level: u32,
    pub profile: String,
}

fn error(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}
fn precision(frame: Bounds) -> f64 {
    ((frame.2 - frame.0).max(frame.3 - frame.1) / 1e9).max(1e-6)
}
fn adaptive_surface_fidelity(frame: Bounds, settings: &Settings, pixel_fidelity: f64) -> f64 {
    if settings.geography.is_none() {
        return pixel_fidelity;
    }
    let measures = settings.scale.measures(frame, settings.local);
    if measures.adaptive > 1 {
        measures.step_m.max(pixel_fidelity)
    } else {
        pixel_fidelity
    }
}

#[derive(Clone, Copy)]
pub struct Planner<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub geology: crate::geology::Planner,
    pub geography: crate::geography::batch::Planner,
}
#[derive(Clone)]
pub(super) enum PriorEntry {
    InMemory(Arc<(Geology, Settings, BTreeMap<String, Id>)>),
    Stored(crate::store::PriorRef),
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
// Arconis: docs/architecture/subsystems.arconis#item=j_run
pub struct Draft {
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
    parent_inputs: BTreeMap<String, Id>,
    prior: Vec<PriorEntry>,
    surface: Option<Surface>,
    published: Option<Surface>,
    surface_key: Option<String>,
}
impl Draft {
    /// Each parent product this map's own processes read, with the processes that read it.
    fn parent_reads(&self) -> BTreeMap<ProcessId, Vec<ProcessId>> {
        let mut reads = BTreeMap::<_, Vec<_>>::new();
        for &owner in ProcessId::ALL {
            if self.geology.has_product(owner) {
                for read in parent_reads_of(owner, self.settings.local) {
                    reads.entry(read).or_default().push(owner);
                }
            }
        }
        reads
    }
    /// Record which version of each parent product this map was made from. A product keeps its
    /// earlier mark until every process that read it has read it again.
    fn sync_parent_inputs(&mut self, previous: &Geology) {
        let Some(ancestor) = self.ancestor.clone() else {
            self.parent_inputs.clear();
            return;
        };
        let reads = self.parent_reads();
        for (read, readers) in &reads {
            let remade = |&owner| previous.revision_id(owner) != self.geology.revision_id(owner);
            if !readers.iter().all(remade) {
                continue;
            }
            match ancestor.revision_id(*read) {
                Some(id) => self.parent_inputs.insert(read.owner().to_owned(), id),
                None => self.parent_inputs.remove(read.owner()),
            };
        }
        self.parent_inputs
            .retain(|owner, _| reads.keys().any(|read| read.owner() == owner));
    }
    /// The parent products that differ from what this map was made from: changed, withdrawn, or
    /// made since. [`Edit::RefreshParent`] redraws what reads them.
    fn stale_parent_owners(&self) -> Vec<ProcessId> {
        let Some(ancestor) = self.ancestor.as_ref() else {
            return Vec::new();
        };
        self.parent_reads()
            .into_keys()
            .filter(|read| {
                ancestor.revision_id(*read) != self.parent_inputs.get(read.owner()).copied()
            })
            .collect()
    }
    fn prepare_parent_for_geology(&mut self) -> io::Result<()> {
        let local = self.settings.local;
        if let Some(anc) = self.ancestor.as_mut() {
            let anc = Arc::make_mut(anc);
            for owner in ProcessId::GEOLOGY {
                for dep in parent_reads_of(owner, local) {
                    anc.ensure_loaded(dep).map_err(error)?;
                }
            }
        }
        Ok(())
    }
    fn prepare_parent_for_processes(&mut self, planner: Planner) -> io::Result<()> {
        if self.ancestor.is_none() {
            return Ok(());
        }
        let local = self.settings.local;
        if matches!(local, Some(LocalScale::Street { .. })) {
            if let Some(anc) = self.ancestor.as_mut() {
                Arc::make_mut(anc)
                    .ensure_loaded(ProcessId::CityLayout)
                    .map_err(error)?;
            }
        }
        if self.settings.through == 0 {
            return Ok(());
        }
        let kernel = planner.kernel;
        let dirty = self
            .stage()
            .dirty_process_owners(kernel, &self.geology, planner.geography)
            .map_err(error)?;
        if let Some(anc) = self.ancestor.as_mut() {
            let anc = Arc::make_mut(anc);
            for owner in dirty {
                for dep in parent_reads_of(owner, local) {
                    anc.ensure_loaded(dep).map_err(error)?;
                }
            }
        }
        Ok(())
    }
    fn prior_entry(&self) -> PriorEntry {
        match (&self.base, self.base_checkpoint) {
            (Some(reference), Some(saved)) if saved == self.geology.id => {
                PriorEntry::Stored(crate::store::PriorRef {
                    checkpoint: self.geology.id,
                    reference: reference.clone(),
                })
            }
            _ => PriorEntry::InMemory(Arc::new((
                self.geology.clone(),
                self.settings.clone(),
                self.parent_inputs.clone(),
            ))),
        }
    }
    fn ensure_published_surface(&mut self, root: Arc<dyn ByteStore>) -> io::Result<()> {
        if self.published.is_none() {
            if let Some(key) = &self.surface_key {
                self.published =
                    Some(ledger::load_surface(root, key.clone(), None).map_err(error)?);
            }
        }
        Ok(())
    }
    pub fn restore_prior(
        &mut self,
        checkpoint: Id,
        root: Arc<dyn ByteStore>,
        planner: Planner,
    ) -> io::Result<()> {
        let i = self
            .prior
            .iter()
            .position(|v| v.checkpoint() == checkpoint)
            .ok_or_else(|| error("Unknown earlier checkpoint"))?;
        match self.prior[i].clone() {
            PriorEntry::InMemory(snap) => {
                (self.geology, self.settings, self.parent_inputs) = (*snap).clone();
                self.surface_key = None;
            }
            PriorEntry::Stored(prior_ref) => {
                let m = ledger::read_manifest(root.clone(), &prior_ref.reference).map_err(error)?;
                self.geology = ledger::open_lazy_geology(root, &m, None);
                self.settings = m.settings;
                self.parent_inputs = m.parent_inputs;
                self.surface_key = m.surface;
            }
        }
        self.prior.truncate(i);
        self.base_checkpoint = None;
        self.surface = None;
        self.published = None;
        self.update_processes(planner)
    }
    fn stage(&self) -> Stage<'_> {
        Stage {
            frame: self.frame,
            footprint: self.footprint.as_ref(),
            parent: self.ancestor.as_deref(),
            settings: &self.settings,
        }
    }
    fn update_processes(&mut self, planner: Planner) -> io::Result<()> {
        self.prepare_parent_for_processes(planner)?;
        let previous = self.geology.clone();
        let mut candidate = self.geology.branch();
        self.stage()
            .generate_processes(planner.kernel, &mut candidate, planner.geography)
            .map_err(error)?;
        self.geology.accept(candidate).map_err(error)?;
        self.sync_parent_inputs(&previous);
        self.invalidate_earthworks(&previous, planner.kernel)
    }
    fn invalidate_earthworks(
        &mut self,
        previous: &Geology,
        k: &dyn SpatialKernel,
    ) -> io::Result<()> {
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
    pub fn precision(&self) -> f64 {
        precision(self.frame)
    }
    fn regenerate(
        &mut self,
        previous_settings: Option<&Settings>,
        planner: Planner,
    ) -> io::Result<()> {
        self.prepare_parent_for_geology()?;
        let previous = self.geology.clone();
        let stage = self.stage();
        let kernel = planner.kernel;
        let mut next = stage
            .generate(kernel, &self.geology, previous_settings, planner.geology)
            .map_err(error)?;
        if self.geology.revision_id(ProcessId::Elevation)
            != next.checkpoint.revision_id(ProcessId::Elevation)
        {
            self.surface = None;
            self.published = None;
            self.surface_key = None;
        }
        self.prepare_parent_for_processes(planner)?;
        self.stage()
            .generate_processes(kernel, &mut next, planner.geography)
            .map_err(error)?;
        self.geology.accept(next).map_err(error)?;
        self.sync_parent_inputs(&previous);
        self.invalidate_earthworks(&previous, planner.kernel)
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

#[derive(Clone, Serialize, Deserialize)]
pub struct Controls {
    coasts: CoastControls,
    structure: StructureControls,
    landforms: FormControls,
    roughness: f64,
}
impl Controls {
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
        id: Id,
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
fn selection_chart(
    selection: &RegionSelection,
    parent: &GenerationFrame,
    k: &dyn SpatialKernel,
    centered_width: Option<f64>,
    local: Option<LocalScale>,
    framing: SelectionFraming,
) -> io::Result<Geometry> {
    use atlas_publication::features::chart::{working, Chart};
    if selection.space_id != parent.space_id {
        return Err(error("Region belongs to another map space"));
    }
    let domain = atlas_map::regions::as_geometry(&parent.footprint);
    let chart = Chart {
        domain: &domain,
        bounds: parent.space_bounds,
        cylindrical: parent.periodic_width.is_some(),
    };
    let shape = atlas_map::regions::as_geometry(&selection.geometry);
    let shape = if chart.cylindrical {
        let b = k.bounds(&shape).map_err(error)?;
        if b.1 < parent.space_bounds.1
            || b.3 > parent.space_bounds.3
            || b.2 - b.0 > parent.space_bounds.2 - parent.space_bounds.0 + parent.precision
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
        let mask = working(&domain, frame, parent.periodic_width, k).map_err(error)?;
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
    let framed = working(&shape, bounds, parent.periodic_width, k).map_err(error)?;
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

/// Packed line parts. Each row indexes a reach, its downstream reach (or -1),
/// and a half-open slice of vertices in the original flow direction.
#[derive(Default)]
pub struct RiverPaths {
    pub parts: Vec<[i64; 4]>,
    pub points: Vec<Point>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    frame: Option<Bounds>,
    local: Option<LocalScale>,
    quality: Option<Quality>,
    adaptive: Option<u8>,
    centered_width: Option<f64>,
    #[serde(default)]
    framing: SelectionFraming,
    geography: Option<Geography>,
    controls: Option<Controls>,
    seed: Option<i32>,
    selection: Option<RegionSelection>,
    adopt: Option<MapRef>,
    map: Option<MapRef>,
    parent: Option<MapRef>,
    #[serde(default)]
    copy: bool,
    world: Option<Id>,
    space: Option<Id>,
}
impl Source {
    pub fn estimate<K: SpatialKernel>(
        self,
        input: Option<GenerationFrame>,
        root: Arc<dyn ByteStore>,
        kernel: fn(f64) -> Result<K, String>,
    ) -> io::Result<Value> {
        let Self {
            frame,
            local,
            quality,
            adaptive,
            centered_width,
            framing,
            selection,
            adopt,
            ..
        } = self;
        let adaptive = Scale::validate_adaptive(adaptive).map_err(error)?;
        let (scale, area, bounds, local) = if let Some(selection) = selection.as_ref() {
            let parent = input
                .as_ref()
                .ok_or_else(|| error("Missing parent frame"))?;
            let kernel = kernel(parent.precision).map_err(error)?;
            let (prior, parent_local) = {
                let m = ledger::read_manifest(root, &selection.parent).map_err(error)?;
                (m.settings.scale, m.settings.local)
            };
            let local = child_local(parent_local, local);
            let shape =
                selection_chart(selection, parent, &kernel, centered_width, local, framing)?;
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
        } else if adopt.is_some() {
            let map = input.ok_or_else(|| error("Missing adopted frame"))?;
            let kernel = kernel(map.precision).map_err(error)?;
            let area = kernel
                .area(&atlas_map::regions::as_geometry(&map.footprint))
                .map_err(error)?;
            (
                Scale {
                    quality: quality.unwrap_or_default(),
                    level: map.level,
                    adaptive,
                },
                area,
                map.bounds,
                local,
            )
        } else {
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
        };
        let measure = scale.measures(bounds, local);
        let spacing = measure.step_m;
        let cell_area = spacing.powi(2);
        Ok(json!({
            "quality": scale.quality,
            "level": scale.level,
            "spacing": spacing,
            "adaptive": measure.adaptive,
            "finestSpacing": measure.finest_step_m(),
            "cellArea": cell_area,
            "cells": (area / cell_area).ceil(),
        }))
    }

    pub fn open<K: SpatialKernel>(
        self,
        input: Option<GenerationFrame>,
        root: Arc<dyn ByteStore>,
        kernel: fn(f64) -> Result<K, String>,
        child: fn(
            &crate::geography::batch::Settings,
        ) -> Result<crate::geography::batch::Settings, String>,
    ) -> io::Result<Draft> {
        let Self {
            frame,
            local,
            quality,
            adaptive,
            centered_width,
            framing,
            selection,
            adopt,
            world,
            space,
            seed,
            controls,
            geography,
            map,
            parent,
            copy,
        } = self;
        let adaptive = Scale::validate_adaptive(adaptive).map_err(error)?;
        let mut draft = if let Some(r) = map {
            let mut d = checkpoint::open(root, &r, parent.as_ref())?;
            if copy {
                d.base = None;
                d.base_checkpoint = None;
            }
            d
        } else if let Some(mut selection) = selection {
            let parent = input
                .as_ref()
                .ok_or_else(|| error("Missing parent frame"))?;
            // Read only the living parent's compact manifest; slices load lazily on Compute.
            let ancestor_manifest =
                ledger::read_manifest(root.clone(), &selection.parent).map_err(error)?;
            let local = child_local(ancestor_manifest.settings.local, local);
            let kernel = kernel(precision(ancestor_manifest.frame)).map_err(error)?;
            let shape =
                selection_chart(&selection, parent, &kernel, centered_width, local, framing)?;
            let scale = child_scale(
                ancestor_manifest.settings.scale,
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

            let ancestor_geology = ledger::open_lazy_geology(
                root,
                &ancestor_manifest,
                Some(ledger::refinement_slice_bounds(frame)),
            );
            Draft {
                frame,
                space: ancestor_manifest.space,
                world: ancestor_manifest.world,
                base: None,
                base_checkpoint: None,
                parent: Some(selection.parent),
                footprint: Some(selection.geometry),
                settings: Settings {
                    processes: child(&ancestor_manifest.settings.processes).map_err(error)?,
                    local,
                    scale,
                    geography: Some(ancestor_manifest.settings.geography.unwrap_or(Geography {
                        cylindrical: false,
                        ..Default::default()
                    })),
                    instructions: crate::geology::Instructions {
                        inherited: ancestor_manifest
                            .settings
                            .instructions
                            .inherited
                            .into_iter()
                            .chain(ancestor_manifest.settings.instructions.declarations)
                            .collect(),
                        ..Default::default()
                    },
                    landforms: if local.is_some() {
                        FormControls {
                            prominence: 4.,
                            ..Settings::default().landforms
                        }
                    } else {
                        Settings::default().landforms
                    },
                    seed: seed.unwrap_or(ancestor_manifest.settings.seed),
                    ..Default::default()
                },
                ancestor: Some(Arc::new(ancestor_geology)),
                geology: Default::default(),
                parent_inputs: BTreeMap::new(),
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
                frame,
                space: space.ok_or_else(|| error("Missing map space"))?,
                world: world.ok_or_else(|| error("Missing world"))?,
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
                parent_inputs: BTreeMap::new(),
                prior: vec![],
                surface: None,
                published: None,
                surface_key: None,
            }
        };
        if let Some(controls) = controls {
            if !draft.geology.is_empty() {
                return Err(error("Use a stage change to edit an existing map"));
            }
            controls.install(&mut draft.settings);
        }
        if let Some(source) = adopt {
            let map = input.ok_or_else(|| error("Missing adopted frame"))?;
            draft.frame = map.bounds;
            if let Some(g) = &mut draft.settings.geography {
                g.cylindrical = map.periodic_width.is_some();
            }
            draft.settings.scale.level = map.level;
            draft.settings.instructions.adopted_region = map.profile == "region";
            draft.footprint = Some(map.footprint);
            draft.settings.instructions.adopted_coasts = Some(source);
        }

        Ok(draft)
    }
}

/// A resolved plan specifies the exact products to withdraw or reroll.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    through: usize,
    withdraw: Option<ProcessId>,
    rolls: Vec<ProcessId>,
    controls: Option<(ProcessId, Value)>,
    edit: Option<Edit>,
    refresh: bool,
}
impl Draft {
    /// Install one spatial-query page of pinned, authored coastlines.
    pub fn adopt(&mut self, coasts: Vec<(Id, Geometry)>) -> io::Result<()> {
        if self.settings.instructions.adopted_coasts.is_none() || !self.geology.is_empty() {
            return Err(error("Expected a new draft with authored coasts"));
        }
        for (id, geometry) in coasts {
            crate::continents::polygons(&geometry).map_err(error)?;
            self.settings
                .instructions
                .land
                .push(Arc::new(crate::continents::Landmass {
                    origin: Default::default(),
                    id,
                    geometry,
                    pinned: true,
                    reaches: Vec::new(),
                }));
        }
        Ok(())
    }
    pub fn frame(&self) -> Bounds {
        self.frame
    }
    pub fn settings(&self) -> &Settings {
        &self.settings
    }
    pub fn geology(&self) -> &Geology {
        &self.geology
    }
    pub fn footprint(&self) -> Option<&RegionGeometry> {
        self.footprint.as_ref()
    }
    pub fn wraps(&self) -> bool {
        self.parent.is_none()
            && self.settings.local.is_none()
            && !self.settings.instructions.adopted_region
            && self.settings.geography.is_some_and(|g| g.cylindrical)
    }
    pub fn info(&self) -> io::Result<Value> {
        let active: Vec<_> = self
            .stage()
            .panels(&self.geology)
            .map_err(error)?
            .into_iter()
            .map(|p| p.owner)
            .collect();
        Ok(
            json!({"empty":self.geology.is_empty(),"through":self.settings.through,"active":active,"base":self.base,"parent":self.parent}),
        )
    }
    pub fn compute(&mut self, through: usize, planner: Planner) -> io::Result<()> {
        let previous = self.settings.through;
        self.settings.through = through;
        if self.geology.is_empty() {
            self.regenerate(None, planner)
        } else if previous != through {
            self.update_processes(planner)
        } else {
            Ok(())
        }
    }
    pub fn instruction_owners(&self, edit: Edit) -> Vec<ProcessId> {
        match edit {
            Edit::Declare { instructions } => {
                instructions.iter().map(|i| i.outcome.owner()).collect()
            }
            Edit::Forget { instruction } => self
                .settings
                .instructions
                .declarations
                .iter()
                .filter(|i| i.id == instruction)
                .map(|i| i.outcome.owner())
                .collect(),
            _ => vec![],
        }
    }
    pub fn rebase(
        &mut self,
        root: Arc<dyn ByteStore>,
        parent: MapRef,
    ) -> io::Result<Option<ProcessId>> {
        if self.parent.as_ref().map(|p| p.map_id) != Some(parent.map_id) {
            return Err(error("Parent map mismatch"));
        }
        self.ancestor = Some(Arc::new(checkpoint::open_parent_lazy(
            root, &parent, self.frame,
        )?));
        self.parent = Some(parent);
        let stale = self.stale_parent_owners();
        Ok(ProcessId::ALL.iter().copied().find(|&owner| {
            self.geology.has_product(owner)
                && parent_reads_of(owner, self.settings.local)
                    .iter()
                    .any(|dep| stale.contains(dep))
        }))
    }
    pub fn change(&mut self, plan: Change, planner: Planner) -> io::Result<()> {
        let previous = self.prior_entry();
        let settings = self.settings.clone();
        self.settings.through = plan.through;
        edits::apply(self, plan, &settings, planner)?;
        if self.geology.id != previous.checkpoint() {
            self.prior.push(previous);
        }
        Ok(())
    }
    pub fn pack(&self, store: &dyn ByteStore, r: &MapRef) -> io::Result<()> {
        checkpoint::write_with(store, r, self)
    }
    pub fn published(&mut self, r: MapRef) {
        self.base = Some(r);
        self.base_checkpoint = Some(self.geology.id);
        self.prior
            .drain(..self.prior.len().saturating_sub(ledger::MAX_PRIOR_REVISIONS));
    }
    pub fn heights(
        &self,
        kernel: &dyn SpatialKernel,
        points: &[Point],
        fidelity: f64,
    ) -> io::Result<Vec<f64>> {
        let draft = self;
        if draft.geology.is_empty() {
            return Err(error("Compute the draft before sampling terrain"));
        }
        if !fidelity.is_finite()
            || fidelity < 0.
            || points.iter().any(|&p| !contains_point(draft.frame, p))
        {
            return Err(error("Invalid fidelity or point outside the draft"));
        }

        let terrain = draft.geology.effective_terrain(kernel).map_err(error)?;
        let evaluator = terrain.evaluator(kernel).map_err(error)?;
        points
            .iter()
            .map(|&p| evaluator.height(p, fidelity).map_err(error))
            .collect()
    }
    /// Original hydrology product, before downstream amendments.
    pub fn river_paths(&self) -> io::Result<Option<RiverPaths>> {
        use crate::{
            geography::Owned,
            hydrology::WaterNetwork,
            spatial::{trace_paths, xy},
        };
        let Some(water) = WaterNetwork::get(&self.geology) else {
            return Ok(None);
        };
        let ids: BTreeMap<_, _> = water
            .reaches
            .iter()
            .enumerate()
            .map(|(i, r)| (r.id, i as i64))
            .collect();
        let mut paths = RiverPaths::default();
        for (i, r) in water.reaches.iter().enumerate() {
            let next = r
                .downstream
                .and_then(|d| ids.get(&d).copied())
                .unwrap_or(-1);
            for line in trace_paths(&r.geometry) {
                let start = paths.points.len() as i64;
                paths.points.extend(line.into_iter().map(xy));
                paths
                    .parts
                    .push([i as i64, next, start, paths.points.len() as i64]);
            }
        }
        Ok(Some(paths))
    }

    /// Native climate samples in degrees Celsius and millimetres per year.
    pub fn climate_at(&self, points: &[Point]) -> io::Result<Option<Vec<[f64; 2]>>> {
        use crate::{
            climate::{Moisture, Thermal},
            geography::Owned,
        };
        let draft = self;
        let (Some(t), Some(m)) = (Thermal::get(&draft.geology), Moisture::get(&draft.geology))
        else {
            return Ok(None);
        };
        let values = points
            .iter()
            .map(|&p| {
                let missing = || error("Point outside climate field");
                if !contains_point(draft.frame, p) {
                    return Err(missing());
                }
                Ok([
                    t.sample(p).ok_or_else(missing)?.mean_c,
                    m.sample(p).ok_or_else(missing)?.annual_mm,
                ])
            })
            .collect::<io::Result<_>>()?;
        Ok(Some(values))
    }

    pub fn surface(&self, full: bool) -> io::Result<&Surface> {
        if full {
            self.published.as_ref()
        } else {
            self.surface.as_ref()
        }
        .ok_or_else(|| error("Missing prepared surface"))
    }
    pub fn prepare(
        &mut self,
        root: Arc<dyn ByteStore>,
        kernel: &dyn SpatialKernel,
        full: bool,
        fidelity: f64,
    ) -> io::Result<()> {
        self.geology.ensure_all_loaded().map_err(error)?;
        if full {
            self.ensure_published_surface(root)?;
        }
        let d = self;
        let tolerance = if d.settings.local.is_some() {
            (fidelity * 0.05).min(0.15)
        } else if full {
            12.
        } else {
            20.
        };
        let surface_fidelity = if full {
            adaptive_surface_fidelity(d.frame, &d.settings, fidelity)
        } else {
            fidelity
        };
        let target = if full {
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
        let surface = target
            .get_or_insert(Surface::new(d.frame, surface_fidelity, tolerance).map_err(error)?);
        let terrain = d.geology.effective_terrain(kernel).map_err(error)?;
        let evaluator = terrain.evaluator(kernel).map_err(error)?;
        evaluator.fill(surface, d.frame, fidelity).map_err(error)?;

        Ok(())
    }
    pub fn preview(&self, kernel: &dyn SpatialKernel, full: bool) -> io::Result<Value> {
        let d = self;
        let (tiles, reused, sample_bytes) = self.surface(full)?.storage();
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
                chart.geometry(geometry, kernel)
            } else {
                atlas_publication::features::chart::working(
                    geometry,
                    d.frame,
                    world.width(),
                    kernel,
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
        let corridors = preview_corridors(d, clip)?;
        let s = &d.settings;
        let mut lineage: Vec<_> = d
            .geology
            .products
            .values()
            .map(|r| json!({"id":r.id,"origin":r.origin}))
            .collect();
        for revision in d.geology.terrain_revisions(kernel).map_err(error)? {
            lineage.push(json!({"id": revision.id, "origin": revision.origin}));
        }
        let magic = d.geology.published_magic();
        for revision in d
            .geology
            .geographic_amendments(kernel, magic.as_ref())
            .map_err(error)?
        {
            lineage.push(json!({"id": revision.id, "origin": revision.origin}));
        }
        let prior = d
            .prior
            .iter()
            .map(PriorEntry::checkpoint)
            .collect::<Vec<_>>();
        let result = json!({"corridors":corridors,"prior":prior,"materialization":{"tiles":tiles,"sharedTiles":reused,"sampleBytes":sample_bytes},"bounds":d.frame,"features":features,"lineage":lineage,"seed":s.seed,"controls":{"coasts":s.coasts,"structure":s.structure,"landforms":s.landforms,"roughness":s.roughness}});
        let mut result = result;
        result["processes"] = json!(d.stage().panels(&d.geology).map_err(error)?);
        result["geography"] = json!(s.geography);
        result["scale"] = json!(s.scale);
        result["latitudeBounds"] = json!(s.geography.map(|g| [
            g.latitude(world.bounds, d.frame.1),
            g.latitude(world.bounds, d.frame.3)
        ]));
        result["instructions"] = json!(edits::instructions(d));
        result["parentChanges"] = json!(d
            .stale_parent_owners()
            .into_iter()
            .map(|p| json!({"owner": p.owner(), "name": p.item().entry.name}))
            .collect::<Vec<_>>());
        Ok(result)
    }
}

/// Each later process's features as it made them, so one stage's contribution can be
/// inspected on its own before later stages amend it.
fn process_features(g: &Geology) -> Vec<(&str, crate::stage::ProcessFeature)> {
    g.products
        .iter()
        .filter_map(|(owner, revision)| match &revision.value {
            crate::geology::Product::Geography(outcome) => Some((owner.as_str(), outcome)),
            _ => None,
        })
        .flat_map(|(owner, outcome)| outcome.features().into_iter().map(move |f| (owner, f)))
        .collect()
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
    use atlas_spatial::geometry::NativeGeos;

    fn parent_map(bounds: Bounds) -> (GenerationFrame, Id) {
        let space_id = Id::from_name("surface");
        let parent = GenerationFrame {
            space_id,
            precision: 0.01,
            periodic_width: None,
            bounds,
            space_bounds: bounds,
            footprint: as_region(rectangle(bounds)).unwrap(),
            level: 1,
            profile: "region".into(),
        };
        (parent, space_id)
    }

    #[test]
    fn city_selection_includes_countryside_by_default_and_allows_tight_outline_opt_out() {
        let (parent, space_id) = parent_map(Bounds(0., 0., 50_000., 50_000.));
        let kernel = NativeGeos::new(0.01).unwrap();
        // A 2.4 × 2.4 km settlement envelope selected as a polygon feature.
        let city_poly = rectangle(Bounds(20_000., 20_000., 22_400., 22_400.));
        let selection = RegionSelection {
            parent: MapRef {
                map_id: Id::from_name("parent"),
                revision: Id::from_name("r1"),
            },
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

    #[test]
    fn opening_depth_two_child_reads_zero_grandparent_manifests_or_unrelated_parent_packs() {
        use crate::{
            geography::{Outcome, Owned},
            past::{Episode, EpisodeKind, WorldPast},
            stage::{Change, Origin, Revision},
            store::{
                ledger::{self, RevisionManifest},
                MemoryStore,
            },
        };
        use std::sync::Mutex;

        struct RecordingStore {
            inner: Arc<MemoryStore>,
            reads: Mutex<Vec<String>>,
        }
        impl ByteStore for RecordingStore {
            fn put(&self, key: &str, bytes: &[u8]) -> Result<(), String> {
                self.inner.put(key, bytes)
            }
            fn get_range(&self, key: &str, offset: u64, len: usize) -> Result<Vec<u8>, String> {
                self.reads.lock().unwrap().push(key.to_owned());
                self.inner.get_range(key, offset, len)
            }
            fn exists(&self, key: &str) -> Result<bool, String> {
                self.inner.exists(key)
            }
            fn delete(&self, key: &str) -> Result<(), String> {
                self.inner.delete(key)
            }
            fn list_prefix(&self, prefix: &str) -> Result<Vec<String>, String> {
                self.inner.list_prefix(prefix)
            }
        }

        let store = Arc::new(RecordingStore {
            inner: MemoryStore::new(),
            reads: Mutex::new(Vec::new()),
        });
        let make_geo = |seed: u64| {
            let mut g = Geology::default();
            let mut cand = g.branch();
            let past = WorldPast {
                episodes: vec![Episode {
                    kind: EpisodeKind::Pluvial,
                    age_years: 10_000.0 + seed as f64,
                    summer_cooling_c: 1.0,
                    rain: 1.2,
                    sea_level_m: -10.0,
                }],
            };
            let rev = Revision::create(
                Origin {
                    notices: Default::default(),
                    owner: WorldPast::ID.owner().into(),
                    producer: WorldPast::ID.owner().into(),
                    strategy: "world".into(),
                    seed,
                    instructions: Id::NIL,
                    inputs: vec![],
                    base: None,
                    cause: None,
                    change: Change::Whole,
                },
                crate::geology::Product::Geography(Arc::new(Outcome::Past(past))),
            )
            .unwrap();
            cand.install(vec![rev], |_| Ok(())).unwrap();
            g.accept(cand).unwrap();
            g
        };

        let world_ref = MapRef {
            map_id: Id::from_name("world-gp"),
            revision: Id::from_name("w-r1"),
        };
        let country_ref = MapRef {
            map_id: Id::from_name("country-p"),
            revision: Id::from_name("c-r1"),
        };
        let province_ref = MapRef {
            map_id: Id::from_name("province-c"),
            revision: Id::from_name("p-r1"),
        };

        for (r, parent, frame, seed) in [
            (&world_ref, None, Bounds(0., 0., 6_000_000., 3_000_000.), 1),
            (
                &country_ref,
                Some(world_ref.map_id),
                Bounds(1_000_000., 1_000_000., 1_600_000., 1_600_000.),
                2,
            ),
            (
                &province_ref,
                Some(country_ref.map_id),
                Bounds(1_200_000., 1_200_000., 1_300_000., 1_300_000.),
                3,
            ),
        ] {
            let g = make_geo(seed);
            let products = ledger::write_geology_products(store.as_ref(), r.map_id, &g).unwrap();
            let m = RevisionManifest {
                frame,
                space: Id::from_name("space"),
                world: world_ref.map_id,
                parent,
                footprint: None,
                settings: Settings::default(),
                checkpoint: g.id,
                products,
                parent_inputs: Default::default(),
                prior: vec![],
                surface: None,
            };
            ledger::write_manifest(store.as_ref(), r, &m).unwrap();
            ledger::write_head(store.as_ref(), r).unwrap();
        }

        store.reads.lock().unwrap().clear();
        let draft = checkpoint::open(store.clone(), &province_ref, Some(&country_ref)).unwrap();
        let opened_reads = store.reads.lock().unwrap().clone();

        // Zero grandparent (world_ref) manifests or product packs read on depth-2 open!
        let world_prefix = format!("{}/", world_ref.map_id);
        assert!(
            !opened_reads.iter().any(|k| k.starts_with(&world_prefix)),
            "depth-2 open must never touch grandparent objects, read: {opened_reads:?}"
        );
        // Zero product packs read on either child or parent during open!
        assert!(
            !opened_reads.iter().any(|k| k.contains("/products/")),
            "opening draft must read manifests/heads only, read: {opened_reads:?}"
        );
        assert_eq!(draft.geology.loaded_count(), 0);
        assert_eq!(draft.ancestor.as_ref().unwrap().loaded_count(), 0);
    }

    #[test]
    fn a_map_is_behind_its_parent_until_every_process_that_read_the_change_reads_it_again() {
        use crate::{
            geography::Outcome,
            geology::Product,
            past::WorldPast,
            stage::{Change, Origin, Revision},
        };
        let made = |geology: &Geology, owner: ProcessId, seed: u64| {
            let mut next = geology.clone();
            let mut candidate = next.branch();
            let origin = Origin {
                notices: Default::default(),
                owner: owner.owner().into(),
                producer: owner.owner().into(),
                strategy: "world".into(),
                seed,
                instructions: Id::NIL,
                inputs: vec![],
                base: None,
                cause: None,
                change: Change::Whole,
            };
            let product = Product::Geography(Arc::new(Outcome::Past(WorldPast::default())));
            candidate
                .install(vec![Revision::create(origin, product).unwrap()], |_| Ok(()))
                .unwrap();
            next.accept(candidate).unwrap();
            next
        };
        let parent = made(&Geology::default(), ProcessId::Elevation, 1);
        let mut d = Draft {
            frame: Bounds(0., 0., 1., 1.),
            space: Id::NIL,
            world: Id::NIL,
            base: None,
            base_checkpoint: None,
            parent: None,
            footprint: None,
            ancestor: None,
            settings: Settings::default(),
            geology: Geology::default(),
            parent_inputs: BTreeMap::new(),
            prior: vec![],
            surface: None,
            published: None,
            surface_key: None,
        };
        let before = d.geology.clone();
        d.geology = made(&before, ProcessId::LandmassTopology, 1);
        d.geology = made(&d.geology, ProcessId::Elevation, 1);
        d.ancestor = Some(Arc::new(parent.clone()));
        d.sync_parent_inputs(&before);
        assert_eq!(d.stale_parent_owners(), vec![]);

        // The parent changes one product and makes another this map would have read.
        let parent = made(&parent, ProcessId::Elevation, 2);
        d.ancestor = Some(Arc::new(made(&parent, ProcessId::MagicPressure, 1)));
        let behind = vec![ProcessId::Elevation, ProcessId::MagicPressure];
        assert_eq!(d.stale_parent_owners(), behind);

        // Remaking only the ground leaves the coast drawn from the earlier parent.
        let before = d.geology.clone();
        d.geology = made(&before, ProcessId::Elevation, 2);
        d.sync_parent_inputs(&before);
        assert_eq!(d.stale_parent_owners(), behind);
        d.geology = made(&d.geology, ProcessId::LandmassTopology, 2);
        d.sync_parent_inputs(&before);
        assert_eq!(d.stale_parent_owners(), vec![]);
    }
}
