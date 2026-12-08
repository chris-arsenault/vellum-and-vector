//! Bounded process-wide LRU cache of validated [`Native`] polygon operands stored as
//! binary WKB so repeated reads of large multi-hole world masks (`Sea`, `DeepSea`,
//! `land_union`) deserialize WKB without re-running `IsValidOp::checkHolesInShell`, and
//! hold no GEOS FFI handles or TLS destructors across thread teardown.
use atlas_map::{Geometry, Polygon};
use geos::{Geom, Geometry as Native};
use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

const MIN_VERTICES: usize = 1_024;
const CAPACITY: usize = 16;

struct Entry {
    precision_bits: u64,
    hash: u64,
    source: Geometry,
    wkb: Vec<u8>,
}

static CACHE: OnceLock<Mutex<VecDeque<Entry>>> = OnceLock::new();

fn store() -> &'static Mutex<VecDeque<Entry>> {
    CACHE.get_or_init(|| Mutex::new(VecDeque::with_capacity(CAPACITY)))
}

pub(super) fn large_polygon(value: &Geometry) -> bool {
    vertex_count(value) >= MIN_VERTICES
}

fn vertex_count(value: &Geometry) -> usize {
    match value {
        Geometry::Polygon { coordinates } => coordinates.iter().map(Vec::len).sum(),
        Geometry::MultiPolygon { coordinates } => coordinates.iter().flatten().map(Vec::len).sum(),
        _ => 0,
    }
}

fn mix(mut h: u64, v: u64) -> u64 {
    h ^= v;
    h.wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

fn hash_polygon(mut h: u64, rings: &Polygon) -> u64 {
    h = mix(h, rings.len() as u64);
    for ring in rings {
        let n = ring.len();
        h = mix(h, n as u64);
        let step = (n / 16).max(1);
        let mut i = 0;
        while i < n {
            let [x, y, _] = ring[i].coordinates();
            h = mix(h, x.to_bits());
            h = mix(h, y.to_bits());
            i += step;
        }
    }
    h
}

fn fingerprint(precision_bits: u64, value: &Geometry) -> u64 {
    let h = mix(0xcbf2_9ce4_8422_2325, precision_bits);
    match value {
        Geometry::Polygon { coordinates } => hash_polygon(mix(h, 1), coordinates),
        Geometry::MultiPolygon { coordinates } => {
            let mut acc = mix(h, (coordinates.len() as u64) << 1);
            for poly in coordinates {
                acc = hash_polygon(acc, poly);
            }
            acc
        }
        _ => h,
    }
}

pub(super) fn get(precision: f64, value: &Geometry) -> Option<Native> {
    let bits = precision.to_bits();
    let hash = fingerprint(bits, value);
    let bytes = {
        let Ok(mut list) = store().lock() else {
            return None;
        };
        let idx = list
            .iter()
            .position(|e| e.precision_bits == bits && e.hash == hash && e.source == *value)?;
        let bytes = list[idx].wkb.clone();
        if idx > 0 {
            if let Some(entry) = list.remove(idx) {
                list.push_front(entry);
            }
        }
        bytes
    };
    Native::new_from_wkb(&bytes).ok()
}

pub(super) fn put(precision: f64, value: &Geometry, native: &Native) {
    let Ok(wkb) = native.to_wkb() else {
        return;
    };
    let bits = precision.to_bits();
    let hash = fingerprint(bits, value);
    let Ok(mut list) = store().lock() else {
        return;
    };
    if list
        .iter()
        .any(|e| e.precision_bits == bits && e.hash == hash && e.source == *value)
    {
        return;
    }
    if list.len() >= CAPACITY {
        list.pop_back();
    }
    list.push_front(Entry {
        precision_bits: bits,
        hash,
        source: value.clone(),
        wkb,
    });
}
