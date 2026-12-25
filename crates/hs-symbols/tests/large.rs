//! Small files can describe huge tables. Reading them must stay fast.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use std::ops::Range;
use std::time::{Duration, Instant};

use hs_symbols::{Machine, SymbolError, Symbols, Written};

struct Nothing;

impl Machine for Nothing {
    fn local(&self, _index: u32) -> Option<u64> {
        None
    }

    fn global(&self, _index: u32) -> Option<u64> {
        None
    }

    fn memory(&self, _address: u32, _length: u32) -> Option<&[u8]> {
        None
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

/// Reads a module and asks for everything at one address.
fn read(module: &[u8]) {
    let start = Instant::now();
    if let Ok(Some(symbols)) = Symbols::new(module) {
        for frame in symbols.frames(21) {
            let _ = symbols.variables(21, &frame, &Nothing);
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
    let function = [&[2, 2, 0, 0, 0][..], &41_u32.to_le_bytes()].concat();
    let unit = [&UNIT[..], &function, &[3, 0, 0, 0, 0].repeat(calls), &[0, 0]].concat();
    let ranges = (0..200_000_u32).flat_map(|index| [20 + index % 7, 21 + index % 7]).chain([0, 0]);
    let abbreviations = b"\x01\x11\x01\0\0\x02\x2e\x01\x11\x01\x12\x06\0\0\x03\x1d\0\x55\x17\0\0\0";
    read(&module(&[
        (".debug_info", with_length(&unit)),
        (".debug_abbrev", abbreviations.to_vec()),
        (".debug_ranges", ranges.flat_map(u32::to_le_bytes).collect()),
    ]));
}
