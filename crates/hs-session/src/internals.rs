//! The machine level: internal instructions, code for the processor, slots.

use hs_jit::Engine;
use hs_query::{Cancel, Timeline, address};

use crate::names::function;
use crate::variables::local_values;
use crate::view::{CodeView, InternalsView, SlotKind, SlotView};
use crate::{Session, SessionError};

/// Internal instructions that are shown before and after the current one
const AROUND: u32 = 200;
/// Slots that are shown
const MOST_SLOTS: u16 = 500;
/// Longest function whose compiled code is shown, in internal instructions
const LONGEST: usize = 20_000;

impl Session {
    /// The machine level of a function at a tick. `frame` is its number in
    /// [`crate::StateView::frames`].
    ///
    /// # Errors
    ///
    /// Returns [`SessionError`] if there is no such tick or function.
    pub fn internals(
        &self,
        timeline: &mut Timeline<'_>,
        tick: u64,
        frame: usize,
        cancel: &Cancel,
    ) -> Result<InternalsView, SessionError> {
        let program = &timeline.seek(tick, cancel)?.program;
        let module = program.module();
        self.with_call(program, frame, |call, _| {
            let position = call.position;
            let defined = (position.function - module.imported_funcs()) as usize;
            let found = &module.functions()[defined];
            let range = position.pc.saturating_sub(AROUND).max(found.code.start)
                ..position.pc.saturating_add(AROUND + 1).min(found.code.end);
            let listing = (found.code.len() <= LONGEST).then(|| Engine::listing(module, defined)).flatten();
            let compiled = listing.is_some();
            let mut code: Vec<_> = range
                .clone()
                .map(|pc| {
                    let line = self.symbols().zip(address(module, pc));
                    let line = line.and_then(|(symbols, address)| symbols.line(address));
                    CodeView {
                        position: pc,
                        offset: module.offset(pc).unwrap_or_default(),
                        text: module.code()[pc as usize].to_string(),
                        file: line.map(|line| line.file),
                        line: line.map(|line| line.line).filter(|line| *line > 0),
                        machine: Vec::new(),
                    }
                })
                .collect();
            for (pc, text) in listing.unwrap_or_default() {
                if let Some(place) = pc.checked_sub(range.start)
                    && let Some(view) = code.get_mut(place as usize)
                {
                    view.machine.push(text);
                }
            }
            let mut slots: Vec<_> = local_values(module, position)
                .into_iter()
                .take(usize::from(MOST_SLOTS))
                .enumerate()
                .map(|(index, (_, text))| SlotView {
                    kind: match index < usize::from(position.parameters) {
                        true => SlotKind::Parameter,
                        false => SlotKind::Local,
                    },
                    text,
                })
                .collect();
            // The first instruction of a function sets its slots to zero. Before
            // it they hold what depends on the way to this tick.
            if position.pc != found.code.start {
                let operands = position.locals.len() as u32..u32::from(found.slots.min(MOST_SLOTS));
                let values = operands.filter_map(|slot| program.machine.stack_slot(position.base + slot));
                slots.extend(
                    values.map(|value| SlotView { kind: SlotKind::Operand, text: format!("{value:#x}") }),
                );
            }
            InternalsView {
                function: function(module, position.function),
                current: position.pc,
                code,
                length: found.code.len() as u32,
                slots,
                compiled,
            }
        })
    }
}
