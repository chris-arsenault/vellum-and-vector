use super::measure::benchmark;
use atlas_generation_v2::{
    detail::DetailMap,
    spatial::{at, Point, Sample},
    summits::SummitWorkspace,
    surface::Surface,
};
use atlas_map::Bounds;
use atlas_publication::raster::RasterGrid;
use std::hint::black_box;

type Peak = (Point, f64, f64);

// Reference path used by V2 before migration: a comparison sort of dry cells
// and a fresh parent array with the highest summit as its representative.
fn original_sweep(grid: RasterGrid, heights: &[f64]) -> Vec<Peak> {
    fn root(parents: &mut [usize], mut id: usize) -> usize {
        while parents[id] != id {
            parents[id] = parents[parents[id]];
            id = parents[id];
        }
        id
    }
    let cols = grid.width as usize;
    let rows = grid.height as usize;
    let mut order: Vec<_> = (0..heights.len()).filter(|&i| heights[i] > 0.).collect();
    order.sort_unstable_by(|&a, &b| heights[b].total_cmp(&heights[a]).then(a.cmp(&b)));
    let mut parents = vec![usize::MAX; heights.len()];
    let mut prominence = vec![0.; heights.len()];
    for &cell in &order {
        parents[cell] = cell;
        let (x, y) = (cell % cols, cell / cols);
        for j in y.saturating_sub(1)..=(y + 1).min(rows - 1) {
            for i in x.saturating_sub(1)..=(x + 1).min(cols - 1) {
                let other = j * cols + i;
                if parents[other] == usize::MAX {
                    continue;
                }
                let (a, b) = (root(&mut parents, cell), root(&mut parents, other));
                if a == b {
                    continue;
                }
                let (hi, lo) = if heights[a] > heights[b] || (heights[a] == heights[b] && a < b) {
                    (a, b)
                } else {
                    (b, a)
                };
                parents[lo] = hi;
                prominence[lo] = heights[lo] - heights[cell];
            }
        }
    }
    order
        .into_iter()
        .filter_map(|i| {
            let prom = if parents[i] == i {
                heights[i]
            } else {
                prominence[i]
            };
            (prom > 0.).then(|| {
                (
                    at(
                        grid.bounds,
                        ((i % cols) as f64 + 0.5) / cols as f64,
                        ((i / cols) as f64 + 0.5) / rows as f64,
                    ),
                    heights[i],
                    prom,
                )
            })
        })
        .collect()
}

fn summit_workload(width: u32, land_offset: f64) {
    let grid = RasterGrid {
        width,
        height: width / 2,
        bounds: Bounds(0., 0., width as f64, f64::from(width / 2)),
    };
    let n = grid.count().unwrap();
    let heights: Vec<_> = (0..n)
        .map(|i| {
            let (x, y) = ((i % width as usize) as f64, (i / width as usize) as f64);
            (80. * (x / 27. + (y / 35.).sin()).sin()
                + 68. * (y / 19.).cos()
                + 11. * (x / 3. + y).sin()
                + land_offset)
                .round()
        })
        .collect();
    let expected = original_sweep(grid, &heights);
    let detail = DetailMap::uniform(grid.bounds, 1.);
    let sample = |[x, y]: Point| Ok(heights[y as usize * width as usize + x as usize]);
    assert_eq!(
        SummitWorkspace::default()
            .measure(&detail, false, sample)
            .unwrap()
            .peaks(),
        expected
    );
    let wet = heights.iter().filter(|&&v| v <= 0.).count();
    println!(
        "# summit grid {} × {}, {:.0}% land",
        width,
        grid.height,
        100. * (n - wet) as f64 / n as f64
    );
    benchmark(
        "previous summit sweep",
        n,
        || (),
        |_| black_box(original_sweep(grid, &heights)).len(),
    );
    benchmark("V2 summit sweep", n, SummitWorkspace::default, |w| {
        black_box(w.measure(&detail, false, sample).unwrap().peaks()).len()
    });
}
pub(super) fn run() {
    for (width, land) in [(144, -65.), (512, 35.)] {
        summit_workload(width, land);
    }
    let domain = Bounds(0., 0., 192., 96.);
    let mut surface = Surface::new(domain, 1., 0.2).unwrap();
    surface.materialize(domain, &|[x, y]| (x / 15.).sin() * y);
    let points: Vec<_> = (0..192 * 96)
        .map(|i| [(i % 192) as f64 + 0.5, (i / 192) as f64 + 0.5])
        .collect();
    benchmark(
        "owned surface batch",
        points.len(),
        || (),
        |_| black_box(surface.bulk(&points, 1.).unwrap()).len(),
    );
    benchmark("reused surface batch", points.len(), Vec::new, |out| {
        surface.bulk_into(&points, 1., out).unwrap();
        black_box(out).len()
    });
    store_workload(&surface);
}

fn store_workload(surface: &Surface) {
    use atlas_generation_v2::store::{AdaptiveSurface, MemoryStore, PersistentProduct};
    let store = MemoryStore::new();
    let key = "bench/surface.avpk";
    let packed = AdaptiveSurface::from_surface(surface);
    benchmark(
        "adaptive surface pack write",
        1,
        || (),
        |_| {
            packed.write_to(store.as_ref(), key).unwrap();
            store.object_len(key).unwrap()
        },
    );
    benchmark(
        "adaptive surface slice read",
        1,
        || (),
        |_| {
            let opened = AdaptiveSurface::open(store.clone(), key.into()).unwrap();
            black_box(
                opened
                    .load_surface_bounds(Bounds(0., 0., 48., 48.))
                    .unwrap()
                    .tiles()
                    .count(),
            )
        },
    );
}
