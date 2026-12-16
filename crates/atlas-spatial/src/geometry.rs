//! Safe native GEOS bindings; numerical processes depend only on SpatialKernel.
use atlas_map::spatial::{Overlay, Predicate, SpatialIndex, SpatialKernel, SpatialResult};
use atlas_map::{Bounds, Geometry, Position};
use geos::{CoordSeq, Geom, Geometry as Native, GeometryTypes, Precision};
mod cache;
pub(crate) mod coordinates;

#[derive(yoke::Yokeable)]
pub(crate) struct Prepared<'a>(pub(crate) geos::PreparedGeometry<'a>);

struct NativeAreaMask {
    // The prepared GEOS index borrows the native polygon for its entire lifetime.
    prepared: yoke::Yoke<Prepared<'static>, Box<Native>>,
    area_points: usize,
    area_extent: [f64; 4],
    kernel: NativeGeos,
}

impl std::fmt::Debug for NativeAreaMask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NativeAreaMask")
    }
}

impl atlas_map::spatial::AreaMask for NativeAreaMask {
    fn covers(&self, value: &Geometry) -> SpatialResult<bool> {
        let pad = self.kernel.precision * 2.0;
        if let Geometry::Point { coordinates } = value {
            let [x, y, z] = coordinates.coordinates();
            if ![x, y, z].iter().all(|v| v.is_finite()) {
                return Err("Point coordinates must be finite".into());
            }
            let gx = coordinates::on_grid(x, self.kernel.precision);
            let gy = coordinates::on_grid(y, self.kernel.precision);
            if gx < self.area_extent[0] - pad
                || gx > self.area_extent[2] + pad
                || gy < self.area_extent[1] - pad
                || gy > self.area_extent[3] + pad
            {
                return Ok(false);
            }
            return self
                .prepared
                .get()
                .0
                .covers(&self.kernel.native_point(*coordinates)?)
                .map_err(|e| e.to_string());
        }
        if let Some(ext) = coordinates::bounds(value, self.kernel.precision)? {
            if !extent_covers(self.area_extent, ext, pad) {
                return Ok(false);
            }
        }
        self.prepared
            .get()
            .0
            .covers(&self.kernel.read(value)?)
            .map_err(|e| e.to_string())
    }
    fn intersection(&self, value: &Geometry) -> SpatialResult<Option<Geometry>> {
        let pad = (self.kernel.precision * 16.0).max(1e-3);
        if let Some(ext) = coordinates::bounds(value, self.kernel.precision)? {
            if !extent_overlaps(self.area_extent, ext, pad) {
                return Ok(None);
            }
        }
        let input = self.kernel.read(value)?;
        let area = &self.prepared.get().0;
        if area.covers(&input).map_err(|e| e.to_string())? {
            return NativeGeos::json(input);
        }
        if !area.intersects(&input).map_err(|e| e.to_string())? {
            return Ok(None);
        }
        let area_native = self.prepared.backing_cart().as_ref();
        let clipped = match self.kernel.preclip_for_intersection(
            area_native,
            self.area_points,
            self.area_extent,
            &input,
        )? {
            Preclip::Empty => return Ok(None),
            Preclip::Trimmed(trimmed) => input
                .intersection_prec(&trimmed, self.kernel.precision)
                .map_err(|e| e.to_string())?,
            Preclip::Unchanged => input
                .intersection_prec(area_native, self.kernel.precision)
                .map_err(|e| e.to_string())?,
        };
        self.kernel.overlay_result(clipped)
    }
}

fn extent_overlaps(a: [f64; 4], b: [f64; 4], pad: f64) -> bool {
    !(a[2] + pad < b[0] || b[2] + pad < a[0] || a[3] + pad < b[1] || b[3] + pad < a[1])
}

fn extent_covers(outer: [f64; 4], inner: [f64; 4], pad: f64) -> bool {
    inner[0] >= outer[0] - pad
        && inner[1] >= outer[1] - pad
        && inner[2] <= outer[2] + pad
        && inner[3] <= outer[3] + pad
}

type PolygonItem = ([f64; 4], Geometry);

struct SweepCluster {
    active: bool,
    min_y: f64,
    max_y: f64,
    max_x: f64,
    geoms: Vec<Geometry>,
}

#[derive(Default)]
struct SweepClusters {
    clusters: Vec<SweepCluster>,
    active_by_y: std::collections::BTreeMap<(u64, usize), usize>,
    expiry: std::collections::BinaryHeap<std::cmp::Reverse<(u64, usize)>>,
}

impl SweepClusters {
    fn expire_before(&mut self, x0_key: u64) {
        while let Some(&std::cmp::Reverse((ex_key, cid))) = self.expiry.peek() {
            if ex_key >= x0_key {
                break;
            }
            self.expiry.pop();
            let c = &mut self.clusters[cid];
            if c.active && float_order_key(c.max_x) == ex_key {
                c.active = false;
                self.active_by_y.remove(&(float_order_key(c.min_y), cid));
            }
        }
    }
    fn collect_touching(&self, y0: f64, y1: f64, out: &mut Vec<((u64, usize), usize)>) {
        out.clear();
        let (y0_key, y1_key) = (float_order_key(y0), float_order_key(y1));
        if let Some((&k, &cid)) = self.active_by_y.range(..=(y0_key, usize::MAX)).next_back() {
            if self.clusters[cid].max_y >= y0 {
                out.push((k, cid));
            }
        }
        for (&k, &cid) in self.active_by_y.range((y0_key, 0)..=(y1_key, usize::MAX)) {
            if out.last().is_none_or(|&(_, prev)| prev != cid) {
                out.push((k, cid));
            }
        }
    }
    fn insert(&mut self, ext: [f64; 4], geom: Geometry, touching: &mut Vec<((u64, usize), usize)>) {
        let [x0, y0, x1, y1] = ext;
        self.expire_before(float_order_key(x0));
        self.collect_touching(y0, y1, touching);
        if touching.is_empty() {
            let cid = self.clusters.len();
            self.clusters.push(SweepCluster {
                active: true,
                min_y: y0,
                max_y: y1,
                max_x: x1,
                geoms: vec![geom],
            });
            self.active_by_y.insert((float_order_key(y0), cid), cid);
            self.expiry
                .push(std::cmp::Reverse((float_order_key(x1), cid)));
            return;
        }
        let best = touching
            .iter()
            .map(|&(_, cid)| cid)
            .max_by_key(|&cid| self.clusters[cid].geoms.len())
            .unwrap();
        let (mut min_y, mut max_y, mut max_x) = (y0, y1, x1);
        for &(k, cid) in touching.iter() {
            self.active_by_y.remove(&k);
            let c = &self.clusters[cid];
            min_y = min_y.min(c.min_y);
            max_y = max_y.max(c.max_y);
            max_x = max_x.max(c.max_x);
            if cid != best {
                self.clusters[cid].active = false;
                let moved = std::mem::take(&mut self.clusters[cid].geoms);
                self.clusters[best].geoms.extend(moved);
            }
        }
        let target = &mut self.clusters[best];
        target.geoms.push(geom);
        target.min_y = min_y;
        target.max_y = max_y;
        target.max_x = max_x;
        self.active_by_y
            .insert((float_order_key(min_y), best), best);
        self.expiry
            .push(std::cmp::Reverse((float_order_key(max_x), best)));
    }
    fn finish(self) -> Vec<Vec<Geometry>> {
        self.clusters
            .into_iter()
            .filter(|c| !c.geoms.is_empty())
            .map(|c| c.geoms)
            .collect()
    }
}

fn float_order_key(v: f64) -> u64 {
    let bits = (v + 0.0).to_bits();
    if bits & (1u64 << 63) != 0 {
        !bits
    } else {
        bits ^ (1u64 << 63)
    }
}

enum Preclip {
    Empty,
    Trimmed(Native),
    Unchanged,
}

pub struct NativeGeos {
    pub(crate) precision: f64,
}
impl NativeGeos {
    pub fn new(precision: f64) -> SpatialResult<Self> {
        if !precision.is_finite() || precision <= 0.0 {
            return Err("Geometry precision must be finite and positive".into());
        }
        Ok(Self { precision })
    }
    /// The shape on the precision grid when rounding each coordinate leaves it valid and
    /// not empty. GEOS's snap-rounding noder, which costs far more than the shape itself for
    /// a building or plot, is needed only when rounding does not.
    fn on_grid(&self, value: &Geometry) -> SpatialResult<Option<Native>> {
        let rounded =
            coordinates::read_on_grid(value, self.precision).map_err(|e| e.to_string())?;
        let usable = !rounded.is_empty().map_err(|e| e.to_string())?
            && rounded.is_valid().map_err(|e| e.to_string())?;
        Ok(usable.then_some(rounded))
    }
    /// An operand for a measurement, test or overlay: valid and on the precision grid. A shape
    /// that would collapse under GEOS's snap rounding may still be accepted here; geometry that
    /// is published goes through `read_exact`, as PostGIS repeats that reduction.
    #[track_caller]
    pub(crate) fn read(&self, value: &Geometry) -> SpatialResult<Native> {
        let cacheable = cache::large_polygon(value);
        if cacheable {
            if let Some(hit) = cache::get(self.precision, value) {
                return Ok(hit);
            }
        }
        let native = match self.on_grid(value)? {
            Some(rounded) => rounded,
            None => self.read_exact(value)?,
        };
        if cacheable {
            cache::put(self.precision, value, &native);
        }
        Ok(native)
    }
    /// The shape reduced to the precision grid by GEOS's snap rounding, refused when invalid or
    /// when it collapses.
    #[track_caller]
    pub(crate) fn read_exact(&self, value: &Geometry) -> SpatialResult<Native> {
        self.reduce(value, false)
    }
    #[track_caller]
    fn reduce(&self, value: &Geometry, allow_empty: bool) -> SpatialResult<Native> {
        let geometry = coordinates::read(value).map_err(|e| e.to_string())?;
        if let Some(refusal) = Self::refusal(&geometry)? {
            let trace = std::backtrace::Backtrace::capture();
            if trace.status() == std::backtrace::BacktraceStatus::Captured {
                eprintln!("Invalid input to GEOS at {trace}");
            }
            return Err(refusal);
        }
        self.snap(&geometry, allow_empty)
    }
    /// Why `geometry` is not a valid shape, or `None` when it is one.
    #[track_caller]
    fn refusal(geometry: &Native) -> SpatialResult<Option<String>> {
        if geometry.is_valid().map_err(|e| e.to_string())? {
            return Ok(None);
        }
        Ok(Some(format!(
            "Geometry must be valid: {} ({:?}, bounds {:?}, read at {})",
            geometry.is_valid_reason().map_err(|e| e.to_string())?,
            geometry.geometry_type().map_err(|e| e.to_string())?,
            geometry.get_extent().ok(),
            std::panic::Location::caller(),
        )))
    }
    #[track_caller]
    fn snap(&self, geometry: &Native, allow_empty: bool) -> SpatialResult<Native> {
        let snapped = geometry
            .set_precision(self.precision, Precision::ValidOutput)
            .map_err(|e| e.to_string())?;
        if !allow_empty && snapped.is_empty().map_err(|e| e.to_string())? {
            // An empty shape has no bounds to report, and asking for them must not
            // replace this message with the failure to find them.
            return Err(format!(
                "Geometry collapses at its declared precision {} ({:?}, bounds {:?}, read at {})",
                self.precision,
                geometry.geometry_type().map_err(|e| e.to_string())?,
                geometry.get_extent().ok(),
                std::panic::Location::caller()
            ));
        }
        Ok(snapped)
    }
    pub(crate) fn json(mut value: Native) -> SpatialResult<Option<Geometry>> {
        if value.is_empty().map_err(|e| e.to_string())? {
            return Ok(None);
        }
        if matches!(
            value.geometry_type().map_err(|e| e.to_string())?,
            GeometryTypes::Polygon | GeometryTypes::MultiPolygon
        ) {
            value.normalize().map_err(|e| e.to_string())?;
        }
        coordinates::write(&value)
            .map(Some)
            .map_err(|e| e.to_string())
    }
    pub(crate) fn overlay_result(&self, geometry: Native) -> SpatialResult<Option<Geometry>> {
        if geometry.is_empty().map_err(|e| e.to_string())? {
            return Ok(None);
        }
        // Re-validate exported coordinates at floating precision once, as a downstream read
        // will, without redundant WKB roundtrips or double normalization.
        let Some(shape) = Self::json(geometry)? else {
            return Ok(None);
        };
        let result = match self.on_grid(&shape)? {
            Some(rounded) => {
                if coordinates::is_on_grid(&shape, self.precision) {
                    Some(shape)
                } else {
                    Self::json(rounded)?
                }
            }
            None => {
                let fresh = coordinates::read(&shape).map_err(|e| e.to_string())?;
                Self::json(
                    fresh
                        .set_precision(self.precision, Precision::ValidOutput)
                        .map_err(|e| e.to_string())?,
                )?
            }
        };
        let Some(result) = result else {
            return Ok(None);
        };
        self.export_parts(result)
    }
    /// A caller may separate a clipped multipart parcel at its entrance. Each member
    /// therefore has to survive the same precision reduction as an independent input.
    fn export_parts(&self, value: Geometry) -> SpatialResult<Option<Geometry>> {
        match value {
            Geometry::MultiPolygon { coordinates } => {
                let mut parts = Vec::new();
                for polygon in coordinates {
                    match self.export_parts(Geometry::Polygon {
                        coordinates: polygon,
                    })? {
                        Some(Geometry::Polygon { coordinates }) => parts.push(coordinates),
                        Some(Geometry::MultiPolygon { coordinates }) => parts.extend(coordinates),
                        _ => {}
                    }
                }
                Ok((!parts.is_empty()).then_some(Geometry::MultiPolygon { coordinates: parts }))
            }
            Geometry::GeometryCollection { geometries } => {
                let mut parts = Vec::new();
                for geometry in geometries {
                    parts.extend(self.export_parts(geometry)?);
                }
                Ok((!parts.is_empty())
                    .then_some(Geometry::GeometryCollection { geometries: parts }))
            }
            Geometry::Polygon { ref coordinates } => {
                let (area, perimeter) = coordinates::polygon_metrics(coordinates);
                if area > 4.0 * self.precision * perimeter {
                    return Ok(Some(value));
                }
                let part = coordinates::read(&value).map_err(|e| e.to_string())?;
                let snapped = part
                    .set_precision(self.precision, Precision::ValidOutput)
                    .map_err(|e| e.to_string())?;
                if snapped.is_empty().map_err(|e| e.to_string())? {
                    return Ok(None);
                }
                Ok(Some(value))
            }
            _ => Ok(Some(value)),
        }
    }
    fn point(position: Position) -> Geometry {
        Geometry::Point {
            coordinates: position,
        }
    }
    pub(crate) fn position(value: Native) -> SpatialResult<Position> {
        let x = value.get_x().map_err(|e| e.to_string())?;
        let y = value.get_y().map_err(|e| e.to_string())?;
        if value.has_z().map_err(|e| e.to_string())? {
            return Ok(Position::XYZ([
                x,
                y,
                value.get_z().map_err(|e| e.to_string())?,
            ]));
        }
        Ok(Position::xy(x, y))
    }
    pub(crate) fn native_point(&self, position: Position) -> SpatialResult<Native> {
        let coordinates = position.coordinates();
        if !coordinates.iter().all(|v| v.is_finite()) {
            return Err("Point coordinates must be finite".into());
        }
        let [x, y, _] = coordinates;
        let xy = [
            (x / self.precision + 0.5).floor() * self.precision,
            (y / self.precision + 0.5).floor() * self.precision,
        ];
        Native::create_point(CoordSeq::new_from_vec(&[xy]).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())
    }
    fn buffer_parts(value: &Native, metres: f64) -> SpatialResult<Native> {
        if metres <= 0.0
            || !matches!(
                value.geometry_type().map_err(|e| e.to_string())?,
                GeometryTypes::MultiPoint
                    | GeometryTypes::MultiLineString
                    | GeometryTypes::MultiPolygon
                    | GeometryTypes::GeometryCollection
            )
        {
            return value.buffer(metres, 8).map_err(|e| e.to_string());
        }
        let mut parts = Vec::new();
        for index in 0..value.get_num_geometries().map_err(|e| e.to_string())? {
            let part = value.get_geometry_n(index).map_err(|e| e.to_string())?;
            parts.push(Self::buffer_parts(
                &Geom::clone(&part).map_err(|e| e.to_string())?,
                metres,
            )?);
        }
        Native::create_geometry_collection(parts)
            .map_err(|e| e.to_string())?
            .unary_union()
            .map_err(|e| e.to_string())
    }
    fn extent_of(value: &Native) -> SpatialResult<[f64; 4]> {
        let ext = value.get_extent().map_err(|e| e.to_string())?;
        Ok([ext[0], ext[1], ext[2], ext[3]])
    }
    /// Trims a large polygonal operand to the other operand's padded bounding box before
    /// fixed-precision intersection so GEOS's snap-rounding noder does not index distant
    /// vertices. Because the rectangle strictly contains `other` with margin `>= 16 * precision`,
    /// `(big ∩ R) ∩ other == big ∩ other` identically.
    fn preclip_for_intersection(
        &self,
        big: &Native,
        big_points: usize,
        big_extent: [f64; 4],
        other: &Native,
    ) -> SpatialResult<Preclip> {
        if big_points < 512 {
            return Ok(Preclip::Unchanged);
        }
        if !matches!(
            big.geometry_type().map_err(|e| e.to_string())?,
            GeometryTypes::Polygon | GeometryTypes::MultiPolygon
        ) {
            return Ok(Preclip::Unchanged);
        }
        let ext = Self::extent_of(other)?;
        let pad = (self.precision * 16.0).max(1e-3);
        let (x0, y0, x1, y1) = (ext[0] - pad, ext[1] - pad, ext[2] + pad, ext[3] + pad);
        if x1 < big_extent[0] || x0 > big_extent[2] || y1 < big_extent[1] || y0 > big_extent[3] {
            return Ok(Preclip::Empty);
        }
        if x0 <= big_extent[0] && y0 <= big_extent[1] && x1 >= big_extent[2] && y1 >= big_extent[3]
        {
            return Ok(Preclip::Unchanged);
        }
        let Ok(clipped) = big.clip_by_rect(x0, y0, x1, y1) else {
            return Ok(Preclip::Unchanged);
        };
        if clipped.is_empty().map_err(|e| e.to_string())? {
            return Ok(Preclip::Empty);
        }
        if matches!(
            clipped.geometry_type().map_err(|e| e.to_string())?,
            GeometryTypes::Polygon | GeometryTypes::MultiPolygon
        ) && clipped.is_valid().unwrap_or(false)
        {
            Ok(Preclip::Trimmed(clipped))
        } else {
            Ok(Preclip::Unchanged)
        }
    }
    fn union_raw(&self, values: &[Geometry]) -> SpatialResult<Option<Geometry>> {
        // A union can lose any or all of its area components on the map's grid.
        let geometry = Geometry::GeometryCollection {
            geometries: values.to_vec(),
        };
        let collection = match self.on_grid(&geometry)? {
            Some(collection) => collection,
            None => self.reduce(&geometry, true)?,
        };
        Self::json(
            collection
                .unary_union_prec(self.precision)
                .map_err(|e| e.to_string())?,
        )
    }
    fn push_polygons(value: Geometry, out: &mut Vec<atlas_map::Polygon>) {
        match value {
            Geometry::Polygon { coordinates } => out.push(coordinates),
            Geometry::MultiPolygon { coordinates } => out.extend(coordinates),
            Geometry::GeometryCollection { geometries } => {
                for g in geometries {
                    Self::push_polygons(g, out);
                }
            }
            _ => {}
        }
    }
    fn pack_polygons(mut parts: Vec<atlas_map::Polygon>) -> Option<Geometry> {
        match parts.len() {
            0 => None,
            1 => Some(Geometry::Polygon {
                coordinates: parts.remove(0),
            }),
            _ => Some(Geometry::MultiPolygon { coordinates: parts }),
        }
    }
    fn disjoint_polygon_union(&self, values: &[&Geometry]) -> SpatialResult<Option<Geometry>> {
        let mut parts = Vec::new();
        for g in values {
            if let Some(clean) = self.overlay_result(self.read(g)?)? {
                Self::push_polygons(clean, &mut parts);
            }
        }
        Ok(Self::pack_polygons(parts))
    }
    fn collect_polygon_items(
        &self,
        values: &[Geometry],
        pad: f64,
    ) -> SpatialResult<Option<Vec<PolygonItem>>> {
        let mut items = Vec::with_capacity(values.len());
        let mut push_poly = |poly: &atlas_map::Polygon| -> SpatialResult<()> {
            if let Some(ext) = coordinates::polygon_bounds(poly, self.precision)? {
                items.push((
                    [ext[0] - pad, ext[1] - pad, ext[2] + pad, ext[3] + pad],
                    Geometry::Polygon {
                        coordinates: poly.clone(),
                    },
                ));
            }
            Ok(())
        };
        for g in values {
            match g {
                Geometry::Polygon { coordinates } => push_poly(coordinates)?,
                Geometry::MultiPolygon { coordinates } => {
                    for poly in coordinates {
                        push_poly(poly)?;
                    }
                }
                _ => return Ok(None),
            }
        }
        Ok(Some(items))
    }
    /// O(N log N) sweep-line clustering by padded bounding boxes. Active clusters keep
    /// pairwise-disjoint Y intervals in a BTreeMap, so overlapping piles merge into one
    /// active entry in O(log N) instead of O(N^2) per-item R-tree queries.
    fn group_overlapping(mut items: Vec<PolygonItem>) -> Vec<Vec<Geometry>> {
        items.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
        let mut sweep = SweepClusters::default();
        let mut touching = Vec::new();
        for (ext, geom) in items {
            sweep.insert(ext, geom, &mut touching);
        }
        sweep.finish()
    }
    /// Runs `unary_union_prec` only on bounding-box-overlapping polygon clusters so
    /// disjoint landmasses, plains, or lakes never enter GEOS's snap-rounding `KdTree` together.
    fn clustered_polygon_union(&self, values: &[Geometry]) -> SpatialResult<Option<Geometry>> {
        let pad = (self.precision * 16.0).max(1e-3);
        let Some(items) = self.collect_polygon_items(values, pad)? else {
            return self.union_raw(values);
        };
        if items.is_empty() {
            return Ok(None);
        }
        let mut out = Vec::new();
        for cluster in Self::group_overlapping(items) {
            if cluster.len() == 1 {
                if let Some(rounded) = self.on_grid(&cluster[0])? {
                    if let Some(clean) = Self::json(rounded)? {
                        Self::push_polygons(clean, &mut out);
                    }
                    continue;
                }
            }
            if let Some(merged) = self.union_raw(&cluster)? {
                Self::push_polygons(merged, &mut out);
            }
        }
        Ok(Self::pack_polygons(out))
    }
    /// Runs `difference_prec` only on the member polygons of a `MultiPolygon` whose bounds
    /// overlap `b`, keeping distant members out of GEOS's snap-rounding `KdTree`.
    fn multipolygon_difference(
        &self,
        polygons: &[atlas_map::Polygon],
        b_ext: [f64; 4],
        pad: f64,
        b: &Geometry,
    ) -> SpatialResult<Option<Geometry>> {
        let mut kept = Vec::new();
        let mut overlapping = Vec::new();
        for poly in polygons {
            let Some(ext) = coordinates::polygon_bounds(poly, self.precision)? else {
                continue;
            };
            if extent_overlaps(ext, b_ext, pad) {
                overlapping.push(poly.clone());
            } else {
                kept.push(poly.clone());
            }
        }
        if overlapping.is_empty() {
            let full = Geometry::MultiPolygon {
                coordinates: polygons.to_vec(),
            };
            return self.overlay_result(self.read(&full)?);
        }
        if kept.is_empty() {
            let a = Geometry::MultiPolygon {
                coordinates: overlapping,
            };
            let result = self
                .read(&a)?
                .difference_prec(&self.read(b)?, self.precision)
                .map_err(|e| e.to_string())?;
            return self.overlay_result(result);
        }
        let target = Self::pack_polygons(overlapping).expect("non-empty");
        let diff = self
            .read(&target)?
            .difference_prec(&self.read(b)?, self.precision)
            .map_err(|e| e.to_string())?;
        let mut out = Vec::with_capacity(kept.len() + 1);
        for poly in kept {
            let g = Geometry::Polygon { coordinates: poly };
            if let Some(clean) = self.overlay_result(self.read(&g)?)? {
                Self::push_polygons(clean, &mut out);
            }
        }
        if let Some(clean) = self.overlay_result(diff)? {
            Self::push_polygons(clean, &mut out);
        }
        Ok(Self::pack_polygons(out))
    }
}
impl SpatialKernel for NativeGeos {
    fn prepare_area(
        &self,
        area: &Geometry,
    ) -> SpatialResult<std::rc::Rc<dyn atlas_map::spatial::AreaMask>> {
        let native = Box::new(self.read(area)?);
        let area_points = native.get_num_coordinates().map_err(|e| e.to_string())?;
        let area_extent = Self::extent_of(&native)?;
        let prepared =
            yoke::Yoke::try_attach_to_cart(native, |area| area.to_prepared_geom().map(Prepared))
                .map_err(|e| e.to_string())?;
        Ok(std::rc::Rc::new(NativeAreaMask {
            prepared,
            area_points,
            area_extent,
            kernel: Self {
                precision: self.precision,
            },
        }))
    }
    /// A drawn outline that crosses itself is refused without a trace: callers try one here and
    /// rebuild it when it is.
    fn canonical(&self, value: &Geometry) -> SpatialResult<Geometry> {
        let geometry = coordinates::read(value).map_err(|e| e.to_string())?;
        if let Some(refusal) = Self::refusal(&geometry)? {
            return Err(refusal);
        }
        Self::json(self.snap(&geometry, false)?)?
            .ok_or_else(|| "A canonical feature needs nonempty geometry".into())
    }
    fn area(&self, value: &Geometry) -> SpatialResult<f64> {
        self.read(value)?.area().map_err(|e| e.to_string())
    }
    fn length(&self, value: &Geometry) -> SpatialResult<f64> {
        self.read(value)?.length().map_err(|e| e.to_string())
    }
    fn bounds(&self, value: &Geometry) -> SpatialResult<Bounds> {
        if let Some(ext) = coordinates::bounds(value, self.precision)? {
            return Ok(Bounds(ext[0], ext[1], ext[2], ext[3]));
        }
        let extent = self.read(value)?.get_extent().map_err(|e| e.to_string())?;
        Ok(Bounds(extent[0], extent[1], extent[2], extent[3]))
    }
    fn relation(&self, a: &Geometry, b: &Geometry, predicate: Predicate) -> SpatialResult<bool> {
        let pad = (self.precision * 16.0).max(1e-3);
        if let (Some(ba), Some(bb)) = (
            coordinates::bounds(a, self.precision)?,
            coordinates::bounds(b, self.precision)?,
        ) {
            if !extent_overlaps(ba, bb, pad) {
                return Ok(false);
            }
            if matches!(predicate, Predicate::Covers) && !extent_covers(ba, bb, pad) {
                return Ok(false);
            }
        }
        let a = self.read(a)?;
        let b = self.read(b)?;
        match predicate {
            Predicate::Covers => a.covers(&b),
            Predicate::Intersects => a.intersects(&b),
        }
        .map_err(|e| e.to_string())
    }
    fn distance(&self, a: &Geometry, b: &Geometry) -> SpatialResult<f64> {
        self.read(a)?
            .distance(&self.read(b)?)
            .map_err(|e| e.to_string())
    }
    fn overlay(
        &self,
        a: &Geometry,
        b: &Geometry,
        operation: Overlay,
    ) -> SpatialResult<Option<Geometry>> {
        let pad = (self.precision * 16.0).max(1e-3);
        if let (Some(ba), Some(bb)) = (
            coordinates::bounds(a, self.precision)?,
            coordinates::bounds(b, self.precision)?,
        ) {
            if !extent_overlaps(ba, bb, pad) {
                match operation {
                    Overlay::Intersection => return Ok(None),
                    Overlay::Difference => return self.overlay_result(self.read(a)?),
                    Overlay::Union => {
                        if matches!(a, Geometry::Polygon { .. } | Geometry::MultiPolygon { .. })
                            && matches!(b, Geometry::Polygon { .. } | Geometry::MultiPolygon { .. })
                        {
                            return self.disjoint_polygon_union(&[a, b]);
                        }
                    }
                }
            } else if matches!(operation, Overlay::Difference) {
                if let Geometry::MultiPolygon { coordinates } = a {
                    if coordinates.len() > 1 {
                        return self.multipolygon_difference(coordinates, bb, pad, b);
                    }
                }
            }
        }
        let a = self.read(a)?;
        let b = self.read(b)?;
        let result = match operation {
            Overlay::Intersection => {
                let a_pts = a.get_num_coordinates().map_err(|e| e.to_string())?;
                let b_pts = b.get_num_coordinates().map_err(|e| e.to_string())?;
                if a_pts >= 512 && a_pts >= b_pts {
                    let ext = Self::extent_of(&a)?;
                    match self.preclip_for_intersection(&a, a_pts, ext, &b)? {
                        Preclip::Empty => return Ok(None),
                        Preclip::Trimmed(trimmed) => trimmed.intersection_prec(&b, self.precision),
                        Preclip::Unchanged => a.intersection_prec(&b, self.precision),
                    }
                } else if b_pts >= 512 {
                    let ext = Self::extent_of(&b)?;
                    match self.preclip_for_intersection(&b, b_pts, ext, &a)? {
                        Preclip::Empty => return Ok(None),
                        Preclip::Trimmed(trimmed) => a.intersection_prec(&trimmed, self.precision),
                        Preclip::Unchanged => a.intersection_prec(&b, self.precision),
                    }
                } else {
                    a.intersection_prec(&b, self.precision)
                }
            }
            Overlay::Difference => a.difference_prec(&b, self.precision),
            Overlay::Union => a.union_prec(&b, self.precision),
        }
        .map_err(|e| e.to_string())?;
        self.overlay_result(result)
    }
    fn union_all(&self, values: &[Geometry]) -> SpatialResult<Option<Geometry>> {
        if values.is_empty() {
            return Err("Union requires at least one geometry".into());
        }
        if values.len() == 1 {
            if let Some(rounded) = self.on_grid(&values[0])? {
                return Self::json(rounded);
            }
        } else if values
            .iter()
            .all(|v| matches!(v, Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }))
        {
            return self.clustered_polygon_union(values);
        }
        self.union_raw(values)
    }
    fn buffer(&self, value: &Geometry, metres: f64) -> SpatialResult<Option<Geometry>> {
        if !metres.is_finite() {
            return Err("Buffer distance must be finite".into());
        }
        self.overlay_result(Self::buffer_parts(&self.read(value)?, metres)?)
    }
    fn clip_by_rect(&self, value: &Geometry, bounds: Bounds) -> SpatialResult<Option<Geometry>> {
        Self::json(
            self.read(value)?
                .clip_by_rect(bounds.0, bounds.1, bounds.2, bounds.3)
                .map_err(|e| e.to_string())?,
        )
    }
    fn nearest_points(&self, a: &Geometry, b: &Geometry) -> SpatialResult<[Position; 2]> {
        let sequence = self
            .read(a)?
            .nearest_points(&self.read(b)?)
            .map_err(|e| e.to_string())?;
        Ok([
            Position::xy(
                sequence.get_x(0).map_err(|e| e.to_string())?,
                sequence.get_y(0).map_err(|e| e.to_string())?,
            ),
            Position::xy(
                sequence.get_x(1).map_err(|e| e.to_string())?,
                sequence.get_y(1).map_err(|e| e.to_string())?,
            ),
        ])
    }
    fn line_fraction(&self, line: &Geometry, position: Position) -> SpatialResult<f64> {
        self.read(line)?
            .project_normalized(&self.read(&Self::point(position))?)
            .map_err(|e| e.to_string())
    }
    fn line_at(&self, line: &Geometry, fraction: f64) -> SpatialResult<Position> {
        Self::position(
            self.read(line)?
                .interpolate_normalized(fraction)
                .map_err(|e| e.to_string())?,
        )
    }
    fn line_fractions(&self, line: &Geometry, points: &[Position]) -> SpatialResult<Vec<f64>> {
        let line = self.read(line)?;
        points
            .iter()
            .map(|point| {
                line.project_normalized(&self.native_point(*point)?)
                    .map_err(|e| e.to_string())
            })
            .collect()
    }
    fn interior_position(&self, value: &Geometry) -> SpatialResult<Position> {
        Self::position(
            self.read(value)?
                .point_on_surface()
                .map_err(|e| e.to_string())?,
        )
    }
    fn covers_points(&self, mask: &Geometry, points: &[Position]) -> SpatialResult<Vec<bool>> {
        let mask = self.read(mask)?;
        let prepared = mask.to_prepared_geom().map_err(|e| e.to_string())?;
        points
            .iter()
            .map(|point| {
                prepared
                    .covers(&self.native_point(*point)?)
                    .map_err(|e| e.to_string())
            })
            .collect()
    }
    fn with_point_coverage(
        &self,
        mask: &Geometry,
        visit: &mut dyn FnMut(&atlas_map::spatial::PointCoverage<'_>) -> SpatialResult<()>,
    ) -> SpatialResult<()> {
        let mask = self.read(mask)?;
        let prepared = mask.to_prepared_geom().map_err(|e| e.to_string())?;
        visit(&|point| {
            prepared
                .covers(&self.native_point(point)?)
                .map_err(|e| e.to_string())
        })
    }
    fn node_lines(&self, value: &Geometry) -> SpatialResult<Option<Geometry>> {
        Self::json(
            self.read(value)?
                .unary_union_prec(self.precision)
                .map_err(|e| e.to_string())?,
        )
    }
    fn polygonize(&self, value: &Geometry) -> SpatialResult<Vec<Geometry>> {
        let noded = self
            .read(value)?
            .unary_union_prec(self.precision)
            .map_err(|e| e.to_string())?;
        let result = Self::json(Native::polygonize(&[noded]).map_err(|e| e.to_string())?)?;
        Ok(match result {
            None => Vec::new(),
            Some(Geometry::GeometryCollection { geometries }) => geometries,
            Some(value) => vec![value],
        })
    }
    fn clip_trace(&self, value: &Geometry, mask: &Geometry) -> SpatialResult<Option<Geometry>> {
        crate::geometry_trace::clip(self, value, mask)
    }
    fn resample_trace(
        &self,
        value: &Geometry,
        deviation: f64,
        spacing: Option<f64>,
    ) -> SpatialResult<Geometry> {
        crate::geometry_trace::resample(self, value, deviation, spacing)
    }
    fn delaunay_edges(&self, points: &[Position]) -> SpatialResult<Vec<[usize; 2]>> {
        crate::geometry_sites::delaunay(self, points)
    }
    fn voronoi_cells(
        &self,
        sites: &[Position],
        bounds: Bounds,
    ) -> SpatialResult<Vec<Option<Geometry>>> {
        crate::geometry_sites::voronoi(self, sites, bounds)
    }
    fn index(&self, values: &[Geometry]) -> SpatialResult<Box<dyn SpatialIndex + '_>> {
        Ok(Box::new(crate::geometry_sites::NativeIndex::new(
            self, values,
        )?))
    }
    fn boundary(&self, value: &Geometry) -> SpatialResult<Option<Geometry>> {
        Self::json(self.read(value)?.boundary().map_err(|e| e.to_string())?)
    }
    fn relations(
        &self,
        mask: &Geometry,
        values: &[Geometry],
        predicate: Predicate,
    ) -> SpatialResult<Vec<bool>> {
        self.batch_relations(mask, values, predicate)
    }
    fn overlays(
        &self,
        mask: &Geometry,
        values: &[Geometry],
        operation: Overlay,
    ) -> SpatialResult<Vec<Option<Geometry>>> {
        self.batch_overlays(mask, values, operation)
    }
    fn intersection_areas(&self, mask: &Geometry, values: &[Geometry]) -> SpatialResult<Vec<f64>> {
        self.batch_intersection_areas(mask, values)
    }
    fn clip_windows(
        &self,
        value: &Geometry,
        windows: &[Bounds],
    ) -> SpatialResult<Vec<Option<Geometry>>> {
        let input = self.read(value)?;
        windows
            .iter()
            .map(|b| {
                Self::json(
                    input
                        .clip_by_rect(b.0, b.1, b.2, b.3)
                        .map_err(|e| e.to_string())?,
                )
            })
            .collect()
    }
    fn interiors(&self, values: &[Geometry]) -> SpatialResult<Vec<Position>> {
        values
            .iter()
            .map(|value| self.interior_position(value))
            .collect()
    }
    fn polygonize_area(
        &self,
        boundaries: &[Vec<Position>],
        includes: &mut dyn FnMut(Position) -> bool,
    ) -> SpatialResult<Option<Geometry>> {
        self.selected_area(boundaries, includes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_operand_is_read_onto_the_precision_grid() {
        let kernel = NativeGeos::new(0.5).unwrap();
        let square = Geometry::Polygon {
            coordinates: vec![[
                [0.1, 0.2],
                [10.1, 0.1],
                [10.2, 9.9],
                [0.2, 10.1],
                [0.1, 0.2],
            ]
            .into_iter()
            .map(|[x, y]| Position::xy(x, y))
            .collect()],
        };
        let Geometry::Polygon { coordinates } =
            coordinates::write(&kernel.read(&square).unwrap()).unwrap()
        else {
            panic!("A polygon reads as a polygon");
        };
        for point in coordinates.iter().flatten() {
            let [x, y, _] = point.coordinates();
            assert_eq!((x * 2.).fract(), 0.);
            assert_eq!((y * 2.).fract(), 0.);
        }
        assert_eq!(kernel.area(&square).unwrap(), 100.);
    }
    #[test]
    fn an_empty_operand_is_refused_for_being_empty() {
        let kernel = NativeGeos::new(0.001).unwrap();
        let nothing = Geometry::MultiLineString {
            coordinates: Vec::new(),
        };
        let refusal = kernel.read(&nothing).err().unwrap();
        assert!(
            refusal.contains("collapses at its declared precision"),
            "{refusal}"
        );
    }
    #[test]
    fn clipped_fragment_is_reusable_at_the_map_precision() {
        let kernel = NativeGeos::new(0.000001).unwrap();
        let raw = Native::new_from_wkt("POLYGON ((756921.304337 64069.67997, 756921.381122 64071.16284, 756921.505213 64073.559261, 756921.304337 64069.67997))").unwrap();
        let input = coordinates::write(&raw).unwrap();
        assert!(kernel.read_exact(&input).is_err());
        // As an operand the sliver is valid once rounded; only publication refuses it.
        assert!(kernel.read(&input).is_ok());
        let result = kernel.overlay_result(raw).unwrap();
        assert!(result.is_none_or(|geometry| kernel.read(&geometry).is_ok()));
    }
    #[test]
    fn clustered_union_and_partial_multipolygon_difference_match_exact_areas() {
        let k = NativeGeos::new(0.01).unwrap();
        let rect = |x0: f64, y0: f64, x1: f64, y1: f64| Geometry::Polygon {
            coordinates: vec![vec![
                Position::xy(x0, y0),
                Position::xy(x1, y0),
                Position::xy(x1, y1),
                Position::xy(x0, y1),
                Position::xy(x0, y0),
            ]],
        };
        let a = rect(0., 0., 10., 10.);
        let b = rect(5., 0., 15., 10.); // overlaps a -> union area 150
        let c = rect(100., 100., 110., 110.); // disjoint -> area 100
        let merged = k.union_all(&[a, b, c]).unwrap().unwrap();
        assert!((k.area(&merged).unwrap() - 250.).abs() < 1e-6);
        assert_eq!(k.bounds(&merged).unwrap(), Bounds(0., 0., 110., 110.));
        // Subtract a small square from only the first cluster, leaving the disjoint island intact.
        let hole = rect(2., 2., 4., 4.);
        let diff = k
            .overlay(&merged, &hole, Overlay::Difference)
            .unwrap()
            .unwrap();
        assert!((k.area(&diff).unwrap() - 246.).abs() < 1e-6);
        // Disjoint intersection returns None without error.
        let far = rect(500., 500., 510., 510.);
        assert!(k
            .overlay(&merged, &far, Overlay::Intersection)
            .unwrap()
            .is_none());
        assert!(!k.relation(&merged, &far, Predicate::Intersects).unwrap());
    }

    #[test]
    fn sweep_union_merges_overlapping_chains_and_preclip_ignores_mixed_dimension_grazing() {
        let k = NativeGeos::new(0.01).unwrap();
        let rect = |x0: f64, y0: f64, x1: f64, y1: f64| Geometry::Polygon {
            coordinates: vec![vec![
                Position::xy(x0, y0),
                Position::xy(x1, y0),
                Position::xy(x1, y1),
                Position::xy(x0, y1),
                Position::xy(x0, y0),
            ]],
        };
        // 60 overlapping 10x10 squares shifted by 5 -> total width 305, area 3050, plus 20 disjoint islands of 100.
        let mut polys: Vec<_> = (0..60)
            .map(|i| rect(i as f64 * 5., 0., i as f64 * 5. + 10., 10.))
            .collect();
        polys.extend((0..20).map(|i| rect(i as f64 * 20., 50., i as f64 * 20. + 10., 60.)));
        let merged = k.union_all(&polys).unwrap().unwrap();
        assert!((k.area(&merged).unwrap() - 5050.).abs() < 1e-3);

        // Dense (>= 512 vertex) polygon whose clip_by_rect against a touching box produces a boundary line + area.
        let mut ring = Vec::with_capacity(600);
        for i in 0..300 {
            ring.push(Position::xy(i as f64, 0.));
        }
        ring.push(Position::xy(300., 10.));
        for i in (0..=300).rev() {
            ring.push(Position::xy(i as f64, 10.));
        }
        ring.push(Position::xy(0., 0.));
        let dense = Geometry::Polygon {
            coordinates: vec![ring],
        };
        let touching = rect(100., 10., 200., 20.);
        // Must not fail with mixed-dimension GEOS error even when preclipping is triggered.
        let clipped = k.overlay(&dense, &touching, Overlay::Intersection).unwrap();
        assert!(clipped.is_none_or(|g| k.area(&g).unwrap() <= 1e-6));
    }
}
