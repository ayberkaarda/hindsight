//! Steps and runs in both directions.

use hs_query::{Answer, Cancel, Timeline, Watch, instructions};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::ask::jump;
use crate::view::{JumpView, Reached};
use crate::{Session, SessionError};

/// A way to move. Each one exists in both directions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Step {
    /// To the line before, over calls
    LineBack,
    /// To the next line, over calls
    Line,
    /// To the line before, also in a function that was called
    IntoBack,
    /// To the next line, also in a function that is called
    Into,
    /// Back to the call of the function
    OutBack,
    /// Out of the function
    Out,
    /// Back to a breakpoint or to the start
    RunBack,
    /// To a breakpoint or to the end
    Run,
    /// To the instruction before, over calls
    InstructionBack,
    /// To the next instruction, over calls
    Instruction,
}

/// A line at which a run stops.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Breakpoint {
    /// The path of the file or the end of it
    pub file: String,
    /// The line
    pub line: u32,
}

impl Session {
    /// Moves from a tick. Nothing is found if the program is not that deep or
    /// has no such line; a run then ends at the end of the recording.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError`] if a line has no code, or a step needs debug
    /// information and there is none.
    pub fn step(
        &self,
        timeline: &mut Timeline<'_>,
        step: Step,
        breakpoints: &[Breakpoint],
        tick: u64,
        cancel: &Cancel,
    ) -> Result<JumpView, SessionError> {
        let end = self.recording().end();
        if tick > end {
            return Err(hs_query::QueryError::OutOfRange { tick, end }.into());
        }
        let nothing = (Reached::Nothing, None);
        let found = |tick| Answer { tick, replayed: Vec::new(), skipped: 0 };
        Ok(match step {
            Step::LineBack => {
                jump(found(timeline.previous_line(self.need_symbols()?, tick, cancel)?), nothing)
            }
            Step::Line => jump(found(timeline.next_line(self.need_symbols()?, tick, cancel)?), nothing),
            Step::IntoBack => jump(timeline.last(&self.all_lines()?, tick, cancel)?, nothing),
            Step::Into => jump(self.after(timeline, &self.all_lines()?, tick, cancel)?, nothing),
            Step::InstructionBack | Step::Instruction => {
                // After a call the program is as deep as before.
                let depth = timeline.seek(tick, cancel)?.program.machine.depth() as u32;
                let watch = Watch::Depth(depth.max(1));
                match step {
                    Step::InstructionBack => jump(timeline.last(&watch, tick, cancel)?, nothing),
                    _ => jump(self.after(timeline, &watch, tick, cancel)?, nothing),
                }
            }
            Step::OutBack | Step::Out => {
                let depth = timeline.seek(tick, cancel)?.program.machine.depth() as u32;
                let Some(outside) = depth.checked_sub(1).filter(|depth| *depth > 0) else {
                    return Ok(jump(found(None), nothing));
                };
                let watch = Watch::Depth(outside);
                match step {
                    Step::OutBack => jump(timeline.last(&watch, tick, cancel)?, nothing),
                    _ => jump(self.after(timeline, &watch, tick, cancel)?, nothing),
                }
            }
            Step::RunBack | Step::Run => {
                let mut code = Vec::new();
                for Breakpoint { file, line } in breakpoints {
                    code.extend(self.line_start(file, *line)?);
                }
                code.sort_unstable();
                code.dedup();
                let watch = Watch::Code(code);
                match step {
                    Step::RunBack => jump(timeline.last(&watch, tick, cancel)?, (Reached::Start, Some(0))),
                    _ => jump(self.after(timeline, &watch, tick, cancel)?, (Reached::End, Some(end))),
                }
            }
        })
    }

    /// The first place after a tick. The state at the tick itself does not
    /// count.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError`] if there is no such tick.
    pub fn after(
        &self,
        timeline: &mut Timeline<'_>,
        watch: &Watch,
        tick: u64,
        cancel: &Cancel,
    ) -> Result<Answer, SessionError> {
        if tick >= self.recording().end() {
            return Ok(Answer { tick: None, replayed: Vec::new(), skipped: 0 });
        }
        Ok(timeline.first(watch, tick + 1, cancel)?)
    }

    /// Every place at which a line begins. If the text of some files is there,
    /// only lines of those: nobody wants to step into the C library.
    fn all_lines(&self) -> Result<Watch, SessionError> {
        let symbols = self.need_symbols()?;
        let own = |file: u32| self.source_path(file).is_some();
        let mut ranges = symbols.all_lines(own);
        if ranges.is_empty() {
            ranges = symbols.all_lines(|_| true);
        }
        Ok(Watch::Code(instructions(self.recording().module(), &ranges)))
    }

    /// The first instructions of a source line, ascending.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError`] if the file or the code of the line cannot be
    /// found.
    pub fn line_start(&self, file: &str, line: u32) -> Result<Vec<u32>, SessionError> {
        let symbols = self.need_symbols()?;
        let number = self.file_number(file)?;
        let code = instructions(self.recording().module(), &symbols.line_code(number, line));
        if code.is_empty() {
            let near = symbols.near_lines(number, line).into_iter().flatten().collect();
            return Err(SessionError::NoCode { file: file.to_owned(), line, near });
        }
        Ok(code)
    }

    /// The number of a source file, given by its path or the end of it.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError`] if no file or more than one fits.
    pub fn file_number(&self, file: &str) -> Result<u32, SessionError> {
        let wanted: Vec<_> = file.split(['/', '\\']).collect();
        let files = self.need_symbols()?.files();
        let numbered = || files.iter().enumerate().map(|(number, path)| (number as u32, path));
        // The complete path of a file can be the end of another one.
        if let Some((exact, _)) = numbered().find(|(_, path)| path.split('/').eq(wanted.iter().copied())) {
            return Ok(exact);
        }
        let matching: Vec<_> =
            numbered().filter(|(_, path)| path.split('/').collect::<Vec<_>>().ends_with(&wanted)).collect();
        match matching[..] {
            [(number, _)] => Ok(number),
            [] => Err(SessionError::NoFile(file.to_owned())),
            _ => Err(SessionError::ManyFiles {
                name: file.to_owned(),
                files: matching.into_iter().map(|(_, path)| path.clone()).collect(),
            }),
        }
    }
}
