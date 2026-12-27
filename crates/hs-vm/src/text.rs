//! Readable form of internal instructions.

use std::fmt::{self, Write};

use crate::instr::{Instr, Op, Shape};
use crate::module::Module;

impl fmt::Display for Instr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { op, d, a, b, imm } = *self;
        let (shape, name) = op.describe();
        let signed = imm as i32;
        match shape {
            Shape::Binary => write!(f, "s{d} = {name} s{a}, s{b}"),
            Shape::BinaryImm => write!(f, "s{d} = {name} s{a}, {signed}"),
            Shape::Branch => write!(f, "br {imm} if {name} s{a}, s{b}"),
            Shape::BranchImm => write!(f, "br {imm} if {name} s{a}, {}", b as i16),
            Shape::Unary => write!(f, "s{d} = {name} s{a}"),
            Shape::Load => write!(f, "s{d} = {name} [s{a} + {imm}]"),
            Shape::Store => write!(f, "{name} [s{a} + {imm}], s{b}"),
            Shape::Special => match op {
                Op::Enter => write!(f, "enter params={a} slots={imm}"),
                Op::Copy => write!(f, "s{d} = s{a}"),
                Op::CopyMany => write!(f, "s{d}.. = s{a}.. count={b}"),
                // The same bits with zeros or with ones in the upper half: -1
                // is the 64-bit number, 0xffffffff the 32-bit one.
                Op::Const32 if signed < 0 => write!(f, "s{d} = {imm:#x}"),
                Op::Const32 | Op::Const64 => write!(f, "s{d} = {signed}"),
                Op::ConstPool => write!(f, "s{d} = pool[{imm}]"),
                Op::Select => write!(f, "s{d} = select s{imm} ? s{a} : s{b}"),
                Op::Br => write!(f, "br {imm}"),
                Op::BrIf => write!(f, "br {imm} if s{a}"),
                Op::BrIfNot => write!(f, "br {imm} if not s{a}"),
                Op::BrTable => write!(f, "br_table s{a} count={imm}"),
                Op::Call => write!(f, "call {imm} args=s{d}.."),
                Op::CallImport => write!(f, "call import {imm} args=s{d}.."),
                Op::CallIndirect => write!(f, "call table{b}[s{a}] type={imm} args=s{d}.."),
                Op::ReturnOne => write!(f, "return s{a}"),
                Op::ReturnMany => write!(f, "return s{a}.. count={b}"),
                Op::GlobalGet => write!(f, "s{d} = global{imm}"),
                Op::GlobalSet => write!(f, "global{imm} = s{a}"),
                Op::RefFunc => write!(f, "s{d} = ref.func {imm}"),
                Op::MemorySize => write!(f, "s{d} = memory.size"),
                Op::MemoryGrow => write!(f, "s{d} = memory.grow s{a}"),
                Op::MemoryCopy => write!(f, "memory.copy s{d}, s{a}, s{b}"),
                Op::MemoryFill => write!(f, "memory.fill s{d}, s{a}, s{b}"),
                Op::MemoryInit => write!(f, "memory.init {imm} s{d}, s{a}, s{b}"),
                Op::DataDrop => write!(f, "data.drop {imm}"),
                Op::TableGet => write!(f, "s{d} = table{imm}[s{a}]"),
                Op::TableSet => write!(f, "table{imm}[s{a}] = s{b}"),
                Op::TableSize => write!(f, "s{d} = table.size {imm}"),
                Op::TableGrow => write!(f, "s{d} = table.grow {imm} s{a}, s{b}"),
                Op::TableFill => write!(f, "table.fill {imm} s{d}, s{a}, s{b}"),
                Op::TableCopy => write!(f, "table.copy pool[{imm}] s{d}, s{a}, s{b}"),
                Op::TableInit => write!(f, "table.init pool[{imm}] s{d}, s{a}, s{b}"),
                Op::ElemDrop => write!(f, "elem.drop {imm}"),
                Op::Unreachable => f.write_str("unreachable"),
                _ => f.write_str("return"),
            },
        }
    }
}

impl Module {
    /// The internal instructions of all functions as text, one line each, with
    /// the position and the offset in the module file.
    #[must_use]
    pub fn listing(&self) -> String {
        let mut text = String::new();
        for (index, function) in self.functions().iter().enumerate() {
            let index = self.imported_funcs() + index as u32;
            let name = self.function_name(index).unwrap_or("");
            // Writing to a string cannot fail.
            let _ = writeln!(text, "function {index} {name}");
            for pc in function.code.clone() {
                let offset = self.offset(pc).unwrap_or(0);
                let _ = writeln!(text, "{pc:5} {offset:#06x}  {}", self.code()[pc as usize]);
            }
        }
        text
    }
}
