//! Packed numerical work structures. No host, database or per-cell object dependencies.
//!
//! | Workload | First choice |
//! |---|---|
//! | Dense samples indexed by cell | A flat `Vec<T>`, slices for readers, one reusable output buffer per worker |
//! | A repeated fallible batch | [`try_collect_into`] fills caller-owned storage and clears partial results on error |
//! | Dense membership or a deduplicated frontier | [`BitSet`], [`Worklist`] |
//! | Several sparse visits to the same dense index space | [`EpochStamps`] resets marks by advancing an epoch |
//! | A FIFO | [`CellQueue`] or `VecDeque<T>` for whole records. [`RecordQueue`] keeps numeric fields in separate columns |
//! | Ranked numeric frontiers | `BinaryHeap` for ordinary ordered keys, [`MultiKeyHeap`] for independent column directions and item ties, [`TopK`] for a bounded selection |
//! | Connected components | [`UnionFind`] tracks sizes. [`ComponentRoots`] retains the representative chosen by the algorithm |
//! | Dense label to its members | [`LabelGroups::rebuild`] fills offsets and contiguous members in source order |
//! | Stable IDs for integer pairs | [`IntPairIndex`]. For sparse identity metadata use a standard map |
//! | Repeated numeric ordering | [`RadixScratch`] reuses its temporary buffers. [`radix_order`] returns a one-shot owned result |
//! | 1D multi-window profile scans | [`PrefixProfile`] answers window drops, mean grades, and local-vs-background contrast in $O(\log n)$ |
//!
//! Run `make test-perf` to compare cold setup and repeated use against standard collections
//! and the previous V2 summit sweep. It prints median microseconds, allocation calls,
//! total bytes allocated per operation and peak live workload bytes. Shared input fixtures
//! are excluded. Warm peak includes scratch retained after the first call. Select a
//! representation from the appropriate size and density. Scratch belongs to a worker
//! or execution workspace and stays out of persistent products.
mod flood;
pub mod grid;
pub mod surface;
pub mod transport;
pub use flood::{claim, compete, contest};
mod groups;
mod heap;
mod membership;
mod pair_index;
mod profile;
mod queues;
mod radix;

pub use groups::{group_by_label, ComponentRoots, LabelGroups, UnionFind};
pub use heap::{Direction, KeyedHeap, MultiKeyHeap, TopK};
pub use membership::{BitSet, EpochStamps, SmallIntSet, Worklist};
pub use pair_index::IntPairIndex;
pub use profile::PrefixProfile;
pub use queues::{CellQueue, RecordQueue};
pub use radix::{radix_order, NumericKey, RadixScratch};

/// Standard packed append buffers; consuming the Vec transfers ownership of its allocation.
pub type CellList = Vec<u32>;
pub type FloatList = Vec<f64>;

/// Replace a batch using the caller's allocation. On error the output is empty.
pub fn try_collect_into<T, E>(
    out: &mut Vec<T>,
    values: impl IntoIterator<Item = Result<T, E>>,
) -> Result<(), E> {
    out.clear();
    let values = values.into_iter();
    out.reserve(values.size_hint().0);
    for value in values {
        match value {
            Ok(value) => out.push(value),
            Err(e) => {
                out.clear();
                return Err(e);
            }
        }
    }
    Ok(())
}
