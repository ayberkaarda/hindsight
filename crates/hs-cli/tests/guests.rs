//! Records the example programs with the real executable and replays them.
//! `just guests` compiles the programs.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a test stops at the first surprise")]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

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
    assert!(state.contains("#1   function 1  0x"), "{state}");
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

    assert!(ask(&["find", "--memory", "0"]).contains("nothing was found"));
    assert!(ask(&["find", "--local", "7:0"]).contains("does not exist"));
    assert!(ask(&["find", "--function", "other"]).contains("no function has other"));
    assert!(ask(&["state", "--at", "1_000_000"]).contains("the recording ends at tick"));
    assert!(ask(&["memory", "0xffff", "2"]).contains("the memory has 0x10000 bytes"));
}
