//! Debug information as versions before 4 describe it.

mod common;

use common::{UNIT, function, module, place, values, with_length};

/// The unit; a function with a frame; 3 a variable; 4 a number; 5 a structure
/// and 6 a bit field
const KINDS: &[u8] = b"\x01\x11\x01\0\0\
\x02\x2e\x01\x11\x01\x12\x06\x40\x0a\0\0\
\x03\x34\0\x03\x08\x02\x0a\x49\x13\0\0\
\x04\x24\0\x0b\x0b\x3e\x0b\0\0\
\x05\x13\x01\x0b\x0b\0\0\
\x06\x0d\0\x03\x08\x49\x13\x38\x0b\x0c\x0d\x0d\x0b\x0b\x0b\0\0\0";

const UNSIGNED: [u8; 3] = [4, 4, 7];

/// A unit of a version with types, and a function with one variable for each
/// type and expression
fn unit(version: u8, types: &[u8], variables: &[([u8; 4], &[u8])]) -> Vec<u8> {
    let mut unit = UNIT.to_vec();
    unit[0] = version;
    unit.extend(types);
    unit.extend(function());
    // The frame is in local 3.
    let frame: &[u8] = if version < 4 { &[0xed, 0, 3] } else { &[0xed, 0, 3, 0x9f] };
    unit.push(frame.len() as u8);
    unit.extend(frame);
    for (ty, expression) in variables {
        unit.extend([&b"\x03x\0"[..], &[expression.len() as u8], expression, ty].concat());
    }
    unit.extend([0, 0]);
    module(&[(".debug_info", with_length(&unit)), (".debug_abbrev", KINDS.to_vec())])
}

/// Before version 4 an expression looks the same if it gives the address of a
/// variable or its value.
#[test]
fn only_places_that_are_certain() {
    let memory = &[1, 0, 0, 0, 42, 0, 0, 0, 7, 0, 0, 0, 43, 0, 0, 0];
    let number = place(&UNIT);
    let unknown = "x = <the debug information is not supported here>";
    let expressions: [(&[u8], &str, &str); 6] = [
        // Counted from the frame
        (&[0x91, 4], "x = 43", "x = 43"),
        // An address
        (&[3, 4, 0, 0, 0], "x = 42", "x = 42"),
        // A local
        (&[0xed, 0, 1], unknown, "x = 704643072"),
        // A local and a number
        (&[0xed, 0, 3, 0x23, 4], unknown, "x = 43"),
        // The number 4
        (&[0x34], unknown, "x = 42"),
        // The address at the start of the frame
        (&[0x91, 0, 6], unknown, "x = 1792"),
    ];
    for (expression, old, new) in expressions {
        for (version, expected) in [(2, old), (3, old), (4, new)] {
            let module = unit(version, &UNSIGNED, &[(number, expression)]);
            assert_eq!(values(&module, memory), [expected], "version {version}: {expression:x?}");
        }
    }
}

/// The number of the first bit is counted from the highest bit of the unit.
#[test]
fn bit_fields() {
    let number = place(&UNIT);
    let mut types = UNSIGNED.to_vec();
    let ty = place(&[&UNIT[..], &types].concat());
    types.extend([5, 8]);
    for (name, start, offset, bits, bytes) in [
        (b"a\0", 4, 28_i8, 4, 4),
        (b"b\0", 4, 24, 4, 4),
        // A packed field that ends behind its unit
        (b"c\0", 4, -2, 26, 4),
        // Before the start of the structure
        (b"d\0", 0, 30, 6, 4),
    ] {
        types.extend([&[6][..], name, &number, &[start, offset as u8 & 0x7f, bits, bytes]].concat());
    }
    types.push(0);
    let module = unit(3, &types, &[(ty, &[3, 0, 0, 0, 0])]);
    let memory = &[0, 0, 0, 0, 0xb7, 1, 0, 0, 1, 0, 0, 0];
    let missing = "<the debug information is not supported here>";
    assert_eq!(values(&module, memory), [format!("x = {{a: 7, b: 11, c: 16777217, d: {missing}}}")]);
}
