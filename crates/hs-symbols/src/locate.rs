//! Finds where a variable is stored.

use std::ops::Range;

use gimli::{
    AttributeValue, EvaluationResult, Expression, Location, Operation, Value, ValueType, constants as dw,
};

use crate::index::{Die, Entry, Reader, Symbols};

/// The state of the program that variables are read from.
pub trait Machine {
    /// A parameter or local of the function
    fn local(&self, index: u32) -> Option<u64>;
    /// A global of the module
    fn global(&self, index: u32) -> Option<u64>;
    /// Bytes of the memory, or nothing if the range is not inside
    fn memory(&self, address: u32, length: u32) -> Option<&[u8]>;
    /// Whether the function writes a local on its way from the start of an
    /// address range to the current instruction, without leaving the range
    fn written(&self, local: u32, range: Range<u32>) -> Written;
    /// The same for bytes of the memory. They are counted from the address in
    /// the local `base`, which is the frame of the function. Taking the address
    /// of one of them counts as a write.
    fn stored(&self, base: u32, bytes: Range<i64>, range: Range<u32>) -> Written;
    /// Whether a local is a parameter
    fn is_parameter(&self, local: u32) -> bool;
}

/// See [`Machine::written`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Written {
    /// On no way
    Never,
    /// On some ways, or it is not known
    Perhaps,
    /// On every way
    Always,
}

/// Where a value is stored. Whoever writes there changes the variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Bytes in the memory
    Memory {
        /// First byte
        address: u32,
        /// Number of bytes
        length: u32,
    },
    /// A parameter or local of the function
    Local(u32),
    /// A global of the module
    Global(u32),
}

/// Why there is no value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Missing {
    /// The compiler did not keep it at this place.
    #[error("optimised out")]
    OptimisedOut,
    /// The program has not reached the declaration.
    #[error("not declared yet")]
    NotDeclared,
    /// The first instructions of the function have not stored it yet.
    #[error("the function has not stored it yet")]
    NotStored,
    /// The value is in the middle of a computation.
    #[error("on the operand stack")]
    OperandStack,
    /// The address is outside of the memory.
    #[error("outside of the memory")]
    OutsideMemory,
    /// The debug information uses something this program does not know.
    #[error("the debug information is not supported here")]
    Unsupported,
}

/// Why a value may not be the one of the variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Doubt {
    /// The compilers use the place of a variable again and do not always say
    /// so.
    #[error("its place may hold something else by now")]
    Reused,
    /// The debug information has one constant for the whole block. The
    /// compilers sometimes keep only the first value of a variable this way.
    #[error("the compiler kept only this constant")]
    Constant,
    /// The function may not have written it yet.
    #[error("it may have no value yet")]
    Unset,
}

#[derive(Debug, Clone)]
enum Content {
    Memory(u64),
    /// The bytes and the local or global that holds them
    Known(Vec<u8>, Option<Place>),
    Missing(Missing),
}

/// The storage of a variable. The compiler can split a variable into parts at
/// different places.
#[derive(Debug, Clone)]
pub(crate) struct Storage {
    /// Size of each part; the last one can be open
    parts: Vec<(Option<u64>, Content)>,
    pub owner: Owner,
    /// The code in which the variable has this place
    pub valid: Option<Range<u32>>,
    /// Whether this is one entry of a list of places
    pub listed: bool,
}

/// How long a place belongs to a variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// Always, or it is not known
    Program,
    /// Up to the end of the call. Before and after it the place belongs to
    /// something else.
    Call,
    /// As with [`Self::Call`], but the caller has written the value before the
    /// call.
    Caller,
}

impl Storage {
    pub fn memory(address: u64) -> Self {
        Self::new(Content::Memory(address))
    }

    pub fn known(bytes: Vec<u8>) -> Self {
        Self::new(Content::Known(bytes, None))
    }

    pub fn missing(reason: Missing) -> Self {
        Self::new(Content::Missing(reason))
    }

    fn new(content: Content) -> Self {
        Self { parts: vec![(None, content)], owner: Owner::Program, valid: None, listed: false }
    }

    pub fn is_missing(&self, reason: Missing) -> bool {
        matches!(self.parts[..], [(_, Content::Missing(found))] if found == reason)
    }

    /// The part at an offset and the offset in it.
    fn part(&self, offset: u64) -> Option<(&Content, u64, u64)> {
        let mut start = 0_u64;
        for (size, content) in &self.parts {
            let end = size.map_or(u64::MAX, |size| start.saturating_add(size));
            if offset < end {
                return Some((content, offset - start, end - offset));
            }
            start = end;
        }
        None
    }

    /// Reads bytes, also over several parts.
    pub fn read(&self, machine: &dyn Machine, offset: u64, length: usize) -> Result<Vec<u8>, Missing> {
        let mut bytes = Vec::new();
        while bytes.len() < length {
            let at = offset.checked_add(bytes.len() as u64).ok_or(Missing::OutsideMemory)?;
            let (content, inside, left) = self.part(at).ok_or(Missing::OptimisedOut)?;
            let count = left.min((length - bytes.len()) as u64);
            match content {
                Content::Memory(address) => {
                    let start = address.checked_add(inside).and_then(|start| u32::try_from(start).ok());
                    let part = start.and_then(|start| machine.memory(start, count as u32));
                    bytes.extend_from_slice(part.ok_or(Missing::OutsideMemory)?);
                }
                Content::Known(all, _) => {
                    let part = all.get(inside as usize..).and_then(|part| part.get(..count as usize));
                    bytes.extend_from_slice(part.ok_or(Missing::Unsupported)?);
                }
                Content::Missing(reason) => return Err(*reason),
            }
        }
        Ok(bytes)
    }

    /// Where the bytes are stored, if they are in one place.
    pub fn place(&self, offset: u64, length: u64) -> Option<Place> {
        let (content, inside, left) = self.part(offset)?;
        if left < length {
            return None;
        }
        match content {
            Content::Memory(address) => Some(Place::Memory {
                address: u32::try_from(address.checked_add(inside)?).ok()?,
                length: u32::try_from(length).ok()?,
            }),
            Content::Known(_, place) => *place,
            Content::Missing(_) => None,
        }
    }
}

/// Where and when a variable has its storage.
#[derive(Debug, Clone)]
pub(crate) struct Scope {
    /// The function in the module
    pub function: Entry,
    /// Addresses of the block or inlined function around the variable
    pub range: Range<u32>,
    /// Whether it is a parameter of the function in the module
    pub parameter: bool,
    pub address: u32,
    /// Whether the declaration is behind the current line
    pub declared_later: bool,
    /// Addresses in which the program gives the variable its value
    pub set_in: Range<u32>,
}

/// Most entries of a list of locations that are looked at.
const MOST_LOCATIONS: usize = 10_000;

/// Most steps of an expression. It can contain loops.
const MOST_STEPS: u32 = 10_000;

/// Most operations of an expression. Compilers use a few. Many variables can
/// share a long one.
const MOST_OPERATIONS: usize = 1_000;

impl Symbols {
    /// Where the variable of an entry is stored, and why that can be
    /// wrong.
    /// Without a scope the variable is outside of all functions.
    ///
    /// The compilers give a local that is not needed any more to another
    /// variable, and do not always end the first one in the debug information.
    /// So a local counts only as long as nothing else can have been written to
    /// it.
    pub(crate) fn storage(
        &self,
        entry: Entry,
        die: &Die,
        size: Option<u64>,
        scope: Option<&Scope>,
        machine: &dyn Machine,
    ) -> (Storage, Option<Doubt>) {
        let missing = |reason| (Storage::missing(reason), None);
        if let Some(value) = die.attr_value(dw::DW_AT_const_value) {
            let bytes = match value {
                AttributeValue::Block(bytes) => bytes.bytes().to_vec(),
                AttributeValue::Sdata(number) => i128::from(number).to_le_bytes().to_vec(),
                other => match other.udata_value() {
                    Some(number) => u128::from(number).to_le_bytes().to_vec(),
                    None => return missing(Missing::Unsupported),
                },
            };
            return (Storage::known(bytes), scope.map(|_| Doubt::Constant));
        }
        let Some(value) = die.attr_value(dw::DW_AT_location) else {
            return missing(Missing::OptimisedOut);
        };
        let mut valid = scope.map(|scope| scope.range.clone());
        let mut whole = true;
        let expression = match value {
            AttributeValue::Exprloc(expression) => Some(expression),
            value => {
                let unit = &self.units[entry.unit];
                let Ok(Some(mut list)) = self.dwarf.attr_locations(unit, value) else {
                    return missing(Missing::Unsupported);
                };
                let mut found = None;
                for _ in 0..MOST_LOCATIONS {
                    let Ok(Some(one)) = list.next() else { break };
                    let range = u32::try_from(one.range.begin).unwrap_or(u32::MAX)
                        ..u32::try_from(one.range.end).unwrap_or(u32::MAX);
                    if scope.is_some_and(|scope| range.contains(&scope.address)) {
                        (found, valid, whole) = (Some(one.data), Some(range), false);
                        break;
                    }
                }
                found
            }
        };
        let Some(expression) = expression else { return missing(Missing::OptimisedOut) };
        let mut operations = expression.clone().operations(self.units[entry.unit].encoding());
        if (0..=MOST_OPERATIONS).all(|_| matches!(operations.next(), Ok(Some(_)))) {
            return missing(Missing::Unsupported);
        }
        if self.is_unclear(entry.unit, &expression) {
            return missing(Missing::Unsupported);
        }
        // A list of locations is exact.
        if whole && scope.is_some_and(|scope| scope.declared_later) {
            return missing(Missing::NotDeclared);
        }
        let mut doubt = None;
        let mut operations = expression.clone().operations(self.units[entry.unit].encoding());
        let mut owner = Owner::Program;
        let mut of_caller = false;
        while let Ok(Some(operation)) = operations.next() {
            match operation {
                Operation::WasmLocal { index } => {
                    of_caller |= machine.is_parameter(index);
                    owner = Owner::Call;
                }
                Operation::FrameOffset { offset } => {
                    // A second operation after the first one reads a pointer.
                    let pointer = matches!(operations.clone().next(), Ok(Some(Operation::Deref { .. })));
                    let size = if pointer { Some(4) } else { size };
                    if let Some(scope) = scope.filter(|_| whole && size != Some(0))
                        && !self.is_set(offset, size.unwrap_or(1), scope, machine)
                    {
                        doubt = Some(Doubt::Unset);
                    }
                    owner = Owner::Call;
                }
                _ => {}
            }
            let (Operation::WasmLocal { index }, Some(range)) = (operation, &valid) else { continue };
            match machine.written(index, range.clone()) {
                Written::Never => {}
                // One place for the whole function means that the parameter is
                // never changed. So this was something else.
                Written::Always if whole && scope.is_some_and(|scope| scope.parameter) => {
                    return missing(Missing::OptimisedOut);
                }
                _ => doubt = Some(Doubt::Reused),
            }
        }
        let function = scope.map(|scope| scope.function);
        match self.evaluate(entry.unit, expression, function, machine) {
            Ok(storage) => {
                let in_memory = matches!(storage.parts[..], [(_, Content::Memory(_))]);
                let owner = if of_caller && in_memory { Owner::Caller } else { owner };
                (Storage { owner, valid, listed: !whole, ..storage }, doubt)
            }
            Err(reason) => missing(reason),
        }
    }

    /// Whether an expression may give the address of a variable or its value.
    /// Before version 4 of DWARF it looks the same. Only a place in the frame
    /// and a fixed address are certain.
    fn is_unclear(&self, unit: usize, expression: &Expression<Reader>) -> bool {
        let encoding = self.units[unit].encoding();
        let mut operations = expression.clone().operations(encoding);
        encoding.version < 4
            && !matches!(
                [operations.next(), operations.next()],
                [Ok(Some(Operation::FrameOffset { .. } | Operation::Address { .. })), Ok(None)]
            )
    }

    /// Whether the function has certainly written a variable on its frame.
    fn is_set(&self, offset: i64, size: u64, scope: &Scope, machine: &dyn Machine) -> bool {
        let end = i64::try_from(size.max(1)).ok().and_then(|size| offset.checked_add(size));
        match (self.frame_local(scope.function), end) {
            (Ok(base), Some(end)) => {
                machine.stored(base, offset..end, scope.set_in.clone()) == Written::Always
            }
            // There is no value in this case.
            _ => true,
        }
    }

    fn evaluate(
        &self,
        unit: usize,
        expression: Expression<Reader>,
        function: Option<Entry>,
        machine: &dyn Machine,
    ) -> Result<Storage, Missing> {
        let unsupported = |_| Missing::Unsupported;
        let encoding = self.units[unit].encoding();
        let direct = direct_parts(&expression, encoding, machine);
        let mut evaluation = expression.evaluation(encoding);
        evaluation.set_max_iterations(MOST_STEPS);
        let mut result = evaluation.evaluate().map_err(unsupported)?;
        // Each answer executes at least one more operation.
        loop {
            result = match result {
                EvaluationResult::Complete => break,
                EvaluationResult::RequiresWasmLocal { index } => {
                    let value = machine.local(index).ok_or(Missing::Unsupported)?;
                    evaluation.resume_with_wasm_value(Value::Generic(value))
                }
                EvaluationResult::RequiresWasmGlobal { index } => {
                    let value = machine.global(index).ok_or(Missing::Unsupported)?;
                    evaluation.resume_with_wasm_value(Value::Generic(value))
                }
                EvaluationResult::RequiresWasmStack { .. } => return Err(Missing::OperandStack),
                EvaluationResult::RequiresFrameBase => {
                    let base = self.frame_base(function.ok_or(Missing::Unsupported)?, machine)?;
                    evaluation.resume_with_frame_base(base)
                }
                EvaluationResult::RequiresMemory { address, size, base_type, .. } => {
                    let address = u32::try_from(address).map_err(|_| Missing::OutsideMemory)?;
                    let bytes = machine.memory(address, u32::from(size)).ok_or(Missing::OutsideMemory)?;
                    let mut wide = [0; 8];
                    wide.get_mut(..bytes.len()).ok_or(Missing::Unsupported)?.copy_from_slice(bytes);
                    let ty = self.value_type(unit, base_type)?;
                    let value = Value::from_u64(ty, u64::from_le_bytes(wide)).map_err(unsupported)?;
                    evaluation.resume_with_memory(value)
                }
                EvaluationResult::RequiresBaseType(base_type) => {
                    evaluation.resume_with_base_type(self.value_type(unit, base_type)?)
                }
                EvaluationResult::RequiresRelocatedAddress(address) => {
                    evaluation.resume_with_relocated_address(address)
                }
                EvaluationResult::RequiresIndexedAddress { index, .. } => {
                    let address = self.dwarf.address(&self.units[unit], index).map_err(unsupported)?;
                    evaluation.resume_with_indexed_address(address)
                }
                _ => return Err(Missing::Unsupported),
            }
            .map_err(unsupported)?;
        }
        let mut parts = Vec::new();
        for (index, piece) in evaluation.result().into_iter().enumerate() {
            let content = match piece.location {
                Location::Address { address } if piece.bit_offset.unwrap_or(0) == 0 => {
                    Content::Memory(address)
                }
                Location::Value { value } => match direct.get(index) {
                    Some(Some((bytes, place))) => Content::Known(bytes.clone(), *place),
                    _ => Content::Known(value_bytes(value), None),
                },
                Location::Bytes { value } => Content::Known(value.bytes().to_vec(), None),
                Location::Empty => Content::Missing(Missing::OptimisedOut),
                _ => Content::Missing(Missing::Unsupported),
            };
            let size = piece.size_in_bits;
            if size.is_some_and(|bits| !bits.is_multiple_of(8)) {
                return Err(Missing::Unsupported);
            }
            parts.push((size.map(|bits| bits / 8), content));
        }
        if parts.is_empty() {
            Err(Missing::OptimisedOut)
        } else {
            Ok(Storage { parts, owner: Owner::Program, valid: None, listed: false })
        }
    }

    /// The address that the variables of a function on the shadow stack are
    /// counted from.
    fn frame_base(&self, function: Entry, machine: &dyn Machine) -> Result<u64, Missing> {
        // The local gets its value in the first instructions of the function.
        // The compilers also name the global stack pointer when they have
        // removed that local. It has another value there.
        let index = self.frame_local(function)?;
        let whole = self.bounds(function).ok_or(Missing::Unsupported)?;
        if machine.written(index, whole) != Written::Always {
            return Err(Missing::NotStored);
        }
        machine.local(index).map(|address| u64::from(address as u32)).ok_or(Missing::Unsupported)
    }

    /// The local with the address of the frame of a function.
    fn frame_local(&self, function: Entry) -> Result<u32, Missing> {
        let die = self.die(function).ok_or(Missing::Unsupported)?;
        let Some(AttributeValue::Exprloc(expression)) = die.attr_value(dw::DW_AT_frame_base) else {
            return Err(Missing::Unsupported);
        };
        let encoding = self.units[function.unit].encoding();
        let mut operations = expression.operations(encoding);
        match [operations.next(), operations.next(), operations.next()] {
            [Ok(Some(Operation::WasmLocal { index })), Ok(Some(Operation::StackValue)), Ok(None)] => {
                Ok(index)
            }
            // Older versions have no word for a value.
            [Ok(Some(Operation::WasmLocal { index })), Ok(None), _] if encoding.version < 4 => Ok(index),
            _ => Err(Missing::Unsupported),
        }
    }

    fn value_type(&self, unit: usize, offset: gimli::UnitOffset<usize>) -> Result<ValueType, Missing> {
        if offset.0 == 0 {
            return Ok(ValueType::Generic);
        }
        let die = self.die(Entry { unit, offset }).ok_or(Missing::Unsupported)?;
        ValueType::from_entry(&die).ok().flatten().ok_or(Missing::Unsupported)
    }
}

/// Parts that are exactly a local, a global or a constant. DWARF computes with
/// values of the size of an address, which would cut 64-bit locals in half;
/// here the whole value is known.
type Direct = Option<(Vec<u8>, Option<Place>)>;

fn direct_parts(
    expression: &Expression<Reader>,
    encoding: gimli::Encoding,
    machine: &dyn Machine,
) -> Vec<Direct> {
    let mut parts = Vec::new();
    let mut now: Vec<Operation<Reader>> = Vec::new();
    let mut operations = expression.clone().operations(encoding);
    let finish = |now: &[Operation<Reader>]| -> Direct {
        let [value, Operation::StackValue] = now else { return None };
        let (value, place) = match value {
            Operation::WasmLocal { index } => (machine.local(*index)?, Some(Place::Local(*index))),
            Operation::WasmGlobal { index } => (machine.global(*index)?, Some(Place::Global(*index))),
            Operation::UnsignedConstant { value } => (*value, None),
            Operation::SignedConstant { value } => (*value as u64, None),
            _ => return None,
        };
        Some((value.to_le_bytes().to_vec(), place))
    };
    while let Ok(Some(operation)) = operations.next() {
        if let Operation::Piece { .. } = operation {
            parts.push(finish(&now));
            now.clear();
        } else {
            now.push(operation);
        }
    }
    if !now.is_empty() {
        parts.push(finish(&now));
    }
    parts
}

fn value_bytes(value: Value) -> Vec<u8> {
    match value {
        // Computed with the size of an address
        Value::Generic(value) => (value as u32).to_le_bytes().to_vec(),
        Value::I8(value) => value.to_le_bytes().to_vec(),
        Value::U8(value) => value.to_le_bytes().to_vec(),
        Value::I16(value) => value.to_le_bytes().to_vec(),
        Value::U16(value) => value.to_le_bytes().to_vec(),
        Value::I32(value) => value.to_le_bytes().to_vec(),
        Value::U32(value) => value.to_le_bytes().to_vec(),
        Value::I64(value) => value.to_le_bytes().to_vec(),
        Value::U64(value) => value.to_le_bytes().to_vec(),
        Value::F32(value) => value.to_le_bytes().to_vec(),
        Value::F64(value) => value.to_le_bytes().to_vec(),
    }
}
