//! Runs a program once and writes down everything a replay needs.

use std::io::{self, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use hs_vm::{CallError, HostCall, Memory, Module};

use crate::chunk::{self, Kind};
use crate::hash::Pages;
use crate::model::{MOST_RESULTS, MOST_TEXTS, MOST_WRITES};
use crate::open::{LARGEST_MODULE, within_limits};
use crate::program::{Program, StartError, Stop};
use crate::writer::{Part, Writer, Written};
use crate::{Event, Guest, Hash, Host, Meta, Outcome, PAGE, PageRuns, Reply};

/// Distance between snapshots, in ticks. A snapshot costs time and space in
/// proportion to the written pages; a larger distance makes a seek slower.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spacing {
    /// No snapshot comes earlier than this
    pub least: u64,
    /// No snapshot comes much later than this
    pub most: u64,
    /// In between, each written page moves the snapshot by this many ticks
    pub per_page: u64,
}

impl Default for Spacing {
    fn default() -> Self {
        Self { least: 50_000_000, most: 400_000_000, per_page: 20_000 }
    }
}

/// How to record.
#[derive(Debug, Clone, Copy, Default)]
pub struct Options<'a> {
    /// Distance between snapshots
    pub spacing: Spacing,
    /// Ends the recording when it becomes `true`
    pub stop: Option<&'a AtomicBool>,
    /// Runs without compiled code. The recording is the same.
    pub interpret: bool,
}

/// The result of a recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    /// How the program ended
    pub outcome: Outcome,
    /// Number of executed instructions
    pub ticks: u64,
    /// Number of calls that left the machine
    pub events: u64,
    /// Number of segments
    pub segments: u64,
    /// Size of the file
    pub bytes: u64,
    /// Hash of the last state
    pub hash: Hash,
}

/// Why a program could not be recorded.
#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    /// The program did not start.
    #[error(transparent)]
    Start(#[from] StartError),
    /// The limits are higher than a reader of the recording accepts.
    #[error("the module is too large, or the limits are higher than the highest ones")]
    Limits,
    /// The program gets more texts than a reader of the recording accepts.
    #[error("the program has too many arguments, environment variables or directories")]
    Texts,
    /// The file could not be written.
    #[error("the recording could not be written")]
    Io(#[from] io::Error),
    /// A part of the recording could not be encoded.
    #[error("a part of the recording could not be encoded")]
    Encode(#[source] postcard::Error),
    /// The host gave an answer that does not fit the function.
    #[error("a host function gave a wrong answer")]
    Answer(#[source] CallError),
    /// A host function wrote more than a recording can hold for one call.
    #[error("a host function returned or wrote too much in one call")]
    EventTooLarge,
    /// The thread that writes the file has ended without a result.
    #[error("the part that writes the file has failed")]
    Writer,
}

/// Events are held in memory until the next snapshot, up to this many bytes.
const MOST_EVENT_BYTES: usize = 16 << 20;
/// Largest encoded event. Host functions limit what one call transfers.
const LARGEST_EVENT: usize = 64 << 20;
/// Most bytes that a host function can write with one call of
/// [`Guest::write`], if it writes nothing else.
pub const LARGEST_WRITE: usize = LARGEST_EVENT - 1024;
/// Most bytes of all events in a segment.
pub(crate) const LARGEST_EVENTS: u64 = (MOST_EVENT_BYTES + LARGEST_EVENT) as u64;
/// How often written pages are counted and the stop flag is read.
const SLICE: u64 = 10_000_000;

/// Runs a program and writes its recording.
///
/// # Errors
///
/// Returns [`RecordError`] if the module is not a program or the file cannot
/// be written. A program that fails is not an error; see [`Summary::outcome`].
pub fn record(
    module: &[u8],
    meta: &Meta,
    host: &mut dyn Host,
    mut out: impl Write + Send + 'static,
    options: Options<'_>,
) -> Result<Summary, RecordError> {
    if !within_limits(meta.limits) || module.len() as u64 > LARGEST_MODULE {
        return Err(RecordError::Limits);
    }
    if [meta.arguments.len(), meta.environment.len(), meta.directories.len()].iter().any(|n| *n > MOST_TEXTS)
    {
        return Err(RecordError::Texts);
    }
    let parsed = Arc::new(Module::new(module).map_err(StartError::from)?);
    let mut program = Program::new(parsed, meta.limits)?;
    if options.interpret {
        program.interpret();
    }
    let mut pages = Pages::new(program.machine.store.memories());
    collect(&mut program, |memory, size, runs, bytes| {
        pages.resize(memory, size);
        for (page, bytes) in runs.pages().zip(bytes.as_chunks::<PAGE>().0) {
            pages.set(memory, page as usize, bytes);
        }
    });

    chunk::write_header(&mut out)?;
    let meta = postcard::to_stdvec(meta).map_err(RecordError::Encode)?;
    let mut bytes = chunk::HEADER + chunk::write_chunk(&mut out, Kind::Meta, &meta)?;
    bytes += chunk::write_chunk(&mut out, Kind::Module, &chunk::compress(&[module])?)?;
    out.flush()?;

    let mut recorder = Recorder {
        program,
        writer: Writer::start(out, pages, bytes)?,
        spacing: options.spacing,
        start: 0,
        events: Vec::new(),
        event_count: 0,
        all_events: 0,
        snapshots: 0,
    };
    // An error of the writer thread is the reason for everything after it.
    let result = recorder.run(host, options.stop);
    let Written { bytes, segments, hash } = recorder.writer.finish(result.as_ref().ok().copied())?;
    Ok(Summary {
        outcome: result?,
        ticks: recorder.program.machine.tick(),
        events: recorder.all_events,
        segments,
        bytes,
        hash,
    })
}

struct Recorder {
    program: Program,
    writer: Writer,
    spacing: Spacing,
    /// Tick of the last snapshot
    start: u64,
    /// Encoded events since then
    events: Vec<u8>,
    event_count: u64,
    all_events: u64,
    snapshots: u64,
}

impl Recorder {
    fn run(&mut self, host: &mut dyn Host, stop: Option<&AtomicBool>) -> Result<Outcome, RecordError> {
        let slice = SLICE.min(self.spacing.least.max(1));
        let mut limit = slice;
        let outcome = loop {
            match self.program.advance(limit).map_err(StartError::from)? {
                Stop::Limit => {
                    if self.is_due() && !self.snapshot() {
                        return Err(RecordError::Writer);
                    }
                    limit += slice;
                }
                Stop::Host(call) => {
                    if let Some(code) = self.call(call, host)? {
                        break Outcome::Exited(code);
                    }
                    if self.events.len() >= MOST_EVENT_BYTES && !self.snapshot() {
                        return Err(RecordError::Writer);
                    }
                }
                Stop::Returned => break Outcome::Returned,
                Stop::Trapped(trap) => break Outcome::Trapped(trap),
            }
            if stop.is_some_and(|stop| stop.load(Ordering::Relaxed)) {
                break Outcome::Stopped;
            }
        };
        // The end always has a snapshot: it is where a search begins.
        if !self.snapshot() {
            return Err(RecordError::Writer);
        }
        Ok(outcome)
    }

    fn is_due(&self) -> bool {
        let distance = self.program.machine.tick() - self.start;
        if distance < self.spacing.least || distance >= self.spacing.most {
            return distance >= self.spacing.most;
        }
        let store = &self.program.machine.store;
        let written = (0..store.memories() as u32).filter_map(|memory| store.memory(memory));
        distance >= written.map(|memory| memory.count_written() as u64).sum::<u64>() * self.spacing.per_page
    }

    fn call(&mut self, call: HostCall, host: &mut dyn Host) -> Result<Option<u32>, RecordError> {
        let machine = &mut self.program.machine;
        let tick = machine.tick();
        let count = machine.store.func_type(call.func).map_or(0, |ty| ty.params.len());
        let arguments = machine.host_arguments(count).to_vec();
        let memory = machine.store.memory_of(call.instance);
        let memory = memory.and_then(|address| machine.store.memory_mut(address));
        let mut guest = Guest::new(memory);
        let results = match host.call(call.id, &arguments, &mut guest) {
            Reply::Exit(code) if guest.writes.is_empty() => return Ok(Some(code)),
            // The program would never see it, and a replay would miss it.
            Reply::Exit(_) => return Err(RecordError::Answer(CallError::Values(call.func))),
            Reply::Results(results) => results,
        };
        let event = Event { tick, import: call.id, results, writes: guest.writes };
        machine.finish_host_call(&event.results).map_err(RecordError::Answer)?;
        let before = self.events.len();
        self.events =
            postcard::to_extend(&event, std::mem::take(&mut self.events)).map_err(RecordError::Encode)?;
        if self.events.len() - before > LARGEST_EVENT
            || event.results.len() > MOST_RESULTS
            || event.writes.len() > MOST_WRITES
        {
            return Err(RecordError::EventTooLarge);
        }
        self.event_count += 1;
        self.all_events += 1;
        Ok(None)
    }

    /// Ends the segment. Returns `false` if the writer has failed.
    fn snapshot(&mut self) -> bool {
        let state = self.program.state();
        let end = state.machine.tick;
        if self.snapshots > 0 && end == self.start {
            return true;
        }
        self.snapshots += 1;
        let mut written = Vec::new();
        collect(&mut self.program, |_, _, runs, bytes| written.push((runs, bytes)));
        let start = std::mem::replace(&mut self.start, end);
        let events = std::mem::take(&mut self.events);
        let event_count = std::mem::take(&mut self.event_count);
        self.writer.send(Part { start, events, event_count, state, written })
    }
}

/// Copies the written pages of every memory and starts a new map. The function
/// gets the number of the memory, its size, the pages and their bytes.
fn collect(program: &mut Program, mut take: impl FnMut(usize, usize, PageRuns, Vec<u8>)) {
    for address in 0..program.machine.store.memories() {
        let Some(memory) = program.machine.store.memory_mut(address as u32) else { continue };
        let runs: PageRuns = memory.written_pages().collect();
        let mut bytes = Vec::with_capacity(runs.len() * PAGE);
        runs.pages()
            .filter_map(|page| Memory::tracked_page(memory, page))
            .for_each(|page| bytes.extend(page));
        memory.clear_written();
        take(address, memory.tracked_pages() as usize, runs, bytes);
    }
}
