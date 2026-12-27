//! Functions and variables at an address.

use std::ops::Range;

use gimli::constants as dw;

use crate::index::{Entry, Line, MOST_RANGES, Symbols};
use crate::locate::{Doubt, Machine, Missing, Owner, Place, Scope, Storage};
use crate::question::Question;
use crate::value::{Budget, Value};

/// A function at an address. An inlined function is a frame of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    /// The name with its modules, without the hash of the compiler
    pub name: String,
    /// The next line of the innermost function, and the line of the call in
    /// all others
    pub line: Option<Line>,
    /// Whether the code of the function is part of the one that follows
    pub inlined: bool,
    pub(crate) entry: Entry,
}

/// A variable and its value.
#[derive(Debug, Clone, PartialEq)]
pub struct Variable {
    /// The name in the source
    pub name: String,
    /// The type as the source names it
    pub ty: String,
    /// Whether it is a parameter
    pub parameter: bool,
    /// Whether another variable of the same name hides it here
    pub hidden: bool,
    /// The value
    pub value: Value,
    /// Why this may not be the value of the variable
    pub doubt: Option<Doubt>,
    /// Where all of its bytes are, if they are in one place
    pub place: Option<Place>,
    /// Whether the place also holds other fields, as with bit fields
    pub shared: bool,
    /// How long the place belongs to the variable
    pub owner: Owner,
    /// Addresses of the code in which the variable has this place, if it is
    /// known
    pub valid: Option<Range<u32>>,
    /// Whether the debug information lists several places, each with its own
    /// addresses
    pub listed: bool,
}

/// A variable that has not been read.
#[derive(Debug, Clone)]
pub(crate) struct Found {
    pub name: String,
    pub parameter: bool,
    pub ty: Option<Entry>,
    pub storage: Storage,
    pub doubt: Option<Doubt>,
}

impl Found {
    pub fn is_declared(&self) -> bool {
        !self.storage.is_missing(Missing::NotDeclared)
    }
}

/// No function has so many variables.
const MOST_VARIABLES: usize = 10_000;
const MOST_FRAMES: usize = 1_000;

impl Symbols {
    /// The functions at an address, innermost first. The last one is the
    /// function in the module, all others are inlined into the next one.
    #[must_use]
    pub fn frames(&self, address: u32) -> Vec<Frame> {
        let Some(function) = self.function(address) else { return Vec::new() };
        // Outermost first
        let mut chain = vec![function];
        let mut calls = Vec::new();
        let unit = &self.units[function.unit];
        if let Ok(mut entries) = unit.entries_at_offset(function.offset) {
            let mut depths = Vec::new();
            let mut effort = MOST_RANGES;
            while let Ok(Some(die)) = entries.next_dfs() {
                let Some(start) = depths.first().copied() else {
                    depths.push(die.depth());
                    continue;
                };
                if die.depth() <= start || chain.len() >= MOST_FRAMES {
                    break;
                }
                if die.tag() != dw::DW_TAG_inlined_subroutine
                    || depths.last().is_some_and(|last| die.depth() <= *last)
                {
                    continue;
                }
                let Some(inside) = self.contains(function.unit, die, address, &mut effort) else {
                    return Vec::new();
                };
                if inside {
                    depths.push(die.depth());
                    chain.push(Entry { unit: function.unit, offset: die.offset() });
                    let number = |name| die.attr_value(name).and_then(|value| value.udata_value());
                    let file = die.attr_value(dw::DW_AT_call_file);
                    let file = file.and_then(|file| self.attribute_file(function.unit, &file));
                    let line = number(dw::DW_AT_call_line).and_then(|line| u32::try_from(line).ok());
                    let column = number(dw::DW_AT_call_column).and_then(|column| u32::try_from(column).ok());
                    calls.push(file.zip(line).map(|(file, line)| Line {
                        file,
                        line,
                        column: column.unwrap_or(0),
                    }));
                }
            }
        }
        calls.push(self.line(address));
        let frames = chain.iter().zip(calls).enumerate().map(|(index, (entry, line))| Frame {
            name: self.function_name(*entry),
            line,
            inlined: index > 0,
            entry: *entry,
        });
        let mut frames: Vec<_> = frames.collect();
        frames.reverse();
        frames
    }

    /// The name of the function of the module at an address, as in
    /// [`Self::frames`].
    #[must_use]
    pub fn name_at(&self, address: u32) -> Option<String> {
        self.function(address).map(|entry| self.function_name(entry))
    }

    fn function_name(&self, entry: Entry) -> String {
        let linkage =
            self.inherited(entry, dw::DW_AT_linkage_name).and_then(|(unit, name)| self.string(unit, name));
        if let Some(name) = linkage.as_deref().and_then(|name| rustc_demangle::try_demangle(name).ok()) {
            return format!("{name:#}");
        }
        self.name(entry).or(linkage).unwrap_or_else(|| "?".to_owned())
    }

    /// The parameters and variables of a function that exist at an address.
    /// `frame` is one of the results of [`Self::frames`] for this address.
    #[must_use]
    pub fn variables(&self, address: u32, frame: &Frame, machine: &dyn Machine) -> Vec<Variable> {
        Question::new(self).variables(address, frame, machine)
    }

    /// Whether the declaration is behind the current line. Without
    /// optimisation a variable of C has a place in the whole block, also
    /// before its declaration, where another one of the same name can be meant.
    fn is_declared_later(&self, entry: Entry, now: Option<Line>) -> bool {
        let file = self.inherited(entry, dw::DW_AT_decl_file);
        let file = file.and_then(|(unit, file)| self.attribute_file(unit, &file));
        let line = self.inherited(entry, dw::DW_AT_decl_line).and_then(|(_, line)| line.udata_value());
        now.zip(line).is_some_and(|(now, line)| Some(now.file) == file && line > u64::from(now.line))
    }

    pub(crate) fn type_of(&self, entry: Entry) -> Option<Entry> {
        let (unit, value) = self.inherited(entry, dw::DW_AT_type)?;
        self.reference(unit, value)
    }
}

impl Question<'_> {
    fn variables(&self, address: u32, frame: &Frame, machine: &dyn Machine) -> Vec<Variable> {
        let found = self.find_variables(address, frame, machine);
        // Each has its own budget, so that a large one does not hide the others.
        let mut budget = Budget::all();
        found
            .iter()
            .enumerate()
            .map(|(index, one)| {
                let hidden =
                    found[index + 1..].iter().any(|later| later.name == one.name && later.is_declared());
                let (ty, size) =
                    one.ty.map_or(("?".to_owned(), None), |ty| (self.type_name(ty), self.size(ty)));
                let value = match one.ty {
                    Some(ty) => {
                        let mut part = budget.part();
                        let value = self.value(ty, &one.storage, 0, machine, &mut part);
                        budget.put_back(&part);
                        value
                    }
                    None => Value::Missing(Missing::Unsupported),
                };
                let place = size.filter(|size| *size > 0).and_then(|size| one.storage.place(0, size));
                Variable {
                    name: one.name.clone(),
                    ty,
                    parameter: one.parameter,
                    hidden,
                    value,
                    doubt: one.doubt,
                    place,
                    shared: false,
                    owner: one.storage.owner,
                    valid: one.storage.valid.clone(),
                    listed: one.storage.listed,
                }
            })
            .collect()
    }

    /// Outer blocks first.
    pub(crate) fn find_variables(&self, address: u32, frame: &Frame, machine: &dyn Machine) -> Vec<Found> {
        let mut all = Vec::new();
        let unit = frame.entry.unit;
        let Some(function) = self.function(address) else { return all };
        let (rust, whole) = (self.is_rust(function), self.bounds(function));
        let mut blocks = vec![(isize::MIN, self.bounds(frame.entry))];
        let Ok(mut entries) = self.units[unit].entries_at_offset(frame.entry.offset) else { return all };
        let mut start = None;
        let mut effort = MOST_RANGES;
        // Everything below this depth belongs to something else.
        let mut skip: Option<isize> = None;
        while let Ok(Some(die)) = entries.next_dfs() {
            let depth = die.depth();
            let Some(start) = start else {
                start = Some(depth);
                continue;
            };
            if depth <= start || all.len() >= MOST_VARIABLES {
                break;
            }
            if skip.is_some_and(|skipped| depth > skipped) {
                continue;
            }
            skip = None;
            while blocks.last().is_some_and(|(block, _)| *block >= depth) {
                blocks.pop();
            }
            match die.tag() {
                dw::DW_TAG_formal_parameter | dw::DW_TAG_variable => {
                    let entry = Entry { unit, offset: die.offset() };
                    let Some(name) = self.name(entry) else { continue };
                    let parameter = die.tag() == dw::DW_TAG_formal_parameter;
                    let scope = blocks.last().and_then(|(_, range)| range.clone()).map(|range| Scope {
                        function,
                        parameter: parameter && !frame.inlined,
                        address,
                        declared_later: !rust && !parameter && self.is_declared_later(entry, frame.line),
                        // The blocks of Rust begin after the first value.
                        set_in: whole.clone().filter(|_| rust).unwrap_or_else(|| range.clone()),
                        range,
                    });
                    let ty = self.type_of(entry);
                    let size = ty.and_then(|ty| self.size(ty));
                    let (storage, doubt) = self.storage(entry, die, size, scope.as_ref(), machine);
                    all.push(Found { name, parameter, ty, storage, doubt });
                    skip = Some(depth);
                }
                dw::DW_TAG_lexical_block => {
                    let Some(inside) = self.contains(unit, die, address, &mut effort) else { return all };
                    if inside {
                        blocks.push((depth, self.bounds(Entry { unit, offset: die.offset() })));
                    } else {
                        skip = Some(depth);
                    }
                }
                _ => skip = Some(depth),
            }
        }
        all
    }
}
