//! The compiled code of a module.

use std::ops::Range;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use hs_vm::Module;
use memmap2::{Mmap, MmapMut};

use crate::compile::{self, border};
use crate::enter::Entry;

/// Longest function that is compiled, in internal instructions. The code can
/// also be too long, see [`compile::function`].
const LONGEST: u32 = 200_000;
/// Most code of one module in bytes. After that new functions stay with the
/// interpreter.
const MOST_CODE: usize = 256 << 20;
/// Most pieces of memory with code. Systems limit their number.
const MOST_PIECES: usize = 30_000;

const UNKNOWN: u8 = 0;
const COMPILED: u8 = 1;
const REFUSED: u8 = 2;

/// The compiled functions of one module. Several machines can use it at the
/// same time.
#[derive(Debug)]
pub(crate) struct Code {
    pub module: Arc<Module>,
    /// For each instruction of the module the address of its code. Where no
    /// code can be entered it is the address of `missing`, so compiled code
    /// jumps there without a check.
    entries: Box<[AtomicU64]>,
    /// What is known about each function
    functions: Box<[AtomicU8]>,
    border: Mmap,
    leave: u64,
    missing: u64,
    pieces: Mutex<Pieces>,
    /// Whether stores mark their pages
    tracking: bool,
}

#[derive(Debug, Default)]
struct Pieces {
    all: Vec<Mmap>,
    size: usize,
}

/// Copies code to memory of its own. The memory is never writable and
/// executable at the same time.
fn executable(code: &[u8]) -> std::io::Result<Mmap> {
    let mut memory = MmapMut::map_anon(code.len())?;
    memory.copy_from_slice(code);
    memory.make_exec()
}

impl Code {
    /// Returns nothing if the system allows no executable memory.
    pub fn new(module: &Arc<Module>, tracking: bool) -> Option<Self> {
        let made = border().ok()?;
        let border = executable(&made.bytes).ok()?;
        let address = |offset: usize| border.as_ptr().addr() as u64 + offset as u64;
        let missing = address(made.missing);
        Some(Self {
            module: Arc::clone(module),
            entries: module.code().iter().map(|_| AtomicU64::new(missing)).collect(),
            functions: module.functions().iter().map(|_| AtomicU8::new(UNKNOWN)).collect(),
            leave: address(made.leave),
            missing,
            border,
            pieces: Mutex::default(),
            tracking,
        })
    }

    /// Where the instruction can be entered.
    pub fn entry(&self, pc: u32) -> Option<Entry<'_>> {
        let start = self.entries.get(pc as usize)?.load(Ordering::Acquire);
        let entry = Entry { enter: &self.border, leave: self.leave, entries: &self.entries, start };
        (start != self.missing).then_some(entry)
    }

    /// Whether the function that begins here can still be compiled.
    pub fn is_open(&self, function: usize) -> bool {
        self.functions[function].load(Ordering::Relaxed) == UNKNOWN
    }

    /// Number of functions with code.
    pub fn count(&self) -> usize {
        self.functions.iter().filter(|function| function.load(Ordering::Relaxed) == COMPILED).count()
    }

    /// Compiles a function unless that has been tried before.
    pub fn compile(&self, function: usize) {
        let mut pieces = self.pieces.lock().unwrap_or_else(PoisonError::into_inner);
        // Another thread can have done it in the meantime.
        if self.is_open(function) {
            let result = if self.add(function, &mut pieces).is_some() { COMPILED } else { REFUSED };
            self.functions[function].store(result, Ordering::Relaxed);
        }
    }

    fn add(&self, function: usize, pieces: &mut Pieces) -> Option<()> {
        let code = self.module.functions()[function].code.clone();
        if code.len() as u32 > LONGEST || pieces.size >= MOST_CODE || pieces.all.len() >= MOST_PIECES {
            return None;
        }
        let compiled = compile::function(&self.module, function, self.tracking).ok()??;
        let memory = executable(&compiled.bytes).ok()?;
        let start = memory.as_ptr().addr() as u64;
        // The code is complete before its addresses can be seen.
        for (pc, offset) in &compiled.entries {
            self.entries[*pc as usize].store(start + u64::from(*offset), Ordering::Release);
        }
        pieces.size += compiled.bytes.len();
        pieces.all.push(memory);
        Some(())
    }
}

/// The code of a function as text: for each line the internal instruction that
/// it belongs to. Lines behind the last one belong to stops in front of
/// instructions.
pub(crate) fn listing(module: &Module, function: usize) -> Option<Vec<(u32, String)>> {
    use iced_x86::{Decoder, DecoderOptions, Formatter, IntelFormatter};
    let compiled = compile::function(module, function, true).ok()??;
    let mut formatter = IntelFormatter::new();
    formatter.options_mut().set_space_after_operand_separator(true);
    formatter.options_mut().set_hex_prefix("0x");
    formatter.options_mut().set_hex_suffix("");
    let Range { start, end } = module.functions()[function].code;
    let mut lines = Vec::new();
    for instruction in &mut Decoder::with_ip(64, &compiled.bytes, 0, DecoderOptions::NONE) {
        let offset = instruction.ip() as u32;
        let index = compiled.offsets.partition_point(|one| *one <= offset);
        let mut text = String::new();
        formatter.format(&instruction, &mut text);
        lines.push(((start + index as u32).saturating_sub(1).min(end), format!("{offset:4x}  {text}")));
    }
    Some(lines)
}
