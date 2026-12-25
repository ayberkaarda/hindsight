//! From internal instructions to x86-64.
//!
//! | Register | Meaning |
//! |---|---|
//! | `rbx` | first slot of the running function |
//! | `rbp` | instructions until the limit |
//! | `r11` | behind the last called function |
//! | `r12`, `r13` | bytes and length of the memory |
//! | `r14` | map of written pages |
//! | `r15` | the [`Context`] |
//! | `rax`, `rcx`, `rdx` | free inside of one instruction |
//! | `rsi`, `rdi`, `r8`, `r9`, `r10`, `xmm2` to `xmm9` | values of slots |
//!
//! Before a jump through the table of entries, `edx` is the position of the
//! instruction that comes next.

use std::collections::HashMap;
use std::mem::offset_of;

use hs_vm::{Frame, Func, Instr, Module, Op, Shape, TRACKED_PAGE};
use iced_x86::code_asm::*;
use iced_x86::{BlockEncoderOptions, IcedError};

use crate::cache::Cache;
use crate::enter::{Context, Reason, Table};

/// The names of one register.
#[derive(Clone, Copy)]
pub(crate) struct Reg {
    pub q: AsmRegister64,
    pub d: AsmRegister32,
    w: AsmRegister16,
    b: AsmRegister8,
}

const VALUES: [Reg; 5] = [
    Reg { q: rsi, d: esi, w: si, b: sil },
    Reg { q: rdi, d: edi, w: di, b: dil },
    Reg { q: r8, d: r8d, w: r8w, b: r8b },
    Reg { q: r9, d: r9d, w: r9w, b: r9b },
    Reg { q: r10, d: r10d, w: r10w, b: r10b },
];
pub(crate) const FLOATS: [AsmRegisterXmm; 8] = [xmm2, xmm3, xmm4, xmm5, xmm6, xmm7, xmm8, xmm9];

const FRAME: i32 = size_of::<Frame>() as i32;
/// More slots than this are copied or cleared by one repeated instruction.
const FEW: usize = 16;

/// A field of the context.
macro_rules! context {
    ($field:ident) => {
        ptr(r15 + offset_of!(Context, $field) as i32)
    };
}

/// An instruction with the registers of the width of the operation.
macro_rules! sized {
    ($asm:expr, $wide:expr, $op:ident, $a:expr, $b:expr) => {
        if $wide { $asm.$op($a.q, $b.q)? } else { $asm.$op($a.d, $b.d)? }
    };
}

/// The same with a number, sign-extended to 64 bits.
macro_rules! sized_imm {
    ($asm:expr, $wide:expr, $op:ident, $a:expr, $imm:expr) => {
        if $wide { $asm.$op($a.q, $imm)? } else { $asm.$op($a.d, $imm)? }
    };
}

pub(crate) type Done = Result<(), IcedError>;

/// Code for the end of a function, out of the way of the usual path.
enum Cold {
    /// Leaves in front of an instruction. `back` instructions of the block
    /// were not executed.
    Leave { label: CodeLabel, pc: u32, back: u32, reason: Reason },
    /// Replaces a computed NaN by the canonical one.
    Nan { label: CodeLabel, back: CodeLabel, value: AsmRegisterXmm, double: bool },
    /// Marks the first page of an access that can touch two.
    Border { label: CodeLabel, back: CodeLabel, width: i32 },
}

/// Most instructions of the processor in one function. The assembler needs about
/// 250 bytes for each of them, and nothing can interrupt it.
const MOST_INSTRUCTIONS: usize = 500_000;

/// The code of a function, not bound to an address.
pub(crate) struct Compiled {
    pub bytes: Vec<u8>,
    /// Positions of internal instructions where the code can be entered, and
    /// where their code is
    pub entries: Vec<(u32, u32)>,
    /// Where the code of each internal instruction begins, and at the end where
    /// the code for the rare cases does
    pub offsets: Vec<u32>,
}

/// The code between Rust and the functions.
pub(crate) struct Border {
    pub bytes: Vec<u8>,
    pub leave: usize,
    pub missing: usize,
}

pub(crate) struct Compiler<'m> {
    pub asm: CodeAssembler,
    module: &'m Module,
    /// Position of the current instruction
    pc: u32,
    /// Instructions from the current one to the end of its block
    rest: u32,
    values: Cache<{ VALUES.len() }>,
    floats: Cache<{ FLOATS.len() }>,
    /// For each register for floats whether it holds all 64 bits of its slot
    whole: [bool; FLOATS.len()],
    cold: Vec<Cold>,
    tracking: bool,
    /// The blocks of the function
    labels: HashMap<u32, CodeLabel>,
}

pub(crate) fn slot(number: u16) -> AsmMemoryOperand {
    qword_ptr(rbx + i32::from(number) * 8)
}

/// Where a field of a table is, counted from the first table.
fn table_field(table: u32, offset: usize) -> i32 {
    table as i32 * size_of::<Table>() as i32 + offset as i32
}

/// What comes after an instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    /// The block goes on.
    None,
    /// The block ends, and the next one is only reached from here.
    Falls,
    /// The interpreter or a called function continues with the next one.
    Returns,
}

fn end(op: Op) -> End {
    match op {
        Op::Call | Op::CallImport | Op::CallIndirect => End::Returns,
        _ if op.jumps() => End::Falls,
        _ if in_code(op) => End::None,
        _ => End::Returns,
    }
}

/// Whether there is code for the operation. The interpreter does the others.
fn in_code(op: Op) -> bool {
    op.describe().0 != Shape::Special
        || op.jumps()
        || matches!(
            op,
            Op::Enter
                | Op::Copy
                | Op::CopyMany
                | Op::Const32
                | Op::Const64
                | Op::ConstPool
                | Op::Select
                | Op::GlobalGet
                | Op::GlobalSet
                | Op::MemorySize
                | Op::RefFunc
                | Op::TableGet
                | Op::TableSize
                | Op::MemoryCopy
                | Op::MemoryFill
        )
}

/// A block of a function.
struct Block {
    start: u32,
    end: u32,
    /// Whether it can be reached from other places than the block before
    entry: bool,
    label: CodeLabel,
}

fn blocks(asm: &mut CodeAssembler, module: &Module, function: usize) -> Vec<Block> {
    let range = module.functions()[function].code.clone();
    let code = &module.code()[range.start as usize..range.end as usize];
    // 1: a block begins here, 2: it can be reached from anywhere
    let mut starts = vec![0_u8; code.len() + 1];
    starts[0] = 2;
    for (index, instr) in code.iter().enumerate() {
        if instr.op.jumps() {
            starts[(instr.imm - range.start) as usize] = 2;
        }
        let next = &mut starts[index + 1];
        match end(instr.op) {
            End::None => {}
            End::Falls => *next = (*next).max(1),
            End::Returns => *next = 2,
        }
        if instr.op == Op::BrTable {
            starts[index + 1..=index + 1 + instr.imm as usize].fill(2);
        }
    }
    let mut blocks: Vec<Block> = Vec::new();
    for (index, start) in starts[..code.len()].iter().enumerate().filter(|(_, start)| **start > 0) {
        let start_pc = range.start + index as u32;
        if let Some(last) = blocks.last_mut() {
            last.end = start_pc;
        }
        blocks.push(Block { start: start_pc, end: range.end, entry: *start == 2, label: asm.create_label() });
    }
    blocks
}

/// Compiles a function. Without `tracking` the map of written pages stays as it
/// is. Returns nothing if the code would be too long.
pub(crate) fn function(
    module: &Module,
    function: usize,
    tracking: bool,
) -> Result<Option<Compiled>, IcedError> {
    let mut asm = CodeAssembler::new(64)?;
    let mut blocks = blocks(&mut asm, module, function);
    let mut compiler = Compiler {
        asm,
        module,
        pc: 0,
        rest: 0,
        values: Cache::default(),
        floats: Cache::default(),
        whole: [false; FLOATS.len()],
        cold: Vec::new(),
        tracking,
        labels: blocks.iter().map(|block| (block.start, block.label)).collect(),
    };
    // For each internal instruction the number of its first instruction
    let mut firsts = Vec::new();
    for block in &mut blocks {
        if block.entry {
            compiler.values.clear();
            compiler.floats.clear();
        }
        compiler.asm.set_label(&mut block.label)?;
        compiler.block(block, &mut firsts)?;
        if compiler.is_too_long() {
            return Ok(None);
        }
    }
    firsts.push(compiler.asm.instructions().len());
    compiler.rare_cases()?;
    let options = BlockEncoderOptions::RETURN_NEW_INSTRUCTION_OFFSETS;
    let result = compiler.asm.assemble_options(0, options)?.inner;
    let count = result.new_instruction_offsets.len();
    // An instruction without code of its own has the place of the next one.
    let offset = |first: usize| {
        if first < count { result.new_instruction_offsets[first] } else { result.code_buffer.len() as u32 }
    };
    let offsets: Vec<_> = firsts.into_iter().map(offset).collect();
    let start = module.functions()[function].code.start;
    let entries = blocks.iter().filter(|block| block.entry);
    let entries = entries.map(|block| (block.start, offsets[(block.start - start) as usize])).collect();
    Ok(Some(Compiled { bytes: result.code_buffer, entries, offsets }))
}

impl Compiler<'_> {
    fn block(&mut self, block: &Block, firsts: &mut Vec<usize>) -> Done {
        let code = &self.module.code()[block.start as usize..block.end as usize];
        // An instruction for the interpreter is not counted here.
        let own = code.last().is_some_and(|last| in_code(last.op) || is_call_or_return(last.op));
        let count = code.len() as u32 - u32::from(!own);
        firsts.push(self.asm.instructions().len());
        if count > 0 {
            let limit = self.asm.create_label();
            self.cold.push(Cold::Leave { label: limit, pc: block.start, back: count, reason: Reason::Limit });
            self.asm.sub(rbp, count as i32)?;
            self.asm.jb(limit)?;
        }
        for (index, instr) in code.iter().enumerate() {
            if index > 0 {
                firsts.push(self.asm.instructions().len());
            }
            self.pc = block.start + index as u32;
            self.rest = count - (index as u32).min(count);
            self.values.next_instruction();
            self.floats.next_instruction();
            self.instruction(*instr)?;
            if self.is_too_long() {
                break;
            }
        }
        Ok(())
    }

    fn is_too_long(&self) -> bool {
        // A rare case has at most five instructions.
        self.asm.instructions().len() + self.cold.len() * 5 > MOST_INSTRUCTIONS
    }

    fn rare_cases(&mut self) -> Done {
        for case in std::mem::take(&mut self.cold) {
            match case {
                Cold::Leave { mut label, pc, back, reason } => {
                    self.asm.set_label(&mut label)?;
                    if back > 0 {
                        self.asm.add(rbp, back as i32)?;
                    }
                    self.leave_at(pc, reason)?;
                }
                Cold::Nan { mut label, back, value, double } => {
                    self.asm.set_label(&mut label)?;
                    if double {
                        self.asm.mov(rax, 0x7ff8_0000_0000_0000_u64)?;
                        self.asm.movq(value, rax)?;
                    } else {
                        self.asm.mov(eax, 0x7fc0_0000_u32)?;
                        self.asm.movd(value, eax)?;
                    }
                    self.asm.jmp(back)?;
                }
                Cold::Border { mut label, back, width } => {
                    self.asm.set_label(&mut label)?;
                    self.asm.lea(rdx, ptr(rcx - width))?;
                    self.asm.shr(rdx, TRACKED_PAGE.trailing_zeros() as i32)?;
                    self.asm.mov(byte_ptr(r14 + rdx), 1)?;
                    self.asm.jmp(back)?;
                }
            }
        }
        Ok(())
    }

    fn leave_at(&mut self, pc: u32, reason: Reason) -> Done {
        self.asm.mov(edx, pc)?;
        self.asm.mov(eax, reason as u32)?;
        self.asm.jmp(qword_ptr(context!(leave)))
    }

    /// Where to jump if the interpreter has to execute the current instruction.
    pub fn otherwise(&mut self) -> CodeLabel {
        let label = self.asm.create_label();
        self.cold.push(Cold::Leave { label, pc: self.pc, back: self.rest, reason: Reason::Interpret });
        label
    }

    /// The value of a slot in a register.
    fn value(&mut self, number: u16) -> Result<Reg, IcedError> {
        if let Some(index) = self.values.find(number) {
            return Ok(VALUES[index]);
        }
        let register = VALUES[self.values.take(number)];
        self.asm.mov(register.q, slot(number))?;
        Ok(register)
    }

    pub fn integer_value(&mut self, number: u16) -> Result<Reg, IcedError> {
        self.value(number)
    }

    /// A register for the new value of a slot. It is another one than those of
    /// the operands.
    fn result(&mut self, number: u16) -> Reg {
        self.floats.forget(number);
        VALUES[self.values.take(number)]
    }

    pub fn store_result(&mut self, number: u16, register: Reg) -> Done {
        self.asm.mov(slot(number), register.q)
    }

    /// Stores `rax` as the new value of a slot.
    pub fn store_rax(&mut self, number: u16) -> Done {
        let result = self.result(number);
        self.asm.mov(result.q, rax)?;
        self.store_result(number, result)
    }

    /// The value of a slot in a register for floating-point numbers.
    pub fn float(&mut self, number: u16, double: bool) -> Result<AsmRegisterXmm, IcedError> {
        if let Some(index) = self.floats.find(number) {
            return Ok(FLOATS[index]);
        }
        let index = self.floats.take(number);
        let register = FLOATS[index];
        // The upper half of a 32-bit slot is zero, except in a state from a
        // damaged file.
        self.whole[index] = double;
        if double {
            self.asm.movq(register, slot(number))?;
        } else {
            self.asm.movd(register, dword_ptr(slot(number)))?;
        }
        Ok(register)
    }

    /// A register for a new floating-point value of a slot.
    pub fn float_result(&mut self, number: u16) -> AsmRegisterXmm {
        self.values.forget(number);
        let index = self.floats.take(number);
        self.whole[index] = true;
        FLOATS[index]
    }

    /// The upper half of a 32-bit value is zero in the register.
    pub fn store_float(&mut self, number: u16, register: AsmRegisterXmm) -> Done {
        self.asm.movq(slot(number), register)
    }

    /// Replaces a NaN by the canonical one.
    pub fn canonical(&mut self, value: AsmRegisterXmm, double: bool) -> Done {
        let (label, mut back) = (self.asm.create_label(), self.asm.create_label());
        self.cold.push(Cold::Nan { label, back, value, double });
        if double {
            self.asm.ucomisd(value, value)?;
        } else {
            self.asm.ucomiss(value, value)?;
        }
        self.asm.jp(label)?;
        self.asm.set_label(&mut back)
    }

    fn copy(&mut self, to: u16, from: u16) -> Done {
        if let Some(index) = self.floats.find(from).filter(|index| self.whole[*index]) {
            let result = self.float_result(to);
            self.asm.movaps(result, FLOATS[index])?;
            return self.store_float(to, result);
        }
        let value = self.value(from)?;
        let result = self.result(to);
        self.asm.mov(result.q, value.q)?;
        self.store_result(to, result)
    }

    /// Copies slots, lowest first.
    fn copy_many(&mut self, to: u16, from: u16, count: u16) -> Done {
        if usize::from(count) <= FEW {
            for index in 0..count {
                self.values.next_instruction();
                self.floats.next_instruction();
                self.copy(to + index, from + index)?;
            }
            return Ok(());
        }
        self.values.clear();
        self.floats.clear();
        self.asm.lea(rdi, slot(to))?;
        self.asm.lea(rsi, slot(from))?;
        self.asm.mov(ecx, u32::from(count))?;
        self.asm.rep().movsq()
    }

    fn instruction(&mut self, instr: Instr) -> Done {
        let Instr { op, d, a, b, imm } = instr;
        let number = imm as i32;
        match op.describe().0 {
            Shape::Binary if op.describe().1.starts_with('i') => {
                self.integer(op, d, a, Operand::Slot(b))?;
            }
            Shape::Binary => self.float_binary(op, d, a, b)?,
            Shape::BinaryImm => self.integer(op, d, a, Operand::Number(number))?,
            Shape::Branch => {
                self.compare(op, a, Operand::Slot(b))?;
                self.jump_if(op, self.labels[&imm])?;
            }
            Shape::BranchImm => {
                self.compare(op, a, Operand::Number(i32::from(b as i16)))?;
                self.jump_if(op, self.labels[&imm])?;
            }
            Shape::Unary => self.unary(op, d, a)?,
            Shape::Load => self.load(op, d, a, imm)?,
            Shape::Store => self.store(op, a, b, imm)?,
            Shape::Special => match op {
                Op::Enter => self.enter(a, imm)?,
                Op::Copy => self.copy(d, a)?,
                Op::CopyMany => self.copy_many(d, a, b)?,
                Op::Const32 => {
                    let result = self.result(d);
                    self.asm.mov(result.d, imm)?;
                    self.store_result(d, result)?;
                }
                Op::Const64 => {
                    let result = self.result(d);
                    self.asm.mov(result.q, i64::from(number))?;
                    self.store_result(d, result)?;
                }
                Op::ConstPool => {
                    let result = self.result(d);
                    self.asm.mov(result.q, self.module.pool()[imm as usize])?;
                    self.store_result(d, result)?;
                }
                Op::Select => {
                    let (one, other) = (self.value(a)?, self.value(b)?);
                    let condition = self.value(imm as u16)?;
                    let result = self.result(d);
                    self.asm.mov(result.q, other.q)?;
                    self.asm.test(condition.d, condition.d)?;
                    self.asm.cmovne(result.q, one.q)?;
                    self.store_result(d, result)?;
                }
                Op::Br => self.asm.jmp(self.labels[&imm])?,
                Op::BrIf | Op::BrIfNot => {
                    let value = self.value(a)?;
                    self.asm.test(value.d, value.d)?;
                    if op == Op::BrIf {
                        self.asm.jne(self.labels[&imm])?;
                    } else {
                        self.asm.je(self.labels[&imm])?;
                    }
                }
                Op::BrTable => {
                    let value = self.value(a)?;
                    self.asm.mov(edx, value.d)?;
                    self.asm.mov(eax, imm)?;
                    self.asm.cmp(edx, eax)?;
                    self.asm.cmova(edx, eax)?;
                    self.asm.add(edx, self.pc as i32 + 1)?;
                    self.go()?;
                }
                Op::Call => {
                    self.push_frame()?;
                    self.asm.add(rbx, i32::from(d) * 8)?;
                    self.asm.mov(edx, imm)?;
                    self.go()?;
                }
                Op::CallIndirect => self.call_indirect(instr)?,
                Op::Return => self.leave_function(0, 0)?,
                Op::ReturnOne => self.leave_function(a, 1)?,
                Op::ReturnMany => self.leave_function(a, b)?,
                Op::GlobalGet => {
                    self.global(imm)?;
                    let result = self.result(d);
                    self.asm.mov(result.q, qword_ptr(rax))?;
                    self.store_result(d, result)?;
                }
                Op::GlobalSet => {
                    self.global(imm)?;
                    let value = self.value(a)?;
                    self.asm.mov(qword_ptr(rax), value.q)?;
                }
                Op::MemorySize => {
                    let result = self.result(d);
                    self.asm.mov(result.q, r13)?;
                    self.asm.shr(result.q, hs_vm::WASM_PAGE.trailing_zeros() as i32)?;
                    self.store_result(d, result)?;
                }
                Op::RefFunc => {
                    self.asm.mov(rax, context!(func_addresses))?;
                    self.asm.mov(eax, dword_ptr(rax + imm as i32 * 4))?;
                    self.asm.add(rax, 1)?;
                    self.store_rax(d)?;
                }
                Op::TableSize => {
                    self.asm.mov(rax, context!(tables))?;
                    self.asm.mov(rax, qword_ptr(rax + table_field(imm, offset_of!(Table, length))))?;
                    self.store_rax(d)?;
                }
                Op::TableGet => {
                    self.table_entry(imm, a)?;
                    self.store_rax(d)?;
                }
                Op::MemoryCopy => self.move_bytes(d, true, a, b)?,
                Op::MemoryFill => self.move_bytes(d, false, a, b)?,
                _ => self.leave_at(self.pc, Reason::Interpret)?,
            },
        }
        Ok(())
    }

    /// The first instruction of a function: checks the limits and clears the
    /// slots from `first` to `count`.
    fn enter(&mut self, first: u16, count: u32) -> Done {
        let otherwise = self.otherwise();
        self.asm.lea(rax, ptr(rbx + count as i32 * 8))?;
        self.asm.cmp(rax, context!(stack_limit))?;
        self.asm.ja(otherwise)?;
        self.asm.cmp(r11, context!(frames_limit))?;
        self.asm.ja(otherwise)?;
        let mut first = i32::from(first);
        let count = count as i32;
        if (count - first) as usize > 2 * FEW {
            self.asm.lea(rdi, qword_ptr(rbx + first * 8))?;
            self.asm.xor(eax, eax)?;
            self.asm.mov(ecx, count - first)?;
            return self.asm.rep().stosq();
        }
        if first < count {
            self.asm.xorps(xmm0, xmm0)?;
        }
        while first + 1 < count {
            self.asm.movups(xmmword_ptr(rbx + first * 8), xmm0)?;
            first += 2;
        }
        if first < count {
            self.asm.movq(qword_ptr(rbx + first * 8), xmm0)?;
        }
        Ok(())
    }

    /// Goes on at the instruction `edx`.
    fn go(&mut self) -> Done {
        self.asm.mov(rax, context!(entries))?;
        self.asm.jmp(qword_ptr(rax + rdx * 8))
    }

    /// Remembers where the current function continues.
    fn push_frame(&mut self) -> Done {
        self.asm.mov(rax, rbx)?;
        self.asm.sub(rax, context!(stack))?;
        self.asm.shr(rax, 3)?;
        self.asm.mov(dword_ptr(r11 + offset_of!(Frame, return_pc) as i32), self.pc + 1)?;
        self.asm.mov(dword_ptr(r11 + offset_of!(Frame, return_base) as i32), eax)?;
        self.asm.mov(eax, dword_ptr(context!(instance)))?;
        self.asm.mov(dword_ptr(r11 + offset_of!(Frame, return_instance) as i32), eax)?;
        self.asm.add(r11, FRAME)
    }

    fn leave_function(&mut self, first: u16, count: u16) -> Done {
        let frame = |offset: usize| dword_ptr(r11 + (offset as i32 - FRAME));
        let otherwise = self.otherwise();
        // The outermost function, whose position is behind all others, and
        // functions called by another instance
        self.asm.mov(edx, frame(offset_of!(Frame, return_pc)))?;
        self.asm.cmp(rdx, qword_ptr(context!(entries_length)))?;
        self.asm.jae(otherwise)?;
        self.asm.mov(eax, frame(offset_of!(Frame, return_instance)))?;
        self.asm.cmp(eax, dword_ptr(context!(instance)))?;
        self.asm.jne(otherwise)?;
        if first > 0 {
            self.copy_many(0, first, count)?;
        }
        self.asm.mov(eax, frame(offset_of!(Frame, return_base)))?;
        self.asm.mov(rcx, context!(stack))?;
        self.asm.lea(rbx, ptr(rcx + rax * 8))?;
        self.asm.sub(r11, FRAME)?;
        self.go()
    }

    /// Loads the entry of a table with the index in a slot into `rax`.
    fn table_entry(&mut self, table: u32, index: u16) -> Done {
        let otherwise = self.otherwise();
        let index = self.value(index)?;
        self.asm.mov(eax, index.d)?;
        self.asm.mov(rcx, context!(tables))?;
        self.asm.cmp(rax, qword_ptr(rcx + table_field(table, offset_of!(Table, length))))?;
        self.asm.jae(otherwise)?;
        self.asm.mov(rcx, qword_ptr(rcx + table_field(table, offset_of!(Table, entries))))?;
        self.asm.mov(rax, qword_ptr(rcx + rax * 8))
    }

    fn call_indirect(&mut self, instr: Instr) -> Done {
        let otherwise = self.otherwise();
        self.table_entry(u32::from(instr.b), instr.a)?;
        self.asm.sub(rax, 1)?;
        self.asm.jb(otherwise)?;
        self.asm.cmp(rax, qword_ptr(context!(funcs_length)))?;
        self.asm.jae(otherwise)?;
        const { assert!(size_of::<Func>() == 12) };
        self.asm.lea(rax, ptr(rax + rax * 2))?;
        self.asm.mov(rcx, context!(funcs))?;
        self.asm.lea(rcx, ptr(rcx + rax * 4))?;
        self.asm.mov(rdx, context!(types))?;
        self.asm.mov(edx, dword_ptr(rdx + instr.imm as i32 * 4))?;
        self.asm.cmp(edx, dword_ptr(rcx + offset_of!(Func, ty) as i32))?;
        self.asm.jne(otherwise)?;
        self.asm.mov(edx, dword_ptr(rcx + offset_of!(Func, instance) as i32))?;
        self.asm.cmp(edx, dword_ptr(context!(instance)))?;
        self.asm.jne(otherwise)?;
        self.push_frame()?;
        self.asm.mov(edx, dword_ptr(rcx + offset_of!(Func, start) as i32))?;
        self.asm.add(rbx, i32::from(instr.d) * 8)?;
        self.go()
    }

    /// The address of a global in `rax`.
    fn global(&mut self, index: u32) -> Done {
        self.asm.mov(rax, context!(global_addresses))?;
        self.asm.mov(eax, dword_ptr(rax + index as i32 * 4))?;
        self.asm.shl(rax, size_of::<hs_vm::Global>().trailing_zeros() as i32)?;
        self.asm.add(rax, context!(globals))
    }

    /// Copies bytes inside the memory from the address in a slot, or fills them
    /// with its value. The interpreter does what is longer than a page and
    /// what overlaps.
    fn move_bytes(&mut self, to: u16, copies: bool, value: u16, count: u16) -> Done {
        let otherwise = self.otherwise();
        let count = self.value(count)?;
        self.asm.mov(ecx, count.d)?;
        let to = self.value(to)?;
        self.asm.mov(edx, to.d)?;
        let value = self.value(value)?;
        self.asm.mov(eax, value.d)?;
        // From here on all registers for slots are free.
        self.values.clear();
        self.asm.cmp(ecx, TRACKED_PAGE as i32)?;
        self.asm.ja(otherwise)?;
        self.asm.lea(r8, ptr(rdx + rcx))?;
        self.asm.cmp(r8, r13)?;
        self.asm.ja(otherwise)?;
        if copies {
            self.asm.lea(r9, ptr(rax + rcx))?;
            self.asm.cmp(r9, r13)?;
            self.asm.ja(otherwise)?;
            self.asm.mov(r9, rdx)?;
            self.asm.sub(r9, rax)?;
            self.asm.cmp(r9, rcx)?;
            self.asm.jb(otherwise)?;
        }
        let mut done = self.asm.create_label();
        self.asm.test(ecx, ecx)?;
        self.asm.je(done)?;
        // The first and the last page; there is none between them.
        self.asm.lea(rdi, ptr(r12 + rdx))?;
        self.asm.shr(rdx, TRACKED_PAGE.trailing_zeros() as i32)?;
        self.asm.mov(byte_ptr(r14 + rdx), 1)?;
        self.asm.sub(r8, 1)?;
        self.asm.shr(r8, TRACKED_PAGE.trailing_zeros() as i32)?;
        self.asm.mov(byte_ptr(r14 + r8), 1)?;
        if copies {
            self.asm.lea(rsi, ptr(r12 + rax))?;
            self.asm.rep().movsb()?;
        } else {
            self.asm.rep().stosb()?;
        }
        self.asm.set_label(&mut done)?;
        // The place for the label, whatever comes next
        self.asm.nop()
    }

    /// Checks an access and leaves its end, counted from the start of the
    /// memory, in `rcx`.
    fn address(&mut self, base: u16, offset: u32, width: i32) -> Done {
        let otherwise = self.otherwise();
        let base = self.value(base)?;
        self.asm.mov(ecx, base.d)?;
        match i32::try_from(u64::from(offset) + width as u64) {
            Ok(end) => self.asm.add(rcx, end)?,
            Err(_) => {
                self.asm.mov(rax, u64::from(offset) + width as u64)?;
                self.asm.add(rcx, rax)?;
            }
        }
        self.asm.cmp(rcx, r13)?;
        self.asm.ja(otherwise)
    }

    fn load(&mut self, op: Op, d: u16, a: u16, offset: u32) -> Done {
        let width = op.access_width().unwrap_or(0) as i32;
        self.address(a, offset, width)?;
        let from = r12 + rcx - width;
        if matches!(op, Op::F32Load | Op::F64Load) {
            let result = self.float_result(d);
            if op == Op::F64Load {
                self.asm.movq(result, qword_ptr(from))?;
            } else {
                self.asm.movd(result, dword_ptr(from))?;
            }
            return self.store_float(d, result);
        }
        let result = self.result(d);
        match op {
            Op::I64Load => self.asm.mov(result.q, qword_ptr(from))?,
            Op::I32Load8S => self.asm.movsx(result.d, byte_ptr(from))?,
            Op::I32Load8U | Op::I64Load8U => self.asm.movzx(result.d, byte_ptr(from))?,
            Op::I32Load16S => self.asm.movsx(result.d, word_ptr(from))?,
            Op::I32Load16U | Op::I64Load16U => self.asm.movzx(result.d, word_ptr(from))?,
            Op::I64Load8S => self.asm.movsx(result.q, byte_ptr(from))?,
            Op::I64Load16S => self.asm.movsx(result.q, word_ptr(from))?,
            Op::I64Load32S => self.asm.movsxd(result.q, dword_ptr(from))?,
            _ => self.asm.mov(result.d, dword_ptr(from))?,
        }
        self.store_result(d, result)
    }

    fn store(&mut self, op: Op, a: u16, b: u16, offset: u32) -> Done {
        let width = op.access_width().unwrap_or(0) as i32;
        self.address(a, offset, width)?;
        let value = self.value(b)?;
        if self.tracking {
            self.mark(width)?;
        }
        let to = r12 + rcx - width;
        match width {
            1 => self.asm.mov(byte_ptr(to), value.b),
            2 => self.asm.mov(word_ptr(to), value.w),
            4 => self.asm.mov(dword_ptr(to), value.d),
            _ => self.asm.mov(qword_ptr(to), value.q),
        }
    }

    /// Marks the pages of an access that ends at `rcx`.
    fn mark(&mut self, width: i32) -> Done {
        // An access can touch two pages only if its address is not a multiple
        // of its width.
        let mut back = self.asm.create_label();
        if width > 1 {
            let label = self.asm.create_label();
            self.cold.push(Cold::Border { label, back, width });
            self.asm.test(ecx, width - 1)?;
            self.asm.jne(label)?;
            self.asm.set_label(&mut back)?;
        }
        self.asm.lea(rdx, ptr(rcx - 1))?;
        self.asm.shr(rdx, TRACKED_PAGE.trailing_zeros() as i32)?;
        self.asm.mov(byte_ptr(r14 + rdx), 1)
    }

    fn compare(&mut self, op: Op, a: u16, other: Operand) -> Done {
        let wide = is_wide(op);
        let a = self.value(a)?;
        match other {
            Operand::Slot(b) => {
                let b = self.value(b)?;
                sized!(self.asm, wide, cmp, a, b);
            }
            Operand::Number(0) => sized!(self.asm, wide, test, a, a),
            Operand::Number(number) => sized_imm!(self.asm, wide, cmp, a, number),
        }
        Ok(())
    }

    /// Jumps if the last comparison had the result that a branching operation
    /// wants.
    fn jump_if(&mut self, op: Op, target: CodeLabel) -> Done {
        match condition(op) {
            Condition::Eq => self.asm.je(target),
            Condition::Ne => self.asm.jne(target),
            Condition::LtS => self.asm.jl(target),
            Condition::LtU => self.asm.jb(target),
            Condition::GtS => self.asm.jg(target),
            Condition::GtU => self.asm.ja(target),
            Condition::LeS => self.asm.jle(target),
            Condition::LeU => self.asm.jbe(target),
            Condition::GeS => self.asm.jge(target),
            Condition::GeU => self.asm.jae(target),
        }
    }

    /// An operation with two integers.
    fn integer(&mut self, op: Op, d: u16, a: u16, other: Operand) -> Done {
        let wide = is_wide(op);
        let name = &op.describe().1[4..];
        if !matches!(
            name,
            "add" | "sub" | "mul" | "and" | "or" | "xor" | "shl" | "shr_s" | "shr_u" | "rotl" | "rotr"
        ) && !name.starts_with("div")
            && !name.starts_with("rem")
        {
            self.compare(op, a, other)?;
            match condition(op) {
                Condition::Eq => self.asm.sete(al)?,
                Condition::Ne => self.asm.setne(al)?,
                Condition::LtS => self.asm.setl(al)?,
                Condition::LtU => self.asm.setb(al)?,
                Condition::GtS => self.asm.setg(al)?,
                Condition::GtU => self.asm.seta(al)?,
                Condition::LeS => self.asm.setle(al)?,
                Condition::LeU => self.asm.setbe(al)?,
                Condition::GeS => self.asm.setge(al)?,
                Condition::GeU => self.asm.setae(al)?,
            }
            let result = self.result(d);
            self.asm.movzx(result.d, al)?;
            return self.store_result(d, result);
        }
        if name.starts_with("div") || name.starts_with("rem") {
            return self.divide(name, wide, d, a, other);
        }
        let left = self.value(a)?;
        let right = match other {
            Operand::Slot(b) => Ok(self.value(b)?),
            Operand::Number(number) => Err(number),
        };
        let result = self.result(d);
        let shift = matches!(name, "shl" | "shr_s" | "shr_u" | "rotl" | "rotr");
        if name == "mul"
            && let Err(number) = right
        {
            if wide {
                self.asm.imul_3(result.q, left.q, number)?;
            } else {
                self.asm.imul_3(result.d, left.d, number)?;
            }
            return self.store_result(d, result);
        }
        if let (true, Ok(right)) = (shift, right) {
            self.asm.mov(ecx, right.d)?;
        }
        sized!(self.asm, wide, mov, result, left);
        macro_rules! with_operand {
            ($op:ident) => {
                match right {
                    Ok(right) => sized!(self.asm, wide, $op, result, right),
                    Err(number) => sized_imm!(self.asm, wide, $op, result, number),
                }
            };
        }
        macro_rules! shift {
            ($op:ident) => {
                match right {
                    Ok(_) => sized_imm!(self.asm, wide, $op, result, cl),
                    // The processor looks at the same bits as WebAssembly.
                    Err(number) => {
                        sized_imm!(self.asm, wide, $op, result, number & if wide { 63 } else { 31 })
                    }
                }
            };
        }
        match name {
            "add" => with_operand!(add),
            "sub" => with_operand!(sub),
            "and" => with_operand!(and),
            "or" => with_operand!(or),
            "xor" => with_operand!(xor),
            "shl" => shift!(shl),
            "shr_s" => shift!(sar),
            "shr_u" => shift!(shr),
            "rotl" => shift!(rol),
            "rotr" => shift!(ror),
            _ => {
                if let Ok(right) = right {
                    sized!(self.asm, wide, imul_2, result, right);
                }
            }
        }
        self.store_result(d, result)
    }

    /// Division and remainder. The interpreter does what traps.
    fn divide(&mut self, name: &str, wide: bool, d: u16, a: u16, other: Operand) -> Done {
        let signed = name.ends_with("_s");
        let otherwise = self.otherwise();
        let [mut usual, mut done] = [(); 2].map(|()| self.asm.create_label());
        let left = self.value(a)?;
        match other {
            Operand::Slot(b) => {
                let right = self.value(b)?;
                self.asm.mov(rcx, right.q)?;
                if wide {
                    self.asm.test(rcx, rcx)?;
                } else {
                    self.asm.test(ecx, ecx)?;
                }
                self.asm.je(otherwise)?;
            }
            Operand::Number(number) => {
                if number == 0 {
                    self.asm.jmp(otherwise)?;
                }
                self.asm.mov(rcx, i64::from(number))?;
            }
        }
        // The processor cannot divide the smallest number by -1.
        if signed && !matches!(other, Operand::Number(number) if number != -1) {
            if wide {
                self.asm.cmp(rcx, -1)?;
            } else {
                self.asm.cmp(ecx, -1)?;
            }
            self.asm.jne(usual)?;
            if name.starts_with("rem") {
                self.asm.xor(eax, eax)?;
            } else {
                self.asm.mov(rax, left.q)?;
                if wide {
                    self.asm.neg(rax)?;
                } else {
                    self.asm.neg(eax)?;
                }
                self.asm.jo(otherwise)?;
            }
            self.asm.jmp(done)?;
            self.asm.set_label(&mut usual)?;
        }
        self.asm.mov(rax, left.q)?;
        match (wide, signed) {
            (true, true) => {
                self.asm.cqo()?;
                self.asm.idiv(rcx)?;
            }
            (true, false) => {
                self.asm.xor(edx, edx)?;
                self.asm.div(rcx)?;
            }
            (false, true) => {
                self.asm.cdq()?;
                self.asm.idiv(ecx)?;
            }
            (false, false) => {
                self.asm.xor(edx, edx)?;
                self.asm.div(ecx)?;
            }
        }
        // A 32-bit division clears the upper halves.
        if name.starts_with("rem") {
            self.asm.mov(rax, rdx)?;
        }
        self.asm.set_label(&mut done)?;
        self.store_rax(d)
    }

    /// An operation with one operand.
    fn unary(&mut self, op: Op, d: u16, a: u16) -> Done {
        if !is_integer_unary(op) {
            return self.float_unary(op, d, a);
        }
        let value = self.value(a)?;
        let result = self.result(d);
        match op {
            Op::I32Eqz | Op::I64Eqz => {
                self.asm.xor(result.d, result.d)?;
                sized!(self.asm, op == Op::I64Eqz, test, value, value);
                self.asm.sete(result.b)?;
            }
            Op::I32Clz => self.asm.lzcnt(result.d, value.d)?,
            Op::I64Clz => self.asm.lzcnt(result.q, value.q)?,
            Op::I32Ctz => self.asm.tzcnt(result.d, value.d)?,
            Op::I64Ctz => self.asm.tzcnt(result.q, value.q)?,
            Op::I32Popcnt => self.asm.popcnt(result.d, value.d)?,
            Op::I64Popcnt => self.asm.popcnt(result.q, value.q)?,
            Op::I32Extend8S => self.asm.movsx(result.d, value.b)?,
            Op::I32Extend16S => self.asm.movsx(result.d, value.w)?,
            Op::I64Extend8S => self.asm.movsx(result.q, value.b)?,
            Op::I64Extend16S => self.asm.movsx(result.q, value.w)?,
            Op::I64Extend32S | Op::I64ExtendI32S => self.asm.movsxd(result.q, value.d)?,
            // Both clear the upper half.
            _ => self.asm.mov(result.d, value.d)?,
        }
        self.store_result(d, result)
    }
}

/// The second operand of an integer operation.
#[derive(Debug, Clone, Copy)]
enum Operand {
    Slot(u16),
    /// Sign-extended for 64 bits
    Number(i32),
}

#[derive(Debug, Clone, Copy)]
enum Condition {
    Eq,
    Ne,
    LtS,
    LtU,
    GtS,
    GtU,
    LeS,
    LeU,
    GeS,
    GeU,
}

/// The condition of an integer comparison in any of its forms.
fn condition(op: Op) -> Condition {
    match &op.describe().1[4..] {
        "eq" => Condition::Eq,
        "ne" => Condition::Ne,
        "lt_s" => Condition::LtS,
        "lt_u" => Condition::LtU,
        "gt_s" => Condition::GtS,
        "gt_u" => Condition::GtU,
        "le_s" => Condition::LeS,
        "le_u" => Condition::LeU,
        "ge_s" => Condition::GeS,
        _ => Condition::GeU,
    }
}

fn is_wide(op: Op) -> bool {
    op.describe().1.starts_with("i64")
}

fn is_call_or_return(op: Op) -> bool {
    matches!(op, Op::Call | Op::CallIndirect | Op::Return | Op::ReturnOne | Op::ReturnMany | Op::BrTable)
}

fn is_integer_unary(op: Op) -> bool {
    matches!(
        op,
        Op::I32Eqz
            | Op::I64Eqz
            | Op::I32Clz
            | Op::I64Clz
            | Op::I32Ctz
            | Op::I64Ctz
            | Op::I32Popcnt
            | Op::I64Popcnt
            | Op::I32Extend8S
            | Op::I32Extend16S
            | Op::I64Extend8S
            | Op::I64Extend16S
            | Op::I64Extend32S
            | Op::I32WrapI64
            | Op::I64ExtendI32S
            | Op::I64ExtendI32U
    )
}

/// The code for entering, leaving and for jumps to functions without code.
/// It is entered as a function with the context and the start as arguments.
pub(crate) fn border() -> Result<Border, IcedError> {
    let mut asm = CodeAssembler::new(64)?;
    let kept = [rbx, rbp, r12, r13, r14, r15];
    for register in kept {
        asm.push(register)?;
    }
    asm.mov(r15, rdi)?;
    asm.mov(rbx, context!(slots))?;
    asm.mov(rbp, context!(left))?;
    asm.mov(r11, context!(frames))?;
    asm.mov(r12, context!(memory))?;
    asm.mov(r13, context!(memory_length))?;
    asm.mov(r14, context!(written))?;
    asm.jmp(rsi)?;
    let missing = asm.instructions().len();
    asm.mov(eax, Reason::Missing as u32)?;
    let leave = asm.instructions().len();
    asm.mov(context!(slots), rbx)?;
    asm.mov(context!(left), rbp)?;
    asm.mov(context!(frames), r11)?;
    asm.mov(dword_ptr(context!(pc)), edx)?;
    asm.mov(dword_ptr(context!(reason)), eax)?;
    for register in kept.into_iter().rev() {
        asm.pop(register)?;
    }
    asm.ret()?;
    let result = asm.assemble_options(0, BlockEncoderOptions::RETURN_NEW_INSTRUCTION_OFFSETS)?.inner;
    let offset = |index: usize| result.new_instruction_offsets[index] as usize;
    let (leave, missing) = (offset(leave), offset(missing));
    Ok(Border { bytes: result.code_buffer, leave, missing })
}
