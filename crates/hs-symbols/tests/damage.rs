//! Damaged debug information must end with a value or an error.
//! `just guests` compiles the programs. `DAMAGE_ROUNDS` sets the number of
//! damaged copies of each, `DAMAGE_SEED` other damage.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a test stops at the first surprise")]

use std::ops::Range;
use std::path::Path;
use std::time::{Duration, Instant};

use hs_symbols::{Machine, Symbols, Written};
use wasmparser::{Parser, Payload};

struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize) % end
    }
}

/// A machine in which every pointer leads to another one.
struct Loop(Vec<u8>);

impl Machine for Loop {
    fn local(&self, index: u32) -> Option<u64> {
        (index < 10).then_some(u64::from(index) * 8)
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

/// Asks everything about some places in the code.
fn look(symbols: &Symbols, machine: &Loop, random: &mut Random, code: usize) {
    for _ in 0..4 {
        let address = random.below(code) as u32;
        for frame in symbols.frames(address) {
            for variable in symbols.variables(address, &frame, machine) {
                let _ = variable.value.to_string();
                let paths = ["", "[1]", "->next", ".title[3]", "->shapes[0].0"];
                let path = format!("{}{}", variable.name, paths[random.below(paths.len())]);
                let _ = symbols.follow(&path, address, Some(&frame), machine);
            }
            let _ = symbols.function_lines(address, &frame);
        }
        if let Some(line) = symbols.line(address) {
            assert!(!symbols.file(line.file).is_empty() || line.line > 0);
            let _ = (symbols.line_code(line.file, line.line), symbols.near_lines(line.file, line.line));
        }
    }
}

#[test]
fn damaged_information() {
    let rounds = std::env::var("DAMAGE_ROUNDS").map_or(40, |rounds| rounds.parse().unwrap());
    let seed = std::env::var("DAMAGE_SEED").map_or(0x5eed, |seed| seed.parse().unwrap());
    let machine =
        Loop((0..=u16::MAX).flat_map(|index| (u32::from(index) * 4 % 60_000).to_le_bytes()).collect());
    let mut random = Random(seed);
    for path in ["O0/shapes.wasm", "O2/shapes.wasm", "O2/ledger.wasm"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../guests/c/build").join(path);
        assert!(path.exists(), "{} is missing, run `just guests`", path.display());
        let module = std::fs::read(&path).unwrap();
        let mut sections = Vec::new();
        let mut code = 0;
        for payload in Parser::new(0).parse_all(&module) {
            match payload.unwrap() {
                Payload::CustomSection(section) if section.name().starts_with(".debug_") => {
                    let start = section.data_offset() as usize;
                    sections.push(start..start + section.data().len());
                }
                Payload::CodeSectionStart { size, .. } => code = size as usize,
                _ => {}
            }
        }
        look(&Symbols::new(&module).unwrap().unwrap(), &machine, &mut random, code);
        let mut readable = 0;
        for round in 0..rounds {
            let mut copy = module.clone();
            for _ in 0..=random.below(8) {
                let section = sections[random.below(sections.len())].clone();
                let place = section.start + random.below(section.len());
                let new = match random.below(4) {
                    0 => 0,
                    1 => 0xff,
                    2 => copy[section.start + random.below(section.len())],
                    _ => random.below(256) as u8,
                };
                let end = section.end.min(place + 1 + random.below(3));
                copy[place..end].fill(new);
            }
            let start = Instant::now();
            if let Ok(Some(symbols)) = Symbols::new(&copy) {
                readable += 1;
                look(&symbols, &machine, &mut random, code);
            }
            assert!(start.elapsed() < Duration::from_secs(20), "round {round} takes too long");
        }
        assert!(readable * 4 > rounds, "only {readable} of {rounds} damaged copies could be opened");
    }
}
