//! Uses the C program with the planted bug. `just guests` compiles it.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a test stops at the first surprise")]

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use hs_query::{Cancel, QueryError, Timeline};
use hs_record::{Meta, Options, Replay, record};
use hs_session::{
    Breakpoint, Direction, OutcomeView, PartView, Reached, Session, SessionError, SlotKind, Sources, Step,
    Subject, TrapView, ValueView, VariableView,
};
use hs_vm::{Limits, Module};
use hs_wasi::{Config, Directory, Wasi};

fn session(module: &[u8], sources: Sources, directories: Vec<Directory>) -> Session {
    let name = "program.wasm".to_owned();
    let meta = Meta {
        name: name.clone(),
        arguments: vec![name.clone()],
        environment: vec![("SECRET".to_owned(), "value".to_owned())],
        directories: directories.iter().map(|directory| directory.guest.clone()).collect(),
        limits: Limits::default(),
    };
    let config = Config {
        arguments: meta.arguments.clone(),
        environment: meta.environment.clone(),
        directories,
        output: Box::new(std::io::sink()),
        errors: Box::new(std::io::sink()),
        ..Config::new(&name)
    };
    let mut host = Wasi::new(&Module::new(module).unwrap(), config).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("test.hsr");
    record(module, &meta, &mut host, File::create(&path).unwrap(), Options::default()).unwrap();
    Session::open(&path, &sources).unwrap()
}

fn guests() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../guests/c")
}

fn compiled(path: &Path, sources: Sources) -> Session {
    let module =
        fs::read(path).unwrap_or_else(|_| panic!("{} is missing, run `just guests`", path.display()));
    session(&module, sources, Vec::new())
}

fn c_program(name: &str, level: &str, sources: Sources) -> Session {
    compiled(&guests().join("build").join(level).join(name).with_extension("wasm"), sources)
}

fn ledger(level: &str, sources: Sources) -> Session {
    c_program("ledger", level, sources)
}

fn line(text: &str) -> u32 {
    let source = include_str!("../../../guests/c/ledger.c");
    source.lines().position(|line| line.contains(text)).unwrap() as u32 + 1
}

/// The innermost function and its line.
fn place(session: &Session, timeline: &mut Timeline<'_>, tick: u64) -> (String, Option<u32>) {
    let state = session.state(timeline, tick, &Cancel::default()).unwrap();
    (state.frames[0].function.clone(), state.frames[0].line)
}

#[test]
fn the_overview() {
    let session = ledger("O0", Sources::new(vec![guests()]));
    let overview = session.overview();
    assert_eq!(overview.environment, ["SECRET"]);
    assert_eq!(overview.outcome, Some(OutcomeView::Trapped { trap: TrapView::MemoryOutOfBounds }));
    assert_eq!((overview.segments[0].start, overview.segments.last().unwrap().end), (0, overview.end));
    assert!(overview.symbols && overview.damage.is_none() && overview.memory > 0);
    let own: Vec<_> = overview.files.iter().filter(|file| file.available).collect();
    assert!(own.len() == 1 && own[0].path.ends_with("ledger.c"), "{own:?}");
    let number = overview.files.iter().position(|file| file.available).unwrap() as u32;
    let source = session.source(number).unwrap();
    assert!(source.code.contains(&line("llabs(")) && !source.code.contains(&line("/* 16 letters */")));
    assert!(source.text.contains("planted memory bug"));
}

/// Every path in the tree leads to the value next to it.
fn check_paths(
    session: &Session,
    timeline: &mut Timeline<'_>,
    tick: u64,
    parts: &[PartView],
    count: &mut usize,
) {
    for part in parts {
        if let Some(Subject::Variable { frame, path }) = &part.subject {
            let found = session.variable(timeline, tick, *frame, path, &Cancel::default()).unwrap();
            let shown = found.value.to_string();
            assert!(
                shown == part.value.text || part.value.text.ends_with('…') || part.value.text.contains("…"),
                "{path}: {shown}"
            );
            *count += 1;
        }
        check_paths(session, timeline, tick, &part.value.parts, count);
    }
}

#[test]
fn from_the_crash_to_the_faulty_write() {
    let cancel = Cancel::default();
    let session = ledger("O0", Sources::default());
    let end = session.recording().end();
    let mut timeline = Timeline::new(session.recording());

    let state = session.state(&mut timeline, end, &cancel).unwrap();
    assert_eq!(
        (state.frames[0].function.as_str(), state.frames[0].line),
        ("largest_gap", Some(line("llabs(")))
    );
    let size = session.memory(&mut timeline, end, 0, 0, &cancel).unwrap().size;
    let access = state.access.unwrap();
    assert!(!access.write && access.start + access.length > size, "{access:?}");

    let variables = session.variables(&mut timeline, end, 0, &cancel).unwrap();
    let account = variables.iter().find(|variable| variable.name == "account").unwrap();
    let mut count = 0;
    check_paths(&session, &mut timeline, end, &account.value.parts, &mut count);
    assert!(count >= 3, "{count}");
    let next = account.value.parts.iter().find(|part| part.name == "next").unwrap();
    assert!(next.value.text.starts_with("0x21736573"), "{next:?}");

    let subject = next.subject.clone().unwrap();
    let answer = session.ask(&mut timeline, &subject, Direction::Back, end, &cancel).unwrap();
    let write = answer.tick.unwrap();
    let place_of_next = answer.place.unwrap();
    assert!(place_of_next.length == 4 && place_of_next.start < size as u32);
    assert_eq!(place(&session, &mut timeline, write), ("set_label".to_owned(), Some(line("= text[i]"))));
    let access = session.state(&mut timeline, write, &cancel).unwrap().access.unwrap();
    assert!(access.write && access.length == 1);
    // Nothing writes it between the last write and the crash.
    let answer = session.ask(&mut timeline, &subject, Direction::Forward, end - 1, &cancel).unwrap();
    assert_eq!(answer.tick, None);

    let wrong = Subject::Variable { frame: 0, path: "account->other".to_owned() };
    let error = session.ask(&mut timeline, &wrong, Direction::Back, end, &cancel).unwrap_err();
    assert!(matches!(error, SessionError::Path(_)));
    let wrong = Subject::Variable { frame: 99, path: "account".to_owned() };
    let error = session.ask(&mut timeline, &wrong, Direction::Back, end, &cancel).unwrap_err();
    assert!(matches!(error, SessionError::NoFrame(_)));
}

#[test]
fn steps() {
    let cancel = Cancel::default();
    let session = ledger("O0", Sources::new(vec![guests()]));
    let end = session.recording().end();
    let mut timeline = Timeline::new(session.recording());
    let mut go = |step, tick, breakpoints: &[(&str, u32)]| {
        let breakpoints: Vec<_> = breakpoints
            .iter()
            .map(|(file, line)| Breakpoint { file: (*file).to_owned(), line: *line })
            .collect();
        let view = session.step(&mut timeline, step, &breakpoints, tick, &cancel).unwrap();
        (view.reached, view.tick.map(|tick| (tick, place(&session, &mut timeline, tick))))
    };

    // A run stops at each account that is opened, in both directions.
    let label = [("ledger.c", line("set_label(account, text)"))];
    let mut ticks = Vec::new();
    let mut tick = 0;
    loop {
        let (reached, found) = go(Step::Run, tick, &label);
        let (next, place) = found.unwrap();
        assert!(next > tick);
        tick = next;
        if reached == Reached::End {
            break;
        }
        assert_eq!((reached, place.0.as_str()), (Reached::Found, "open_account"));
        ticks.push(next);
    }
    assert_eq!((ticks.len(), tick), (4, end));
    for expected in ticks.iter().rev() {
        let (reached, found) = go(Step::RunBack, tick, &label);
        tick = found.unwrap().0;
        assert_eq!((reached, tick), (Reached::Found, *expected));
    }
    assert!(matches!(go(Step::RunBack, tick, &label), (Reached::Start, Some((0, _)))));

    // Into the function and back out of it, over it and back over it
    let call = ticks[2];
    let (_, Some((inside, place))) = go(Step::Into, call, &[]) else { panic!() };
    assert_eq!(place, ("set_label".to_owned(), Some(line("int i = 0"))));
    let (_, Some((before, place))) = go(Step::IntoBack, inside, &[]) else { panic!() };
    assert_eq!((before, place.0.as_str()), (call, "open_account"));
    let (_, Some((over, place))) = go(Step::Line, call, &[]) else { panic!() };
    assert_eq!(place, ("open_account".to_owned(), Some(line("return account"))));
    assert_eq!(go(Step::LineBack, over, &[]).1.unwrap().0, call);
    let (_, Some((last, place))) = go(Step::IntoBack, over, &[]) else { panic!() };
    assert_eq!(place.0, "set_label");
    let (_, Some((left, place))) = go(Step::Out, last, &[]) else { panic!() };
    assert!(place.0 == "open_account" && left > last && left <= over);
    let (_, Some((entered, place))) = go(Step::OutBack, last, &[]) else { panic!() };
    assert!(place == ("open_account".to_owned(), Some(line("set_label(account, text)"))) && entered < inside);

    // Nothing is outside of the first function.
    assert_eq!(go(Step::Line, end, &[]), (Reached::Nothing, None));
    assert_eq!(go(Step::OutBack, 0, &[]), (Reached::Nothing, None));

    let mut wrong = |file: &str, line| {
        let breakpoint = Breakpoint { file: file.to_owned(), line };
        session.step(&mut timeline, Step::Run, &[breakpoint], 0, &cancel).unwrap_err()
    };
    assert!(matches!(wrong("ledger.c", line("/* 16 letters */")), SessionError::NoCode { .. }));
    assert!(matches!(wrong("other.c", 1), SessionError::NoFile(_)));
}

#[test]
fn the_profile_is_that_of_single_steps() {
    let text = r#"(module
        (func $down (param i32)
            (if (local.get 0) (then (call $down (i32.sub (local.get 0) (i32.const 1))))))
        (func (export "_start") (local i32)
            (loop
                (call $down (i32.and (local.get 0) (i32.const 31)))
                (local.set 0 (i32.add (local.get 0) (i32.const 7)))
                (br_if 0 (i32.lt_u (local.get 0) (i32.const 900)))))
        (memory (export "memory") 1))"#;
    let session = session(&wat::parse_str(text).unwrap(), Sources::default(), Vec::new());
    let recording = session.recording();
    let end = recording.end();
    let mut replay = Replay::new(recording);
    let mut depths = vec![replay.program.machine.depth()];
    for tick in 1..=end {
        replay.advance(tick).unwrap();
        depths.push(replay.program.machine.depth());
    }
    for (start, end, parts) in
        [(0, end, 100), (0, end, 1), (100, 137, 500), (5, 5, 9), (end, end, 3), (13, end - 9, 4096)]
    {
        let profile = session.profile((start, end), parts, &Cancel::default()).unwrap();
        let count = profile.deepest.len() as u64;
        assert!(count == (parts as u64).min((end - start).max(1)), "{count}");
        for (part, deepest) in profile.deepest.iter().enumerate() {
            let border = |part: u64| (start + (end - start) * part / count) as usize;
            let expected = depths[border(part as u64)..=border(part as u64 + 1)].iter().max().unwrap();
            assert_eq!(*deepest as usize, *expected, "part {part} of {start}..{end}");
            let samples = (1..=8).map(|sample| {
                let (first, last) = (border(part as u64), border(part as u64 + 1));
                depths[first + (last - first) * sample / 8] as f32
            });
            assert_eq!(profile.average[part], samples.sum::<f32>() / 8.0);
        }
    }
    assert!(session.profile((0, end + 1), 1, &Cancel::default()).is_err());
    let cancel = Cancel::default();
    cancel.cancel();
    let error = session.profile((0, end), 10, &cancel).unwrap_err();
    assert!(matches!(error, SessionError::Query(QueryError::Cancelled)));
}

#[test]
fn a_program_without_debug_information() {
    let text = r#"(module
        (func $half (param i32 f64) (result i32) (local i64)
            (local.set 2 (i64.const -5))
            (i32.div_u (local.get 0) (i32.const 0)))
        (func (export "_start") (drop (call $half (i32.const 9) (f64.const 1.5))))
        (memory (export "memory") 1))"#;
    let cancel = Cancel::default();
    let session = session(&wat::parse_str(text).unwrap(), Sources::default(), Vec::new());
    let end = session.recording().end();
    let mut timeline = Timeline::new(session.recording());
    assert!(!session.overview().symbols);
    let state = session.state(&mut timeline, end, &cancel).unwrap();
    assert_eq!((state.frames[0].function.as_str(), state.frames[0].line, state.depth), ("half", None, 2));
    let variables = session.variables(&mut timeline, end, 0, &cancel).unwrap();
    let shown: Vec<_> = variables
        .iter()
        .map(|local| (local.ty.as_str(), local.value.text.as_str(), local.parameter))
        .collect();
    assert_eq!(shown, [("i32", "9", true), ("f64", "1.5", true), ("i64", "-5", false)]);
    let subject = variables[2].subject.clone().unwrap();
    let write = session.ask(&mut timeline, &subject, Direction::Back, end, &cancel).unwrap().tick.unwrap();
    let next = session.variables(&mut timeline, write + 1, 0, &cancel).unwrap();
    let before = session.variables(&mut timeline, write, 0, &cancel).unwrap();
    let number = |value: &ValueView| value.text.clone();
    assert_eq!((number(&before[2].value), number(&next[2].value)), ("0".to_owned(), "-5".to_owned()));
    let error = session.step(&mut timeline, Step::Line, &[], 0, &cancel).unwrap_err();
    assert!(matches!(error, SessionError::NoSymbols));

    // Over the call there is only the way out, because it fails.
    let mut go = |step, tick| session.step(&mut timeline, step, &[], tick, &cancel).unwrap().tick;
    let mut tick = 0;
    while let Some(next) = go(Step::Instruction, tick) {
        assert_eq!(go(Step::InstructionBack, next), Some(tick));
        tick = next;
    }
    let state = session.state(&mut timeline, tick, &cancel).unwrap();
    assert!(state.depth == 1 && tick < end && state.frames[0].instruction.starts_with("call"), "{state:?}");

    let internals = session.internals(&mut timeline, end, 0, &cancel).unwrap();
    let current = internals.code.iter().find(|code| code.position == internals.current).unwrap();
    assert!(current.text.contains("div_u"), "{}", current.text);
    assert_eq!(internals.compiled, cfg!(target_arch = "x86_64"));
    assert_eq!(internals.compiled, !current.machine.is_empty());
    let kinds: Vec<_> = internals.slots.iter().take(3).map(|slot| slot.kind).collect();
    assert_eq!(kinds, [SlotKind::Parameter, SlotKind::Parameter, SlotKind::Local]);
}

#[test]
fn opened_files_are_part_of_the_profile() {
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("a.txt"), "some text").unwrap();
    let text = r#"(module
        (import "wasi_snapshot_preview1" "path_open"
            (func $open (param i32 i32 i32 i32 i32 i64 i64 i32 i32) (result i32)))
        (memory (export "memory") 1)
        (data (i32.const 8) "a.txtb.txt")
        (func (export "_start")
            (drop (call $open (i32.const 3) (i32.const 0) (i32.const 8) (i32.const 5) (i32.const 0)
                (i64.const 2) (i64.const 0) (i32.const 0) (i32.const 0)))
            (drop (call $open (i32.const 3) (i32.const 0) (i32.const 13) (i32.const 5) (i32.const 0)
                (i64.const 2) (i64.const 0) (i32.const 0) (i32.const 0)))))"#;
    let directory = Directory { host: folder.path().into(), guest: "/".to_owned() };
    let session = session(&wat::parse_str(text).unwrap(), Sources::default(), vec![directory]);
    let profile = session.profile((0, session.recording().end()), 5, &Cancel::default()).unwrap();
    assert_eq!(profile.events.iter().sum::<u32>(), 2);
    let tick = profile.opened[0].tick;
    let around = session.profile((tick, tick + 1), 1, &Cancel::default()).unwrap();
    assert_eq!((around.events, around.opened.len()), (vec![1], 1));
    // The second file does not exist.
    assert_eq!(profile.opened.iter().map(|file| file.path.as_str()).collect::<Vec<_>>(), ["a.txt"]);
}

/// In all programs, every subject of every variable leads to its value.
#[test]
fn all_paths_lead_to_their_values() {
    let cancel = Cancel::default();
    let mut count = 0;
    for name in ["corners", "shapes", "places"] {
        for level in ["O0", "O2"] {
            let session = c_program(name, level, Sources::default());
            let end = session.recording().end();
            let mut timeline = Timeline::new(session.recording());
            for tick in (0..60).map(|part| end * part / 60) {
                let frames = session.state(&mut timeline, tick, &cancel).unwrap().frames.len();
                for frame in 0..frames.min(3) {
                    let variables = session.variables(&mut timeline, tick, frame, &cancel).unwrap();
                    // A variable with a certain value got it from a write. An array gets
                    // it from another function, which may not have begun yet.
                    let plain = |found: &&VariableView| found.doubt.is_none() && found.value.parts.is_empty();
                    for subject in variables.iter().filter(plain) {
                        let Some(subject) = &subject.subject else { continue };
                        match session.ask(&mut timeline, subject, Direction::Back, tick, &cancel) {
                            // A static one can still have its first value.
                            Ok(_) | Err(SessionError::NoPlace { .. } | SessionError::Shared { .. }) => {}
                            Err(error) => panic!("{name} {level} {subject:?} at {tick}: {error}"),
                        }
                    }
                    let parts: Vec<_> = variables
                        .into_iter()
                        .map(|variable| PartView {
                            name: variable.name,
                            // The parts of a hidden one would lead to the other one.
                            subject: variable.subject.or_else(|| {
                                assert!(
                                    !variable.hidden
                                        || variable.value.parts.iter().all(|part| part.subject.is_none())
                                );
                                None
                            }),
                            value: variable.value,
                        })
                        .collect();
                    check_paths(&session, &mut timeline, tick, &parts, &mut count);
                }
            }
        }
    }
    assert!(count > 2000, "{count}");
}

/// The first state at which the program is in a function.
fn enter(session: &Session, timeline: &mut Timeline<'_>, text: &str) -> u64 {
    let source = include_str!("../../../guests/c/places.c");
    let line = source.lines().position(|line| line.contains(text)).unwrap() as u32 + 1;
    let breakpoint = Breakpoint { file: "places.c".to_owned(), line };
    session.step(timeline, Step::Run, &[breakpoint], 0, &Cancel::default()).unwrap().tick.unwrap()
}

#[test]
fn places_that_are_easily_confused() {
    let cancel = Cancel::default();
    let session = c_program("places", "O0", Sources::default());
    let mut timeline = Timeline::new(session.recording());
    let tick = enter(&session, &mut timeline, "value++;");
    let variables = session.variables(&mut timeline, tick, 0, &cancel).unwrap();
    let value = |path: &str, timeline: &mut Timeline<'_>| {
        session.evaluate(timeline, tick, 0, path, &cancel).unwrap().value.text
    };
    for (path, text) in [
        ("counter.count", "7"),
        ("counter.__count", "9"),
        ("here->count", "7"),
        ("**far", "11"),
        ("*here->link", "11"),
        ("counter.table[2]", "6"),
        ("value", "4"),
    ] {
        assert_eq!(value(path, &mut timeline), text, "{path}");
    }
    let hidden: Vec<_> = variables.iter().filter(|variable| variable.hidden).collect();
    assert!(hidden.len() == 1 && hidden[0].value.text == "11" && hidden[0].subject.is_none());
    let far = variables.iter().find(|variable| variable.name == "far").unwrap();
    let last = &far.value.parts[0].value.parts[0];
    assert_eq!(
        (last.value.text.as_str(), &last.subject),
        ("11", &Some(Subject::Variable { frame: 0, path: "**far".to_owned() }))
    );

    let bytes = |path: &str, timeline: &mut Timeline<'_>| {
        let subject = Subject::Variable { frame: 0, path: path.to_owned() };
        session.bytes_of(timeline, &subject, tick, &cancel)
    };
    assert_eq!(bytes("counter.count", &mut timeline).unwrap().length, 4);
    assert!(matches!(bytes("counter.low", &mut timeline), Err(SessionError::Shared { .. })));
}

/// The next call uses the same place for its own variable.
#[test]
fn a_write_of_the_next_call_is_not_an_answer() {
    let cancel = Cancel::default();
    let session = c_program("places", "O0", Sources::default());
    let mut timeline = Timeline::new(session.recording());
    let tick = enter(&session, &mut timeline, "own += 2;");
    let own = Subject::Variable { frame: 0, path: "own".to_owned() };
    let write = session.ask(&mut timeline, &own, Direction::Forward, tick, &cancel).unwrap().tick.unwrap();
    assert_eq!(place(&session, &mut timeline, write).0, "again");
    let error = session.ask(&mut timeline, &own, Direction::Forward, write + 1, &cancel).unwrap_err();
    assert!(matches!(error, SessionError::NotWrittenAgain { .. }), "{error}");
}

#[test]
fn a_run_can_stop_at_every_line_with_code() {
    for level in ["O0", "O2"] {
        let session = c_program("shapes", level, Sources::default());
        let files = session.symbols().unwrap().files();
        let mut count = 0;
        for (number, file) in files.iter().enumerate() {
            for line in session.code_lines(number as u32) {
                session.line_start(file, line).unwrap();
                count += 1;
            }
        }
        assert!(count > 100, "{count}");
    }
}

/// The standard library has files with the names of the project.
#[test]
fn steps_stay_in_the_files_of_the_user() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../guests/rust");
    let session =
        compiled(&folder.join("target/wasm32-wasip1/debug/corners.wasm"), Sources::new(vec![folder.clone()]));
    let files = session.overview().files;
    let own: Vec<_> = files.iter().filter(|file| file.available).collect();
    assert!(!own.is_empty() && own.iter().all(|file| !file.path.contains("rustc")), "{own:?}");
    let mut timeline = Timeline::new(session.recording());
    let mut tick = 0;
    for _ in 0..100 {
        let view = session.step(&mut timeline, Step::Into, &[], tick, &Cancel::default()).unwrap();
        let Some(next) = view.tick else { break };
        tick = next;
        let state = session.state(&mut timeline, tick, &Cancel::default()).unwrap();
        assert!(files[state.frames[0].file.unwrap() as usize].available, "{:?}", state.frames[0]);
    }
    assert!(tick > 0);
}

#[test]
fn the_access_is_what_the_instruction_changes() {
    let text = r#"(module
        (memory (export "memory") 1)
        (data (i32.const 0) "abcdefgh")
        (data $more "xyz")
        (func (export "_start") (local i32)
            (i32.store8 offset=300 (i32.const 5) (i32.const 1))
            (i64.store offset=17 align=1 (i32.const 100) (i64.const 0x0102030405060708))
            (i32.store16 (i32.const 200) (i32.const 0x0303))
            (memory.fill (i32.const 400) (i32.const 7) (i32.const 33))
            (memory.copy (i32.const 500) (i32.const 1) (i32.const 6))
            (memory.init $more (i32.const 600) (i32.const 1) (i32.const 2))
            (local.set 0 (i32.load offset=4 (i32.const 0)))))"#;
    let cancel = Cancel::default();
    let session = session(&wat::parse_str(text).unwrap(), Sources::default(), Vec::new());
    let mut timeline = Timeline::new(session.recording());
    let mut writes = 0;
    let mut reads = Vec::new();
    for tick in 0..session.recording().end() {
        let access = session.state(&mut timeline, tick, &cancel).unwrap().access;
        let mut bytes = |tick| session.memory(&mut timeline, tick, 0, 1024, &cancel).unwrap().bytes;
        let (before, after) = (bytes(tick), bytes(tick + 1));
        let changed: Vec<_> =
            (0..1024).filter(|at| before[at * 2..at * 2 + 2] != after[at * 2..at * 2 + 2]).collect();
        let expected: Vec<_> = match access {
            Some(access) if access.write => {
                (access.start as usize..(access.start + access.length) as usize).collect()
            }
            Some(access) => {
                reads.push((access.start, access.length));
                Vec::new()
            }
            None => Vec::new(),
        };
        assert_eq!(changed, expected, "tick {tick}");
        writes += usize::from(!changed.is_empty());
    }
    assert_eq!((writes, reads), (6, vec![(4, 4)]));
}

#[test]
fn backwards_from_the_end_of_a_program_that_returned() {
    let cancel = Cancel::default();
    let session = c_program("places", "O0", Sources::new(vec![guests()]));
    let end = session.recording().end();
    let mut timeline = Timeline::new(session.recording());
    assert!(session.state(&mut timeline, end, &cancel).unwrap().frames.is_empty());
    let mut go = |step| session.step(&mut timeline, step, &[], end, &cancel).unwrap().tick;
    assert_eq!(go(Step::InstructionBack), Some(end - 1));
    assert_eq!((go(Step::Instruction), go(Step::OutBack)), (None, None));
    let (line, into) = (go(Step::LineBack).unwrap(), go(Step::IntoBack).unwrap());
    assert!(line < end && into < end);
    assert_eq!(place(&session, &mut timeline, into).0, "main");
}

/// Before the first instruction of a function its slots hold what an earlier
/// call left there, and a snapshot does not keep that.
#[test]
fn a_function_that_begins_has_no_operands() {
    let text = r#"(module (memory (export "memory") 1)
        (func $size (drop (memory.size)))
        (func (export "_start") (call $size) (call $size)))"#;
    let cancel = Cancel::default();
    let session = session(&wat::parse_str(text).unwrap(), Sources::default(), Vec::new());
    let mut timeline = Timeline::new(session.recording());
    let mut slots = Vec::new();
    for tick in 0..session.recording().end() {
        let view = session.internals(&mut timeline, tick, 0, &cancel).unwrap();
        if view.function.contains("size") {
            slots.push(view.slots.iter().map(|slot| slot.text.clone()).collect::<Vec<_>>());
        }
    }
    let call = [vec![], vec!["0x0".to_owned()], vec!["0x1".to_owned()]];
    assert_eq!(slots, [call.clone(), call].concat());
}
