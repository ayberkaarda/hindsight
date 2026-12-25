//! Random programs must do the same here and in Wasmtime.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    if let Err(finding) = hs_diff::check(bytes) {
        panic!("{}", finding.text);
    }
});
