//! The state of a machine as plain data, without the pages of the memories.

use std::fmt;
use std::marker::PhantomData;

use serde::de::{Deserializer, Error, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};

use crate::Memory;
use crate::instr::Op;
use crate::machine::{Exit, Frame, Machine, OUTSIDE};

/// Everything that decides how a program continues, except the bytes in its
/// memories and what the module file already says.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
    #[serde(deserialize_with = "few_lists")]
    pub tables: Vec<Vec<u64>>,
    /// Number of pages of 64 KiB of each memory
    pub memory_pages: Vec<u32>,
    /// For each instance the element segments that were dropped or used up
    #[serde(deserialize_with = "few_lists")]
    pub dropped_elements: Vec<Vec<bool>>,
    /// The same for data segments
    #[serde(deserialize_with = "few_lists")]
    pub dropped_data: Vec<Vec<bool>>,
}

/// An empty list takes one byte in a file and 24 in memory, so a hostile file
/// must not contain many of them.
fn few_lists<'de, D: Deserializer<'de>, T: Deserialize<'de>>(input: D) -> Result<Vec<Vec<T>>, D::Error> {
    struct Lists<T>(PhantomData<T>);

    impl<'de, T: Deserialize<'de>> Visitor<'de> for Lists<T> {
        type Value = Vec<Vec<T>>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "at most {MOST_LISTS} lists")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut input: A) -> Result<Self::Value, A::Error> {
            let mut lists = Vec::new();
            while let Some(list) = input.next_element()? {
                if lists.len() >= MOST_LISTS {
                    return Err(A::Error::invalid_length(lists.len() + 1, &self));
                }
                lists.push(list);
            }
            Ok(lists)
        }
    }

    input.deserialize_seq(Lists(PhantomData))
}

/// Most tables or instances in a saved state, and so in a store.
pub(crate) const MOST_LISTS: usize = 1_000;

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
        self.checked_slots(self.outermost, &self.frames, (self.instance, self.pc, self.base)).unwrap_or(0)
    }

    /// The same for any frames, with all checks that the interpreter relies
    /// on. `last` is instance, position and first slot of the last frame.
    fn checked_slots(
        &self,
        outermost: Option<u32>,
        frames: &[Frame],
        last: (u32, u32, u32),
    ) -> Result<usize, &'static str> {
        let limit = self.store.limits.stack_slots;
        let ty = |func| self.store.func_type(func).ok_or("the first function");
        if frames.is_empty() {
            return Ok(outermost.map(ty).transpose()?.map_or(0, |ty| ty.results.len()));
        }
        outermost.map(ty).transpose()?;
        let mut used = 0;
        let (mut instance, mut pc, mut base) = last;
        for (index, frame) in frames.iter().enumerate().rev() {
            let module = &self.store.instances.get(instance as usize).ok_or("an instance")?.module;
            let function = module.function_at(pc).ok_or("a position in the code")?;
            let function = &module.functions[function];
            // Before `Enter` only the arguments count: the other slots still
            // hold what an earlier function left there. The limit has not been
            // checked for them, so they may lie behind it.
            let end = if pc == function.code.start && index + 1 == frames.len() {
                if base > limit {
                    return Err("the position of a frame");
                }
                base as usize + module.types[function.ty as usize].params.len()
            } else {
                let end = base as usize + usize::from(function.slots);
                if end > limit as usize {
                    return Err("the position of a frame");
                }
                end
            };
            if (frame.return_pc == OUTSIDE) != (index == 0) {
                return Err("a return position");
            }
            // Each frame begins where the call of its caller says. So frames
            // never overlap more than in a real run.
            let start = if index == 0 {
                Some(0)
            } else {
                let caller = self.store.instances.get(frame.return_instance as usize);
                let call = caller.zip(frame.return_pc.checked_sub(1));
                let call = call.and_then(|(caller, pc)| caller.module.code.get(pc as usize));
                call.filter(|call| matches!(call.op, Op::Call | Op::CallImport | Op::CallIndirect))
                    .and_then(|call| frame.return_base.checked_add(u32::from(call.d)))
            };
            if start != Some(base) {
                return Err("the position of a frame");
            }
            used = used.max(end);
            (instance, pc, base) = (frame.return_instance, frame.return_pc, frame.return_base);
        }
        Ok(used)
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
        let mut constants_changed = false;
        for (global, value) in store.globals.iter_mut().zip(&state.globals) {
            constants_changed |= !global.ty.mutable && global.value != *value;
            global.value = *value;
        }
        if constants_changed {
            store.renew_elements();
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
        let mut memories = store.memories.iter().zip(&state.memory_pages);
        let mut tables = store.tables.iter().zip(&state.tables);
        if memories.any(|(memory, pages)| *pages > memory.most_pages())
            || tables
                .any(|(table, saved)| table.ty.maximum.is_some_and(|most| saved.len() as u64 > most.into()))
        {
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
        if state.frames.len() > limits.call_depth as usize + 1 {
            return Err("the number of frames");
        }
        // A shorter stack would leave slots of an earlier state behind.
        let last = (state.instance, state.pc, state.base);
        if state.stack.len() != self.checked_slots(state.outermost, &state.frames, last)? {
            return Err("the size of the stack");
        }
        Ok(())
    }
}
