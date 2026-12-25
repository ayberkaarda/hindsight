//! The internal instruction set.
//!
//! An instruction has a fixed size of 12 bytes: the operation, three slot
//! numbers and one immediate value. Slots are relative to the current frame:
//! first the parameters and locals, then the operands.

use crate::ops::with_ops;

/// One internal instruction. Executing it takes one tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instr {
    /// The operation.
    pub op: Op,
    /// The slot that receives the result.
    pub d: u16,
    /// The first operand slot.
    pub a: u16,
    /// The second operand slot, or a short immediate value.
    pub b: u16,
    /// An immediate value, address offset, index or branch target.
    pub imm: u32,
}

const _: () = assert!(size_of::<Instr>() == 12);

/// The regular shapes of instructions, see [`crate::ops`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// `d = a op b`
    Binary,
    /// `d = a op imm`, the immediate value is sign-extended for 64 bits
    BinaryImm,
    /// `if a op b goto imm`
    Branch,
    /// `if a op b goto imm`, where `b` is a sign-extended 16-bit value
    BranchImm,
    /// `d = op a`
    Unary,
    /// `d = memory[a + imm]`
    Load,
    /// `memory[a + imm] = b`
    Store,
    /// Described at the operation.
    Special,
}

macro_rules! define {
    (
        cmp { $($c:ident $ci:ident $cb:ident $cbi:ident $cn:literal $ct:ident ($ca:ident, $cc:ident) => $ce:expr, not $not:ident $nb:ident $nbi:ident;)* }
        int { $($i:ident $ii:ident $in:literal $it:ident ($ia:ident, $ib:ident) => $ie:expr;)* }
        try_int { $($t:ident $ti:ident $tn:literal $tt:ident ($ta:ident, $tb:ident) => $te:expr;)* }
        float { $($f:ident $fn:literal $ft:ident ($fa:ident, $fb:ident) => $fe:expr;)* }
        unary { $($u:ident $un:literal $ut:ident ($ua:ident) => $ue:expr;)* }
        try_unary { $($v:ident $vn:literal $vt:ident ($va:ident) => $ve:expr;)* }
        load { $($l:ident $ln:literal $lw:literal ($lb:ident) => $le:expr;)* }
        store { $($s:ident $sn:literal $sw:literal ($sv:ident) => $se:expr;)* }
    ) => {
        /// The operations.
        #[allow(missing_docs, reason = "the regular operations carry the names of the specification")]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[repr(u16)]
        pub enum Op {
            /// First instruction of every function: checks the limits and
            /// clears the frame. `a` = parameters, `imm` = slots.
            Enter,
            /// Always traps.
            Unreachable,
            /// `d = a`
            Copy,
            /// Copies `b` slots from `a` to `d`, lowest first. `d <= a`.
            CopyMany,
            /// `d = imm`, upper half zero
            Const32,
            /// `d = imm`, sign-extended
            Const64,
            /// `d = pool[imm]`
            ConstPool,
            /// `d = if slot[imm] != 0 { a } else { b }`
            Select,
            /// `goto imm`
            Br,
            /// `if a != 0 goto imm`
            BrIf,
            /// `if a == 0 goto imm`
            BrIfNot,
            /// Continues at the `min(a, imm)`-th of the following instructions.
            BrTable,
            /// Calls the function whose code starts at `imm`; its frame starts at `d`.
            Call,
            /// Calls the imported function `imm`; the arguments start at `d`.
            CallImport,
            /// Calls entry `a` of table `b` with type `imm`; the arguments start at `d`.
            CallIndirect,
            /// Leaves the function.
            Return,
            /// Leaves the function with the result in `a`.
            ReturnOne,
            /// Leaves the function with `b` results that start at `a`.
            ReturnMany,
            /// `d = global[imm]`
            GlobalGet,
            /// `global[imm] = a`
            GlobalSet,
            /// `d` = reference to function `imm`
            RefFunc,
            /// `d` = memory size in pages of 64 KiB
            MemorySize,
            /// Grows the memory by `a` pages; `d` = old size or -1
            MemoryGrow,
            /// Copies `b` bytes from `a` to `d` (slots with values)
            MemoryCopy,
            /// Fills `b` bytes from `d` on with the byte in `a`
            MemoryFill,
            /// Copies `b` bytes from offset `a` of data segment `imm` to `d`
            MemoryInit,
            /// Drops data segment `imm`.
            DataDrop,
            /// `d = table[imm][a]`
            TableGet,
            /// `table[imm][a] = b`
            TableSet,
            /// `d` = size of table `imm`
            TableSize,
            /// Grows table `imm` by `b` entries of value `a`; `d` = old size or -1
            TableGrow,
            /// Fills `b` entries of table `imm` from `d` on with `a`
            TableFill,
            /// Copies `b` entries from `a` to `d`; `pool[imm]` = both tables
            TableCopy,
            /// Copies `b` entries from `a` to `d`; `pool[imm]` = segment and table
            TableInit,
            /// Drops element segment `imm`.
            ElemDrop,
            $($c, $ci, $cb, $cbi,)* $($i, $ii,)* $($t, $ti,)*
            $($f,)* $($u,)* $($v,)* $($l,)* $($s,)*
        }

        impl Op {
            /// All operations.
            pub const ALL: &[Self] = &[
                Self::Enter, Self::Unreachable, Self::Copy, Self::CopyMany, Self::Const32, Self::Const64,
                Self::ConstPool, Self::Select, Self::Br, Self::BrIf, Self::BrIfNot, Self::BrTable, Self::Call,
                Self::CallImport, Self::CallIndirect, Self::Return, Self::ReturnOne, Self::ReturnMany,
                Self::GlobalGet, Self::GlobalSet, Self::RefFunc, Self::MemorySize, Self::MemoryGrow,
                Self::MemoryCopy, Self::MemoryFill, Self::MemoryInit, Self::DataDrop, Self::TableGet,
                Self::TableSet, Self::TableSize, Self::TableGrow, Self::TableFill, Self::TableCopy,
                Self::TableInit, Self::ElemDrop,
                $(Self::$c, Self::$ci, Self::$cb, Self::$cbi,)* $(Self::$i, Self::$ii,)*
                $(Self::$t, Self::$ti,)* $(Self::$f,)* $(Self::$u,)* $(Self::$v,)* $(Self::$l,)* $(Self::$s,)*
            ];

            /// The shape and the text name of a regular operation.
            #[must_use]
            pub const fn describe(self) -> (Shape, &'static str) {
                match self {
                    $(Self::$c => (Shape::Binary, $cn), Self::$ci => (Shape::BinaryImm, $cn),
                      Self::$cb => (Shape::Branch, $cn), Self::$cbi => (Shape::BranchImm, $cn),)*
                    $(Self::$i => (Shape::Binary, $in), Self::$ii => (Shape::BinaryImm, $in),)*
                    $(Self::$t => (Shape::Binary, $tn), Self::$ti => (Shape::BinaryImm, $tn),)*
                    $(Self::$f => (Shape::Binary, $fn),)*
                    $(Self::$u => (Shape::Unary, $un),)*
                    $(Self::$v => (Shape::Unary, $vn),)*
                    $(Self::$l => (Shape::Load, $ln),)*
                    $(Self::$s => (Shape::Store, $sn),)*
                    _ => (Shape::Special, ""),
                }
            }

            /// The width of the memory access of a load or store.
            #[must_use]
            pub const fn access_width(self) -> Option<u32> {
                match self {
                    $(Self::$l => Some($lw),)*
                    $(Self::$s => Some($sw),)*
                    _ => None,
                }
            }

            /// The form with an immediate second operand.
            pub(crate) fn with_immediate(self) -> Option<Self> {
                match self {
                    $(Self::$c => Some(Self::$ci),)*
                    $(Self::$i => Some(Self::$ii),)*
                    $(Self::$t => Some(Self::$ti),)*
                    _ => None,
                }
            }

            /// The branching form of a comparison. With `wanted == false` it
            /// branches when the comparison does not hold.
            pub(crate) fn as_branch(self, wanted: bool) -> Option<Self> {
                match (self, wanted) {
                    $((Self::$c, true) => Some(Self::$cb), (Self::$c, false) => Some(Self::$nb),
                      (Self::$ci, true) => Some(Self::$cbi), (Self::$ci, false) => Some(Self::$nbi),)*
                    _ => None,
                }
            }
        }
    };
}

with_ops!(define);

impl Op {
    /// Whether `a op b == b op a`.
    fn commutes(self) -> bool {
        matches!(
            self,
            Self::I32Add
                | Self::I32Mul
                | Self::I32And
                | Self::I32Or
                | Self::I32Xor
                | Self::I32Eq
                | Self::I32Ne
                | Self::I64Add
                | Self::I64Mul
                | Self::I64And
                | Self::I64Or
                | Self::I64Xor
                | Self::I64Eq
                | Self::I64Ne
        )
    }

    /// The operation that gives the same result with the operands exchanged.
    pub(crate) fn flipped(self) -> Option<Self> {
        Some(match self {
            Self::I32LtS => Self::I32GtS,
            Self::I32LtU => Self::I32GtU,
            Self::I32GtS => Self::I32LtS,
            Self::I32GtU => Self::I32LtU,
            Self::I32LeS => Self::I32GeS,
            Self::I32LeU => Self::I32GeU,
            Self::I32GeS => Self::I32LeS,
            Self::I32GeU => Self::I32LeU,
            Self::I64LtS => Self::I64GtS,
            Self::I64LtU => Self::I64GtU,
            Self::I64GtS => Self::I64LtS,
            Self::I64GtU => Self::I64LtU,
            Self::I64LeS => Self::I64GeS,
            Self::I64LeU => Self::I64GeU,
            Self::I64GeS => Self::I64LeS,
            Self::I64GeU => Self::I64LeU,
            _ if self.commutes() => self,
            _ => return None,
        })
    }

    /// Whether the operation works on 64-bit integers.
    pub(crate) fn is_64_bit(self) -> bool {
        self.describe().1.starts_with("i64.")
    }

    /// Whether `imm` is the position of another instruction.
    #[must_use]
    pub fn jumps(self) -> bool {
        matches!(self, Self::Br | Self::BrIf | Self::BrIfNot)
            || matches!(self.describe().0, Shape::Branch | Shape::BranchImm)
    }
}

impl Instr {
    /// The slot of the current frame that receives a result, if there is
    /// exactly one and it is `d`.
    #[must_use]
    pub fn result_slot(&self) -> Option<u16> {
        let writes = match self.op.describe().0 {
            Shape::Binary | Shape::BinaryImm | Shape::Unary | Shape::Load => true,
            Shape::Branch | Shape::BranchImm | Shape::Store => false,
            Shape::Special => matches!(
                self.op,
                Op::Copy
                    | Op::Const32
                    | Op::Const64
                    | Op::ConstPool
                    | Op::Select
                    | Op::GlobalGet
                    | Op::RefFunc
                    | Op::MemorySize
                    | Op::MemoryGrow
                    | Op::TableGet
                    | Op::TableSize
                    | Op::TableGrow
            ),
        };
        writes.then_some(self.d)
    }
}
