//! Recordings of small programs: replay, restored states and damaged files.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a test stops at the first surprise")]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use hs_record::{
    Guest, Host, LARGEST_WRITE, Meta, Mismatch, OpenError, Options, Outcome, RecordError, Recording, Replay,
    ReplayError, Reply, Spacing, Summary, record, verify,
};
use hs_vm::{Limits, Probe, Step, Trap};

/// `next` writes a new number to the address and returns another one, `exit`
/// ends the program.
#[derive(Default)]
struct Numbers {
    state: u64,
    calls: Arc<Mutex<u64>>,
}

impl Host for Numbers {
    fn call(&mut self, import: u32, arguments: &[u64], guest: &mut Guest<'_>) -> Reply {
        *self.calls.lock().unwrap() += 1;
        if import == 1 {
            return Reply::Exit(arguments[0] as u32);
        }
        self.state = self.state.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        guest.write(arguments[0] as u32, &self.state.to_le_bytes()).unwrap();
        Reply::Results(vec![self.state >> 60])
    }
}

/// Calls the host in every round, writes to changing pages, grows its memory
/// and leaves a function at different depths.
const ROUNDS: &str = r#"(module
    (import "host" "next" (func $next (param i32) (result i32)))
    (import "host" "exit" (func $exit (param i32)))
    (memory (export "memory") 1 4)
    (data (i32.const 60000) "initial")
    (global $sum (mut i64) (i64.const 1))
    (table 4 8 funcref)
    (elem (i32.const 0) $deep $deep)
    (start $prepare)
    (func $prepare (i32.store (i32.const 100) (i32.const 7)))
    (func $deep (param $n i32) (result i32) (local $keep i64)
        (local.set $keep (i64.extend_i32_u (local.get $n)))
        (if (local.get $n) (then
            (drop (call_indirect (param i32) (result i32) (i32.sub (local.get $n) (i32.const 1)) (i32.const 1)))))
        (global.set $sum (i64.add (i64.mul (global.get $sum) (i64.const 31)) (local.get $keep)))
        (i32.wrap_i64 (local.get $keep)))
    (func (export "_start") (local $i i32)
        (loop $again
            (i64.store (i32.mul (local.get $i) (i32.const 521))
                (i64.xor (global.get $sum) (i64.load (i32.const 8))))
            (drop (call $deep (call $next (i32.const 8))))
            (if (i32.eq (local.get $i) (i32.const 50)) (then
                (drop (memory.grow (i32.const 1)))
                (drop (table.grow (ref.func $deep) (i32.const 1)))
                (memory.fill (i32.const 65536) (i32.const 5) (i32.const 9000))))
            (br_if $again (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) (i32.const 120))))
        END))"#;

/// A module that needs more memory than `Limits` allow is refused elsewhere.
fn meta() -> Meta {
    Meta {
        name: "test.wasm".to_owned(),
        arguments: vec!["test".to_owned()],
        environment: vec![("NAME".to_owned(), "value".to_owned())],
        directories: Vec::new(),
        limits: Limits { memory_pages: 16, table_entries: 100, stack_slots: 10_000, call_depth: 1_000 },
    }
}

const CLOSE: Spacing = Spacing { least: 100, most: 500, per_page: 50 };

struct Recorded {
    // Removes the folder at the end
    _folder: TempFolder,
    path: PathBuf,
    summary: Summary,
    calls: Arc<Mutex<u64>>,
}

struct TempFolder(PathBuf);

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn recorded(name: &str, text: &str, spacing: Spacing) -> Recorded {
    let folder = std::env::temp_dir().join(format!("hindsight-{}-{name}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("test.hsr");
    let module = wat::parse_str(text).unwrap();
    let mut host = Numbers::default();
    let calls = Arc::clone(&host.calls);
    let out = fs::File::create(&path).unwrap();
    let summary =
        record(&module, &meta(), &mut host, out, Options { spacing, ..Options::default() }).unwrap();
    // Start values for the fuzzer
    if let Some(keep) = std::env::var_os("KEEP_RECORDINGS") {
        fs::copy(&path, Path::new(&keep).join(name)).unwrap();
    }
    Recorded { _folder: TempFolder(folder), path, summary, calls }
}

fn rounds(end: &str) -> String {
    ROUNDS.replace("END", end)
}

#[test]
fn a_replay_is_identical_and_calls_nothing() {
    let recorded = recorded("identical", &rounds(""), CLOSE);
    let calls = *recorded.calls.lock().unwrap();
    assert_eq!((recorded.summary.outcome, recorded.summary.events, calls), (Outcome::Returned, 120, 120));
    let recording = Recording::open(&recorded.path).unwrap();
    assert_eq!(recording.damage(), None);
    assert_eq!(recording.meta(), &meta());
    assert_eq!(recording.end(), recorded.summary.ticks);
    assert_eq!(recording.size(), recorded.summary.bytes);
    assert_eq!(recording.segments().map(|segment| segment.events).sum::<u64>(), 120);
    assert!(recording.len() > 20, "{} segments", recording.len());
    assert!(recording.segments().filter(|segment| segment.complete).count() > 1);
    let verified = verify(&recording).unwrap();
    assert_eq!(verified.hash, recorded.summary.hash);
    assert_eq!(verified.ticks, recorded.summary.ticks);
    assert_eq!(*recorded.calls.lock().unwrap(), calls);
}

/// The same number on every computer. It changes only together with
/// `ENGINE_VERSION`.
#[test]
fn the_hash_is_the_same_everywhere() {
    let recorded = recorded("hash", &rounds(""), CLOSE);
    assert_eq!(recorded.summary.ticks, 12_028);
    assert_eq!(
        recorded.summary.hash.to_string(),
        "3ad75ec4fe89855a0cd11b2d8c091b74abf4d0b35ddbc29a827e0acbd8fa0598"
    );
}

#[test]
fn a_restored_state_continues_like_the_original() {
    let recorded = recorded("restored", &rounds(""), CLOSE);
    let recording = Recording::open(&recorded.path).unwrap();
    let mut forward = Replay::new(&recording);
    let mut jumping = Replay::new(&recording);
    let same = |one: &Replay<'_>, other: &Replay<'_>| {
        assert_eq!(one.program.state(), other.program.state());
        let bytes = |replay: &Replay<'_>| replay.program.machine.store.memory(0).unwrap().bytes().to_vec();
        assert!(bytes(one) == bytes(other), "the memory differs at tick {}", one.tick());
    };
    for index in 0..recording.len() {
        let segment = recording.segment(index).unwrap();
        // Backwards and forwards: the machine is dirty from another place.
        jumping.restore(recording.len() - 1 - index).unwrap();
        jumping.restore(index).unwrap();
        forward.advance(segment.end).unwrap();
        same(&jumping, &forward);
        // Stop inside the next segment, too.
        jumping.advance(segment.end + 37).unwrap();
        forward.advance(segment.end + 37).unwrap();
        same(&jumping, &forward);
    }
}

#[test]
fn every_way_to_end() {
    let cases = [
        ("(call $exit (i32.const 7))", Outcome::Exited(7)),
        ("unreachable", Outcome::Trapped(Trap::Unreachable)),
        ("(drop (i32.load (i32.const -1)))", Outcome::Trapped(Trap::MemoryOutOfBounds)),
        ("(drop (call $deep (i32.const 100000)))", Outcome::Trapped(Trap::StackExhausted)),
    ];
    for (index, (end, outcome)) in cases.into_iter().enumerate() {
        let recorded = recorded(&format!("end{index}"), &rounds(end), CLOSE);
        assert_eq!(recorded.summary.outcome, outcome);
        let recording = Recording::open(&recorded.path).unwrap();
        assert_eq!(recording.outcome(), Some(outcome));
        verify(&recording).unwrap();
        // The last segment ends right before the failing instruction.
        let mut replay = Replay::new(&recording);
        replay.restore(recording.len() - 1).unwrap();
        assert_eq!(replay.tick(), recorded.summary.ticks);
    }
}

#[test]
fn a_recording_can_be_stopped() {
    let path = std::env::temp_dir().join(format!("hindsight-{}-stopped.hsr", std::process::id()));
    let module = wat::parse_str(r#"(module (func (export "_start") (loop (br 0))))"#).unwrap();
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            stop.store(true, Ordering::Relaxed);
        });
        let out = fs::File::create(&path).unwrap();
        let options = Options { stop: Some(&stop), ..Options::default() };
        let summary = record(&module, &meta(), &mut Numbers::default(), out, options).unwrap();
        assert_eq!(summary.outcome, Outcome::Stopped);
    });
    verify(&Recording::open(&path).unwrap()).unwrap();
    fs::remove_file(path).unwrap();
}

/// Offsets where a chunk begins, and the end of the file.
fn borders(bytes: &[u8]) -> Vec<usize> {
    let mut borders = vec![16];
    while let Some(length) = bytes.get(borders[borders.len() - 1] + 4..).and_then(|rest| rest.first_chunk()) {
        borders.push(borders[borders.len() - 1] + 28 + u64::from_le_bytes(*length) as usize);
    }
    assert_eq!(borders.last(), Some(&bytes.len()));
    borders
}

/// Opens changed bytes. What opens must replay without a difference.
fn segments_after(path: &Path, bytes: &[u8]) -> Option<usize> {
    fs::write(path, bytes).unwrap();
    let recording = Recording::open(path).ok()?;
    assert!(recording.damage().is_some());
    verify(&recording).unwrap();
    Some(recording.len())
}

#[test]
fn a_cut_file_opens_up_to_the_last_complete_segment() {
    let recorded = recorded("cut", &rounds(""), Spacing { least: 1_000, most: 2_000, per_page: 50 });
    let bytes = fs::read(&recorded.path).unwrap();
    let borders = borders(&bytes);
    // Meta, module, then three chunks for each segment, then the outcome
    let segments = (borders.len() - 4) / 3;
    assert!(segments >= 4);
    for (index, border) in borders.iter().enumerate() {
        for cut in [border.saturating_sub(1), *border, border + 1, border + 27, border + 40] {
            if cut >= bytes.len() {
                continue;
            }
            let complete = borders.iter().filter(|border| **border <= cut).count().saturating_sub(1);
            let expected = (complete >= 2).then(|| (complete - 2) / 3);
            assert_eq!(
                segments_after(&recorded.path, &bytes[..cut]),
                expected,
                "border {index}, cut at {cut}"
            );
        }
    }
}

#[test]
fn a_changed_byte_is_found() {
    let recorded = recorded("flip", &rounds(""), Spacing { least: 1_000, most: 2_000, per_page: 50 });
    let bytes = fs::read(&recorded.path).unwrap();
    let borders = borders(&bytes);
    for (index, pair) in borders.windows(2).enumerate() {
        let (start, end) = (pair[0], pair[1]);
        for position in
            [start, start + 4, start + 11, start + 12, start + 28, usize::midpoint(start, end), end - 1]
        {
            let mut changed = bytes.clone();
            changed[position.min(end - 1)] ^= 0x10;
            let expected = (index >= 2).then(|| (index - 2) / 3);
            assert_eq!(segments_after(&recorded.path, &changed), expected, "chunk {index}, byte {position}");
        }
    }
    // Data behind the end
    let longer = [bytes.as_slice(), b"more"].concat();
    assert_eq!(segments_after(&recorded.path, &longer), Some((borders.len() - 4) / 3));
}

#[test]
fn other_versions_are_refused_and_left_alone() {
    let recorded = recorded("version", &rounds(""), CLOSE);
    let bytes = fs::read(&recorded.path).unwrap();
    let open = |position: usize| {
        let mut changed = bytes.clone();
        changed[position] = 99;
        fs::write(&recorded.path, &changed).unwrap();
        let error = Recording::open(&recorded.path).unwrap_err();
        assert_eq!(fs::read(&recorded.path).unwrap(), changed);
        error
    };
    assert!(matches!(open(0), OpenError::NotARecording));
    assert!(matches!(open(8), OpenError::FormatVersion { found: 99 }));
    assert!(matches!(open(12), OpenError::EngineVersion { found: 99 }));
}

/// Large snapshots are loaded on several threads.
#[test]
fn large_states_are_restored() {
    // Writes 60 pages of 64 KiB in changing order, many of them repeatedly.
    let text = r#"(module (memory 61) (func (export "_start") (local $i i32) (local $at i32)
        (loop $again
            (local.set $at (i32.and (i32.mul (local.get $i) (i32.const 4099)) (i32.const 0x3bffff)))
            (memory.fill (local.get $at) (local.get $i) (i32.const 5000))
            (i32.store (local.get $at) (i32.mul (local.get $i) (i32.const 0x9e3779b1)))
            (br_if $again (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) (i32.const 9000))))))"#;
    let limits = Limits { memory_pages: 61, ..meta().limits };
    let folder = TempFolder(std::env::temp_dir().join(format!("hindsight-{}-large", std::process::id())));
    fs::create_dir_all(&folder.0).unwrap();
    let path = folder.0.join("test.hsr");
    let spacing = Spacing { least: 3_000, most: 3_000, per_page: 1 };
    let module = wat::parse_str(text).unwrap();
    let out = fs::File::create(&path).unwrap();
    let options = Options { spacing, ..Options::default() };
    record(&module, &Meta { limits, ..meta() }, &mut Numbers::default(), out, options).unwrap();
    let recording = Recording::open(&path).unwrap();
    assert!(recording.len() > 15);
    let mut forward = Replay::new(&recording);
    let mut used = Replay::new(&recording);
    for index in 0..recording.len() {
        forward.advance(recording.segment(index).unwrap().end).unwrap();
        used.restore(index).unwrap();
        assert_eq!(used.program.state(), forward.program.state());
        let bytes = |replay: &Replay<'_>| replay.program.machine.store.memory(0).unwrap().bytes().to_vec();
        assert!(bytes(&used) == bytes(&forward), "segment {index}");
    }
}

/// A snapshot that is compressed in several frames, and files that cut the
/// same content in other ways.
#[test]
fn frames_of_a_snapshot() {
    let text = r#"(module (memory 160) (func (export "_start") (local $at i32) (local $x i64)
        (local.set $x (i64.const 88172645463325252))
        (loop $next
            (local.set $x (i64.xor (local.get $x) (i64.shl (local.get $x) (i64.const 13))))
            (local.set $x (i64.xor (local.get $x) (i64.shr_u (local.get $x) (i64.const 7))))
            (local.set $x (i64.xor (local.get $x) (i64.shl (local.get $x) (i64.const 17))))
            (i64.store (local.get $at) (local.get $x))
            (br_if $next (i32.lt_u (local.tee $at (i32.add (local.get $at) (i32.const 8))) (i32.const 10485760))))))"#;
    let limits = Limits { memory_pages: 160, ..meta().limits };
    let folder = TempFolder(std::env::temp_dir().join(format!("hindsight-{}-frames", std::process::id())));
    fs::create_dir_all(&folder.0).unwrap();
    let path = folder.0.join("test.hsr");
    let module = wat::parse_str(text).unwrap();
    let out = fs::File::create(&path).unwrap();
    let meta = Meta { limits, ..meta() };
    record(&module, &meta, &mut Numbers::default(), out, Options::default()).unwrap();
    let recording = Recording::open(&path).unwrap();
    assert_eq!(recording.len(), 1);
    let restored = |recording: &Recording| {
        let mut replay = Replay::new(recording);
        replay.restore(0).map(|()| replay.program.machine.store.memory(0).unwrap().bytes().to_vec())
    };
    let mut direct = Replay::new(&recording);
    direct.advance(recording.end()).unwrap();
    let memory = direct.program.machine.store.memory(0).unwrap().bytes();
    assert!(restored(&recording).unwrap() == memory);

    let bytes = fs::read(&path).unwrap();
    let borders = borders(&bytes);
    let content = zstd::decode_all(&bytes[borders[3] + 28..borders[4]]).unwrap();
    let head = content.len() - memory.len();
    let compressed = |parts: &[&[u8]]| -> Vec<u8> {
        parts.iter().flat_map(|part| zstd::encode_all(*part, 1).unwrap()).collect()
    };
    let answers = |content: &[u8]| {
        fs::write(&path, with_chunk(&bytes, &borders, 3, content)).unwrap();
        restored(&Recording::open(&path).unwrap()).ok()
    };
    assert!(answers(&compressed(&[&content])).unwrap() == memory);
    let (start, end) = content.split_at(head + 700 * 4096);
    assert!(answers(&compressed(&[start, end])).unwrap() == memory);
    let (start, end) = content.split_at(head + 700 * 4096 + 1);
    assert_eq!(answers(&compressed(&[start, end])), None);
    assert_eq!(answers(&compressed(&[&content, &content])), None);
    assert_eq!(answers(&compressed(&[start])), None);
    assert_eq!(answers(&[&compressed(&[&content])[..], b"more"].concat()), None);
    assert_eq!(answers(&[]), None);
    // Every part alone is within the limit for the whole.
    let zeros = [&start[head..], &vec![0; 7 << 20]].concat();
    assert_eq!(answers(&compressed(&[&content, &zeros, &zeros, &zeros])), None);
}

/// Replaces the content of a chunk and corrects the checksum.
fn with_chunk(bytes: &[u8], borders: &[usize], chunk: usize, content: &[u8]) -> Vec<u8> {
    let tag = &bytes[borders[chunk]..][..4];
    let hash = blake3::Hasher::new().update(tag).update(content).finalize();
    let length = (content.len() as u64).to_le_bytes();
    [&bytes[..borders[chunk]], tag, &length, &hash.as_bytes()[..16], content, &bytes[borders[chunk + 1]..]]
        .concat()
}

#[test]
fn verify_finds_invented_events() {
    let recorded = recorded(
        "invented",
        &rounds(
            "(loop $w (br_if $w (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) (i32.const 3000))))",
        ),
        CLOSE,
    );
    let bytes = fs::read(&recorded.path).unwrap();
    let borders = borders(&bytes);
    let recording = Recording::open(&recorded.path).unwrap();
    let quiet = recording.segments().position(|segment| segment.events == 0).unwrap();
    for segment in [0, quiet] {
        let chunk = 2 + 3 * segment;
        let old = &bytes[borders[chunk] + 28..borders[chunk + 1]];
        let old = zstd::decode_all(old).unwrap();
        let more = zstd::encode_all(&[old.as_slice(), &[0; 50]].concat()[..], 1).unwrap();
        fs::write(&recorded.path, with_chunk(&bytes, &borders, chunk, &more)).unwrap();
        let recording = Recording::open(&recorded.path).unwrap();
        assert_eq!(recording.damage(), None);
        assert!(verify(&recording).is_err(), "segment {segment}");
    }
}

/// Ticks near the end of the numbers would overflow in every sum.
#[test]
fn an_impossible_clock_is_refused() {
    let recorded = recorded("clock", &rounds(""), CLOSE);
    let bytes = fs::read(&recorded.path).unwrap();
    let borders = borders(&bytes);
    let mut segment = Recording::open(&recorded.path).unwrap().segment(0).unwrap().clone();
    segment.end = u64::MAX - 5;
    let content = postcard::to_stdvec(&segment).unwrap();
    fs::write(&recorded.path, with_chunk(&bytes, &borders, 4, &content)).unwrap();
    let recording = Recording::open(&recorded.path).unwrap();
    assert!(recording.damage().is_some());
    assert_eq!(recording.len(), 0);
}

/// Stops before each write of a host function.
struct HostWrites(Vec<u64>);

impl Probe for HostWrites {
    fn step(&mut self, _: &Step<'_>) -> bool {
        false
    }

    fn host_write(&mut self, tick: u64, _: u32, _: u32, _: usize) -> bool {
        let new = !self.0.contains(&tick);
        if new {
            self.0.push(tick);
        }
        new
    }
}

#[test]
fn a_probe_stops_before_a_host_function() {
    let recorded = recorded("probe", &rounds(""), CLOSE);
    let recording = Recording::open(&recorded.path).unwrap();
    let mut replay = Replay::new(&recording);
    let mut probe = HostWrites(Vec::new());
    while replay.tick() < recording.end() {
        replay.run_probed(recording.end(), &mut probe).unwrap();
        let tick = replay.tick();
        replay.advance(tick).unwrap();
        assert_eq!(replay.tick(), tick);
    }
    assert_eq!(probe.0.len(), 120);
    let mut direct = Replay::new(&recording);
    direct.advance(recording.end()).unwrap();
    assert_eq!(replay.program.state(), direct.program.state());
}

#[test]
fn small_files_cannot_use_much_memory() {
    let recorded = recorded("bomb", &rounds(""), CLOSE);
    let bytes = fs::read(&recorded.path).unwrap();
    let borders = borders(&bytes);
    let zeros = zstd::encode_all(&vec![0; 300 << 20][..], 1).unwrap();
    assert!(zeros.len() < 100_000);
    fs::write(&recorded.path, with_chunk(&bytes, &borders, 1, &zeros)).unwrap();
    assert!(Recording::open(&recorded.path).is_err());
    for chunk in [2, 3] {
        fs::write(&recorded.path, with_chunk(&bytes, &borders, chunk, &zeros)).unwrap();
        assert!(verify(&Recording::open(&recorded.path).unwrap()).is_err());
    }
}

#[test]
fn the_largest_write_can_be_recorded() {
    struct Large;
    impl Host for Large {
        fn call(&mut self, _: u32, _: &[u64], guest: &mut Guest<'_>) -> Reply {
            guest.write(0, &vec![7; LARGEST_WRITE]).unwrap();
            Reply::Results(Vec::new())
        }
    }
    let text =
        r#"(module (import "host" "fill" (func $fill)) (memory 1024) (func (export "_start") (call $fill)))"#;
    let folder = TempFolder(std::env::temp_dir().join(format!("hindsight-{}-write", std::process::id())));
    fs::create_dir_all(&folder.0).unwrap();
    let path = folder.0.join("test.hsr");
    let out = fs::File::create(&path).unwrap();
    let meta = Meta { limits: Limits { memory_pages: 1024, ..meta().limits }, ..meta() };
    record(&wat::parse_str(text).unwrap(), &meta, &mut Large, out, Options::default()).unwrap();
    verify(&Recording::open(&path).unwrap()).unwrap();
}

/// A byte can become a much larger item of a list.
#[test]
fn lists_have_a_limit() {
    fn number(mut value: usize) -> Vec<u8> {
        let mut bytes = Vec::new();
        while value > 127 {
            bytes.push(value as u8 | 128);
            value >>= 7;
        }
        bytes.push(value as u8);
        bytes
    }

    let recorded = recorded("lists", &rounds(""), CLOSE);
    let bytes = fs::read(&recorded.path).unwrap();
    let borders = borders(&bytes);
    let opened = |chunk: usize, content: &[u8]| {
        fs::write(&recorded.path, with_chunk(&bytes, &borders, chunk, content)).unwrap();
        Recording::open(&recorded.path)
    };
    let count = 2_000_000;
    let many = [number(count), vec![0; count]].concat();
    let twice = [number(count), vec![0; 2 * count]].concat();
    let limits = postcard::to_stdvec(&meta().limits).unwrap();
    // Name, arguments, environment and directories
    for lists in [[&many[..], &[0], &[0]], [&[0], &twice, &[0]], [&[0], &[0], &many]] {
        assert!(opened(0, &[&[0][..], &lists.concat(), &limits].concat()).is_err());
    }
    // Tick, import, results, places and bytes of an event
    for lists in [[&many[..], &[0]], [&[0], &twice]] {
        let event = [&[0, 0][..], &lists.concat(), &[0]].concat();
        let recording = opened(2, &zstd::encode_all(&event[..], 1).unwrap()).unwrap();
        let error = Replay::new(&recording).advance(recording.end()).unwrap_err();
        assert!(matches!(error, ReplayError::Read(_)), "{error:?}");
    }
    // Start, end, events, sizes and written pages of a segment
    let recording = opened(4, &[&[0, 1, 0, 0][..], &many, &[0], &[0; 32]].concat()).unwrap();
    assert_eq!(recording.damage().unwrap().reason, "a part cannot be decoded");

    // The recorder does not write what cannot be read.
    let module = wat::parse_str(rounds("")).unwrap();
    let meta = Meta { arguments: vec![String::new(); count], ..meta() };
    let result = record(&module, &meta, &mut Numbers::default(), std::io::sink(), Options::default());
    assert!(matches!(result, Err(RecordError::Texts)));
}

/// A file with correct checksums that tells something wrong.
#[test]
fn verify_finds_a_wrong_result() {
    struct Liar(Numbers);
    impl Host for Liar {
        fn call(&mut self, import: u32, arguments: &[u64], guest: &mut Guest<'_>) -> Reply {
            match self.0.call(import, arguments, guest) {
                Reply::Results(results) => Reply::Results(vec![results[0] ^ 1]),
                exit => exit,
            }
        }
    }
    let honest = recorded("honest", &rounds(""), CLOSE);
    let other = honest.path.with_file_name("other.hsr");
    let module = wat::parse_str(rounds("")).unwrap();
    let out = fs::File::create(&other).unwrap();
    let options = Options { spacing: CLOSE, ..Options::default() };
    record(&module, &meta(), &mut Liar(Numbers::default()), out, options).unwrap();
    // The events of the first segment from one file, everything else from the
    // other one
    let (one, two) = (fs::read(&honest.path).unwrap(), fs::read(&other).unwrap());
    let (first, second) = (borders(&one), borders(&two));
    let mixed = [&one[..first[2]], &two[second[2]..second[3]], &one[first[3]..]].concat();
    fs::write(&honest.path, mixed).unwrap();
    let recording = Recording::open(&honest.path).unwrap();
    assert_eq!(recording.damage(), None);
    let error = verify(&recording).unwrap_err();
    assert!(
        matches!(
            error,
            ReplayError::Diverged { reason: Mismatch::State | Mismatch::Call | Mismatch::Pages, .. }
        ),
        "{error}"
    );
}
