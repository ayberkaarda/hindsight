//! Compares the variables of the example programs with reviewed snapshots.
//! `just guests` compiles the programs.
//!
//! The programs exist without and with optimisation. With it a value can be
//! missing, but a value that is shown must be the right one, so the tests
//! also compare the two levels.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use hs_query::{Cancel, Scene, Timeline, Watch, frames, instructions};
use hs_record::{Meta, Options, Recording, Replay, record};
use hs_symbols::{Frame, Symbols, Value, Variable};
use hs_vm::{Limits, Module};
use hs_wasi::{Config, Wasi};
use tempfile::TempDir;

fn recorded(path: &str) -> (TempDir, Recording) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../guests").join(path);
    assert!(path.exists(), "{} is missing, run `just guests`", path.display());
    let bytes = std::fs::read(&path).unwrap();
    let module = Arc::new(Module::new(&bytes).unwrap());
    let config = Config { output: Box::new(std::io::sink()), ..Config::new("shapes") };
    let mut host = Wasi::new(&module, config).unwrap();
    let meta = Meta {
        name: "shapes".to_owned(),
        arguments: vec!["shapes".to_owned()],
        environment: Vec::new(),
        directories: Vec::new(),
        limits: Limits::default(),
    };
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("test.hsr");
    record(&bytes, &meta, &mut host, File::create(&file).unwrap(), Options::default()).unwrap();
    let recording = Recording::open(&file).unwrap();
    (folder, recording)
}

/// A variable at one of the stops: number of the stop, function, name and how
/// many outer variables have the same name.
type Key = (usize, String, String, usize);

struct Shown {
    text: String,
    variables: BTreeMap<Key, Variable>,
}

/// Everything about the functions of the source file at every call of
/// `checkpoint`.
fn shown(path: &str, source: &str) -> Shown {
    let (_folder, recording) = recorded(path);
    let module = recording.module();
    let symbols = Symbols::new(recording.module_bytes()).unwrap().unwrap();
    let is_checkpoint = |name: &str| name == "checkpoint" || name.ends_with("::checkpoint");
    let starts = module.functions().iter().map(|function| function.code.start);
    let start = starts
        .filter(|pc| {
            let frames = hs_query::address(module, *pc).map(|address| symbols.frames(address));
            frames.is_some_and(|frames| frames.last().is_some_and(|frame| is_checkpoint(&frame.name)))
        })
        .collect::<Vec<_>>();
    assert_eq!(start.len(), 1);
    let watch = Watch::Code(start);

    let mut timeline = Timeline::new(&recording);
    let (mut text, mut variables) = (String::new(), BTreeMap::new());
    let mut from = 0;
    for stop in 1.. {
        let Some(tick) = timeline.first(&watch, from, &Cancel::default()).unwrap().tick else { break };
        from = tick + 1;
        writeln!(text, "stop {stop}").unwrap();
        let program = &timeline.seek(tick, &Cancel::default()).unwrap().program;
        for position in frames(program).iter().rev() {
            let scene = Scene::new(program, position);
            let address = scene.address().unwrap();
            for frame in symbols.frames(address) {
                let Some(line) = frame.line else { continue };
                if !symbols.file(line.file).ends_with(source) {
                    continue;
                }
                let inlined = if frame.inlined { " (inlined)" } else { "" };
                writeln!(text, "  {} {source}:{}{inlined}", frame.name, line.line).unwrap();
                for variable in symbols.variables(address, &frame, &scene) {
                    let hidden = if variable.hidden { " (hidden)" } else { "" };
                    let doubt = variable.doubt.map(|doubt| format!(" ({doubt})")).unwrap_or_default();
                    let kind = if variable.parameter { "parameter " } else { "" };
                    let value = without_addresses(&variable.value.to_string());
                    let (name, ty) = (&variable.name, &variable.ty);
                    writeln!(text, "    {kind}{name}: {ty} = {value}{hidden}{doubt}").unwrap();
                    let mut key = (stop, frame.name.clone(), name.clone(), 0);
                    while variables.contains_key(&key) {
                        key.3 += 1;
                    }
                    variables.insert(key, variable);
                }
            }
        }
    }
    Shown { text, variables }
}

/// Addresses depend on the length of the folder names in the program.
fn without_addresses(text: &str) -> String {
    let mut parts = text.split("0x");
    let mut all = parts.next().unwrap().to_owned();
    for part in parts {
        all.push('@');
        all.push_str(part.trim_start_matches(|c: char| c.is_ascii_hexdigit()));
    }
    all
}

/// Whether two values are the same where both are known. Addresses can differ.
fn agree(one: &Value, other: &Value) -> bool {
    match (one, other) {
        (Value::Missing(_), _) | (_, Value::Missing(_)) => true,
        (Value::Pointer(_, Some(one)), Value::Pointer(_, Some(other))) => agree(one, other),
        (Value::Pointer(one, None), Value::Pointer(other, None)) => (*one == 0) == (*other == 0),
        (Value::Variant(a, one), Value::Variant(b, other)) => a == b && agree(one, other),
        (Value::Struct(one), Value::Struct(other)) => {
            one.len() == other.len()
                && one.iter().zip(other).all(|((a, one), (b, other))| a == b && agree(one, other))
        }
        (Value::List { items: one, length: a }, Value::List { items: other, length: b }) => {
            a == b && one.iter().zip(other).all(|(one, other)| agree(one, other))
        }
        (one, other) => one == other,
    }
}

fn compare(plain: &Shown, optimised: &Shown) {
    let mut both = 0;
    for (key, variable) in optimised.variables.iter().filter(|(_, one)| one.doubt.is_none()) {
        let Some(other) = plain.variables.get(key).filter(|other| other.doubt.is_none()) else { continue };
        assert!(agree(&variable.value, &other.value), "{key:?}: {} and {}", variable.value, other.value);
        both += usize::from(!matches!(variable.value, Value::Missing(_)));
    }
    assert!(both > 5, "only {both} variables are known at both levels");
}

/// Records a program at both levels and compares each with its snapshot and
/// with the other one.
fn check(name: &str, source: &str, plain: &str, optimised: &str) {
    let first = shown(plain, source);
    let second = shown(optimised, source);
    insta::assert_snapshot!(format!("{name}-plain"), first.text);
    insta::assert_snapshot!(format!("{name}-optimised"), second.text);
    compare(&first, &second);
}

#[test]
fn c() {
    check("c", "shapes.c", "c/build/O0/shapes.wasm", "c/build/O2/shapes.wasm");
}

#[test]
fn c_corners() {
    check("c-corners", "corners.c", "c/build/O0/corners.wasm", "c/build/O2/corners.wasm");
}

const RUST: &str = "rust/target/wasm32-wasip1";

#[test]
fn rust() {
    let paths = ["debug", "release"].map(|level| format!("{RUST}/{level}/shapes.wasm"));
    check("rust", "shapes.rs", &paths[0], &paths[1]);
}

#[test]
fn rust_corners() {
    let paths = ["debug", "release"].map(|level| format!("{RUST}/{level}/corners.wasm"));
    check("rust-corners", "corners.rs", &paths[0], &paths[1]);
}

/// The functions around each call of `checkpoint` in an example program
/// written in Rust, with the values that `look` finds in them.
fn at_checkpoints<T>(name: &str, look: impl Fn(&Symbols, u32, &Frame, &Scene<'_>) -> T) -> Vec<(String, T)> {
    let (_folder, recording) = recorded(&format!("{RUST}/release/{name}.wasm"));
    let module = recording.module();
    let symbols = Symbols::new(recording.module_bytes()).unwrap().unwrap();
    let is_checkpoint = |pc: &u32| {
        let frames = hs_query::address(module, *pc).map(|address| symbols.frames(address));
        frames.is_some_and(|frames| frames.last().is_some_and(|frame| frame.name.ends_with("::checkpoint")))
    };
    let start = module.functions().iter().map(|function| function.code.start).filter(is_checkpoint);
    let watch = Watch::Code(start.collect());
    let mut timeline = Timeline::new(&recording);
    let mut all = Vec::new();
    let mut from = 0;
    while let Some(tick) = timeline.first(&watch, from, &Cancel::default()).unwrap().tick {
        from = tick + 1;
        let program = &timeline.seek(tick, &Cancel::default()).unwrap().program;
        let positions = frames(program);
        let scene = Scene::new(program, &positions[positions.len() - 2]);
        let address = scene.address().unwrap();
        let frame = &symbols.frames(address)[0];
        all.push((frame.name.clone(), look(&symbols, address, frame, &scene)));
    }
    all
}

#[test]
fn variants_that_cannot_exist() {
    let all = at_checkpoints("never", |symbols, address, frame, scene| {
        let all = symbols.variables(address, frame, scene).into_iter();
        all.map(|variable| (variable.name, variable.value.to_string())).collect::<BTreeMap<_, _>>()
    });
    let [(_, variables)] = &all[..] else { unreachable!("one call") };
    for (name, value) in [
        ("ok", "Ok(7)"),
        ("err", "Err(8)"),
        ("none", "None"),
        ("deep", "Ok(9)"),
        ("flow", "Continue(4)"),
        ("text", "Ok(\"text\")"),
        ("list", "Err([])"),
        ("only", "One(5)"),
    ] {
        assert_eq!(variables[name], value, "{name}");
    }
}

/// The debug information does not say which static a name means if a function
/// uses one of another module.
#[test]
fn statics_with_the_same_name() {
    let names = ["CALLS", "COUNT", "a::COUNT", "b::COUNT", "statics::second::CALLS", "SINGLE", "UNKNOWN"];
    let all = at_checkpoints("statics", |symbols, address, frame, scene| {
        names.map(|name| match symbols.follow(&format!("{name}.v.value.0"), address, Some(frame), scene) {
            Ok(found) => format!("{} = {}", found.name, found.value),
            Err(reason) => reason.to_string(),
        })
    });
    let calls = "CALLS can be statics::first::CALLS or statics::second::CALLS";
    let count = "COUNT can be statics::a::COUNT or statics::b::COUNT";
    let own = |function: &str, value: u32| format!("statics::{function}::CALLS.v.value.0 = {value}");
    for ((function, found), (expected, calls, [second, a, b])) in all.iter().zip([
        ("first", own("first", 11), [20, 30, 40]),
        ("second", own("second", 21), [21, 30, 40]),
        ("a::bump", calls.to_owned(), [21, 31, 40]),
        ("b::bump", calls.to_owned(), [21, 31, 41]),
        ("b::other", calls.to_owned(), [21, 33, 41]),
    ]) {
        assert_eq!(function, &format!("statics::{expected}"));
        let expected = [
            calls,
            count.to_owned(),
            own("a", a).replace("CALLS", "COUNT"),
            own("b", b).replace("CALLS", "COUNT"),
            own("second", second),
            "SINGLE.v.value.0 = 2".to_owned(),
            "there is no variable UNKNOWN here".to_owned(),
        ];
        assert_eq!(found, &expected, "{function}");
    }
    assert_eq!(all.len(), 5);
}

/// The addresses of a module are counted from the number of its functions, so
/// the last function is the first one to get lost.
#[test]
fn the_last_function_has_lines() {
    let (_folder, recording) = recorded("c/build/O0/last.wasm");
    let module = recording.module();
    let symbols = Symbols::new(recording.module_bytes()).unwrap().unwrap();
    let last = module.functions().last().unwrap().code.start;
    let frames = symbols.frames(hs_query::address(module, last).unwrap());
    assert_eq!((frames[0].name.as_str(), frames[0].line.unwrap().line), ("first", 6));
}

/// Where the program is at a tick.
#[derive(Clone, Copy)]
struct Moment {
    pc: u32,
    depth: usize,
}

/// Every tick of a recording, one instruction at a time.
fn trace(recording: &Recording) -> Vec<Moment> {
    let mut replay = Replay::new(recording);
    let mut all = Vec::new();
    loop {
        let machine = &replay.program.machine;
        all.push(Moment { pc: machine.pc(), depth: machine.depth() });
        if replay.tick() == recording.end() {
            return all;
        }
        replay.advance(replay.tick() + 1).unwrap();
    }
}

/// The positions at which the lines of the innermost function begin.
fn line_starts(module: &Module, symbols: &Symbols, pc: u32) -> Vec<u32> {
    let address = hs_query::address(module, pc).unwrap();
    let frame = symbols.frames(address).into_iter().next();
    frame.map(|frame| instructions(module, &symbols.function_lines(address, &frame))).unwrap_or_default()
}

/// Walks away from a tick and follows the function when it is left.
fn walk(
    trace: &[Moment],
    start: usize,
    ticks: impl Iterator<Item = usize>,
    lines: impl Fn(u32) -> Vec<u32>,
) -> Option<u64> {
    let (mut depth, mut code) = (trace[start].depth, lines(trace[start].pc));
    for tick in ticks {
        let now = trace[tick];
        if now.depth < depth {
            (depth, code) = (now.depth, lines(now.pc));
        }
        if depth == 0 {
            return None;
        }
        if now.depth == depth && code.contains(&now.pc) {
            return Some(tick as u64);
        }
    }
    None
}

fn check_steps(path: &str) {
    let cancel = Cancel::default();
    let (_folder, recording) = recorded(path);
    let module = recording.module();
    let symbols = Symbols::new(recording.module_bytes()).unwrap().unwrap();
    let trace = trace(&recording);
    let lines = |pc| line_starts(module, &symbols, pc);
    let mut timeline = Timeline::new(&recording);
    let mut found = 0;
    for start in (0..trace.len()).step_by(trace.len() / 150 + 1).chain([trace.len() - 1]) {
        let tick = start as u64;
        let previous = timeline.previous_line(&symbols, tick, &cancel).unwrap();
        // After the end there is no function, so the last one counts.
        let from = if trace[start].depth == 0 { start - 1 } else { start };
        assert_eq!(previous, walk(&trace, from, (0..start).rev(), lines), "{path} before {tick}");
        let next = timeline.next_line(&symbols, tick, &cancel).unwrap();
        assert_eq!(next, walk(&trace, start, start + 1..trace.len(), lines), "{path} after {tick}");
        found += usize::from(previous.is_some()) + usize::from(next.is_some());

        let end = (start + 700).min(trace.len() - 1);
        for frame in 0..trace[start].depth {
            let left = trace[start..end].iter().any(|moment| moment.depth <= frame);
            let answer = timeline.is_left(frame as u32, None, tick..end as u64, &cancel).unwrap();
            assert_eq!(answer, left, "{path} frame {frame} from {tick}");
        }
    }
    assert!(found > 200, "only {found} steps in {path}");
}

#[test]
fn steps_match_a_walk_through_every_instruction() {
    std::thread::scope(|scope| {
        for path in [
            "c/build/O0/shapes.wasm",
            "c/build/O2/shapes.wasm",
            "rust/target/wasm32-wasip1/debug/shapes.wasm",
            "rust/target/wasm32-wasip1/release/shapes.wasm",
        ] {
            scope.spawn(move || check_steps(path));
        }
    });
}

/// The lines on the way back from the last call of `checkpoint`.
#[test]
fn steps_back() {
    for (name, path) in [("c", "c/build/O0/shapes.wasm"), ("c-O2", "c/build/O2/shapes.wasm")] {
        let (_folder, recording) = recorded(path);
        let module = recording.module();
        let symbols = Symbols::new(recording.module_bytes()).unwrap().unwrap();
        let mut timeline = Timeline::new(&recording);
        let file = symbols.files().iter().position(|file| file == "shapes.c").unwrap() as u32;
        let last = Watch::Code(instructions(module, &symbols.line_code(file, 62)));
        let mut tick = timeline.last(&last, recording.end(), &Cancel::default()).unwrap().tick.unwrap();
        let mut text = String::new();
        for _ in 0..30 {
            let program = &timeline.seek(tick, &Cancel::default()).unwrap().program;
            let address = hs_query::address(module, program.machine.pc()).unwrap();
            let frame = &symbols.frames(address)[0];
            let line = symbols.line(address).unwrap();
            writeln!(text, "{} {}:{}", frame.name, symbols.file(line.file), line.line).unwrap();
            let Some(before) = timeline.previous_line(&symbols, tick, &Cancel::default()).unwrap() else {
                break;
            };
            tick = before;
        }
        insta::assert_snapshot!(format!("steps-{name}"), text);
    }
}
