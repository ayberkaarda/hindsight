//! Any file as a module with debug information. Reading every function, line
//! and variable must end with a value or an error.

#![no_main]

use std::ops::Range;

use hs_symbols::{Machine, Symbols, Written};
use libfuzzer_sys::fuzz_target;

/// The module is also the memory, so pointers lead to bytes of the input.
struct Memory<'a>(&'a [u8]);

impl Machine for Memory<'_> {
    fn local(&self, index: u32) -> Option<u64> {
        (index < 10).then_some(u64::from(index) * 64)
    }

    fn global(&self, _index: u32) -> Option<u64> {
        Some(512)
    }

    fn memory(&self, address: u32, length: u32) -> Option<&[u8]> {
        self.0.get(address as usize..)?.get(..length as usize)
    }

    fn written(&self, local: u32, _range: Range<u32>) -> Written {
        [Written::Always, Written::Never, Written::Perhaps][local as usize % 3]
    }

    fn stored(&self, _base: u32, bytes: Range<i64>, _range: Range<u32>) -> Written {
        [Written::Always, Written::Never][bytes.start as usize % 2]
    }

    fn is_parameter(&self, local: u32) -> bool {
        local < 2
    }
}

fuzz_target!(|bytes: &[u8]| {
    let Ok(Some(symbols)) = Symbols::new(bytes) else { return };
    let machine = Memory(bytes);
    for address in (0..bytes.len() as u32).step_by(bytes.len() / 16 + 1) {
        for frame in symbols.frames(address) {
            for variable in symbols.variables(address, &frame, &machine) {
                let _ = variable.value.to_string();
                let path = format!("{}->next[1]", variable.name);
                let _ = symbols.follow(&path, address, Some(&frame), &machine);
            }
            let _ = symbols.function_lines(address, &frame);
        }
        if let Some(line) = symbols.line(address) {
            let _ = (symbols.file(line.file), symbols.line_code(line.file, line.line));
        }
    }
});
