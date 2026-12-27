//! Connects a state with the source of the program.

use std::cell::Cell;
use std::ops::Range;

use hs_record::Program;
use hs_symbols::{Machine, Place, Written};
use hs_vm::{Instr, Module, Op, Shape};

use crate::view::Position;
use crate::watch::Watch;

/// A function that is being executed, as the debug information sees it.
#[derive(Debug)]
pub struct Scene<'a> {
    program: &'a Program,
    position: &'a Position,
    /// Instructions that [`Machine::written`] may still visit
    effort: Cell<usize>,
}

/// Enough for thousands of variables of a large function
const EFFORT: usize = 50_000_000;

impl<'a> Scene<'a> {
    /// `position` is one of the results of [`crate::frames`].
    #[must_use]
    pub fn new(program: &'a Program, position: &'a Position) -> Self {
        Self { program, position, effort: Cell::new(EFFORT) }
    }

    /// The address of the current instruction in the debug information.
    #[must_use]
    pub fn address(&self) -> Option<u32> {
        address(self.program.module(), self.position.pc)
    }

    /// Finds writes to a place. `frame` is the index of the function in the
    /// results of [`crate::frames`].
    #[must_use]
    pub fn watch(&self, place: Place, frame: u32) -> Option<Watch> {
        Some(match place {
            Place::Memory { address, length } => {
                let memory = self.memory_number()?;
                Watch::Memory { memory, start: address, length }
            }
            Place::Global(index) => Watch::Global(index),
            Place::Local(index) => {
                let index = u16::try_from(index).ok()?;
                Watch::Local { frame, index, parameter: index < self.position.parameters }
            }
        })
    }

    fn memory_number(&self) -> Option<u32> {
        let machine = &self.program.machine;
        machine.store.memory_of(machine.instance())
    }
}

/// The address of an instruction in the debug information.
#[must_use]
pub fn address(module: &Module, pc: u32) -> Option<u32> {
    module.offset(pc)?.checked_sub(module.code_section())
}

/// The first instruction of each range of addresses. A range without one is
/// left out: its instructions have become part of others.
#[must_use]
pub fn instructions(module: &Module, ranges: &[Range<u32>]) -> Vec<u32> {
    let mut all = Vec::new();
    for range in ranges {
        let start = range.start.saturating_add(module.code_section());
        let functions = module.functions();
        let next = functions.partition_point(|function| function.body.end <= start);
        let Some(function) = functions.get(next).filter(|function| function.body.contains(&start)) else {
            continue;
        };
        // The instructions of a function are in the order of their addresses.
        let (mut first, mut end) = (function.code.start, function.code.end);
        while first < end {
            let middle = first + (end - first) / 2;
            if address(module, middle).is_some_and(|address| address < range.start) {
                first = middle + 1;
            } else {
                end = middle;
            }
        }
        let inside = |pc: &u32| address(module, *pc).is_some_and(|address| range.contains(&address));
        all.extend(Some(first).filter(|pc| function.code.contains(pc)).filter(inside));
    }
    all.sort_unstable();
    all.dedup();
    all
}

impl Machine for Scene<'_> {
    fn local(&self, index: u32) -> Option<u64> {
        self.position.locals.get(index as usize).copied()
    }

    fn global(&self, index: u32) -> Option<u64> {
        self.program.machine.store.global(index).map(|(value, _)| value)
    }

    fn memory(&self, address: u32, length: u32) -> Option<&[u8]> {
        let memory = self.program.machine.store.memory(self.memory_number()?)?;
        memory.slice(address, length).ok()
    }

    fn written(&self, local: u32, range: Range<u32>) -> Written {
        let code = self.program.module().code();
        self.on_the_way(&range, |pc| writes(&code[pc as usize], local))
    }

    fn stored(&self, base: u32, bytes: Range<i64>, range: Range<u32>) -> Written {
        let code = self.program.module().code();
        self.on_the_way(&range, |pc| stores(code, pc, base, &bytes))
    }

    fn is_parameter(&self, local: u32) -> bool {
        local < u32::from(self.position.parameters)
    }
}

impl Scene<'_> {
    /// Whether the function executes a certain kind of instruction on its way
    /// from the start of a range to the current instruction.
    fn on_the_way(&self, range: &Range<u32>, wanted: impl Fn(u32) -> bool) -> Written {
        let module = self.program.module();
        let Some(function) = module.function_at(self.position.pc) else { return Written::Perhaps };
        let code = module.functions()[function].code.clone();
        // Rather uncertain than slow
        let size = code.len() * 2;
        let Some(left) = self.effort.get().checked_sub(size) else { return Written::Perhaps };
        self.effort.set(left);
        let inside = |pc: u32| address(module, pc).is_some_and(|address| range.contains(&address));
        on_the_way(module, code, inside, self.position.pc, wanted)
    }
}

/// Follows all ways through the part of a function that is `inside`, from
/// every place where the program can enter it to `end`.
fn on_the_way(
    module: &Module,
    code: Range<u32>,
    inside: impl Fn(u32) -> bool,
    end: u32,
    wanted: impl Fn(u32) -> bool,
) -> Written {
    const BEFORE: u8 = 1;
    const AFTER: u8 = 2;
    let index = |pc: u32| (pc - code.start) as usize;
    let inside: Vec<bool> = code.clone().map(inside).collect();
    if !code.contains(&end) || !inside[index(end)] {
        return Written::Perhaps;
    }
    let mut seen = vec![0_u8; inside.len()];
    let mut next = Vec::new();
    let mut nexts = Vec::new();
    if inside[0] {
        next.push((code.start, BEFORE));
    }
    for pc in code.clone().filter(|pc| !inside[index(*pc)]) {
        successors(module, pc, &mut nexts);
        let entered = nexts.iter().filter(|pc| code.contains(pc) && inside[index(**pc)]);
        next.extend(entered.map(|pc| (*pc, BEFORE)));
    }
    while let Some((pc, state)) = next.pop() {
        if seen[index(pc)] & state != 0 {
            continue;
        }
        seen[index(pc)] |= state;
        let state = if wanted(pc) { AFTER } else { state };
        successors(module, pc, &mut nexts);
        let entered = nexts.iter().filter(|pc| code.contains(pc) && inside[index(**pc)]);
        next.extend(entered.map(|pc| (*pc, state)));
    }
    match seen[index(end)] {
        BEFORE => Written::Never,
        AFTER => Written::Always,
        _ => Written::Perhaps,
    }
}

/// Whether an instruction writes a local. Results of calls are operands, which
/// have other slots than the locals.
fn writes(instruction: &Instr, local: u32) -> bool {
    let first = u32::from(instruction.d);
    if instruction.op == Op::CopyMany {
        return (first..first + u32::from(instruction.b)).contains(&local);
    }
    instruction.result_slot().is_some_and(|slot| u32::from(slot) == local)
}

/// Whether an instruction writes to bytes of the frame or computes the address
/// of one of them, for example for a function that fills an array.
fn stores(code: &[Instr], pc: u32, base: u32, bytes: &Range<i64>) -> bool {
    let instruction = &code[pc as usize];
    let is_base = |slot: u16| u32::from(slot) == base;
    let number = |value: u32| i64::from(value as i32);
    match (instruction.op, instruction.op.describe().0) {
        (op, Shape::Store) if is_base(instruction.a) => {
            let start = i64::from(instruction.imm);
            start < bytes.end && bytes.start < start + i64::from(op.access_width().unwrap_or(0))
        }
        (Op::I32AddImm, _) if is_base(instruction.a) => bytes.contains(&number(instruction.imm)),
        (Op::I32Add, _) if is_base(instruction.a) || is_base(instruction.b) => {
            let other = if is_base(instruction.a) { instruction.b } else { instruction.a };
            // Code without optimisation puts the number into a slot shortly
            // before.
            let before = code[..pc as usize].iter().rev().take(8);
            let set = before.clone().find(|one| one.result_slot() == Some(other));
            set.is_some_and(|set| set.op == Op::Const32 && bytes.contains(&number(set.imm)))
        }
        (Op::Copy, _) => is_base(instruction.a) && bytes.contains(&0),
        (Op::CopyMany, _) => {
            let first = u32::from(instruction.a);
            (first..first + u32::from(instruction.b)).contains(&base) && bytes.contains(&0)
        }
        (Op::MemoryCopy | Op::MemoryFill | Op::MemoryInit, _) => is_base(instruction.d) && bytes.contains(&0),
        _ => false,
    }
}

/// The instructions that can follow.
fn successors(module: &Module, pc: u32, all: &mut Vec<u32>) {
    all.clear();
    let instruction = &module.code()[pc as usize];
    match instruction.op {
        Op::Br => all.push(instruction.imm),
        Op::BrTable => all.extend((0..=instruction.imm).map(|entry| pc + 1 + entry)),
        Op::Return | Op::ReturnOne | Op::ReturnMany | Op::Unreachable => {}
        op => {
            all.push(pc + 1);
            if op.jumps() {
                all.push(instruction.imm);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

    use super::*;

    /// Local 0 as seen from the call, in the range that begins at a tick and
    /// has everything behind it.
    fn at_call(body: &str, start: impl Fn(&Instr) -> bool) -> Written {
        let text = format!("(module (func $stop) (func (param i32 i32) {body}))");
        let module = Module::new(&wat::parse_str(text).unwrap()).unwrap();
        let code = module.functions()[1].code.clone();
        let find = |wanted: &dyn Fn(&Instr) -> bool| {
            code.clone().find(|pc| wanted(&module.code()[*pc as usize])).unwrap()
        };
        let start = find(&start);
        let end = find(&|instruction| instruction.op == Op::Call);
        on_the_way(&module, code.clone(), |pc| pc >= start, end, |pc| writes(&module.code()[pc as usize], 0))
    }

    #[test]
    fn writes_on_the_way_to_an_instruction() {
        let set = "(local.set 0 (i32.const 5))";
        let all = |_: &Instr| true;
        for (body, expected) in [
            ("(call $stop)".to_owned(), Written::Never),
            (format!("{set} (call $stop)"), Written::Always),
            (format!("(call $stop) {set}"), Written::Never),
            (format!("(if (local.get 1) (then {set})) (call $stop)"), Written::Perhaps),
            (format!("(if (local.get 1) (then {set}) (else {set})) (call $stop)"), Written::Always),
            (format!("(if (local.get 1) (then {set} (return))) (call $stop)"), Written::Never),
            // The second round comes after the write.
            (format!("(loop (call $stop) {set} (br_if 0 (local.get 1)))"), Written::Perhaps),
            (format!("(block (block (br_table 0 1 0 (local.get 1))) {set}) (call $stop)"), Written::Perhaps),
        ] {
            assert_eq!(at_call(&body, all), expected, "{body}");
        }
    }

    #[test]
    fn the_first_instruction_of_many_ranges() {
        let set = "(local.set 0 (i32.const 5))";
        let text = format!("(module (func (param i32) {0}) (func (param i32) {0}))", set.repeat(120_000));
        let module = Module::new(&wat::parse_str(text).unwrap()).unwrap();
        let all: Vec<_> = module.functions().iter().flat_map(|function| function.code.clone()).collect();
        let start = std::time::Instant::now();
        let addresses = all.iter().map(|pc| address(&module, *pc).unwrap());
        let found = instructions(&module, &addresses.map(|at| at..at + 1).collect::<Vec<_>>());
        assert!(start.elapsed().as_secs() < 20, "it took {:?}", start.elapsed());
        // Of several instructions at one address only the first one counts.
        let first = |pc: &u32| *pc == 0 || address(&module, *pc) != address(&module, *pc - 1);
        assert_eq!(found, all.into_iter().filter(first).collect::<Vec<_>>());
        // A range between two instructions has none.
        let last = address(&module, found[found.len() - 1]).unwrap();
        assert!(instructions(&module, std::slice::from_ref(&(last + 1..last + 2))).is_empty());
    }

    #[test]
    fn a_range_begins_where_it_is_entered() {
        let body = "(local.set 0 (i32.const 5)) (local.set 1 (i32.const 6)) (call $stop)";
        assert_eq!(at_call(body, |instruction| instruction.d == 1), Written::Never);
        // One way jumps over the write and into the range.
        let body = "(block (br_if 0 (local.get 1)) (local.set 0 (i32.const 5))) (call $stop)";
        assert_eq!(at_call(body, |instruction| instruction.op == Op::Const32), Written::Perhaps);
    }
}
