//! Random programs that compute for a long time.
//!
//! `wasm-smith` reaches every corner of the format, but most of its functions
//! trap after a few instructions. The programs made here keep their addresses,
//! divisors and loops in bounds most of the time, so they run for thousands of
//! instructions and mix all operations with each other.

use std::borrow::Cow;

use ValType::{F32, F64, I32, I64};
use arbitrary::{Result, Unstructured};
use wasm_encoder::{
    BlockType, CodeSection, ConstExpr, DataCountSection, DataSection, ElementSection, Elements, ExportKind,
    ExportSection, Function, FunctionSection, GlobalSection, GlobalType, Ieee32, Ieee64, ImportSection,
    Instruction as I, MemArg, MemArgTarget, MemorySection, MemoryType, Module, RefType, TableSection,
    TableType, TypeSection, ValType,
};

const TYPES: [ValType; 4] = [I32, I64, F32, F64];
/// Locals of each type, parameters included.
const LOCALS_PER_TYPE: u32 = 3;
/// Locals that count the rounds of nested loops.
const COUNTERS: u32 = 3;
/// The first four globals have the types of [`TYPES`]; the fifth is the fuel.
const FUEL: u32 = 4;
/// Loop rounds and calls until loops end early.
const ROUNDS: i32 = 2_000;
const FUNCTIONS: u32 = 5;
const TABLE_SIZE: u32 = 8;
/// The imported function comes first.
const IMPORTED: u32 = 1;
/// Instructions of one function, about.
const LENGTH: usize = 600;

#[derive(Clone, Copy)]
enum Shape {
    Unary(ValType),
    Binary(ValType),
}

struct Operation {
    code: I<'static>,
    shape: Shape,
    result: ValType,
}

/// Every operation without a trap.
fn operations() -> Vec<Operation> {
    use Shape::{Binary, Unary};
    let mut all = Vec::new();
    let mut add = |shape: Shape, result: ValType, codes: &[I<'static>]| {
        all.extend(codes.iter().map(|code| Operation { code: code.clone(), shape, result }));
    };
    add(
        Binary(I32),
        I32,
        &[
            I::I32Add,
            I::I32Sub,
            I::I32Mul,
            I::I32And,
            I::I32Or,
            I::I32Xor,
            I::I32Shl,
            I::I32ShrS,
            I::I32ShrU,
            I::I32Rotl,
            I::I32Rotr,
            I::I32Eq,
            I::I32Ne,
            I::I32LtS,
            I::I32LtU,
            I::I32GtS,
            I::I32GtU,
            I::I32LeS,
            I::I32LeU,
            I::I32GeS,
            I::I32GeU,
        ],
    );
    add(
        Binary(I64),
        I64,
        &[
            I::I64Add,
            I::I64Sub,
            I::I64Mul,
            I::I64And,
            I::I64Or,
            I::I64Xor,
            I::I64Shl,
            I::I64ShrS,
            I::I64ShrU,
            I::I64Rotl,
            I::I64Rotr,
        ],
    );
    add(
        Binary(I64),
        I32,
        &[
            I::I64Eq,
            I::I64Ne,
            I::I64LtS,
            I::I64LtU,
            I::I64GtS,
            I::I64GtU,
            I::I64LeS,
            I::I64LeU,
            I::I64GeS,
            I::I64GeU,
        ],
    );
    add(
        Binary(F32),
        F32,
        &[I::F32Add, I::F32Sub, I::F32Mul, I::F32Div, I::F32Min, I::F32Max, I::F32Copysign],
    );
    add(
        Binary(F64),
        F64,
        &[I::F64Add, I::F64Sub, I::F64Mul, I::F64Div, I::F64Min, I::F64Max, I::F64Copysign],
    );
    add(Binary(F32), I32, &[I::F32Eq, I::F32Ne, I::F32Lt, I::F32Gt, I::F32Le, I::F32Ge]);
    add(Binary(F64), I32, &[I::F64Eq, I::F64Ne, I::F64Lt, I::F64Gt, I::F64Le, I::F64Ge]);
    add(Unary(I32), I32, &[I::I32Eqz, I::I32Clz, I::I32Ctz, I::I32Popcnt, I::I32Extend8S, I::I32Extend16S]);
    add(
        Unary(I64),
        I64,
        &[I::I64Clz, I::I64Ctz, I::I64Popcnt, I::I64Extend8S, I::I64Extend16S, I::I64Extend32S],
    );
    add(Unary(I64), I32, &[I::I64Eqz, I::I32WrapI64]);
    add(Unary(I32), I64, &[I::I64ExtendI32S, I::I64ExtendI32U]);
    add(
        Unary(F32),
        F32,
        &[I::F32Abs, I::F32Neg, I::F32Ceil, I::F32Floor, I::F32Trunc, I::F32Nearest, I::F32Sqrt],
    );
    add(
        Unary(F64),
        F64,
        &[I::F64Abs, I::F64Neg, I::F64Ceil, I::F64Floor, I::F64Trunc, I::F64Nearest, I::F64Sqrt],
    );
    add(Unary(F32), I32, &[I::I32TruncSatF32S, I::I32TruncSatF32U, I::I32ReinterpretF32]);
    add(Unary(F64), I32, &[I::I32TruncSatF64S, I::I32TruncSatF64U]);
    add(Unary(F32), I64, &[I::I64TruncSatF32S, I::I64TruncSatF32U]);
    add(Unary(F64), I64, &[I::I64TruncSatF64S, I::I64TruncSatF64U, I::I64ReinterpretF64]);
    add(Unary(I32), F32, &[I::F32ConvertI32S, I::F32ConvertI32U, I::F32ReinterpretI32]);
    add(Unary(I64), F32, &[I::F32ConvertI64S, I::F32ConvertI64U]);
    add(Unary(F64), F32, &[I::F32DemoteF64]);
    add(Unary(I32), F64, &[I::F64ConvertI32S, I::F64ConvertI32U]);
    add(Unary(I64), F64, &[I::F64ConvertI64S, I::F64ConvertI64U, I::F64ReinterpretI64]);
    add(Unary(F32), F64, &[I::F64PromoteF32]);
    all
}

/// The parameters and results of a function.
#[derive(Clone)]
struct Signature {
    params: Vec<ValType>,
    results: Vec<ValType>,
}

struct Writer<'u, 'b> {
    input: &'u mut Unstructured<'b>,
    operations: Vec<Operation>,
    signatures: Vec<Signature>,
    code: Vec<I<'static>>,
    /// Types of all locals of the current function
    locals: Vec<ValType>,
    /// The function that is being written
    function: u32,
    /// Open loops
    loops: u32,
    /// What a branch to each open block carries, outermost first
    labels: Vec<Option<ValType>>,
}

/// Builds a module. Its exports `run0`, `run1`... take the parameters of a
/// function and refill the fuel.
pub(crate) fn generate(input: &mut Unstructured<'_>) -> Result<Vec<u8>> {
    let mut signatures = Vec::new();
    for _ in 0..FUNCTIONS {
        let mut some = |most: usize| -> Result<Vec<ValType>> {
            (0..input.int_in_range(0..=most)?).map(|_| Ok(*input.choose(&TYPES)?)).collect()
        };
        signatures.push(Signature { params: some(4)?, results: some(3)? });
    }
    let mut writer = Writer {
        input,
        operations: operations(),
        signatures,
        code: Vec::new(),
        locals: Vec::new(),
        function: 0,
        loops: 0,
        labels: Vec::new(),
    };
    writer.module()
}

impl Writer<'_, '_> {
    fn module(&mut self) -> Result<Vec<u8>> {
        let mut types = TypeSection::new();
        let mut functions = FunctionSection::new();
        let mut exports = ExportSection::new();
        let mut bodies = CodeSection::new();
        for signature in &self.signatures {
            types.ty().function(signature.params.clone(), signature.results.clone());
        }
        // The imported function
        types.ty().function([I32, F64], [I64]);
        for function in 0..FUNCTIONS {
            functions.function(function);
        }
        for function in 0..FUNCTIONS {
            functions.function(function);
            exports.export(&format!("run{function}"), ExportKind::Func, IMPORTED + FUNCTIONS + function);
        }
        for function in 0..FUNCTIONS {
            bodies.function(&self.body(function)?);
        }
        for (function, signature) in self.signatures.iter().enumerate() {
            let mut body = Function::new([]);
            body.instruction(&I::I32Const(ROUNDS)).instruction(&I::GlobalSet(FUEL));
            for param in 0..signature.params.len() as u32 {
                body.instruction(&I::LocalGet(param));
            }
            body.instruction(&I::Call(IMPORTED + function as u32)).instruction(&I::End);
            bodies.function(&body);
        }

        let mut imports = ImportSection::new();
        imports.import("host", "mix", wasm_encoder::EntityType::Function(FUNCTIONS));
        let mut tables = TableSection::new();
        tables.table(TableType {
            element_type: RefType::FUNCREF,
            table64: false,
            minimum: u64::from(TABLE_SIZE),
            maximum: Some(20),
            shared: false,
        });
        let mut memories = MemorySection::new();
        memories.memory(MemoryType {
            minimum: 1,
            maximum: Some(4),
            memory64: false,
            shared: false,
            page_size_log2: None,
        });
        let mut globals = GlobalSection::new();
        for (index, val_type) in [I32, I64, F32, F64, I32].into_iter().enumerate() {
            let init = match val_type {
                I64 => ConstExpr::i64_const(-3),
                F32 => ConstExpr::f32_const(Ieee32::new(1.5_f32.to_bits())),
                F64 => ConstExpr::f64_const(Ieee64::new((-0.25_f64).to_bits())),
                _ => ConstExpr::i32_const(9),
            };
            globals.global(GlobalType { val_type, mutable: true, shared: false }, &init);
            exports.export(&format!("global{index}"), ExportKind::Global, index as u32);
        }
        exports.export("memory", ExportKind::Memory, 0);
        let indexes: Vec<u32> = (0..TABLE_SIZE).map(|entry| IMPORTED + entry % FUNCTIONS).collect();
        let mut elements = ElementSection::new();
        elements.active(None, &ConstExpr::i32_const(0), Elements::Functions(Cow::Borrowed(&indexes)));
        elements.passive(Elements::Functions(Cow::Borrowed(&indexes)));
        let mut data = DataSection::new();
        data.active(0, &ConstExpr::i32_const(4000), (0..=255).rev());
        data.passive(0..=127);

        let mut module = Module::new();
        module
            .section(&types)
            .section(&imports)
            .section(&functions)
            .section(&tables)
            .section(&memories)
            .section(&globals)
            .section(&exports)
            .section(&elements)
            .section(&DataCountSection { count: 2 })
            .section(&bodies)
            .section(&data);
        Ok(module.finish())
    }

    fn body(&mut self, function: u32) -> Result<Function> {
        let signature = self.signatures[function as usize].clone();
        let mut own: Vec<ValType> = Vec::new();
        for ty in TYPES {
            let given = signature.params.iter().filter(|param| **param == ty).count() as u32;
            own.extend((given..LOCALS_PER_TYPE).map(|_| ty));
        }
        own.extend((0..COUNTERS).map(|_| I32));
        self.locals = signature.params.iter().chain(&own).copied().collect();
        self.function = function;
        self.code.clear();
        self.labels.clear();
        self.loops = 0;

        // Nested calls can multiply; stop when the fuel is far below zero.
        self.code.extend([
            I::GlobalGet(FUEL),
            I::I32Const(1),
            I::I32Sub,
            I::GlobalSet(FUEL),
            I::GlobalGet(FUEL),
            I::I32Const(-ROUNDS),
            I::I32LtS,
            I::If(BlockType::Empty),
            I::Unreachable,
            I::End,
        ]);
        while self.code.len() < LENGTH && !self.input.is_empty() {
            self.statement(3)?;
        }
        for ty in signature.results {
            self.value(ty, 2)?;
        }
        self.code.push(I::End);
        let mut body = Function::new(own.iter().map(|ty| (1, *ty)));
        for instruction in &self.code {
            body.instruction(instruction);
        }
        Ok(body)
    }

    fn below(&mut self, count: u32) -> Result<u32> {
        self.input.int_in_range(0..=count - 1)
    }

    /// Positions of the locals of a type. The counters are left out.
    fn local(&mut self, ty: ValType) -> Result<u32> {
        let end = self.locals.len() - COUNTERS as usize;
        let fitting: Vec<u32> = (0..end as u32).filter(|local| self.locals[*local as usize] == ty).collect();
        Ok(*self.input.choose(&fitting)?)
    }

    fn statement(&mut self, depth: u32) -> Result<()> {
        let choice = if depth == 0 { self.below(8)? } else { self.below(18)? };
        match choice {
            0..=2 => {
                let ty = *self.input.choose(&TYPES)?;
                self.value(ty, 3)?;
                let local = self.local(ty)?;
                self.code.push(I::LocalSet(local));
            }
            3 => {
                let global = self.below(4)?;
                self.value(TYPES[global as usize], 2)?;
                self.code.push(I::GlobalSet(global));
            }
            4..=6 => self.store()?,
            7 => {
                let ty = *self.input.choose(&TYPES)?;
                self.value(ty, 2)?;
                self.code.push(I::Drop);
            }
            8..=10 if self.loops < COUNTERS => self.counted_loop(depth)?,
            11 | 12 => {
                self.value(I32, 2)?;
                self.code.push(I::If(BlockType::Empty));
                self.labels.push(None);
                self.statement(depth - 1)?;
                if self.input.arbitrary()? {
                    self.code.push(I::Else);
                    self.statement(depth - 1)?;
                }
                self.labels.pop();
                self.code.push(I::End);
            }
            13 => self.switch(depth)?,
            14 => self.bulk()?,
            15 | 16 => self.call()?,
            _ => self.leave_block()?,
        }
        Ok(())
    }

    fn counted_loop(&mut self, depth: u32) -> Result<()> {
        let counter = (self.locals.len() as u32 - COUNTERS) + self.loops;
        let rounds = 1 + self.below(12)? as i32;
        self.code.extend([
            I::I32Const(rounds),
            I::LocalSet(counter),
            I::Block(BlockType::Empty),
            I::Loop(BlockType::Empty),
            I::GlobalGet(FUEL),
            I::I32Const(1),
            I::I32Sub,
            I::GlobalSet(FUEL),
            I::GlobalGet(FUEL),
            I::I32Const(0),
            I::I32LtS,
            I::BrIf(1),
        ]);
        self.labels.extend([None, Some(I32)]);
        self.loops += 1;
        for _ in 0..=self.below(3)? {
            self.statement(depth - 1)?;
        }
        self.loops -= 1;
        self.labels.truncate(self.labels.len() - 2);
        self.code.extend([
            I::LocalGet(counter),
            I::I32Const(1),
            I::I32Sub,
            I::LocalTee(counter),
            I::BrIf(0),
            I::End,
            I::End,
        ]);
        Ok(())
    }

    /// Nested blocks that a `br_table` leaves at different depths.
    fn switch(&mut self, depth: u32) -> Result<()> {
        let cases = 1 + self.below(4)?;
        for _ in 0..cases {
            self.code.push(I::Block(BlockType::Empty));
            self.labels.push(None);
        }
        self.value(I32, 1)?;
        self.code.extend([I::I32Const(7), I::I32And]);
        let targets: Vec<u32> = (0..cases).collect();
        self.code.push(I::BrTable(Cow::Owned(targets), cases - 1));
        for _ in 0..cases {
            self.code.push(I::End);
            self.labels.pop();
            self.statement(depth - 1)?;
        }
        Ok(())
    }

    /// Jumps out of a random block, sometimes.
    fn leave_block(&mut self) -> Result<()> {
        let plain: Vec<u32> = (0..self.labels.len() as u32)
            .filter(|depth| self.labels[self.labels.len() - 1 - *depth as usize].is_none())
            .collect();
        if !plain.is_empty() {
            self.value(I32, 2)?;
            let depth = *self.input.choose(&plain)?;
            self.code.push(I::BrIf(depth));
        }
        Ok(())
    }

    fn address(&mut self) -> Result<()> {
        self.value(I32, 2)?;
        // One in 200 addresses is not limited and probably traps.
        if self.below(200)? != 7 {
            let mask = *self.input.choose(&[0xff, 0xfff, 0xfff8, 0x7ffc])?;
            self.code.extend([I::I32Const(mask), I::I32And]);
        }
        Ok(())
    }

    fn argument(&mut self) -> Result<MemArg> {
        Ok(MemArg {
            offset: u64::from(self.below(64)?),
            align: 0,
            target: MemArgTarget::Memory(0),
            ordering: None,
        })
    }

    fn store(&mut self) -> Result<()> {
        let ty = *self.input.choose(&TYPES)?;
        self.address()?;
        self.value(ty, 2)?;
        let at = self.argument()?;
        let choice = self.below(4)?;
        self.code.push(match (ty, choice) {
            (I32, 0) => I::I32Store8(at),
            (I32, 1) => I::I32Store16(at),
            (I32, _) => I::I32Store(at),
            (I64, 0) => I::I64Store8(at),
            (I64, 1) => I::I64Store16(at),
            (I64, 2) => I::I64Store32(at),
            (I64, _) => I::I64Store(at),
            (F32, _) => I::F32Store(at),
            _ => I::F64Store(at),
        });
        Ok(())
    }

    fn load(&mut self, ty: ValType) -> Result<()> {
        self.address()?;
        let at = self.argument()?;
        let choice = self.below(7)?;
        self.code.push(match (ty, choice) {
            (I32, 0) => I::I32Load8S(at),
            (I32, 1) => I::I32Load8U(at),
            (I32, 2) => I::I32Load16S(at),
            (I32, 3) => I::I32Load16U(at),
            (I32, _) => I::I32Load(at),
            (I64, 0) => I::I64Load8S(at),
            (I64, 1) => I::I64Load8U(at),
            (I64, 2) => I::I64Load16S(at),
            (I64, 3) => I::I64Load16U(at),
            (I64, 4) => I::I64Load32S(at),
            (I64, 5) => I::I64Load32U(at),
            (I64, _) => I::I64Load(at),
            (F32, _) => I::F32Load(at),
            _ => I::F64Load(at),
        });
        Ok(())
    }

    fn bulk(&mut self) -> Result<()> {
        // The operation with limits for its operands that fit most of the time.
        let (code, masks): (I<'static>, &[i32]) = match self.below(9)? {
            0 => (I::MemoryFill(0), &[0x7fff, 0xff, 0x3ff]),
            1 => (I::MemoryCopy { src_mem: 0, dst_mem: 0 }, &[0x7fff, 0x7fff, 0x3ff]),
            2 => (I::MemoryInit { mem: 0, data_index: 1 }, &[0x7fff, 63, 63]),
            3 => (I::TableCopy { src_table: 0, dst_table: 0 }, &[3, 3, 3]),
            4 => (I::TableInit { elem_index: 1, table: 0 }, &[3, 3, 3]),
            5 => {
                self.masked(7)?;
                self.masked(7)?;
                self.code.push(I::TableGet(0));
                (I::TableSet(0), &[])
            }
            6 => {
                self.masked(1)?;
                self.code.push(I::MemoryGrow(0));
                (I::Drop, &[])
            }
            7 => {
                self.masked(7)?;
                self.code.push(I::TableGet(0));
                self.masked(1)?;
                self.code.push(I::TableGrow(0));
                (I::Drop, &[])
            }
            _ => {
                self.code.push(I::TableSize(0));
                (I::Drop, &[])
            }
        };
        for mask in masks {
            self.masked(*mask)?;
        }
        self.code.push(code);
        Ok(())
    }

    fn masked(&mut self, mask: i32) -> Result<()> {
        self.value(I32, 1)?;
        self.code.extend([I::I32Const(mask), I::I32And]);
        Ok(())
    }

    /// Calls the imported function or an earlier one and drops the results.
    /// Results reach the caller through locals where the types fit.
    fn call(&mut self) -> Result<()> {
        let choice = self.below(self.function + 1)?;
        if choice == 0 {
            self.value(I32, 1)?;
            self.value(F64, 1)?;
            self.code.push(I::Call(0));
            let local = self.local(I64)?;
            self.code.push(I::LocalSet(local));
            return Ok(());
        }
        let callee = choice - 1;
        let signature = self.signatures[callee as usize].clone();
        for param in signature.params {
            self.value(param, 1)?;
        }
        if self.below(3)? == 0 {
            // Entries `callee` and `callee + FUNCTIONS` hold the function at
            // the start, but the table can change. Then the types may differ.
            self.code.push(I::I32Const(callee as i32));
            self.code.push(I::CallIndirect { type_index: callee, table_index: 0 });
        } else {
            self.code.push(I::Call(IMPORTED + callee));
        }
        for result in signature.results.into_iter().rev() {
            let local = self.local(result)?;
            self.code.push(I::LocalSet(local));
        }
        Ok(())
    }

    /// Writes code that leaves one value of the type on the stack.
    fn value(&mut self, ty: ValType, depth: u32) -> Result<()> {
        let choice = if depth == 0 { self.below(4)? } else { self.below(20)? };
        match choice {
            0 => {
                let constant = self.constant(ty)?;
                self.code.push(constant);
            }
            1 | 2 => {
                let local = self.local(ty)?;
                self.code.push(I::LocalGet(local));
            }
            3 => {
                let global = TYPES.iter().position(|other| *other == ty).unwrap_or(0);
                self.code.push(I::GlobalGet(global as u32));
            }
            4 | 5 => {
                self.value(ty, depth - 1)?;
                let local = self.local(ty)?;
                self.code.push(I::LocalTee(local));
            }
            6 | 7 => self.load(ty)?,
            8 => {
                self.value(ty, depth - 1)?;
                self.value(ty, depth - 1)?;
                self.value(I32, depth - 1)?;
                self.code.push(I::Select);
            }
            9 => {
                self.value(I32, depth - 1)?;
                self.code.push(I::If(BlockType::Result(ty)));
                self.labels.push(Some(ty));
                self.value(ty, depth - 1)?;
                self.code.push(I::Else);
                self.value(ty, depth - 1)?;
                self.labels.pop();
                self.code.push(I::End);
            }
            10 => {
                // A block that a conditional branch can leave with a value.
                self.code.push(I::Block(BlockType::Result(ty)));
                self.labels.push(Some(ty));
                self.value(ty, depth - 1)?;
                self.value(ty, depth - 1)?;
                self.value(I32, depth - 1)?;
                self.code.push(I::BrIf(0));
                self.code.push(I::Drop);
                self.labels.pop();
                self.code.push(I::End);
            }
            11 if ty == I32 || ty == I64 => self.division(ty, depth)?,
            12 if ty == I32 => self.code.push(I::MemorySize(0)),
            _ => {
                let fitting: Vec<usize> =
                    (0..self.operations.len()).filter(|at| self.operations[*at].result == ty).collect();
                let at = *self.input.choose(&fitting)?;
                let (code, shape) = (self.operations[at].code.clone(), self.operations[at].shape);
                match shape {
                    Shape::Unary(operand) => self.value(operand, depth - 1)?,
                    Shape::Binary(operand) => {
                        self.value(operand, depth - 1)?;
                        self.value(operand, depth - 1)?;
                    }
                }
                self.code.push(code);
            }
        }
        Ok(())
    }

    fn division(&mut self, ty: ValType, depth: u32) -> Result<()> {
        self.value(ty, depth - 1)?;
        let wide = ty == I64;
        if self.below(3)? == 0 {
            // Zero and minus one are possible and trap.
            let divisor = i32::from(self.input.arbitrary::<i8>()?);
            self.code.push(if wide { I::I64Const(divisor.into()) } else { I::I32Const(divisor) });
        } else {
            self.value(ty, depth - 1)?;
            if self.below(50)? != 7 {
                // Odd and positive, so never zero or minus one.
                self.code.extend(if wide {
                    [I::I64Const(0xffff), I::I64And, I::I64Const(1), I::I64Or]
                } else {
                    [I::I32Const(0xffff), I::I32And, I::I32Const(1), I::I32Or]
                });
            }
        }
        let choice = self.below(4)?;
        self.code.push(match (wide, choice) {
            (false, 0) => I::I32DivS,
            (false, 1) => I::I32DivU,
            (false, 2) => I::I32RemS,
            (false, _) => I::I32RemU,
            (true, 0) => I::I64DivS,
            (true, 1) => I::I64DivU,
            (true, 2) => I::I64RemS,
            (true, _) => I::I64RemU,
        });
        Ok(())
    }

    fn constant(&mut self, ty: ValType) -> Result<I<'static>> {
        let raw: u64 = self.input.arbitrary()?;
        let small = i64::from(raw as i8);
        // Edges of the types, small numbers and random bits.
        let bits = match raw >> 61 {
            0 | 1 => small as u64,
            2 => 1 << 31,
            3 => u64::from(u32::MAX >> 1),
            4 => 1 << 63,
            _ => raw,
        };
        Ok(match ty {
            I32 => I::I32Const(bits as i32),
            I64 => I::I64Const(bits as i64),
            F32 if raw & 1 == 0 => I::F32Const(Ieee32::new((small as f32 / 4.0).to_bits())),
            F32 => I::F32Const(Ieee32::new(bits as u32)),
            _ if raw & 1 == 0 => I::F64Const(Ieee64::new((small as f64 / 4.0).to_bits())),
            _ => I::F64Const(Ieee64::new(bits)),
        })
    }
}
