//! The whole run at a glance.

use std::panic::resume_unwind;
use std::thread::{available_parallelism, scope};

use hs_query::{Cancel, QueryError};
use hs_record::{Recording, Replay};
use hs_wasi::opened;

use crate::view::{OpenedView, ProfileView};
use crate::{Session, SessionError};

/// Most parts of a profile
const MOST_PARTS: usize = 4096;
/// Places in each part at which the number of functions is looked at
const SAMPLES: u64 = 8;
/// Files that are listed
const MOST_OPENED: usize = 500;
const MOST_THREADS: usize = 8;
/// Most bytes of all states together
const BUDGET: usize = 2 << 30;
/// Ticks between two looks at the cancel flag
const SLICE: u64 = 16_000_000;

struct Part {
    deepest: u32,
    average: f32,
    events: u32,
}

impl Session {
    /// Runs the program again between two ticks and measures equally long
    /// parts. There are fewer parts if the range is too short.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError`] if there is no such range, or the recording
    /// cannot be replayed.
    pub fn profile(
        &self,
        (start, end): (u64, u64),
        parts: usize,
        cancel: &Cancel,
    ) -> Result<ProfileView, SessionError> {
        let recording = self.recording();
        let last = recording.end();
        if end > last || start > end {
            return Err(QueryError::OutOfRange { tick: start.max(end), end: last }.into());
        }
        let length = end - start;
        let parts = parts.clamp(1, MOST_PARTS).min(length.clamp(1, MOST_PARTS as u64) as usize);
        let border = |part: usize| start + (u128::from(length) * part as u128 / parts as u128) as u64;
        let size = Replay::new(recording).size().max(1);
        let threads = available_parallelism().map_or(1, usize::from).min(MOST_THREADS);
        let threads = threads.min(BUDGET / size).min(parts).max(1);
        let work = |thread: usize| {
            let range = parts * thread / threads..parts * (thread + 1) / threads;
            measure(recording, range.map(|part| (border(part), border(part + 1))), cancel)
        };
        let results: Vec<_> = scope(|scope| {
            let work = &work;
            let workers: Vec<_> = (0..threads).map(|thread| scope.spawn(move || work(thread))).collect();
            workers
                .into_iter()
                .map(|worker| worker.join().unwrap_or_else(|panic| resume_unwind(panic)))
                .collect()
        });
        let mut view = ProfileView {
            start,
            end,
            deepest: Vec::with_capacity(parts),
            average: Vec::with_capacity(parts),
            events: Vec::with_capacity(parts),
            opened: Vec::new(),
        };
        for result in results {
            let (parts, opened) = result?;
            for part in parts {
                view.deepest.push(part.deepest);
                view.average.push(part.average);
                view.events.push(part.events);
            }
            view.opened.extend(opened);
        }
        view.opened.truncate(MOST_OPENED);
        Ok(view)
    }
}

fn measure(
    recording: &Recording,
    parts: impl Iterator<Item = (u64, u64)>,
    cancel: &Cancel,
) -> Result<(Vec<Part>, Vec<OpenedView>), QueryError> {
    let mut parts = parts.peekable();
    let mut replay = Replay::new(recording);
    let mut all = Vec::new();
    let mut files = Vec::new();
    let Some((first, _)) = parts.peek().copied() else { return Ok((all, files)) };
    let segment = recording.segment_at(first).unwrap_or(recording.len());
    if let Some(before) = segment.checked_sub(1) {
        replay.restore(before)?;
    }
    while replay.tick() < first {
        cancel.check()?;
        replay.advance(first.min(replay.tick() + SLICE))?;
    }
    for (start, end) in parts {
        let mut deepest = replay.program.machine.depth();
        let (mut events, mut sum) = (0_u32, 0.0);
        for sample in 1..=SAMPLES {
            let stop = start + (u128::from(end - start) * u128::from(sample) / u128::from(SAMPLES)) as u64;
            while replay.tick() < stop {
                cancel.check()?;
                let stop = stop.min(replay.tick() + SLICE);
                replay.run_deepest(stop, &mut deepest, |call| {
                    events = events.saturating_add(1);
                    if files.len() < MOST_OPENED
                        && let Some(path) = opened(call)
                    {
                        files.push(OpenedView { tick: call.event.tick, path });
                    }
                    Ok(())
                })?;
            }
            sum += replay.program.machine.depth() as f64;
        }
        all.push(Part { deepest: deepest as u32, average: (sum / SAMPLES as f64) as f32, events });
    }
    Ok((all, files))
}
