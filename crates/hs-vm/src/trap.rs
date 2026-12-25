//! Defined failures of a WebAssembly program.

use serde::{Deserialize, Serialize};

/// Why a program was stopped. The texts are those of the official test suite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, thiserror::Error)]
pub enum Trap {
    /// The `unreachable` instruction was executed.
    #[error("unreachable")]
    Unreachable,
    /// A memory access outside the current size.
    #[error("out of bounds memory access")]
    MemoryOutOfBounds,
    /// A table access outside the current size.
    #[error("out of bounds table access")]
    TableOutOfBounds,
    /// An indirect call through an index outside the table.
    #[error("undefined element")]
    UndefinedElement,
    /// An indirect call through an empty table entry.
    #[error("uninitialized element")]
    UninitializedElement,
    /// An indirect call to a function of another type.
    #[error("indirect call type mismatch")]
    IndirectCallTypeMismatch,
    /// An integer division by zero.
    #[error("integer divide by zero")]
    DivisionByZero,
    /// A result that does not fit in the integer type.
    #[error("integer overflow")]
    IntegerOverflow,
    /// A conversion of NaN to an integer.
    #[error("invalid conversion to integer")]
    InvalidConversion,
    /// Too many nested calls or too many live values.
    #[error("call stack exhausted")]
    StackExhausted,
}
