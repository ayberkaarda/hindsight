//! Questions that name something of the source.
//! `just guests` compiles the programs.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use std::path::Path;
use std::process::{Command, Output};

fn run(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hindsight")).args(arguments).output().unwrap()
}

/// `state` shows `statics::a::bump`, the module calls it `_RNvNtCs…4bump`.
#[test]
fn a_function_has_the_name_that_state_shows() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("test.hsr").display().to_string();
    let module = "../../guests/rust/target/wasm32-wasip1/release/statics.wasm";
    let module = Path::new(env!("CARGO_MANIFEST_DIR")).join(module);
    assert!(module.exists(), "{} is missing, run `just guests`", module.display());
    assert!(run(&["record", "--output", &file, module.to_str().unwrap()]).status.success());
    let find = |name: &str| {
        let answer = run(&["find", &file, "--function", name, "--after", "0"]);
        String::from_utf8([answer.stdout, answer.stderr].concat()).unwrap()
    };
    for name in ["statics::a::bump", "a::bump"] {
        assert!(find(name).contains("\nstatics::a::bump  "), "{}", find(name));
    }
    let two = find("::bump");
    assert!(two.contains("2 functions have ::bump in their name"), "{two}");
    assert!(two.contains(" statics::a::bump\n") && two.contains(" statics::b::bump"), "{two}");
    assert!(find("statics::c::bump").contains("no function has statics::c::bump in its name"));
    // The name in the module still works.
    assert!(find("4bump").contains("2 functions have 4bump in their name"), "{}", find("4bump"));
}
