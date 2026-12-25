//! Watching a program while it runs.

use crate::instr::{Instr, Op, Shape};

/// An instruction that is about to be executed.
#[derive(Debug, Clone, Copy)]
pub struct Step<'a> {
    /// The clock before the instruction
    pub tick: u64,
    /// The running instance
    pub instance: u32,
    /// Number of functions that are being executed
    pub depth: usize,
    /// Position of the instruction in the code of the instance
    pub pc: u32,
    /// The instruction
    pub instr: Instr,
    /// Address of the memory of the instance
    pub memory: Option<u32>,
    /// The slots of the running function and everything behind them
    pub(crate) slots: &'a [u64],
    /// Addresses of the globals of the instance
    pub(crate) globals: &'a [u32],
}

/// What an operation does to the memory: 0 nothing, 1 to 8 stores so many
/// bytes, [`BULK`] writes a range.
const STORES: [u8; Op::ALL.len()] = {
    let mut all = [0; Op::ALL.len()];
    let mut index = 0;
    while index < all.len() {
        let op = Op::ALL[index];
        all[op as usize] = match (op.describe().0, op.access_width()) {
            (Shape::Store, Some(width)) => width as u8,
            _ if matches!(op, Op::MemoryCopy | Op::MemoryFill | Op::MemoryInit) => BULK,
            _ => 0,
        };
        index += 1;
    }
    all
};
const BULK: u8 = u8::MAX;

impl Step<'_> {
    /// First address and number of the bytes that the instruction writes,
    /// also if they keep their value. If the range does not fit into the
    /// memory, the instruction traps and writes nothing.
    ///
    /// Bytes written by a function outside the machine are not known here.
    #[inline(always)]
    #[must_use]
    pub fn written_bytes(&self) -> Option<(u64, u64)> {
        let Instr { op, d, a, b, imm } = self.instr;
        match STORES[op as usize] {
            0 => None,
            BULK => Some((self.address(d), self.address(b))),
            width => Some((self.address(a) + u64::from(imm), u64::from(width))),
        }
    }

    #[inline(always)]
    fn address(&self, slot: u16) -> u64 {
        u64::from(self.slots[usize::from(slot)] as u32)
    }

    /// Address of the global that the instruction sets.
    #[inline(always)]
    #[must_use]
    pub fn written_global(&self) -> Option<u32> {
        (self.instr.op == Op::GlobalSet).then(|| self.globals[self.instr.imm as usize])
    }

    /// Whether the instruction writes a slot of the running function. The
    /// slots that a called function gets or gives back are not included.
    #[inline(always)]
    #[must_use]
    pub fn writes_slot(&self, slot: u16) -> bool {
        let Instr { op, d, a, b, imm } = self.instr;
        match op {
            Op::Enter => slot >= a && u32::from(slot) < imm,
            Op::CopyMany => slot >= d && slot - d < b,
            _ => d == slot && self.instr.result_slot().is_some(),
        }
    }
}

/// Looks at every instruction before it is executed.
pub trait Probe {
    /// Whether [`Self::step`] must be called at all.
    const ACTIVE: bool = true;

    /// Returns `true` to stop the machine before this instruction.
    fn step(&mut self, step: &Step<'_>) -> bool;

    /// A function outside the machine is about to write bytes. The machine
    /// does not call this itself. Returns `true` to stop before the call.
    fn host_write(&mut self, tick: u64, memory: u32, address: u32, length: usize) -> bool {
        let _ = (tick, memory, address, length);
        false
    }
}

/// Watches nothing and costs nothing.
impl Probe for () {
    const ACTIVE: bool = false;

    fn step(&mut self, _: &Step<'_>) -> bool {
        false
    }
}
