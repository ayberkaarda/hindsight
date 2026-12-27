//! What does not depend on a tick.

use hs_record::{FORMAT_VERSION, Outcome, PageRuns};
use hs_vm::{Trap, WASM_PAGE};

use crate::Session;
use crate::view::{DamageView, FileView, OutcomeView, Overview, SegmentView, TrapView};

impl Session {
    /// The recording without its states.
    #[must_use]
    pub fn overview(&self) -> Overview {
        let recording = self.recording();
        let meta = recording.meta();
        let segments: Vec<_> = recording
            .segments()
            .map(|segment| SegmentView {
                start: segment.start,
                end: segment.end,
                events: segment.events,
                pages: segment.written.iter().map(PageRuns::len).sum::<usize>() as u32,
                complete: segment.complete,
            })
            .collect();
        let pages =
            recording.segments().next_back().map_or(0, |segment| segment.memory_pages.iter().sum::<u32>());
        let files = self.symbols().map(|symbols| symbols.files()).unwrap_or_default();
        Overview {
            path: self.path.as_ref().map(|path| path.display().to_string()),
            name: meta.name.clone(),
            arguments: meta.arguments.get(1..).unwrap_or_default().to_vec(),
            environment: meta.environment.iter().map(|(name, _)| name.clone()).collect(),
            directories: meta.directories.clone(),
            outcome: recording.outcome().map(outcome),
            end: recording.end(),
            events: segments.iter().map(|segment| segment.events).sum(),
            segments,
            memory: u64::from(pages) * WASM_PAGE as u64,
            file_size: recording.size(),
            format: FORMAT_VERSION,
            damage: recording
                .damage()
                .map(|damage| DamageView { offset: damage.offset, reason: damage.reason.to_owned() }),
            symbols: self.symbols().is_some(),
            files: files
                .iter()
                .zip(&self.places)
                .map(|(path, place)| FileView { path: path.clone(), available: place.is_some() })
                .collect(),
        }
    }
}

fn outcome(outcome: Outcome) -> OutcomeView {
    match outcome {
        Outcome::Returned => OutcomeView::Returned,
        Outcome::Exited(code) => OutcomeView::Exited { code },
        Outcome::Stopped => OutcomeView::Stopped,
        Outcome::Trapped(trap) => OutcomeView::Trapped {
            trap: match trap {
                Trap::Unreachable => TrapView::Unreachable,
                Trap::MemoryOutOfBounds => TrapView::MemoryOutOfBounds,
                Trap::TableOutOfBounds => TrapView::TableOutOfBounds,
                Trap::UndefinedElement => TrapView::UndefinedElement,
                Trap::UninitializedElement => TrapView::UninitializedElement,
                Trap::IndirectCallTypeMismatch => TrapView::IndirectCallTypeMismatch,
                Trap::DivisionByZero => TrapView::DivisionByZero,
                Trap::IntegerOverflow => TrapView::IntegerOverflow,
                Trap::InvalidConversion => TrapView::InvalidConversion,
                Trap::StackExhausted => TrapView::StackExhausted,
            },
        },
    }
}
