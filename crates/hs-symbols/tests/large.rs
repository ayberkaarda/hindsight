//! Small files can describe huge tables. Reading them must stay fast.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use std::ops::Range;
use std::time::{Duration, Instant};

use hs_symbols::{Machine, SymbolError, Symbols, Written};

/// A machine with this memory and nothing else.
struct Bytes(&'static [u8]);

impl Machine for Bytes {
    fn local(&self, _index: u32) -> Option<u64> {
        None
    }

    fn global(&self, _index: u32) -> Option<u64> {
        None
    }

    fn memory(&self, address: u32, length: u32) -> Option<&[u8]> {
        self.0.get(address as usize..)?.get(..length as usize)
    }

    fn written(&self, _local: u32, _range: Range<u32>) -> Written {
        Written::Perhaps
    }

    fn stored(&self, _base: u32, _bytes: Range<i64>, _range: Range<u32>) -> Written {
        Written::Perhaps
    }

    fn is_parameter(&self, _local: u32) -> bool {
        false
    }
}

fn number(mut value: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    while value > 127 {
        bytes.push(value as u8 | 128);
        value >>= 7;
    }
    bytes.push(value as u8);
    bytes
}

fn section(id: u8, content: &[u8]) -> Vec<u8> {
    [&[id][..], &number(content.len()), content].concat()
}

/// A module with one function of 40 instructions and debug information.
fn module(debug: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let body = [&[0][..], &[1; 40], &[0x0b]].concat();
    let code = [&[1][..], &number(body.len()), &body].concat();
    let mut module = b"\0asm\x01\0\0\0".to_vec();
    module.extend(section(1, &[1, 0x60, 0, 0]));
    module.extend(section(3, &[1, 0]));
    module.extend(section(10, &code));
    for (name, data) in debug {
        module.extend(section(0, &[&number(name.len())[..], name.as_bytes(), data].concat()));
    }
    module
}

fn with_length(content: &[u8]) -> Vec<u8> {
    [&(content.len() as u32).to_le_bytes()[..], content].concat()
}

/// The start of a unit of DWARF 4 with addresses of four bytes.
const UNIT: [u8; 8] = [4, 0, 0, 0, 0, 0, 4, 1];

/// A function from the second instruction on. Its entry has the number 2 and
/// needs [`FUNCTION`].
fn function() -> Vec<u8> {
    [&[2, 2, 0, 0, 0][..], &41_u32.to_le_bytes()].concat()
}

/// The unit and the function
const FUNCTION: &[u8] = b"\x01\x11\x01\0\0\x02\x2e\x01\x11\x01\x12\x06\0\0";
/// 3 is a variable, 4 a number, 5 a structure, 6 a field with entries below it
/// and 7 an entry without anything.
const TYPES: &[u8] = b"\x03\x34\0\x03\x08\x02\x18\x49\x13\0\0\x04\x24\0\x0b\x0b\x3e\x0b\0\0\
\x05\x13\x01\x0b\x0b\0\0\x06\x0d\x01\x49\x13\0\0\x07\x34\0\0\0";

/// The place of the next entry. It is counted from the length of the unit.
fn place(unit: &[u8]) -> [u8; 4] {
    (unit.len() as u32 + 4).to_le_bytes()
}

/// The values of the variables of the function
fn values(module: &[u8], memory: &'static [u8]) -> Vec<String> {
    let symbols = Symbols::new(module).unwrap().unwrap();
    let frame = symbols.frames(21).remove(0);
    let all = symbols.variables(21, &frame, &Bytes(memory));
    all.iter().map(|variable| format!("{} = {}", variable.name, variable.value)).collect()
}

/// Reads a module and asks for everything at one address.
fn read(module: &[u8]) {
    let start = Instant::now();
    if let Ok(Some(symbols)) = Symbols::new(module) {
        for frame in symbols.frames(21) {
            let _ = symbols.variables(21, &frame, &Bytes(&[]));
            let _ = symbols.function_lines(21, &frame);
        }
    }
    assert!(start.elapsed() < Duration::from_secs(20), "it took {:?}", start.elapsed());
}

#[test]
fn many_units_share_a_table_of_folders() {
    let mut header = vec![1, 1, 1, 0xfb, 14, 13, 0, 1, 1, 1, 1, 0, 0, 0, 1, 0, 0, 1];
    header.extend(b"a\0".repeat(100_000));
    header.extend([0, 0]);
    let line = with_length(&[&[4, 0][..], &with_length(&header)].concat());
    let unit = with_length(&[&UNIT[..], &[0; 4]].concat());
    let module = module(&[
        (".debug_info", unit.repeat(300)),
        (".debug_abbrev", b"\x01\x11\0\x10\x17\0\0\0".to_vec()),
        (".debug_line", line),
    ]);
    read(&module);
    // The limit for the memory ends it.
    assert!(matches!(Symbols::new(&module), Err(SymbolError::TooLarge)));
}

#[test]
fn many_calls_share_a_list_of_ranges() {
    let calls = 30_000;
    let unit = [&UNIT[..], &function(), &[3, 0, 0, 0, 0].repeat(calls), &[0, 0]].concat();
    let ranges = (0..200_000_u32).flat_map(|index| [20 + index % 7, 21 + index % 7]).chain([0, 0]);
    let abbreviations = b"\x01\x11\x01\0\0\x02\x2e\x01\x11\x01\x12\x06\0\0\x03\x1d\0\x55\x17\0\0\0";
    read(&module(&[
        (".debug_info", with_length(&unit)),
        (".debug_abbrev", abbreviations.to_vec()),
        (".debug_ranges", ranges.flat_map(u32::to_le_bytes).collect()),
    ]));
}

#[test]
fn many_variables_share_a_type_with_many_entries() {
    let mut unit = UNIT.to_vec();
    let ty = place(&unit);
    unit.extend([&[5, 4, 6][..], &ty, &vec![7; 1_000_000], &[0, 0]].concat());
    unit.extend(function());
    unit.extend([&b"\x03x\0\x05\x03\0\0\0\0"[..], &ty].concat().repeat(1_000));
    unit.extend([0, 0]);
    read(&module(&[
        (".debug_info", with_length(&unit)),
        (".debug_abbrev", [FUNCTION, TYPES, &[0]].concat()),
    ]));
}

#[test]
fn many_entries_share_a_long_list_of_attributes() {
    let unit = [&UNIT[..], &[2; 300_000], &[0]].concat();
    // Each says that the entry is no declaration, which takes no space there.
    let long = [&[2, 0x34, 0][..], &[0x3c, 0x19].repeat(30_000), &[0, 0, 0]].concat();
    let module = module(&[
        (".debug_info", with_length(&unit)),
        (".debug_abbrev", [&b"\x01\x11\x01\0\0"[..], &long].concat()),
    ]);
    read(&module);
    assert!(matches!(Symbols::new(&module), Err(SymbolError::TooLarge)));
}

/// The name of the last of 1,500 numbers
#[test]
fn an_enumeration_with_many_names() {
    let mut unit = UNIT.to_vec();
    let ty = place(&unit);
    unit.extend([5, 2]);
    for number in 0..1_500_u16 {
        unit.push(6);
        unit.extend(format!("N{number}\0").bytes());
        unit.extend(number.to_le_bytes());
    }
    unit.push(0);
    unit.extend(function());
    unit.extend([&b"\x03x\0\x05\x03\0\0\0\0"[..], &ty, &[0, 0]].concat());
    let kinds =
        b"\x03\x34\0\x03\x08\x02\x18\x49\x13\0\0\x05\x04\x01\x0b\x0b\0\0\x06\x28\0\x03\x08\x1c\x05\0\0\0";
    let module =
        module(&[(".debug_info", with_length(&unit)), (".debug_abbrev", [FUNCTION, kinds].concat())]);
    assert_eq!(values(&module, &[0xdb, 5]), ["x = N1499"]);
}

#[test]
fn many_variables_share_a_long_expression() {
    let mut unit = UNIT.to_vec();
    let ty = place(&unit);
    unit.extend([4, 4, 7]);
    unit.extend(function());
    unit.extend([&b"\x03x\0\0\0\0\0"[..], &ty].concat().repeat(9_000));
    unit.extend([0, 0]);
    // An address and then operations that do nothing
    let expression = [&[3, 0, 0, 0, 0][..], &[0x96; 60_000]].concat();
    let list = [&[0, 0, 0, 0, 41, 0, 0, 0][..], &60_005_u16.to_le_bytes(), &expression, &[0; 8]].concat();
    let kinds = b"\x03\x34\0\x03\x08\x02\x17\x49\x13\0\0\x04\x24\0\x0b\x0b\x3e\x0b\0\0\0";
    read(&module(&[
        (".debug_info", with_length(&unit)),
        (".debug_abbrev", [FUNCTION, kinds].concat()),
        (".debug_loc", list),
    ]));
}
