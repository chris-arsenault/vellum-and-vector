use super::{error, Draft};
use atlas_generation_v2::{
    continents::Continents,
    elevation::Terrain,
    geology::{Geology, Product, Settings, FORMS, HEIGHT, LAND, ROCK},
    landforms::Landforms,
    stage::{Origin, Revision},
    structure::Structure,
};
use atlas_map::{Bounds, Id, MapRef, RegionGeometry};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Serialize, Deserialize)]
struct Manifest {
    frame: Bounds,
    space: Id,
    world: Id,
    parent: Option<MapRef>,
    footprint: Option<RegionGeometry>,
    settings: Settings,
    checkpoint: Id,
    products: BTreeMap<String, Id>,
    ancestor: Option<Id>,
    #[serde(default)]
    prior: Vec<Id>,
    #[serde(default)]
    tiles: Vec<((i64, i64), Id)>,
}
#[derive(Serialize, Deserialize)]
struct Snapshot {
    checkpoint: Id,
    settings: Settings,
    products: BTreeMap<String, Id>,
}
#[derive(Serialize, Deserialize)]
struct Stored {
    origin: Origin,
    payload: Vec<Id>,
    #[serde(default)]
    belts: Vec<Id>,
}
pub(super) fn sampling(
    root: &Path,
    r: &MapRef,
) -> io::Result<(
    atlas_generation_v2::scale::Scale,
    Option<atlas_generation_v2::geology::LocalScale>,
)> {
    let manifest: Manifest = decode(path(root, r))?;
    Ok((manifest.settings.scale, manifest.settings.local))
}
fn path(root: &Path, r: &MapRef) -> PathBuf {
    root.join(r.map_id.to_string()).join(r.revision.to_string())
}
pub fn available(root: &Path, r: &MapRef) -> bool {
    path(root, r).is_file()
}
fn decode<T: DeserializeOwned>(path: PathBuf) -> io::Result<T> {
    ciborium::from_reader(io::BufReader::new(fs::File::open(path)?)).map_err(error)
}
fn encode(value: &impl Serialize) -> io::Result<Vec<u8>> {
    let mut bytes = vec![];
    ciborium::into_writer(value, &mut bytes).map_err(error)?;
    Ok(bytes)
}
fn install(path: &Path, bytes: Vec<u8>) -> io::Result<()> {
    let tmp = path.with_extension(uuid::Uuid::new_v4().to_string());
    let result = fs::write(&tmp, bytes).and_then(|()| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}
fn block(dir: &Path, value: &impl Serialize) -> io::Result<Id> {
    let bytes = encode(value)?;
    let id = Id::v5(Id::from_name("geology spatial block"), &bytes);
    let path = dir.join(id.to_string());
    if !path.exists() {
        install(&path, bytes)?;
    }
    Ok(id)
}
fn blocks<T: Serialize>(dir: &Path, values: &[Arc<T>]) -> io::Result<Vec<Id>> {
    values.iter().map(|v| block(dir, v)).collect()
}
fn load<T: DeserializeOwned>(dir: &Path, ids: &[Id]) -> io::Result<Vec<Arc<T>>> {
    ids.iter()
        .map(|id| decode(dir.join(id.to_string())).map(Arc::new))
        .collect()
}
fn empty_land() -> Arc<Continents> {
    Arc::new(Continents { land: vec![] })
}
pub(super) fn write(root: &Path, r: &MapRef, d: &Draft) -> io::Result<()> {
    let dir = root.join(r.map_id.to_string());
    fs::create_dir_all(&dir)?;
    let mut prior = vec![];
    for earlier in &d.prior {
        prior.push(block(
            &dir,
            &Snapshot {
                checkpoint: earlier.0.id,
                settings: earlier.1.clone(),
                products: write_products(&dir, &earlier.0)?,
            },
        )?);
    }
    let m = Manifest {
        frame: d.frame,
        space: d.space,
        world: d.world,
        parent: d.parent.clone(),
        footprint: d.footprint.clone(),
        settings: d.settings.clone(),
        checkpoint: d.geology.id,
        products: write_products(&dir, &d.geology)?,
        tiles: d
            .published
            .iter()
            .flat_map(|s| s.tiles())
            .map(|(&key, t)| Ok((key, block(&dir, t)?)))
            .collect::<io::Result<_>>()?,
        prior,
        ancestor: d.ancestor.as_ref().map(|a| block(&dir, a)).transpose()?,
    };
    install(&path(root, r), encode(&m)?)
}
fn write_products(dir: &Path, g: &Geology) -> io::Result<BTreeMap<String, Id>> {
    let mut products = BTreeMap::new();
    for (key, rev) in &g.products {
        let location = dir.join(rev.id.to_string());
        if !location.exists() {
            let payload = match &rev.value {
                Product::Geography(product) => vec![block(dir, product)?],
                Product::Land(p) => blocks(dir, &p.land)?,
                Product::Rock(p) => blocks(dir, &p.provinces)?,
                Product::Forms(p) => blocks(dir, &p.forms)?,
                Product::Height(p) => {
                    let stripped = Terrain {
                        continents: empty_land(),
                        structure: Arc::new(Structure {
                            provinces: vec![],
                            belts: vec![],
                        }),
                        forms: Arc::new(Landforms { forms: vec![] }),
                        parent: None,
                        ..(**p).clone()
                    };
                    vec![block(dir, &stripped)?]
                }
            };
            install(
                &location,
                encode(&Stored {
                    origin: rev.origin.clone(),
                    belts: match &rev.value {
                        Product::Rock(r) => blocks(dir, &r.belts)?,
                        _ => vec![],
                    },
                    payload,
                })?,
            )?;
        }
        products.insert(key.clone(), rev.id);
    }
    Ok(products)
}
pub(super) fn read(root: &Path, r: &MapRef) -> io::Result<Draft> {
    let dir = root.join(r.map_id.to_string());
    let m: Manifest = decode(path(root, r))?;
    let mut ancestor: Option<Arc<Geology>> = m
        .ancestor
        .map(|id| decode(dir.join(id.to_string())))
        .transpose()?;
    if let Some(parent) = m.parent.as_ref().filter(|_| {
        ancestor
            .as_ref()
            .is_some_and(|g| !g.products.contains_key("magic-sources"))
    }) {
        // An older child captured geology alone. Reconstruct the other owners on the
        // exact published parent revision before refining them inside this selection.
        let mut parent = read(root, parent)?;
        parent.update_processes()?;
        ancestor = Some(Arc::new(parent.geology));
    }
    let mut prior = vec![];
    for id in m.prior {
        let s: Snapshot = decode(dir.join(id.to_string()))?;
        prior.push(Arc::new((
            read_products(&dir, s.checkpoint, &s.products, ancestor.as_ref())?,
            s.settings,
        )));
    }
    let geology = read_products(&dir, m.checkpoint, &m.products, ancestor.as_ref())?;
    let published = if m.tiles.is_empty() {
        None
    } else {
        let grid = super::publication::output_grid(m.frame, &m.settings, m.parent.is_some());
        let fidelity = grid.pixel_span().into_iter().fold(f64::INFINITY, f64::min);
        let mut surface = atlas_generation_v2::surface::Surface::new(
            m.frame,
            fidelity,
            super::publication::tolerance(&m.settings, fidelity, 12.),
        )
        .map_err(error)?;
        for (key, id) in m.tiles {
            surface
                .restore_tile(key, Arc::new(decode(dir.join(id.to_string()))?))
                .map_err(error)?;
        }
        Some(surface)
    };
    Ok(Draft {
        viewer: false,
        published,
        frame: m.frame,
        space: m.space,
        world: m.world,
        base: Some(r.clone()),
        parent: m.parent,
        footprint: m.footprint,
        settings: m.settings,
        ancestor,
        geology,
        prior,
        surface: None,
    })
}
fn read_products(
    dir: &Path,
    checkpoint: Id,
    products: &BTreeMap<String, Id>,
    ancestor: Option<&Arc<Geology>>,
) -> io::Result<Geology> {
    let mut g = Geology {
        id: checkpoint,
        products: BTreeMap::new(),
        derived: Default::default(),
    };
    for key in [LAND, ROCK, FORMS, HEIGHT].into_iter().chain(
        products
            .keys()
            .map(String::as_str)
            .filter(|key| ![LAND, ROCK, FORMS, HEIGHT].contains(key)),
    ) {
        let id = *products
            .get(key)
            .ok_or_else(|| error("Incomplete geology checkpoint"))?;
        let stored: Stored = decode(dir.join(id.to_string()))?;
        let ids = &stored.payload;
        let value = match key {
            LAND => Product::Land(Arc::new(Continents {
                land: load(dir, ids)?,
            })),
            ROCK => Product::Rock(Arc::new(Structure {
                provinces: load(dir, ids)?,
                belts: load(dir, &stored.belts)?,
            })),
            FORMS => Product::Forms(Arc::new(Landforms {
                forms: load(dir, ids)?,
            })),
            HEIGHT => {
                let mut t: Terrain = decode(
                    dir.join(
                        ids.first()
                            .ok_or_else(|| error("Missing terrain descriptor"))?
                            .to_string(),
                    ),
                )?;
                t.continents = g.land().map_err(error)?.clone();
                t.structure = g.rock().map_err(error)?.clone();
                t.forms = g.forms().map_err(error)?.clone();
                t.parent = ancestor
                    .as_ref()
                    .map(|a| a.terrain().cloned())
                    .transpose()
                    .map_err(error)?;
                Product::Height(Arc::new(t))
            }
            _ => {
                let [payload] = ids.as_slice() else {
                    return Err(error("Missing process product"));
                };
                Product::Geography(Arc::new(decode(dir.join(payload.to_string()))?))
            }
        };
        g.products.insert(
            key.into(),
            Arc::new(Revision {
                id,
                origin: stored.origin,
                value,
            }),
        );
    }
    Ok(g)
}
pub(super) fn remove_revision(root: &Path, r: &MapRef) -> io::Result<()> {
    fs::remove_file(path(root, r))
}
pub fn copy_saved(source: &Path, target: &Path, r: &MapRef) -> io::Result<()> {
    if !path(source, r).exists() {
        return Ok(());
    }
    let src = source.join(r.map_id.to_string());
    let dst = target.join(r.map_id.to_string());
    fs::create_dir_all(&dst)?;
    // Revisions share immutable blocks. Install the requested manifest after its dependencies.
    if available(target, r) {
        return Ok(());
    }
    let m: Manifest = decode(path(source, r))?;
    let mut blocks = std::collections::BTreeSet::new();
    let mut products = m.products;
    let mut revisions: Vec<_> = products.values().copied().collect();
    for id in m.prior {
        let snapshot: Snapshot = decode(src.join(id.to_string()))?;
        blocks.insert(id);
        products = snapshot.products;
        revisions.extend(products.values().copied());
    }
    blocks.extend(m.ancestor);
    blocks.extend(m.tiles.into_iter().map(|(_, id)| id));
    for id in revisions {
        if blocks.insert(id) {
            let stored: Stored = decode(src.join(id.to_string()))?;
            blocks.extend(stored.payload);
            blocks.extend(stored.belts);
        }
    }
    for id in blocks {
        let to = dst.join(id.to_string());
        if !to.exists() {
            install(&to, fs::read(src.join(id.to_string()))?)?;
        }
    }
    install(&path(target, r), fs::read(path(source, r))?)
}
pub fn delete_map(root: &Path, id: Id) -> io::Result<()> {
    let path = root.join(id.to_string());
    if path.exists() {
        fs::remove_dir_all(path)?;
    }
    Ok(())
}
