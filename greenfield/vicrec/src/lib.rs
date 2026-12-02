#![deny(unsafe_op_in_unsafe_fn)]
//! Reader for VIctory's console-level capture format (`VICREC02`) and a
//! restore of the capture's title memory at the recorded addresses.
//!
//! Format definitions are copied from the user's own capture branch
//! (`<capture checkout>`, `capture/step1-probes`):
//! - `event`: event framing from `record.rs`, with kinds and entry numbers
//!   shared with the recorder through `wire.rs`,
//! - `memfile`: `snapshot.rs` (`memory.bin`, `VICMEM01/02`),
//! - `regions`: `probe.rs` (`regions.txt`),
//! - `pipeline`: `replay.rs` (`CreatePipeline` argument layout).
//!
//! No Windows dependencies; the capture is streamed, never loaded whole.

pub mod args;
pub mod event;
pub mod memfile;
pub mod pipeline;
pub mod regions;
pub mod ranges;

pub use event::{Entry, Event, Parsed, Reader};
