//! Typed paged numerical state with host-owned disposable scratch.
// Arconis: docs/architecture/subsystems.arconis#item=numerical — working numerical representation read and written by generation.
mod band;
mod band_list;
mod cache;
mod coverage;
mod memory;
mod sample;
mod scratch;
pub use band::{Band, BlockSource, ReadBand, ReadBlock, ReadValues, WriteBlock, WriteValues};
pub use band_list::BandList;
pub use cache::{BlockCache, CacheStats, SharedCache};
pub use coverage::Coverage;
pub use memory::MemoryBudget;
pub use sample::Sample;
pub use scratch::{BlockScratch, RandomAccessFile};

/// A band is held and paged in blocks of this many values.
pub const BLOCK_SHIFT: usize = 14;
pub const BLOCK_CELLS: usize = 1 << BLOCK_SHIFT;
