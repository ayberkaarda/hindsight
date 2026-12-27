//! Turns the stack code of WebAssembly into internal instructions.
//!
//! Every position of the operand stack has its own slot behind the locals.
//! While lowering, an operand can also stand for a local or a constant that
//! was not copied yet ("lazy"). This saves most of the copies that a direct
//! translation would make. Two rules keep it correct:
//!
//! - Before a local is written, lazy operands that stand for it are copied.
//! - At the start of every block all lazy operands are copied. So everything
//!   below the current block is in its slot on every path.

use std::collections::BTreeMap;

use wasmparser::{BlockType, FuncValidator, FunctionBody, Operator, WasmModuleResources};

use crate::instr::{Instr, Op, Shape};
use crate::module::{FuncType, Function, ModuleError, ValType, position};
use crate::ops::with_ops;

/// Limits the search for operands that stand for a local.
const MAX_LAZY: usize = 64;

/// What the lowering has to know about the module.
#[derive(Clone, Copy)]
pub(crate) struct Context<'m> {
    pub types: &'m [FuncType],
    pub func_types: &'m [u32],
    pub imported_funcs: u32,
}

/// Where the result goes.
pub(crate) struct Output<'m> {
    pub code: &'m mut Vec<Instr>,
    pub offsets: &'m mut Vec<u32>,
    pub pool: &'m mut Vec<u64>,
    /// Positions of calls whose `imm` is still a function number.
    pub calls: &'m mut Vec<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Operand {
    /// The value is in the slot of its position.
    Slot,
    Local(u16),
    Constant(u64),
}

/// An operand that was taken from the stack, with the slot of its position.
type Popped = (Operand, u16);

#[derive(Debug)]
enum Kind {
    Function,
    Block,
    Loop {
        start: u32,
    },
    /// Holds the branch that is taken when the condition is false.
    If {
        otherwise: usize,
    },
}

#[derive(Debug)]
struct Control {
    kind: Kind,
    /// Height of the operand stack below the parameters of the block.
    height: usize,
    params: usize,
    results: usize,
    /// Branches to the end of the block.
    exits: Vec<usize>,
}

struct Lowering<'m> {
    context: Context<'m>,
    out: Output<'m>,
    function: u32,
    /// Offset of the current WebAssembly instruction in the module file.
    offset: u32,
    locals: usize,
    operands: Vec<Operand>,
    /// Positions of lazy operands, ascending.
    lazy: Vec<usize>,
    highest: usize,
    controls: Vec<Control>,
    reachable: bool,
    /// Number of open blocks inside unreachable code.
    skipped: u32,
    /// Instructions before this position may not be changed any more, because
    /// a branch can lead to the position.
    barrier: usize,
}

type Result<T, E = ModuleError> = std::result::Result<T, E>;

/// Validates and lowers one function.
pub(crate) fn function<R: WasmModuleResources>(
    context: Context<'_>,
    out: Output<'_>,
    ty: u32,
    body: &FunctionBody<'_>,
    validator: &mut FuncValidator<R>,
) -> Result<Function> {
    let signature = &context.types[ty as usize];
    let mut reader = body.get_binary_reader();
    validator.read_locals(&mut reader)?;
    let count = validator.len_locals();
    let index = validator.index();
    let mut locals: Vec<(u32, ValType)> = signature.params.iter().map(|ty| (1, *ty)).collect();
    for run in body.get_locals_reader()? {
        let (count, ty) = run?;
        if count > 0 {
            locals.push((count, ValType::read(ty, reader.original_position())?));
        }
    }

    let start = out.code.len();
    let mut lowering = Lowering {
        context,
        out,
        function: index,
        offset: position(reader.original_position())?,
        locals: count as usize,
        operands: Vec::new(),
        lazy: Vec::new(),
        highest: 0,
        controls: vec![Control {
            kind: Kind::Function,
            height: 0,
            params: 0,
            results: signature.results.len(),
            exits: Vec::new(),
        }],
        reachable: true,
        skipped: 0,
        barrier: 0,
    };
    lowering.emit(Op::Enter, 0, lowering.slot_number(signature.params.len())?, 0, 0);
    lowering.barrier = start + 1;

    let mut reader = body.get_operators_reader()?;
    while !reader.eof() {
        let offset = reader.original_position();
        let operator = reader.read()?;
        validator.op(offset, &operator)?;
        lowering.offset = position(offset)?;
        let range = body.range().start;
        let bytes = (offset - range) as usize..(reader.original_position() - range) as usize;
        if has_long_memory(&operator, &body.as_bytes()[bytes]) {
            return Err(ModuleError::Unsupported { feature: "multi memory".to_owned(), offset });
        }
        lowering.operator(&operator)?;
    }
    reader.finish()?;

    // A call writes its results over its own frame, so they must fit as well.
    let slots = (lowering.locals + lowering.highest).max(signature.results.len());
    let slots = lowering.slot_number(slots)?;
    let end = lowering.out.code.len();
    lowering.out.code[start].imm = u32::from(slots);
    let range = body.range();
    Ok(Function {
        ty,
        code: position(start as u64)?..position(end as u64)?,
        body: position(range.start)?..position(range.end)?,
        locals,
        slots,
    })
}

impl Lowering<'_> {
    // Slots and operands

    fn slot_number(&self, slot: usize) -> Result<u16> {
        u16::try_from(slot).map_err(|_| ModuleError::FrameTooLarge { function: self.function })
    }

    fn slot(&self, height: usize) -> Result<u16> {
        self.slot_number(self.locals + height)
    }

    fn emit(&mut self, op: Op, d: u16, a: u16, b: u16, imm: u32) -> usize {
        self.out.code.push(Instr { op, d, a, b, imm });
        self.out.offsets.push(self.offset);
        self.out.code.len() - 1
    }

    fn emit_constant(&mut self, d: u16, value: u64) -> Result<()> {
        if let Ok(short) = u32::try_from(value) {
            self.emit(Op::Const32, d, 0, 0, short);
        } else if let Some(short) = sign_extended(value) {
            self.emit(Op::Const64, d, 0, 0, short);
        } else {
            let index = self.pooled(value)?;
            self.emit(Op::ConstPool, d, 0, 0, index);
        }
        Ok(())
    }

    fn pooled(&mut self, value: u64) -> Result<u32> {
        self.out.pool.push(value);
        position(self.out.pool.len() as u64 - 1)
    }

    fn push(&mut self, operand: Operand) -> Result<()> {
        if operand != Operand::Slot {
            if self.lazy.len() == MAX_LAZY {
                self.settle(self.lazy[0])?;
            }
            self.lazy.push(self.operands.len());
        }
        self.operands.push(operand);
        self.highest = self.highest.max(self.operands.len());
        Ok(())
    }

    /// Pushes an operand whose value is written to its slot.
    fn push_slot(&mut self) -> Result<u16> {
        let slot = self.slot(self.operands.len())?;
        self.push(Operand::Slot)?;
        Ok(slot)
    }

    fn pop(&mut self) -> Result<Popped> {
        // The validator has already refused functions that pop too much.
        let operand = self.operands.pop().unwrap_or(Operand::Slot);
        let height = self.operands.len();
        if self.lazy.last() == Some(&height) {
            self.lazy.pop();
        }
        Ok((operand, self.slot(height)?))
    }

    /// The slot in which an operand can be read.
    fn read(&mut self, (operand, own): Popped) -> Result<u16> {
        match operand {
            Operand::Slot => Ok(own),
            Operand::Local(local) => Ok(local),
            Operand::Constant(value) => {
                self.emit_constant(own, value)?;
                Ok(own)
            }
        }
    }

    fn pop_read(&mut self) -> Result<u16> {
        let popped = self.pop()?;
        self.read(popped)
    }

    /// Copies the lazy operand at this height to its own slot.
    fn settle(&mut self, height: usize) -> Result<()> {
        let slot = self.slot(height)?;
        match std::mem::replace(&mut self.operands[height], Operand::Slot) {
            Operand::Slot => {}
            Operand::Local(local) => {
                self.emit(Op::Copy, slot, local, 0, 0);
            }
            Operand::Constant(value) => self.emit_constant(slot, value)?,
        }
        self.lazy.retain(|lazy| *lazy != height);
        Ok(())
    }

    /// Settles all operands from this height up.
    fn settle_from(&mut self, height: usize) -> Result<()> {
        while let Some(&top) = self.lazy.last() {
            if top < height {
                break;
            }
            self.settle(top)?;
        }
        Ok(())
    }

    fn write_local(&mut self, local: u16, popped: Popped) -> Result<()> {
        let (operand, own) = popped;
        if operand == Operand::Local(local) {
            // The value stays the same, but a search must find the write.
            self.emit(Op::Copy, local, local, 0, 0);
            return Ok(());
        }
        let waiting: Vec<_> =
            self.lazy.iter().copied().filter(|at| self.operands[*at] == Operand::Local(local)).collect();
        match operand {
            // Let the instruction that made the value write it to the local.
            Operand::Slot if waiting.is_empty() && self.last_result() == Some(own) => {
                if let Some(last) = self.out.code.last_mut() {
                    last.d = local;
                }
                return Ok(());
            }
            _ => {}
        }
        for height in waiting {
            self.settle(height)?;
        }
        match operand {
            Operand::Constant(value) => self.emit_constant(local, value)?,
            _ => {
                let from = self.read(popped)?;
                self.emit(Op::Copy, local, from, 0, 0);
            }
        }
        Ok(())
    }

    /// The slot that the last instruction writes, if that instruction may
    /// still be changed.
    fn last_result(&self) -> Option<u16> {
        if self.out.code.len() <= self.barrier {
            return None;
        }
        self.out.code.last().and_then(Instr::result_slot)
    }

    // Branches

    fn here(&self) -> Result<u32> {
        position(self.out.code.len() as u64)
    }

    /// Marks the current position as the target of a branch.
    fn label(&mut self) -> Result<u32> {
        self.barrier = self.out.code.len();
        self.here()
    }

    fn control(&self, depth: u32) -> usize {
        self.controls.len() - 1 - depth as usize
    }

    /// Number of values that a branch to this block carries.
    fn arity(&self, control: usize) -> usize {
        let control = &self.controls[control];
        if matches!(control.kind, Kind::Loop { .. }) { control.params } else { control.results }
    }

    /// Makes the instruction at `from` lead to this block.
    fn connect(&mut self, from: usize, control: usize) {
        match self.controls[control].kind {
            Kind::Loop { start } => self.out.code[from].imm = start,
            _ => self.controls[control].exits.push(from),
        }
    }

    /// Whether a branch to this block needs no instruction before it. All
    /// carried values must be settled.
    fn is_direct(&self, control: usize) -> bool {
        let carried = self.arity(control);
        !matches!(self.controls[control].kind, Kind::Function)
            && (carried == 0 || self.operands.len() - carried == self.controls[control].height)
    }

    /// Leaves for this block. All carried values must be settled.
    fn leave(&mut self, control: usize) -> Result<()> {
        if matches!(self.controls[control].kind, Kind::Function) {
            return self.emit_return();
        }
        if !self.is_direct(control) {
            let carried = self.arity(control);
            let from = self.slot(self.operands.len() - carried)?;
            let to = self.slot(self.controls[control].height)?;
            if carried == 1 {
                self.emit(Op::Copy, to, from, 0, 0);
            } else {
                let carried = self.slot_number(carried)?;
                self.emit(Op::CopyMany, to, from, carried, 0);
            }
        }
        let branch = self.emit(Op::Br, 0, 0, 0, 0);
        self.connect(branch, control);
        Ok(())
    }

    fn emit_return(&mut self) -> Result<()> {
        let results = self.controls[0].results;
        let first = self.operands.len() - results;
        match results {
            0 => {
                self.emit(Op::Return, 0, 0, 0, 0);
            }
            1 => {
                let from = self.read((self.operands[first], self.slot(first)?))?;
                self.emit(Op::ReturnOne, 0, from, 0, 0);
            }
            _ => {
                self.settle_from(first)?;
                let (from, count) = (self.slot(first)?, self.slot_number(results)?);
                self.emit(Op::ReturnMany, 0, from, count, 0);
            }
        }
        Ok(())
    }

    fn settle_carried(&mut self, control: usize) -> Result<()> {
        self.settle_from(self.operands.len() - self.arity(control))
    }

    /// Emits a branch that is taken when the truth of `condition` is `wanted`.
    /// A comparison right before it becomes part of the branch.
    fn branch_if(&mut self, wanted: bool, condition: Popped) -> Result<usize> {
        let mut wanted = wanted;
        let mut slot = self.read(condition)?;
        while usize::from(slot) >= self.locals && self.last_result() == Some(slot) {
            let Some(&last) = self.out.code.last() else { break };
            let branch = match last.op {
                Op::I32Eqz => {
                    self.unemit();
                    slot = last.a;
                    wanted = !wanted;
                    continue;
                }
                Op::I64Eqz => {
                    Instr { op: if wanted { Op::BrI64EqImm } else { Op::BrI64NeImm }, b: 0, ..last }
                }
                op => {
                    let Some(branch) = op.as_branch(wanted) else { break };
                    if branch.describe().0 == Shape::BranchImm {
                        let Ok(short) = i16::try_from(last.imm as i32) else { break };
                        Instr { op: branch, b: short as u16, ..last }
                    } else {
                        Instr { op: branch, ..last }
                    }
                }
            };
            self.unemit();
            return Ok(self.emit(branch.op, 0, branch.a, branch.b, 0));
        }
        Ok(self.emit(if wanted { Op::BrIf } else { Op::BrIfNot }, 0, slot, 0, 0))
    }

    fn unemit(&mut self) {
        self.out.code.pop();
        self.out.offsets.pop();
    }

    fn branch_table(&mut self, targets: &wasmparser::BrTable<'_>) -> Result<()> {
        let index = self.pop()?;
        self.settle_carried(self.control(targets.default()))?;
        let index = self.read(index)?;
        self.emit(Op::BrTable, 0, index, 0, targets.len());
        let mut detours: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for depth in targets.targets().chain([Ok(targets.default())]) {
            let control = self.control(depth?);
            let entry = self.emit(Op::Br, 0, 0, 0, 0);
            if self.is_direct(control) {
                self.connect(entry, control);
            } else {
                detours.entry(control).or_default().push(entry);
            }
        }
        for (control, entries) in detours {
            let detour = self.label()?;
            for entry in entries {
                self.out.code[entry].imm = detour;
            }
            self.leave(control)?;
        }
        Ok(())
    }

    // Blocks

    fn block_arity(&self, ty: BlockType) -> (usize, usize) {
        match ty {
            BlockType::Empty => (0, 0),
            BlockType::Type(_) => (0, 1),
            BlockType::FuncType(index) => {
                let ty = &self.context.types[index as usize];
                (ty.params.len(), ty.results.len())
            }
        }
    }

    fn open(&mut self, kind: Kind, ty: BlockType) {
        let (params, results) = self.block_arity(ty);
        let height = self.operands.len() - params;
        self.controls.push(Control { kind, height, params, results, exits: Vec::new() });
    }

    /// Replaces everything above `height` by `count` settled operands.
    fn reset(&mut self, height: usize, count: usize) {
        self.operands.truncate(height);
        self.lazy.retain(|lazy| *lazy < height);
        self.operands.resize(height + count, Operand::Slot);
        self.highest = self.highest.max(self.operands.len());
    }

    fn otherwise(&mut self) -> Result<()> {
        let top = self.controls.len() - 1;
        if self.reachable {
            self.settle_from(self.controls[top].height)?;
            let exit = self.emit(Op::Br, 0, 0, 0, 0);
            self.controls[top].exits.push(exit);
        }
        let label = self.label()?;
        let control = &mut self.controls[top];
        if let Kind::If { otherwise } = std::mem::replace(&mut control.kind, Kind::Block) {
            self.out.code[otherwise].imm = label;
        }
        let (height, params) = (control.height, control.params);
        self.reset(height, params);
        self.reachable = true;
        Ok(())
    }

    fn end(&mut self) -> Result<()> {
        let Some(mut control) = self.controls.pop() else { return Ok(()) };
        if matches!(control.kind, Kind::Function) {
            if self.reachable {
                self.controls.push(control);
                self.emit_return()?;
            }
            return Ok(());
        }
        if self.reachable {
            self.settle_from(control.height)?;
        }
        if let Kind::If { otherwise } = control.kind {
            control.exits.push(otherwise);
        }
        if !control.exits.is_empty() {
            let label = self.label()?;
            for exit in control.exits {
                self.out.code[exit].imm = label;
            }
            self.reachable = true;
        }
        self.reset(control.height, control.results);
        Ok(())
    }

    // Instructions

    fn binary(&mut self, op: Op) -> Result<()> {
        let mut op = op;
        let mut b = self.pop()?;
        let mut a = self.pop()?;
        if let (Operand::Constant(_), false) = (a.0, matches!(b.0, Operand::Constant(_)))
            && let Some(flipped) = op.flipped()
        {
            op = flipped;
            // Only the values change places. A constant is not written to
            // its slot here, and the slot of the other one is not reused.
            std::mem::swap(&mut a, &mut b);
        }
        let short = match b.0 {
            Operand::Constant(value) if op.is_64_bit() => sign_extended(value),
            Operand::Constant(value) => Some(value as u32),
            _ => None,
        };
        let instr = match (short, op.with_immediate()) {
            (Some(imm), Some(op)) => Instr { op, d: 0, a: self.read(a)?, b: 0, imm },
            _ => {
                let a = self.read(a)?;
                Instr { op, d: 0, a, b: self.read(b)?, imm: 0 }
            }
        };
        let d = self.push_slot()?;
        self.emit(instr.op, d, instr.a, instr.b, instr.imm);
        Ok(())
    }

    fn unary(&mut self, op: Op, imm: u32) -> Result<()> {
        let a = self.pop_read()?;
        let d = self.push_slot()?;
        self.emit(op, d, a, 0, imm);
        Ok(())
    }

    /// An instruction without operands that writes one result.
    fn produce(&mut self, op: Op, imm: u32) -> Result<()> {
        let d = self.push_slot()?;
        self.emit(op, d, 0, 0, imm);
        Ok(())
    }

    fn store(&mut self, op: Op, offset: u32) -> Result<()> {
        let value = self.pop()?;
        let address = self.pop()?;
        let a = self.read(address)?;
        let b = self.read(value)?;
        self.emit(op, 0, a, b, offset);
        Ok(())
    }

    /// An instruction that takes three operands and has no result.
    fn consume(&mut self, op: Op, imm: u32) -> Result<()> {
        let (c, b, a) = (self.pop()?, self.pop()?, self.pop()?);
        let (d, a, b) = (self.read(a)?, self.read(b)?, self.read(c)?);
        self.emit(op, d, a, b, imm);
        Ok(())
    }

    /// Settles the arguments and replaces them by the results. The arguments
    /// become the first slots of the called function.
    fn call(&mut self, op: Op, ty: u32, a: u16, b: u16, imm: u32) -> Result<usize> {
        let ty = &self.context.types[ty as usize];
        let (params, results) = (ty.params.len(), ty.results.len());
        let first = self.operands.len() - params;
        self.settle_from(first)?;
        let start = self.slot(first)?;
        let call = self.emit(op, start, a, b, imm);
        self.reset(first, results);
        Ok(call)
    }

    fn select(&mut self) -> Result<()> {
        let (condition, b, a) = (self.pop()?, self.pop()?, self.pop()?);
        let (a, b, condition) = (self.read(a)?, self.read(b)?, self.read(condition)?);
        let d = self.push_slot()?;
        self.emit(Op::Select, d, a, b, u32::from(condition));
        Ok(())
    }

    fn local(&self, index: u32) -> Result<u16> {
        self.slot_number(index as usize)
    }

    fn table(&self, index: u32) -> Result<u16> {
        // The number of tables is limited when they are read.
        self.slot_number(index as usize)
    }

    fn operator(&mut self, operator: &Operator<'_>) -> Result<()> {
        if !self.reachable {
            match operator {
                Operator::Block { .. } | Operator::Loop { .. } | Operator::If { .. } => {
                    self.skipped += 1;
                    return Ok(());
                }
                Operator::End if self.skipped > 0 => {
                    self.skipped -= 1;
                    return Ok(());
                }
                Operator::Else if self.skipped == 0 => {}
                Operator::End => {}
                _ => return Ok(()),
            }
        }

        macro_rules! lower {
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
                match operator {
                    $(Operator::$c => self.binary(Op::$c),)*
                    $(Operator::$i => self.binary(Op::$i),)*
                    $(Operator::$t => self.binary(Op::$t),)*
                    $(Operator::$f => self.binary(Op::$f),)*
                    $(Operator::$u => self.unary(Op::$u, 0),)*
                    $(Operator::$v => self.unary(Op::$v, 0),)*
                    $(Operator::$l { memarg } => self.unary(Op::$l, position(memarg.offset)?),)*
                    $(Operator::$s { memarg } => self.store(Op::$s, position(memarg.offset)?),)*
                    other => self.special(other),
                }
            };
        }
        with_ops!(lower)
    }

    fn special(&mut self, operator: &Operator<'_>) -> Result<()> {
        match *operator {
            Operator::Nop => {}
            Operator::Unreachable => {
                self.emit(Op::Unreachable, 0, 0, 0, 0);
                self.reachable = false;
            }
            Operator::Block { blockty } => {
                self.settle_from(0)?;
                self.open(Kind::Block, blockty);
            }
            Operator::Loop { blockty } => {
                self.settle_from(0)?;
                let start = self.label()?;
                self.open(Kind::Loop { start }, blockty);
            }
            Operator::If { blockty } => {
                let condition = self.pop()?;
                self.settle_from(0)?;
                let otherwise = self.branch_if(false, condition)?;
                self.open(Kind::If { otherwise }, blockty);
            }
            Operator::Else => self.otherwise()?,
            Operator::End => self.end()?,
            Operator::Br { relative_depth } => {
                let control = self.control(relative_depth);
                self.settle_carried(control)?;
                self.leave(control)?;
                self.reachable = false;
            }
            Operator::BrIf { relative_depth } => {
                let condition = self.pop()?;
                let control = self.control(relative_depth);
                self.settle_carried(control)?;
                if self.is_direct(control) {
                    let branch = self.branch_if(true, condition)?;
                    self.connect(branch, control);
                } else {
                    let stay = self.branch_if(false, condition)?;
                    self.leave(control)?;
                    self.out.code[stay].imm = self.label()?;
                }
            }
            Operator::BrTable { ref targets } => {
                self.branch_table(targets)?;
                self.reachable = false;
            }
            Operator::Return => {
                self.emit_return()?;
                self.reachable = false;
            }
            Operator::Call { function_index } => {
                let ty = self.context.func_types[function_index as usize];
                if let Some(defined) = function_index.checked_sub(self.context.imported_funcs) {
                    let call = self.call(Op::Call, ty, 0, 0, defined)?;
                    self.out.calls.push(call);
                } else {
                    self.call(Op::CallImport, ty, 0, 0, function_index)?;
                }
            }
            Operator::CallIndirect { type_index, table_index } => {
                let index = self.pop_read()?;
                let table = self.table(table_index)?;
                self.call(Op::CallIndirect, type_index, index, table, type_index)?;
            }
            Operator::Drop => {
                self.pop()?;
            }
            Operator::Select | Operator::TypedSelect { .. } => self.select()?,
            Operator::LocalGet { local_index } => {
                let local = self.local(local_index)?;
                self.push(Operand::Local(local))?;
            }
            Operator::LocalSet { local_index } => {
                let value = self.pop()?;
                let local = self.local(local_index)?;
                self.write_local(local, value)?;
            }
            Operator::LocalTee { local_index } => {
                let value = self.pop()?;
                let local = self.local(local_index)?;
                self.write_local(local, value)?;
                self.push(Operand::Local(local))?;
            }
            Operator::GlobalGet { global_index } => self.produce(Op::GlobalGet, global_index)?,
            Operator::GlobalSet { global_index } => {
                let a = self.pop_read()?;
                self.emit(Op::GlobalSet, 0, a, 0, global_index);
            }
            Operator::I32Const { value } => self.push(Operand::Constant(u64::from(value as u32)))?,
            Operator::I64Const { value } => self.push(Operand::Constant(value as u64))?,
            Operator::F32Const { value } => self.push(Operand::Constant(u64::from(value.bits())))?,
            Operator::F64Const { value } => self.push(Operand::Constant(value.bits()))?,
            Operator::RefNull { .. } => self.push(Operand::Constant(0))?,
            // A null reference is the slot value zero.
            Operator::RefIsNull => self.unary(Op::I64Eqz, 0)?,
            Operator::RefFunc { function_index } => self.produce(Op::RefFunc, function_index)?,
            Operator::I32ReinterpretF32
            | Operator::I64ReinterpretF64
            | Operator::F32ReinterpretI32
            | Operator::F64ReinterpretI64 => {}
            Operator::MemorySize { .. } => self.produce(Op::MemorySize, 0)?,
            Operator::MemoryGrow { .. } => self.unary(Op::MemoryGrow, 0)?,
            Operator::MemoryCopy { .. } => self.consume(Op::MemoryCopy, 0)?,
            Operator::MemoryFill { .. } => self.consume(Op::MemoryFill, 0)?,
            Operator::MemoryInit { data_index, .. } => self.consume(Op::MemoryInit, data_index)?,
            Operator::DataDrop { data_index } => {
                self.emit(Op::DataDrop, 0, 0, 0, data_index);
            }
            Operator::TableGet { table } => self.unary(Op::TableGet, table)?,
            Operator::TableSet { table } => self.store(Op::TableSet, table)?,
            Operator::TableSize { table } => self.produce(Op::TableSize, table)?,
            Operator::TableGrow { table } => {
                let (count, value) = (self.pop()?, self.pop()?);
                let (a, b) = (self.read(value)?, self.read(count)?);
                let d = self.push_slot()?;
                self.emit(Op::TableGrow, d, a, b, table);
            }
            Operator::TableFill { table } => self.consume(Op::TableFill, table)?,
            Operator::TableCopy { dst_table, src_table } => {
                let pair = self.pooled(pair(dst_table, src_table))?;
                self.consume(Op::TableCopy, pair)?;
            }
            Operator::TableInit { elem_index, table } => {
                let pair = self.pooled(pair(elem_index, table))?;
                self.consume(Op::TableInit, pair)?;
            }
            Operator::ElemDrop { elem_index } => {
                self.emit(Op::ElemDrop, 0, 0, 0, elem_index);
            }
            ref other => {
                let feature = format!("the instruction {other:?}");
                return Err(ModuleError::Unsupported { feature, offset: u64::from(self.offset) });
            }
        }
        Ok(())
    }
}

/// Whether a bulk instruction has more than a single zero byte where the number
/// of a memory is. The parser accepts every form of the number zero there, but
/// WebAssembly 2.0 does not.
fn has_long_memory(operator: &Operator<'_>, bytes: &[u8]) -> bool {
    let memories = match operator {
        Operator::MemoryCopy { .. } => 2,
        Operator::MemoryFill { .. } | Operator::MemoryInit { .. } => 1,
        _ => return false,
    };
    // The numbers are at the end. Before a byte that begins a new number, the
    // highest bit is not set.
    bytes.iter().rev().skip(1).take(memories).any(|byte| byte & 0x80 != 0)
}

/// Two indexes in one entry of the pool, see [`Op::TableCopy`].
pub(crate) fn pair(first: u32, second: u32) -> u64 {
    u64::from(first) << 32 | u64::from(second)
}

/// The immediate value that gives `value` after sign extension.
fn sign_extended(value: u64) -> Option<u32> {
    i32::try_from(value as i64).ok().map(|short| short as u32)
}
