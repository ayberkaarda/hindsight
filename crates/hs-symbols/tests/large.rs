//! Small files can describe huge tables. Reading them must stay fast.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

mod common;

use std::time::{Duration, Instant};

use common::{Bytes, FUNCTION, TYPES, UNIT, function, module, place, values, with_length};
use hs_symbols::{SymbolError, Symbols};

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
