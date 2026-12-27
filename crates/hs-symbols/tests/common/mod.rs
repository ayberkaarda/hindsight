//! Builds modules with debug information that no compiler writes.

#![allow(dead_code, clippy::unwrap_used, reason = "no test file uses everything")]

use std::ops::Range;

use hs_symbols::{Machine, Symbols, Written};

/// A machine with this memory. Local 3 is the frame at address 8 and local 1
/// has the number 1, the others do not exist.
pub struct Bytes(pub &'static [u8]);

impl Machine for Bytes {
    fn local(&self, index: u32) -> Option<u64> {
        [None, Some(1), None, Some(8)].get(index as usize).copied().flatten()
    }

    fn global(&self, _index: u32) -> Option<u64> {
        None
    }

    fn memory(&self, address: u32, length: u32) -> Option<&[u8]> {
        self.0.get(address as usize..)?.get(..length as usize)
    }

    fn written(&self, local: u32, _range: Range<u32>) -> Written {
        [Written::Never, Written::Always][usize::from(local == 3)]
    }

    fn stored(&self, _base: u32, _bytes: Range<i64>, _range: Range<u32>) -> Written {
        Written::Always
    }

    fn is_parameter(&self, _local: u32) -> bool {
        false
    }
}

pub fn number(mut value: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    while value > 127 {
        bytes.push(value as u8 | 128);
        value >>= 7;
    }
    bytes.push(value as u8);
    bytes
}

pub fn section(id: u8, content: &[u8]) -> Vec<u8> {
    [&[id][..], &number(content.len()), content].concat()
}

/// A module with one function of 40 instructions and debug information.
pub fn module(debug: &[(&str, Vec<u8>)]) -> Vec<u8> {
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

pub fn with_length(content: &[u8]) -> Vec<u8> {
    [&(content.len() as u32).to_le_bytes()[..], content].concat()
}

/// The start of a unit of DWARF 4 with addresses of four bytes.
pub const UNIT: [u8; 8] = [4, 0, 0, 0, 0, 0, 4, 1];

/// A function from the second instruction on. Its entry has the number 2 and
/// needs [`FUNCTION`].
pub fn function() -> Vec<u8> {
    [&[2, 2, 0, 0, 0][..], &41_u32.to_le_bytes()].concat()
}

/// The unit and the function
pub const FUNCTION: &[u8] = b"\x01\x11\x01\0\0\x02\x2e\x01\x11\x01\x12\x06\0\0";
/// 3 is a variable, 4 a number, 5 a structure, 6 a field with entries below it
/// and 7 an entry without anything.
pub const TYPES: &[u8] = b"\x03\x34\0\x03\x08\x02\x18\x49\x13\0\0\x04\x24\0\x0b\x0b\x3e\x0b\0\0\
\x05\x13\x01\x0b\x0b\0\0\x06\x0d\x01\x49\x13\0\0\x07\x34\0\0\0";

/// The place of the next entry. It is counted from the length of the unit.
pub fn place(unit: &[u8]) -> [u8; 4] {
    (unit.len() as u32 + 4).to_le_bytes()
}

/// The values of the variables of the function
pub fn values(module: &[u8], memory: &'static [u8]) -> Vec<String> {
    let symbols = Symbols::new(module).unwrap().unwrap();
    let frame = symbols.frames(21).remove(0);
    let all = symbols.variables(21, &frame, &Bytes(memory));
    all.iter().map(|variable| format!("{} = {}", variable.name, variable.value)).collect()
}
