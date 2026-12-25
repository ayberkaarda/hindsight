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
