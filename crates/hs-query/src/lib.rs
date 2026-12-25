//! Moves through a recording and answers questions about its past.
//!
//! A tick is the number of executed instructions. The state at tick `t` is
//! the one after `t` instructions; the instruction executed *at* tick `t`
//! turns it into the state at `t + 1`.

mod line;
mod search;
mod source;
mod timeline;
mod view;
mod watch;

pub use search::Answer;
pub use source::{Scene, address, instructions};
pub use timeline::{Cancel, Keep, QueryError, Timeline};
pub use view::{Position, frames};
pub use watch::Watch;
