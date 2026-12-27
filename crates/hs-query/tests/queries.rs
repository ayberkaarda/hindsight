//! Compares every kind of query with a slow and independent answer.
//!
//! The slow way executes one instruction at a time and never looks at it.
//! Before each one it replaces the memory, the globals and the locals by
//! three different patterns. What keeps none of its patterns was written,
//! also if the program wrote the value that was there before.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a test stops at the first surprise")]

use std::collections::BTreeSet;
use std::fmt::Write;
use std::fs::File;

use hs_query::{Cancel, Keep, QueryError, Timeline, Watch, frames};
use hs_record::{Guest, Host, Meta, Options, Recording, Replay, Reply, Spacing, record};
use hs_vm::{Limits, WASM_PAGE};

struct Random(u64);

impl Random {
    fn below(&mut self, end: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) % end
    }
}

/// Writes random functions. Every set value ends with the addition of an odd
/// number and all other constants are even, so no assignment keeps the value
/// by its form. Addresses are masked, so that a pattern in a local cannot
/// change where an instruction writes.
struct Program {
    random: Random,
    text: String,
}

const FUNCTIONS: u64 = 4;

impl Program {
    fn value(&mut self, deep: u32) -> String {
        match self.random.below(if deep == 0 { 3 } else { 7 }) {
            0 => format!("(i32.const {})", self.random.below(5000) * 2),
            1 | 2 => format!("(local.get {})", self.random.below(5)),
            3 => "(global.get 0)".to_owned(),
            4 => format!("(i32.load {})", self.address(deep - 1)),
            _ => {
                let op = ["add", "sub", "mul", "xor"][self.random.below(4) as usize];
                format!("(i32.{op} {} {})", self.value(deep - 1), self.value(deep - 1))
            }
        }
    }

    fn address(&mut self, deep: u32) -> String {
        let mask = [0x3f, 0x1fff, 0x7fff][self.random.below(3) as usize];
        format!("(i32.and {} (i32.const {mask}))", self.value(deep))
    }

    fn odd(&mut self) -> String {
        format!("(i32.add {} (i32.const {}))", self.value(2), self.random.below(100) * 2 + 1)
    }

    fn statement(&mut self, function: u64, deep: u32) {
        let address = self.address(1);
        let line = match self.random.below(14) {
            0 | 1 => format!("(i32.store offset=3 {address} {})", self.value(2)),
            2 => format!("(i64.store {address} (i64.extend_i32_u {}))", self.value(1)),
            3 => format!("(i32.store8 {address} {})", self.value(1)),
            4 => format!(
                "(memory.fill {address} {} (i32.and {} (i32.const 31)))",
                self.value(1),
                self.value(1)
            ),
            5 => format!(
                "(memory.copy (i32.add {address} (i32.const 40000)) {address} (i32.and {} (i32.const 63)))",
                self.value(1)
            ),
            6 => format!("(memory.init $data {address} (i32.const 1) (i32.const 5))"),
            7 | 8 => format!("(local.set {} {})", self.random.below(5), self.odd()),
            9 => format!("(global.set 0 {})", self.odd()),
            10 => format!(
                "(global.set 1 (i64.add (global.get 1) (i64.const {})))",
                self.random.below(9) * 2 + 1
            ),
            11 if function + 1 < FUNCTIONS => {
                let next = function + 1 + self.random.below(FUNCTIONS - function - 1);
                let (first, second) = (self.value(1), self.value(1));
                if self.random.below(2) == 0 {
                    format!("(drop (call $f{next} {first} {second}))")
                } else {
                    format!("(drop (call_indirect (type $f) {first} {second} (i32.const {next})))")
                }
            }
            12 => format!("(drop (call $next {address}))"),
            13 if deep > 0 => {
                let counter = 5 + deep;
                let rounds = 2 + self.random.below(4);
                let _ = writeln!(self.text, "(local.set {counter} (i32.const {rounds})) (loop $l{deep}");
                for _ in 0..3 {
                    self.statement(function, deep - 1);
                }
                format!(
                    "(br_if $l{deep} (local.tee {counter} (i32.sub (local.get {counter}) (i32.const 1)))))"
                )
            }
            _ => "(drop (memory.grow (i32.const 0)))".to_owned(),
        };
        self.text.push_str(&line);
        self.text.push('\n');
    }

    fn write(seed: u64) -> String {
        let random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let head = r#"(module (import "host" "next" (func $next (param i32) (result i32)))
            (import "host" "exit" (func $exit (param i32)))
            (type $f (func (param i32 i32) (result i32)))
            (memory 1 2) (data $data "0123456789")
            (global (mut i32) (i32.const 2)) (global (mut i64) (i64.const 4))
            (table funcref (elem $f0 $f1 $f2 $f3))"#;
        let mut program = Self { random, text: head.to_owned() };
        for function in 0..FUNCTIONS {
            let _ = writeln!(program.text, "(func $f{function} (type $f) (local i32 i32 i32 i32 i32 i32)");
            for _ in 0..9 {
                program.statement(function, 2);
            }
            let result = program.odd();
            let _ = writeln!(program.text, "{result})");
        }
        // A function that calls itself, a start function that grows the memory
        // and has locals of its own, and three ways to end.
        let end = ["", "unreachable", "(call $exit (i32.const 3))"][seed as usize % 3];
        let _ = writeln!(
            program.text,
            r#"(func $down (param i32) (result i32) (local i32)
                (local.set 1 (i32.add (local.get 0) (i32.const 1)))
                (if (local.get 0) (then
                    (local.set 0 (i32.add (call $down (i32.shr_u (local.get 0) (i32.const 1))) (i32.const 1)))))
                (i32.store offset=65000 (i32.and (local.get 1) (i32.const 0xfff)) (local.get 0))
                (local.get 1))
            (start $prepare)
            (func $prepare (local i32 i32)
                (drop (memory.grow (i32.const 1)))
                (local.set 1 (i32.add (call $down (i32.const 200)) (i32.const 1)))
                (memory.fill (i32.const 131000) (i32.const 7) (i32.const 72)))
            (func (export "_start") (local i32 i32 i32 i32 i32 i32)
                (local.set 5 (i32.const 6))
                (loop $again
                    (local.set 1 (i32.add (call $f0 (local.get 1) (local.get 5)) (i32.const 1)))
                    (drop (call $down (local.get 5)))
                    (br_if $again (local.tee 5 (i32.sub (local.get 5) (i32.const 1)))))
                {end}))"#
        );
        program.text
    }
}

struct Numbers(Random);

impl Host for Numbers {
    fn call(&mut self, import: u32, arguments: &[u64], guest: &mut Guest<'_>) -> Reply {
        if import == 1 {
            return Reply::Exit(arguments[0] as u32);
        }
        // Sometimes two writes
        let address = arguments[0] as u32;
        guest.write(address, &(self.0.below(1000) as u32).to_le_bytes()).unwrap();
        if self.0.below(2) == 0 {
            guest.write(address + 5000, b"more").unwrap();
        }
        Reply::Results(vec![self.0.below(1000)])
    }
}

/// Records and opens a program. The file can be removed while it is open on
/// one system only, so the folder is returned, too.
///
/// With `cut` the last third of the file is missing.
fn recorded(text: &str, cut: bool) -> (tempfile::TempDir, Recording) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("test.hsr");
    let meta = Meta {
        name: "test".to_owned(),
        arguments: Vec::new(),
        environment: Vec::new(),
        directories: Vec::new(),
        limits: Limits { memory_pages: 2, table_entries: 10, stack_slots: 2_000, call_depth: 50 },
    };
    let options = Options { spacing: Spacing { least: 100, most: 300, per_page: 10 }, ..Options::default() };
    let module = wat::parse_str(text).unwrap();
    record(&module, &meta, &mut Numbers(Random(77)), File::create(&path).unwrap(), options).unwrap();
    if cut {
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(&path, &bytes[..bytes.len() * 2 / 3]).unwrap();
    }
    let recording = Recording::open(&path).unwrap();
    assert_eq!(recording.damage().is_some(), cut);
    (folder, recording)
}

/// What the slow way saw.
#[derive(Default)]
struct Seen {
    /// Position and depth before each instruction, and at the end
    places: Vec<(u32, usize)>,
    /// Tick, first byte, byte behind the last one
    memory: Vec<(u64, usize, usize)>,
    /// Tick and global
    globals: Vec<(u64, usize)>,
    /// Tick, call and local
    locals: Vec<(u64, usize, usize)>,
    /// For each tick the calls that are being executed, outermost first
    calls: Vec<Vec<usize>>,
}

const PATTERNS: [fn(usize) -> u8; 3] =
    [|address| address as u8, |address| (address >> 8) as u8, |address| !(address as u8)];

/// Executes the next instruction with a pattern in all variables. Returns
/// which bytes, globals and locals do not hold it afterwards.
fn disturbed(replay: &Replay<'_>, which: usize, bytes: &[u8]) -> (Vec<usize>, Vec<bool>, Vec<bool>) {
    let mut next = replay.clone();
    let all = frames(&next.program);
    let last = all.last().unwrap();
    let mut state = next.program.state();
    let value = |index: usize| 0x1234_5670 + 0x1111 * (which as u64 * 16 + index as u64);
    for index in 0..last.locals.len() {
        state.machine.stack[last.base as usize + index] = value(index);
    }
    for (index, global) in state.machine.globals.iter_mut().enumerate() {
        *global = value(index);
    }
    next.program.restore(&state).unwrap();
    let memory = next.program.machine.store.memory_mut(0).unwrap();
    let bytes = &bytes[..memory.bytes().len()];
    memory.write(0, bytes).unwrap();
    next.advance(replay.tick() + 1).unwrap();
    assert_eq!(next.tick(), replay.tick() + 1);

    let memory = next.program.machine.store.memory(0).unwrap().bytes();
    let mut changed_bytes = Vec::new();
    for (part, (now, before)) in memory.chunks(256).zip(bytes.chunks(256)).enumerate() {
        if now != before {
            let differs = |index: &usize| now[*index] != before[*index];
            changed_bytes.extend((0..now.len()).filter(differs).map(|index| part * 256 + index));
        }
    }
    let state = next.program.state().machine;
    let globals = state.globals.iter().enumerate().map(|(index, now)| *now != value(index)).collect();
    // After the start function, `_start` begins at the same depth.
    let after = frames(&next.program);
    let same = after.len() == all.len() && after.last().map(|one| one.function) == Some(last.function);
    let changed = |index| same && state.stack[last.base as usize + index] != value(index);
    (changed_bytes, globals, (0..last.locals.len()).map(changed).collect())
}

fn watch_slowly(recording: &Recording) -> Seen {
    let mut seen = Seen::default();
    let mut replay = Replay::new(recording);
    let patterns = PATTERNS.map(|pattern| (0..2 * WASM_PAGE).map(pattern).collect::<Vec<u8>>());
    let mut calls = vec![0];
    let mut next_call = 1;
    for tick in 0..recording.end() {
        let before = frames(&replay.program);
        seen.places.push((replay.program.machine.pc(), before.len()));
        seen.calls.push(calls.clone());
        let runs = [0, 1, 2].map(|which| disturbed(&replay, which, &patterns[which]));
        let written: BTreeSet<usize> = runs.iter().flat_map(|(memory, _, _)| memory).copied().collect();
        for address in written {
            match seen.memory.last_mut() {
                Some((found, _, end)) if (*found, *end) == (tick, address) => *end += 1,
                _ => seen.memory.push((tick, address, address + 1)),
            }
        }
        for index in 0..2 {
            if runs.iter().any(|(_, globals, _)| globals[index]) {
                seen.globals.push((tick, index));
            }
        }
        for index in 0..before.last().unwrap().locals.len() {
            if runs.iter().any(|(_, _, locals)| locals[index]) {
                seen.locals.push((tick, *calls.last().unwrap(), index));
            }
        }

        replay.advance(tick + 1).unwrap();
        let after = frames(&replay.program);
        if after.len() > before.len() {
            calls.push(next_call);
            next_call += 1;
            let parameters = 0..usize::from(after.last().unwrap().parameters);
            seen.locals.extend(parameters.map(|index| (tick, *calls.last().unwrap(), index)));
        } else if after.len() < before.len() {
            calls.pop();
        } else if after.last().unwrap().function != before.last().unwrap().function {
            calls = vec![next_call];
            next_call += 1;
        } else {
            // The first instruction of a function creates the other locals.
            let (old, new) = (before.last().unwrap().locals.len(), after.last().unwrap().locals.len());
            seen.locals.extend((old..new).map(|index| (tick, *calls.last().unwrap(), index)));
        }
    }
    seen.places.push((replay.program.machine.pc(), replay.program.machine.depth()));
    seen.calls.push(calls);
    seen
}

/// Compares both directions with the ticks at which something happened.
fn compare(timeline: &mut Timeline<'_>, watch: &Watch, tick: u64, all: &[u64]) {
    let cancel = Cancel::default();
    let last = all.iter().rev().find(|found| **found < tick).copied();
    let first = all.iter().find(|found| **found >= tick).copied();
    let answers =
        (timeline.last(watch, tick, &cancel).unwrap(), timeline.first(watch, tick, &cancel).unwrap());
    assert_eq!((answers.0.tick, answers.1.tick), (last, first), "{watch:?} from tick {tick}");
}

fn check(seed: u64) -> [usize; 3] {
    let (_folder, recording) = recorded(&Program::write(seed), seed.is_multiple_of(4));
    let seen = watch_slowly(&recording);
    // Keeps states every few ticks, and few of them
    let one = Replay::new(&recording).size();
    let keep = Keep { stride: 64, near: 20, loading: seed % 2 * 50, bytes: one * 9 };
    let mut timeline = Timeline::with_keep(&recording, keep);
    let mut random = Random(seed + 1);
    let end = recording.end();
    for round in 0..60 {
        let tick = random.below(end + 1);
        let length = [0, 1, 4, 300, 5000][random.below(5) as usize];
        let start = match round % 4 {
            // A place that is written, and any other
            0 if !seen.memory.is_empty() => {
                seen.memory[random.below(seen.memory.len() as u64) as usize].1 as u64
            }
            1 => random.below(100),
            // Only the end of the range is written, often on another page.
            2 if !seen.memory.is_empty() => {
                let first = seen.memory[random.below(seen.memory.len() as u64) as usize].1 as u64;
                (first + 1).saturating_sub(length)
            }
            _ => random.below(2 * WASM_PAGE as u64),
        };
        let writes: Vec<u64> = seen
            .memory
            .iter()
            .filter(|(_, first, last)| length > 0 && (*first as u64) < start + length && start < *last as u64)
            .map(|(tick, _, _)| *tick)
            .collect();
        let watch = Watch::Memory { memory: 0, start: start as u32, length: length as u32 };
        compare(&mut timeline, &watch, tick, &writes);

        let global = random.below(2) as usize;
        let sets: Vec<u64> =
            seen.globals.iter().filter(|(_, index)| *index == global).map(|(tick, _)| *tick).collect();
        compare(&mut timeline, &Watch::Global(global as u32), tick, &sets);

        let all_ticks = || seen.places.iter().enumerate().map(|(tick, place)| (tick as u64, *place));
        // The last state is often asked for: no instruction follows it.
        let some = if round % 4 == 0 { end } else { random.below(end) };
        let pcs = [seen.places[some as usize].0, seen.places[random.below(end) as usize].0];
        let mut pcs = pcs.to_vec();
        pcs.sort_unstable();
        // The function has returned at the end, so there is no position.
        let hits: Vec<u64> = all_ticks()
            .filter(|(_, (pc, depth))| *depth > 0 && pcs.contains(pc))
            .map(|(tick, _)| tick)
            .collect();
        compare(&mut timeline, &Watch::Code(pcs), tick, &hits);

        let most = random.below(4) as usize;
        let hits: Vec<u64> = all_ticks()
            .filter(|(_, (_, depth))| *depth > 0 && *depth <= most)
            .map(|(tick, _)| tick)
            .collect();
        compare(&mut timeline, &Watch::Depth(most as u32), tick, &hits);

        timeline.seek(tick, &Cancel::default()).unwrap();
        let places = frames(&timeline.state().program);
        if places.is_empty() {
            continue;
        }
        let frame = random.below(places.len() as u64) as usize;
        let call = seen.calls[tick as usize][frame];
        for index in 0..places[frame].locals.len() {
            let writes: Vec<u64> = seen
                .locals
                .iter()
                .filter(|(_, of, local)| (*of, *local) == (call, index))
                .map(|(tick, _, _)| *tick)
                .collect();
            let parameter = index < usize::from(places[frame].parameters);
            let watch = Watch::Local { frame: frame as u32, index: index as u16, parameter };
            compare(&mut timeline, &watch, tick, &writes);
        }
    }
    [seen.memory.len(), seen.globals.len(), recording.len()]
}

#[test]
fn fast_queries_agree_with_the_slow_way() {
    let workers: Vec<_> = (1..=12).map(|seed| std::thread::spawn(move || check(seed))).collect();
    let mut sums = [0; 3];
    for worker in workers {
        for (sum, count) in sums.iter_mut().zip(worker.join().unwrap()) {
            *sum += count;
        }
    }
    assert!(sums.iter().all(|sum| *sum > 100), "the programs do too little: {sums:?}");
}

#[test]
fn seeking_does_not_depend_on_the_way() {
    let (_folder, recording) = recorded(&Program::write(3), false);
    let one = Replay::new(&recording).size();
    let keep = Keep { stride: 64, near: 20, loading: 0, bytes: one * 9 };
    let mut timeline = Timeline::with_keep(&recording, keep);
    let mut random = Random(5);
    let cancel = Cancel::default();
    for _ in 0..200 {
        let tick = random.below(recording.end() + 1);
        let replay = timeline.seek(tick, &cancel).unwrap();
        let mut direct = Replay::new(&recording);
        direct.advance(tick).unwrap();
        assert_eq!(replay.program.state(), direct.program.state());
        let bytes = |replay: &Replay<'_>| replay.program.machine.store.memory(0).unwrap().bytes().to_vec();
        assert!(bytes(replay) == bytes(&direct), "the memory at tick {tick} differs");
        assert_eq!(timeline.tick(), tick);
    }
}

#[test]
fn wrong_and_cancelled_questions() {
    let (_folder, recording) = recorded(&Program::write(4), false);
    let mut timeline = Timeline::new(&recording);
    let cancel = Cancel::default();
    let behind = recording.end() + 1;
    let watch = Watch::Global(0);
    timeline.seek(50, &cancel).unwrap();
    assert!(matches!(timeline.seek(behind, &cancel), Err(QueryError::OutOfRange { .. })));
    assert!(matches!(timeline.last(&watch, behind, &cancel), Err(QueryError::OutOfRange { .. })));
    assert!(matches!(timeline.first(&watch, u64::MAX, &cancel), Err(QueryError::OutOfRange { .. })));
    // Nothing outside of the memory, the globals or the code can be found.
    for watch in [
        Watch::Memory { memory: 0, start: u32::MAX, length: u32::MAX },
        Watch::Memory { memory: 5, start: 0, length: 8 },
        Watch::Global(9),
        Watch::Code(vec![u32::MAX]),
    ] {
        assert_eq!(timeline.last(&watch, recording.end(), &cancel).unwrap().tick, None);
    }
    cancel.cancel();
    assert!(matches!(timeline.last(&watch, 90, &cancel), Err(QueryError::Cancelled)));
    assert!(matches!(timeline.seek(90, &cancel), Err(QueryError::Cancelled)));
    assert_eq!(timeline.tick(), 50);
}

#[test]
fn counts_do_not_depend_on_the_threads() {
    let (_folder, recording) = recorded(&Program::write(5), false);
    let timeline = Timeline::new(&recording);
    let watch = Watch::Memory { memory: 0, start: 131_000, length: 4 };
    let cancel = Cancel::default();
    let first = timeline.last(&watch, recording.end(), &cancel).unwrap();
    assert!(first.tick.is_some() && first.skipped > 0, "{first:?}");
    for _ in 0..100 {
        assert_eq!(timeline.last(&watch, recording.end(), &cancel).unwrap(), first);
        let depth = timeline.last(&Watch::Depth(1), recording.end(), &cancel).unwrap();
        assert_eq!((depth.skipped, !depth.replayed.is_empty()), (0, true));
    }
}

/// The functions of a state, told by a program that knows them.
#[test]
fn functions_and_their_locals() {
    let text = r#"(module (memory 1)
        (func $inner (param i32 i64) (local i32)
            (local.set 2 (i32.const 9)) (i32.store (i32.const 0) (local.get 2)))
        (func $outer (param i32) (local i32 i32)
            (local.set 2 (i32.const 5))
            (call $inner (i32.const 7) (i64.const 8)))
        (func (export "_start") (local i32) (local.set 0 (i32.const 3)) (call $outer (i32.const 4))))"#;
    let (_folder, recording) = recorded(text, false);
    let mut timeline = Timeline::new(&recording);
    let cancel = Cancel::default();
    let watch = Watch::Memory { memory: 0, start: 0, length: 1 };
    let store = timeline.last(&watch, recording.end(), &cancel).unwrap().tick.unwrap();
    let all = frames(&timeline.seek(store, &cancel).unwrap().program);
    let all: Vec<_> = all.iter().map(|one| (one.function, one.parameters, one.locals.clone())).collect();
    assert_eq!(all, [(2, 0, vec![3]), (1, 1, vec![4, 0, 5]), (0, 2, vec![7, 8, 9])]);
}

/// The slow way cannot see these writes, because they keep every pattern.
#[test]
fn a_local_that_is_written_to_itself_is_found() {
    let text = r#"(module (memory 1) (func (export "_start") (local i32 i32)
        (local.set 0 (i32.const 7))
        (local.set 0 (local.get 0))
        (local.set 1 (local.tee 0 (local.get 0)))))"#;
    let (_folder, recording) = recorded(text, false);
    let mut timeline = Timeline::new(&recording);
    let cancel = Cancel::default();
    let watch = Watch::Local { frame: 0, index: 0, parameter: false };
    let mut writes = Vec::new();
    // The function has returned at the very end.
    let mut before = recording.end() - 1;
    timeline.seek(before, &cancel).unwrap();
    while let Some(tick) = timeline.last(&watch, before, &cancel).unwrap().tick {
        writes.push(tick);
        before = tick;
    }
    // enter, the constant, itself, itself again
    assert_eq!(writes, [3, 2, 1, 0]);
}
