//! Any file as a recording. Opening, replaying, restoring and searching must
//! end with a result or an error. Checksums are not compared in this build.

#![no_main]

use hs_query::{Cancel, Timeline, Watch, frames};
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
            let _ = frames(&replay.program);
            let _ = replay.advance(replay.tick().saturating_add(10_000));
        }
    }
    if recording.end() < 100_000 {
        let mut timeline = Timeline::new(&recording);
        let cancel = Cancel::default();
        for watch in [
            Watch::Memory { memory: 0, start: 64, length: 5000 },
            Watch::Global(0),
            Watch::Local { frame: 0, index: 0, parameter: false },
            Watch::Depth(1),
        ] {
            let _ = timeline.last(&watch, recording.end(), &cancel);
            let _ = timeline.first(&watch, recording.end() / 2, &cancel);
        }
        let _ = timeline.seek(recording.end() / 2, &cancel);
    }
});
