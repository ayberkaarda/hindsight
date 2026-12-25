//! The position in a recording and the states kept around it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use hs_record::{Recording, Replay, ReplayError};

/// Why a question has no answer.
#[derive(Debug, thiserror::Error)]
pub enum QueryError {
    /// The recording ends earlier.
    #[error("the recording ends at tick {end}, so there is no tick {tick}")]
    OutOfRange {
        /// The requested tick
        tick: u64,
        /// The last tick
        end: u64,
    },
    /// Someone called [`Cancel::cancel`].
    #[error("the query was cancelled")]
    Cancelled,
    /// The recording could not be replayed.
    #[error(transparent)]
    Replay(#[from] ReplayError),
}

/// Ends a query from another thread, and tells how far it is.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<Control>);

#[derive(Debug, Default)]
struct Control {
    cancelled: AtomicBool,
    done: AtomicUsize,
    total: AtomicUsize,
}

impl Cancel {
    /// The query ends soon with [`QueryError::Cancelled`].
    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::Relaxed);
    }

    /// Segments that the current search has finished, and all it may have to
    /// look at. One question can lead to several searches.
    #[must_use]
    pub fn progress(&self) -> (usize, usize) {
        (self.0.done.load(Ordering::Relaxed), self.0.total.load(Ordering::Relaxed))
    }

    pub(crate) fn expect(&self, total: usize) {
        self.0.done.store(0, Ordering::Relaxed);
        self.0.total.store(total, Ordering::Relaxed);
    }

    pub(crate) fn advance(&self) {
        self.0.done.fetch_add(1, Ordering::Relaxed);
    }

    /// Fails after [`Self::cancel`].
    ///
    /// # Errors
    ///
    /// Returns [`QueryError::Cancelled`].
    pub fn check(&self) -> Result<(), QueryError> {
        if self.0.cancelled.load(Ordering::Relaxed) { Err(QueryError::Cancelled) } else { Ok(()) }
    }
}

/// Ticks between two looks at [`Cancel`].
pub(crate) const SLICE: u64 = 16_000_000;

/// Which states a [`Timeline`] keeps in memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keep {
    /// A state is kept at every multiple of this number of ticks on the way to
    /// a target.
    pub stride: u64,
    /// A state is kept so many ticks before the target, for steps backwards.
    pub near: u64,
    /// Loading a snapshot takes about as long as executing so many ticks.
    pub loading: u64,
    /// Most bytes of all kept states together
    pub bytes: usize,
}

impl Default for Keep {
    fn default() -> Self {
        Self { stride: 1 << 27, near: 1_000_000, loading: 100_000_000, bytes: 512 << 20 }
    }
}

#[derive(Debug)]
struct Kept<'r> {
    replay: Replay<'r>,
    used: u64,
    size: usize,
}

/// A recording with a current position.
#[derive(Debug)]
pub struct Timeline<'r> {
    recording: &'r Recording,
    current: Replay<'r>,
    kept: Vec<Kept<'r>>,
    uses: u64,
    keep: Keep,
}

impl<'r> Timeline<'r> {
    /// Starts at tick 0.
    #[must_use]
    pub fn new(recording: &'r Recording) -> Self {
        Self::with_keep(recording, Keep::default())
    }

    /// Starts at tick 0 with other rules for the kept states.
    #[must_use]
    pub fn with_keep(recording: &'r Recording, keep: Keep) -> Self {
        let keep = Keep { stride: keep.stride.max(1), ..keep };
        Self { recording, current: Replay::new(recording), kept: Vec::new(), uses: 0, keep }
    }

    /// The recording.
    #[must_use]
    pub fn recording(&self) -> &'r Recording {
        self.recording
    }

    /// The current tick.
    #[must_use]
    pub fn tick(&self) -> u64 {
        self.current.tick()
    }

    /// The state at the current tick.
    #[must_use]
    pub fn state(&self) -> &Replay<'r> {
        &self.current
    }

    /// Goes to a tick.
    ///
    /// # Errors
    ///
    /// Returns [`QueryError`] if there is no such tick, the recording cannot
    /// be replayed or the query was cancelled. The position does not change
    /// then.
    pub fn seek(&mut self, tick: u64, cancel: &Cancel) -> Result<&Replay<'r>, QueryError> {
        let end = self.recording.end();
        if tick > end {
            return Err(QueryError::OutOfRange { tick, end });
        }
        let mut next = self.nearest(tick)?;
        let start = next.tick();
        let Keep { stride, near: distance, .. } = self.keep;
        let near = tick.saturating_sub(distance);
        while next.tick() < tick {
            cancel.check()?;
            let now = next.tick();
            let mark = (now / stride + 1).saturating_mul(stride);
            let mut stop = tick.min(now + SLICE).min(mark);
            if now < near {
                stop = stop.min(near);
            }
            next.advance(stop)?;
            if stop < tick && (stop == mark || (stop == near && near - start > distance / 2)) {
                self.store(&next);
            }
        }
        self.current = next;
        Ok(&self.current)
    }

    /// A state from which `tick` can be reached soon.
    fn nearest(&mut self, tick: u64) -> Result<Replay<'r>, QueryError> {
        // The snapshot of the segment before
        let index = self.recording.segment_at(tick).unwrap_or(self.recording.len());
        let snapshot =
            index.checked_sub(1).and_then(|index| Some((index, self.recording.segment(index)?.end)));
        let snapshot_tick = snapshot.map_or(0, |(_, end)| end);

        let mut best: Option<(u64, Option<usize>)> = None;
        if self.current.tick() <= tick {
            best = Some((self.current.tick(), None));
        }
        for (index, kept) in self.kept.iter().enumerate() {
            let found = kept.replay.tick();
            if found <= tick && best.is_none_or(|(tick, _)| found > tick) {
                best = Some((found, Some(index)));
            }
        }
        if let Some((found, place)) = best
            && found.saturating_add(self.keep.loading) >= snapshot_tick
        {
            return Ok(match place.and_then(|index| self.kept.get_mut(index)) {
                Some(kept) => {
                    self.uses += 1;
                    kept.used = self.uses;
                    kept.replay.clone()
                }
                None => self.current.clone(),
            });
        }
        let mut replay = Replay::new(self.recording);
        if let Some((index, _)) = snapshot {
            replay.restore(index)?;
            self.store(&replay);
        }
        Ok(replay)
    }

    fn store(&mut self, replay: &Replay<'r>) {
        let size = replay.size();
        if size > self.keep.bytes / 2 || self.kept.iter().any(|kept| kept.replay.tick() == replay.tick()) {
            return;
        }
        while self.kept.iter().map(|kept| kept.size).sum::<usize>() + size > self.keep.bytes {
            let oldest = self.kept.iter().enumerate().min_by_key(|(_, kept)| kept.used);
            let Some((index, _)) = oldest else { break };
            self.kept.swap_remove(index);
        }
        self.uses += 1;
        self.kept.push(Kept { replay: replay.clone(), used: self.uses, size });
    }
}
