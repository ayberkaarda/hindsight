//! Reads values by their types.

use std::fmt;

use gimli::{AttributeValue, constants as dw};

use crate::index::Entry;
use crate::locate::{Machine, Missing, Storage};
use crate::question::Question;

/// A value of the program.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A signed number
    Signed(i128),
    /// An unsigned number
    Unsigned(u128),
    /// A number with a fraction
    Float(f64),
    /// A single-precision number. It is written with fewer digits.
    Single(f32),
    /// `true` or `false`
    Bool(bool),
    /// A character of Rust
    Char(char),
    /// A `char` of C and whether it has a sign
    Letter(u8, bool),
    /// Text
    Text {
        /// The characters that were read
        text: String,
        /// Number of bytes of the whole text
        length: u64,
    },
    /// An array, a slice or a `Vec`
    List {
        /// The first items
        items: Vec<Value>,
        /// Number of all items
        length: u64,
    },
    /// Fields with their names
    Struct(Vec<(String, Value)>),
    /// The active variant of an enum and its fields
    Variant(String, Box<Value>),
    /// A named number. The name is missing if no name belongs to the number.
    Named(Option<String>, i128),
    /// An address and what is there
    Pointer(u64, Option<Box<Value>>),
    /// There is no value.
    Missing(Missing),
    /// Not read, because the value is too large to show
    Cut,
}

/// How much of a value is read.
#[derive(Debug)]
pub(crate) struct Budget {
    values: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Self { values: 2_000 }
    }
}

impl Budget {
    /// Takes the budget of one value out of the one for all values.
    pub fn part(&mut self) -> Self {
        let values = self.values.min(Self::default().values);
        self.values -= values;
        Self { values }
    }

    /// Gives back what was not used.
    pub fn put_back(&mut self, rest: &Self) {
        self.values += rest.values;
    }

    /// For all variables of a function
    pub fn all() -> Self {
        Self { values: 200_000 }
    }
}

const MOST_ITEMS: u64 = 100;
const MOST_TEXT: u64 = 1_000;
/// Nested values, also through pointers
const MOST_DEPTH: u32 = 6;

/// A field of a structure.
#[derive(Debug, Clone)]
pub(crate) struct Field {
    pub name: String,
    pub ty: Entry,
    /// Nothing if the position is computed at run time
    pub offset: Option<u64>,
    /// First bit and number of bits
    pub bits: Option<(u64, u64)>,
}

impl Question<'_> {
    /// The entry behind typedefs and qualifiers.
    pub(crate) fn plain(&self, ty: Entry) -> Entry {
        let mut ty = ty;
        for _ in 0..32 {
            let transparent = self.die(ty).is_some_and(|die| {
                matches!(
                    die.tag(),
                    dw::DW_TAG_typedef
                        | dw::DW_TAG_const_type
                        | dw::DW_TAG_volatile_type
                        | dw::DW_TAG_restrict_type
                        | dw::DW_TAG_atomic_type
                )
            });
            match self.type_of(ty).filter(|_| transparent) {
                Some(next) => ty = next,
                None => break,
            }
        }
        ty
    }

    fn number(&self, entry: Entry, name: dw::DwAt) -> Option<u64> {
        self.die(entry)?.attr_value(name)?.udata_value()
    }

    fn tag(&self, entry: Entry) -> Option<dw::DwTag> {
        self.die(entry).map(|die| die.tag())
    }

    /// The size of a type in bytes.
    pub(crate) fn size(&self, ty: Entry) -> Option<u64> {
        let mut factor = 1_u64;
        let mut ty = self.plain(ty);
        for _ in 0..32 {
            if let Some(size) = self.number(ty, dw::DW_AT_byte_size) {
                return factor.checked_mul(size);
            }
            match self.tag(ty)? {
                dw::DW_TAG_array_type => {
                    for length in self.lengths(ty)? {
                        factor = factor.checked_mul(length?)?;
                    }
                    ty = self.plain(self.type_of(ty)?);
                }
                dw::DW_TAG_pointer_type
                | dw::DW_TAG_reference_type
                | dw::DW_TAG_rvalue_reference_type
                | dw::DW_TAG_subroutine_type => return factor.checked_mul(4),
                _ => return None,
            }
        }
        None
    }

    /// Lengths of the dimensions of an array. Nothing if they cannot be read.
    fn lengths(&self, array: Entry) -> Option<Vec<Option<u64>>> {
        let children = self.children(array)?;
        let ranges = children.iter().filter(|(_, tag)| *tag == dw::DW_TAG_subrange_type);
        let lengths = ranges.map(|(range, _)| {
            self.number(*range, dw::DW_AT_count)
                .or_else(|| self.number(*range, dw::DW_AT_upper_bound)?.checked_add(1))
        });
        Some(lengths.collect())
    }

    /// The type of the items of an array and the lengths of its dimensions.
    pub(crate) fn dimensions(&self, array: Entry) -> Option<(Entry, Vec<u64>)> {
        if self.tag(array)? != dw::DW_TAG_array_type {
            return None;
        }
        Some((self.type_of(array)?, self.lengths(array)?.into_iter().collect::<Option<_>>()?))
    }

    /// The name of a type as in the source.
    pub(crate) fn type_name(&self, ty: Entry) -> String {
        self.type_name_below(ty, 0)
    }

    fn type_name_below(&self, ty: Entry, depth: u32) -> String {
        if depth > MOST_DEPTH {
            return "…".to_owned();
        }
        let mut stars = String::new();
        let mut ty = ty;
        for _ in 0..32 {
            let tag = self.tag(ty);
            if let Some(name) = self.name(ty) {
                let rust = self.is_rust(ty);
                let word = match tag {
                    _ if rust => "",
                    Some(dw::DW_TAG_structure_type) => "struct ",
                    Some(dw::DW_TAG_union_type) => "union ",
                    Some(dw::DW_TAG_enumeration_type) => "enum ",
                    _ => "",
                };
                // The allocator that every program uses says nothing.
                let name = if rust { name.replace(", alloc::alloc::Global", "") } else { name };
                let space = if stars.is_empty() || stars.starts_with('[') { "" } else { " " };
                return format!("{word}{name}{space}{stars}");
            }
            match tag {
                Some(dw::DW_TAG_pointer_type) => stars.insert(0, '*'),
                Some(dw::DW_TAG_const_type | dw::DW_TAG_volatile_type | dw::DW_TAG_restrict_type) => {}
                Some(dw::DW_TAG_array_type) if self.is_rust(ty) => {
                    let Some(item) = self.type_of(ty) else { break };
                    let lengths = self.lengths(ty).unwrap_or_default().into_iter().rev();
                    return lengths.fold(self.type_name_below(item, depth + 1), |name, length| {
                        format!("[{name}; {}]{stars}", length.unwrap_or_default())
                    });
                }
                Some(dw::DW_TAG_array_type) => {
                    let lengths = self.lengths(ty).unwrap_or_default().into_iter();
                    let lengths: String = lengths
                        .map(|length| length.map_or("[]".to_owned(), |length| format!("[{length}]")))
                        .collect();
                    stars.push_str(&lengths);
                }
                Some(dw::DW_TAG_subroutine_type) => return format!("function {stars}"),
                Some(dw::DW_TAG_structure_type) => return format!("struct {stars}").trim_end().to_owned(),
                Some(dw::DW_TAG_union_type) => return format!("union {stars}").trim_end().to_owned(),
                Some(dw::DW_TAG_enumeration_type) => return format!("enum {stars}").trim_end().to_owned(),
                _ => break,
            }
            match self.type_of(ty) {
                Some(next) => ty = next,
                None => break,
            }
        }
        format!("void {stars}").trim_end().to_owned()
    }

    /// The fields of a structure or union. Nothing if they cannot be read.
    pub(crate) fn fields(&self, ty: Entry) -> Option<Vec<Field>> {
        let children = self.children(ty)?;
        let members = children.iter().filter(|(_, tag)| *tag == dw::DW_TAG_member);
        Some(members.filter_map(|(member, _)| self.field(*member)).collect())
    }

    fn field(&self, member: Entry) -> Option<Field> {
        let die = self.die(member)?;
        let number = |name| die.attr_value(name).and_then(|value| value.udata_value());
        let start = die.attr_value(dw::DW_AT_data_member_location);
        let mut offset = match start {
            None => Some(0),
            Some(value) => value.udata_value(),
        };
        let bits = number(dw::DW_AT_bit_size).map(|size| {
            let first = match die.attr_value(dw::DW_AT_bit_offset) {
                None => Some(number(dw::DW_AT_data_bit_offset).unwrap_or(0)),
                Some(value) => (|| {
                    // Before version 4: the distance from the highest bit of a
                    // number of this size
                    let bytes = number(dw::DW_AT_byte_size).or_else(|| self.size(self.type_of(member)?))?;
                    let highest = offset?.checked_add(bytes)?.checked_mul(8)?;
                    let distance = value.sdata_value()?.checked_add(i64::try_from(size).ok()?)?;
                    highest.checked_add_signed(distance.checked_neg()?)
                })(),
            };
            offset = first.map(|first| first / 8);
            (first.unwrap_or(0) % 8, size)
        });
        Some(Field { name: self.name(member).unwrap_or_default(), ty: self.type_of(member)?, offset, bits })
    }

    /// Reads a value. `offset` counts from the start of the storage.
    pub(crate) fn value(
        &self,
        ty: Entry,
        storage: &Storage,
        offset: u64,
        machine: &dyn Machine,
        budget: &mut Budget,
    ) -> Value {
        self.read(ty, storage, offset, machine, budget, 0).unwrap_or_else(Value::Missing)
    }

    fn read(
        &self,
        ty: Entry,
        storage: &Storage,
        offset: u64,
        machine: &dyn Machine,
        budget: &mut Budget,
        depth: u32,
    ) -> Result<Value, Missing> {
        if budget.values == 0 || depth > MOST_DEPTH {
            return Ok(Value::Cut);
        }
        budget.values -= 1;
        let ty = self.plain(ty);
        let tag = self.tag(ty).ok_or(Missing::Unsupported)?;
        match tag {
            dw::DW_TAG_base_type => {
                let size = self.size(ty).filter(|size| *size <= 16).ok_or(Missing::Unsupported)?;
                let bytes = storage.read(machine, offset, size as usize)?;
                self.base(ty, &bytes)
            }
            dw::DW_TAG_enumeration_type => {
                let size = self.size(ty).filter(|size| *size <= 16).ok_or(Missing::Unsupported)?;
                let bytes = storage.read(machine, offset, size as usize)?;
                self.enumerator(ty, &bytes)
            }
            dw::DW_TAG_pointer_type | dw::DW_TAG_reference_type | dw::DW_TAG_rvalue_reference_type => {
                let bytes = storage.read(machine, offset, 4)?;
                let address = u64::from(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]));
                let target = self.type_of(ty).filter(|_| address != 0);
                let target = target.filter(|target| {
                    self.tag(self.plain(*target)).is_some_and(|tag| tag != dw::DW_TAG_subroutine_type)
                });
                let value = target.map(|target| {
                    if self.is_char(target) {
                        return text_until_zero(machine, address).unwrap_or_else(Value::Missing);
                    }
                    let there = Storage::memory(address);
                    self.read(target, &there, 0, machine, budget, depth + 1).unwrap_or_else(Value::Missing)
                });
                Ok(Value::Pointer(address, value.map(Box::new)))
            }
            dw::DW_TAG_array_type => {
                let item = self.type_of(ty).ok_or(Missing::Unsupported)?;
                let lengths = self.lengths(ty).and_then(|all| all.into_iter().collect::<Option<Vec<u64>>>());
                let lengths = lengths.ok_or(Missing::Unsupported)?;
                self.array(item, &lengths, storage, offset, machine, budget, depth)
            }
            dw::DW_TAG_structure_type | dw::DW_TAG_union_type | dw::DW_TAG_class_type => {
                if let Some(value) = self.summary(ty, storage, offset, machine, budget, depth) {
                    return value;
                }
                self.structure(ty, storage, offset, machine, budget, depth)
            }
            _ => Err(Missing::Unsupported),
        }
    }

    fn base(&self, ty: Entry, bytes: &[u8]) -> Result<Value, Missing> {
        let encoding = match self.die(ty).and_then(|die| die.attr_value(dw::DW_AT_encoding)) {
            Some(AttributeValue::Encoding(encoding)) => encoding,
            _ => return Err(Missing::Unsupported),
        };
        let unsigned = unsigned(bytes);
        Ok(match encoding {
            _ if bytes.is_empty() => Value::Struct(Vec::new()),
            dw::DW_ATE_boolean => Value::Bool(unsigned != 0),
            dw::DW_ATE_float => match *bytes {
                [a, b, c, d] => Value::Single(f32::from_le_bytes([a, b, c, d])),
                [a, b, c, d, e, f, g, h] => Value::Float(f64::from_le_bytes([a, b, c, d, e, f, g, h])),
                _ => return Err(Missing::Unsupported),
            },
            dw::DW_ATE_UTF if bytes.len() == 4 => {
                char::from_u32(unsigned as u32).map_or(Value::Unsigned(unsigned), Value::Char)
            }
            dw::DW_ATE_signed_char | dw::DW_ATE_unsigned_char if self.is_char(ty) => {
                Value::Letter(bytes[0], encoding == dw::DW_ATE_signed_char)
            }
            dw::DW_ATE_signed | dw::DW_ATE_signed_char => Value::Signed(signed(bytes)),
            dw::DW_ATE_unsigned | dw::DW_ATE_unsigned_char | dw::DW_ATE_UTF => Value::Unsigned(unsigned),
            _ => return Err(Missing::Unsupported),
        })
    }

    /// Whether it is the `char` of C, which is used for text. `signed char`
    /// and `unsigned char` are used for numbers.
    fn is_char(&self, ty: Entry) -> bool {
        let ty = self.plain(ty);
        self.tag(ty) == Some(dw::DW_TAG_base_type)
            && self.size(ty) == Some(1)
            && self.name(ty).as_deref() == Some("char")
    }

    /// Whether the numbers of a type have a sign. An enumeration names the type
    /// behind it, or shows it with a negative number. Nothing if it is not known.
    fn is_signed(&self, ty: Entry) -> Option<bool> {
        let ty = self.plain(ty);
        let number = match self.type_of(ty) {
            Some(number) if self.tag(ty) == Some(dw::DW_TAG_enumeration_type) => self.plain(number),
            _ => ty,
        };
        Some(match self.die(number).and_then(|die| die.attr_value(dw::DW_AT_encoding)) {
            Some(AttributeValue::Encoding(encoding)) => {
                matches!(encoding, dw::DW_ATE_signed | dw::DW_ATE_signed_char)
            }
            _ => self.children(ty)?.iter().any(|(child, _)| {
                let value = self.die(*child).and_then(|die| die.attr_value(dw::DW_AT_const_value));
                value.and_then(|value| constant(&value, false)).is_some_and(|number| number < 0)
            }),
        })
    }

    fn enumerator(&self, ty: Entry, bytes: &[u8]) -> Result<Value, Missing> {
        let has_sign = self.is_signed(ty).ok_or(Missing::Unsupported)?;
        let found = if has_sign { signed(bytes) } else { unsigned(bytes) as i128 };
        for (child, tag) in self.children(ty).ok_or(Missing::Unsupported)?.iter() {
            if *tag != dw::DW_TAG_enumerator {
                continue;
            }
            let value = self.die(*child).and_then(|die| die.attr_value(dw::DW_AT_const_value));
            if value.and_then(|value| constant(&value, has_sign)) == Some(found) {
                return Ok(Value::Named(self.name(*child), found));
            }
        }
        Ok(Value::Named(None, found))
    }

    #[allow(clippy::too_many_arguments, reason = "all are parts of one position in a value")]
    pub(crate) fn array(
        &self,
        item: Entry,
        lengths: &[u64],
        storage: &Storage,
        offset: u64,
        machine: &dyn Machine,
        budget: &mut Budget,
        depth: u32,
    ) -> Result<Value, Missing> {
        let Some((length, inner)) = lengths.split_first() else {
            return self.read(item, storage, offset, machine, budget, depth);
        };
        if depth > MOST_DEPTH {
            return Ok(Value::Cut);
        }
        let size = self.size(item).ok_or(Missing::Unsupported)?;
        let step = inner.iter().try_fold(size, |size, length| size.checked_mul(*length));
        let step = step.ok_or(Missing::Unsupported)?;
        if inner.is_empty() && self.is_char(item) {
            let count = (*length).min(MOST_TEXT);
            let bytes = storage.read(machine, offset, count as usize)?;
            let end = bytes.iter().position(|byte| *byte == 0);
            let text = String::from_utf8_lossy(&bytes[..end.unwrap_or(bytes.len())]).into_owned();
            return Ok(Value::Text { text, length: end.map_or(*length, |end| end as u64) });
        }
        let mut items = Vec::new();
        for index in 0..(*length).min(MOST_ITEMS) {
            if budget.values == 0 {
                break;
            }
            let start = index.checked_mul(step).and_then(|start| start.checked_add(offset));
            let start = start.ok_or(Missing::OutsideMemory)?;
            let value = self.array(item, inner, storage, start, machine, budget, depth + 1);
            items.push(value.unwrap_or_else(Value::Missing));
        }
        match lost(items.iter()) {
            Some(reason) if *length == items.len() as u64 => Err(reason),
            _ => Ok(Value::List { items, length: *length }),
        }
    }

    fn structure(
        &self,
        ty: Entry,
        storage: &Storage,
        offset: u64,
        machine: &dyn Machine,
        budget: &mut Budget,
        depth: u32,
    ) -> Result<Value, Missing> {
        // Damaged information can say that a variant contains itself.
        if depth > MOST_DEPTH {
            return Ok(Value::Cut);
        }
        if let Some((name, ty, inside)) = self.variant(ty, storage, offset, machine)? {
            let value = self.structure(ty, storage, inside, machine, budget, depth + 1)?;
            return Ok(Value::Variant(name, Box::new(value)));
        }
        let mut fields = Vec::new();
        for field in self.fields(ty).ok_or(Missing::Unsupported)? {
            if budget.values == 0 {
                fields.push(("…".to_owned(), Value::Cut));
                break;
            }
            let start = field.offset.and_then(|start| offset.checked_add(start)).ok_or(Missing::Unsupported);
            let value = start.and_then(|start| match field.bits {
                Some(bits) => self.bits(field.ty, bits, storage, start, machine),
                None => self.read(field.ty, storage, start, machine, budget, depth + 1),
            });
            fields.push((field.name, value.unwrap_or_else(Value::Missing)));
        }
        match lost(fields.iter().map(|(_, value)| value)) {
            Some(reason) => Err(reason),
            None => Ok(Value::Struct(fields)),
        }
    }

    pub(crate) fn bits(
        &self,
        ty: Entry,
        (first, count): (u64, u64),
        storage: &Storage,
        offset: u64,
        machine: &dyn Machine,
    ) -> Result<Value, Missing> {
        if count == 0 || count > 64 {
            return Err(Missing::Unsupported);
        }
        let bytes = storage.read(machine, offset, (first + count).div_ceil(8) as usize)?;
        let value = (unsigned(&bytes) >> first) & ((1 << count) - 1);
        let ty = self.plain(ty);
        let size = self.size(ty).filter(|size| (1..=16).contains(size)).ok_or(Missing::Unsupported)?;
        let negative = value >> (count - 1) == 1;
        let wide = if negative && self.is_signed(ty).ok_or(Missing::Unsupported)? {
            value | (u128::MAX << count)
        } else {
            value
        };
        let bytes = &wide.to_le_bytes()[..size as usize];
        if self.tag(ty) == Some(dw::DW_TAG_enumeration_type) {
            return self.enumerator(ty, bytes);
        }
        self.base(ty, bytes)
    }

    /// The active variant of an enum of Rust: its name, its type and where it
    /// begins. Nothing if the type is no such enum.
    pub(crate) fn variant(
        &self,
        ty: Entry,
        storage: &Storage,
        offset: u64,
        machine: &dyn Machine,
    ) -> Result<Option<(String, Entry, u64)>, Missing> {
        let parts = self.children(ty).ok_or(Missing::Unsupported)?;
        let Some((part, _)) = parts.iter().find(|(_, tag)| *tag == dw::DW_TAG_variant_part) else {
            return Ok(None);
        };
        let die = self.die(*part).ok_or(Missing::Unsupported)?;
        // An enum with one possible variant stores nothing about it.
        let active = match die.attr_value(dw::DW_AT_discr) {
            None => None,
            Some(value) => {
                let member = self.reference(part.unit, value).ok_or(Missing::Unsupported)?;
                let field = self.field(member).ok_or(Missing::Unsupported)?;
                let size = self.size(field.ty).filter(|size| *size <= 16).ok_or(Missing::Unsupported)?;
                let start = field.offset.and_then(|start| start.checked_add(offset));
                let bytes = storage.read(machine, start.ok_or(Missing::Unsupported)?, size as usize)?;
                let has_sign = self.is_signed(field.ty).ok_or(Missing::Unsupported)?;
                Some((if has_sign { signed(&bytes) } else { unsigned(&bytes) as i128 }, has_sign))
            }
        };
        let mut others = Vec::new();
        let mut found = None;
        let children = self.children(*part).ok_or(Missing::Unsupported)?;
        for variant in children.iter().filter(|(_, tag)| *tag == dw::DW_TAG_variant).map(|(child, _)| *child)
        {
            let value = self.die(variant).and_then(|die| die.attr_value(dw::DW_AT_discr_value));
            match (active, value) {
                (Some((active, has_sign)), Some(value)) if constant(&value, has_sign) == Some(active) => {
                    found = Some(variant);
                    break;
                }
                // The variant without a number stands for all other numbers.
                (_, None) => others.push(variant),
                _ => {}
            }
        }
        // The compiler also lists variants that can never exist, without a
        // number. More than one possible variant would be a guess.
        if others.len() > 1 {
            others.retain(|variant| !self.is_impossible(*variant, 0));
        }
        let only = if let [only] = others[..] { Some(only) } else { None };
        let variant = found.or(only).ok_or(Missing::Unsupported)?;
        let field = self.fields(variant).and_then(|fields| fields.into_iter().next());
        let field = field.ok_or(Missing::Unsupported)?;
        let start = field.offset.and_then(|start| start.checked_add(offset)).ok_or(Missing::Unsupported)?;
        Ok(Some((field.name, field.ty, start)))
    }

    /// Whether a type or a variant of Rust certainly has no values: `!`, an enum
    /// without possible variants, or a structure with a field of such a type.
    fn is_impossible(&self, ty: Entry, depth: u32) -> bool {
        if depth > MOST_DEPTH {
            return false;
        }
        let ty = self.plain(ty);
        match self.tag(ty) {
            Some(dw::DW_TAG_base_type) => self.name(ty).as_deref() == Some("!"),
            Some(dw::DW_TAG_structure_type | dw::DW_TAG_variant) => {
                let Some(children) = self.children(ty) else { return false };
                children.iter().any(|(child, tag)| match *tag {
                    dw::DW_TAG_member => {
                        self.type_of(*child).is_some_and(|ty| self.is_impossible(ty, depth + 1))
                    }
                    dw::DW_TAG_variant_part => self.children(*child).is_some_and(|variants| {
                        let mut variants = variants.iter().filter(|(_, tag)| *tag == dw::DW_TAG_variant);
                        variants.all(|(variant, _)| self.is_impossible(*variant, depth + 1))
                    }),
                    _ => false,
                })
            }
            _ => false,
        }
    }

    /// Text, slices and `Vec` of Rust.
    fn summary(
        &self,
        ty: Entry,
        storage: &Storage,
        offset: u64,
        machine: &dyn Machine,
        budget: &mut Budget,
        depth: u32,
    ) -> Option<Result<Value, Missing>> {
        if !self.is_rust(ty) {
            return None;
        }
        let name = self.name(ty)?;
        let list = self.sequence(ty, &name, storage, offset, machine)?;
        Some(list.and_then(|(item, address, length)| {
            let there = Storage::memory(address);
            if name == "String" || slice(&name) == Some("str") {
                let count = length.min(MOST_TEXT);
                let bytes = there.read(machine, 0, count as usize)?;
                return Ok(Value::Text { text: String::from_utf8_lossy(&bytes).into_owned(), length });
            }
            self.array(item, &[length], &there, 0, machine, budget, depth)
        }))
    }

    /// Type, address and number of the items of a type of Rust that stands for
    /// a sequence. Nothing if it is something else.
    pub(crate) fn sequence(
        &self,
        ty: Entry,
        name: &str,
        storage: &Storage,
        offset: u64,
        machine: &dyn Machine,
    ) -> Option<Result<(Entry, u64, u64), Missing>> {
        let Some(fields) = self.fields(ty) else { return Some(Err(Missing::Unsupported)) };
        let at = |name: &str| fields.iter().find(|field| field.name == name);
        let number = |field: &Field, base: u64| -> Result<u64, Missing> {
            let start = field.offset.and_then(|start| start.checked_add(base)).ok_or(Missing::Unsupported)?;
            let bytes = storage.read(machine, start, 4)?;
            Ok(unsigned(&bytes) as u64)
        };
        // Other pointers with a length, like `Rc<[T]>`, point to a structure
        // whose last field has the items.
        if slice(name).is_some()
            && let ([_, _], Some(data), Some(length)) = (&fields[..], at("data_ptr"), at("length"))
        {
            let item = self.type_of(self.plain(data.ty))?;
            return Some(number(data, offset).and_then(|data| Ok((item, data, number(length, offset)?))));
        }
        if name == "String"
            && let [vec] = &fields[..]
            && vec.name == "vec"
        {
            let (inner, start) = (self.plain(vec.ty), offset.checked_add(vec.offset?)?);
            let name = self.name(inner).filter(|name| name.starts_with("Vec<u8"))?;
            return self.sequence(inner, &name, storage, start, machine);
        }
        if name.starts_with("Vec<")
            && let (Some(buffer), Some(length)) = (at("buf"), at("len"))
        {
            let children = self.children(ty)?;
            let mut parameters =
                children.iter().filter(|(_, tag)| *tag == dw::DW_TAG_template_type_parameter);
            let item = self.type_of(parameters.next()?.0)?;
            // The pointer is inside of several structures, whose names change
            // with the versions of the standard library.
            let (mut inner, mut start) = (self.plain(buffer.ty), offset.checked_add(buffer.offset?)?);
            for _ in 0..12 {
                if self.tag(inner)? == dw::DW_TAG_pointer_type {
                    let read = |start| Ok(unsigned(&storage.read(machine, start, 4)?) as u64);
                    return Some(read(start).and_then(|data| Ok((item, data, number(length, offset)?))));
                }
                let fields = self.fields(inner)?;
                let named = |name: &str| fields.iter().find(|field| field.name == name);
                let next = named("ptr").or_else(|| named("inner")).or_else(|| named("pointer"));
                let next = next.or_else(|| fields.first().filter(|_| fields.len() == 1))?;
                start = start.checked_add(next.offset?)?;
                inner = self.plain(next.ty);
            }
        }
        None
    }
}

/// What a pointer of Rust with a length points to, if it is a slice or text.
fn slice(name: &str) -> Option<&str> {
    let target = match name.strip_prefix("alloc::boxed::Box<") {
        Some(rest) => rest.split_once(", ").map_or(rest, |(target, _)| target).trim_end_matches('>'),
        None => ["&mut ", "&", "*const ", "*mut "].iter().find_map(|kind| name.strip_prefix(kind))?,
    };
    (target == "str" || target.starts_with('[')).then_some(target)
}

/// The reason if all parts are missing for the same one.
fn lost<'v>(mut parts: impl Iterator<Item = &'v Value>) -> Option<Missing> {
    let Some(Value::Missing(reason)) = parts.next() else { return None };
    parts.all(|part| *part == Value::Missing(*reason)).then_some(*reason)
}

/// A number in the debug information. Some compilers write a negative one with
/// as few bytes as possible and leave the sign to the type.
fn constant(value: &AttributeValue<crate::index::Reader>, has_sign: bool) -> Option<i128> {
    Some(match value {
        AttributeValue::Sdata(number) => i128::from(*number),
        AttributeValue::Data1(number) if has_sign => i128::from(*number as i8),
        AttributeValue::Data2(number) if has_sign => i128::from(*number as i16),
        AttributeValue::Data4(number) if has_sign => i128::from(*number as i32),
        AttributeValue::Data8(number) if has_sign => i128::from(*number as i64),
        AttributeValue::Block(bytes) if has_sign => signed(bytes.bytes()),
        AttributeValue::Block(bytes) => unsigned(bytes.bytes()) as i128,
        value => i128::from(value.udata_value()?),
    })
}

fn unsigned(bytes: &[u8]) -> u128 {
    let mut wide = [0; 16];
    let count = bytes.len().min(16);
    wide[..count].copy_from_slice(&bytes[..count]);
    u128::from_le_bytes(wide)
}

fn signed(bytes: &[u8]) -> i128 {
    let unused = 128 - 8 * bytes.len().clamp(1, 16) as u32;
    ((unsigned(bytes) << unused) as i128) >> unused
}

fn text_until_zero(machine: &dyn Machine, address: u64) -> Result<Value, Missing> {
    let start = u32::try_from(address).map_err(|_| Missing::OutsideMemory)?;
    let mut bytes = Vec::new();
    for index in 0..MOST_TEXT as u32 {
        let byte = start.checked_add(index).and_then(|address| machine.memory(address, 1));
        match byte.ok_or(Missing::OutsideMemory)? {
            [0] => break,
            byte => bytes.extend_from_slice(byte),
        }
    }
    // The length of a longer text is not known, so it is shown as cut.
    let length = bytes.len() as u64 + u64::from(bytes.len() as u64 == MOST_TEXT);
    Ok(Value::Text { text: String::from_utf8_lossy(&bytes).into_owned(), length })
}

/// The number of a field without a name. `.0` of Rust is `__0` in the debug
/// information.
#[must_use]
pub fn tuple_field(name: &str) -> Option<&str> {
    let number = name.strip_prefix("__")?;
    (!number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())).then_some(number)
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Signed(number) => write!(f, "{number}"),
            Self::Unsigned(number) => write!(f, "{number}"),
            Self::Float(number) => write!(f, "{number:?}"),
            Self::Single(number) => write!(f, "{number:?}"),
            Self::Bool(value) => write!(f, "{value}"),
            Self::Char(value) => write!(f, "{value:?}"),
            Self::Letter(value, signed) => {
                let number = if *signed { i32::from(*value as i8) } else { i32::from(*value) };
                write!(f, "{number} '{}'", value.escape_ascii())
            }
            Self::Text { text, length } => {
                write!(f, "{text:?}")?;
                if *length > text.len() as u64 { write!(f, "…") } else { Ok(()) }
            }
            Self::List { items, length } => {
                write!(f, "[")?;
                for (index, item) in items.iter().enumerate() {
                    write!(f, "{}{item}", if index > 0 { ", " } else { "" })?;
                }
                if *length > items.len() as u64 {
                    write!(f, "{}… {length} items", if items.is_empty() { "" } else { ", " })?;
                }
                write!(f, "]")
            }
            Self::Struct(fields) => {
                let numbered = fields.iter().all(|(name, _)| tuple_field(name).is_some());
                write!(f, "{}", if numbered { "(" } else { "{" })?;
                for (index, (name, value)) in fields.iter().enumerate() {
                    write!(f, "{}", if index > 0 { ", " } else { "" })?;
                    if numbered { write!(f, "{value}")? } else { write!(f, "{name}: {value}")? }
                }
                write!(f, "{}", if numbered { ")" } else { "}" })
            }
            Self::Variant(name, value) => match &**value {
                Self::Struct(fields) if fields.is_empty() => write!(f, "{name}"),
                value => write!(f, "{name}{value}"),
            },
            Self::Named(Some(name), _) => write!(f, "{name}"),
            Self::Named(None, number) => write!(f, "{number} (no name)"),
            Self::Pointer(address, None) => write!(f, "{address:#x}"),
            Self::Pointer(address, Some(value)) => write!(f, "{address:#x} -> {value}"),
            Self::Missing(reason) => write!(f, "<{reason}>"),
            Self::Cut => write!(f, "…"),
        }
    }
}
