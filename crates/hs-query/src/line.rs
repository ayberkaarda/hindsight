//! Steps by source lines.

use hs_symbols::Symbols;

use crate::source::{address, instructions};
use crate::{Cancel, QueryError, Timeline, Watch, frames};

impl Timeline<'_> {
    /// The last tick before `tick` at which a line begins, in the function
    /// that is being executed or in one of those that called it. Functions
    /// that it called are stepped over, also inlined ones.
    ///
    /// # Errors
    ///
    /// As [`Self::last`].
    pub fn previous_line(
        &mut self,
        symbols: &Symbols,
        tick: u64,
        cancel: &Cancel,
    ) -> Result<Option<u64>, QueryError> {
        let mut before = tick;
        // After its end the program is in no function.
        let ended = tick > 0 && self.depth(tick, cancel)? == 0;
        // The first state decides in which function the search begins, all
        // others are at the calls that lead to it.
        let mut at = tick - u64::from(ended);
        loop {
            let Some((watch, depth)) = self.lines(symbols, at, cancel)? else { return Ok(None) };
            let Some(found) = self.last(&watch, before, cancel)?.tick else { return Ok(None) };
            if self.depth(found, cancel)? == depth {
                return Ok(Some(found));
            }
            // The call itself can be the first instruction of a line.
            (at, before) = (found, found + 1);
        }
    }

    /// The first tick after `tick` at which a line begins. See
    /// [`Self::previous_line`].
    ///
    /// # Errors
    ///
    /// As [`Self::first`].
    pub fn next_line(
        &mut self,
        symbols: &Symbols,
        tick: u64,
        cancel: &Cancel,
    ) -> Result<Option<u64>, QueryError> {
        let end = self.recording().end();
        let (mut at, mut from) = (tick, tick + 1);
        loop {
            let Some((watch, depth)) = self.lines(symbols, at, cancel)? else { return Ok(None) };
            if from > end {
                return Ok(None);
            }
            let Some(found) = self.first(&watch, from, cancel)?.tick else { return Ok(None) };
            if self.depth(found, cancel)? == depth {
                return Ok(Some(found));
            }
            // The next line can begin right after the call.
            (at, from) = (found, found);
        }
    }

    fn depth(&mut self, tick: u64, cancel: &Cancel) -> Result<usize, QueryError> {
        Ok(self.seek(tick, cancel)?.program.machine.depth())
    }

    /// The lines of the innermost function at a tick and the number of
    /// functions that are being executed.
    fn lines(
        &mut self,
        symbols: &Symbols,
        tick: u64,
        cancel: &Cancel,
    ) -> Result<Option<(Watch, usize)>, QueryError> {
        let program = &self.seek(tick, cancel)?.program;
        let (module, positions) = (program.module(), frames(program));
        let Some(position) = positions.last() else { return Ok(None) };
        let ranges = address(module, position.pc).and_then(|address| {
            let frame = symbols.frames(address).into_iter().next()?;
            Some(symbols.function_lines(address, &frame))
        });
        let code = instructions(module, &ranges.unwrap_or_default());
        let depth = program.machine.depth();
        Ok(Some((Watch::Steps { code, frame: depth as u32 - 1 }, depth)))
    }
}
