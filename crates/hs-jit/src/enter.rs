//! The border between Rust and the compiled code. This is the only module with
//! `unsafe` code.

#![allow(unsafe_code, reason = "running compiled code needs it")]

use std::mem::offset_of;

use hs_vm::{Frame, Func, Global, Parts};

/// What compiled code needs from the machine. It keeps the address of this
/// structure in `r15`.
#[derive(Debug)]
#[repr(C)]
pub(crate) struct Context {
    /// First slot of the stack
    pub stack: *mut u64,
    /// First slot of the running function
    pub slots: *mut u64,
    /// The largest end of a frame
    pub stack_limit: *mut u64,
    /// Behind the last called function
    pub frames: *mut Frame,
    /// The largest value of `frames` at the start of a function
    pub frames_limit: *mut Frame,
    pub memory: *mut u8,
    pub memory_length: u64,
    pub written: *mut u8,
    pub globals: *mut Global,
    pub global_addresses: *const u32,
    pub funcs: *const Func,
    pub funcs_length: u64,
    pub types: *const u32,
    pub tables: *const Table,
    /// For each internal instruction where its code begins, see
    /// [`crate::code::Code`]
    pub entries: *const u64,
    /// The code that returns to Rust
    pub leave: u64,
    /// Instructions until the limit
    pub left: u64,
    pub instance: u32,
    pub pc: u32,
    pub reason: u32,
}

/// The entries of a table.
#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub(crate) struct Table {
    pub entries: *const u64,
    pub length: u64,
}

const _: () = {
    assert!(size_of::<Frame>() == 12 && size_of::<Func>() == 12);
    assert!(size_of::<Global>() == 16 && offset_of!(Global, value) == 0);
    assert!(size_of::<Table>() == 16);
};

/// Why compiled code returned. The machine stands in front of an instruction
/// that was not executed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum Reason {
    /// The interpreter has to execute the next instruction.
    Interpret,
    /// The limit is inside the next block.
    Limit,
    /// The next instruction has no code yet.
    Missing,
}

/// Where compiled code can be entered.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Entry<'c> {
    /// The code for entering
    pub enter: &'c [u8],
    /// The code for leaving
    pub leave: u64,
    /// For each instruction of the module the address of its code
    pub entries: &'c [std::sync::atomic::AtomicU64],
    /// The one to begin with
    pub start: u64,
}

/// Runs compiled code until it returns, at the latest at the limit.
///
/// # Safety
///
/// `entry` must describe code made by [`crate::compile`] from the module of the
/// parts. `start` must be the entry of the instruction at `parts.pc`, and the
/// limit must not be in the past.
pub(crate) unsafe fn enter(parts: Parts<'_>, entry: Entry<'_>, limit: u64) -> Reason {
    let depth = parts.frames.len();
    let deepest = parts.limits.call_depth as usize;
    // The code adds a frame before the function that is called looks at the
    // depth.
    parts.frames.reserve((deepest + 2).saturating_sub(depth));
    let tables: Vec<_> = parts
        .tables
        .iter()
        .map(|table| Table { entries: table.0.as_ptr(), length: table.0.len() as u64 })
        .collect();
    let stack = parts.stack.as_mut_ptr();
    let frames = parts.frames.as_mut_ptr();
    let mut context = Context {
        stack,
        slots: stack.wrapping_add(*parts.base as usize),
        stack_limit: stack.wrapping_add(parts.limits.stack_slots as usize),
        frames: frames.wrapping_add(depth),
        frames_limit: frames.wrapping_add(deepest),
        memory: parts.memory.as_mut_ptr(),
        memory_length: parts.memory.len() as u64,
        written: parts.written.as_mut_ptr(),
        globals: parts.globals.as_mut_ptr(),
        global_addresses: parts.global_addresses.as_ptr(),
        funcs: parts.funcs.as_ptr(),
        funcs_length: parts.funcs.len() as u64,
        types: parts.types.as_ptr(),
        tables: tables.as_ptr(),
        entries: entry.entries.as_ptr().cast(),
        leave: entry.leave,
        left: limit - *parts.tick,
        instance: parts.instance,
        pc: *parts.pc,
        reason: 0,
    };
    // SAFETY: `enter` is the code made by `compile::border` for exactly this
    // type. It keeps the registers that belong to the caller and uses no stack
    // besides that. The caller promises that `start` fits the state. From
    // there on every access is covered: slots by the check at the start of
    // each function and the 65,536 slots behind the limit, frames by the
    // reserved space above, the memory and tables by a check of each address,
    // and globals and types by the validation of the module. All pointers come
    // from `parts`, which is borrowed until the end of this function.
    unsafe {
        let enter: extern "sysv64" fn(*mut Context, u64) = std::mem::transmute(entry.enter.as_ptr());
        enter(&raw mut context, entry.start);
    }
    // SAFETY: The code moves this pointer by whole frames inside the reserved
    // space, never below the first frame, and writes a frame before it moves
    // the pointer over it.
    unsafe {
        let depth = context.frames.offset_from(frames) as usize;
        parts.frames.set_len(depth);
    }
    *parts.base = ((context.slots.addr() - stack.addr()) / size_of::<u64>()) as u32;
    *parts.pc = context.pc;
    *parts.tick = limit - context.left;
    match context.reason {
        0 => Reason::Interpret,
        1 => Reason::Limit,
        _ => Reason::Missing,
    }
}
