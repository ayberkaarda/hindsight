//! The state of a machine for another engine.

use std::sync::Arc;

use crate::machine::{Frame, Machine};
use crate::memory::Memory;
use crate::module::Module;
use crate::store::{Func, Global, Limits};

/// A table as compiled code sees it.
#[derive(Debug, Clone, Copy)]
pub struct Table<'m>(pub &'m [u64]);

/// Everything that instructions of the running instance use directly. An engine
/// that changes it must leave exactly what the interpreter would leave at the
/// same tick.
#[derive(Debug)]
pub struct Parts<'m> {
    /// The module of the running instance
    pub module: &'m Arc<Module>,
    /// The number of the running instance
    pub instance: u32,
    /// Position of the next instruction
    pub pc: &'m mut u32,
    /// First slot of the running function
    pub base: &'m mut u32,
    /// Number of executed instructions
    pub tick: &'m mut u64,
    /// All slots. There are 65,536 more than the limit says.
    pub stack: &'m mut [u64],
    /// Called functions, outermost first
    pub frames: &'m mut Vec<Frame>,
    /// The bytes of the memory, or nothing if the instance has none
    pub memory: &'m mut [u8],
    /// One byte for each tracked page of the memory: 1 if it was written
    pub written: &'m mut [u8],
    /// The globals of all instances
    pub globals: &'m mut [Global],
    /// For each global of the module its position in `globals`
    pub global_addresses: &'m [u32],
    /// The functions of all instances
    pub funcs: &'m [Func],
    /// For each type of the module the number that is in `funcs`
    pub types: &'m [u32],
    /// The tables of the module. An entry is 0 or the position in `funcs` plus
    /// one.
    pub tables: Vec<Table<'m>>,
    /// The limits of the machine
    pub limits: Limits,
}

impl Machine {
    /// The state for another engine, or nothing if the machine cannot continue
    /// at the moment.
    pub fn parts(&mut self) -> Option<Parts<'_>> {
        if self.exit.is_some() {
            return None;
        }
        let store = &mut self.store;
        let instance = &store.instances[self.instance as usize];
        let memory = instance.memory.map(|address| &mut store.memories[address as usize]);
        let (memory, written) = memory.map(Memory::parts).unwrap_or_default();
        Some(Parts {
            module: &instance.module,
            instance: self.instance,
            pc: &mut self.pc,
            base: &mut self.base,
            tick: &mut self.tick,
            stack: &mut self.stack,
            frames: &mut self.frames,
            memory,
            written,
            globals: &mut store.globals,
            global_addresses: &instance.globals,
            funcs: &store.funcs,
            types: &instance.types,
            tables: instance
                .tables
                .iter()
                .map(|table| Table(&store.tables[*table as usize].entries))
                .collect(),
            limits: store.limits,
        })
    }
}
