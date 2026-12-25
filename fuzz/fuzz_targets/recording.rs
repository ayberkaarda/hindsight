//! Any file as a recording. Opening, replaying and restoring must end with a
//! result or an error. Checksums are not compared in this build.

#![no_main]

use hs_record::{Recording, Replay, verify};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    let path = std::env::temp_dir().join(format!("hindsight-fuzz-{}.hsr", std::process::id()));
    if std::fs::write(&path, bytes).is_err() {
        return;
    }
    let Ok(recording) = Recording::open(&path) else { return };
    // A changed file can ask for any number of ticks.
    if recording.end() < 1_000_000 {
        let _ = verify(&recording);
    }
    for index in 0..recording.len().min(8) {
        let mut replay = Replay::new(&recording);
        if replay.restore(index).is_ok() {
            let _ = replay.advance(replay.tick().saturating_add(10_000));
        }
    }
});
