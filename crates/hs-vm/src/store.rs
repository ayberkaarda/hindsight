//! Instances of modules and everything they share.

use std::sync::Arc;

use crate::Trap;
use crate::memory::Memory;
use crate::module::{
    Constant, Export, ExternType, FuncType, GlobalType, MemoryType, Module, SegmentMode, TableType, ValType,
};

/// Limits that never depend on the machine, so that a program behaves the same
/// everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Largest memory, in pages of 64 KiB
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
        Self { memory_pages: 16_384, table_entries: 10_000_000, stack_slots: 1 << 20, call_depth: 1 << 17 }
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

#[derive(Debug, Clone, Copy)]
pub(crate) enum Code {
    Defined {
        instance: u32,
        function: u32,
    },
    /// The number has a meaning only for the caller of the machine.
    Host(u32),
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Func {
    /// Index into the types of the store
    pub ty: u32,
    pub code: Code,
}

#[derive(Debug, Clone)]
pub(crate) struct Table {
    /// References: 0 is null, everything else is the address plus one.
    pub entries: Vec<u64>,
    pub ty: TableType,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Global {
    pub value: u64,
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
    /// Entries of the element segments; dropped ones are empty.
    pub elements: Vec<Vec<u64>>,
    pub dropped_data: Vec<bool>,
}

/// All instances with their functions, tables, memories and globals.
#[derive(Debug, Clone, Default)]
pub struct Store {
    pub(crate) limits: Limits,
    pub(crate) types: Vec<FuncType>,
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
        Self { limits, ..Self::default() }
    }

    /// The limits given at the start.
    #[must_use]
    pub fn limits(&self) -> Limits {
        self.limits
    }

    fn intern(&mut self, ty: &FuncType) -> u32 {
        let known = self.types.iter().position(|other| other == ty);
        known.unwrap_or_else(|| {
            self.types.push(ty.clone());
            self.types.len() - 1
        }) as u32
    }

    /// Adds a function that the caller of the machine executes.
    pub fn add_host_func(&mut self, ty: &FuncType, id: u32) -> Extern {
        let ty = self.intern(ty);
        self.funcs.push(Func { ty, code: Code::Host(id) });
        Extern::Func(self.funcs.len() as u32 - 1)
    }

    /// Adds a table of null references.
    pub fn add_table(&mut self, ty: TableType) -> Extern {
        self.tables.push(Table { entries: vec![0; ty.initial as usize], ty });
        Extern::Table(self.tables.len() as u32 - 1)
    }

    /// Adds a memory of zeros.
    pub fn add_memory(&mut self, ty: MemoryType) -> Extern {
        self.memories.push(Memory::new(ty, self.limits.memory_pages));
        Extern::Memory(self.memories.len() as u32 - 1)
    }

    /// Adds a global.
    pub fn add_global(&mut self, ty: GlobalType, value: u64) -> Extern {
        self.globals.push(Global { value, ty });
        Extern::Global(self.globals.len() as u32 - 1)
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
            elements: Vec::new(),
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
        for (function, defined) in module.functions.iter().enumerate() {
            let ty = instance.types[defined.ty as usize];
            let code = Code::Defined { instance: number, function: function as u32 };
            instance.funcs.push(self.funcs.len() as u32);
            self.funcs.push(Func { ty, code });
        }
        for (ty, init) in &module.globals {
            let value = self.evaluate(&instance, *init);
            instance.globals.push(self.globals.len() as u32);
            self.globals.push(Global { value, ty: *ty });
        }
        for (ty, init) in &module.tables {
            let value = self.evaluate(&instance, *init);
            instance.tables.push(self.tables.len() as u32);
            self.tables.push(Table { entries: vec![value; ty.initial as usize], ty: *ty });
        }
        if let Some(ty) = module.memory {
            instance.memory = Some(self.memories.len() as u32);
            self.memories.push(Memory::new(ty, self.limits.memory_pages));
        }
        for segment in &module.elements {
            let items = segment.items.iter().map(|item| self.evaluate(&instance, *item)).collect();
            instance.elements.push(items);
        }
        instance.dropped_data = vec![false; module.data.len()];
        self.instances.push(instance);
        self.fill(number, module)?;
        Ok(number)
    }

    fn check_limits(&self, module: &Module) -> Result<(), LinkError> {
        if module.memory.is_some_and(|memory| memory.initial > self.limits.memory_pages) {
            return Err(LinkError::Limit("memory"));
        }
        let used = self.tables.iter().map(|table| table.entries.len() as u64).sum::<u64>();
        let new = module.tables.iter().map(|(ty, _)| u64::from(ty.initial)).sum::<u64>();
        if used + new > u64::from(self.limits.table_entries) {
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
                let items = std::mem::take(&mut instance.elements[index]);
                let table = &mut self.tables[instance.tables[target as usize] as usize];
                table
                    .entries
                    .get_mut(start..start + items.len())
                    .ok_or(Trap::TableOutOfBounds)?
                    .copy_from_slice(&items);
            } else if segment.mode == SegmentMode::Declared {
                self.instances[number].elements[index] = Vec::new();
            }
        }
        for (index, segment) in module.data.iter().enumerate() {
            if let SegmentMode::Active { offset, .. } = segment.mode {
                let start = self.evaluate(&self.instances[number], offset) as u32;
                let instance = &mut self.instances[number];
                instance.dropped_data[index] = true;
                let memory = instance.memory.ok_or(Trap::MemoryOutOfBounds)?;
                self.memories[memory as usize].write(start, &segment.bytes)?;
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
        match self.funcs.get(address as usize)?.code {
            Code::Host(id) => Some(id),
            Code::Defined { .. } => None,
        }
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
