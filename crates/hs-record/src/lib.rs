//! Records WebAssembly programs and replays them bit for bit.
//!
//! A recording holds the module, the results of all calls that left the
//! machine, and snapshots of the state. Everything between two snapshots is
//! computed again. See `docs/format/hsr.md` for the file.

mod chunk;
mod hash;
mod host;
mod model;
mod open;
mod program;
mod record;
mod replay;
mod threads;
mod writer;

pub use chunk::FORMAT_VERSION;
pub use hash::Hash;
pub use host::{Guest, GuestFault, Host, Reply};
pub use hs_vm::ENGINE_VERSION;
pub use model::{Event, Meta, Outcome, PageRuns, SavedState, Segment, Writes};
pub use open::{Damage, OpenError, Recording, Snapshot};
pub use program::{Program, StartError, Stop};
pub use record::{LARGEST_WRITE, Options, RecordError, Spacing, Summary, record};
pub use replay::{Mismatch, Replay, ReplayError, ReplayedCall, Verified, verify};

/// Size of the pages in which changes are stored.
pub const PAGE: usize = hs_vm::TRACKED_PAGE;
