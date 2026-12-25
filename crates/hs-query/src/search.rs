//! Searches through the segments of a recording.
//!
//! A search takes the segments one after the other, away from the start of the
//! search, and skips those in which nothing can be found. Each of the others
//! is replayed from the snapshot before it, a few at the same time.

use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;

use hs_record::{Recording, Replay, Segment};
use hs_vm::WASM_PAGE;

use crate::source::address;
use crate::timeline::SLICE;
use crate::watch::{Direction, Found, Outcome};
use crate::{Cancel, QueryError, Timeline, Watch};

/// The result of a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// The tick of the instruction, or nothing if there is none
    pub tick: Option<u64>,
    /// Segments up to the answer that were replayed, in the order of the search
    pub replayed: Vec<usize>,
    /// Number of segments up to the answer that were skipped with the help of the index
    pub skipped: usize,
}

/// Most bytes of the states that are replayed at the same time.
const BUDGET: usize = 2 << 30;
const MOST_THREADS: usize = 4;

impl Timeline<'_> {
    /// The last instruction before the state at tick `before` that fulfils the
    /// condition.
    ///
    /// # Errors
    ///
    /// Returns [`QueryError`] if there is no such tick, the recording cannot
    /// be replayed or the query was cancelled.
    pub fn last(&self, watch: &Watch, before: u64, cancel: &Cancel) -> Result<Answer, QueryError> {
        let recording = self.recording();
        check_range(recording, before)?;
        let count = match before {
            0 => 0,
            _ => recording.segment_at(before - 1).map_or(0, |index| index + 1),
        };
        let order = (0..count).rev();
        search(recording, watch, order, Direction::Backward, (0, before), cancel)
    }

    /// Whether a function was left between two ticks, or reached an instruction
    /// outside of the addresses `valid`. `frame` is its position in the list of
    /// called functions; 0 is the outermost one.
    ///
    /// # Errors
    ///
    /// As [`Self::last`].
    pub fn is_left(
        &self,
        frame: u32,
        valid: Option<&Range<u32>>,
        ticks: Range<u64>,
        cancel: &Cancel,
    ) -> Result<bool, QueryError> {
        let recording = self.recording();
        check_range(recording, ticks.end)?;
        if ticks.is_empty() {
            return Ok(false);
        }
        let module = recording.module();
        let outside = |pc: &u32| match (valid, address(module, *pc)) {
            (Some(valid), Some(address)) => !valid.contains(&address),
            _ => false,
        };
        let code = (0..module.code().len() as u32).filter(outside).collect();
        let segment = |tick| recording.segment_at(tick).unwrap_or(recording.len());
        let order = segment(ticks.start)..(segment(ticks.end - 1) + 1).min(recording.len());
        let range = (ticks.start, ticks.end);
        let watch = Watch::Steps { code, frame };
        let answer = search(recording, &watch, order, Direction::Forward, range, cancel)?;
        Ok(answer.tick.is_some())
    }

    /// The first instruction at tick `from` or later that fulfils the
    /// condition. A place in the code or a depth is also found in the last
    /// state of the recording.
    ///
    /// # Errors
    ///
    /// As [`Self::last`].
    pub fn first(&mut self, watch: &Watch, from: u64, cancel: &Cancel) -> Result<Answer, QueryError> {
        let recording = self.recording();
        check_range(recording, from)?;
        let end = recording.end();
        let order = recording.segment_at(from).unwrap_or(recording.len())..recording.len();
        let mut answer = search(recording, watch, order, Direction::Forward, (from, end), cancel)?;
        if answer.tick.is_none() && watch.is_place() {
            let mut last = Replay::new(recording);
            if let Some(index) = recording.len().checked_sub(1) {
                last.restore(index)?;
            }
            answer.tick = watch.holds(&last).then_some(end);
        }
        Ok(answer)
    }
}

fn check_range(recording: &Recording, tick: u64) -> Result<(), QueryError> {
    let end = recording.end();
    if tick > end { Err(QueryError::OutOfRange { tick, end }) } else { Ok(()) }
}

fn search(
    recording: &Recording,
    watch: &Watch,
    order: impl ExactSizeIterator<Item = usize> + Clone + Send,
    direction: Direction,
    range: (u64, u64),
    cancel: &Cancel,
) -> Result<Answer, QueryError> {
    cancel.check()?;
    let count = order.len();
    cancel.expect(count);
    let mut answer = Answer { tick: None, replayed: Vec::new(), skipped: 0 };
    if watch.is_impossible(recording.module()) {
        answer.skipped = count;
        return Ok(answer);
    }
    // Each thread takes the next segment. A result ends all work on segments
    // that are further away.
    let queue = Mutex::new((order.clone().enumerate(), vec![false; count]));
    let nearest = AtomicUsize::new(usize::MAX);
    let work = || {
        let mut results = Vec::new();
        loop {
            let (position, index) = {
                let mut queue = queue.lock().unwrap_or_else(PoisonError::into_inner);
                let (order, skipped) = &mut *queue;
                let Some((position, index)) = order.next() else { return results };
                if nearest.load(Ordering::Relaxed) < position {
                    return results;
                }
                if recording.segment(index).is_some_and(|segment| watch.misses(segment)) {
                    skipped[position] = true;
                    cancel.advance();
                    continue;
                }
                (position, index)
            };
            let stop = || nearest.load(Ordering::Relaxed) < position;
            let found = scan(recording, watch, index, direction, range, cancel, stop);
            cancel.advance();
            // An error counts like a result: only what is nearer can still
            // answer the question.
            if !matches!(found, Ok(Found::Nothing)) {
                nearest.fetch_min(position, Ordering::Relaxed);
                results.push((position, found));
            }
        }
    };
    let results: Vec<_> = thread::scope(|scope| {
        let workers: Vec<_> = (0..threads(recording)).map(|_| scope.spawn(work)).collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
            .collect()
    });
    // Threads may have looked at segments behind the answer. They do not
    // count, so that the numbers are the same every time.
    let nearest = results.into_iter().min_by_key(|(position, _)| *position);
    let (_, skipped) = queue.into_inner().unwrap_or_else(PoisonError::into_inner);
    let last = match &nearest {
        Some((position, _)) => *position + 1,
        None => count,
    };
    let replayed = order.zip(skipped).take(last).filter(|(_, skipped)| !skipped);
    answer.replayed = replayed.map(|(index, _)| index).collect();
    answer.skipped = last - answer.replayed.len();
    if let Some((_, found)) = nearest
        && let Found::At(tick) = found?
    {
        answer.tick = Some(tick);
    }
    Ok(answer)
}

/// Number of segments that can be replayed at the same time.
fn threads(recording: &Recording) -> usize {
    let memory = |segment: &Segment| segment.memory_pages.iter().map(|size| *size as usize * WASM_PAGE).sum();
    let memory: usize = recording.segments().map(memory).max().unwrap_or(0);
    let size = memory + recording.meta().limits.stack_slots as usize * 8 + (1 << 20);
    thread::available_parallelism().map_or(1, usize::from).min(MOST_THREADS).min(BUDGET / size).max(1)
}

/// Replays one segment.
fn scan(
    recording: &Recording,
    watch: &Watch,
    index: usize,
    direction: Direction,
    (from, end): (u64, u64),
    cancel: &Cancel,
    stop: impl Fn() -> bool,
) -> Result<Found, QueryError> {
    cancel.check()?;
    let mut replay = Replay::new(recording);
    if let Some(before) = index.checked_sub(1) {
        replay.restore(before)?;
    }
    let end = recording.segment(index).map_or(end, |segment| segment.end.min(end));
    watch.search(recording.module(), direction, from, |run| -> Outcome {
        let mut found = Found::Nothing;
        while replay.tick() < end {
            cancel.check()?;
            // Someone else has a better result.
            if stop() {
                return Ok(Found::Nothing);
            }
            let slice = end.min(replay.tick() + SLICE);
            found = run(&mut replay, slice)?;
            if direction == Direction::Forward && found != Found::Nothing {
                break;
            }
        }
        Ok(found)
    })
}
