//! Slot reads that land on a slot `hold_new` leaves null for an image made while batches sent
//! before it may still run: how often a draw actually reads such a slot, which is the visual impact
//! the `show_new_later` candidate rests on (docs/TASKS.md, "Newly made images show empty for a
//! frame"). Measurement only, as `remade`: no write, no ordering, nothing depends on these counts.
//!
//! `Arena` owns the held addresses (`held_new`) and, per present, the distinct ones a read touched
//! (`held_read_now`); its read path notes each read, and the present boundary adds that present's
//! distinct slots here and clears the set. Two counters: every read, and the distinct slots summed
//! over the presents so far.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Every slot read whose address was held null by `hold_new`.
static READS: AtomicU64 = AtomicU64::new(0);
/// The distinct held slots summed over the presents so far (each present's set counted once).
static DISTINCT: AtomicU64 = AtomicU64::new(0);

/// One slot read landed on a held address.
pub(crate) fn read() {
    READS.fetch_add(1, Relaxed);
}

/// The present ended with `distinct` held slots read during it.
pub(crate) fn end_present(distinct: usize) {
    if distinct > 0 {
        DISTINCT.fetch_add(distinct as u64, Relaxed);
    }
}

pub fn reads() -> u64 {
    READS.load(Relaxed)
}

pub fn distinct() -> u64 {
    DISTINCT.load(Relaxed)
}

/// The stats line's part (`reads of a slot held null ...`).
pub fn report() -> String {
    format!("reads of a slot held null for a new image's memory {} ({} distinct slots so far)", reads(), distinct())
}