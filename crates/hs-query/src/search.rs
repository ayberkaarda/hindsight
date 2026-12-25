//! Searches through the segments of a recording.
//!
//! A search takes the segments one after the other, away from the start of the
//! search, and skips those in which nothing can be found. Each of the others
//! is replayed from the snapshot before it. If the first one gives no result,
//! several are replayed at the same time.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use hs_record::{Recording, Replay};

use crate::timeline::{SLICE, size};
use crate::watch::{Direction, Found, Outcome};
use crate::{Cancel, QueryError, Timeline, Watch};

/// The result of a search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    /// The tick of the instruction, or nothing if there is none
    pub tick: Option<u64>,
    /// Number of segments that were replayed
    pub scanned: usize,
    /// Number of segments that were skipped with the help of the index
    pub skipped: usize,
}

/// Most bytes of the states that are replayed at the same time.
const BUDGET: usize = 2 << 30;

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
    order: impl Iterator<Item = usize>,
    direction: Direction,
    range: (u64, u64),
    cancel: &Cancel,
) -> Result<Answer, QueryError> {
    cancel.check()?;
    let mut answer = Answer { tick: None, scanned: 0, skipped: 0 };
    if watch.is_impossible(recording.module()) {
        answer.skipped = order.count();
        return Ok(answer);
    }
    let threads = thread::available_parallelism().map_or(1, usize::from).min(8);
    let mut together = 1;
    let mut most = threads;
    let mut order = order.peekable();
    while order.peek().is_some() {
        cancel.check()?;
        let mut batch = Vec::new();
        while batch.len() < together {
            let Some(index) = order.next() else { break };
            if recording.segment(index).is_some_and(|segment| watch.misses(segment)) {
                answer.skipped += 1;
            } else {
                batch.push(index);
            }
        }
        // Position in the batch of the nearest result
        let nearest = AtomicUsize::new(usize::MAX);
        let scan = |position: usize, index: usize| {
            let stop = || nearest.load(Ordering::Relaxed) < position;
            let result = scan(recording, watch, index, direction, range, cancel, stop);
            if matches!(result, Ok((Found::At(_) | Found::Gone, _))) {
                nearest.fetch_min(position, Ordering::Relaxed);
            }
            result
        };
        let results: Vec<_> = if let [index] = batch[..] {
            vec![scan(0, index)]
        } else {
            thread::scope(|scope| {
                let scan = &scan;
                let workers: Vec<_> = batch
                    .iter()
                    .enumerate()
                    .map(|(position, index)| scope.spawn(move || scan(position, *index)))
                    .collect();
                workers
                    .into_iter()
                    .map(|worker| worker.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
                    .collect()
            })
        };
        answer.scanned += results.len();
        for result in results {
            let (found, size) = result?;
            match found {
                Found::At(tick) => {
                    answer.tick = Some(tick);
                    return Ok(answer);
                }
                Found::Gone => return Ok(answer),
                Found::Nothing => most = threads.min((BUDGET / size).max(1)),
            }
        }
        together = (together * 2).min(most);
    }
    Ok(answer)
}

/// Replays one segment. Also returns the size of its last state.
fn scan(
    recording: &Recording,
    watch: &Watch,
    index: usize,
    direction: Direction,
    (from, end): (u64, u64),
    cancel: &Cancel,
    stop: impl Fn() -> bool,
) -> Result<(Found, usize), QueryError> {
    let mut replay = Replay::new(recording);
    if let Some(before) = index.checked_sub(1) {
        replay.restore(before)?;
    }
    let end = recording.segment(index).map_or(end, |segment| segment.end.min(end));
    let found = watch.search(recording.module(), direction, from, |run| -> Outcome {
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
    })?;
    Ok((found, size(&replay)))
}
