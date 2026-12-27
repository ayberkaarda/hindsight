//! What the interface shows. The TypeScript types are made from these ones,
//! see `just types`.

use serde::Serialize;
use ts_rs::TS;

use crate::ask::Subject;

/// A recording without its states.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Overview {
    /// The recording as it was named when it was opened. Nothing if it was not
    /// opened by its name
    pub path: Option<String>,
    /// Name of the module file
    pub name: String,
    /// Arguments of the program, without its name
    pub arguments: Vec<String>,
    /// Names of the environment variables. Their values can be secret.
    pub environment: Vec<String>,
    /// Names of the directories that the program could see
    pub directories: Vec<String>,
    /// How the program ended. Nothing if the file is damaged before its end
    pub outcome: Option<OutcomeView>,
    /// The last tick
    #[ts(type = "number")]
    pub end: u64,
    /// The snapshots divide the recording into segments
    pub segments: Vec<SegmentView>,
    /// Number of calls that left the machine
    #[ts(type = "number")]
    pub events: u64,
    /// Size of the memory at the end in bytes
    #[ts(type = "number")]
    pub memory: u64,
    /// Size of the recording in bytes
    #[ts(type = "number")]
    pub file_size: u64,
    /// Version of the file format
    pub format: u32,
    /// Where and why the file cannot be read any further
    pub damage: Option<DamageView>,
    /// Whether the program has debug information
    pub symbols: bool,
    /// The source files of the program
    pub files: Vec<FileView>,
}

/// How a program ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase", tag = "kind")]
#[ts(export)]
pub enum OutcomeView {
    /// The main function returned.
    Returned,
    /// The program ended itself.
    Exited {
        /// The code for the caller
        code: u32,
    },
    /// The program failed.
    Trapped {
        /// The kind of failure
        trap: TrapView,
    },
    /// The recording was stopped from outside.
    Stopped,
}

/// The kinds of failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
#[allow(missing_docs, reason = "the names are those of hs_vm::Trap")]
pub enum TrapView {
    Unreachable,
    MemoryOutOfBounds,
    TableOutOfBounds,
    UndefinedElement,
    UninitializedElement,
    IndirectCallTypeMismatch,
    DivisionByZero,
    IntegerOverflow,
    InvalidConversion,
    StackExhausted,
}

/// The part of a run between two snapshots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SegmentView {
    /// Tick of the snapshot before
    #[ts(type = "number")]
    pub start: u64,
    /// Tick of the snapshot at the end
    #[ts(type = "number")]
    pub end: u64,
    /// Number of calls that left the machine
    #[ts(type = "number")]
    pub events: u64,
    /// Number of written pages of 4 KiB
    pub pages: u32,
    /// Whether the snapshot holds the complete memory
    pub complete: bool,
}

/// Damage in a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DamageView {
    /// Where the damaged part begins
    #[ts(type = "number")]
    pub offset: u64,
    /// What is wrong, in English
    pub reason: String,
}

/// A source file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FileView {
    /// The path as the compiler wrote it
    pub path: String,
    /// Whether the text can be shown
    pub available: bool,
}

/// The text of a source file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SourceView {
    /// The path as the compiler wrote it
    pub path: String,
    /// The text
    pub text: String,
    /// Lines that have code, ascending. A breakpoint is possible there.
    pub code: Vec<u32>,
}

/// The program at a tick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StateView {
    /// The tick
    #[ts(type = "number")]
    pub tick: u64,
    /// The functions that are being executed, innermost first, with inlined
    /// ones. Only the innermost ones if there are very many
    pub frames: Vec<FrameView>,
    /// Number of functions of the module that are being executed
    pub depth: u32,
    /// The bytes that the next instruction reads or writes
    pub access: Option<AccessView>,
}

/// A function that is being executed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FrameView {
    /// The name
    pub function: String,
    /// Whether its code is part of the function that called it
    pub inlined: bool,
    /// Number of the source file
    pub file: Option<u32>,
    /// The next line, or the line of the call
    pub line: Option<u32>,
    /// The column, or 0
    pub column: u32,
    /// Offset of the instruction in the module file
    pub offset: u32,
    /// The next internal instruction, or the call
    pub instruction: String,
}

/// An access to the memory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AccessView {
    /// First byte. It can be outside of the memory.
    #[ts(type = "number")]
    pub start: u64,
    /// Number of bytes
    #[ts(type = "number")]
    pub length: u64,
    /// Whether the bytes are written
    pub write: bool,
}

/// A variable of a function.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VariableView {
    /// The name in the source
    pub name: String,
    /// The type as the source names it
    pub ty: String,
    /// Whether it is a parameter
    pub parameter: bool,
    /// Whether another variable of the same name hides it
    pub hidden: bool,
    /// The value
    pub value: ValueView,
    /// Why this may not be the value of the variable
    pub doubt: Option<DoubtView>,
    /// What to ask to find its last write. Nothing if there is no single place
    /// to look at
    pub subject: Option<Subject>,
    /// Where it is in the memory
    pub place: Option<PlaceView>,
}

/// Why a value may be wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DoubtView {
    /// The place may hold something else by now.
    Reused,
    /// The compiler kept only this constant.
    Constant,
    /// The function may not have written it yet.
    Unset,
}

/// Bytes in the memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlaceView {
    /// First byte
    pub start: u32,
    /// Number of bytes
    pub length: u32,
}

/// A value with its parts.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ValueView {
    /// The value in one line, shortened if it is long
    pub text: String,
    /// How its bytes are to be read
    pub form: FormView,
    /// Why there is no value
    pub missing: Option<MissingView>,
    /// The fields, items or the target of a pointer
    pub parts: Vec<PartView>,
}

/// A part of a value.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PartView {
    /// The name of the field, the number of the item, or `*`
    pub name: String,
    /// What to ask to find its last write
    pub subject: Option<Subject>,
    /// The value
    pub value: ValueView,
}

/// How the bytes of a value are to be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FormView {
    /// A signed integer
    Signed,
    /// An unsigned integer
    Unsigned,
    /// A number with a fraction
    Float,
    /// True or false
    Bool,
    /// A Unicode character
    Char,
    /// An unsigned byte that can be a letter
    Letter,
    /// A signed byte that can be a letter
    SignedLetter,
    /// An address in the memory
    Pointer,
    /// Something with parts, or without a value
    Other,
}

/// Why there is no value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum MissingView {
    /// The compiler did not keep it at this place.
    OptimisedOut,
    /// The program has not reached the declaration.
    NotDeclared,
    /// The first instructions of the function have not stored it yet.
    NotStored,
    /// The value is in the middle of a computation.
    OperandStack,
    /// The address is outside of the memory.
    OutsideMemory,
    /// The debug information uses something this program does not know.
    Unsupported,
}

/// Bytes of the memory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MemoryView {
    /// Size of the whole memory
    #[ts(type = "number")]
    pub size: u64,
    /// Address of the first byte
    pub start: u32,
    /// Two hexadecimal digits for each byte
    pub bytes: String,
}

/// The answer to a question or the end of a step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct JumpView {
    /// The tick that was found. For a write, the instruction at this tick
    /// writes. Nothing if there is none
    #[ts(type = "number | null")]
    pub tick: Option<u64>,
    /// What the tick is
    pub reached: Reached,
    /// The bytes that the question was about, if they are in the memory
    pub place: Option<PlaceView>,
    /// Segments that were replayed, in the order of the search
    pub replayed: Vec<u32>,
    /// Number of segments that the index allowed to skip
    pub skipped: u32,
}

/// What a tick is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Reached {
    /// What was looked for
    Found,
    /// The start of the recording, because nothing was found before
    Start,
    /// The end of the recording, because nothing was found after
    End,
    /// Nothing was found, so the position stays the same
    Nothing,
}

/// The run as a profile.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProfileView {
    /// First tick
    #[ts(type = "number")]
    pub start: u64,
    /// The tick after the last one
    #[ts(type = "number")]
    pub end: u64,
    /// The largest number of functions that were being executed at the same
    /// time, for each of the equally long parts
    pub deepest: Vec<u32>,
    /// The average of samples of that number
    pub average: Vec<f32>,
    /// Calls that left the machine
    pub events: Vec<u32>,
    /// Files that the program opened, up to a limit
    pub opened: Vec<OpenedView>,
}

/// A file that the program opened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct OpenedView {
    /// The tick of the call
    #[ts(type = "number")]
    pub tick: u64,
    /// The path as the program wrote it
    pub path: String,
}

/// The machine level of a function at a tick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InternalsView {
    /// The function of the module
    pub function: String,
    /// Position of the next instruction, or of the call
    pub current: u32,
    /// Internal instructions around the current one
    pub code: Vec<CodeView>,
    /// Number of internal instructions of the whole function
    pub length: u32,
    /// The slots of the function: parameters, locals and operands. Before its
    /// first instruction it has only parameters.
    pub slots: Vec<SlotView>,
    /// Whether this processor can run compiled code
    pub compiled: bool,
}

/// An internal instruction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CodeView {
    /// Position in the code
    pub position: u32,
    /// Offset in the module file
    pub offset: u32,
    /// The instruction
    pub text: String,
    /// Number of the source file
    pub file: Option<u32>,
    /// The source line
    pub line: Option<u32>,
    /// The instructions of the processor, if the function can be compiled
    pub machine: Vec<String>,
}

/// A slot of a function.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SlotView {
    /// What the slot holds
    pub kind: SlotKind,
    /// The value: of the declared type for parameters and locals, else as a
    /// hexadecimal number
    pub text: String,
}

/// What a slot holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SlotKind {
    /// A parameter
    Parameter,
    /// A local
    Local,
    /// A value of a computation
    Operand,
}
