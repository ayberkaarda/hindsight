//! The state of a machine as plain data, without the pages of the memories.

use serde::{Deserialize, Serialize};

use crate::Memory;
use crate::machine::{Exit, Frame, Machine, OUTSIDE};

/// Everything that decides how a program continues, except the bytes in its
/// memories and what the module file already says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    /// Number of executed instructions
    pub tick: u64,
    /// The running instance
    pub instance: u32,
    /// Position of the next instruction
    pub pc: u32,
    /// First slot of the running function
    pub base: u32,
    /// The function that was called from outside
    pub outermost: Option<u32>,
    /// Called functions, outermost first
    pub frames: Vec<Frame>,
    /// The slots that belong to a frame
    pub stack: Vec<u64>,
    /// The values of all globals
    pub globals: Vec<u64>,
    /// The entries of all tables
    pub tables: Vec<Vec<u64>>,
    /// Number of pages of 64 KiB of each memory
    pub memory_pages: Vec<u32>,
    /// For each instance the element segments that were dropped or used up
    pub dropped_elements: Vec<Vec<bool>>,
    /// The same for data segments
    pub dropped_data: Vec<Vec<bool>>,
}

/// A state that does not belong to the module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the saved state does not fit the module: {0}")]
pub struct StateError(pub &'static str);

impl Machine {
    /// Copies the state. The pages of the memories are read separately.
    #[must_use]
    pub fn state(&self) -> State {
        let store = &self.store;
        State {
            tick: self.tick,
            instance: self.instance,
            pc: self.pc,
            base: self.base,
            outermost: self.outermost,
            frames: self.frames.clone(),
            stack: self.stack[..self.used_slots()].to_vec(),
            globals: store.globals.iter().map(|global| global.value).collect(),
            tables: store.tables.iter().map(|table| table.entries.clone()).collect(),
            memory_pages: store.memories.iter().map(Memory::pages).collect(),
            dropped_elements: store.instances.iter().map(|one| one.dropped_elements.clone()).collect(),
            dropped_data: store.instances.iter().map(|one| one.dropped_data.clone()).collect(),
        }
    }

    /// Slots that can still be read. A function may have more slots than the
    /// function it calls, so all frames count, not only the last one.
    fn used_slots(&self) -> usize {
        if self.frames.is_empty() {
            let ty = self.outermost.and_then(|func| self.store.func_type(func));
            return ty.map_or(0, |ty| ty.results.len());
        }
        let mut used = 0;
        let (mut instance, mut pc, mut base) = (self.instance, self.pc, self.base);
        for frame in self.frames.iter().rev() {
            used = used.max(self.frame_end(instance, pc, base).unwrap_or(0));
            (instance, pc, base) = (frame.return_instance, frame.return_pc, frame.return_base);
        }
        used
    }

    /// The slot behind a frame. Before `Enter` only the arguments count: the
    /// other slots still hold what an earlier function left there.
    fn frame_end(&self, instance: u32, pc: u32, base: u32) -> Option<usize> {
        let module = &self.store.instances.get(instance as usize)?.module;
        let function = &module.functions[module.function_at(pc)?];
        let slots = if pc == function.code.start {
            module.types[function.ty as usize].params.len()
        } else {
            usize::from(function.slots)
        };
        Some(base as usize + slots)
    }

    /// Takes over a state. The machine must come from the same module and
    /// limits. Bytes of the memories stay as they are; new pages are zero.
    ///
    /// # Errors
    ///
    /// Returns [`StateError`] if the state cannot come from such a machine.
    /// The state may come from a damaged file, so everything that could make
    /// the machine fail later is checked. The machine is unchanged then.
    pub fn restore(&mut self, state: &State) -> Result<(), StateError> {
        self.check(state).map_err(StateError)?;
        let store = &mut self.store;
        let mut pages = store.limits.memory_pages;
        for (memory, size) in store.memories.iter_mut().zip(&state.memory_pages) {
            memory.set_pages(*size);
            pages -= size;
        }
        store.free_pages = pages;
        let mut entries = store.limits.table_entries;
        for (table, saved) in store.tables.iter_mut().zip(&state.tables) {
            table.entries.clone_from(saved);
            entries -= saved.len() as u32;
        }
        store.free_entries = entries;
        for (global, value) in store.globals.iter_mut().zip(&state.globals) {
            global.value = *value;
        }
        for (index, instance) in store.instances.iter_mut().enumerate() {
            instance.dropped_elements.clone_from(&state.dropped_elements[index]);
            instance.dropped_data.clone_from(&state.dropped_data[index]);
        }
        self.stack[..state.stack.len()].copy_from_slice(&state.stack);
        self.frames.clone_from(&state.frames);
        self.outermost = state.outermost;
        self.tick = state.tick;
        self.instance = state.instance;
        self.pc = state.pc;
        self.base = state.base;
        self.exit = self.frames.is_empty().then_some(Exit::Finished);
        Ok(())
    }

    fn check(&self, state: &State) -> Result<(), &'static str> {
        let store = &self.store;
        let limits = store.limits;
        if state.memory_pages.len() != store.memories.len()
            || state.tables.len() != store.tables.len()
            || state.globals.len() != store.globals.len()
        {
            return Err("number of memories, tables or globals");
        }
        let pages: u64 = state.memory_pages.iter().map(|pages| u64::from(*pages)).sum();
        let entries: u64 = state.tables.iter().map(|table| table.len() as u64).sum();
        if pages > u64::from(limits.memory_pages) || entries > u64::from(limits.table_entries) {
            return Err("size of memories or tables");
        }
        let dropped = |saved: &[Vec<bool>], own: &dyn Fn(usize) -> usize| {
            saved.len() == store.instances.len()
                && saved.iter().enumerate().all(|(index, saved)| saved.len() == own(index))
        };
        if !dropped(&state.dropped_elements, &|index| store.instances[index].dropped_elements.len())
            || !dropped(&state.dropped_data, &|index| store.instances[index].dropped_data.len())
        {
            return Err("number of segments");
        }
        if state.outermost.is_some_and(|func| store.func_type(func).is_none()) {
            return Err("the first function");
        }
        if state.stack.len() > self.stack.len() || state.frames.len() > limits.call_depth as usize + 1 {
            return Err("size of the stack");
        }
        let (mut instance, mut pc, mut base) = (state.instance, state.pc, state.base);
        for (index, frame) in state.frames.iter().enumerate().rev() {
            let end = self.frame_end(instance, pc, base).ok_or("a position in the code")?;
            // The arguments of a function that has not checked the limit yet
            // may lie behind it.
            if base > limits.stack_slots || end > self.stack.len() {
                return Err("position of a frame");
            }
            if (frame.return_pc == OUTSIDE) != (index == 0) {
                return Err("a return position");
            }
            (instance, pc, base) = (frame.return_instance, frame.return_pc, frame.return_base);
        }
        Ok(())
    }
}
