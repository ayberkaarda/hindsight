//! Instances of modules and everything they share.

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::Trap;
use crate::memory::{MOST_PAGES, Memory};
use crate::module::{
    Constant, ElementSegment, Export, ExternType, FuncType, GlobalType, MemoryType, Module, SegmentMode,
    TableType, ValType,
};
use crate::state::MOST_LISTS;

/// Limits that never depend on the machine, so that a program behaves the same
/// everywhere. A store also has at most 1,000 instances and 1,000 tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    /// Largest size of all memories together, in pages of 64 KiB
    pub memory_pages: u32,
    /// Largest number of entries in all tables together
    pub table_entries: u32,
    /// Largest number of slots of all frames together
    pub stack_slots: u32,
    /// Largest number of nested calls
    pub call_depth: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self { memory_pages: 16_384, table_entries: 1_000_000, stack_slots: 1 << 20, call_depth: 1 << 17 }
    }
}

/// Why a module could not be connected to its imports.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    /// The number of provided items is not the number of imports.
    #[error("unknown import: {expected} items are needed, {given} were given")]
    Count {
        /// Number of imports
        expected: usize,
        /// Number of provided items
        given: usize,
    },
    /// An item has another type than the import.
    #[error("incompatible import type: {module}.{name}")]
    Type {
        /// First part of the name of the import
        module: String,
        /// Second part of the name
        name: String,
    },
    /// The module asks for more memory or table entries than allowed.
    #[error("the module needs more {0} than the limit allows")]
    Limit(&'static str),
    /// A reference to a function that does not exist.
    #[error("unknown function reference")]
    Reference,
    /// A data or element segment does not fit.
    #[error(transparent)]
    Trap(#[from] Trap),
}

/// The address of an item in a [`Store`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extern {
    /// Function address
    Func(u32),
    /// Table address
    Table(u32),
    /// Memory address
    Memory(u32),
    /// Global address
    Global(u32),
}

/// A function in a [`Store`]. The layout is fixed for compiled code.
#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct Func {
    /// Index into the types of the store
    pub ty: u32,
    /// The instance with the code, or [`Self::HOST`]
    pub instance: u32,
    /// Position of the first instruction. For a function outside the machine
    /// a number that has a meaning only for the caller of the machine.
    pub start: u32,
}

impl Func {
    /// Marks a function outside the machine. No instance has this number.
    pub const HOST: u32 = u32::MAX;
}

#[derive(Debug, Clone)]
pub(crate) struct Table {
    /// References: 0 is null, everything else is the address plus one.
    pub entries: Vec<u64>,
    pub ty: TableType,
}

impl Table {
    /// Adds entries and returns the old size, or nothing if the table would
    /// exceed its maximum or use more than the `free` entries.
    pub(crate) fn grow(&mut self, count: u32, value: u64, free: &mut u32) -> Option<u32> {
        let old = self.entries.len() as u32;
        let new = old.checked_add(count)?;
        if self.ty.maximum.is_some_and(|maximum| new > maximum) {
            return None;
        }
        *free = free.checked_sub(count)?;
        self.entries.resize(new as usize, value);
        Some(old)
    }
}

/// A global variable in a [`Store`]. The layout is fixed for compiled code.
#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct Global {
    /// The value as a slot
    pub value: u64,
    /// The type
    pub ty: GlobalType,
}

#[derive(Debug, Clone)]
pub(crate) struct Instance {
    pub module: Arc<Module>,
    /// For each type of the module the index into the types of the store
    pub types: Vec<u32>,
    pub funcs: Vec<u32>,
    pub tables: Vec<u32>,
    pub memory: Option<u32>,
    pub globals: Vec<u32>,
    /// Entries of the element segments
    pub elements: Arc<[Box<[u64]>]>,
    pub dropped_elements: Vec<bool>,
    pub dropped_data: Vec<bool>,
}

/// All instances with their functions, tables, memories and globals.
#[derive(Debug, Clone)]
pub struct Store {
    pub(crate) limits: Limits,
    /// Pages that memories can still take
    pub(crate) free_pages: u32,
    /// Entries that tables can still take
    pub(crate) free_entries: u32,
    pub(crate) types: Vec<FuncType>,
    /// Positions in `types`. The order of the map is never used.
    type_numbers: HashMap<FuncType, u32>,
    pub(crate) funcs: Vec<Func>,
    pub(crate) tables: Vec<Table>,
    pub(crate) memories: Vec<Memory>,
    pub(crate) globals: Vec<Global>,
    pub(crate) instances: Vec<Instance>,
}

impl Store {
    /// An empty store.
    #[must_use]
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            free_pages: limits.memory_pages,
            free_entries: limits.table_entries,
            types: Vec::new(),
            type_numbers: HashMap::new(),
            funcs: Vec::new(),
            tables: Vec::new(),
            memories: Vec::new(),
            globals: Vec::new(),
            instances: Vec::new(),
        }
    }

    /// The limits given at the start.
    #[must_use]
    pub fn limits(&self) -> Limits {
        self.limits
    }

    fn intern(&mut self, ty: &FuncType) -> u32 {
        if let Some(known) = self.type_numbers.get(ty) {
            return *known;
        }
        let number = self.types.len() as u32;
        self.types.push(ty.clone());
        self.type_numbers.insert(ty.clone(), number);
        number
    }

    /// Brings a value from outside the machine into the form of its type: the
    /// upper half of 32-bit values is zero. Nothing if it refers to a function
    /// that does not exist.
    pub(crate) fn admit(&self, ty: ValType, value: u64) -> Option<u64> {
        match ty {
            ValType::I32 | ValType::F32 => Some(u64::from(value as u32)),
            ValType::I64 | ValType::F64 | ValType::ExternRef => Some(value),
            ValType::FuncRef => (value <= self.funcs.len() as u64).then_some(value),
        }
    }

    /// The same for a list. Nothing if the number of values is wrong.
    pub(crate) fn admit_all(&self, types: &[ValType], values: &[u64]) -> Option<Vec<u64>> {
        if types.len() != values.len() {
            return None;
        }
        types.iter().zip(values).map(|(ty, value)| self.admit(*ty, *value)).collect()
    }

    fn new_table(&mut self, ty: TableType, value: u64) -> Result<u32, LinkError> {
        if self.tables.len() >= MOST_LISTS {
            return Err(LinkError::Limit("tables"));
        }
        self.free_entries =
            self.free_entries.checked_sub(ty.initial).ok_or(LinkError::Limit("table entries"))?;
        self.tables.push(Table { entries: vec![value; ty.initial as usize], ty });
        Ok(self.tables.len() as u32 - 1)
    }

    fn new_memory(&mut self, ty: MemoryType) -> Result<u32, LinkError> {
        if ty.initial > MOST_PAGES {
            return Err(LinkError::Limit("memory"));
        }
        self.free_pages = self.free_pages.checked_sub(ty.initial).ok_or(LinkError::Limit("memory"))?;
        self.memories.push(Memory::new(ty));
        Ok(self.memories.len() as u32 - 1)
    }

    /// Adds a function that the caller of the machine executes.
    pub fn add_host_func(&mut self, ty: &FuncType, id: u32) -> Extern {
        let ty = self.intern(ty);
        self.funcs.push(Func { ty, instance: Func::HOST, start: id });
        Extern::Func(self.funcs.len() as u32 - 1)
    }

    /// Adds a table of null references.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Limit`] if too few entries are left.
    pub fn add_table(&mut self, ty: TableType) -> Result<Extern, LinkError> {
        self.new_table(ty, 0).map(Extern::Table)
    }

    /// Adds a memory of zeros.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Limit`] if too few pages are left.
    pub fn add_memory(&mut self, ty: MemoryType) -> Result<Extern, LinkError> {
        self.new_memory(ty).map(Extern::Memory)
    }

    /// Adds a global.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Reference`] if the value refers to a function that
    /// does not exist.
    pub fn add_global(&mut self, ty: GlobalType, value: u64) -> Result<Extern, LinkError> {
        let value = self.admit(ty.value, value).ok_or(LinkError::Reference)?;
        self.globals.push(Global { value, ty });
        Ok(Extern::Global(self.globals.len() as u32 - 1))
    }

    /// Creates an instance and fills its tables and memory. The start function
    /// is not called.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError`] if an import does not fit, a limit is exceeded or
    /// a segment is out of bounds. In the last case the earlier segments stay
    /// written, as the specification demands.
    pub fn instantiate(&mut self, module: &Arc<Module>, imports: &[Extern]) -> Result<u32, LinkError> {
        if imports.len() != module.imports.len() {
            return Err(LinkError::Count { expected: module.imports.len(), given: imports.len() });
        }
        self.check_limits(module)?;
        let types: Vec<u32> = module.types.iter().map(|ty| self.intern(ty)).collect();
        let mut instance = Instance {
            module: Arc::clone(module),
            types,
            funcs: Vec::new(),
            tables: Vec::new(),
            memory: None,
            globals: Vec::new(),
            elements: Arc::default(),
            dropped_elements: vec![false; module.elements.len()],
            dropped_data: Vec::new(),
        };
        for (import, given) in module.imports.iter().zip(imports) {
            if !self.fits(&instance, import.ty, *given) {
                return Err(LinkError::Type { module: import.module.clone(), name: import.name.clone() });
            }
            match *given {
                Extern::Func(address) => instance.funcs.push(address),
                Extern::Table(address) => instance.tables.push(address),
                Extern::Memory(address) => instance.memory = Some(address),
                Extern::Global(address) => instance.globals.push(address),
            }
        }
        let number = self.instances.len() as u32;
        for defined in &module.functions {
            let ty = instance.types[defined.ty as usize];
            instance.funcs.push(self.funcs.len() as u32);
            self.funcs.push(Func { ty, instance: number, start: defined.code.start });
        }
        for (ty, init) in &module.globals {
            let value = self.evaluate(&instance, *init);
            instance.globals.push(self.globals.len() as u32);
            self.globals.push(Global { value, ty: *ty });
        }
        for (ty, init) in &module.tables {
            let value = self.evaluate(&instance, *init);
            instance.tables.push(self.new_table(*ty, value)?);
        }
        if let Some(ty) = module.memory {
            instance.memory = Some(self.new_memory(ty)?);
        }
        instance.elements = self.elements(&instance);
        instance.dropped_data = vec![false; module.data.len()];
        self.instances.push(instance);
        self.fill(number, module)?;
        Ok(number)
    }

    /// The entries of all element segments of an instance.
    fn elements(&self, instance: &Instance) -> Arc<[Box<[u64]>]> {
        let entries = |segment: &ElementSegment| {
            segment.items.iter().map(|item| self.evaluate(instance, *item)).collect()
        };
        instance.module.elements.iter().map(entries).collect()
    }

    /// Makes the element segments again after a constant global has changed.
    pub(crate) fn renew_elements(&mut self) {
        for index in 0..self.instances.len() {
            self.instances[index].elements = self.elements(&self.instances[index]);
        }
    }

    /// Refuses a module before anything of it is created.
    fn check_limits(&self, module: &Module) -> Result<(), LinkError> {
        if self.instances.len() >= MOST_LISTS {
            return Err(LinkError::Limit("instances"));
        }
        if self.tables.len() + module.tables.len() > MOST_LISTS {
            return Err(LinkError::Limit("tables"));
        }
        if module.memory.is_some_and(|memory| memory.initial > self.free_pages) {
            return Err(LinkError::Limit("memory"));
        }
        let new = module.tables.iter().map(|(ty, _)| u64::from(ty.initial)).sum::<u64>();
        if new > u64::from(self.free_entries) {
            return Err(LinkError::Limit("table entries"));
        }
        Ok(())
    }

    fn fill(&mut self, number: u32, module: &Module) -> Result<(), Trap> {
        let number = number as usize;
        for (index, segment) in module.elements.iter().enumerate() {
            if let SegmentMode::Active { target, offset } = segment.mode {
                let start = self.evaluate(&self.instances[number], offset) as u32 as usize;
                let instance = &mut self.instances[number];
                let items = &instance.elements[index];
                let table = &mut self.tables[instance.tables[target as usize] as usize];
                table
                    .entries
                    .get_mut(start..start + items.len())
                    .ok_or(Trap::TableOutOfBounds)?
                    .copy_from_slice(items);
                // Only now: a function in a shared table can still use the
                // segment if it did not fit.
                instance.dropped_elements[index] = true;
            } else if segment.mode == SegmentMode::Declared {
                self.instances[number].dropped_elements[index] = true;
            }
        }
        for (index, segment) in module.data.iter().enumerate() {
            if let SegmentMode::Active { offset, .. } = segment.mode {
                let start = self.evaluate(&self.instances[number], offset) as u32;
                let instance = &mut self.instances[number];
                let memory = instance.memory.ok_or(Trap::MemoryOutOfBounds)?;
                self.memories[memory as usize].write(start, &segment.bytes)?;
                instance.dropped_data[index] = true;
            }
        }
        Ok(())
    }

    fn evaluate(&self, instance: &Instance, constant: Constant) -> u64 {
        match constant {
            Constant::Value(value) => value,
            Constant::Global(index) => self.globals[instance.globals[index as usize] as usize].value,
            Constant::Func(index) => u64::from(instance.funcs[index as usize]) + 1,
        }
    }

    fn fits(&self, instance: &Instance, wanted: ExternType, given: Extern) -> bool {
        match (wanted, given) {
            (ExternType::Func(ty), Extern::Func(address)) => {
                self.funcs.get(address as usize).is_some_and(|func| func.ty == instance.types[ty as usize])
            }
            (ExternType::Table(ty), Extern::Table(address)) => {
                self.tables.get(address as usize).is_some_and(|table| {
                    table.ty.element == ty.element
                        && within(table.entries.len() as u32, table.ty.maximum, ty.initial, ty.maximum)
                })
            }
            (ExternType::Memory(ty), Extern::Memory(address)) => {
                self.memories.get(address as usize).is_some_and(|memory| {
                    let given = memory.ty();
                    within(given.initial, given.maximum, ty.initial, ty.maximum)
                })
            }
            (ExternType::Global(ty), Extern::Global(address)) => {
                self.globals.get(address as usize).is_some_and(|global| global.ty == ty)
            }
            _ => false,
        }
    }

    /// The address of an exported item.
    #[must_use]
    pub fn export(&self, instance: u32, name: &str) -> Option<Extern> {
        let instance = self.instances.get(instance as usize)?;
        Some(match instance.module.export(name)? {
            Export::Func(index) => Extern::Func(instance.funcs[index as usize]),
            Export::Table(index) => Extern::Table(instance.tables[index as usize]),
            Export::Memory(_) => Extern::Memory(instance.memory?),
            Export::Global(index) => Extern::Global(instance.globals[index as usize]),
        })
    }

    /// The address of the start function.
    #[must_use]
    pub fn start(&self, instance: u32) -> Option<u32> {
        let instance = self.instances.get(instance as usize)?;
        instance.module.start.map(|index| instance.funcs[index as usize])
    }

    /// The type of a function.
    #[must_use]
    pub fn func_type(&self, address: u32) -> Option<&FuncType> {
        self.funcs.get(address as usize).map(|func| &self.types[func.ty as usize])
    }

    /// The number given to [`Self::add_host_func`], if this is such a function.
    #[must_use]
    pub fn host_id(&self, address: u32) -> Option<u32> {
        let func = self.funcs.get(address as usize)?;
        (func.instance == Func::HOST).then_some(func.start)
    }

    /// The value and the type of a global.
    #[must_use]
    pub fn global(&self, address: u32) -> Option<(u64, ValType)> {
        self.globals.get(address as usize).map(|global| (global.value, global.ty.value))
    }

    /// The module of an instance.
    #[must_use]
    pub fn module(&self, instance: u32) -> Option<&Arc<Module>> {
        self.instances.get(instance as usize).map(|instance| &instance.module)
    }

    /// A memory by address.
    #[must_use]
    pub fn memory(&self, address: u32) -> Option<&Memory> {
        self.memories.get(address as usize)
    }

    /// The address of the memory that an instance uses.
    #[must_use]
    pub fn memory_of(&self, instance: u32) -> Option<u32> {
        self.instances.get(instance as usize)?.memory
    }

    /// Whether there is a table.
    #[must_use]
    pub fn has_tables(&self) -> bool {
        !self.tables.is_empty()
    }

    /// Number of memories.
    #[must_use]
    pub fn memories(&self) -> usize {
        self.memories.len()
    }

    /// A memory by address, for writing.
    pub fn memory_mut(&mut self, address: u32) -> Option<&mut Memory> {
        self.memories.get_mut(address as usize)
    }
}

/// The rule for imported tables and memories: at least as large as wanted, and
/// never able to grow further than wanted.
fn within(size: u32, maximum: Option<u32>, wanted: u32, wanted_maximum: Option<u32>) -> bool {
    size >= wanted && wanted_maximum.is_none_or(|wanted| maximum.is_some_and(|maximum| maximum <= wanted))
}
