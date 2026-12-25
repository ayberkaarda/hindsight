//! Measures recording, seeking and searching for several distances between
//! snapshots: `measure MODULE [ARGUMENT]...`. Results are in
//! `docs/internals/time-travel.md`.

#![allow(clippy::unwrap_used, reason = "a tool for developers")]

use std::fs::File;
use std::io::BufWriter;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hs_query::{Cancel, Timeline, Watch};
use hs_record::{Guest, Host, Meta, Options, Program, Recording, Reply, Spacing, Stop, record};
use hs_vm::{Limits, Module};
use hs_wasi::{Config, Wasi};

const QUESTIONS: usize = 60;
/// Least and most million ticks between snapshots, and ticks for each page
const SPACINGS: [(u64, u64, u64); 3] = [(50, 200, 10_000), (50, 400, 20_000), (100, 800, 40_000)];

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let bytes = std::fs::read(&arguments[0]).unwrap();
    let module = Arc::new(Module::new(&bytes).unwrap());
    let host = || {
        let config = Config {
            arguments: arguments.clone(),
            input: Box::new(std::io::empty()),
            output: Box::new(std::io::sink()),
            ..Config::new("measure")
        };
        Wasi::new(&module, config).unwrap()
    };
    let (mut plain, ticks) = without_recording(&module, &mut host());
    println!("{ticks} instructions");
    for (least, most, per_page) in SPACINGS {
        let path = std::env::temp_dir().join(format!("hindsight-measure-{}.hsr", std::process::id()));
        let meta = Meta {
            name: "measure".to_owned(),
            arguments: arguments.clone(),
            environment: Vec::new(),
            directories: Vec::new(),
            limits: Limits::default(),
        };
        let spacing = Spacing { least: least * 1_000_000, most: most * 1_000_000, per_page };
        let start = Instant::now();
        let out = BufWriter::new(File::create(&path).unwrap());
        let summary =
            record(&bytes, &meta, &mut host(), out, Options { spacing, ..Options::default() }).unwrap();
        let recorded = start.elapsed();
        // Before and after, because the speed of the computer changes
        let (after, _) = without_recording(&module, &mut host());
        let factor = recorded.as_secs_f64() * 2.0 / (plain + after).as_secs_f64();
        plain = after;
        println!(
            "{least} to {most} million, {per_page} for each page: {} segments, {} MB, recording {:.1} s = {factor:.2}x",
            summary.segments,
            summary.bytes / 1_000_000,
            recorded.as_secs_f64(),
        );
        questions(&Recording::open(&path).unwrap());
        std::fs::remove_file(path).unwrap();
    }
}

fn without_recording(module: &Arc<Module>, host: &mut Wasi) -> (Duration, u64) {
    let mut program = Program::new(Arc::clone(module), Limits::default()).unwrap();
    let start = Instant::now();
    while let Stop::Host(call) = program.advance(u64::MAX).unwrap() {
        let machine = &mut program.machine;
        let count = machine.store.func_type(call.func).unwrap().params.len();
        let arguments = machine.host_arguments(count).to_vec();
        let memory = machine.store.memory_of(call.instance).unwrap();
        match host.call(call.id, &arguments, &mut Guest::new(machine.store.memory_mut(memory))) {
            Reply::Results(results) => machine.finish_host_call(&results).unwrap(),
            Reply::Exit(_) => break,
        }
    }
    (start.elapsed(), program.machine.tick())
}

fn questions(recording: &Recording) {
    let cancel = Cancel::default();
    let mut random = 0x9e37_79b9_7f4a_7c15_u64;
    let mut below = |end: u64| {
        random = random.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        ((u128::from(random) * u128::from(end)) >> 64) as u64
    };
    let end = recording.end();
    let mut last = Timeline::new(recording);
    last.seek(end, &cancel).unwrap();
    let size = last.state().program.machine.store.memory(0).unwrap().bytes().len() as u64;

    let mut far = Vec::new();
    let mut near = Vec::new();
    let mut back = Vec::new();
    let mut writes = Vec::new();
    let mut found = 0;
    for _ in 0..QUESTIONS {
        let tick = below(end);
        let mut timeline = Timeline::new(recording);
        far.push(time(|| seek(&mut timeline, tick)));
        let moved = (tick + below(20_000_000)).min(end);
        near.push(time(|| seek(&mut timeline, moved)));
        back.push(time(|| seek(&mut timeline, moved.saturating_sub(1))));
        let watch = Watch::Memory { memory: 0, start: below(size) as u32 & !7, length: 8 };
        writes.push(time(|| {
            found += usize::from(timeline.last(&watch, tick, &cancel).unwrap().tick.is_some())
        }));
    }
    report("seek anywhere", far);
    report("seek up to 20 million further", near);
    report("one step back", back);
    report(&format!("last write, {found} of {QUESTIONS} found"), writes);
}

fn seek(timeline: &mut Timeline<'_>, tick: u64) {
    let replay = timeline.seek(tick, &Cancel::default()).unwrap();
    assert_eq!(replay.tick(), tick);
}

fn time(work: impl FnOnce()) -> f64 {
    let start = Instant::now();
    work();
    start.elapsed().as_secs_f64() * 1e3
}

fn report(name: &str, mut times: Vec<f64>) {
    times.sort_by(f64::total_cmp);
    let at = |part: usize| times[(times.len() - 1) * part / 100];
    println!("  {name}: median {:.0} ms, p95 {:.0} ms, most {:.0} ms", at(50), at(95), at(100));
}
