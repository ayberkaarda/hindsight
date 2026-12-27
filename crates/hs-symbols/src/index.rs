//! Finds units, functions and lines once, when the module is loaded.

use std::collections::{HashMap, hash_map};
use std::ops::Range;
use std::sync::Arc;

use gimli::{
    Abbreviations, AttributeValue, DebugInfoOffset, EndianArcSlice, LittleEndian, Reader as _, Section as _,
    SectionId, UnitOffset, constants as dw,
};
use wasmparser::{Parser, Payload};

use crate::scope::Frame;

pub(crate) type Reader = EndianArcSlice<LittleEndian>;
pub(crate) type Unit = gimli::Unit<Reader>;
pub(crate) type Die = gimli::DebuggingInformationEntry<Reader>;

/// The debug information cannot be read.
#[derive(Debug, thiserror::Error)]
pub enum SymbolError {
    /// The file is no module.
    #[error("the module cannot be read")]
    Module(#[from] wasmparser::BinaryReaderError),
    /// The DWARF sections are damaged.
    #[error("the debug information cannot be read")]
    Dwarf(#[from] gimli::Error),
    /// Reading it would need too much memory.
    #[error("the debug information is too large")]
    TooLarge,
}

/// A place in a source file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Line {
    /// Number of the file, see [`Symbols::file`]
    pub file: u32,
    /// Line, from 1
    pub line: u32,
    /// Column, from 1, or 0 if it is not known
    pub column: u32,
}

/// A row of the line table: valid up to the next row.
#[derive(Debug, Clone, Copy)]
struct Row {
    address: u32,
    /// Nothing for compiler-made code and behind the end of a function
    line: Option<Line>,
    /// Whether a new statement begins here
    statement: bool,
    /// Whether a function ended before this address
    end: bool,
}

/// An entry of the debug information.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Entry {
    pub unit: usize,
    pub offset: UnitOffset<usize>,
}

/// The debug information of a module.
#[derive(Debug)]
pub struct Symbols {
    pub(crate) dwarf: gimli::Dwarf<Reader>,
    pub(crate) units: Vec<Unit>,
    /// Start of each unit in the section, ascending
    starts: Vec<usize>,
    files: Vec<String>,
    /// For each unit the number in `files` of each of its files
    unit_files: Vec<Vec<u32>>,
    rows: Vec<Row>,
    /// Address ranges of functions, ascending
    functions: Vec<(Range<u32>, Entry)>,
    /// Variables outside of functions
    pub(crate) globals: Vec<Global>,
}

/// A variable outside of all functions, or a static of a function of Rust.
#[derive(Debug)]
pub(crate) struct Global {
    /// The name with its modules, like `shop::order::COUNT`
    pub path: String,
    /// Where the name without them begins
    name: usize,
    pub entry: Entry,
}

impl Global {
    /// The name without modules.
    pub fn name(&self) -> &str {
        &self.path[self.name..]
    }
}

/// Memory for the index in bytes. A few bytes in a file can stand for much
/// more: many units can refer to the same table, and a row of the line table
/// can take a single byte. Real programs stay far below the limit.
struct Room(usize);

impl Default for Room {
    fn default() -> Self {
        Self(1 << 30)
    }
}

impl Room {
    fn take(&mut self, bytes: usize) -> Result<(), SymbolError> {
        self.0 = self.0.checked_sub(bytes).ok_or(SymbolError::TooLarge)?;
        Ok(())
    }

    fn push<T>(&mut self, all: &mut Vec<T>, value: T) -> Result<(), SymbolError> {
        self.take(size_of::<T>())?;
        all.push(value);
        Ok(())
    }
}

/// Longest name that is kept, in bytes.
const LONGEST_NAME: usize = 4_000;
/// Most address ranges that are read to answer one question. Many entries can
/// share one long list. Without the limit a small file could take minutes; with
/// it such a function has no debug information.
pub(crate) const MOST_RANGES: usize = 2_000_000;
const MOST_RANGES_OF_ONE: usize = 100_000;
/// Most attributes of one kind of entry. Compilers use about twenty. An entry
/// of a single byte could have millions otherwise.
const MOST_ATTRIBUTES: usize = 200;

impl Symbols {
    /// Reads the debug information of a module, or returns nothing if it has
    /// none.
    ///
    /// # Errors
    ///
    /// Returns [`SymbolError`] if the information is damaged.
    pub fn new(module: &[u8]) -> Result<Option<Self>, SymbolError> {
        let mut sections: HashMap<&str, &[u8]> = HashMap::new();
        let mut code = 0;
        for payload in Parser::new(0).parse_all(module) {
            match payload? {
                Payload::CustomSection(section) if section.name().starts_with(".debug_") => {
                    sections.insert(section.name(), section.data());
                }
                // `size` does not contain the number of functions, but addresses
                // are counted from there.
                Payload::CodeSectionStart { unchecked_range: range, .. } => {
                    code = u32::try_from(range.end - range.start).unwrap_or(u32::MAX);
                }
                _ => {}
            }
        }
        if !sections.contains_key(".debug_info") {
            return Ok(None);
        }
        let load = |id: SectionId| -> Result<Reader, gimli::Error> {
            let bytes = sections.get(id.name()).copied().unwrap_or_default();
            Ok(EndianArcSlice::new(Arc::from(bytes), LittleEndian))
        };
        let mut symbols = Self {
            dwarf: gimli::Dwarf::load(load)?,
            units: Vec::new(),
            starts: Vec::new(),
            files: Vec::new(),
            unit_files: Vec::new(),
            rows: Vec::new(),
            functions: Vec::new(),
            globals: Vec::new(),
        };
        let mut room = Room::default();
        let mut tables: HashMap<usize, Arc<Abbreviations>> = HashMap::new();
        let mut numbers = HashMap::new();
        let mut headers = symbols.dwarf.units();
        while let Some(header) = headers.next()? {
            let start = header.debug_info_offset().map_or(0, |offset| offset.0);
            let table = match tables.entry(header.debug_abbrev_offset().0) {
                hash_map::Entry::Occupied(known) => known.get().clone(),
                hash_map::Entry::Vacant(new) => {
                    // At most a few numbers for each byte
                    room.take(16 * table_length(&symbols.dwarf.debug_abbrev, *new.key())?)?;
                    new.insert(Arc::new(header.abbreviations(&symbols.dwarf.debug_abbrev)?)).clone()
                }
            };
            let unit = Unit::new_with_abbreviations(&symbols.dwarf, header, table)?;
            room.push(&mut symbols.starts, start)?;
            room.push(&mut symbols.units, unit)?;
            let index = symbols.units.len() - 1;
            symbols.read_lines(index, code, &mut numbers, &mut room)?;
            symbols.read_entries(index, code, &mut room)?;
        }
        // The function behind the end of another one can come first.
        symbols.rows.sort_by_key(|row| (row.address, !row.end));
        symbols.functions.sort_by_key(|(range, _)| (range.start, range.end));
        Ok(Some(symbols))
    }

    /// The path of a file as the compiler wrote it.
    #[must_use]
    pub fn file(&self, number: u32) -> &str {
        self.files.get(number as usize).map_or("", String::as_str)
    }

    /// All source files.
    #[must_use]
    pub fn files(&self) -> &[String] {
        &self.files
    }

    /// The source line of an instruction.
    #[must_use]
    pub fn line(&self, address: u32) -> Option<Line> {
        let next = self.rows.partition_point(|row| row.address <= address);
        self.rows[..next].last()?.line
    }

    /// The code of a line: from each place where it begins up to the next
    /// line. A line can have several places, for example in each function it
    /// was inlined into. If the line has no code, the result is empty.
    #[must_use]
    pub fn line_code(&self, file: u32, line: u32) -> Vec<Range<u32>> {
        let all = self.statements(&self.rows, |_| true).into_iter();
        all.filter(|(_, at)| (at.file, at.line) == (file, line)).map(|(range, _)| range).collect()
    }

    /// The code of all lines of the files that are `wanted`, from each place
    /// where a line begins up to the next one.
    ///
    /// The line with the name of a function is not included if its body has
    /// another one: the function has not stored its parameters yet.
    #[must_use]
    pub fn all_lines(&self, wanted: impl Fn(u32) -> bool) -> Vec<Range<u32>> {
        let all = self.statements(&self.rows, |_| true);
        let mut lines = Vec::with_capacity(all.len());
        for (index, (range, at)) in all.iter().enumerate() {
            let function = self.function_around(range.start).map(|(range, _)| range);
            let begins = function.is_some_and(|function| {
                function.start == range.start
                    && all.get(index + 1).is_some_and(|(next, _)| function.contains(&next.start))
            });
            if !begins && wanted(at.file) {
                lines.push(range.clone());
            }
        }
        lines
    }

    /// The code of a file with the number of its line, from each place where a
    /// line begins up to the next one.
    #[must_use]
    pub fn lines_with_code(&self, file: u32) -> Vec<(Range<u32>, u32)> {
        let all = self.statements(&self.rows, |_| true).into_iter();
        all.filter(|(_, at)| at.file == file).map(|(range, at)| (range, at.line)).collect()
    }

    /// For each file the last line that has code, or 0.
    #[must_use]
    pub fn last_lines(&self) -> Vec<u32> {
        let mut lines = vec![0; self.files.len()];
        for line in self.rows.iter().filter_map(|row| row.line) {
            if let Some(last) = lines.get_mut(line.file as usize) {
                *last = line.line.max(*last);
            }
        }
        lines
    }

    /// The nearest lines before and after a line that have code.
    #[must_use]
    pub fn near_lines(&self, file: u32, line: u32) -> [Option<u32>; 2] {
        let lines =
            || self.rows.iter().filter_map(|row| row.line).filter(|at| at.file == file && at.line > 0);
        let before = lines().map(|at| at.line).filter(|at| *at < line).max();
        [before, lines().map(|at| at.line).filter(|at| *at > line).min()]
    }

    /// The code of all lines of the function around an address, in the order
    /// of the addresses. The code of inlined calls is left out, except for
    /// those that lead to `frame`, one of the results of [`Self::frames`].
    #[must_use]
    pub fn function_lines(&self, address: u32, frame: &Frame) -> Vec<Range<u32>> {
        let Some((function, entry)) = self.function_around(address) else { return Vec::new() };
        let frames = self.frames(address);
        let outer = frames.iter().skip_while(|one| one.entry != frame.entry).map(|one| one.entry);
        let Some(skipped) = self.other_calls(*entry, &outer.collect::<Vec<_>>()) else {
            return Vec::new();
        };
        let from = self.rows.partition_point(|row| row.address < function.start);
        let to = self.rows.partition_point(|row| row.address < function.end);
        // Inlined calls overlap only if one contains the other.
        let inside = |address| {
            let next = skipped.partition_point(|range| range.start <= address);
            skipped[..next].last().is_some_and(|range| address < range.end)
        };
        let all = self.statements(&self.rows[from..to], |row| !inside(row.address));
        all.into_iter().map(|(range, _)| range).collect()
    }

    /// Ranges of the calls that were inlined into a function, without those in
    /// `kept`. Ascending and without overlap. Nothing if there are too many.
    fn other_calls(&self, function: Entry, kept: &[Entry]) -> Option<Vec<Range<u32>>> {
        let unit = &self.units[function.unit];
        let mut all: Vec<Range<u32>> = Vec::new();
        let mut entries = unit.entries_at_offset(function.offset).ok()?;
        let mut start = None;
        let mut effort = MOST_RANGES;
        while let Ok(Some(die)) = entries.next_dfs() {
            let start = *start.get_or_insert(die.depth());
            if die.depth() <= start && die.offset() != function.offset {
                break;
            }
            let entry = Entry { unit: function.unit, offset: die.offset() };
            if die.tag() != dw::DW_TAG_inlined_subroutine || kept.contains(&entry) {
                continue;
            }
            let Ok(mut ranges) = self.dwarf.die_ranges(unit, die) else { continue };
            while let Ok(Some(range)) = ranges.next() {
                effort = effort.checked_sub(1)?;
                if let (Ok(start), Ok(end)) = (u32::try_from(range.begin), u32::try_from(range.end))
                    && start < end
                {
                    all.push(start..end);
                }
            }
        }
        all.sort_by_key(|range| (range.start, range.end));
        let mut joined: Vec<Range<u32>> = Vec::new();
        for range in all {
            match joined.last_mut() {
                Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
                _ => joined.push(range),
            }
        }
        Some(joined)
    }

    /// The stretches of code that belong to one line, without the rows that
    /// are not `wanted`.
    fn statements(&self, rows: &[Row], wanted: impl Fn(&Row) -> bool) -> Vec<(Range<u32>, Line)> {
        let mut all: Vec<(Range<u32>, Line)> = Vec::new();
        let mut last: Option<(u32, u32)> = None;
        for (index, row) in rows.iter().enumerate() {
            let next = rows.get(index + 1).map_or(u32::MAX, |next| next.address);
            // Of several rows at one address only the last one counts.
            if next == row.address || !wanted(row) {
                continue;
            }
            let Some(line) = row.line.filter(|line| line.line > 0) else { continue };
            if last == Some((line.file, line.line)) {
                // Rows between them can belong to other lines.
                if let Some((range, _)) = all.last_mut().filter(|(range, _)| range.end == row.address) {
                    range.end = next;
                }
            } else if row.statement {
                last = Some((line.file, line.line));
                all.push((row.address..next, line));
            }
        }
        all
    }

    /// The function whose code contains an address.
    pub(crate) fn function(&self, address: u32) -> Option<Entry> {
        self.function_around(address).map(|(_, entry)| *entry)
    }

    fn function_around(&self, address: u32) -> Option<&(Range<u32>, Entry)> {
        let next = self.functions.partition_point(|(range, _)| range.start <= address);
        self.functions[..next].last().filter(|(range, _)| range.contains(&address))
    }

    pub(crate) fn die(&self, entry: Entry) -> Option<Die> {
        self.units.get(entry.unit)?.entry(entry.offset).ok()
    }

    /// The entry that an attribute refers to.
    pub(crate) fn reference(&self, unit: usize, value: AttributeValue<Reader>) -> Option<Entry> {
        match value {
            AttributeValue::UnitRef(offset) => Some(Entry { unit, offset }),
            AttributeValue::DebugInfoRef(DebugInfoOffset(offset)) => {
                let unit = self.starts.partition_point(|start| *start <= offset).checked_sub(1)?;
                let offset = DebugInfoOffset(offset).to_unit_offset(&self.units[unit].header)?;
                Some(Entry { unit, offset })
            }
            _ => None,
        }
    }

    /// Type names and scopes of Rust follow other rules than those of C.
    pub(crate) fn is_rust(&self, entry: Entry) -> bool {
        let root = self.units[entry.unit].entries().next_dfs().ok().flatten().cloned();
        let language = root.and_then(|die| die.attr_value(dw::DW_AT_language));
        language == Some(AttributeValue::Language(dw::DW_LANG_Rust))
    }

    pub(crate) fn string(&self, unit: usize, value: AttributeValue<Reader>) -> Option<String> {
        text(&self.dwarf, self.units.get(unit)?, value)
    }

    /// The modules around a function and its name. Nothing if it belongs to
    /// something else, like a type: the modules around that are not the ones
    /// around the code.
    pub(crate) fn modules(&self, function: Entry) -> Option<Vec<String>> {
        let mut entry = function;
        for _ in 0..8 {
            let die = self.die(entry)?;
            let origin =
                die.attr_value(dw::DW_AT_abstract_origin).or(die.attr_value(dw::DW_AT_specification));
            let Some(origin) = origin else { break };
            entry = self.reference(entry.unit, origin)?;
        }
        let mut around: Vec<(isize, dw::DwTag, UnitOffset<usize>)> = Vec::new();
        let mut entries = self.units.get(entry.unit)?.entries();
        while let Some(die) = entries.next_dfs().ok()? {
            while around.pop_if(|(depth, ..)| die.depth() <= *depth).is_some() {}
            around.push((die.depth(), die.tag(), die.offset()));
            if die.offset() == entry.offset {
                break;
            }
        }
        // The first one is the unit, the last one the function.
        let around = around.get(1..)?;
        let (_, modules) = around.split_last()?;
        if modules.iter().any(|(_, tag, _)| *tag != dw::DW_TAG_namespace) {
            return None;
        }
        around.iter().map(|(_, _, offset)| self.name(Entry { unit: entry.unit, offset: *offset })).collect()
    }

    /// Reads an attribute of an entry, or of the entry that it completes. An
    /// inlined function refers to the function this way, for example.
    pub(crate) fn inherited(&self, entry: Entry, name: dw::DwAt) -> Option<(usize, AttributeValue<Reader>)> {
        let mut entry = entry;
        for _ in 0..8 {
            let die = self.die(entry)?;
            if let Some(value) = die.attr_value(name) {
                return Some((entry.unit, value));
            }
            let origin =
                die.attr_value(dw::DW_AT_abstract_origin).or(die.attr_value(dw::DW_AT_specification))?;
            entry = self.reference(entry.unit, origin)?;
        }
        None
    }

    /// The file that an attribute of a unit names.
    pub(crate) fn attribute_file(&self, unit: usize, value: &AttributeValue<Reader>) -> Option<u32> {
        let index = match value {
            AttributeValue::FileIndex(index) => *index,
            value => value.udata_value()?,
        };
        self.unit_files.get(unit)?.get(usize::try_from(index).ok()?).copied()
    }

    pub(crate) fn name(&self, entry: Entry) -> Option<String> {
        let (unit, value) = self.inherited(entry, dw::DW_AT_name)?;
        self.string(unit, value)
    }

    /// Whether the code of an entry contains an address. Nothing if `effort`,
    /// the number of ranges that may still be read, is used up.
    pub(crate) fn contains(&self, unit: usize, die: &Die, address: u32, effort: &mut usize) -> Option<bool> {
        let unit = &self.units[unit];
        let Ok(mut ranges) = self.dwarf.die_ranges(unit, die) else { return Some(false) };
        while let Ok(Some(range)) = ranges.next() {
            *effort = effort.checked_sub(1)?;
            if (range.begin..range.end).contains(&u64::from(address)) {
                return Some(true);
            }
        }
        Some(false)
    }

    /// First and last address of the code of an entry.
    pub(crate) fn bounds(&self, entry: Entry) -> Option<Range<u32>> {
        let die = self.die(entry)?;
        let mut ranges = self.dwarf.die_ranges(self.units.get(entry.unit)?, &die).ok()?;
        let mut all: Option<Range<u64>> = None;
        let mut effort = MOST_RANGES_OF_ONE;
        while let Ok(Some(range)) = ranges.next() {
            effort = effort.checked_sub(1)?;
            let old = all.unwrap_or(range.begin..range.end);
            all = Some(old.start.min(range.begin)..old.end.max(range.end));
        }
        let all = all?;
        Some(u32::try_from(all.start).ok()?..u32::try_from(all.end).ok()?)
    }

    fn read_lines(
        &mut self,
        index: usize,
        code: u32,
        numbers: &mut HashMap<String, u32>,
        room: &mut Room,
    ) -> Result<(), SymbolError> {
        let unit = &self.units[index];
        let Some(program) = unit.line_program.clone() else {
            self.unit_files.push(Vec::new());
            return Ok(());
        };
        let text = |value| text(&self.dwarf, unit, value);
        let header = program.header();
        // The header is in memory while the unit is read.
        let entries = header.file_names().len() + header.include_directories().len();
        room.take(entries * size_of::<gimli::FileEntry<Reader>>())?;
        let base = unit.comp_dir.as_ref().map(|name| String::from_utf8_lossy(name.bytes()).into_owned());
        let mut files = Vec::new();
        // Before version 5 the files are counted from 1.
        for index in 0..=header.file_names().len() as u64 {
            room.take(size_of::<u32>())?;
            let Some(file) = header.file(index) else {
                files.push(u32::MAX);
                continue;
            };
            let name = text(file.path_name()).unwrap_or_default();
            let folder = file.directory(header).and_then(text).unwrap_or_default();
            let path = join(base.as_deref().unwrap_or_default(), &join(&folder, &name));
            let number = match numbers.get(&path) {
                Some(number) => *number,
                None => {
                    room.take(2 * (path.len() + size_of::<String>()))?;
                    let number = self.files.len() as u32;
                    numbers.insert(path.clone(), number);
                    self.files.push(path);
                    number
                }
            };
            files.push(number);
        }

        let mut rows = program.rows();
        let mut first = self.rows.len();
        while let Some((_, row)) = rows.next_row()? {
            let line = row.line().map(|line| line.get()).filter(|_| !row.end_sequence());
            let file = files.get(row.file_index() as usize).copied().filter(|file| *file != u32::MAX);
            let line = line.and_then(|line| u32::try_from(line).ok()).zip(file).map(|(line, file)| {
                let column = match row.column() {
                    gimli::ColumnType::LeftEdge => 0,
                    gimli::ColumnType::Column(column) => u32::try_from(column.get()).unwrap_or(0),
                };
                Line { file, line, column }
            });
            let address = u32::try_from(row.address()).unwrap_or(u32::MAX);
            // Rows that are removed again also count, so that this ends.
            let row_here = Row { address, line, statement: row.is_stmt(), end: row.end_sequence() };
            room.push(&mut self.rows, row_here)?;
            if row.end_sequence() {
                // The linker gives removed functions an address outside of
                // the code.
                if self.rows[first..].iter().any(|row| row.address == 0 || row.address > code) {
                    self.rows.truncate(first);
                }
                first = self.rows.len();
            }
        }
        self.rows.truncate(first);
        self.unit_files.push(files);
        // Everything needed is in the index now.
        self.units[index].line_program = None;
        Ok(())
    }

    /// Finds the functions and the variables outside of functions.
    fn read_entries(&mut self, index: usize, code: u32, room: &mut Room) -> Result<(), SymbolError> {
        let unit = &self.units[index];
        let mut entries = unit.entries();
        // Depth of the function that is being read
        let mut inside: Option<isize> = None;
        // The modules around the entry: how deep each is and where its name
        // begins in `path`
        let mut modules: Vec<(isize, usize)> = Vec::new();
        let mut path = String::new();
        while let Some(die) = entries.next_dfs()? {
            let depth = die.depth();
            if inside.is_some_and(|function| depth <= function) {
                inside = None;
            }
            while let Some((_, start)) = modules.pop_if(|(module, _)| depth <= *module) {
                path.truncate(start);
            }
            let entry = Entry { unit: index, offset: die.offset() };
            match die.tag() {
                dw::DW_TAG_namespace if path.len() < LONGEST_NAME => {
                    modules.push((depth, path.len()));
                    path.push_str(&self.name(entry).unwrap_or_default());
                    path.push_str("::");
                }
                dw::DW_TAG_subprogram => {
                    inside.get_or_insert(depth);
                    let mut ranges = self.dwarf.die_ranges(unit, die)?;
                    while let Some(range) = ranges.next()? {
                        room.take(size_of::<(Range<u32>, Entry)>())?;
                        if range.begin > 0 && range.begin < range.end && range.end <= u64::from(code) {
                            self.functions.push((range.begin as u32..range.end as u32, entry));
                        }
                    }
                }
                dw::DW_TAG_variable if inside.is_none() && die.attr(dw::DW_AT_location).is_some() => {
                    if let Some(name) = self.name(entry) {
                        room.take(path.len() + name.len())?;
                        let global = Global { path: format!("{path}{name}"), name: path.len(), entry };
                        room.push(&mut self.globals, global)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

fn text(dwarf: &gimli::Dwarf<Reader>, unit: &Unit, value: AttributeValue<Reader>) -> Option<String> {
    let text = dwarf.attr_string(unit, value).ok()?;
    let bytes = text.bytes();
    Some(String::from_utf8_lossy(&bytes[..bytes.len().min(LONGEST_NAME)]).into_owned())
}

/// The number of bytes of the table of abbreviations at an offset.
fn table_length(section: &gimli::DebugAbbrev<Reader>, offset: usize) -> Result<usize, SymbolError> {
    let mut input = section.reader().clone();
    input.skip(offset)?;
    let start = input.len();
    while input.read_uleb128()? != 0 {
        input.read_uleb128()?;
        input.read_u8()?;
        let mut count = 0;
        loop {
            count += 1;
            if count > MOST_ATTRIBUTES {
                return Err(SymbolError::TooLarge);
            }
            let (name, form) = (input.read_uleb128()?, input.read_uleb128()?);
            if form == u64::from(dw::DW_FORM_implicit_const.0) {
                input.read_sleb128()?;
            }
            if (name, form) == (0, 0) {
                break;
            }
        }
    }
    Ok(start - input.len())
}

/// Puts a name into a folder. Both can be paths of another system. The same
/// file has the same path in all units, so detours like `lib/../` are removed.
fn join(folder: &str, name: &str) -> String {
    let absolute = name.starts_with(['/', '\\']) || name.get(1..2) == Some(":") || name.contains("://");
    let path = if absolute || folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") };
    let (scheme, path) = match path.split_once("://") {
        Some((scheme, rest)) => (format!("{scheme}://"), rest.to_owned()),
        None => (String::new(), path),
    };
    let mut parts: Vec<&str> = Vec::new();
    for (index, part) in path.split(['/', '\\']).enumerate() {
        match part {
            "." => {}
            "" if index > 0 => {}
            ".." if !matches!(parts.last(), None | Some(&("" | ".."))) => _ = parts.pop(),
            _ => parts.push(part),
        }
    }
    format!("{scheme}{}", parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_of_all_systems() {
        for (folder, name, joined) in [
            ("/src", "a.c", "/src/a.c"),
            ("/src", "./a.c", "/src/a.c"),
            (".", ".\\a.c", "a.c"),
            ("", "a.c", "a.c"),
            ("/src", "/other/a.c", "/other/a.c"),
            ("/src", "C:\\a.c", "C:/a.c"),
            ("lib\\..", "util.h", "util.h"),
            ("/src/lib", "../a/./b.c", "/src/a/b.c"),
            ("", "../../a.c", "../../a.c"),
            ("/", "../a.c", "/../a.c"),
            ("/src", "sdk://a.c", "sdk://a.c"),
            ("/src", "ş", "/src/ş"),
        ] {
            assert_eq!(join(folder, name), joined);
        }
    }
}
