//! Interactive geology candidates are private to the execution host. Accept publishes the
//! selected checkpoint through the ordinary GIS writer. Viewing only needs that publication.
mod edits;
mod publication;
mod storage;
use atlas_generation_v2::{
    continents::CoastControls,
    elevation::HeightAnchor,
    geology::{amend_form, Geology, LocalScale, Settings, Stage, FORMS, HEIGHT, LAND, ROCK},
    landforms::FormControls,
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
fn new_id() -> Id {
    Id::from_bytes(*uuid::Uuid::new_v4().as_bytes())
}
#[derive(Clone, Serialize, Deserialize)]
struct Draft {
    #[serde(skip)]
    viewer: bool,
    frame: Bounds,
    space: Id,
    world: Id,
    base: Option<MapRef>,
    parent: Option<MapRef>,
    footprint: Option<RegionGeometry>,
    ancestor: Option<Arc<Geology>>,
    settings: Settings,
    geology: Geology,
    prior: Vec<Arc<(Geology, Settings)>>,
    #[serde(skip)]
    surface: Option<Surface>,
    #[serde(skip)]
    published: Option<Surface>,
}
impl Draft {
    fn precision(&self) -> f64 {
        ((self.frame.2 - self.frame.0).max(self.frame.3 - self.frame.1) / 1e9).max(1e-6)
    }
    fn kernel(&self) -> io::Result<NativeGeos> {
        NativeGeos::new(self.precision()).map_err(error)
    }
    fn regenerate(&mut self, previous_settings: Option<&Settings>) -> io::Result<()> {
        let stage = Stage {
            frame: self.frame,
            footprint: self.footprint.as_ref(),
            parent: self.ancestor.as_deref(),
            settings: &self.settings,
        };
        let next = stage
            .generate(&self.kernel()?, &self.geology, previous_settings)
            .map_err(error)?;
        if self.geology.id != next.checkpoint.id {
            self.surface = None;
            self.published = None;
        }
        self.geology.accept(next).map_err(error)
    }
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
        seed: Option<i32>,
        adopt: Option<MapRef>,
        frame: Option<Bounds>,
        map: Option<MapRef>,
        selection: Option<Box<RegionSelection>>,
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
#[derive(Serialize, Deserialize)]
pub struct Controls {
    coasts: CoastControls,
    structure: StructureControls,
    landforms: FormControls,
    roughness: f64,
}
impl Controls {
    fn for_scale(local: Option<LocalScale>) -> Self {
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
    Seed {
        seed: i32,
    },
    Reroll {
        owner: String,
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
            Action::Available { map } => Ok(json!(storage::available(root, &map))),
            Action::Start {
                publish_as,
                controls,
                viewer,
                local,
                centered_width,
                seed,
                adopt,
                frame,
                map,
                selection,
            } => {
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
                let opened = map.is_some();
                let mut draft = if let Some(r) = map {
                    let map = store.open(&r)?;
                    if map.real_scale.is_some_and(|grid| grid.edits > 0) {
                        return Err(error("This local map has authored ground edits"));
                    }
                    let mut d = storage::read(root, &r)?;
                    d.base = Some(r);
                    d
                } else if let Some(mut selection) = selection {
                    let parent = store.open(&selection.parent)?;
                    if selection.space_id != parent.primary_space_id {
                        return Err(error("Region belongs to another map space"));
                    }
                    let ancestor = storage::read(root, &selection.parent)?;
                    let local = local.or_else(|| {
                        ancestor.settings.local.map(|level| match level {
                            LocalScale::City => LocalScale::Street {
                                hex_size: atlas_publication::profile::HexSize::ThreeMetres,
                            },
                            other => other,
                        })
                    });
                    let kernel = ancestor.kernel()?;
                    let shape = atlas_map::regions::as_geometry(&selection.geometry);
                    let area = atlas_map::regions::as_geometry(&parent.footprint);
                    if !atlas_map::regions::contains_outline(&area, &shape, &kernel)
                        .map_err(error)?
                    {
                        return Err(error("Region extends beyond its parent map"));
                    }
                    if let Some(width) = centered_width {
                        if !(width.is_finite() && width > 0.) {
                            return Err(error("Local frame width must be finite and positive"));
                        }
                        let Bounds(w, s, e, n) = kernel.bounds(&shape).map_err(error)?;
                        let (x, y) = ((w + e) / 2., (s + n) / 2.);
                        let frame = atlas_map::regions::rectangle(Bounds(
                            x - width / 2.,
                            y - width * 0.375,
                            x + width / 2.,
                            y + width * 0.375,
                        ));
                        let clipped = kernel
                            .overlay(&area, &frame, atlas_map::spatial::Overlay::Intersection)
                            .map_err(error)?
                            .and_then(atlas_map::regions::polygon)
                            .ok_or_else(|| error("Local frame lies outside parent"))?;
                        selection.geometry =
                            atlas_map::regions::as_region(clipped).map_err(error)?;
                    }
                    Draft {
                        viewer,
                        frame: kernel
                            .bounds(&atlas_map::regions::as_geometry(&selection.geometry))
                            .map_err(error)?,
                        space: ancestor.space,
                        world: ancestor.world,
                        base: None,
                        parent: Some(selection.parent),
                        footprint: Some(selection.geometry),
                        settings: Settings {
                            local,
                            landforms: Controls::for_scale(local).landforms,
                            seed: seed.unwrap_or(ancestor.settings.seed),
                            ..Default::default()
                        },
                        ancestor: Some(Arc::new(ancestor.geology)),
                        geology: Default::default(),
                        prior: vec![],
                        surface: None,
                        published: None,
                    }
                } else {
                    let frame = frame.unwrap_or(Bounds(0., 0., 6_000_000., 3_000_000.));
                    if !valid(frame) {
                        return Err(error("Invalid world bounds"));
                    }
                    Draft {
                        viewer,
                        frame,
                        space: new_id(),
                        world: new_id(),
                        base: None,
                        parent: None,
                        footprint: None,
                        ancestor: None,
                        settings: Settings {
                            seed: seed.unwrap_or(42),
                            ..Default::default()
                        },
                        geology: Default::default(),
                        prior: vec![],
                        surface: None,
                        published: None,
                    }
                };
                draft.viewer = viewer;
                if let Some(controls) = controls {
                    if !draft.geology.products.is_empty() {
                        return Err(error("Use a stage change to edit an existing map"));
                    }
                    controls.install(&mut draft.settings);
                }
                if let Some(source) = adopt {
                    adopt_coasts(&mut draft, store, source)?;
                }
                if draft.geology.products.is_empty() {
                    draft.regenerate(None)?;
                }
                if let Some(name) = publish_as {
                    return Ok(json!(self.publish(&mut draft, &name, store, files, root)?));
                }
                let published = draft.base.clone().filter(|_| opened);
                self.preview(draft, published)
            }
            Action::Vary {
                candidate,
                change,
                publish_as,
            } => {
                let mut draft = self.get(candidate)?.clone();
                let previous = (draft.geology.clone(), draft.settings.clone());
                edits::apply(&mut draft, *change, &previous.1)?;
                if previous.0.id != draft.geology.id {
                    draft.prior.push(Arc::new(previous));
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
                let i = draft
                    .prior
                    .iter()
                    .position(|v| v.0.id == checkpoint)
                    .ok_or_else(|| error("Unknown earlier checkpoint"))?;
                (draft.geology, draft.settings) = (*draft.prior[i]).clone();
                draft.prior.truncate(i);
                draft.surface = None;
                draft.published = None;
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
            return self.preview(draft, None);
        };
        let reference = self.publish(&mut draft, &name, store, files, root)?;
        draft.base = Some(reference.clone());
        let reply = self.preview(draft, Some(reference))?;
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
        let kernel = draft.kernel()?;
        let grid = publication::grid(draft.frame, 512);
        let fidelity = grid.pixel_span().into_iter().fold(f64::INFINITY, f64::min);
        let high = draft.published.get_or_insert(
            Surface::new(
                draft.frame,
                fidelity,
                publication::tolerance(&draft.settings, fidelity, 12.),
            )
            .map_err(error)?,
        );
        draft
            .geology
            .terrain()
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
    fn preview(&mut self, mut d: Draft, published: Option<MapRef>) -> io::Result<Value> {
        let (size, tolerance) = if d.viewer { (512, 12.) } else { (144, 20.) };
        let grid = publication::grid(d.frame, size);
        let fidelity = grid.pixel_span().into_iter().fold(f64::INFINITY, f64::min);
        let kernel = d.kernel()?;
        let target = if d.viewer {
            &mut d.published
        } else {
            &mut d.surface
        };
        let surface = target.get_or_insert(
            Surface::new(
                d.frame,
                fidelity,
                publication::tolerance(&d.settings, fidelity, tolerance),
            )
            .map_err(error)?,
        );
        let evaluator = d
            .geology
            .terrain()
            .map_err(error)?
            .evaluator(&kernel)
            .map_err(error)?;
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
        let mut add = |id: Id,
                       owner: &str,
                       kind: &str,
                       geometry: &Geometry,
                       pin: bool,
                       dimensions: Option<[f64; 2]>|
         -> io::Result<()> {
            let clipped = match &mask {
                Some(m) => kernel.overlay(geometry, m, atlas_map::spatial::Overlay::Intersection),
                None => kernel.clip_by_rect(geometry, d.frame),
            }
            .map_err(error)?;
            if let Some(shape) = clipped {
                features.push(
                        json!({"id":id,"owner":owner,"kind":kind,"geometry":shape,"pinned":pin,"dimensions":dimensions}),
                    );
            }
            Ok(())
        };
        for m in &d.geology.land().map_err(error)?.land {
            add(m.id, LAND, "Landmass", &m.geometry, m.pinned, None)?;
        }
        for p in &d.geology.rock().map_err(error)?.provinces {
            add(
                p.id,
                ROCK,
                &format!("{:?}", p.material),
                &p.geometry,
                p.pinned,
                None,
            )?;
        }
        for f in &d.geology.forms().map_err(error)?.forms {
            add(
                f.id,
                FORMS,
                f.kind.name(),
                &f.geometry(),
                f.pinned,
                Some([f.height, f.width]),
            )?;
        }
        let corridors = preview_corridors(&d, &kernel)?;
        let s = &d.settings;
        let lineage: Vec<_> = d
            .geology
            .products
            .values()
            .map(|r| json!({"id":r.id,"origin":r.origin}))
            .collect();
        let prior = d.prior.iter().map(|v| v.0.id).collect::<Vec<_>>();
        let result = json!({"published":published,"coverage":coverage,"corridors":corridors,"candidate":id,"prior":prior,"materialization":{"tiles":tiles,"sharedTiles":reused,"sampleBytes":sample_bytes},"bounds":d.frame,"width":grid.width,"height":grid.height,"heights":heights,"features":features,"lineage":lineage,"seed":s.seed,"controls":{"coasts":s.coasts,"structure":s.structure,"landforms":s.landforms,"roughness":s.roughness}});
        self.drafts.insert(id, d);
        Ok(result)
    }
}
pub use storage::{copy_saved, delete_map};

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
                },
            ));
        }
        if page.next.is_none() {
            return Ok(());
        }
        query.cursor = page.next;
    }
}

fn preview_corridors(d: &Draft, kernel: &dyn SpatialKernel) -> io::Result<Vec<Geometry>> {
    let mut corridors = vec![];
    for p in &d.geology.rock().map_err(error)?.provinces {
        if p.corridors.edges.is_empty() {
            continue;
        }
        let trace = p.corridors.geometry();
        if let Some(shape) = kernel.clip_by_rect(&trace, d.frame).map_err(error)? {
            corridors.push(shape);
        }
    }
    for belt in &d.geology.rock().map_err(error)?.belts {
        if let Some(shape) = kernel
            .clip_by_rect(&belt.geometry(), d.frame)
            .map_err(error)?
        {
            corridors.push(shape);
        }
    }
    Ok(corridors)
}
