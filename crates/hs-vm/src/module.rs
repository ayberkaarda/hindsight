//! Reads, validates and lowers a WebAssembly module.

use std::collections::BTreeMap;
use std::ops::Range;

use wasmparser::{
    CompositeInnerType, ConstExpr, DataKind, ElementItems, ElementKind, ExternalKind, KnownCustom, Name,
    Operator, Parser, Payload, RefType, TableInit, TypeRef, ValidPayload, Validator, WasmFeatures,
};

use crate::instr::Instr;
use crate::lower::{self, Context};

/// What the machine supports, see section 8.1 of the design.
const FEATURES: WasmFeatures = WasmFeatures::MUTABLE_GLOBAL
    .union(WasmFeatures::SATURATING_FLOAT_TO_INT)
    .union(WasmFeatures::SIGN_EXTENSION)
    .union(WasmFeatures::REFERENCE_TYPES)
    .union(WasmFeatures::MULTI_VALUE)
    .union(WasmFeatures::BULK_MEMORY)
    .union(WasmFeatures::FLOATS)
    .union(WasmFeatures::GC_TYPES);

/// Tables of one module, imported ones included. Compilers use one.
const MAX_TABLES: u32 = 100;

/// Why a module was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ModuleError {
    /// The bytes are not a valid module.
    #[error("invalid module at offset {offset:#x}: {message}")]
    Invalid {
        /// What is wrong.
        message: String,
        /// Where in the file.
        offset: u64,
    },
    /// The module uses something outside the supported set.
    #[error("the module needs {feature}, which is not supported (offset {offset:#x})")]
    Unsupported {
        /// The name of the WebAssembly feature.
        feature: String,
        /// Where in the file.
        offset: u64,
    },
    /// A function has more parameters, locals and operands than a frame holds.
    #[error("function {function} needs more than 65535 slots")]
    FrameTooLarge {
        /// The index of the function.
        function: u32,
    },
    /// The file or its code is larger than the positions can express.
    #[error("the module is too large")]
    TooLarge,
}

impl From<wasmparser::Error> for ModuleError {
    fn from(error: wasmparser::Error) -> Self {
        let offset = error.offset();
        match error.missing_wasm_feature() {
            Some(missing) => {
                let names: Vec<_> = missing.iter_names().map(|(name, _)| feature_name(name)).collect();
                Self::Unsupported { feature: names.join(", "), offset }
            }
            None => Self::Invalid { message: error.message().to_owned(), offset },
        }
    }
}

/// Finds out whether a refused module is valid for a runtime that supports
/// more, and what it needs.
fn missing_feature(bytes: &[u8]) -> Option<String> {
    let valid = |features| Validator::new_with_features(features).validate_all(bytes).is_ok();
    let all = WasmFeatures::default().difference(WasmFeatures::COMPONENT_MODEL);
    if !valid(all) {
        return None;
    }
    // Hostile bytes can make one validation slow, so the file is not read once
    // for every feature. Each round leaves out one half of them.
    let mut newer: Vec<_> = all.difference(FEATURES).iter_names().collect();
    while newer.len() > 1 {
        let rest = newer.split_off(newer.len() / 2);
        if !valid(newer.iter().fold(FEATURES, |features, (_, flag)| features.union(*flag))) {
            newer = rest;
        }
    }
    let single = newer.first().filter(|(_, flag)| valid(FEATURES.union(*flag)));
    Some(single.map_or_else(|| "several newer features".to_owned(), |(name, _)| feature_name(name)))
}

fn feature_name(flag: &str) -> String {
    match flag {
        "SIMD" => "SIMD".to_owned(),
        "GC" => "garbage collection".to_owned(),
        "MEMORY64" => "64-bit memory".to_owned(),
        other => other.to_lowercase().replace('_', " "),
    }
}

/// The type of a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ValType {
    /// 32-bit integer
    I32,
    /// 64-bit integer
    I64,
    /// 32-bit float
    F32,
    /// 64-bit float
    F64,
    /// Reference to a function
    FuncRef,
    /// Reference to something outside the program
    ExternRef,
}

impl ValType {
    pub(crate) fn read(ty: wasmparser::ValType, offset: u64) -> Result<Self, ModuleError> {
        Ok(match ty {
            wasmparser::ValType::I32 => Self::I32,
            wasmparser::ValType::I64 => Self::I64,
            wasmparser::ValType::F32 => Self::F32,
            wasmparser::ValType::F64 => Self::F64,
            wasmparser::ValType::Ref(RefType::FUNCREF) => Self::FuncRef,
            wasmparser::ValType::Ref(RefType::EXTERNREF) => Self::ExternRef,
            other => return Err(ModuleError::Unsupported { feature: format!("the type {other}"), offset }),
        })
    }

    /// Whether values of this type are references.
    #[must_use]
    pub fn is_reference(self) -> bool {
        matches!(self, Self::FuncRef | Self::ExternRef)
    }
}

/// The type of a function.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FuncType {
    /// Parameter types
    pub params: Vec<ValType>,
    /// Result types
    pub results: Vec<ValType>,
}

/// The type of a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableType {
    /// Type of the entries
    pub element: ValType,
    /// Entries at the start
    pub initial: u32,
    /// Largest number of entries
    pub maximum: Option<u32>,
}

/// The type of a memory, in pages of 64 KiB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryType {
    /// Pages at the start
    pub initial: u32,
    /// Largest number of pages
    pub maximum: Option<u32>,
}

/// The type of a global.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlobalType {
    /// Type of the value
    pub value: ValType,
    /// Whether the value can change
    pub mutable: bool,
}

/// The type of an imported or exported item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternType {
    /// A function with an index into the types of the module
    Func(u32),
    /// A table
    Table(TableType),
    /// A memory
    Memory(MemoryType),
    /// A global
    Global(GlobalType),
}

/// Something that must be provided to run the module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    /// First part of the name
    pub module: String,
    /// Second part of the name
    pub name: String,
    /// What is needed
    pub ty: ExternType,
}

/// An exported item with its index inside the module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Export {
    /// Function index
    Func(u32),
    /// Table index
    Table(u32),
    /// Memory index
    Memory(u32),
    /// Global index
    Global(u32),
}

/// A function with a body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    /// Index into the types of the module
    pub ty: u32,
    /// Positions of its internal instructions
    pub code: Range<u32>,
    /// Offsets of its body in the module file
    pub body: Range<u32>,
    /// Parameters and locals, which use the first slots of the frame, as runs
    /// of the same type. A file of a few bytes can declare 50,000 locals.
    pub locals: Vec<(u32, ValType)>,
    /// Number of slots of a frame
    pub slots: u16,
}

impl Function {
    /// The types of parameters and locals, one for each slot.
    pub fn local_types(&self) -> impl Iterator<Item = ValType> {
        self.locals.iter().flat_map(|(count, ty)| std::iter::repeat_n(*ty, *count as usize))
    }
}

/// A constant expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Constant {
    Value(u64),
    Global(u32),
    Func(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SegmentMode {
    Passive,
    Active { target: u32, offset: Constant },
    Declared,
}

#[derive(Debug, Clone)]
pub(crate) struct ElementSegment {
    pub mode: SegmentMode,
    pub items: Vec<Constant>,
}

#[derive(Debug, Clone)]
pub(crate) struct DataSegment {
    pub mode: SegmentMode,
    pub bytes: Box<[u8]>,
}

/// A validated module, lowered to internal instructions.
#[derive(Debug, Clone, Default)]
pub struct Module {
    pub(crate) types: Vec<FuncType>,
    pub(crate) imports: Vec<Import>,
    pub(crate) imported_funcs: u32,
    /// Type index of every function, imported ones first
    pub(crate) func_types: Vec<u32>,
    pub(crate) functions: Vec<Function>,
    pub(crate) tables: Vec<(TableType, Constant)>,
    pub(crate) memory: Option<MemoryType>,
    pub(crate) globals: Vec<(GlobalType, Constant)>,
    pub(crate) exports: BTreeMap<String, Export>,
    pub(crate) start: Option<u32>,
    pub(crate) elements: Vec<ElementSegment>,
    pub(crate) data: Vec<DataSegment>,
    pub(crate) code: Vec<Instr>,
    pub(crate) offsets: Vec<u32>,
    pub(crate) pool: Vec<u64>,
    names: BTreeMap<u32, String>,
    code_section: u32,
    table_count: u32,
}

impl Module {
    /// Reads, validates and lowers a module in the binary format.
    ///
    /// # Errors
    ///
    /// Returns [`ModuleError`] if the module is invalid, uses an unsupported
    /// feature or exceeds a limit.
    pub fn new(bytes: &[u8]) -> Result<Self, ModuleError> {
        Self::parse(bytes).map_err(|error| match error {
            ModuleError::Invalid { message, offset } => match missing_feature(bytes) {
                Some(feature) => ModuleError::Unsupported { feature, offset },
                None => ModuleError::Invalid { message, offset },
            },
            other => other,
        })
    }

    fn parse(bytes: &[u8]) -> Result<Self, ModuleError> {
        if u32::try_from(bytes.len()).is_err() {
            return Err(ModuleError::TooLarge);
        }
        let mut module = Self::default();
        let mut validator = Validator::new_with_features(FEATURES);
        let mut allocations = wasmparser::FuncValidatorAllocations::default();
        let mut calls = Vec::new();
        let mut parser = Parser::new(0);
        parser.set_features(FEATURES);
        for payload in parser.parse_all(bytes) {
            let payload = payload?;
            if let ValidPayload::Func(function, body) = validator.payload(&payload)? {
                let mut checker = function.into_validator(allocations);
                let ty = module.func_types[checker.index() as usize];
                let context = Context {
                    types: &module.types,
                    func_types: &module.func_types,
                    imported_funcs: module.imported_funcs,
                };
                let output = lower::Output {
                    code: &mut module.code,
                    offsets: &mut module.offsets,
                    pool: &mut module.pool,
                    calls: &mut calls,
                };
                module.functions.push(lower::function(context, output, ty, &body, &mut checker)?);
                allocations = checker.into_allocations();
            }
            module.read(payload)?;
        }
        if u32::try_from(module.code.len()).is_err() {
            return Err(ModuleError::TooLarge);
        }
        for call in calls {
            let callee = module.code[call].imm as usize;
            module.code[call].imm = module.functions[callee].code.start;
        }
        Ok(module)
    }

    fn read(&mut self, payload: Payload<'_>) -> Result<(), ModuleError> {
        match payload {
            Payload::TypeSection(section) => {
                for group in section {
                    for ty in group?.into_types() {
                        self.types.push(func_type(&ty)?);
                    }
                }
            }
            Payload::ImportSection(section) => {
                for import in section.into_imports() {
                    self.import(&import?)?;
                }
            }
            Payload::FunctionSection(section) => {
                for ty in section {
                    self.func_types.push(ty?);
                }
            }
            Payload::TableSection(section) => {
                for table in section {
                    let table = table?;
                    let init = match table.init {
                        TableInit::RefNull => Constant::Value(0),
                        TableInit::Expr(expr) => constant(&expr)?,
                    };
                    self.tables.push((table_type(table.ty)?, init));
                    self.count_table()?;
                }
            }
            Payload::MemorySection(section) => {
                for memory in section {
                    self.memory = Some(memory_type(memory?)?);
                }
            }
            Payload::GlobalSection(section) => {
                for global in section {
                    let global = global?;
                    self.globals.push((global_type(global.ty)?, constant(&global.init_expr)?));
                }
            }
            Payload::ExportSection(section) => {
                for export in section {
                    let export = export?;
                    let item = match export.kind {
                        ExternalKind::Func => Export::Func(export.index),
                        ExternalKind::Table => Export::Table(export.index),
                        ExternalKind::Memory => Export::Memory(export.index),
                        ExternalKind::Global => Export::Global(export.index),
                        other => return Err(unsupported(format!("exports of kind {other:?}"))),
                    };
                    self.exports.insert(export.name.to_owned(), item);
                }
            }
            Payload::StartSection { func, .. } => self.start = Some(func),
            Payload::ElementSection(section) => {
                for element in section {
                    self.element(element?)?;
                }
            }
            Payload::DataSection(section) => {
                for data in section {
                    let data = data?;
                    let mode = match data.kind {
                        DataKind::Passive => SegmentMode::Passive,
                        DataKind::Active { memory_index, offset_expr } => {
                            SegmentMode::Active { target: memory_index, offset: constant(&offset_expr)? }
                        }
                    };
                    self.data.push(DataSegment { mode, bytes: data.data.into() });
                }
            }
            Payload::CodeSectionStart { unchecked_range, .. } => {
                self.code_section = position(unchecked_range.start)?;
            }
            Payload::CustomSection(section) => {
                if let KnownCustom::Name(names) = section.as_known() {
                    self.read_names(names);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn count_table(&mut self) -> Result<(), ModuleError> {
        self.table_count += 1;
        if self.table_count > MAX_TABLES {
            return Err(unsupported(format!("more than {MAX_TABLES} tables")));
        }
        Ok(())
    }

    fn import(&mut self, import: &wasmparser::Import<'_>) -> Result<(), ModuleError> {
        let ty = match import.ty {
            TypeRef::Func(ty) => {
                self.imported_funcs += 1;
                self.func_types.push(ty);
                ExternType::Func(ty)
            }
            TypeRef::Table(ty) => {
                self.count_table()?;
                ExternType::Table(table_type(ty)?)
            }
            TypeRef::Memory(ty) => ExternType::Memory(memory_type(ty)?),
            TypeRef::Global(ty) => ExternType::Global(global_type(ty)?),
            other => return Err(unsupported(format!("the import type {other:?}"))),
        };
        self.imports.push(Import { module: import.module.to_owned(), name: import.name.to_owned(), ty });
        Ok(())
    }

    fn element(&mut self, element: wasmparser::Element<'_>) -> Result<(), ModuleError> {
        let mode = match element.kind {
            ElementKind::Passive => SegmentMode::Passive,
            ElementKind::Declared => SegmentMode::Declared,
            ElementKind::Active { table_index, offset_expr } => {
                SegmentMode::Active { target: table_index.unwrap_or(0), offset: constant(&offset_expr)? }
            }
        };
        let mut items = Vec::new();
        match element.items {
            ElementItems::Functions(section) => {
                for index in section {
                    items.push(Constant::Func(index?));
                }
            }
            ElementItems::Expressions(_, section) => {
                for expr in section {
                    items.push(constant(&expr?)?);
                }
            }
        }
        self.elements.push(ElementSegment { mode, items });
        Ok(())
    }

    /// Names only help the reader, so a damaged name section is ignored from
    /// the first error on.
    fn read_names(&mut self, section: wasmparser::NameSectionReader<'_>) {
        for part in section {
            let Ok(part) = part else { return };
            if let Name::Function(names) = part {
                for name in names {
                    let Ok(name) = name else { return };
                    self.names.insert(name.index, name.name.to_owned());
                }
            }
        }
    }

    /// The function types.
    #[must_use]
    pub fn types(&self) -> &[FuncType] {
        &self.types
    }

    /// Everything that must be provided to run the module, in order.
    #[must_use]
    pub fn imports(&self) -> &[Import] {
        &self.imports
    }

    /// The exported items by name.
    pub fn exports(&self) -> impl Iterator<Item = (&str, Export)> {
        self.exports.iter().map(|(name, export)| (name.as_str(), *export))
    }

    /// The exported item with this name.
    #[must_use]
    pub fn export(&self, name: &str) -> Option<Export> {
        self.exports.get(name).copied()
    }

    /// Index of the function that runs before everything else.
    #[must_use]
    pub fn start(&self) -> Option<u32> {
        self.start
    }

    /// Number of imported functions; they come first in the function indexes.
    #[must_use]
    pub fn imported_funcs(&self) -> u32 {
        self.imported_funcs
    }

    /// The functions with a body.
    #[must_use]
    pub fn functions(&self) -> &[Function] {
        &self.functions
    }

    /// The internal instructions of all functions.
    #[must_use]
    pub fn code(&self) -> &[Instr] {
        &self.code
    }

    /// The 64-bit constants that do not fit in an instruction.
    #[must_use]
    pub fn pool(&self) -> &[u64] {
        &self.pool
    }

    /// The offset in the module file of the instruction that `pc` comes from.
    #[must_use]
    pub fn offset(&self, pc: u32) -> Option<u32> {
        self.offsets.get(pc as usize).copied()
    }

    /// The offset of the code section. DWARF counts addresses from here.
    #[must_use]
    pub fn code_section(&self) -> u32 {
        self.code_section
    }

    /// The position in [`Self::functions`] of the function that contains `pc`.
    #[must_use]
    pub fn function_at(&self, pc: u32) -> Option<usize> {
        let next = self.functions.partition_point(|function| function.code.start <= pc);
        let index = next.checked_sub(1)?;
        self.functions[index].code.contains(&pc).then_some(index)
    }

    /// The name of a function from the name section.
    #[must_use]
    pub fn function_name(&self, index: u32) -> Option<&str> {
        self.names.get(&index).map(String::as_str)
    }
}

fn unsupported(feature: String) -> ModuleError {
    ModuleError::Unsupported { feature, offset: 0 }
}

/// Every position in the file fits, because the file size was checked first.
pub(crate) fn position(offset: u64) -> Result<u32, ModuleError> {
    u32::try_from(offset).map_err(|_| ModuleError::TooLarge)
}

fn func_type(ty: &wasmparser::SubType) -> Result<FuncType, ModuleError> {
    let CompositeInnerType::Func(ty) = &ty.composite_type.inner else {
        return Err(unsupported("garbage collection".to_owned()));
    };
    let read = |types: &[wasmparser::ValType]| -> Result<Vec<ValType>, ModuleError> {
        types.iter().map(|ty| ValType::read(*ty, 0)).collect()
    };
    Ok(FuncType { params: read(ty.params())?, results: read(ty.results())? })
}

fn table_type(ty: wasmparser::TableType) -> Result<TableType, ModuleError> {
    Ok(TableType {
        element: ValType::read(ty.element_type.into(), 0)?,
        initial: position(ty.initial)?,
        maximum: ty.maximum.map(position).transpose()?,
    })
}

fn memory_type(ty: wasmparser::MemoryType) -> Result<MemoryType, ModuleError> {
    Ok(MemoryType { initial: position(ty.initial)?, maximum: ty.maximum.map(position).transpose()? })
}

fn global_type(ty: wasmparser::GlobalType) -> Result<GlobalType, ModuleError> {
    Ok(GlobalType { value: ValType::read(ty.content_type, 0)?, mutable: ty.mutable })
}

fn constant(expr: &ConstExpr<'_>) -> Result<Constant, ModuleError> {
    let mut reader = expr.get_operators_reader();
    let offset = reader.original_position();
    Ok(match reader.read()? {
        Operator::I32Const { value } => Constant::Value(u64::from(value as u32)),
        Operator::I64Const { value } => Constant::Value(value as u64),
        Operator::F32Const { value } => Constant::Value(u64::from(value.bits())),
        Operator::F64Const { value } => Constant::Value(value.bits()),
        Operator::RefNull { .. } => Constant::Value(0),
        Operator::RefFunc { function_index } => Constant::Func(function_index),
        Operator::GlobalGet { global_index } => Constant::Global(global_index),
        other => {
            return Err(ModuleError::Unsupported { feature: format!("{other:?} in a constant"), offset });
        }
    })
}
