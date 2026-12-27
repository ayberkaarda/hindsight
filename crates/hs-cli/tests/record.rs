//! What happens to the files of a recording that does not end as planned.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

/// Works for a while and then waits for input.
const PROGRAM: &str = r#"(module
    (import "wasi_snapshot_preview1" "fd_read" (func $read (param i32 i32 i32 i32) (result i32)))
    (memory (export "memory") 1)
    (data (i32.const 0) "\10\00\00\00\04\00\00\00")
    (func (export "_start") (local i32)
        (loop $again
            (br_if $again (i32.lt_u (local.tee 0 (i32.add (local.get 0) (i32.const 1))) (i32.const 300000000))))
        (drop (call $read (i32.const 0) (i32.const 0) (i32.const 1) (i32.const 8)))))"#;

fn start(arguments: &[&str]) -> Child {
    Command::new(env!("CARGO_BIN_EXE_hindsight"))
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn run(arguments: &[&str]) -> Output {
    start(arguments).wait_with_output().unwrap()
}

fn text(path: &Path) -> String {
    path.display().to_string()
}

#[test]
fn an_old_recording_stays_until_the_new_one_is_complete() {
    let folder = tempfile::tempdir().unwrap();
    let [module, file, new, second] =
        ["test.wasm", "keep.hsr", "keep.new.hsr", "keep.new-2.hsr"].map(|name| folder.path().join(name));
    fs::write(&module, wat::parse_str(PROGRAM).unwrap()).unwrap();
    let record = ["record", "--force", "--output", &text(&file), &text(&module)];
    assert!(run(&record).status.success());
    let old = fs::read(&file).unwrap();
    assert!(!new.exists());

    let mut child = start(&record);
    let mut lines = BufReader::new(child.stderr.take().unwrap()).lines().map_while(Result::ok);
    assert!(lines.any(|line| line.contains("It replaces ") && line.contains("keep.hsr")));
    // What was recorded so far can be opened while the program is running and
    // after its end.
    let has_ticks = || {
        let answer = run(&["state", &text(&new)]);
        answer.status.success() && !answer.stdout.starts_with(b"tick 0 ")
    };
    let begin = Instant::now();
    while !has_ticks() {
        assert!(begin.elapsed() < Duration::from_secs(60), "there is no segment");
        std::thread::sleep(Duration::from_millis(100));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(has_ticks());
    assert!(fs::read(&file).unwrap() == old);

    // The file of the broken recording stays, too.
    let mut child = start(&record);
    child.stdin.take().unwrap().write_all(b"new").unwrap();
    assert!(child.wait_with_output().unwrap().status.success());
    assert!(fs::read(&file).unwrap() != old);
    assert!(run(&["replay", "--verify", &text(&file)]).status.success());
    assert!(new.exists() && !second.exists());
}

/// Something that is no file is written to as before.
#[test]
fn a_recording_that_nobody_wants() {
    let folder = tempfile::tempdir().unwrap();
    let module = folder.path().join("test.wasm");
    fs::write(&module, wat::parse_str(PROGRAM).unwrap()).unwrap();
    let nothing = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let answer = run(&["record", "--force", "--output", nothing, &text(&module)]);
    assert!(answer.status.success(), "{}", String::from_utf8_lossy(&answer.stderr));
}

#[cfg(unix)]
#[test]
fn a_link_to_a_recording_stays_a_link() {
    let folder = tempfile::tempdir().unwrap();
    let [module, file, link] = ["test.wasm", "real.hsr", "link.hsr"].map(|name| folder.path().join(name));
    fs::write(&module, wat::parse_str(PROGRAM).unwrap()).unwrap();
    fs::write(&file, "old").unwrap();
    std::os::unix::fs::symlink(&file, &link).unwrap();
    assert!(run(&["record", "--force", "--output", &text(&link), &text(&module)]).status.success());
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert!(run(&["info", &text(&file)]).status.success());
}
