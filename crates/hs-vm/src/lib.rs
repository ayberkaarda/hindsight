//! Deterministic WebAssembly virtual machine that counts every instruction.
//!
//! The machine knows no files, no time and no random numbers. A call of a
//! function outside the program stops it with [`Exit::Host`]; the caller does
//! the work and hands back the results. So the state after `n` instructions
//! depends on the module and those results only.

// Slots are untyped 64-bit values, so changing the width and the sign of
// numbers is what this crate does. Positions are checked to fit in 32 bits
// when the module is read.

/// Changes with every change of the lowering or of the state, because ticks and
/// saved states of older recordings would mean something else then.
pub const ENGINE_VERSION: u32 = 1;

mod instr;
mod lower;
mod machine;
mod memory;
mod module;
mod num;
mod ops;
mod parts;
mod probe;
mod state;
mod store;
mod text;
mod trap;

pub use instr::{Instr, Op, Shape};
pub use machine::{CallError, Exit, Frame, HostCall, Machine};
pub use memory::{Memory, TRACKED_PAGE, WASM_PAGE};
pub use module::{
    Export, ExternType, FuncType, Function, GlobalType, Import, MemoryType, Module, ModuleError, TableType,
    ValType,
};
pub use parts::{Parts, Table};
pub use probe::{Probe, Step};
pub use state::{State, StateError};
pub use store::{Extern, Func, Global, Limits, LinkError, Store};
pub use trap::Trap;
