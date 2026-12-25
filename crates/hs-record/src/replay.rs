//! Runs a recording again. No function outside the machine is called.

use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};

use hs_vm::{CallError, Probe, StateError};

use crate::hash::Pages;
use crate::open::{Events, SavedPages, pages_size};
use crate::program::{Program, Stop};
use crate::{Event, Hash, Outcome, PAGE, PageRuns, Recording, SavedState};

/// Why a replay cannot go on.
#[derive(Debug, thiserror::Error)]
pub enum ReplayError {
    /// The file could not be read or decoded.
    #[error("a part of the recording cannot be read")]
    Read(#[from] io::Error),
    /// A snapshot does not belong to the module.
    #[error(transparent)]
    State(#[from] StateError),
    /// The program did something else than in the recording.
    #[error("the replay differs from the recording at tick {tick}: {reason}")]
    Diverged {
        /// The tick at which it was noticed
        tick: u64,
        /// What is different
        reason: Mismatch,
    },
}

/// What is different between a recording and its replay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Mismatch {
    /// A call without an event, or an event without its call
    #[error("the calls of host functions are different")]
    Call,
    /// The results of an event do not fit the function or the memory
    #[error("an event does not fit the called function")]
    Event,
    /// The program ends too early or in another way
    #[error("the program ends in another way")]
    End,
    /// The state at the end of a segment has another hash
    #[error("the state has another hash")]
    State,
    /// The program wrote other pages than the segment says
    #[error("other pages were written")]
    Pages,
    /// The snapshot does not contain the state it was taken from
    #[error("the snapshot has another hash")]
    Snapshot,
}

/// A call of a host function during a replay.
#[derive(Debug, Clone, Copy)]
pub struct ReplayedCall<'a> {
    recording: &'a Recording,
    program: &'a Program,
    /// What the call returned and wrote
    pub event: &'a Event,
}

impl<'a> ReplayedCall<'a> {
    /// Module and name of the function.
    #[must_use]
    pub fn function(&self) -> Option<(&'a str, &'a str)> {
        let import = self.recording.module().imports().get(self.event.import as usize)?;
        Some((&import.module, &import.name))
    }

    /// The first `count` arguments.
    #[must_use]
    pub fn arguments(&self, count: usize) -> &'a [u64] {
        self.program.machine.host_arguments(count)
    }

    /// Bytes in the memory of the program at the time of the call.
    #[must_use]
    pub fn memory(&self, address: u32, length: u32) -> Option<&'a [u8]> {
        let store = &self.program.machine.store;
        store.memory(store.memory_of(self.program.machine.instance())?)?.slice(address, length).ok()
    }
}

/// A program that takes the results of host functions from a recording.
#[derive(Debug, Clone)]
pub struct Replay<'r> {
    recording: &'r Recording,
    /// The program. Reading it is always possible; run it with
    /// [`Replay::advance`].
    pub program: Program,
    /// The segment that `events` belongs to
    segment: Option<usize>,
    events: Events,
    /// The event of a call before which a probe stopped
    pending: Option<Event>,
}

impl<'r> Replay<'r> {
    /// A replay at tick 0.
    #[must_use]
    pub fn new(recording: &'r Recording) -> Self {
        let mut program = recording.initial().clone();
        clear_written(&mut program);
        Self { recording, program, segment: None, events: Events::default(), pending: None }
    }

    /// The current tick.
    #[must_use]
    pub fn tick(&self) -> u64 {
        self.program.machine.tick()
    }

    /// Bytes of memory that a copy of this state needs, about.
    #[must_use]
    pub fn size(&self) -> usize {
        let store = &self.program.machine.store;
        let limits = store.limits();
        let memories = (0..store.memories() as u32).filter_map(|address| store.memory(address));
        let memories: usize = memories.map(|memory| memory.bytes().len()).sum();
        let tables = if store.has_tables() { limits.table_entries as usize * 8 } else { 0 };
        (1 << 20) + limits.stack_slots as usize * 8 + memories + tables + self.events.size()
    }

    /// Goes to the end of a segment with the help of its snapshot.
    ///
    /// # Errors
    ///
    /// Returns [`ReplayError`] if a snapshot cannot be read. The replay must
    /// not be used any more then.
    pub fn restore(&mut self, segment: usize) -> Result<(), ReplayError> {
        let recording = self.recording;
        let complete = |index: &usize| recording.segment(*index).is_some_and(|found| found.complete);
        let first = (0..=segment).rev().find(complete);
        let initial = &recording.initial().machine.store;
        // From the last snapshot back, so that each page is written once.
        let mut done: Vec<Vec<bool>> = Vec::new();
        let mut end = segment + 1;
        while end > first.unwrap_or(0) {
            let (start, snapshots) = load_group(recording, first.unwrap_or(0), end, segment)?;
            if end == segment + 1 {
                let (state, _) = snapshots.last().ok_or(StateError("a snapshot"))?;
                let state: SavedState = postcard::from_bytes(state)
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
                let expected = recording.segment(segment).ok_or(StateError("a snapshot"))?;
                if state.machine.memory_pages != expected.memory_pages || state.machine.tick != expected.end {
                    return Err(StateError("the snapshot belongs to another segment").into());
                }
                self.program.restore(&state)?;
                for address in 0..self.program.machine.store.memories() as u32 {
                    let Some(memory) = self.program.machine.store.memory_mut(address) else { continue };
                    memory.clear();
                    if let (None, Some(initial)) = (first, initial.memory(address)) {
                        memory.write(0, initial.bytes()).map_err(|_| StateError("the size of a memory"))?;
                    }
                    done.push(vec![false; memory.tracked_pages() as usize]);
                }
            }
            for (memory, page, bytes) in snapshots.iter().rev().flat_map(|(_, pages)| pages.iter()) {
                let done = done.get_mut(memory).and_then(|done| done.get_mut(page as usize));
                let done = done.ok_or(StateError("the size of a memory"))?;
                if !*done {
                    *done = true;
                    let memory = self.program.machine.store.memory_mut(memory as u32);
                    memory
                        .and_then(|memory| memory.write(page * PAGE as u32, bytes).ok())
                        .ok_or(StateError("the size of a memory"))?;
                }
            }
            end = start;
        }
        clear_written(&mut self.program);
        self.segment = None;
        self.pending = None;
        Ok(())
    }

    /// Runs forward to a tick, or to the end of the recording if that comes
    /// first.
    ///
    /// # Errors
    ///
    /// Returns [`ReplayError`] if the program does something else than in the
    /// recording.
    pub fn advance(&mut self, tick: u64) -> Result<(), ReplayError> {
        self.run_with(tick, |_| Ok(()))
    }

    /// The same, and shows every call of a host function before its results
    /// are written.
    ///
    /// # Errors
    ///
    /// As [`Self::advance`]. An error of `observe` ends the run, too.
    pub fn run_with(
        &mut self,
        tick: u64,
        observe: impl FnMut(&ReplayedCall<'_>) -> io::Result<()>,
    ) -> Result<(), ReplayError> {
        self.run(tick, &mut (), observe)
    }

    /// The same as [`Self::advance`], and shows every instruction and every
    /// write of a host function to a probe. The run ends early if the probe
    /// wants it.
    ///
    /// # Errors
    ///
    /// As [`Self::advance`].
    pub fn run_probed<P: Probe>(&mut self, tick: u64, probe: &mut P) -> Result<(), ReplayError> {
        self.run(tick, probe, |_| Ok(()))
    }

    fn run<P: Probe>(
        &mut self,
        tick: u64,
        probe: &mut P,
        mut observe: impl FnMut(&ReplayedCall<'_>) -> io::Result<()>,
    ) -> Result<(), ReplayError> {
        let limit = tick.min(self.recording.end());
        loop {
            // A call before which a probe stopped is still waiting.
            if self.tick() >= limit {
                return Ok(());
            }
            let stop = if P::ACTIVE {
                self.program.advance_probed(limit, probe)
            } else {
                self.program.advance(limit)
            };
            match stop.map_err(|_| self.diverged(Mismatch::End))? {
                Stop::Limit => return Ok(()),
                Stop::Returned if self.tick() == self.recording.end() => return Ok(()),
                Stop::Host(call) => {
                    let event = match self.pending.take() {
                        Some(event) => event,
                        None => self.next_event()?,
                    };
                    if event.tick != self.tick() || event.import != call.id {
                        return Err(self.diverged(Mismatch::Call));
                    }
                    if P::ACTIVE && self.stops(&event, call.instance, probe) {
                        self.pending = Some(event);
                        return Ok(());
                    }
                    observe(&ReplayedCall {
                        recording: self.recording,
                        program: &self.program,
                        event: &event,
                    })?;
                    self.apply(&event, call.instance).map_err(|_| self.diverged(Mismatch::Event))?;
                }
                Stop::Returned | Stop::Trapped(_) => return Err(self.diverged(Mismatch::End)),
            }
        }
    }

    fn stops<P: Probe>(&self, event: &Event, instance: u32, probe: &mut P) -> bool {
        let Some(memory) = self.program.machine.store.memory_of(instance) else { return false };
        let mut stop = false;
        for (address, bytes) in event.writes.iter() {
            stop |= probe.host_write(event.tick, memory, address, bytes.len());
        }
        stop
    }

    fn diverged(&self, reason: Mismatch) -> ReplayError {
        ReplayError::Diverged { tick: self.tick(), reason }
    }

    fn next_event(&mut self) -> Result<Event, ReplayError> {
        let tick = self.tick();
        let current = self.segment.and_then(|index| self.recording.segment(index));
        if !current.is_some_and(|segment| (segment.start..segment.end).contains(&tick)) {
            let index = self.recording.segment_at(tick).ok_or_else(|| self.diverged(Mismatch::Call))?;
            self.events = self.recording.events(index)?;
            self.segment = Some(index);
        }
        let event = self.events.next().ok_or_else(|| self.diverged(Mismatch::Call))?;
        Ok(event.map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?)
    }

    fn apply(&mut self, event: &Event, instance: u32) -> Result<(), CallError> {
        let machine = &mut self.program.machine;
        let address = machine.store.memory_of(instance);
        if !event.writes.is_valid() {
            return Err(CallError::Values(event.import));
        }
        for (start, bytes) in event.writes.iter() {
            let memory = address.and_then(|address| machine.store.memory_mut(address));
            memory
                .and_then(|memory| memory.write(start, bytes).ok())
                .ok_or(CallError::Values(event.import))?;
        }
        machine.finish_host_call(&event.results)
    }

    /// Compares how the program goes on after the last tick with the outcome.
    fn check_end(&mut self) -> Result<(), ReplayError> {
        let Some(outcome) = self.recording.outcome() else { return Ok(()) };
        if outcome == Outcome::Stopped {
            return Ok(());
        }
        let mut next = self.program.clone();
        let stop = next.advance(self.recording.end() + 1).map_err(|_| self.diverged(Mismatch::End))?;
        let same = match (outcome, stop) {
            (Outcome::Returned, Stop::Returned) => true,
            (Outcome::Trapped(expected), Stop::Trapped(trap)) => expected == trap,
            // The code is the only argument of the function that ends a program.
            (Outcome::Exited(code), Stop::Host(_)) => next.machine.host_arguments(1) == [u64::from(code)],
            _ => false,
        };
        if same { Ok(()) } else { Err(self.diverged(Mismatch::End)) }
    }
}

/// Most bytes of the pages that are loaded at the same time.
const GROUP: u64 = 512 << 20;
/// Below this size starting threads takes longer than loading.
const SMALL: u64 = 2 << 20;
/// Most threads that load snapshots.
const LOADERS: usize = 8;

/// The encoded state and the pages of a snapshot.
type Loaded = (Vec<u8>, SavedPages);

/// Loads the snapshots before `end`, but none before `first`. Returns the
/// number of the first loaded one. Reading and expanding them takes most of
/// the time of a restore, so it happens on several threads.
///
/// Only the last state of the whole chain is needed, so all others are empty.
fn load_group(
    recording: &Recording,
    first: usize,
    end: usize,
    last: usize,
) -> io::Result<(usize, Vec<Loaded>)> {
    let mut start = end;
    let mut size = 0;
    while start > first {
        let more = recording.segment(start - 1).map_or(0, pages_size);
        if size + more > GROUP && start < end {
            break;
        }
        size += more;
        start -= 1;
    }
    let threads = LOADERS.min(end - start).min(std::thread::available_parallelism().map_or(1, usize::from));
    let load = |index| {
        let (state, pages) = recording.snapshot_parts(index)?;
        io::Result::Ok((if index == last { state } else { Vec::new() }, pages))
    };
    if threads < 2 || size < SMALL {
        return Ok((start, (start..end).map(load).collect::<Result<_, _>>()?));
    }
    let next = AtomicUsize::new(start);
    let work = || {
        let mut loaded = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            if index >= end {
                return Ok(loaded);
            }
            loaded.push((index, load(index)?));
        }
    };
    let results: Vec<io::Result<Vec<(usize, Loaded)>>> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        workers
            .into_iter()
            .map(|worker| worker.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
            .collect()
    });
    let mut all = Vec::new();
    for result in results {
        all.extend(result?);
    }
    all.sort_unstable_by_key(|(index, _)| *index);
    Ok((start, all.into_iter().map(|(_, snapshot)| snapshot).collect()))
}

fn clear_written(program: &mut Program) {
    for address in 0..program.machine.store.memories() as u32 {
        if let Some(memory) = program.machine.store.memory_mut(address) {
            memory.clear_written();
        }
    }
}

impl Recording {
    /// The number of the segment in which the instruction after `tick` is
    /// executed.
    #[must_use]
    pub fn segment_at(&self, tick: u64) -> Option<usize> {
        let (mut low, mut high) = (0, self.len());
        while low < high {
            let middle = usize::midpoint(low, high);
            if self.segment(middle)?.end > tick { high = middle } else { low = middle + 1 }
        }
        (low < self.len()).then_some(low)
    }
}

/// The result of [`verify`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verified {
    /// Number of compared segments
    pub segments: usize,
    /// Number of executed instructions
    pub ticks: u64,
    /// Hash of the last state
    pub hash: Hash,
}

/// Replays a recording from tick 0 and compares the state, the written pages
/// and the snapshot at the end of each segment, and the outcome.
///
/// # Errors
///
/// Returns [`ReplayError`] at the first difference.
pub fn verify(recording: &Recording) -> Result<Verified, ReplayError> {
    let mut replay = Replay::new(recording);
    let memories = replay.program.machine.store.memories();
    let mut replayed = Pages::new(memories);
    for (memory, page, bytes) in all_pages(&replay.program) {
        replayed.resize(memory, page as usize + 1);
        replayed.set(memory, page as usize, bytes);
    }
    // The same memory, built from the snapshots only
    let mut saved = replayed.clone();
    let mut hash = Hash([0; 32]);
    let encoding = |error| io::Error::new(io::ErrorKind::InvalidData, error);

    for (index, segment) in recording.segments().enumerate() {
        replay.advance(segment.end)?;
        // Every event of the file must have been used.
        if replay.segment != Some(index) {
            (replay.events, replay.segment) = (recording.events(index)?, Some(index));
        }
        if replay.events.taken != segment.events || !replay.events.is_empty() {
            return Err(replay.diverged(Mismatch::Call));
        }
        let store = &replay.program.machine.store;
        for (address, expected) in segment.written.iter().enumerate() {
            let Some(memory) = store.memory(address as u32) else { continue };
            replayed.resize(address, memory.tracked_pages() as usize);
            for page in memory.written_pages() {
                if let Some(bytes) = memory.tracked_page(page) {
                    replayed.set(address, page as usize, bytes);
                }
            }
            if memory.written_pages().collect::<PageRuns>() != *expected {
                return Err(replay.diverged(Mismatch::Pages));
            }
        }
        clear_written(&mut replay.program);
        let state = replay.program.state();
        hash = replayed.hash(&state).map_err(encoding)?;
        if hash != segment.hash {
            return Err(replay.diverged(Mismatch::State));
        }

        let snapshot = recording.snapshot(index)?;
        // The state is compared before its sizes are used.
        if snapshot.state != state {
            return Err(replay.diverged(Mismatch::Snapshot));
        }
        if segment.complete {
            saved.clear();
        }
        for (memory, pages) in state.machine.memory_pages.iter().enumerate() {
            saved.resize(memory, *pages as usize * (hs_vm::WASM_PAGE / PAGE));
        }
        for (memory, page, bytes) in snapshot.pages() {
            saved.set(memory, page as usize, bytes);
        }
        if saved.hash(&state).map_err(encoding)? != hash {
            return Err(replay.diverged(Mismatch::Snapshot));
        }
    }
    replay.check_end()?;
    Ok(Verified { segments: recording.len(), ticks: replay.tick(), hash })
}

fn all_pages(program: &Program) -> impl Iterator<Item = (usize, u32, &[u8])> {
    let store = &program.machine.store;
    let memories = (0..store.memories()).filter_map(|address| Some((address, store.memory(address as u32)?)));
    memories.flat_map(|(address, memory)| {
        (0..memory.tracked_pages())
            .filter_map(move |page| Some((address, page, &memory.tracked_page(page)?[..])))
    })
}
