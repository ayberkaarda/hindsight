//! Records the example programs with the real executable and replays them.
//! `just guests` compiles the programs.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a test stops at the first surprise")]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use tempfile::TempDir;

fn guest(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../guests/rust/target/wasm32-wasip1/release");
    let path = folder.join(name).with_extension("wasm");
    assert!(path.exists(), "{} is missing, run `just guests`", path.display());
    path
}

fn run(arguments: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_hindsight"))
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    child.wait_with_output().unwrap()
}

struct Recorded {
    folder: TempDir,
    file: String,
    output: String,
    messages: String,
}

/// Records a program and checks that the replay is identical and shows the
/// same output.
fn recorded(name: &str, options: &[&str], arguments: &[&str], input: &str) -> Recorded {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("test.hsr").display().to_string();
    let module = guest(name).display().to_string();
    let all = [&["record", "--output", &file], options, &[&module], arguments].concat();
    let recording = run(&all, input);
    let messages = String::from_utf8(recording.stderr).unwrap();
    assert!(recording.status.success(), "{messages}");
    let output = String::from_utf8(recording.stdout).unwrap();

    let verified = run(&["replay", "--verify", &file], "");
    let text = String::from_utf8(verified.stdout).unwrap();
    assert!(verified.status.success(), "{}", String::from_utf8_lossy(&verified.stderr));
    assert!(text.starts_with("identical: "), "{text}");
    let replayed = run(&["replay", &file], "");
    assert_eq!(String::from_utf8(replayed.stdout).unwrap(), output);
    // CI replays these files on the other operating system.
    if let Some(keep) = std::env::var_os("KEEP_RECORDINGS") {
        fs::create_dir_all(&keep).unwrap();
        fs::copy(&file, Path::new(&keep).join(name).with_extension("hsr")).unwrap();
    }
    Recorded { folder, file, output, messages }
}

#[test]
fn sort() {
    let recorded = recorded("sort", &[], &["20000"], "");
    assert_eq!(recorded.output, "sorted 20000 numbers, mean 2157360192.266\n");
    assert!(recorded.messages.contains("The program returned"), "{}", recorded.messages);
}

#[test]
fn files() {
    let data = tempfile::tempdir().unwrap();
    let directory = format!("{}::/data", data.path().display());
    let recorded = recorded("files", &["--dir", &directory], &[], "");
    assert_eq!(recorded.output, "2.txt 700\n3.txt 700\n4.txt 700\nfirst.txt 700\nlog 8\n");
    // A replay has not touched the directory.
    assert_eq!(fs::read_dir(data.path()).unwrap().count(), 0);
}

#[test]
fn chance() {
    let recorded = recorded("chance", &[], &[], "");
    assert!(recorded.output.contains("\"green\""), "{}", recorded.output);
}

#[test]
fn words() {
    let recorded = recorded("words", &[], &[], "one two\nTwo three\n");
    assert_eq!(recorded.output, "1 one\n1 three\n2 two\n");
}

#[test]
fn depth() {
    let recorded = recorded("depth", &[], &[], "");
    assert!(recorded.messages.contains("The program failed: "), "{}", recorded.messages);
}

#[test]
fn code_and_environment() {
    let recorded = recorded("code", &["--env", "GREETING=hello=you"], &["42"], "");
    assert_eq!(recorded.output, "hello=you\n");
    assert!(recorded.messages.contains("ended with code 42"), "{}", recorded.messages);
    let info = run(&["info", &recorded.file], "");
    let text = String::from_utf8(info.stdout).unwrap();
    assert!(text.contains("GREETING") && !text.contains("hello"), "{text}");
}

/// The program closes the standard output and writes a file with its number.
#[test]
fn a_replay_shows_only_the_streams() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path().join("data");
    fs::create_dir(&data).unwrap();
    let text = r#"(module
        (import "wasi_snapshot_preview1" "fd_write" (func $write (param i32 i32 i32 i32) (result i32)))
        (import "wasi_snapshot_preview1" "fd_close" (func $close (param i32) (result i32)))
        (import "wasi_snapshot_preview1" "path_open"
            (func $open (param i32 i32 i32 i32 i32 i64 i64 i32 i32) (result i32)))
        (memory (export "memory") 1)
        (data (i32.const 0) "\10\00\00\00\05\00\00\00")
        (data (i32.const 16) "text\n")
        (func (export "_start")
            (drop (call $write (i32.const 1) (i32.const 0) (i32.const 1) (i32.const 100)))
            (drop (call $close (i32.const 1)))
            (drop (call $open (i32.const 3) (i32.const 0) (i32.const 16) (i32.const 4) (i32.const 1)
                (i64.const 64) (i64.const 0) (i32.const 0) (i32.const 100)))
            (if (i32.ne (i32.load (i32.const 100)) (i32.const 1)) (then unreachable))
            (drop (call $write (i32.const 1) (i32.const 0) (i32.const 1) (i32.const 100)))))"#;
    let module = folder.path().join("close.wat").display().to_string();
    fs::write(&module, wat::parse_str(text).unwrap()).unwrap();
    let file = folder.path().join("test.hsr").display().to_string();
    let recording = run(&["record", "--dir", data.to_str().unwrap(), "--output", &file, &module], "");
    assert_eq!(recording.stdout, b"text\n", "{}", String::from_utf8_lossy(&recording.stderr));
    assert_eq!(fs::read(data.join("text")).unwrap(), b"text\n");
    assert_eq!(run(&["replay", &file], "").stdout, b"text\n");
}

#[test]
fn a_recording_is_not_put_where_the_program_can_change_it() {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir(folder.path().join("below")).unwrap();
    let file = folder.path().join("below/test.hsr");
    let module = guest("code").display().to_string();
    let directory = folder.path().to_str().unwrap();
    let recording = run(&["record", "--dir", directory, "--output", file.to_str().unwrap(), &module], "");
    assert!(!recording.status.success() && !file.exists());
    assert!(String::from_utf8_lossy(&recording.stderr).contains("--output"));
}

#[test]
fn a_module_that_is_no_program_replaces_nothing() {
    let recorded = recorded("code", &[], &[], "");
    let before = fs::read(&recorded.file).unwrap();
    let module = recorded.folder.path().join("empty.wasm");
    fs::write(&module, b"\0asm\x01\0\0\0").unwrap();
    let again = run(&["record", "--force", "--output", &recorded.file, module.to_str().unwrap()], "");
    assert!(!again.status.success());
    assert_eq!(fs::read(&recorded.file).unwrap(), before);
}

#[test]
fn an_existing_file_is_kept() {
    let recorded = recorded("code", &[], &[], "");
    let before = fs::read(&recorded.file).unwrap();
    let module = guest("sort").display().to_string();
    let again = run(&["record", "--output", &recorded.file, &module], "");
    assert!(!again.status.success());
    assert!(String::from_utf8_lossy(&again.stderr).contains("--force"));
    assert_eq!(fs::read(&recorded.file).unwrap(), before);
    assert_eq!(fs::read_dir(recorded.folder.path()).unwrap().count(), 1);
}

/// Follows a value back to the instruction that wrote it.
#[test]
fn questions_about_the_past() {
    let folder = tempfile::tempdir().unwrap();
    let module = folder.path().join("test.wasm");
    let text = r#"(module
        (memory 1) (global $g (mut i32) (i32.const 0))
        (func $store (param $value i32) (local $twice i32)
            (local.set $twice (i32.mul (local.get $value) (i32.const 2)))
            (i32.store (i32.const 256) (local.get $twice)))
        (func (export "_start") (local $i i32)
            (loop $again
                (call $store (local.get $i))
                (global.set $g (local.get $i))
                (br_if $again (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) (i32.const 40))))
            unreachable))"#;
    fs::write(&module, wat::parse_str(text).unwrap()).unwrap();
    let file = folder.path().join("test.hsr").display().to_string();
    run(&["record", "--output", &file, module.to_str().unwrap()], "");
    let ask = |all: &[&str]| {
        let answer = run(&[&[all[0], &file], &all[1..]].concat(), "");
        let text = [answer.stdout, answer.stderr].concat();
        String::from_utf8(text).unwrap()
    };
    let tick = |text: &str| text.split_whitespace().nth(1).unwrap().to_owned();

    let write = ask(&["find", "--memory", "0x100:4"]);
    assert!(write.contains("store  0x") && write.contains("i32.store"), "{write}");
    let state = ask(&["state", "--locals", "--at", &tick(&write)]);
    assert!(state.contains("parameter 0 = 39\n") && state.contains("local 1 = 78\n"), "{state}");
    let caller = state.lines().find(|line| line.starts_with("#1 ")).unwrap();
    assert!(caller.starts_with("#1   function 1  0x") && caller.contains("  call "), "{state}");
    // The bytes before and after the write
    let bytes = ["memory", "0x100", "4", "--at"];
    assert!(ask(&[&bytes[..], &[&tick(&write)]].concat()).contains("4c 00 00 00"));
    assert!(ask(&["memory", "0x100", "4"]).contains("00000100  4e 00 00 00"));
    let local = ask(&["find", "--local", "1", "--before", &tick(&write)]);
    assert!(local.contains("i32.mul") || local.contains("i32.shl"), "{local}");
    let caller = ask(&["find", "--caller", "--before", &tick(&write)]);
    assert!(caller.contains("call"), "{caller}");
    let start = ask(&["find", "--function", "store", "--before", &tick(&write)]);
    let earlier = ask(&["find", "--function", "store", "--before", &tick(&start)]);
    let again = ask(&["find", "--function", "store", "--after", &tick(&earlier)]);
    assert!(start == again && start != earlier, "{start}{earlier}{again}");
    let global = ask(&["find", "--global", "0", "--after", "0"]);
    assert!(global.contains("global0 = "), "{global}");

    // Offsets of the file: the store has instructions of its own, the constant
    // before it has become a part of it.
    let offset = |text: &str| text.split_whitespace().find(|word| word.starts_with("0x")).unwrap().to_owned();
    let store = u32::from_str_radix(&offset(&write)[2..], 16).unwrap();
    let find = |offset: u32| ask(&["find", "--offset", &format!("{offset:#x}")]);
    // The address is put into a slot first, as a part of the store.
    let own = find(store);
    assert_eq!(offset(&own), offset(&write));
    assert_eq!(tick(&own).parse::<u64>().unwrap() + 1, tick(&write).parse().unwrap(), "{own}{write}");
    let merged = find(store - 2);
    assert!(merged.contains("no instruction of its own") && merged.contains(&offset(&write)), "{merged}");
    assert!(find(3).contains("there is no code"));

    assert!(ask(&["find", "--memory", "0"]).contains("nothing was found"));
    assert!(ask(&["find", "--local", "7:0"]).contains("does not exist"));
    assert!(ask(&["find", "--function", "other"]).contains("no function has other"));
    assert!(ask(&["state", "--at", "1_000_000"]).contains("the recording ends at tick"));
    assert!(ask(&["memory", "0xffff", "2"]).contains("the memory has 0x10000 bytes"));
}

/// Two functions have the same name, as static functions of C files do.
#[test]
fn equal_names_mean_all_functions() {
    let folder = tempfile::tempdir().unwrap();
    let path = |name: &str| folder.path().join(name).display().to_string();
    // The name section is added by hand, because the text format refuses it.
    let text = r#"(module (func) (func) (func (export "_start") (call 1) (call 0)))"#;
    let mut module = wat::parse_str(text).unwrap();
    let names = [&b"\x04name\x01\x0d\x02"[..], b"\x00\x04init", b"\x01\x04init"].concat();
    module.extend([0, names.len() as u8]);
    module.extend(names);
    fs::write(path("test.wasm"), module).unwrap();
    let recording = run(&["record", "--output", &path("test.hsr"), &path("test.wasm")], "");
    assert!(recording.status.success(), "{}", String::from_utf8_lossy(&recording.stderr));
    let ask = |tick: &str| {
        let answer = run(&["find", &path("test.hsr"), "--function", "init", "--after", tick], "").stdout;
        String::from_utf8(answer).unwrap().split_whitespace().nth(1).unwrap().to_owned()
    };
    let first = ask("0");
    assert_eq!((first.as_str(), ask(&first).as_str()), ("2", "5"));
}

/// A terminal must not obey the names in a file.
#[test]
fn errors_contain_no_control_characters() {
    let folder = tempfile::tempdir().unwrap();
    let module = folder.path().join("test.wasm").display().to_string();
    let text = r#"(module (import "\1b]0;owned\07" "m" (memory 1)) (func (export "_start")))"#;
    fs::write(&module, wat::parse_str(text).unwrap()).unwrap();
    let output = folder.path().join("test.hsr").display().to_string();
    let error = run(&["record", "--output", &output, &module], "").stderr;
    let error = String::from_utf8(error).unwrap();
    assert!(error.contains("owned") && !error.trim_end().contains(char::is_control), "{error:?}");
}

/// The demo: one question leads from the crash to the faulty line.
#[test]
fn from_the_crash_to_the_faulty_line() {
    let folder = tempfile::tempdir().unwrap();
    let module = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../guests/c/build/O0/ledger.wasm");
    assert!(module.exists(), "{} is missing, run `just guests`", module.display());
    let file = folder.path().join("ledger.hsr").display().to_string();
    let recording = run(&["record", "--output", &file, module.to_str().unwrap()], "");
    let messages = String::from_utf8(recording.stderr).unwrap();
    assert!(messages.contains("The program failed: out of bounds memory access"), "{messages}");
    let ask = |all: &[&str]| {
        let answer = run(&[&[all[0], &file], &all[1..]].concat(), "");
        String::from_utf8([answer.stdout, answer.stderr].concat()).unwrap()
    };
    let tick = |text: &str| text.split_whitespace().nth(1).unwrap().to_owned();
    let source = include_str!("../../../guests/c/ledger.c");
    let line = |text: &str| source.lines().position(|line| line.contains(text)).unwrap() + 1;

    let state = ask(&["state", "--variables"]);
    let crash = format!("#0   largest_gap  ledger.c:{}  ", line("llabs("));
    assert!(
        state.contains(&crash) && state.contains("next: 0x21736573 -> <outside of the memory>"),
        "{state}"
    );
    let write = ask(&["find", "--variable", "account->next"]);
    let fault = format!("set_label  ledger.c:{}  ", line("= text[i]"));
    assert!(write.contains(&fault), "{write}");

    // The same variable from the place of the fault, one function up
    let state = ask(&["state", "--variables", "--at", &tick(&write)]);
    assert!(state.contains("i: int = 15\n") && state.contains("\"travel expenses!\"\n"), "{state}");
    let next = ask(&["find", "--variable", "1:account->next", "--before", &tick(&write)]);
    assert!(next.contains(&fault), "{next}");
    let step = ask(&["find", "--step", "--before", &tick(&write)]);
    assert!(step.contains(&fault) && tick(&step) != tick(&write), "{step}");
    let place = format!("ledger.c:{}", line("first = account"));
    let start = ask(&["find", "--line", &place, "--before", &tick(&write)]);
    assert!(start.contains(&format!("open_account  {place}  ")), "{start}");
    let after = ask(&["find", "--step", "--after", &tick(&start)]);
    assert!(after.contains(&format!("open_account  ledger.c:{}  ", line("set_label(account"))), "{after}");

    // Before its first line the function has not written its variables. What
    // is there comes from other functions.
    let place = format!("ledger.c:{}", line("long long largest = 0"));
    let start = ask(&["find", "--line", &place]);
    let other = ask(&["find", "--variable", "largest", "--before", &tick(&start)]);
    assert!(other.contains("this call of the function does not write largest before"), "{other}");
    let own = ask(&["find", "--variable", "largest", "--after", &tick(&start)]);
    assert!(own.contains(&format!("largest_gap  {place}  ")), "{own}");

    let comment = format!("ledger.c:{}", line("16 letters"));
    let near = format!("The nearest lines with code: {} and {}", line("\"rent\""), line("\"travel"));
    assert!(ask(&["find", "--line", &comment]).contains(&near));
    assert!(ask(&["find", "--line", "other.c:1"]).contains("no source file"));
    assert!(ask(&["find", "--variable", "other"]).contains("there is no variable other here"));
    assert!(ask(&["find", "--variable", "account->other"]).contains("struct account has no field other"));
    assert!(ask(&["find", "--variable", "9:account"]).contains("does not exist"));
}

#[test]
fn a_program_without_debug_information() {
    let folder = tempfile::tempdir().unwrap();
    let path = |name: &str| folder.path().join(name).display().to_string();
    fs::write(path("test.wasm"), wat::parse_str(r#"(module (func (export "_start")))"#).unwrap()).unwrap();
    run(&["record", "--output", &path("test.hsr"), &path("test.wasm")], "");
    assert!(run(&["state", &path("test.hsr"), "--at", "0"], "").status.success());
    for question in [&["state", "--variables"][..], &["find", "--step"], &["find", "--variable", "a"]] {
        let answer = run(&[&[question[0], &path("test.hsr")], &question[1..]].concat(), "");
        let error = String::from_utf8(answer.stderr).unwrap();
        assert!(!answer.status.success() && error.contains("has no debug information"), "{error}");
    }
}

/// Asks about the program `corners` at a call of `checkpoint`.
struct Corners {
    _folder: TempDir,
    file: String,
    stops: Vec<String>,
}

impl Corners {
    fn new(level: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let module = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../guests/c/build")
            .join(level)
            .join("corners.wasm");
        assert!(module.exists(), "{} is missing, run `just guests`", module.display());
        let file = folder.path().join("corners.hsr").display().to_string();
        assert!(run(&["record", "--output", &file, module.to_str().unwrap()], "").status.success());
        let mut stops = vec!["0".to_owned()];
        loop {
            let last = stops.last().unwrap();
            let next = run(&["find", &file, "--function", "checkpoint", "--after", last], "");
            let text = String::from_utf8(next.stdout).unwrap();
            let Some(tick) = text.split_whitespace().nth(1) else { break };
            stops.push(tick.to_owned());
        }
        Self { _folder: folder, file, stops }
    }

    /// The write to a variable of the function that called `checkpoint`.
    fn find(&self, variable: &str, direction: &str, stop: usize) -> String {
        let variable = format!("1:{variable}");
        let question = ["find", &self.file, "--variable", &variable, direction, &self.stops[stop]];
        let answer = run(&question, "");
        String::from_utf8([answer.stdout, answer.stderr].concat()).unwrap()
    }
}

fn corners_line(text: &str) -> String {
    let source = include_str!("../../../guests/c/corners.c");
    format!("corners.c:{}  ", source.lines().position(|line| line.contains(text)).unwrap() + 1)
}

#[test]
fn parts_of_variables() {
    let corners = Corners::new("O0");
    let find = |variable: &str, stop| corners.find(variable, "--before", stop);
    let row = find("table[1]", 1);
    assert!(row.contains("table[1]: int[4] = [40, 50, 60, 70]"), "{row}");
    let item = find("table[1][2]", 1);
    assert!(item.contains("table[1][2]: int = 60") && item.contains(&corners_line("table[i / 4]")), "{item}");
    assert!(find("table[3]", 1).contains("there are only 3 items"));
    assert!(find("table[1][2][0]", 1).contains("is no pointer and has no items"));
    let field = find("bits.second", 1);
    assert!(field.contains("bits.second: int = -3") && field.contains("shares its bytes"), "{field}");
    // The caller has written the copy.
    let copy = find("large.values[2]", 10);
    assert!(copy.contains("large.values[2]: int = 3") && copy.contains("\nmain  corners.c:"), "{copy}");
    // The inner variable of this name is not declared yet, and then it is.
    assert!(find("value", 3).contains("value: int = 11"));
    assert!(find("value", 4).contains("value: int = 4"));
    // It belongs to the C library and is not visible here.
    assert!(find("_gm_", 1).contains("there is no variable _gm_ here"));
}

#[test]
fn a_place_that_changes_its_owner() {
    let corners = Corners::new("O2");
    // `third` gets the place of `second`, and `two` the one of `one`.
    let next = corners.find("second", "--after", 6);
    assert!(
        next.contains("second: int = 102") && next.contains("nothing writes second after this tick"),
        "{next}"
    );
    assert!(corners.find("first", "--before", 6).contains("it is not certain where first is"));
    let before = corners.find("two[0]", "--before", 8);
    assert!(before.contains("does not write two[0] before this tick"), "{before}");
    let after = corners.find("two[0]", "--after", 8);
    assert!(after.contains("\nfill  ") || after.contains(&corners_line("values[i] = start")), "{after}");
    let written = corners.find("two[0]", "--before", 9);
    assert!(written.contains(&corners_line("values[i] = start")), "{written}");
}

#[test]
fn source_files_with_equal_names() {
    let corners = Corners::new("O0");
    let find = |line: &str| {
        let answer = run(&["find", &corners.file, "--line", line], "");
        String::from_utf8([answer.stdout, answer.stderr].concat()).unwrap()
    };
    assert!(find("corners.c:9").contains("checkpoint  corners.c:9"));
    assert!(find("other/corners.c:4").contains("twice  other/corners.c:4"));
    assert!(find("s.c:9").contains("no source file"));
}

/// Which engine ran a program cannot be seen in its recording.
#[test]
fn both_engines_write_the_same_file() {
    let folder = tempfile::tempdir().unwrap();
    let module = guest("kernels").display().to_string();
    for kernel in ["planets", "calls", "words", "sort"] {
        let files = ["compiled", "interpreted"].map(|name| {
            let file = folder.path().join(name).display().to_string();
            let options: &[&str] = if name == "interpreted" { &["--interpret"] } else { &[] };
            let all = [&["record", "--force", "--output", &file], options, &[&module, kernel, "1"]].concat();
            assert!(run(&all, "").status.success());
            file
        });
        assert!(fs::read(&files[0]).unwrap() == fs::read(&files[1]).unwrap(), "{kernel}");
        for options in [&["--verify"][..], &["--verify", "--interpret"]] {
            let verified = run(&[&["replay", &files[0]], options].concat(), "");
            assert!(verified.status.success(), "{}", String::from_utf8_lossy(&verified.stderr));
        }
    }
}

/// The interface can also show it, but the terminal is where the mistake was
/// made.
#[test]
fn serve_names_what_it_cannot_open() {
    let mut server = Command::new(env!("CARGO_BIN_EXE_hindsight"))
        .args(["serve", "no-file.hsr", "--source", "no-folder"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The server goes on, so its messages have no end.
    let lines = BufReader::new(server.stderr.take().unwrap()).lines();
    let (send, receive) = mpsc::channel();
    thread::spawn(move || lines.map_while(Result::ok).try_for_each(|line| send.send(line)));
    let messages: Vec<_> =
        std::iter::from_fn(|| receive.recv_timeout(Duration::from_secs(10)).ok()).take(3).collect();
    server.kill().unwrap();
    server.wait().unwrap();
    for name in ["no-file.hsr", "no-folder"] {
        let message = messages.iter().find(|line| line.contains(name));
        // The system says it in its own language, but always with this number.
        assert!(message.is_some_and(|line| line.contains("(os error 2)")), "{name}: {messages:?}");
    }
}
