//! Source lines, functions and variables of a WebAssembly program.
//!
//! Everything comes from the DWARF sections of the module. A module file can
//! come from anyone, so every walk through the data has a limit, and what
//! cannot be read is reported as missing, never guessed.
//!
//! An address is the offset of a WebAssembly instruction from the start of the
//! code section, as in DWARF.

mod index;
mod locate;
mod path;
mod question;
mod scope;
mod value;

pub use index::{Line, SymbolError, Symbols};
pub use locate::{Doubt, Machine, Missing, Owner, Place, Written};
pub use path::PathError;
pub use scope::{Frame, Variable};
pub use value::{Value, tuple_field};
